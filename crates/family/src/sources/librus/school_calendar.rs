//! Events from Librus's monthly Terminarz and event detail pages.

use chrono::{Datelike, Months, NaiveDate, NaiveTime};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};

use super::LibrusClient;
use crate::sources::SourceError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchoolEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub date: NaiveDate,
    pub title: String,
    pub subject: Option<String>,
    pub lesson_number: Option<u32>,
    pub start: Option<NaiveTime>,
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("valid selector")
}

fn text(element: ElementRef) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The HTML layout and month form follow librus-api's calendar resource.
fn parse_month(html: &str, month: NaiveDate) -> Result<Vec<SchoolEvent>, SourceError> {
    let doc = Html::parse_document(html);
    let calendar = doc
        .select(&selector("table.kalendarz"))
        .next()
        .ok_or(SourceError::Parse("page is not a Librus calendar"))?;
    for (field, expected) in [("miesiac", month.month() as i32), ("rok", month.year())] {
        let selected = doc
            .select(&selector(&format!("select[name={field}] option[selected]")))
            .next()
            .and_then(|opt| opt.value().attr("value"))
            .and_then(|value| value.parse::<i32>().ok());
        if selected.is_some_and(|value| value != expected) {
            return Err(SourceError::Parse(
                "Librus returned a different calendar month",
            ));
        }
    }

    let (days, numbers, entries) = (
        selector(".kalendarz-dzien"),
        selector(".kalendarz-numer-dnia"),
        selector("td"),
    );
    let days: Vec<_> = calendar
        .select(&days)
        .filter_map(|day| {
            let number: u32 = text(day.select(&numbers).next()?).parse().ok()?;
            Some((number, day))
        })
        .collect();
    if days.is_empty() {
        return Err(SourceError::Parse("Librus calendar has no day cells"));
    }
    // A full month starts at 1, after any leading cells for the previous month.
    // A reset in numbering ends it before any cells for the following month.
    let first = days
        .iter()
        .position(|(number, _)| *number == 1)
        .unwrap_or(0);
    let mut previous = 0;
    let mut events = Vec::new();
    for (number, day) in days.into_iter().skip(first) {
        let Some(date) = month.with_day(number).filter(|_| number > previous) else {
            break;
        };
        previous = number;
        for cell in day.select(&entries) {
            if cell
                .ancestors()
                .take_while(|node| node.id() != day.id())
                .filter_map(ElementRef::wrap)
                .any(|parent| parent.value().name() == "td")
            {
                continue;
            }
            let title = text(cell);
            let id = cell
                .value()
                .attr("onclick")
                .and_then(|onclick| onclick.split_once("terminarz/szczegoly/"))
                .and_then(|(_, target)| target.split(|c: char| !c.is_ascii_digit()).next())
                .and_then(|id| id.parse().ok());
            let label = title.to_lowercase();
            if (title.is_empty() && id.is_none())
                || ["zastępstwo", "odwołan", "przesunięcie", "zmiana sali"]
                    .iter()
                    .any(|prefix| label.starts_with(prefix))
            {
                continue;
            }
            events.push(SchoolEvent {
                id,
                date,
                title,
                subject: None,
                lesson_number: None,
                start: None,
            });
        }
    }
    Ok(events)
}

fn fill_details(event: &mut SchoolEvent, html: &str) -> Result<(), SourceError> {
    let doc = Html::parse_document(html);
    let rows = selector("table.decorated.medium.center tr");
    let fields = selector("th, td");
    let mut kind = None;
    let mut description = None;
    let mut found_details = false;
    for row in doc.select(&rows) {
        let mut cells = row.select(&fields).map(text);
        let (Some(label), Some(value)) = (cells.next(), cells.next()) else {
            continue;
        };
        if matches!(value.as_str(), "" | "-" | "—") {
            continue;
        }
        match label.trim_end_matches(':') {
            "Rodzaj" => kind = Some(value),
            "Opis" => description = Some(value),
            "Przedmiot" => event.subject = Some(value),
            "Nr lekcji" => event.lesson_number = value.parse().ok(),
            "Przedział czasu" | "Godzina" => {
                event.start = value
                    .split(|c: char| !c.is_ascii_digit() && c != ':')
                    .find_map(|s| NaiveTime::parse_from_str(s, "%H:%M").ok());
            }
            "Data" => {}
            _ => continue,
        }
        found_details = true;
    }
    if !found_details {
        return Err(SourceError::Parse("page is not a Librus calendar event"));
    }
    if let Some(kind) = kind {
        event.title = kind;
    }
    if let Some(description) = description.filter(|d| d != &event.title) {
        if event.title.is_empty() {
            event.title = description;
        } else {
            event.title.push_str(" · ");
            event.title.push_str(&description);
        }
    }
    Ok(())
}

/// Fetches each month intersecting the date range, then loads details only for
/// events in that range. Failed detail requests reuse the matching cached event
/// or fall back to the list title, and mark the refresh as incomplete.
pub async fn fetch(
    client: &LibrusClient,
    first: NaiveDate,
    last: NaiveDate,
    cached: &[SchoolEvent],
) -> Result<(Vec<SchoolEvent>, bool), SourceError> {
    if first > last {
        return Ok((Vec::new(), false));
    }
    let mut month = first.with_day(1).expect("first of month exists");
    let mut entries = Vec::new();
    while month <= last {
        let html = client.calendar_month(month.year(), month.month()).await?;
        entries.extend(
            parse_month(&html, month)?
                .into_iter()
                .filter(|event| (first..=last).contains(&event.date)),
        );
        let Some(next) = month.checked_add_months(Months::new(1)) else {
            break;
        };
        month = next;
    }

    let mut details_failed = false;
    for event in &mut entries {
        if let Some(id) = event.id {
            let result = client
                .calendar_event(id)
                .await
                .and_then(|html| fill_details(event, &html));
            if let Err(error) = result {
                details_failed = true;
                tracing::warn!(event_id = id, %error, "could not load Librus calendar event details");
                if let Some(previous) = cached
                    .iter()
                    .find(|old| old.id == Some(id) && old.date == event.date)
                {
                    *event = previous.clone();
                }
            }
        }
    }
    entries.retain(|event| !event.title.is_empty());
    entries.sort_by_key(|event| (event.date, event.start));
    Ok((entries, details_failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_ignores_other_month_cells_and_timetable_changes() {
        let html = r#"<table class="kalendarz decorated center"><tr>
          <td><div class="kalendarz-dzien"><span class="kalendarz-numer-dnia">30</span>
            <table><tr><td>Wydarzenie w listopadzie</td></tr></table></div></td>
          <td><div class="kalendarz-dzien"><span class="kalendarz-numer-dnia">1</span>
            <table><tr><td onclick="pokaz('/terminarz/szczegoly/42')">
              <table><tr><td>Sprawdzian</td></tr></table></td>
              <td>Przesunięcie z wtorku</td><td>Dzień wolny</td>
            </tr></table></div></td>
          <td><div class="kalendarz-dzien"><span class="kalendarz-numer-dnia">2</span></div></td>
          <td><div class="kalendarz-dzien"><span class="kalendarz-numer-dnia">1</span>
            <table><tr><td>Wydarzenie w styczniu</td></tr></table></div></td>
        </tr></table>"#;
        let month = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let events = parse_month(html, month).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(
            (events[0].date, events[0].id, events[0].title.as_str()),
            (month, Some(42), "Sprawdzian")
        );
        assert_eq!(events[1].title, "Dzień wolny");
        assert!(parse_month("<table class=kalendarz></table>", month).is_err());
    }
}

//! The left column of the homelab dashboard: Twydo tasks as a view model.

use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;

use crate::text;
use crate::twydo::{TaskKind, TaskRow, TwydoSnapshot};

/// How often Twydo is polled.
pub const TWYDO_EVERY: Duration = Duration::from_secs(5 * 60);
/// Older than this, the tasks carry a "stan na" note.
pub const TWYDO_STALE_AFTER: chrono::Duration = chrono::Duration::minutes(10);

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct TaskColumn {
    pub date: String,
    pub note: Option<String>,
    pub overdue: Option<Section>,
    pub days: Vec<Section>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub count: Option<String>,
    pub rows: Vec<Row>,
    pub more: Option<String>,
    pub empty: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub right: Option<String>,
    pub done: bool,
    pub square: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Due {
    /// `days` is a signed offset from today: Today 0, Yesterday -1, Tomorrow +1.
    DayOffset {
        days: i64,
        time: Option<NaiveTime>,
    },
    Other {
        time: Option<NaiveTime>,
    },
}

const COLUMN_PX: u32 = 404;
const HEADER_PX: u32 = 32;
const ROW_PX: u32 = 32;
const MORE_PX: u32 = 24;
const NOTE_PX: u32 = 20;
const OVERDUE_MAX_ROWS: usize = 3;

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAYS_FULL: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parses Twydo's relative due text (`Today`, `3 days ago 09:30`, `6 Nov`, ...).
pub(crate) fn parse_due(due: &str) -> Due {
    let (prefix, time) = match due.rsplit_once(' ') {
        Some((p, t)) => match parse_hhmm(t) {
            Some(time) => (p, Some(time)),
            None => (due, None),
        },
        None => (due, None),
    };
    if let Some(days) = day_offset(prefix) {
        Due::DayOffset { days, time }
    } else if is_other_form(prefix) {
        Due::Other { time }
    } else {
        Due::Other { time: None }
    }
}

fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    let b = s.as_bytes();
    if b.len() != 5
        || b[2] != b':'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 2 || c.is_ascii_digit())
    {
        return None;
    }
    NaiveTime::from_hms_opt(s[..2].parse().ok()?, s[3..].parse().ok()?, 0)
}

fn day_offset(s: &str) -> Option<i64> {
    match s {
        "Today" => Some(0),
        "Yesterday" => Some(-1),
        "Tomorrow" => Some(1),
        _ => {
            let n = s.strip_suffix(" days ago")?;
            if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            n.parse::<i64>().ok()?.checked_neg()
        }
    }
}

/// A weekday name, `6 Nov` or `6 Nov 2027`.
fn is_other_form(s: &str) -> bool {
    if WEEKDAYS.contains(&s) || WEEKDAYS_FULL.contains(&s) {
        return true;
    }
    let parts: Vec<&str> = s.split(' ').collect();
    let digits = |p: &str, max: usize| {
        !p.is_empty() && p.len() <= max && p.bytes().all(|c| c.is_ascii_digit())
    };
    match parts.as_slice() {
        [d, m] => digits(d, 2) && MONTHS.contains(m),
        [d, m, y] => digits(d, 2) && MONTHS.contains(m) && digits(y, 4),
        _ => false,
    }
}

fn due_time(due: &Option<String>) -> Option<NaiveTime> {
    match parse_due(due.as_deref()?) {
        Due::DayOffset { time, .. } | Due::Other { time } => time,
    }
}

fn to_row(t: &TaskRow) -> Row {
    Row {
        title: t.title.clone(),
        right: due_time(&t.due).map(text::hhmm),
        done: t.completed,
        square: t.kind != TaskKind::Task,
    }
}

fn overdue_row(t: &TaskRow, today: NaiveDate) -> Row {
    let mut row = to_row(t);
    row.right = match t.due.as_deref().map(parse_due) {
        Some(Due::DayOffset { days, time }) => {
            let age = -days;
            let on = |n: i64| today.checked_sub_signed(chrono::Duration::days(n));
            match age {
                0 => Some(time.map_or_else(|| text::DUE_TODAY.to_string(), text::hhmm)),
                1 => Some(text::DUE_YESTERDAY.to_string()),
                2..=6 => on(age).map(|d| text::weekday_short2(d).to_string()),
                7.. => on(age).map(text::dd_mm),
                _ => None,
            }
        }
        _ => None,
    };
    row
}

fn section(title: String, rows: Vec<Row>) -> Section {
    Section {
        title,
        count: None,
        empty: rows.is_empty(),
        rows,
        more: None,
    }
}

fn section_px(s: &Section) -> u32 {
    let body = if s.empty {
        ROW_PX
    } else {
        s.rows.len() as u32 * ROW_PX
    };
    HEADER_PX + body + if s.more.is_some() { MORE_PX } else { 0 }
}

/// The height the column occupies under the template's fixed row heights.
pub(crate) fn column_px(col: &TaskColumn) -> u32 {
    col.overdue
        .iter()
        .chain(&col.days)
        .map(section_px)
        .sum::<u32>()
        + if col.note.is_some() { NOTE_PX } else { 0 }
}

/// A section being fitted, with how many of its rows are hidden.
struct Fit<'a> {
    sec: &'a mut Section,
    hidden: usize,
}

impl Fit<'_> {
    fn hide_last(&mut self) {
        self.sec.rows.pop();
        self.hidden += 1;
        self.sec.more = Some(text::more(self.hidden));
        self.sec.empty = false;
    }
}

pub fn build_tasks(snapshot: Option<&Stamped<TwydoSnapshot>>, now: DateTime<Tz>) -> TaskColumn {
    build_with_budget(snapshot, now, COLUMN_PX)
}

fn build_with_budget(
    snapshot: Option<&Stamped<TwydoSnapshot>>,
    now: DateTime<Tz>,
    budget: u32,
) -> TaskColumn {
    let render_date = now.date_naive();
    let mut col = TaskColumn {
        date: text::date_header(render_date),
        note: None,
        overdue: None,
        days: Vec::new(),
    };
    let Some(stamped) = snapshot else {
        col.note = Some(text::TASKS_NO_DATA.to_string());
        return col;
    };
    let snap = &stamped.data;
    let earlier_day = snap.today < render_date;
    let fetched = stamped.fetched_at.with_timezone(&now.timezone());
    if earlier_day || now.with_timezone(&Utc) - stamped.fetched_at > TWYDO_STALE_AFTER {
        col.note = Some(text::tasks_stale(fetched, render_date));
    }

    let mut overdue_hidden = 0;
    if !earlier_day && !snap.overdue.is_empty() {
        let mut rows: Vec<Row> = snap
            .overdue
            .iter()
            .map(|t| overdue_row(t, snap.today))
            .collect();
        overdue_hidden = rows.len().saturating_sub(OVERDUE_MAX_ROWS);
        rows.truncate(OVERDUE_MAX_ROWS);
        let mut sec = section(text::OVERDUE_HEADER.to_string(), rows);
        // The total, hidden rows included; fitting never changes it.
        sec.count = Some(snap.overdue.len().to_string());
        sec.more = (overdue_hidden > 0).then(|| text::more(overdue_hidden));
        col.overdue = Some(sec);
    }

    let mut day_hidden = Vec::new();
    for (i, open) in snap.days.iter().enumerate() {
        let date = snap.today + chrono::Duration::days(i as i64);
        if date < render_date {
            continue;
        }
        let mut rows: Vec<Row> = open.iter().map(to_row).collect();
        let first = i == 0;
        if first {
            rows.extend(snap.completed_today.iter().map(to_row));
        }
        let title = if earlier_day {
            text::abs_header(date)
        } else {
            match i {
                0 => text::TODAY_HEADER.to_string(),
                1 => text::TOMORROW_HEADER.to_string(),
                _ => text::weekday_long(date).to_string(),
            }
        };
        let count = (first && !earlier_day && !rows.is_empty())
            .then(|| format!("{}/{}", snap.completed_today.len(), rows.len()));
        let mut sec = section(title, rows);
        sec.count = count;
        col.days.push(sec);
        day_hidden.push(0);
    }

    fit(&mut col, overdue_hidden, &mut day_hidden, budget);
    col
}

/// The visible-row-longest day with more than `min` rows; ties go to the later day.
fn longest_day(days: &[Section], min: usize) -> Option<usize> {
    days.iter()
        .enumerate()
        .filter(|(_, s)| s.rows.len() > min)
        .max_by_key(|(i, s)| (s.rows.len(), *i))
        .map(|(i, _)| i)
}

fn fit(col: &mut TaskColumn, mut overdue_hidden: usize, day_hidden: &mut [usize], budget: u32) {
    let over = |c: &TaskColumn| column_px(c) > budget;
    let cut_day = |col: &mut TaskColumn, day_hidden: &mut [usize], i: usize| {
        Fit {
            sec: &mut col.days[i],
            hidden: day_hidden[i],
        }
        .hide_last();
        day_hidden[i] += 1;
    };

    // Cut the longest day, keeping one row each.
    while over(col) {
        match longest_day(&col.days, 1) {
            Some(i) => cut_day(col, day_hidden, i),
            None => break,
        }
    }
    // 1. Zaległe down to one row.
    if over(col)
        && let Some(sec) = col.overdue.as_mut()
    {
        let mut f = Fit {
            sec,
            hidden: overdue_hidden,
        };
        while f.sec.rows.len() > 1 {
            f.hide_last();
        }
        overdue_hidden = f.hidden;
    }
    // 2. Days down to a bare `+N więcej`, longest first.
    while over(col) {
        match longest_day(&col.days, 0) {
            Some(i) => cut_day(col, day_hidden, i),
            None => break,
        }
    }
    // 3. Drop Zaległe into the note.
    if over(col)
        && let Some(sec) = col.overdue.take()
    {
        let extra = text::overdue_more(sec.rows.len() + overdue_hidden);
        col.note = Some(match col.note.take() {
            Some(note) => format!("{note} · {extra}"),
            None => extra,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{sample_twydo, task};
    use chrono::TimeZone;
    use chrono_tz::Europe::Warsaw;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Tz> {
        Warsaw.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn sunday() -> DateTime<Tz> {
        at(2026, 11, 29, 13, 45)
    }

    fn t(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }

    fn rows(n: usize, prefix: &str) -> Vec<TaskRow> {
        (0..n)
            .map(|i| {
                task(
                    &format!("{prefix}{i}"),
                    &format!("{prefix} zadanie z bardzo długim tytułem numer {i}"),
                    TaskKind::Task,
                    Some("Today"),
                    false,
                )
            })
            .collect()
    }

    fn snap(now: DateTime<Tz>, f: impl FnOnce(&mut TwydoSnapshot)) -> Stamped<TwydoSnapshot> {
        let mut s = sample_twydo(now);
        f(&mut s.data);
        s
    }

    fn day_counts(col: &TaskColumn) -> Vec<usize> {
        col.days.iter().map(|s| s.rows.len()).collect()
    }

    /// Visible rows plus the hidden count of a section.
    fn total_of(s: &Section) -> usize {
        let hidden = s
            .more
            .as_ref()
            .map(|m| {
                m.trim_start_matches('+')
                    .split(' ')
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .unwrap_or(0);
        s.rows.len() + hidden
    }

    #[test]
    fn parse_due_forms() {
        let day = |days| move |time| Due::DayOffset { days, time };
        type Make = Box<dyn Fn(Option<NaiveTime>) -> Due>;
        let cases: [(&str, Make); 7] = [
            ("Today", Box::new(day(0))),
            ("Yesterday", Box::new(day(-1))),
            ("Tomorrow", Box::new(day(1))),
            ("3 days ago", Box::new(day(-3))),
            ("Mon", Box::new(|time| Due::Other { time })),
            ("6 Nov", Box::new(|time| Due::Other { time })),
            ("6 Nov 2027", Box::new(|time| Due::Other { time })),
        ];
        for (prefix, expect) in cases {
            assert_eq!(parse_due(prefix), expect(None), "{prefix}");
            assert_eq!(
                parse_due(&format!("{prefix} 09:30")),
                expect(t(9, 30)),
                "{prefix} 09:30"
            );
        }
        assert_eq!(parse_due("garbage"), Due::Other { time: None });
        assert_eq!(parse_due("Someday 10:00"), Due::Other { time: None });
        assert_eq!(parse_due("Today 25:99"), Due::Other { time: None });
        assert_eq!(
            parse_due("99999999999999999999 days ago"),
            Due::Other { time: None }
        );
    }

    #[test]
    fn unknown_due_text_renders_without_time() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days[0] = vec![task("x", "X", TaskKind::Task, Some("Someday 10:00"), false)];
        });
        let col = build_tasks(Some(&s), now);
        assert_eq!(col.days[0].rows[0].right, None);
    }

    #[test]
    fn sections_and_titles() {
        let col = build_tasks(Some(&sample_twydo(sunday())), sunday());
        assert_eq!(col.date, "Niedziela, 29 listopada");
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Dziś", "Jutro", "Wtorek"]);
        assert_eq!(col.overdue.as_ref().unwrap().title, "Zaległe");
        assert_eq!(col.overdue.as_ref().unwrap().count.as_deref(), Some("1"));
        assert_eq!(col.note, None);
        assert_eq!(col.days[0].rows[0].right.as_deref(), Some("18:00"));
        assert!(col.days[2].rows[0].square);
        assert!(!col.days[2].rows[1].square);
    }

    #[test]
    fn dzis_count_includes_completed() {
        let col = build_tasks(Some(&sample_twydo(sunday())), sunday());
        assert_eq!(col.days[0].count.as_deref(), Some("1/3"));
        assert_eq!(col.days[1].count, None);
    }

    #[test]
    fn completed_rows_follow_open_rows_and_are_done() {
        let col = build_tasks(Some(&sample_twydo(sunday())), sunday());
        let done: Vec<_> = col.days[0].rows.iter().map(|r| r.done).collect();
        assert_eq!(done, [false, false, true]);
        assert_eq!(col.days[0].rows[2].title, "Wymienić kluczyk w aucie");
    }

    #[test]
    fn overdue_labels() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = vec![
                task("a", "A", TaskKind::Task, Some("Today 09:00"), false),
                task("b", "B", TaskKind::Task, Some("Yesterday"), false),
                task("c", "C", TaskKind::Task, Some("2 days ago"), false),
            ];
        });
        let od = build_tasks(Some(&s), now).overdue.unwrap();
        let right: Vec<_> = od.rows.iter().map(|r| r.right.as_deref()).collect();
        assert_eq!(right, [Some("09:00"), Some("wczoraj"), Some("pt")]);

        let s = snap(now, |s| {
            s.overdue = vec![
                task("a", "A", TaskKind::Task, Some("Today"), false),
                task("b", "B", TaskKind::Task, Some("8 days ago 10:00"), false),
                task("c", "C", TaskKind::Task, Some("Fri"), false),
            ];
        });
        let od = build_tasks(Some(&s), now).overdue.unwrap();
        let right: Vec<_> = od.rows.iter().map(|r| r.right.as_deref()).collect();
        assert_eq!(right, [Some("dziś"), Some("21.11"), None]);
    }

    #[test]
    fn overdue_capped_at_three() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = rows(5, "o");
            s.days = Default::default();
            s.completed_today.clear();
        });
        let od = build_tasks(Some(&s), now).overdue.unwrap();
        assert_eq!(od.rows.len(), 3);
        assert_eq!(od.more.as_deref(), Some("+2 więcej"));
        assert_eq!(od.count.as_deref(), Some("5"));
    }

    #[test]
    fn no_overdue_section_when_empty() {
        let now = sunday();
        let s = snap(now, |s| s.overdue.clear());
        assert_eq!(build_tasks(Some(&s), now).overdue, None);
    }

    #[test]
    fn empty_day_keeps_header() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days[1].clear();
            s.days[0].clear();
            s.completed_today.clear();
        });
        let col = build_tasks(Some(&s), now);
        assert_eq!(col.days.len(), 3);
        assert!(col.days[0].empty && col.days[1].empty);
        assert_eq!(col.days[0].count, None);
        assert!(!col.days[2].empty);
    }

    #[test]
    fn overflow_cuts_longest_day_first() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue.clear();
            s.completed_today.clear();
            s.days = [rows(9, "a"), rows(2, "b"), rows(2, "c")];
        });
        let col = build_tasks(Some(&s), now);
        assert!(column_px(&col) <= 404);
        assert!(col.days[0].rows.len() < 9);
        assert_eq!(
            col.days[0].more.as_deref().unwrap(),
            more_text(9 - col.days[0].rows.len())
        );
        assert_eq!(day_counts(&col)[1..], [2, 2]);
        assert!(col.days[1].more.is_none() && col.days[2].more.is_none());
        assert!(col.days.iter().all(|s| !s.rows.is_empty()));
    }

    fn more_text(n: usize) -> String {
        format!("+{n} więcej")
    }

    #[test]
    fn overflow_hides_completed_rows_first() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue.clear();
            s.days = [rows(10, "a"), rows(1, "b"), rows(1, "c")];
            s.completed_today = vec![task("z", "Zrobione", TaskKind::Task, None, true)];
        });
        let col = build_tasks(Some(&s), now);
        assert!(col.days[0].rows.iter().all(|r| !r.done));
        assert_eq!(col.days[0].count.as_deref(), Some("1/11"));
    }

    #[test]
    fn stale_note_after_ten_minutes() {
        let fetched = sunday();
        let s = sample_twydo(fetched);
        assert_eq!(build_tasks(Some(&s), fetched).note, None);
        let ten = fetched + chrono::Duration::minutes(10);
        assert_eq!(build_tasks(Some(&s), ten).note, None);
        let later = fetched + chrono::Duration::minutes(11);
        assert_eq!(
            build_tasks(Some(&s), later).note.as_deref(),
            Some("Zadania: stan na 13:45")
        );
    }

    #[test]
    fn heavy_load_fits_the_column() {
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = rows(6, "o");
            s.days = [rows(12, "a"), rows(12, "b"), rows(12, "c")];
            s.completed_today = rows(2, "z")
                .into_iter()
                .map(|mut r| {
                    r.completed = true;
                    r
                })
                .collect();
        });
        s.fetched_at = (now - chrono::Duration::hours(2)).with_timezone(&Utc);
        let col = build_tasks(Some(&s), now);
        assert!(col.note.is_some());
        assert!(column_px(&col) <= 404, "{} px", column_px(&col));
        assert_eq!(col.days.len(), 3);
        assert_eq!(total_of(col.overdue.as_ref().unwrap()), 6);
        assert_eq!(total_of(&col.days[0]), 14);
        assert_eq!(total_of(&col.days[1]), 12);
        assert_eq!(total_of(&col.days[2]), 12);
        assert!(col.days.iter().all(|d| d.more.is_some()));
    }

    #[test]
    fn extreme_load_drops_overdue_into_note() {
        // The column constants never need this at 404 px; shrink the budget.
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = rows(5, "o");
            s.days = [rows(8, "a"), rows(8, "b"), rows(8, "c")];
        });
        s.fetched_at = (now - chrono::Duration::hours(2)).with_timezone(&Utc);
        let col = build_with_budget(Some(&s), now, 200);
        assert_eq!(col.overdue, None);
        assert_eq!(
            col.note.as_deref(),
            Some("Zadania: stan na 11:45 · +5 zaległe")
        );
        assert!(column_px(&col) <= 200);
        assert_eq!(col.days.len(), 3);
        assert!(
            col.days
                .iter()
                .all(|d| d.rows.is_empty() && d.more.is_some())
        );
    }

    #[test]
    fn shrinking_overdue_comes_before_hiding_day_rows() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = rows(5, "o");
            s.days = [rows(1, "a"), rows(1, "b"), rows(1, "c")];
            s.completed_today.clear();
        });
        // Overdue (3 rows + more) = 152, days = 3 * 64 = 192: 344 fits 350.
        let col = build_with_budget(Some(&s), now, 350);
        assert_eq!(col.overdue.as_ref().unwrap().rows.len(), 3);
        // At 300 the overdue section shrinks to 1 row + more, days untouched.
        let col = build_with_budget(Some(&s), now, 300);
        let od = col.overdue.as_ref().unwrap();
        assert_eq!(od.rows.len(), 1);
        assert_eq!(od.more.as_deref(), Some("+4 więcej"));
        assert_eq!(od.count.as_deref(), Some("5"));
        assert_eq!(day_counts(&col), [1, 1, 1]);
    }

    #[test]
    fn outage_through_midnight_uses_absolute_headers() {
        let fetched = at(2026, 11, 29, 23, 40);
        let s = sample_twydo(fetched);
        let now = at(2026, 11, 30, 7, 0);
        let col = build_tasks(Some(&s), now);
        assert_eq!(col.date, "Poniedziałek, 30 listopada");
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["pn. 30.11", "wt. 01.12"]);
        assert_eq!(col.overdue, None);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 29.11 23:40"));
        assert!(col.days.iter().all(|d| d.count.is_none()));
        assert_eq!(col.days[0].rows[0].title, "Wystawić fakturę");
    }

    #[test]
    fn outage_snapshot_from_earlier_day_with_day_still_in_range() {
        let s = sample_twydo(at(2026, 11, 28, 20, 0));
        let col = build_tasks(Some(&s), sunday());
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["nd. 29.11", "pn. 30.11"]);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 28.11 20:00"));
    }

    #[test]
    fn cold_start_shows_no_data() {
        let col = build_tasks(None, sunday());
        assert_eq!(col.date, "Niedziela, 29 listopada");
        assert_eq!(col.note.as_deref(), Some("Zadania: brak danych"));
        assert_eq!(col.overdue, None);
        assert!(col.days.is_empty());
    }
}

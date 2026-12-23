//! The left column of the homelab dashboard: Twydo tasks as a view model.
//!
//! Like Twydo's Next 7 Days view: open tasks only, in up to three sections
//! that follow each other: Zaległe, Dziś (with times) and Wkrótce, the rest of
//! the week (with relative days). Empty sections are left out; with none at
//! all the column shows a picture: a coffee mug in the morning, a sloth in a
//! hammock from noon. During an outage through midnight the
//! same sections are rebuilt from the snapshot's due days against today, without
//! Zaległe. Titles take one or two lines, decided by measuring them.

use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;

use crate::measure::{lines, text_width};
use crate::text;
use crate::twydo::{TaskRow, TwydoSnapshot};

/// How often Twydo is polled.
pub const TWYDO_EVERY: Duration = Duration::from_secs(5 * 60);
/// Older than this, the tasks carry a "stan na" note.
pub const TWYDO_STALE_AFTER: chrono::Duration = chrono::Duration::minutes(10);

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct TaskColumn {
    pub note: Option<String>,
    /// Top to bottom; only sections with something to show.
    pub sections: Vec<Section>,
    /// The picture and its line, set when there is no section at all:
    /// nothing overdue and nothing due in the next seven days. Never during
    /// an outage through midnight, whose list cannot tell.
    pub free: Option<FreeWeek>,
}

/// What a free week shows instead of tasks.
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
pub struct FreeWeek {
    /// The drawing, `templates/pictures/<picture>.html`, and its CSS class.
    pub picture: &'static str,
    pub text: &'static str,
}

/// Coffee before noon, the sloth in a hammock from then on.
fn free_week(now: DateTime<Tz>) -> FreeWeek {
    if now.hour() < 12 {
        FreeWeek {
            picture: "coffee",
            text: text::FREE_MORNING,
        }
    } else {
        FreeWeek {
            picture: "sloth",
            text: text::FREE_AFTERNOON,
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub count: Option<String>,
    pub rows: Vec<Row>,
    pub more: Option<String>,
    /// Zaległe: a black header, and labels as black tags.
    pub overdue: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub right: Option<String>,
    /// A repeating task: the repeat icon before the label.
    pub repeats: bool,
    pub two_lines: bool,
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

// Mirrored by the template (`templates/homelab.html`).
/// Column height under the shared header: 480 − header − 2 × 12px `.L` padding.
pub(crate) const COLUMN_PX: u32 = 480 - tablica_core::header::HEADER_PX - 24;
pub(crate) const HEADER_PX: u32 = 32;
pub(crate) const ROW_PX: u32 = 32;
pub(crate) const ROW2_PX: u32 = 56;
pub(crate) const MORE_PX: u32 = 24;
pub(crate) const NOTE_PX: u32 = 20;
#[cfg(test)]
pub(crate) const COFFEE_PX: u32 = 231;
#[cfg(test)]
pub(crate) const SLOTH_PX: u32 = 221;
pub(crate) const TITLE_FONT: f32 = 21.0;
pub(crate) const LABEL_FONT: f32 = 17.0;
pub(crate) const LABEL_WEIGHT: f32 = 600.0;
/// `.L` content width beside the right column: 450 − 2 × 22px padding.
pub(crate) const SPLIT_W: f32 = 406.0;
pub(crate) const FULL_W: f32 = 756.0;
pub(crate) const GAP: f32 = 10.0;
pub(crate) const LABEL_PAD: f32 = 8.0;
/// An overdue row's label is a black tag (`.tm.od`): 14px, weight 700,
/// 7px padding each side.
pub(crate) const PILL_FONT: f32 = 14.0;
pub(crate) const PILL_WEIGHT: f32 = 700.0;
pub(crate) const PILL_PAD: f32 = 14.0;
pub(crate) const BOX: f32 = 18.0;
/// The repeat icon (`.rp`), after the title and before the label.
pub(crate) const REPEAT_W: f32 = 18.0;
const OVERDUE_MAX_ROWS: usize = 3;
/// The last day shown is today + `WEEK_DAYS` − 1, as in Twydo's Next 7 Days.
const WEEK_DAYS: i64 = 7;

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

/// The width a row's title gets: the row minus the checkbox and the gap,
/// with the repeat icon another gap and the icon, and with a right label
/// another gap, the label's padding and the label.
/// `pill`: the label is an overdue row's black tag, measured in its style.
pub(crate) fn title_width(full: bool, right: Option<&str>, pill: bool, repeats: bool) -> f32 {
    let width = if full { FULL_W } else { SPLIT_W };
    width
        - BOX
        - GAP
        - if repeats { GAP + REPEAT_W } else { 0.0 }
        - right.map_or(0.0, |r| {
            if pill {
                GAP + PILL_PAD + text_width(r, PILL_FONT, PILL_WEIGHT)
            } else {
                GAP + LABEL_PAD + text_width(r, LABEL_FONT, LABEL_WEIGHT)
            }
        })
}

/// `two_lines` is settled by `section`, which knows the row's layout.
fn to_row(t: &TaskRow) -> Row {
    Row {
        title: t.title.clone(),
        right: due_time(&t.due).map(text::hhmm),
        repeats: t.repeats,
        two_lines: false,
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
                2..=6 => Some(text::days_ago(age)),
                7.. => on(age).map(text::dd_mm),
                _ => None,
            }
        }
        _ => None,
    };
    row
}

/// `overdue`: the rows' labels are black tags (Zaległe).
fn section(title: String, mut rows: Vec<Row>, full: bool, overdue: bool) -> Section {
    for r in &mut rows {
        let width = title_width(full, r.right.as_deref(), overdue, r.repeats);
        r.two_lines = lines(&r.title, TITLE_FONT, width) == 2;
    }
    Section {
        title,
        count: None,
        rows,
        more: None,
        overdue,
    }
}

pub(crate) fn row_px(r: &Row) -> u32 {
    if r.two_lines { ROW2_PX } else { ROW_PX }
}

fn section_px(s: &Section) -> u32 {
    HEADER_PX + s.rows.iter().map(row_px).sum::<u32>() + if s.more.is_some() { MORE_PX } else { 0 }
}

#[cfg(test)]
/// The height the column occupies under the template's row heights.
pub(crate) fn column_px(col: &TaskColumn) -> u32 {
    col.sections.iter().map(section_px).sum::<u32>()
        + if col.note.is_some() { NOTE_PX } else { 0 }
        + match col.free.map(|f| f.picture) {
            Some("coffee") => COFFEE_PX,
            Some(_) => SLOTH_PX,
            None => 0,
        }
}

/// A section being fitted, with how many of its rows are hidden.
struct Fit {
    sec: Section,
    hidden: usize,
}

impl Fit {
    fn new(sec: Section) -> Self {
        Fit { sec, hidden: 0 }
    }

    fn px(&self) -> u32 {
        section_px(&self.sec)
    }

    fn hide_last(&mut self) {
        self.sec.rows.pop();
        self.hidden += 1;
        self.sec.more = Some(text::more(self.hidden));
    }
}

/// The section with the most visible rows, more than `min`; ties go to the
/// later section.
fn longest(fits: &[Fit], min: usize) -> Option<usize> {
    fits.iter()
        .enumerate()
        .filter(|(_, f)| f.sec.rows.len() > min)
        .max_by_key(|(i, f)| (f.sec.rows.len(), *i))
        .map(|(i, _)| i)
}

fn fits_px(fits: &[Fit]) -> u32 {
    fits.iter().map(Fit::px).sum()
}

/// Cuts the longest section, keeping one row each, then down to bare
/// `+N więcej`, until the sections fit `limit`.
fn fit(fits: &mut [Fit], limit: u32) {
    for keep in [1, 0] {
        while fits_px(fits) > limit {
            match longest(fits, keep) {
                Some(i) => fits[i].hide_last(),
                None => break,
            }
        }
    }
}

pub fn build_tasks(
    snapshot: Option<&Stamped<TwydoSnapshot>>,
    now: DateTime<Tz>,
    full: bool,
) -> TaskColumn {
    build_with_budget(snapshot, now, COLUMN_PX, full)
}

fn build_with_budget(
    snapshot: Option<&Stamped<TwydoSnapshot>>,
    now: DateTime<Tz>,
    budget: u32,
    full: bool,
) -> TaskColumn {
    let render_date = now.date_naive();
    let mut col = TaskColumn {
        note: None,
        sections: Vec::new(),
        free: None,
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

    // In an outage the snapshot's "today" is past: its sections are rebuilt
    // against the render date, and its overdue tasks, which may since be done,
    // are left out.
    let mut fits = if earlier_day {
        week_sections(snap, render_date, false, full)
    } else {
        week_sections(snap, snap.today, true, full)
    };
    fits.retain(|f| !f.sec.rows.is_empty());
    // An outage list leaves out overdue tasks and those whose day has passed,
    // so an empty one does not mean a free week: no picture then, only the note.
    if fits.is_empty() {
        col.free = (!earlier_day).then(|| free_week(now));
        return col;
    }
    let note = if col.note.is_some() { NOTE_PX } else { 0 };
    fit(&mut fits, budget.saturating_sub(note));
    col.sections = fits.into_iter().map(|f| f.sec).collect();
    col
}

/// Every task of the snapshot's week with its due day: the day sections by
/// their place, the rest by their due date. In date order.
fn dated(snap: &TwydoSnapshot) -> Vec<(&TaskRow, NaiveDate)> {
    let mut out: Vec<(&TaskRow, NaiveDate)> = Vec::new();
    for (i, open) in snap.days.iter().enumerate() {
        let day = snap.today + chrono::Duration::days(i as i64);
        out.extend(open.iter().map(|t| (t, day)));
    }
    out.extend(snap.upcoming.iter().filter_map(|t| Some((t, t.due_date?))));
    // Stable: a day keeps Twydo's order.
    out.sort_by_key(|(_, day)| *day);
    out
}

/// Zaległe (with `overdue`), Dziś, then Wkrótce: from the day after `today`
/// to the week's last day.
fn week_sections(snap: &TwydoSnapshot, today: NaiveDate, overdue: bool, full: bool) -> Vec<Fit> {
    let mut fits = Vec::new();

    if overdue {
        let rows: Vec<Row> = snap
            .overdue
            .iter()
            .take(OVERDUE_MAX_ROWS)
            .map(|t| overdue_row(t, snap.today))
            .collect();
        let mut f = Fit::new(section(text::OVERDUE_HEADER.to_string(), rows, full, true));
        // The total, hidden rows included; fitting never changes it.
        f.sec.count = Some(snap.overdue.len().to_string());
        f.hidden = snap.overdue.len().saturating_sub(OVERDUE_MAX_ROWS);
        f.sec.more = (f.hidden > 0).then(|| text::more(f.hidden));
        fits.push(f);
    }

    let dated = dated(snap);
    let rows = dated
        .iter()
        .filter(|(_, day)| *day == today)
        .map(|(t, _)| to_row(t))
        .collect();
    fits.push(Fit::new(section(
        text::TODAY_HEADER.to_string(),
        rows,
        full,
        false,
    )));

    // Wkrótce: each row labelled with its day only (no time).
    let last = today + chrono::Duration::days(WEEK_DAYS - 1);
    let rows = dated
        .iter()
        .filter(|(_, day)| *day > today && *day <= last)
        .map(|(t, day)| Row {
            right: Some(text::relative_day(*day, today)),
            ..to_row(t)
        })
        .collect();
    fits.push(Fit::new(section(
        text::UPCOMING_HEADER.to_string(),
        rows,
        full,
        false,
    )));
    fits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::lines;
    use crate::test_support::{sample_twydo, task, task_on};
    use crate::twydo::TaskKind;
    use chrono::TimeZone;
    use chrono_tz::Europe::Warsaw;

    /// 90 characters: two lines in every layout.
    const LONG: &str = "Zadzwonić do hydraulika w sprawie cieknącego zaworu pod zlewem w łazience na górze, pilnie";

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Tz> {
        Warsaw.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn sunday() -> DateTime<Tz> {
        at(2026, 11, 29, 13, 45)
    }

    fn monday() -> DateTime<Tz> {
        at(2026, 11, 30, 8, 0)
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn t(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }

    /// `n` open one-line tasks.
    fn rows(n: usize, prefix: &str) -> Vec<TaskRow> {
        (0..n)
            .map(|i| {
                task(
                    &format!("{prefix}{i}"),
                    &format!("{prefix} zadanie {i}"),
                    TaskKind::Task,
                    Some("Today"),
                    false,
                )
            })
            .collect()
    }

    /// `n` open tasks whose titles take two lines.
    fn long_rows(n: usize, prefix: &str) -> Vec<TaskRow> {
        (0..n)
            .map(|i| {
                task(
                    &format!("{prefix}{i}"),
                    LONG,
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

    /// Nothing overdue, done or due.
    fn empty(now: DateTime<Tz>) -> Stamped<TwydoSnapshot> {
        snap(now, |s| {
            s.overdue.clear();
            s.days = Default::default();
            s.upcoming.clear();
        })
    }

    fn stale(s: &mut Stamped<TwydoSnapshot>, now: DateTime<Tz>) {
        s.fetched_at = (now - chrono::Duration::hours(2)).with_timezone(&Utc);
    }

    fn split(s: &Stamped<TwydoSnapshot>, now: DateTime<Tz>) -> TaskColumn {
        build_tasks(Some(s), now, false)
    }

    /// Room for every row, for tests about content rather than fitting.
    fn roomy(s: &Stamped<TwydoSnapshot>, now: DateTime<Tz>) -> TaskColumn {
        build_with_budget(Some(s), now, 2000, false)
    }

    fn titles(col: &TaskColumn) -> Vec<&str> {
        col.sections.iter().map(|s| s.title.as_str()).collect()
    }

    fn sec<'a>(col: &'a TaskColumn, title: &str) -> &'a Section {
        col.sections
            .iter()
            .find(|s| s.title == title)
            .unwrap_or_else(|| panic!("no {title} in {:?}", titles(col)))
    }

    fn counts(col: &TaskColumn) -> Vec<usize> {
        col.sections.iter().map(|s| s.rows.len()).collect()
    }

    fn assert_fits(col: &TaskColumn, budget: u32) {
        assert!(column_px(col) <= budget, "{} px > {budget}", column_px(col));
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
        assert_eq!(sec(&split(&s, now), "Dziś").rows[0].right, None);
    }

    #[test]
    fn sections_follow_the_week() {
        let col = split(&sample_twydo(sunday()), sunday());
        assert_eq!(titles(&col), ["Zaległe", "Dziś", "Wkrótce"]);
        assert!(col.sections[0].overdue);
        assert!(col.sections[1..].iter().all(|s| !s.overdue));
        assert_eq!(col.sections[0].count.as_deref(), Some("1"));
        assert!(col.sections[1..].iter().all(|s| s.count.is_none()));
        assert_eq!(col.note, None);
        assert_eq!(col.free, None);
        // Dziś: the time where a task has one, else nothing.
        let dzis: Vec<_> = sec(&col, "Dziś")
            .rows
            .iter()
            .map(|r| r.right.as_deref())
            .collect();
        assert_eq!(dzis, [Some("18:00"), None]);
        // Wkrótce: the day only, never the time ("Tomorrow 10:00").
        let wk: Vec<_> = sec(&col, "Wkrótce")
            .rows
            .iter()
            .map(|r| (r.title.as_str(), r.right.as_deref()))
            .collect();
        assert_eq!(
            wk,
            [
                ("Wystawić fakturę", Some("jutro")),
                ("Zamówić kawę", Some("jutro")),
                ("Miesięczny bilans", Some("pojutrze"))
            ]
        );
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn empty_sections_are_left_out() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue.clear();
            s.days[0].clear();
        });
        let col = split(&s, now);
        assert_eq!(titles(&col), ["Wkrótce"]);
        assert_eq!(col.free, None);
        let s = snap(now, |s| s.days = Default::default());
        let col = split(&s, now);
        assert_eq!(titles(&col), ["Zaległe"]);
        assert_eq!(col.free, None);
    }

    #[test]
    fn repeats_carries_through() {
        let now = sunday();
        let s = snap(now, |s| s.days[0][1].repeats = true);
        let col = split(&s, now);
        let reps: Vec<_> = sec(&col, "Dziś").rows.iter().map(|r| r.repeats).collect();
        assert_eq!(reps, [false, true]);
    }

    #[test]
    fn repeats_in_every_section() {
        let now = monday();
        let s = snap(now, |s| {
            s.overdue[0].repeats = true;
            s.days[1][0].repeats = true;
            s.upcoming = vec![TaskRow {
                repeats: true,
                ..task_on("u", "Przegląd", d(2026, 12, 4))
            }];
        });
        let col = roomy(&s, now);
        assert!(sec(&col, "Zaległe").rows[0].repeats);
        let wk: Vec<_> = sec(&col, "Wkrótce")
            .rows
            .iter()
            .map(|r| r.repeats)
            .collect();
        // The sample's "Miesięczny bilans" (pojutrze) repeats too.
        assert_eq!(wk, [true, false, true, true]);
    }

    #[test]
    fn repeat_icon_narrows_title() {
        for full in [false, true] {
            let mut title = String::from("Zadzwonić");
            let mut n = 0;
            while !(lines(&title, TITLE_FONT, title_width(full, None, false, false)) == 1
                && lines(&title, TITLE_FONT, title_width(full, None, false, true)) == 2)
            {
                n += 1;
                assert!(n < 200, "no title fits between the widths (full: {full})");
                title.push_str(if n % 2 == 0 { " do" } else { " i" });
            }
            let now = sunday();
            let s = snap(now, |s| {
                s.days[0] = vec![
                    task("a", &title, TaskKind::Task, Some("Today"), false),
                    task("b", &title, TaskKind::Task, Some("Today"), false),
                ];
                s.days[0][0].repeats = true;
            });
            let col = build_with_budget(Some(&s), now, 2000, full);
            let dzis = sec(&col, "Dziś");
            assert!(dzis.rows[0].two_lines, "full: {full}");
            assert!(!dzis.rows[1].two_lines, "full: {full}");
        }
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
        let col = roomy(&s, now);
        let right: Vec<_> = col.sections[0]
            .rows
            .iter()
            .map(|r| r.right.as_deref())
            .collect();
        assert_eq!(right, [Some("09:00"), Some("wczoraj"), Some("2 dni temu")]);

        let s = snap(now, |s| {
            s.overdue = vec![
                task("a", "A", TaskKind::Task, Some("Today"), false),
                task("b", "B", TaskKind::Task, Some("8 days ago 10:00"), false),
                task("c", "C", TaskKind::Task, Some("Fri"), false),
            ];
        });
        let col = roomy(&s, now);
        let right: Vec<_> = col.sections[0]
            .rows
            .iter()
            .map(|r| r.right.as_deref())
            .collect();
        assert_eq!(right, [Some("dziś"), Some("21.11"), None]);
    }

    #[test]
    fn overdue_capped_at_three() {
        let now = sunday();
        let mut s = empty(now);
        s.data.overdue = rows(5, "o");
        let col = roomy(&s, now);
        let od = sec(&col, "Zaległe");
        assert_eq!(od.rows.len(), 3);
        assert_eq!(od.more.as_deref(), Some("+2 więcej"));
        assert_eq!(od.count.as_deref(), Some("5"));
    }

    #[test]
    fn long_title_takes_two_lines() {
        let now = sunday();
        let s = snap(now, |s| s.days[0] = long_rows(1, "a"));
        let col = split(&s, now);
        let row = &sec(&col, "Dziś").rows[0];
        assert!(row.two_lines);
        assert_eq!(row_px(row), ROW2_PX);
        assert!(!sec(&col, "Wkrótce").rows[0].two_lines);
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn right_label_narrows_title() {
        for full in [false, true] {
            let mut title = String::from("Zadzwonić");
            let mut n = 0;
            while !(lines(&title, TITLE_FONT, title_width(full, None, false, false)) == 1
                && lines(
                    &title,
                    TITLE_FONT,
                    title_width(full, Some("18:00"), false, false),
                ) == 2)
            {
                n += 1;
                assert!(n < 200, "no title fits between the widths (full: {full})");
                title.push_str(if n % 2 == 0 { " do" } else { " pana" });
            }
            let now = sunday();
            let s = snap(now, |s| {
                s.days[0] = vec![
                    task("a", &title, TaskKind::Task, Some("Today 18:00"), false),
                    task("b", &title, TaskKind::Task, Some("Today"), false),
                ];
            });
            let col = build_with_budget(Some(&s), now, 2000, full);
            assert!(sec(&col, "Dziś").rows[0].two_lines, "full: {full}");
            assert!(!sec(&col, "Dziś").rows[1].two_lines, "full: {full}");
        }
    }

    #[test]
    fn full_layout_fits_longer_titles() {
        let title = "Przejrzeć umowę najmu i odpisać właścicielowi o zwrot kaucji";
        assert_eq!(title.chars().count(), 60);
        let now = sunday();
        let s = snap(now, |s| {
            s.days[1] = vec![task("t", title, TaskKind::Task, Some("Tomorrow"), false)];
        });
        assert!(sec(&build_tasks(Some(&s), now, false), "Wkrótce").rows[0].two_lines);
        assert!(!sec(&build_tasks(Some(&s), now, true), "Wkrótce").rows[0].two_lines);
    }

    #[test]
    fn wkrotce_holds_the_rest_of_the_week() {
        let now = monday();
        let s = snap(now, |s| {
            s.upcoming = vec![
                task_on("u1", "Przegląd auta", d(2026, 12, 3)),
                task_on("u2", "Odnowić domenę", d(2026, 12, 6)),
                task_on("u3", "Za tydzień", d(2026, 12, 7)),
                task_on("u4", "Urodziny", d(2026, 12, 15)),
            ];
        });
        let col = roomy(&s, now);
        assert_eq!(titles(&col), ["Zaległe", "Dziś", "Wkrótce"]);
        let wk = sec(&col, "Wkrótce");
        let rows: Vec<_> = wk
            .rows
            .iter()
            .map(|r| (r.title.as_str(), r.right.as_deref()))
            .collect();
        // Tomorrow, the day after, then the upcoming rows up to day 6.
        assert_eq!(
            rows,
            [
                ("Wystawić fakturę", Some("jutro")),
                ("Zamówić kawę", Some("jutro")),
                ("Miesięczny bilans", Some("pojutrze")),
                ("Przegląd auta", Some("cz. 03.12")),
                ("Odnowić domenę", Some("nd. 06.12"))
            ]
        );
        assert!(wk.count.is_none() && wk.more.is_none());
    }

    #[test]
    fn coffee_then_sloth_when_the_week_is_empty() {
        for (h, m, picture, line) in [
            (0, 0, "coffee", "Możesz iść na kawę."),
            (11, 59, "coffee", "Możesz iść na kawę."),
            (12, 0, "sloth", "Nic nie musisz."),
            (23, 59, "sloth", "Nic nie musisz."),
        ] {
            let now = at(2026, 11, 30, h, m);
            let mut s = empty(now);
            // Due beyond the week: does not count.
            s.data.upcoming = vec![task_on("u", "Urodziny", d(2026, 12, 7))];
            let col = split(&s, now);
            assert!(col.sections.is_empty());
            let free = col.free.expect("a picture");
            assert_eq!((free.picture, free.text), (picture, line), "{h}:{m}");
            assert_fits(&col, COLUMN_PX);
        }
    }

    #[test]
    fn no_picture_with_anything_in_the_week() {
        let now = monday();
        let mut s = empty(now);
        s.data.upcoming = vec![task_on("u", "Przegląd", d(2026, 12, 6))];
        assert_eq!(split(&s, now).free, None);
        let mut s = empty(now);
        s.data.overdue = rows(1, "o");
        assert_eq!(split(&s, now).free, None);
    }

    #[test]
    fn overflow_cuts_the_longest_section_first() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = rows(2, "o");
            s.days = [rows(3, "a"), rows(10, "b"), rows(2, "c")];
        });
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        assert_eq!(counts(&col)[..2], [2, 3]);
        let wk = sec(&col, "Wkrótce");
        assert!(wk.rows.len() < 12);
        assert_eq!(total_of(wk), 12);
        assert!(col.sections.iter().filter(|s| s.more.is_some()).count() == 1);
    }

    #[test]
    fn heavy_load_fits_the_column() {
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = rows(6, "o");
            s.days = [rows(12, "a"), long_rows(12, "b"), rows(12, "c")];
            s.upcoming = (0..4)
                .map(|i| task_on(&format!("u{i}"), "Później", d(2026, 12, 2 + i)))
                .collect();
        });
        stale(&mut s, now);
        let col = split(&s, now);
        assert!(col.note.is_some());
        assert_fits(&col, COLUMN_PX);
        let totals: Vec<_> = col.sections.iter().map(total_of).collect();
        assert_eq!(totals, [6, 12, 28]);
        assert!(col.sections.iter().all(|s| s.more.is_some()));
    }

    #[test]
    fn extreme_load_leaves_bare_more_lines() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = rows(5, "o");
            s.days = [rows(8, "a"), rows(8, "b"), rows(8, "c")];
        });
        let col = build_with_budget(Some(&s), now, 180, false);
        assert_fits(&col, 180);
        assert_eq!(col.sections.len(), 3);
        assert!(col.sections.iter().all(|s| s.more.is_some()));
        assert_eq!(total_of(&col.sections[1]), 8);
        assert_eq!(total_of(&col.sections[2]), 16);
    }

    #[test]
    fn stale_note_after_ten_minutes() {
        let fetched = sunday();
        let s = sample_twydo(fetched);
        assert_eq!(split(&s, fetched).note, None);
        let ten = fetched + chrono::Duration::minutes(10);
        assert_eq!(split(&s, ten).note, None);
        let later = fetched + chrono::Duration::minutes(11);
        assert_eq!(
            split(&s, later).note.as_deref(),
            Some("Zadania: stan na 13:45")
        );
    }

    /// `(title, label)` of a section's rows.
    fn labelled<'a>(col: &'a TaskColumn, title: &str) -> Vec<(&'a str, Option<&'a str>)> {
        sec(col, title)
            .rows
            .iter()
            .map(|r| (r.title.as_str(), r.right.as_deref()))
            .collect()
    }

    #[test]
    fn outage_rebuilds_the_sections_against_today() {
        // Fetched Sunday night, drawn Monday morning: Sunday's tasks have
        // passed, Monday's are Dziś (with times), Tuesday's are jutro.
        let fetched = at(2026, 11, 29, 23, 40);
        let s = sample_twydo(fetched);
        let col = split(&s, at(2026, 11, 30, 7, 0));
        assert_eq!(titles(&col), ["Dziś", "Wkrótce"]);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 29.11 23:40"));
        assert_eq!(
            labelled(&col, "Dziś"),
            [("Wystawić fakturę", Some("10:00")), ("Zamówić kawę", None)]
        );
        assert_eq!(
            labelled(&col, "Wkrótce"),
            [("Miesięczny bilans", Some("jutro"))]
        );
        assert_eq!(col.free, None);
    }

    #[test]
    fn outage_leaves_out_overdue_tasks() {
        // The sample has an overdue task; it may since be done.
        let s = sample_twydo(at(2026, 11, 28, 20, 0));
        assert!(!s.data.overdue.is_empty());
        let col = split(&s, sunday());
        assert_eq!(titles(&col), ["Dziś", "Wkrótce"]);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 28.11 20:00"));
        assert_eq!(sec(&col, "Dziś").rows.len(), 2);
    }

    #[test]
    fn outage_keeps_the_rest_of_the_week() {
        // The snapshot's next7_days rows still count, labelled against today.
        let fetched = at(2026, 11, 29, 23, 40);
        let s = snap(fetched, |s| {
            s.upcoming = vec![
                task_on("u1", "Przegląd auta", d(2026, 12, 2)),
                task_on("u2", "Odnowić domenę", d(2026, 12, 4)),
            ];
        });
        let col = roomy(&s, at(2026, 11, 30, 7, 0));
        assert_eq!(
            labelled(&col, "Wkrótce"),
            [
                ("Miesięczny bilans", Some("jutro")),
                ("Przegląd auta", Some("pojutrze")),
                ("Odnowić domenę", Some("pt. 04.12"))
            ]
        );
    }

    #[test]
    fn outage_fits_two_line_rows() {
        let fetched = at(2026, 11, 29, 23, 40);
        let s = snap(fetched, |s| {
            s.days = [rows(3, "a"), long_rows(9, "b"), rows(9, "c")];
        });
        let col = split(&s, at(2026, 11, 30, 7, 0));
        assert_fits(&col, COLUMN_PX);
        assert!(sec(&col, "Dziś").rows.iter().all(|r| r.two_lines));
        assert_eq!(total_of(sec(&col, "Dziś")), 9);
        assert_eq!(total_of(sec(&col, "Wkrótce")), 9);
    }

    #[test]
    fn outage_never_shows_the_mug() {
        // Nothing left from the render date on, but the snapshot holds an
        // overdue task that the outage list leaves out.
        let fetched = at(2026, 11, 29, 23, 40);
        let s = snap(fetched, |s| {
            s.days[1].clear();
            s.days[2].clear();
        });
        assert!(!s.data.overdue.is_empty());
        let col = split(&s, at(2026, 12, 1, 7, 0));
        assert!(col.sections.is_empty(), "{:?}", titles(&col));
        assert_eq!(col.free, None);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 29.11 23:40"));
    }

    #[test]
    fn cold_start_shows_no_data() {
        let col = build_tasks(None, sunday(), false);
        assert_eq!(col.note.as_deref(), Some("Zadania: brak danych"));
        assert!(col.sections.is_empty());
        assert_eq!(col.free, None);
    }

    #[test]
    fn overdue_pill_label_is_measured_in_its_own_style() {
        for full in [false, true] {
            let width = if full { FULL_W } else { SPLIT_W };
            let pill =
                width - BOX - GAP - (GAP + PILL_PAD + text_width("pt", PILL_FONT, PILL_WEIGHT));
            assert_eq!(title_width(full, Some("pt"), true, false), pill);
            let plain =
                width - BOX - GAP - (GAP + LABEL_PAD + text_width("pt", LABEL_FONT, LABEL_WEIGHT));
            assert_eq!(title_width(full, Some("pt"), false, false), plain);
        }
        // An overdue row's lines come from the pill's width: find a title whose
        // line count differs between the two label styles, then build it.
        let now = sunday();
        let mut s = sample_twydo(now);
        let col = split(&s, now);
        assert_eq!(col.sections[0].rows[0].right.as_deref(), Some("2 dni temu"));
        let (pill, plain) = (
            title_width(false, Some("2 dni temu"), true, false),
            title_width(false, Some("2 dni temu"), false, false),
        );
        let words = [
            "a", "i", "z", "do", "na", "co", "tym", "pana", "pieca", "sprawie",
        ];
        let title = (0..100_000u32)
            .map(|mut n| {
                let mut t = "Zadzwonić".to_string();
                while n > 0 {
                    t.push(' ');
                    t.push_str(words[(n % 10) as usize]);
                    n /= 10;
                }
                t
            })
            .find(|t| lines(t, TITLE_FONT, pill) != lines(t, TITLE_FONT, plain))
            .expect("a title between the two widths");
        s.data.overdue[0].title = title.clone();
        let r = split(&s, now).sections[0].rows[0].clone();
        assert_eq!(r.title, title);
        assert_eq!(r.two_lines, lines(&title, TITLE_FONT, pill) == 2, "{title}");
    }
}

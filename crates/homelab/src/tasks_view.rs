//! The left column of the homelab dashboard: Twydo tasks as a view model.
//!
//! Normally the column has two halves under the date: a top block of roomy
//! rows (Zaległe and Dziś) and a bottom block of compact rows (the next two
//! days). During an outage through midnight it falls back to one list of
//! compact rows. Titles take one or two lines, decided by measuring them.

use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;

use crate::measure::{lines, text_width};
use crate::text;
use crate::twydo::{TaskKind, TaskRow, TwydoSnapshot};

/// How often Twydo is polled.
pub const TWYDO_EVERY: Duration = Duration::from_secs(5 * 60);
/// Older than this, the tasks carry a "stan na" note.
pub const TWYDO_STALE_AFTER: chrono::Duration = chrono::Duration::minutes(10);

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct TaskColumn {
    pub note: Option<String>,
    pub overdue: Option<Section>,
    /// Dziś, roomy. `None` in outage mode, where `days` starts with today.
    pub today: Option<Section>,
    /// Set when Dziś has neither open rows nor rows completed today.
    pub empty_today: Option<EmptyToday>,
    /// Compact days: the bottom half, or every remaining day in outage mode.
    pub days: Vec<Section>,
    /// The height of the top block (Zaległe and Dziś); `0` in outage mode.
    pub top_px: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub count: Option<String>,
    pub rows: Vec<Row>,
    pub more: Option<String>,
    pub empty: bool,
    pub roomy: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Row {
    pub title: String,
    pub right: Option<String>,
    pub done: bool,
    pub square: bool,
    pub two_lines: bool,
}

/// Dziś with nothing on it: the mug when it fits, otherwise the text alone.
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
pub struct EmptyToday {
    pub mug: bool,
    /// The line under the mug, or alone.
    pub text: &'static str,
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
const COLUMN_PX: u32 = 480 - tablica_core::header::HEADER_PX - 24;
pub(crate) const HEADER_PX: u32 = 32;
pub(crate) const ROW_PX: u32 = 32;
pub(crate) const ROW2_PX: u32 = 56;
pub(crate) const ROOMY_PX: u32 = 40;
pub(crate) const ROOMY2_PX: u32 = 68;
pub(crate) const MORE_PX: u32 = 24;
pub(crate) const NOTE_PX: u32 = 20;
pub(crate) const MUG_PX: u32 = 120;
pub(crate) const TITLE_FONT: f32 = 21.0;
pub(crate) const ROOMY_FONT: f32 = 23.0;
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
pub(crate) const ROOMY_BOX: f32 = 22.0;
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

/// The width a row's title gets: the row minus the checkbox, the gap and,
/// with a right label, another gap, the label's padding and the label.
/// `pill`: the label is an overdue row's black tag, measured in its style.
pub(crate) fn title_width(full: bool, roomy: bool, right: Option<&str>, pill: bool) -> f32 {
    let width = if full { FULL_W } else { SPLIT_W };
    let checkbox = if roomy { ROOMY_BOX } else { BOX };
    width
        - checkbox
        - GAP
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
        done: t.completed,
        square: t.kind != TaskKind::Task,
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
                2..=6 => on(age).map(|d| text::weekday_short2(d).to_string()),
                7.. => on(age).map(text::dd_mm),
                _ => None,
            }
        }
        _ => None,
    };
    row
}

fn section(title: String, rows: Vec<Row>, roomy: bool, full: bool) -> Section {
    labeled_section(title, rows, roomy, full, false)
}

/// `pill`: the rows' labels are black tags (Zaległe).
fn labeled_section(
    title: String,
    mut rows: Vec<Row>,
    roomy: bool,
    full: bool,
    pill: bool,
) -> Section {
    let font = if roomy { ROOMY_FONT } else { TITLE_FONT };
    for r in &mut rows {
        let width = title_width(full, roomy, r.right.as_deref(), pill);
        r.two_lines = lines(&r.title, font, width) == 2;
    }
    Section {
        title,
        count: None,
        empty: rows.is_empty(),
        rows,
        more: None,
        roomy,
    }
}

pub(crate) fn row_px(r: &Row, roomy: bool) -> u32 {
    match (roomy, r.two_lines) {
        (false, false) => ROW_PX,
        (false, true) => ROW2_PX,
        (true, false) => ROOMY_PX,
        (true, true) => ROOMY2_PX,
    }
}

fn section_px(s: &Section) -> u32 {
    let body = if s.empty {
        if s.roomy { ROOMY_PX } else { ROW_PX }
    } else {
        s.rows.iter().map(|r| row_px(r, s.roomy)).sum()
    };
    HEADER_PX + body + if s.more.is_some() { MORE_PX } else { 0 }
}

#[cfg(test)]
fn empty_today_px(e: Option<EmptyToday>) -> u32 {
    match e {
        None => 0,
        Some(EmptyToday { mug: true, .. }) => MUG_PX,
        Some(EmptyToday { mug: false, .. }) => ROOMY_PX,
    }
}

#[cfg(test)]
/// The content height of the top block: Zaległe, Dziś and an empty Dziś's body.
pub(crate) fn top_content_px(col: &TaskColumn) -> u32 {
    col.overdue
        .iter()
        .chain(&col.today)
        .map(section_px)
        .sum::<u32>()
        + empty_today_px(col.empty_today)
}

#[cfg(test)]
/// The height the column occupies under the template's row heights: both
/// halves and the note.
pub(crate) fn column_px(col: &TaskColumn) -> u32 {
    top_content_px(col)
        + col.days.iter().map(section_px).sum::<u32>()
        + if col.note.is_some() { NOTE_PX } else { 0 }
}

/// A section being fitted, with how many of its rows are hidden.
#[derive(Clone)]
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
        self.sec.empty = false;
    }

    /// Hides rows from the end while `over` and more than `keep` remain.
    fn cut_to(&mut self, keep: usize, over: impl Fn(&Self) -> bool) {
        while self.sec.rows.len() > keep && over(self) {
            self.hide_last();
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
        overdue: None,
        today: None,
        empty_today: None,
        days: Vec::new(),
        top_px: 0,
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

    if earlier_day {
        build_outage(&mut col, snap, render_date, budget, full);
        return col;
    }

    let overdue = (!snap.overdue.is_empty()).then(|| {
        let rows: Vec<Row> = snap
            .overdue
            .iter()
            .take(OVERDUE_MAX_ROWS)
            .map(|t| overdue_row(t, snap.today))
            .collect();
        let mut f = Fit::new(labeled_section(
            text::OVERDUE_HEADER.to_string(),
            rows,
            true,
            full,
            true,
        ));
        // The total, hidden rows included; fitting never changes it.
        f.sec.count = Some(snap.overdue.len().to_string());
        f.hidden = snap.overdue.len().saturating_sub(OVERDUE_MAX_ROWS);
        f.sec.more = (f.hidden > 0).then(|| text::more(f.hidden));
        f
    });

    let mut rows: Vec<Row> = snap.days[0].iter().map(to_row).collect();
    rows.extend(snap.completed_today.iter().map(to_row));
    let empty_today = rows.is_empty();
    let mut today = section(text::TODAY_HEADER.to_string(), rows, true, full);
    // An empty Dziś shows its own body instead of the `—` row.
    today.empty = false;
    today.count = (!empty_today).then(|| {
        format!(
            "{}/{}",
            snap.completed_today.len(),
            snap.days[0].len() + snap.completed_today.len()
        )
    });

    let mut days: Vec<Fit> = snap.days[1..]
        .iter()
        .enumerate()
        .map(|(i, open)| {
            let title = match i {
                0 => text::TOMORROW_HEADER.to_string(),
                _ => text::weekday_long(snap.today + chrono::Duration::days(i as i64 + 1))
                    .to_string(),
            };
            Fit::new(section(
                title,
                open.iter().map(to_row).collect(),
                false,
                full,
            ))
        })
        .collect();

    // Nothing tomorrow or the day after: the bottom shows what is coming.
    if snap.days[1..].iter().all(Vec::is_empty) && !snap.upcoming.is_empty() {
        let rows: Vec<Row> = snap
            .upcoming
            .iter()
            .filter_map(|t| {
                let mut row = to_row(t);
                row.right = Some(text::upcoming_date(t.due_date?, snap.today));
                Some(row)
            })
            .collect();
        if !rows.is_empty() {
            days = vec![Fit::new(section(
                text::UPCOMING_HEADER.to_string(),
                rows,
                false,
                full,
            ))];
        }
    }

    fit_halves(
        &mut col,
        budget,
        Halves {
            overdue,
            today: Fit::new(today),
            empty_today,
            days,
        },
    );
    col
}

/// Outage mode: every remaining day of the snapshot as one compact list.
fn build_outage(
    col: &mut TaskColumn,
    snap: &TwydoSnapshot,
    render_date: NaiveDate,
    budget: u32,
    full: bool,
) {
    let mut days: Vec<Fit> = snap
        .days
        .iter()
        .enumerate()
        .filter_map(|(i, open)| {
            let date = snap.today + chrono::Duration::days(i as i64);
            let mut rows: Vec<Row> = open.iter().map(to_row).collect();
            if i == 0 {
                rows.extend(snap.completed_today.iter().map(to_row));
            }
            (date >= render_date)
                .then(|| Fit::new(section(text::abs_header(date), rows, false, full)))
        })
        .collect();
    let note = if col.note.is_some() { NOTE_PX } else { 0 };
    fit_days(&mut days, budget.saturating_sub(note));
    col.days = days.into_iter().map(|f| f.sec).collect();
}

/// The visible-row-longest day with more than `min` rows; ties go to the later day.
fn longest_day(days: &[Fit], min: usize) -> Option<usize> {
    days.iter()
        .enumerate()
        .filter(|(_, f)| f.sec.rows.len() > min)
        .max_by_key(|(i, f)| (f.sec.rows.len(), *i))
        .map(|(i, _)| i)
}

fn days_px(days: &[Fit]) -> u32 {
    days.iter().map(Fit::px).sum()
}

/// Every day's header with a bare `+N więcej`, or `—` for a day without rows.
fn days_min_px(days: &[Fit]) -> u32 {
    days.iter()
        .map(|f| {
            HEADER_PX
                + if f.sec.empty && f.hidden == 0 {
                    ROW_PX
                } else {
                    MORE_PX
                }
        })
        .sum()
}

/// Cuts the longest day, keeping one row each, then down to bare `+N więcej`,
/// until the days fit `limit`. Returns their height.
fn fit_days(days: &mut [Fit], limit: u32) -> u32 {
    for keep in [1, 0] {
        while days_px(days) > limit {
            match longest_day(days, keep) {
                Some(i) => days[i].hide_last(),
                None => break,
            }
        }
    }
    days_px(days)
}

/// The normal column's sections before fitting.
#[derive(Clone)]
struct Halves {
    overdue: Option<Fit>,
    today: Fit,
    empty_today: bool,
    days: Vec<Fit>,
}

fn shrink_overdue(od: &mut Option<Fit>) {
    if let Some(f) = od {
        f.cut_to(1, |_| true);
    }
}

fn fit_halves(col: &mut TaskColumn, budget: u32, mut input: Halves) {
    loop {
        let note_px = if col.note.is_some() { NOTE_PX } else { 0 };
        let avail = budget.saturating_sub(note_px);
        let Halves {
            mut overdue,
            mut today,
            empty_today,
            mut days,
        } = input.clone();

        // 1. Bottom: its half, or its minimum when that is more.
        let bottom_limit = (avail - avail / 2).max(days_min_px(&days));
        let bottom = fit_days(&mut days, bottom_limit);
        // 2. Top: whatever the bottom leaves.
        let top_px = avail.saturating_sub(bottom);

        let top = |od: &Option<Fit>, today: &Fit, body: u32| {
            od.as_ref().map_or(0, Fit::px) + today.px() + body
        };
        let over = |od: &Option<Fit>, today: &Fit, body: u32| top(od, today, body) > top_px;

        // An empty Dziś's body: the mug when it fits, Zaległe shrunk if need be.
        let mut mug = false;
        if empty_today {
            let mut shrunk = overdue.clone();
            shrink_overdue(&mut shrunk);
            if !over(&overdue, &today, MUG_PX) {
                mug = true;
            } else if !over(&shrunk, &today, MUG_PX) {
                overdue = shrunk;
                mug = true;
            }
        }
        let body = match (empty_today, mug) {
            (false, _) => 0,
            (true, true) => MUG_PX,
            (true, false) => ROOMY_PX,
        };

        // 3.1 Dziś down to one row, completed rows first (they are last).
        let od_px = overdue.as_ref().map_or(0, Fit::px);
        today.cut_to(1, |t| od_px + t.px() + body > top_px);
        // 3.2 Zaległe down to one row.
        if over(&overdue, &today, body) {
            shrink_overdue(&mut overdue);
        }
        // 3.3 Zaległe into the note.
        if over(&overdue, &today, body)
            && let Some(od) = overdue.take()
        {
            let extra = text::overdue_more(od.sec.rows.len() + od.hidden);
            col.note = Some(match col.note.take() {
                Some(note) => format!("{note} · {extra}"),
                None => extra,
            });
            // Fit both halves again without Zaległe: Dziś and the mug get
            // the space it leaves, and a new note takes its line first.
            input.overdue = None;
            continue;
        }
        // 3.4 Dziś down to a bare `+N więcej`.
        let od_px = overdue.as_ref().map_or(0, Fit::px);
        today.cut_to(0, |t| od_px + t.px() + body > top_px);

        col.overdue = overdue.map(|f| f.sec);
        col.today = Some(today.sec);
        col.empty_today = empty_today.then_some(EmptyToday {
            mug,
            text: text::EMPTY_TODAY,
        });
        col.days = days.into_iter().map(|f| f.sec).collect();
        col.top_px = top_px;
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::lines;
    use crate::test_support::{sample_twydo, task, task_on};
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

    fn day_counts(col: &TaskColumn) -> Vec<usize> {
        col.days.iter().map(|s| s.rows.len()).collect()
    }

    fn bottom_px(col: &TaskColumn) -> u32 {
        col.days.iter().map(section_px).sum()
    }

    fn today(col: &TaskColumn) -> &Section {
        col.today.as_ref().unwrap()
    }

    /// The column fits `budget`, and the top block's content fits `top_px`.
    fn assert_fits(col: &TaskColumn, budget: u32) {
        assert!(column_px(col) <= budget, "{} px > {budget}", column_px(col));
        if col.today.is_some() {
            let note = if col.note.is_some() { NOTE_PX } else { 0 };
            assert!(
                top_content_px(col) <= col.top_px,
                "top {} px > {}",
                top_content_px(col),
                col.top_px
            );
            assert_eq!(col.top_px + bottom_px(col) + note, budget);
        }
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

    fn more_text(n: usize) -> String {
        format!("+{n} więcej")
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
        let col = split(&s, now);
        assert_eq!(today(&col).rows[0].right, None);
    }

    #[test]
    fn sections_and_titles() {
        let col = split(&sample_twydo(sunday()), sunday());
        assert_eq!(today(&col).title, "Dziś");
        assert!(today(&col).roomy);
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Jutro", "Wtorek"]);
        assert!(col.days.iter().all(|s| !s.roomy));
        assert_eq!(col.overdue.as_ref().unwrap().title, "Zaległe");
        assert_eq!(col.overdue.as_ref().unwrap().count.as_deref(), Some("1"));
        assert_eq!(col.note, None);
        assert_eq!(col.empty_today, None);
        assert_eq!(today(&col).rows[0].right.as_deref(), Some("18:00"));
        assert!(col.days[1].rows[0].square);
        assert!(!col.days[0].rows[0].square);
        // The calm screenshot shows Dziś whole, the completed row included.
        assert_eq!(today(&col).rows.len(), 3);
        assert_eq!(today(&col).more, None);
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn dzis_count_includes_completed() {
        let col = split(&sample_twydo(sunday()), sunday());
        assert_eq!(today(&col).count.as_deref(), Some("1/3"));
        assert_eq!(col.days[0].count, None);
    }

    #[test]
    fn completed_rows_follow_open_rows_and_are_done() {
        let col = roomy(&sample_twydo(sunday()), sunday());
        let done: Vec<_> = today(&col).rows.iter().map(|r| r.done).collect();
        assert_eq!(done, [false, false, true]);
        assert_eq!(today(&col).rows[2].title, "Wymienić kluczyk w aucie");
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
        let od = roomy(&s, now).overdue.unwrap();
        let right: Vec<_> = od.rows.iter().map(|r| r.right.as_deref()).collect();
        assert_eq!(right, [Some("09:00"), Some("wczoraj"), Some("pt")]);

        let s = snap(now, |s| {
            s.overdue = vec![
                task("a", "A", TaskKind::Task, Some("Today"), false),
                task("b", "B", TaskKind::Task, Some("8 days ago 10:00"), false),
                task("c", "C", TaskKind::Task, Some("Fri"), false),
            ];
        });
        let od = roomy(&s, now).overdue.unwrap();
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
        let od = roomy(&s, now).overdue.unwrap();
        assert_eq!(od.rows.len(), 3);
        assert_eq!(od.more.as_deref(), Some("+2 więcej"));
        assert_eq!(od.count.as_deref(), Some("5"));
    }

    #[test]
    fn overdue_rows_are_roomy() {
        let col = split(&sample_twydo(sunday()), sunday());
        let od = col.overdue.as_ref().unwrap();
        assert!(od.roomy);
        assert!(od.rows.iter().all(|r| row_px(r, od.roomy) == 40));
    }

    #[test]
    fn no_overdue_section_when_empty() {
        let now = sunday();
        let s = snap(now, |s| s.overdue.clear());
        assert_eq!(split(&s, now).overdue, None);
    }

    #[test]
    fn long_title_takes_two_lines() {
        assert!(LONG.chars().count() >= 90);
        let now = sunday();
        let s = snap(now, |s| s.days[0] = long_rows(1, "a"));
        let col = split(&s, now);
        let row = &today(&col).rows[0];
        assert!(row.two_lines);
        assert_eq!(row_px(row, true), 68);
        assert!(!today(&col).rows[1].two_lines);
    }

    #[test]
    fn right_label_narrows_title() {
        for full in [false, true] {
            let mut title = String::from("Zadzwonić");
            let mut n = 0;
            while !(lines(&title, ROOMY_FONT, title_width(full, true, None, false)) == 1
                && lines(
                    &title,
                    ROOMY_FONT,
                    title_width(full, true, Some("18:00"), false),
                ) == 2)
            {
                n += 1;
                assert!(n < 100, "no title fits between the widths (full: {full})");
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
            assert!(today(&col).rows[0].two_lines, "full: {full}");
            assert!(!today(&col).rows[1].two_lines, "full: {full}");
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
        assert!(build_tasks(Some(&s), now, false).days[0].rows[0].two_lines);
        assert!(!build_tasks(Some(&s), now, true).days[0].rows[0].two_lines);
    }

    #[test]
    fn top_half_gets_at_least_half() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days = [rows(1, "a"), rows(8, "b"), rows(1, "c")];
            s.completed_today.clear();
        });
        let col = split(&s, now);
        assert!(col.top_px >= 202, "{}", col.top_px);
        assert!(col.days[0].more.is_some());
        assert_eq!(total_of(&col.days[0]), 8);
        assert_eq!(today(&col).rows.len(), 1);
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn top_grows_when_bottom_is_short() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days = [rows(9, "a"), rows(1, "b"), rows(1, "c")];
            s.completed_today.clear();
        });
        let col = split(&s, now);
        assert_eq!(col.top_px, COLUMN_PX - bottom_px(&col));
        assert!(col.top_px > 202, "{}", col.top_px);
        assert_eq!(day_counts(&col), [1, 1]);
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn dzis_keeps_a_row_before_zalegle_keeps_any() {
        // 390 px: the bottom (176 px either way) leaves the top 214 px, where
        // Dziś (100) and one Zaległe row with its `+N` (124) do not fit together.
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = long_rows(3, "o");
            s.days = [long_rows(1, "a"), rows(8, "b"), rows(8, "c")];
            s.completed_today.clear();
        });
        let col = build_with_budget(Some(&s), now, 390, false);
        assert_eq!(bottom_px(&col), 176);
        assert_eq!(today(&col).rows.len(), 1);
        assert!(today(&col).rows[0].two_lines);
        assert_eq!(col.overdue, None);
        assert_eq!(col.note.as_deref(), Some("+3 zaległe"));
        assert_fits(&col, 390);
    }

    #[test]
    fn empty_today_shows_mug() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days[0].clear();
            s.days[1].clear();
            s.completed_today.clear();
        });
        let col = split(&s, now);
        assert_eq!(
            col.empty_today,
            Some(EmptyToday {
                mug: true,
                text: text::EMPTY_TODAY
            })
        );
        let dzis = today(&col);
        assert_eq!(dzis.title, "Dziś");
        assert_eq!(dzis.count, None);
        assert!(dzis.rows.is_empty() && !dzis.empty && dzis.more.is_none());
        assert!(col.days[0].empty);
        assert!(!col.days[1].empty);
        assert_eq!(text::EMPTY_TODAY, "Możesz iść na kawę.");
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn all_done_today_shows_rows_not_mug() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days[0].clear();
            s.completed_today.truncate(1);
        });
        let col = split(&s, now);
        assert_eq!(col.empty_today, None);
        assert_eq!(today(&col).count.as_deref(), Some("1/1"));
        assert!(today(&col).rows[0].done);
        assert_fits(&col, COLUMN_PX);
    }

    #[test]
    fn row_heights() {
        let row = |two_lines| Row {
            title: "x".into(),
            right: None,
            done: false,
            square: false,
            two_lines,
        };
        assert_eq!(row_px(&row(false), false), 32);
        assert_eq!(row_px(&row(true), false), 56);
        assert_eq!(row_px(&row(false), true), 40);
        assert_eq!(row_px(&row(true), true), 68);
    }

    #[test]
    fn dzis_refits_after_overdue_joins_an_existing_note() {
        // Stale note: 384 px, the bottom 176, the top 208. Dziś at one row
        // (100) and Zaległe at one row and `+N` (124) do not fit, so Zaległe
        // joins the note, and Dziś then keeps three rows (204 px).
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = long_rows(3, "o");
            let mut dzis = long_rows(1, "a");
            dzis.extend(rows(4, "a"));
            s.days = [dzis, rows(8, "b"), rows(8, "c")];
            s.completed_today.clear();
        });
        stale(&mut s, now);
        // A synthetic 404 px column keeps the arithmetic above.
        let col = build_with_budget(Some(&s), now, 404, false);
        assert_eq!(col.top_px, 208);
        assert_eq!(col.overdue, None);
        assert_eq!(
            col.note.as_deref(),
            Some("Zadania: stan na 11:45 · +3 zaległe")
        );
        assert_eq!(today(&col).rows.len(), 3);
        assert_eq!(today(&col).more.as_deref(), Some("+2 więcej"));
        assert_eq!(total_of(today(&col)), 5);
        assert_fits(&col, 404);
    }

    #[test]
    fn empty_today_with_tight_overdue_fits() {
        // A stale note leaves 384 px; the 192 px bottom leaves a 192 px top.
        // Zaległe's one row and `+N` (124) and the text row (72) make 196, so
        // Zaległe goes to the note, and the mug (152) then fits.
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = long_rows(4, "o");
            s.days = [vec![], rows(2, "b"), rows(2, "c")];
            s.completed_today.clear();
        });
        stale(&mut s, now);
        // A synthetic 404 px column keeps the arithmetic above.
        let col = build_with_budget(Some(&s), now, 404, false);
        assert_eq!(col.top_px, 192);
        assert_eq!(col.empty_today.map(|e| e.mug), Some(true));
        assert_eq!(col.overdue, None);
        assert_eq!(
            col.note.as_deref(),
            Some("Zadania: stan na 11:45 · +4 zaległe")
        );
        assert_fits(&col, 404);
    }

    #[test]
    fn overflow_cuts_dzis_from_the_end() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue.clear();
            s.completed_today.clear();
            s.days = [rows(9, "a"), rows(2, "b"), rows(2, "c")];
        });
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        let dzis = today(&col);
        assert!(!dzis.rows.is_empty() && dzis.rows.len() < 9);
        assert_eq!(
            dzis.more.as_deref().unwrap(),
            more_text(9 - dzis.rows.len())
        );
        assert_eq!(day_counts(&col), [2, 2]);
        assert!(col.days.iter().all(|s| s.more.is_none()));
    }

    #[test]
    fn overflow_cuts_the_longest_bottom_day() {
        let now = sunday();
        let s = snap(now, |s| {
            s.days = [rows(1, "a"), rows(9, "b"), rows(1, "c")];
        });
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        assert!(bottom_px(&col) <= 202);
        assert_eq!(total_of(&col.days[0]), 9);
        assert!(col.days[0].rows.len() < 9);
        assert_eq!(col.days[1].rows.len(), 1);
        assert!(col.days[1].more.is_none());
    }

    #[test]
    fn overflow_hides_completed_rows_first() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue.clear();
            s.days = [rows(10, "a"), rows(1, "b"), rows(1, "c")];
            s.completed_today = vec![task("z", "Zrobione", TaskKind::Task, None, true)];
        });
        let col = split(&s, now);
        assert!(today(&col).rows.iter().all(|r| !r.done));
        assert_eq!(today(&col).count.as_deref(), Some("1/11"));
        assert_eq!(total_of(today(&col)), 11);
        assert_fits(&col, COLUMN_PX);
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

    #[test]
    fn heavy_load_fits_the_column() {
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = rows(6, "o");
            s.days = [rows(12, "a"), long_rows(12, "b"), rows(12, "c")];
            s.completed_today = rows(2, "z")
                .into_iter()
                .map(|mut r| {
                    r.completed = true;
                    r
                })
                .collect();
        });
        stale(&mut s, now);
        let col = split(&s, now);
        assert!(col.note.is_some());
        assert_fits(&col, COLUMN_PX);
        assert_eq!(col.days.len(), 2);
        assert_eq!(total_of(col.overdue.as_ref().unwrap()), 6);
        assert_eq!(total_of(today(&col)), 14);
        assert_eq!(total_of(&col.days[0]), 12);
        assert_eq!(total_of(&col.days[1]), 12);
        assert!(today(&col).more.is_some());
        assert!(col.days.iter().all(|d| d.more.is_some()));
    }

    #[test]
    fn extreme_load_drops_overdue_into_note() {
        // 200 px: the bottom takes its minimum (two headers and `+N`, 112 px).
        let now = sunday();
        let mut s = snap(now, |s| {
            s.overdue = rows(5, "o");
            s.days = [rows(8, "a"), rows(8, "b"), rows(8, "c")];
        });
        stale(&mut s, now);
        let col = build_with_budget(Some(&s), now, 200, false);
        assert_eq!(col.overdue, None);
        assert_eq!(
            col.note.as_deref(),
            Some("Zadania: stan na 11:45 · +5 zaległe")
        );
        assert_eq!(bottom_px(&col), 112);
        assert_fits(&col, 200);
        assert_eq!(col.days.len(), 2);
        assert!(
            col.days
                .iter()
                .chain(col.today.as_ref())
                .all(|d| d.rows.is_empty() && d.more.is_some())
        );
        assert_eq!(total_of(today(&col)), 9);
    }

    #[test]
    fn shrinking_overdue_comes_before_hiding_dzis_rows() {
        let now = sunday();
        let s = snap(now, |s| {
            s.overdue = rows(5, "o");
            s.days = [rows(1, "a"), rows(1, "b"), rows(1, "c")];
            s.completed_today.clear();
        });
        // Bottom 128, Zaległe (3 rows + more) 176, Dziś 72: 376 fits exactly.
        let col = build_with_budget(Some(&s), now, 376, false);
        assert_eq!(col.overdue.as_ref().unwrap().rows.len(), 3);
        assert_fits(&col, 376);
        // At 330 Zaległe shrinks to 1 row + more; Dziś and the days keep theirs.
        let col = build_with_budget(Some(&s), now, 330, false);
        let od = col.overdue.as_ref().unwrap();
        assert_eq!(od.rows.len(), 1);
        assert_eq!(od.more.as_deref(), Some("+4 więcej"));
        assert_eq!(od.count.as_deref(), Some("5"));
        assert_eq!(today(&col).rows.len(), 1);
        assert_eq!(day_counts(&col), [1, 1]);
        assert_fits(&col, 330);
    }

    #[test]
    fn outage_through_midnight_uses_absolute_headers() {
        let fetched = at(2026, 11, 29, 23, 40);
        let s = sample_twydo(fetched);
        let now = at(2026, 11, 30, 7, 0);
        let col = split(&s, now);
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["pn. 30.11", "wt. 01.12"]);
        assert_eq!(col.overdue, None);
        assert_eq!(col.today, None);
        assert_eq!(col.empty_today, None);
        assert_eq!(col.top_px, 0);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 29.11 23:40"));
        assert!(col.days.iter().all(|d| d.count.is_none() && !d.roomy));
        assert_eq!(col.days[0].rows[0].title, "Wystawić fakturę");
    }

    #[test]
    fn outage_snapshot_from_earlier_day_with_day_still_in_range() {
        let s = sample_twydo(at(2026, 11, 28, 20, 0));
        let col = split(&s, sunday());
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["nd. 29.11", "pn. 30.11"]);
        assert_eq!(col.today, None);
        assert_eq!(col.top_px, 0);
        assert_eq!(col.note.as_deref(), Some("Zadania: stan na 28.11 20:00"));
    }

    #[test]
    fn outage_fits_two_line_rows() {
        let fetched = at(2026, 11, 29, 23, 40);
        let s = snap(fetched, |s| {
            s.days = [rows(3, "a"), long_rows(9, "b"), rows(9, "c")];
        });
        let col = split(&s, at(2026, 11, 30, 7, 0));
        assert_eq!(col.today, None);
        assert_fits(&col, COLUMN_PX);
        assert!(col.days[0].rows.iter().all(|r| r.two_lines));
        assert_eq!(total_of(&col.days[0]), 9);
        assert_eq!(total_of(&col.days[1]), 9);
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn monday() -> DateTime<Tz> {
        at(2026, 11, 30, 8, 0)
    }

    fn upcoming_snap(now: DateTime<Tz>, n: usize) -> Stamped<TwydoSnapshot> {
        snap(now, |s| {
            s.days[1].clear();
            s.days[2].clear();
            s.upcoming = (0..n)
                .map(|i| {
                    task_on(
                        &format!("u{i}"),
                        &format!("Później {i}"),
                        d(2026, 12, 4 + i as u32),
                    )
                })
                .collect();
        })
    }

    #[test]
    fn wkrotce_replaces_two_empty_days() {
        let now = monday();
        let s = snap(now, |s| {
            s.days[1].clear();
            s.days[2].clear();
            s.upcoming = vec![
                task_on("u1", "Przegląd auta", d(2026, 12, 4)),
                task_on("u2", "Urodziny", d(2026, 12, 15)),
            ];
        });
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Wkrótce"]);
        let sec = &col.days[0];
        assert!(sec.count.is_none() && !sec.empty && !sec.roomy && sec.more.is_none());
        let rights: Vec<_> = sec.rows.iter().map(|r| r.right.as_deref()).collect();
        assert_eq!(rights, [Some("pt. 04.12"), Some("15.12")]);
    }

    #[test]
    fn wkrotce_needs_both_days_empty() {
        let now = monday();
        let mut s = upcoming_snap(now, 2);
        s.data.days[2] = rows(1, "c");
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        let titles: Vec<_> = col.days.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Jutro", "Środa"]);
    }

    #[test]
    fn no_upcoming_keeps_empty_days() {
        let now = monday();
        let s = upcoming_snap(now, 0);
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        assert_eq!(col.days.len(), 2);
        assert!(col.days.iter().all(|d| d.empty));
    }

    #[test]
    fn wkrotce_overflow_counts_hidden() {
        let now = monday();
        let s = snap(now, |s| {
            s.days[1].clear();
            s.days[2].clear();
            s.upcoming = (0..10)
                .map(|i| task_on(&format!("u{i}"), LONG, d(2026, 12, 4 + i)))
                .collect();
        });
        let col = split(&s, now);
        assert_fits(&col, COLUMN_PX);
        let sec = &col.days[0];
        assert!(sec.rows.len() < 10);
        assert_eq!(total_of(sec), 10);
        assert_eq!(sec.more.as_deref().unwrap(), more_text(10 - sec.rows.len()));
    }

    #[test]
    fn outage_never_uses_wkrotce_or_mug() {
        let fetched = at(2026, 11, 29, 23, 40);
        let s = snap(fetched, |s| {
            s.days[1].clear();
            s.days[2].clear();
            s.upcoming = vec![task_on("u1", "Przegląd auta", d(2026, 12, 4))];
        });
        let col = split(&s, at(2026, 11, 30, 7, 0));
        assert_fits(&col, COLUMN_PX);
        assert!(col.days.iter().all(|s| s.title != "Wkrótce"));
        assert_eq!(col.today, None);
        assert_eq!(col.empty_today, None);
    }

    #[test]
    fn cold_start_shows_no_data() {
        let col = build_tasks(None, sunday(), false);
        assert_eq!(col.note.as_deref(), Some("Zadania: brak danych"));
        assert_eq!(col.overdue, None);
        assert_eq!(col.today, None);
        assert_eq!(col.top_px, 0);
        assert!(col.days.is_empty());
    }
    #[test]
    fn overdue_pill_label_is_measured_in_its_own_style() {
        for full in [false, true] {
            let width = if full { FULL_W } else { SPLIT_W };
            let pill = width
                - ROOMY_BOX
                - GAP
                - (GAP + PILL_PAD + text_width("pt", PILL_FONT, PILL_WEIGHT));
            assert_eq!(title_width(full, true, Some("pt"), true), pill);
            let plain = width
                - ROOMY_BOX
                - GAP
                - (GAP + LABEL_PAD + text_width("pt", LABEL_FONT, LABEL_WEIGHT));
            assert_eq!(title_width(full, true, Some("pt"), false), plain);
        }
        // An overdue row's lines come from the pill's width: find a title whose
        // line count differs between the two label styles, then build it.
        let now = sunday();
        let mut s = sample_twydo(now);
        let right = split(&s, now).overdue.unwrap().rows[0].right.clone();
        assert_eq!(right.as_deref(), Some("pt"));
        let (pill, plain) = (
            title_width(false, true, Some("pt"), true),
            title_width(false, true, Some("pt"), false),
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
            .find(|t| lines(t, ROOMY_FONT, pill) != lines(t, ROOMY_FONT, plain))
            .expect("a title between the two widths");
        s.data.overdue[0].title = title.clone();
        let r = split(&s, now).overdue.unwrap().rows[0].clone();
        assert_eq!(r.title, title);
        assert_eq!(r.two_lines, lines(&title, ROOMY_FONT, pill) == 2, "{title}");
    }
}

//! Family dashboard view model: final display strings, no layout.

use std::ops::Bound;

use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::caches::{CALENDAR_MAX_AGE, TIMETABLE_MAX_AGE, WEATHER_MAX_AGE};
use crate::config::FamilyConfig;
use crate::sources::calendar::{self, CalendarEvent, EventWhen, IcsSnapshot};
use crate::sources::librus::school_calendar::SchoolEvent;
use crate::sources::librus::timetable::{Lesson, Timetable};
use crate::sources::weather::{PRECIP_THRESHOLD, Weather};
use crate::text::pl;
use tablica_core::cache::{Stamped, is_stale};
use tablica_core::header::{HEADER_PX, Header, HeaderWeather};

// Heights in px, mirroring `templates/family.html` (and the shared `.lbl`
// and header). Rows that don't fit collapse into a "+N więcej" line.
/// Column height under the shared header: 480 − header − 2 × 12px `.col` padding.
const BODY_PX: u32 = 480 - HEADER_PX - 24;
/// `.col .lbl`: pinned to 22px.
const LABEL_PX: u32 = 22;
/// Calendar column height under its first label.
const CALENDAR_PX: u32 = BODY_PX - LABEL_PX;
/// `.kh` name row (26px) plus its 4px `.kr` rule.
const KID_HEAD_PX: u32 = 30;
/// Kid column height under its name row.
const KID_COLUMN_PX: u32 = BODY_PX - KID_HEAD_PX;
/// `.small` note: 12px, line-height 15px.
const NOTE_PX: u32 = 15;
/// `.more`: 19px line plus 6px top margin.
const MORE_PX: u32 = 25;
/// `.lbl.sp`: a 22px label plus 14px top margin.
const SECTION_PX: u32 = 36;
/// `.dl`: an 18px day label plus 8px top margin.
const DAY_PX: u32 = 26;
/// `.it` and `.none`: a 19px line plus 5px top and 4px bottom padding.
const EVENT_PX: u32 = 28;
/// `.it .sub`: 16px second line.
const LOCATION_PX: u32 = 16;
/// `.ls`: a 20px line, 3px padding above and below, 1px rule. Rows grow into
/// spare height (see the template); the budget uses this minimum.
pub(crate) const LESSON_PX: u32 = 27;
/// `.compact-lessons .ls`: 1px vertical padding when the day has school events.
pub(crate) const COMPACT_LESSON_PX: u32 = 23;
/// `.ls .e`: a 16px tag line plus 2px top margin.
pub(crate) const LESSON_EVENT_PX: u32 = 18;
/// `.aft`: a featured-day event that matched no lesson, at least 26px.
pub(crate) const DAY_EVENT_PX: u32 = 26;
/// `.day-events-more`: the "+N więcej" line under those events.
const DAY_EVENTS_MORE_PX: u32 = 15;
/// Lines the summary's event line may wrap to.
const SUMMARY_EVENT_LINES: u32 = 2;
/// `.sum` without its text lines: 6px top margin, 2px borders and 5px padding
/// above and below, and the 16px title line. Each text line adds `NOTE_PX`.
const SUMMARY_PX: u32 = 36;
/// `.kempty`: "Brak lekcji", a 19px line plus 8px top margin.
const EMPTY_PX: u32 = 27;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FamilyView {
    pub header: Header,
    pub calendar: CalendarCol,
    pub kids: Vec<KidCol>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CalendarCol {
    /// "DZISIAJ", or "JUTRO" from `switch_at` on.
    pub heading: &'static str,
    /// How many events the featured day has, including any collapsed into
    /// `more`; `None` when it has none.
    pub count: Option<String>,
    /// The featured day's events in detail: time range, title and location.
    pub featured: Vec<EventLine>,
    /// Shown instead of `featured` when nothing is left that day.
    pub featured_empty: Option<&'static str>,
    /// The rest of the window, one line per event. `None` when there is no
    /// calendar or no room for it.
    pub week: Option<WeekSection>,
    pub more: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeekSection {
    pub heading: &'static str,
    pub days: Vec<CalDay>,
    /// Shown instead of `days` when nothing else is planned.
    pub empty: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CalDay {
    #[serde(skip)]
    pub date: NaiveDate,
    pub label: String,
    pub events: Vec<EventLine>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EventLine {
    pub time: String,
    pub title: String,
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KidCol {
    pub label: String,
    pub featured: Option<Featured>,
    pub compact_lessons: bool,
    pub summary: Option<Summary>,
    pub school_calendar_note: Option<&'static str>,
    pub empty: Option<&'static str>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Featured {
    /// "Dziś", "Jutro" or "pon.".
    pub day: String,
    /// "8:00–14:25".
    pub hours: Option<String>,
    pub lessons: Vec<LessonLine>,
    /// School events of this day that matched no lesson, shown after it.
    pub events: Vec<DayEventLine>,
    pub more: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonLine {
    pub time: String,
    pub subject: String,
    pub cancelled: bool,
    pub flag: Option<String>,
    /// School events matched to this lesson.
    pub events: Vec<LessonEvent>,
}

/// A school event under its lesson: the kind as a tag, then the detail.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonEvent {
    pub kind: Option<String>,
    pub detail: Option<String>,
}

impl LessonEvent {
    /// Librus titles read "kind · description": split at the first " · ".
    /// A title without one is plain detail, drawn without a tag.
    pub fn from_title(title: &str) -> LessonEvent {
        match title.split_once(" · ") {
            Some((kind, detail)) => LessonEvent {
                kind: Some(kind.to_string()),
                detail: Some(detail.to_string()),
            },
            None => LessonEvent {
                kind: None,
                detail: Some(title.to_string()),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayEventLine {
    pub time: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    /// "czw." or "Dziś".
    pub day: String,
    /// "8:55–13:30".
    pub hours: Option<String>,
    pub subjects: Option<String>,
    pub subject_line_limit: u32,
    /// Every school event of the summary day, when that day is still ahead.
    pub events: Option<String>,
    pub event_line_limit: u32,
}

pub struct FamilyInputs<'a> {
    pub now: DateTime<Tz>,
    pub cfg: &'a FamilyConfig,
    pub calendar: Option<&'a Stamped<IcsSnapshot>>,
    pub weather: Option<&'a Stamped<Weather>>,
    /// One entry per kid, in config order.
    pub timetables: Vec<Option<&'a Stamped<Timetable>>>,
}

pub fn build(inputs: &FamilyInputs) -> FamilyView {
    let now = inputs.now;
    let today = now.date_naive();
    FamilyView {
        header: build_header(inputs, today),
        calendar: build_calendar(inputs, today),
        kids: inputs
            .cfg
            .kids
            .iter()
            .enumerate()
            .map(|(i, kid)| {
                let tt = inputs.timetables.get(i).copied().flatten();
                build_kid(&kid.label, tt, inputs)
            })
            .collect(),
    }
}

/// Stale footnote for a source, if it is older than `max_age`.
fn stale_note<T>(stamped: &Stamped<T>, max_age: Duration, now: DateTime<Tz>) -> Option<String> {
    let now_utc = now.with_timezone(&Utc);
    is_stale(stamped.fetched_at, now_utc, max_age).then(|| {
        pl::stale(
            stamped.fetched_at.with_timezone(&now.timezone()),
            now.date_naive(),
        )
    })
}

fn build_header(inputs: &FamilyInputs, today: NaiveDate) -> Header {
    let (weekday, rest) = pl::date_parts(today);
    let mut header = Header {
        weekday,
        rest,
        weather: None,
        note: None,
    };
    let Some(stamped) = inputs.weather else {
        header.note = Some(pl::WEATHER_UNAVAILABLE.to_string());
        return header;
    };
    let w = &stamped.data;
    // Fetched on an earlier day, or with conditions for one: not current.
    let fetched = stamped.fetched_at.with_timezone(&inputs.now.timezone());
    let current_day = w.current_at.map(|t| t.date());
    if fetched.date_naive() != today || current_day.is_some_and(|d| d != today) {
        header.note = Some(pl::stale(fetched, today));
        return header;
    }
    header.note = stale_note(stamped, WEATHER_MAX_AGE, inputs.now);

    let after_switch = inputs.now.time() >= inputs.cfg.switch_at;
    let detail = if after_switch {
        today.succ_opt().and_then(|d| w.day(d)).map(|t| {
            format!(
                "{}{} · {}",
                pl::TOMORROW_PREFIX,
                pl::high_low(t.max_c, t.min_c),
                pl::condition(t.condition).to_lowercase()
            )
        })
    } else {
        let mut parts: Vec<String> = w
            .day(today)
            .map(|d| pl::high_low(d.max_c, d.min_c))
            .into_iter()
            .collect();
        let hour = inputs.now.hour();
        if let Some(h) = w.first_precip(today, hour, PRECIP_THRESHOLD) {
            parts.push(pl::precip_note(h.kind, h.probability, h.at.time()));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    };
    header.weather = Some(HeaderWeather {
        icon: w.current.icon(),
        temp: pl::temp(w.current_temp_c),
        condition: pl::condition(w.current).to_string(),
        detail,
    });
    header
}

fn build_calendar(inputs: &FamilyInputs, today: NaiveDate) -> CalendarCol {
    let after_switch = inputs.now.time() >= inputs.cfg.switch_at;
    let mut col = CalendarCol {
        heading: pl::TODAY_HEADING,
        count: None,
        featured: vec![],
        featured_empty: None,
        week: None,
        more: None,
        note: None,
    };
    let Some(stamped) = inputs.calendar else {
        col.note = Some(pl::CALENDAR_UNAVAILABLE.to_string());
        return col;
    };
    let last_day = today + Duration::days(i64::from(inputs.cfg.calendar_days.max(1)) - 1);
    let tz = inputs.now.timezone();
    // Always expand through tomorrow: it may become the featured day even when
    // the configured window ends today.
    let tomorrow = today.succ_opt().unwrap_or(today);
    let events = match calendar::events_in(&stamped.data.text, tz, today, last_day.max(tomorrow)) {
        Ok(events) => events,
        Err(e) => {
            tracing::warn!("cannot expand calendar: {e}");
            col.note = Some(pl::CALENDAR_UNAVAILABLE.to_string());
            return col;
        }
    };
    col.note = stale_note(stamped, CALENDAR_MAX_AGE, inputs.now);

    // Past `switch_at`, tomorrow takes over once nothing is left today.
    let featured = if after_switch && !events.iter().any(|ev| ends_later_today(ev, inputs.now)) {
        col.heading = pl::TOMORROW_HEADING;
        tomorrow
    } else {
        today
    };
    let last_day = last_day.max(featured);

    let mut entries: Vec<Entry> = vec![];
    for ev in &events {
        collect_entries(ev, inputs.now, today, featured, last_day, &mut entries);
    }
    entries.sort_by_key(|e| e.key);
    let (featured_entries, week_entries): (Vec<&Entry>, Vec<&Entry>) =
        entries.iter().partition(|e| e.key.0 == featured);
    col.count = (!featured_entries.is_empty()).then(|| featured_entries.len().to_string());

    // Rows top to bottom with their heights. The week heading rides on the
    // first week row so it is never shown alone.
    let mut rows: Vec<(Row, u32)> = vec![];
    if featured_entries.is_empty() {
        rows.push((Row::FeaturedEmpty, EVENT_PX));
    }
    for e in featured_entries {
        rows.push((
            Row::Featured(e),
            EVENT_PX + u32::from(e.location.is_some()) * LOCATION_PX,
        ));
    }
    for (i, e) in week_entries.iter().enumerate() {
        let new_day = i == 0 || week_entries[i - 1].key.0 != e.key.0;
        let heading = if i == 0 { SECTION_PX } else { 0 };
        rows.push((
            Row::Week(e),
            heading + u32::from(new_day) * DAY_PX + EVENT_PX,
        ));
    }

    let room = CALENDAR_PX - if col.note.is_some() { NOTE_PX } else { 0 };
    let total: u32 = rows.iter().map(|r| r.1).sum();
    // An empty week only says so when there is room left after the events.
    if week_entries.is_empty() && total + SECTION_PX + EVENT_PX <= room {
        col.week = Some(WeekSection {
            heading: pl::NEXT_DAYS_HEADING,
            days: vec![],
            empty: Some(pl::NO_EVENTS),
        });
    }
    let shown = if total <= room {
        rows.len()
    } else {
        let budget = room - MORE_PX;
        rows.iter()
            .scan(0, |used, r| {
                *used += r.1;
                Some(*used)
            })
            .take_while(|used| *used <= budget)
            .count()
    };

    let hidden = rows[shown..]
        .iter()
        .filter(|r| !matches!(r.0, Row::FeaturedEmpty))
        .count();
    for (row, _) in rows.into_iter().take(shown) {
        match row {
            Row::FeaturedEmpty => col.featured_empty = Some(pl::NO_EVENTS),
            Row::Featured(e) => col.featured.push(EventLine {
                time: event_time(e, featured),
                title: e.title.clone(),
                location: e.location.clone(),
            }),
            Row::Week(e) => {
                let week = col.week.get_or_insert_with(|| WeekSection {
                    heading: pl::NEXT_DAYS_HEADING,
                    days: vec![],
                    empty: None,
                });
                let date = e.key.0;
                if week.days.last().is_none_or(|d| d.date != date) {
                    week.days.push(CalDay {
                        date,
                        label: pl::day_label(date, today),
                        events: vec![],
                    });
                }
                if let Some(day) = week.days.last_mut() {
                    day.events.push(EventLine {
                        time: event_time(e, date),
                        title: e.title.clone(),
                        location: None,
                    });
                }
            }
        }
    }
    if hidden > 0 {
        col.more = Some(pl::more(hidden));
    }
    col
}

enum Row<'a> {
    FeaturedEmpty,
    Featured(&'a Entry),
    Week(&'a Entry),
}

/// (date, timed?, start): all-day events lead each day.
type SortKey = (NaiveDate, bool, DateTime<Tz>);

/// One calendar event placed on one day of the window.
struct Entry {
    key: SortKey,
    span: Span,
    title: String,
    location: Option<String>,
}

#[derive(Clone, Copy)]
enum Span {
    AllDay,
    Timed {
        start: DateTime<Tz>,
        end: DateTime<Tz>,
    },
}

/// Time of an event as listed under `day`: "16:30–17:30", or open-ended for
/// events that cross midnight.
fn event_time(e: &Entry, day: NaiveDate) -> String {
    let Span::Timed { start, end } = e.span else {
        return pl::ALL_DAY.to_string();
    };
    if end <= start {
        return pl::hm(start.time());
    }
    match (
        start.date_naive() < day,
        last_moment(start, end).date_naive() > day,
    ) {
        (true, true) => pl::ALL_DAY.to_string(),
        (true, false) => pl::until(end.time()),
        (false, true) => pl::from(start.time()),
        (false, false) => pl::range(start.time(), end.time()),
    }
}

/// A timed event that has not ended yet and ends today. All-day events and
/// events running past midnight do not hold off the switch to tomorrow: the
/// former would hold it all evening, the latter are listed under tomorrow.
fn ends_later_today(ev: &CalendarEvent, now: DateTime<Tz>) -> bool {
    let EventWhen::Timed { start, end } = &ev.when else {
        return false;
    };
    !ev.title.trim().is_empty()
        && last_moment(*start, *end) >= now
        && last_moment(*start, *end).date_naive() == now.date_naive()
}

/// The last instant an event occupies: an event ending exactly at midnight
/// does not reach the next day.
fn last_moment(start: DateTime<Tz>, end: DateTime<Tz>) -> DateTime<Tz> {
    if end > start {
        end - Duration::nanoseconds(1)
    } else {
        start
    }
}

/// Places each event on one day: all-day events on every day they cover, timed
/// ones on the featured day when they reach it, otherwise on their start day
/// (today for events already running).
fn collect_entries(
    ev: &CalendarEvent,
    now: DateTime<Tz>,
    today: NaiveDate,
    featured: NaiveDate,
    last_day: NaiveDate,
    out: &mut Vec<Entry>,
) {
    let title = ev.title.trim();
    if title.is_empty() {
        return;
    }
    match &ev.when {
        EventWhen::AllDay { first, last } => {
            let mut d = (*first).max(today);
            while d <= (*last).min(last_day) {
                out.push(Entry {
                    key: (d, false, now),
                    span: Span::AllDay,
                    title: title.to_string(),
                    location: ev.location.clone(),
                });
                let Some(next) = d.succ_opt() else { break };
                d = next;
            }
        }
        EventWhen::Timed { start, end } => {
            let ended = if end > start {
                *end <= now
            } else {
                *start < now
            };
            let reaches_featured = start.date_naive() <= featured
                && last_moment(*start, *end).date_naive() >= featured;
            let date = if reaches_featured {
                featured
            } else {
                start.date_naive().max(today)
            };
            if ended || date > last_day {
                return;
            }
            out.push(Entry {
                key: (date, true, *start),
                span: Span::Timed {
                    start: *start,
                    end: *end,
                },
                title: title.to_string(),
                location: ev.location.clone(),
            });
        }
    }
}

fn day_lessons(tt: &Timetable, d: NaiveDate) -> Option<&Vec<Lesson>> {
    tt.days.get(&d).filter(|l| !l.is_empty())
}

/// The first date strictly after `after` with at least one lesson.
pub fn next_school_day(tt: &Timetable, after: NaiveDate) -> Option<NaiveDate> {
    tt.days
        .range((Bound::Excluded(after), Bound::Unbounded))
        .find(|(_, lessons)| !lessons.is_empty())
        .map(|(d, _)| *d)
}

fn build_kid(label: &str, tt: Option<&Stamped<Timetable>>, inputs: &FamilyInputs) -> KidCol {
    let mut kid = KidCol {
        label: label.to_string(),
        featured: None,
        compact_lessons: false,
        summary: None,
        school_calendar_note: None,
        empty: None,
        note: None,
    };
    let Some(stamped) = tt else {
        kid.note = Some(pl::TIMETABLE_UNAVAILABLE.to_string());
        return kid;
    };
    kid.note = stale_note(stamped, TIMETABLE_MAX_AGE, inputs.now);
    let tt = &stamped.data;
    kid.school_calendar_note = tt
        .school_calendar_failed
        .then_some(pl::SCHOOL_EVENTS_REFRESH_FAILED);
    let today = inputs.now.date_naive();
    let after_switch = inputs.now.time() >= inputs.cfg.switch_at;

    let (featured_day, summary) = if after_switch {
        let summary = day_lessons(tt, today).map(|l| Summary {
            day: pl::day_short(today, today),
            hours: day_hours(l),
            subjects: None,
            subject_line_limit: 0,
            events: None,
            event_line_limit: 0,
        });
        (next_school_day(tt, today), summary)
    } else {
        let featured = if day_lessons(tt, today).is_some() {
            Some(today)
        } else {
            next_school_day(tt, today)
        };
        let summary = featured
            .and_then(|f| next_school_day(tt, f))
            .and_then(|d| day_lessons(tt, d).map(|l| (d, l)))
            .map(|(d, l)| Summary {
                day: pl::weekday_short(d).to_string(),
                hours: day_hours(l),
                subjects: subject_list(l),
                subject_line_limit: 0,
                events: summary_events(&tt.school_events, d),
                event_line_limit: 0,
            });
        (featured, summary)
    };

    let featured = featured_day.and_then(|d| day_lessons(tt, d).map(|l| (d, l)));
    let Some((day, lessons)) = featured else {
        kid.empty = Some(pl::NO_LESSONS);
        kid.summary = fit_summary(
            summary,
            KID_COLUMN_PX.saturating_sub(featured_timetable_height(&kid)),
        );
        return kid;
    };
    let mut annotations = vec![vec![]; lessons.len()];
    let mut unmatched = Vec::new();
    for event in tt.school_events.iter().filter(|e| e.date == day) {
        match event_lesson(event, lessons) {
            Some(index) => annotations[index].push(event.title.as_str()),
            None => unmatched.push(event),
        }
    }
    unmatched.sort_by_key(|event| event.start);
    kid.compact_lessons =
        !unmatched.is_empty() || annotations.iter().any(|events| !events.is_empty());
    kid.featured = Some(Featured {
        day: pl::day_short(day, today),
        hours: day_hours(lessons),
        lessons: lessons
            .iter()
            .zip(annotations)
            .map(|(lesson, events)| LessonLine {
                time: pl::hm(lesson.start),
                subject: lesson.subject.clone(),
                cancelled: lesson.cancelled,
                flag: lesson.flag.as_deref().and_then(pl::lesson_flag),
                events: events.into_iter().map(LessonEvent::from_title).collect(),
            })
            .collect(),
        events: vec![],
        more: None,
    });
    if KID_COLUMN_PX < featured_timetable_height(&kid) {
        // More lessons than fit: keep those above a "+N więcej" line, which
        // also counts the day's events after the lessons; no summary.
        fit_lessons(&mut kid, unmatched.len());
        return kid;
    }
    let mut remaining = KID_COLUMN_PX - featured_timetable_height(&kid);
    if let Some(featured) = kid.featured.as_mut() {
        remaining -= fit_day_events(featured, &unmatched, remaining);
    }
    kid.summary = fit_summary(summary, remaining);
    kid
}

/// Drops lessons from the end until the rest and a "+N więcej" line fit the
/// column; `events` more are hidden after them.
fn fit_lessons(kid: &mut KidCol, events: usize) {
    let mut hidden = events;
    while KID_COLUMN_PX < featured_timetable_height(kid) + DAY_EVENTS_MORE_PX {
        let Some(featured) = kid.featured.as_mut() else {
            return;
        };
        if featured.lessons.pop().is_none() {
            break;
        }
        hidden += 1;
    }
    if let Some(featured) = kid.featured.as_mut() {
        featured.more = (hidden > 0).then(|| pl::more(hidden));
    }
}

/// Fills the featured day's unmatched events into `remaining` px and returns
/// the height used: rows, the last replaced by "+N więcej" when not all fit;
/// nothing when not even that line fits.
fn fit_day_events(featured: &mut Featured, events: &[&SchoolEvent], remaining: u32) -> u32 {
    if events.is_empty() {
        return 0;
    }
    let available = remaining;
    let count = events.len() as u32;
    let visible = if count * DAY_EVENT_PX <= available {
        count
    } else if let Some(rows) = available.checked_sub(DAY_EVENTS_MORE_PX) {
        rows / DAY_EVENT_PX
    } else {
        return 0;
    };
    featured.events = events
        .iter()
        .take(visible as usize)
        .map(|event| DayEventLine {
            time: event.start.map(pl::hm).unwrap_or_default(),
            title: event_label(event),
        })
        .collect();
    featured.more = (visible < count).then(|| pl::more((count - visible) as usize));
    DAY_EVENT_PX * visible + DAY_EVENTS_MORE_PX * u32::from(featured.more.is_some())
}

/// Gives the summary's event line up to two lines, then the subjects the rest.
fn fit_summary(summary: Option<Summary>, remaining: u32) -> Option<Summary> {
    let mut day = summary?;
    let lines = remaining.checked_sub(SUMMARY_PX)? / NOTE_PX;
    if lines == 0 && (day.events.is_some() || day.subjects.is_some()) {
        return None;
    }
    if day.events.is_some() {
        day.event_line_limit = lines.min(SUMMARY_EVENT_LINES);
    }
    day.subject_line_limit = lines - day.event_line_limit;
    if day.subject_line_limit == 0 {
        day.subjects = None;
    }
    Some(day)
}

/// "title · subject" when Librus names a subject.
fn event_label(event: &SchoolEvent) -> String {
    match &event.subject {
        Some(subject) => format!("{} · {subject}", event.title),
        None => event.title.clone(),
    }
}

/// Every event of `day`, matched to a lesson or not, as one comma-separated line.
fn summary_events(events: &[SchoolEvent], day: NaiveDate) -> Option<String> {
    let mut events: Vec<_> = events.iter().filter(|e| e.date == day).collect();
    events.sort_by_key(|event| event.start);
    let parts: Vec<String> = events
        .into_iter()
        .map(|event| match event.start {
            Some(start) => format!("{} {}", event_label(event), pl::hm(start)),
            None => event_label(event),
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn featured_timetable_height(kid: &KidCol) -> u32 {
    let row_height = if kid.compact_lessons {
        COMPACT_LESSON_PX
    } else {
        LESSON_PX
    };
    let lessons = kid.featured.as_ref().map_or(0, |day| {
        day.lessons
            .iter()
            .map(|lesson| row_height + LESSON_EVENT_PX * u32::from(!lesson.events.is_empty()))
            .sum::<u32>()
    });
    let notes = u32::from(kid.note.is_some()) + u32::from(kid.school_calendar_note.is_some());
    lessons + NOTE_PX * notes + EMPTY_PX * u32::from(kid.empty.is_some())
}

fn event_lesson(event: &SchoolEvent, lessons: &[Lesson]) -> Option<usize> {
    let title = event.title.to_lowercase();
    if ["zebran", "wywiad", "spotkan", "konsultac", "dzień otwarty"]
        .iter()
        .any(|prefix| title.starts_with(prefix))
        || (event.lesson_number.is_none() && event.subject.is_none())
    {
        return None;
    }

    let normalize = |subject: &str| {
        subject
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let subject = event.subject.as_deref().map(normalize);
    let has_number = event.lesson_number.is_some()
        && lessons
            .iter()
            .any(|lesson| lesson.number == event.lesson_number);
    let mut candidates = lessons.iter().enumerate().filter(|(_, lesson)| {
        !lesson.cancelled
            && event.lesson_number.is_none_or(|n| {
                lesson.number == Some(n)
                    || (!has_number
                        && lesson.number.is_none()
                        && subject.is_some()
                        && event.start.is_some())
            })
            && subject
                .as_ref()
                .is_none_or(|s| normalize(&lesson.subject) == *s)
            && event
                .start
                .is_none_or(|t| lesson.start <= t && t < lesson.end)
    });
    let (index, _) = candidates.next()?;
    candidates.next().is_none().then_some(index)
}

/// "<day> · <first start>–<last end>", cancelled lessons included.
/// The span of a day's lessons, cancelled ones included: "8:00–14:25".
fn day_hours(lessons: &[Lesson]) -> Option<String> {
    let start = lessons.iter().map(|l| l.start).min()?;
    let end = lessons.iter().map(|l| l.end).max()?;
    Some(pl::range(start, end))
}

/// Subjects of the lessons that take place, with consecutive repeats as "X ×2".
fn subject_list(lessons: &[Lesson]) -> Option<String> {
    let mut runs: Vec<(&str, usize)> = vec![];
    for l in lessons.iter().filter(|l| !l.cancelled) {
        match runs.last_mut() {
            Some((s, n)) if *s == l.subject => *n += 1,
            _ => runs.push((&l.subject, 1)),
        }
    }
    if runs.is_empty() {
        return None;
    }
    let parts: Vec<String> = runs
        .into_iter()
        .map(|(s, n)| {
            if n > 1 {
                format!("{s} ×{n}")
            } else {
                s.to_string()
            }
        })
        .collect();
    Some(parts.join(", "))
}

#[cfg(test)]
mod tests {
    impl Featured {
        fn title(&self) -> String {
            match &self.hours {
                Some(h) => format!("{} · {h}", self.day),
                None => self.day.clone(),
            }
        }
    }

    impl Summary {
        fn title(&self) -> String {
            match &self.hours {
                Some(h) => format!("{} · {h}", self.day),
                None => self.day.clone(),
            }
        }
    }

    fn lev(title: &str) -> Vec<LessonEvent> {
        vec![LessonEvent::from_title(title)]
    }

    use super::*;
    use crate::test_support::*;
    use chrono::Duration;

    fn kid_tt(days: &[(NaiveDate, Vec<Lesson>)]) -> Stamped<Timetable> {
        stamped(
            Timetable {
                school_events: vec![],
                school_calendar_failed: false,
                weeks: vec![],
                days: days.iter().cloned().collect(),
            },
            warsaw(2026, 11, 25, 6, 0).with_timezone(&Utc),
        )
    }

    fn build_one(now: DateTime<Tz>, tt: &Stamped<Timetable>) -> KidCol {
        let cfg = config(1);
        let inputs = FamilyInputs {
            now,
            cfg: &cfg,
            calendar: None,
            weather: None,
            timetables: vec![Some(tt)],
        };
        build(&inputs).kids.remove(0)
    }

    fn standard_tt() -> Stamped<Timetable> {
        let mut wed = vec![lesson(8, 0, "Matematyka"), lesson(13, 40, "WF")];
        wed[1].end = time(14, 25);
        let mut thu = vec![lesson(8, 55, "Fizyka"), lesson(12, 45, "Chemia")];
        thu[1].end = time(13, 30);
        kid_tt(&[
            (date(2026, 11, 25), wed),
            (date(2026, 11, 26), thu),
            (date(2026, 11, 27), vec![lesson(8, 0, "Muzyka")]),
            (date(2026, 11, 30), vec![lesson(9, 0, "Plastyka")]),
        ])
    }

    fn ev(
        date: NaiveDate,
        title: &str,
        subject: Option<&str>,
        start: Option<chrono::NaiveTime>,
    ) -> SchoolEvent {
        SchoolEvent {
            id: None,
            date,
            title: title.into(),
            subject: subject.map(str::to_owned),
            lesson_number: None,
            start,
        }
    }

    fn day_event(time: &str, title: &str) -> DayEventLine {
        DayEventLine {
            time: time.into(),
            title: title.into(),
        }
    }

    fn standard_tt_with_events() -> Stamped<Timetable> {
        let mut tt = standard_tt();
        let day = date(2026, 11, 25);
        tt.data.school_events = vec![
            ev(day, "Sprawdzian", Some("matematyka"), None),
            ev(day, "Zebranie z rodzicami", None, Some(time(17, 0))),
            ev(day, "Egzamin", Some("Nie ma takiej lekcji"), None),
            ev(date(2026, 11, 26), "Kartkówka", Some("Chemia"), None),
            ev(date(2026, 11, 24), "Wczorajsze spotkanie", None, None),
            ev(date(2026, 11, 27), "Dzień otwarty", None, Some(time(11, 0))),
        ];
        tt
    }

    #[test]
    fn unmatched_events_of_the_featured_day_follow_the_lessons() {
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &standard_tt_with_events());
        let dump = format!("{kid:?}");
        let featured = kid.featured.as_ref().unwrap();
        assert_eq!(featured.lessons[0].events, lev("Sprawdzian"));
        assert_eq!(
            featured.events,
            vec![
                day_event("", "Egzamin · Nie ma takiej lekcji"),
                day_event("17:00", "Zebranie z rodzicami"),
            ]
        );
        assert_eq!(featured.more, None);
        assert_eq!(
            kid.summary.as_ref().unwrap().events.as_deref(),
            Some("Kartkówka · Chemia")
        );
        assert!(!dump.contains("Dzień otwarty") && !dump.contains("Wczorajsze"));
    }

    #[test]
    fn evening_features_tomorrow_and_today_summary_has_no_events() {
        let kid = build_one(warsaw(2026, 11, 25, 19, 0), &standard_tt_with_events());
        let dump = format!("{kid:?}");
        let featured = kid.featured.as_ref().unwrap();
        assert_eq!(featured.lessons[1].events, lev("Kartkówka"));
        assert!(featured.events.is_empty());
        let summary = kid.summary.as_ref().unwrap();
        assert!(summary.title().starts_with("Dziś"));
        assert_eq!(summary.events, None);
        assert!(!dump.contains("Zebranie") && !dump.contains("Dzień otwarty"));
    }

    #[test]
    fn matched_only_day_has_no_separator_rows() {
        let mut tt = standard_tt();
        tt.data.school_events = vec![ev(
            date(2026, 11, 25),
            "Sprawdzian",
            Some("Matematyka"),
            None,
        )];
        let featured = build_one(warsaw(2026, 11, 25, 7, 0), &tt).featured.unwrap();
        assert!(featured.events.is_empty());
        assert_eq!(featured.more, None);
    }

    #[test]
    fn todays_events_stay_until_the_switch() {
        let mut tt = standard_tt();
        let day = date(2026, 11, 25);
        tt.data.school_events = vec![ev(day, "Zebranie", None, Some(time(17, 0)))];
        let featured = build_one(warsaw(2026, 11, 25, 17, 30), &tt)
            .featured
            .unwrap();
        assert_eq!(featured.events, vec![day_event("17:00", "Zebranie")]);

        tt.data.school_events = vec![ev(day, "Zebranie", None, Some(time(19, 0)))];
        let kid = build_one(warsaw(2026, 11, 25, 18, 0), &tt);
        assert!(!format!("{kid:?}").contains("Zebranie"));
    }

    #[test]
    fn no_lessons_today_uses_the_next_two_school_days() {
        let mut tt = kid_tt(&[
            (date(2026, 11, 26), vec![lesson(8, 0, "Fizyka")]),
            (date(2026, 11, 27), vec![lesson(8, 0, "Muzyka")]),
        ]);
        tt.data.school_events = vec![
            ev(date(2026, 11, 25), "A", None, None),
            ev(date(2026, 11, 26), "B", None, None),
            ev(date(2026, 11, 27), "C", None, None),
        ];
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        let dump = format!("{kid:?}");
        let featured = kid.featured.as_ref().unwrap();
        assert!(featured.title().starts_with("Jutro"));
        assert_eq!(featured.events, vec![day_event("", "B")]);
        assert_eq!(kid.summary.as_ref().unwrap().events.as_deref(), Some("C"));
        assert!(!dump.contains("\"A\""));

        let evening = build_one(warsaw(2026, 11, 25, 18, 0), &tt);
        assert!(evening.featured.unwrap().title().starts_with("Jutro"));
        assert!(evening.summary.is_none());
    }

    #[test]
    fn friday_morning_summary_shows_monday_events_only() {
        let mut tt = standard_tt();
        tt.data.school_events = vec![
            ev(date(2026, 11, 28), "Kiermasz", None, None),
            ev(date(2026, 11, 30), "Wycieczka", None, Some(time(8, 0))),
        ];
        let kid = build_one(warsaw(2026, 11, 27, 7, 0), &tt);
        let dump = format!("{kid:?}");
        let summary = kid.summary.as_ref().unwrap();
        assert!(summary.title().starts_with("pon."), "{}", summary.title());
        assert_eq!(summary.events.as_deref(), Some("Wycieczka 8:00"));
        assert!(!dump.contains("Kiermasz"));
    }

    #[test]
    fn unmatched_overflow_collapses_to_more_and_drops_summary() {
        let day = date(2026, 11, 25);
        let mut tt = kid_tt(&[
            (day, (8..17).map(|h| lesson(h, 0, "Matematyka")).collect()),
            (day.succ_opt().unwrap(), vec![lesson(8, 0, "Fizyka")]),
        ]);
        tt.fetched_at -= Duration::days(2);
        tt.data.school_calendar_failed = true;
        tt.data.school_events = (0..10)
            .map(|n| ev(day, &format!("Zebranie {n}"), None, None))
            .collect();
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        assert!(kid.summary.is_none());
        assert!(kid.note.is_some() && kid.school_calendar_note.is_some());
        let featured = kid.featured.unwrap();
        assert_eq!(featured.events.len(), 4);
        assert_eq!(featured.more, Some(pl::more(6)));
    }

    #[test]
    fn lessons_that_overflow_the_column_collapse_into_more() {
        // Ten annotated lessons at 41 px each need 410 px; the column has 357.
        let day = date(2026, 11, 25);
        let subjects: Vec<String> = (0..10).map(|i| format!("Przedmiot {i}")).collect();
        let mut tt = kid_tt(&[(
            day,
            (0..10)
                .map(|i| lesson(7 + i as u32, 0, &subjects[i]))
                .collect(),
        )]);
        tt.data.school_events = subjects
            .iter()
            .map(|sub| ev(day, "Kartkówka · Temat", Some(sub), None))
            .chain([ev(day, "Zebranie", None, Some(time(17, 0)))])
            .collect();
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        let f = kid.featured.as_ref().unwrap();
        // 357 − 15 for the "+N" line leaves 342 px: eight 41 px rows.
        assert_eq!(f.lessons.len(), 8);
        assert!(f.events.is_empty());
        assert_eq!(f.more, Some(pl::more(3)));
        assert_eq!(kid.summary, None);
        assert!(featured_timetable_height(&kid) + DAY_EVENTS_MORE_PX <= KID_COLUMN_PX);
    }

    #[test]
    fn lesson_events_split_kind_and_detail() {
        let day = date(2026, 11, 25);
        let mut tt = kid_tt(&[(day, vec![lesson(8, 0, "Matematyka")])]);
        tt.data.school_events = vec![
            ev(day, "Sprawdzian · Ułamki", Some("Matematyka"), None),
            ev(day, "Kartkówka", Some("Matematyka"), None),
        ];
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        assert_eq!(
            kid.featured.unwrap().lessons[0].events,
            vec![
                LessonEvent {
                    kind: Some("Sprawdzian".into()),
                    detail: Some("Ułamki".into())
                },
                LessonEvent {
                    kind: None,
                    detail: Some("Kartkówka".into())
                },
            ]
        );
    }

    #[test]
    fn day_events_budget_matches_more_only_and_no_room() {
        let day = date(2026, 11, 25);
        let tt_with = |lessons: u32| {
            let mut tt = kid_tt(&[(
                day,
                (0..lessons).map(|i| lesson(6 + i, 0, "Muzyka")).collect(),
            )]);
            tt.data.school_events = vec![
                ev(day, "Zebranie", None, None),
                ev(day, "Wywiadówka", None, None),
            ];
            tt
        };
        let more_only = build_one(warsaw(2026, 11, 25, 7, 0), &tt_with(14))
            .featured
            .unwrap();
        assert!(more_only.events.is_empty());
        assert_eq!(more_only.more, Some(pl::more(2)));

        let no_room = build_one(warsaw(2026, 11, 25, 7, 0), &tt_with(15))
            .featured
            .unwrap();
        assert!(no_room.events.is_empty());
        assert_eq!(no_room.more, None);
    }

    #[test]
    fn summary_without_room_for_its_subjects_is_dropped() {
        // 357 - 11 * 27 - 15 (stale note) = 45: the 36px box fits, no 15px line does.
        let day = date(2026, 11, 25);
        let mut tt = kid_tt(&[
            (day, (0..11).map(|i| lesson(7 + i, 0, "Muzyka")).collect()),
            (day.succ_opt().unwrap(), vec![lesson(8, 0, "Fizyka")]),
        ]);
        tt.fetched_at -= Duration::days(2);
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        assert!(kid.note.is_some());
        assert!(kid.summary.is_none());
    }

    #[test]
    fn summary_events_take_lines_before_subjects() {
        let day = date(2026, 11, 25);
        let tomorrow = day.succ_opt().unwrap();
        let tt_with = |lessons: u32, stale: bool| {
            let mut tt = kid_tt(&[
                (
                    day,
                    (0..lessons).map(|i| lesson(7 + i, 0, "Muzyka")).collect(),
                ),
                (
                    tomorrow,
                    vec![
                        lesson(8, 0, "Fizyka"),
                        lesson(9, 0, "Chemia"),
                        lesson(10, 0, "Geografia"),
                    ],
                ),
            ]);
            if stale {
                tt.fetched_at -= Duration::days(2);
            }
            tt.data.school_events = vec![ev(tomorrow, "Kartkówka", Some("Chemia"), None)];
            tt
        };
        let tight = build_one(warsaw(2026, 11, 25, 7, 0), &tt_with(10, true))
            .summary
            .unwrap();
        assert_eq!(tight.event_line_limit, 2);
        assert_eq!(tight.subjects, None);
        assert_eq!(tight.events.as_deref(), Some("Kartkówka · Chemia"));

        let roomy = build_one(warsaw(2026, 11, 25, 7, 0), &tt_with(9, false))
            .summary
            .unwrap();
        assert_eq!(roomy.event_line_limit, 2);
        assert_eq!(roomy.subject_line_limit, 3);
        assert!(roomy.subjects.is_some());
    }

    #[test]
    fn secondary_subjects_wrap_into_the_remaining_space() {
        let day = date(2026, 11, 25);
        for (lesson_count, expected) in [(9, Some(5)), (11, Some(1)), (12, None)] {
            let tt = kid_tt(&[
                (
                    day,
                    (0..lesson_count)
                        .map(|h| lesson(7 + h, 0, "Muzyka"))
                        .collect(),
                ),
                (day.succ_opt().unwrap(), vec![lesson(8, 0, "Fizyka")]),
            ]);
            let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
            assert_eq!(kid.summary.map(|s| s.subject_line_limit), expected);
        }
    }

    #[test]
    fn inline_assessments_count_against_the_secondary_day_in_morning_and_evening() {
        let day = date(2026, 11, 25);
        let tomorrow = day.succ_opt().unwrap();
        let full_day: Vec<_> = (7..18).map(|h| lesson(h, 0, "Matematyka")).collect();
        let mut tt = kid_tt(&[(day, full_day.clone()), (tomorrow, full_day)]);
        tt.fetched_at -= Duration::days(2);
        for (now, featured, label) in [
            (warsaw(2026, 11, 25, 6, 0), day, "Dziś"),
            (warsaw(2026, 11, 25, 19, 0), tomorrow, "Jutro"),
        ] {
            tt.data.school_events = (7..12)
                .map(|hour| SchoolEvent {
                    id: None,
                    date: featured,
                    title: "Sprawdzian".into(),
                    subject: Some("Matematyka".into()),
                    lesson_number: None,
                    start: Some(time(hour, 0)),
                })
                .collect();
            let kid = build_one(now, &tt);
            assert!(kid.note.is_some());
            assert!(kid.summary.is_none());
            let featured = kid.featured.unwrap();
            assert!(featured.events.is_empty());
            assert!(featured.title().starts_with(label));
            // 6 × 23 + 5 × 41 + the 15 px note = 358 px > 357: the last
            // lesson collapses into "+1 więcej".
            assert_eq!(featured.lessons.len(), 10);
            assert_eq!(featured.more, Some(pl::more(1)));
            assert_eq!(
                featured
                    .lessons
                    .iter()
                    .filter(|l| !l.events.is_empty())
                    .count(),
                5
            );
        }
    }

    #[test]
    fn school_events_use_lesson_numbers_and_leave_ambiguous_matches_separate() {
        use crate::sources::librus::school_calendar::SchoolEvent;

        let day = date(2026, 11, 25);
        let mut first = lesson(8, 0, "Matematyka");
        first.number = Some(1);
        let mut second = lesson(8, 55, "Matematyka");
        second.number = Some(2);
        let unnumbered = lesson(10, 0, "Matematyka");
        let mut tt = kid_tt(&[(day, vec![first, second, unnumbered])]);
        let event = |title: &str, lesson_number| SchoolEvent {
            id: None,
            date: day,
            title: title.into(),
            subject: Some("Matematyka".into()),
            lesson_number,
            start: None,
        };
        tt.data.school_events = vec![
            event("Egzamin", Some(2)),
            event("Sprawdzian", None),
            event("Konsultacje", Some(1)),
            SchoolEvent {
                start: Some(time(10, 0)),
                ..event("Kartkówka", Some(3))
            },
        ];
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        let featured = kid.featured.unwrap();
        assert!(featured.lessons[0].events.is_empty());
        assert_eq!(featured.lessons[1].events, lev("Egzamin"));
        assert_eq!(featured.lessons[2].events, lev("Kartkówka"));
        let titles: Vec<_> = featured.events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Sprawdzian · Matematyka", "Konsultacje · Matematyka"]
        );
    }

    #[test]
    fn before_switch_features_today_and_summarizes_next_day() {
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &standard_tt());
        let f = kid.featured.unwrap();
        assert_eq!(f.title(), "Dziś · 8:00–14:25");
        assert_eq!(f.lessons.len(), 2);
        assert_eq!(f.lessons[0].time, "8:00");
        let s = kid.summary.unwrap();
        assert_eq!(s.title(), "czw. · 8:55–13:30");
        assert_eq!(s.subjects.as_deref(), Some("Fizyka, Chemia"));
        assert_eq!(kid.label, "Kid 1");
        assert_eq!(kid.empty, None);
        assert_eq!(kid.note, None);
    }

    #[test]
    fn after_switch_features_next_day_and_shows_today_times() {
        let kid = build_one(warsaw(2026, 11, 25, 19, 0), &standard_tt());
        assert_eq!(kid.featured.unwrap().title(), "Jutro · 8:55–13:30");
        let s = kid.summary.unwrap();
        assert_eq!(s.title(), "Dziś · 8:00–14:25");
        assert_eq!(s.subjects, None);
    }

    #[test]
    fn switch_boundary_is_inclusive() {
        let kid = build_one(warsaw(2026, 11, 25, 18, 0), &standard_tt());
        assert_eq!(kid.featured.unwrap().title(), "Jutro · 8:55–13:30");
    }

    #[test]
    fn friday_evening_features_monday() {
        let kid = build_one(warsaw(2026, 11, 27, 19, 0), &standard_tt());
        assert_eq!(kid.featured.unwrap().title(), "pon. · 9:00–9:45");
        assert_eq!(kid.summary.unwrap().title(), "Dziś · 8:00–8:45");
    }

    #[test]
    fn holiday_week_shows_no_lessons() {
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &kid_tt(&[]));
        assert_eq!(kid.empty, Some("Brak lekcji"));
        assert!(kid.featured.is_none());
        assert!(kid.summary.is_none());
        assert_eq!(kid.note, None);
    }

    #[test]
    fn day_with_empty_lesson_list_is_not_a_school_day() {
        let tt = kid_tt(&[(date(2026, 11, 25), vec![])]);
        assert_eq!(next_school_day(&tt.data, date(2026, 11, 24)), None);
    }

    #[test]
    fn no_lessons_today_morning_features_next_school_day() {
        let kid = build_one(warsaw(2026, 11, 28, 7, 0), &standard_tt());
        assert_eq!(kid.featured.unwrap().title(), "pon. · 9:00–9:45");
        let s = kid.summary;
        assert_eq!(s, None);
    }

    #[test]
    fn no_lessons_after_switch_has_no_summary() {
        let kid = build_one(warsaw(2026, 11, 28, 19, 0), &standard_tt());
        assert_eq!(kid.featured.unwrap().title(), "pon. · 9:00–9:45");
        assert!(kid.summary.is_none());
    }

    #[test]
    fn next_school_day_is_strictly_after() {
        let tt = standard_tt();
        assert_eq!(
            next_school_day(&tt.data, date(2026, 11, 25)),
            Some(date(2026, 11, 26))
        );
        assert_eq!(
            next_school_day(&tt.data, date(2026, 11, 27)),
            Some(date(2026, 11, 30))
        );
        assert_eq!(next_school_day(&tt.data, date(2026, 11, 30)), None);
    }

    #[test]
    fn repeats_collapse() {
        let tt = kid_tt(&[
            (date(2026, 11, 25), vec![lesson(8, 0, "X")]),
            (
                date(2026, 11, 26),
                vec![
                    lesson(8, 0, "Ed. wczesnoszkolna"),
                    lesson(8, 55, "Ed. wczesnoszkolna"),
                    lesson(9, 50, "Muzyka"),
                    lesson(10, 55, "Ed. wczesnoszkolna"),
                ],
            ),
        ]);
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        assert_eq!(
            kid.summary.unwrap().subjects.as_deref(),
            Some("Ed. wczesnoszkolna ×2, Muzyka, Ed. wczesnoszkolna")
        );
    }

    #[test]
    fn summary_skips_cancelled_lessons_but_title_spans_them() {
        let mut cancelled = lesson(8, 0, "Odwołana");
        cancelled.cancelled = true;
        let tt = kid_tt(&[
            (date(2026, 11, 25), vec![lesson(8, 0, "X")]),
            (date(2026, 11, 26), vec![cancelled, lesson(8, 55, "Fizyka")]),
        ]);
        let s = build_one(warsaw(2026, 11, 25, 7, 0), &tt).summary.unwrap();
        assert_eq!(s.title(), "czw. · 8:00–9:40");
        assert_eq!(s.subjects.as_deref(), Some("Fizyka"));
    }

    #[test]
    fn cancelled_and_flag_pass_through() {
        let mut a = lesson(8, 0, "Historia");
        a.cancelled = true;
        let mut b = lesson(8, 55, "Biologia");
        b.flag = Some("zastępstwo".into());
        let tt = kid_tt(&[(date(2026, 11, 25), vec![a, b, lesson(9, 50, "WF")])]);
        let f = build_one(warsaw(2026, 11, 25, 7, 0), &tt).featured.unwrap();
        assert!(f.lessons[0].cancelled);
        assert_eq!(f.lessons[0].flag, None);
        assert!(!f.lessons[1].cancelled);
        assert_eq!(f.lessons[1].flag.as_deref(), Some("zast."));
        assert_eq!(f.lessons[1].subject, "Biologia");
        assert_eq!(f.lessons[2].flag, None);
    }

    #[test]
    fn kids_are_independent_and_missing_timetable_is_unavailable() {
        let cfg = config(2);
        let tt = standard_tt();
        let now = warsaw(2026, 11, 25, 7, 0);
        let inputs = FamilyInputs {
            now,
            cfg: &cfg,
            calendar: None,
            weather: None,
            timetables: vec![Some(&tt)],
        };
        let kids = build(&inputs).kids;
        assert_eq!(kids.len(), 2);
        assert!(kids[0].featured.is_some());
        assert_eq!(kids[1].label, "Kid 2");
        assert!(kids[1].featured.is_none());
        assert!(kids[1].summary.is_none());
        assert!(kids[1].empty.is_none());
        assert_eq!(kids[1].note.as_deref(), Some("Plan lekcji niedostępny"));
    }

    #[test]
    fn stale_timetable_sets_note_and_keeps_data() {
        let mut tt = standard_tt();
        tt.fetched_at = warsaw(2026, 11, 24, 4, 0).with_timezone(&Utc);
        let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
        assert_eq!(kid.note.as_deref(), Some("stan na wt. 4:00"));
        assert!(kid.featured.is_some());
    }

    fn cal_view(now: DateTime<Tz>, events: &[String], days: u32) -> CalendarCol {
        cal_view_fetched(now, events, days, Duration::zero())
    }

    fn cal_view_fetched(
        now: DateTime<Tz>,
        events: &[String],
        days: u32,
        age: Duration,
    ) -> CalendarCol {
        let mut cfg = config(0);
        cfg.calendar_days = days;
        let cal = stamped(ics(events), now.with_timezone(&Utc) - age);
        let inputs = FamilyInputs {
            now,
            cfg: &cfg,
            calendar: Some(&cal),
            weather: None,
            timetables: vec![],
        };
        build(&inputs).calendar
    }

    fn line(time: &str, title: &str, location: Option<&str>) -> EventLine {
        EventLine {
            time: time.into(),
            title: title.into(),
            location: location.map(Into::into),
        }
    }

    fn week_labels(c: &CalendarCol) -> Vec<&str> {
        c.week
            .as_ref()
            .unwrap()
            .days
            .iter()
            .map(|d| d.label.as_str())
            .collect()
    }

    #[test]
    fn before_switch_features_today_and_lists_the_rest_of_the_week() {
        let events = [
            vevent(1, "Zakończone", "20261125T150000", "20261125T160000", false),
            located(
                vevent(2, "Trwa", "20261125T163000", "20261125T173000", false),
                "Dom\\nul. Długa 1",
            ),
            vevent(3, "Babcia", "20261126", "20261127", true),
            located(
                vevent(4, "Pianino", "20261126T171500", "20261126T181500", false),
                "Szkoła muzyczna",
            ),
            vevent(5, "Poza oknem", "20261202T100000", "20261202T110000", false),
            vevent(6, "   ", "20261126T100000", "20261126T110000", false),
        ];
        let c = cal_view(warsaw(2026, 11, 25, 17, 0), &events, 7);
        assert_eq!(c.heading, "DZISIAJ");
        assert_eq!(c.featured, vec![line("16:30–17:30", "Trwa", Some("Dom"))]);
        assert_eq!(c.featured_empty, None);
        let week = c.week.unwrap();
        assert_eq!(week.heading, "NASTĘPNE DNI");
        assert_eq!(week.empty, None);
        assert_eq!(week.days.len(), 1);
        assert_eq!(week.days[0].label, "Jutro");
        assert_eq!(
            week.days[0].events,
            vec![
                line("cały dzień", "Babcia", None),
                line("17:15–18:15", "Pianino", None),
            ]
        );
        assert_eq!(c.more, None);
        assert_eq!(c.note, None);
    }

    fn evening_events() -> Vec<String> {
        vec![
            located(
                vevent(1, "Wywiadówka", "20261125T180000", "20261125T200000", false),
                "SP 12",
            ),
            vevent(2, "Imieniny", "20261125", "20261126", true),
            vevent(3, "Babcia", "20261126", "20261127", true),
            located(
                vevent(4, "Pianino", "20261126T171500", "20261126T181500", false),
                "Szkoła muzyczna",
            ),
            vevent(
                5,
                "Nocny pociąg",
                "20261125T220000",
                "20261126T020000",
                false,
            ),
            vevent(6, "Kino", "20261127T190000", "20261127T210000", false),
        ]
    }

    #[test]
    fn after_switch_stays_on_today_while_an_event_is_left() {
        let c = cal_view(warsaw(2026, 11, 25, 19, 0), &evening_events(), 7);
        assert_eq!(c.heading, "DZISIAJ");
        assert_eq!(
            c.featured,
            vec![
                line("cały dzień", "Imieniny", None),
                line("18:00–20:00", "Wywiadówka", Some("SP 12")),
                line("od 22:00", "Nocny pociąg", None),
            ]
        );
        assert_eq!(week_labels(&c), vec!["Jutro", "pt. 27"]);
    }

    #[test]
    fn after_switch_features_tomorrow_once_today_is_done() {
        // Wywiadówka ends at 20:00; the all-day event and the overnight train
        // do not hold off the switch.
        let c = cal_view(warsaw(2026, 11, 25, 20, 0), &evening_events(), 7);
        assert_eq!(c.heading, "JUTRO");
        assert_eq!(
            c.featured,
            vec![
                line("cały dzień", "Babcia", None),
                line("do 2:00", "Nocny pociąg", None),
                line("17:15–18:15", "Pianino", Some("Szkoła muzyczna")),
            ]
        );
        assert_eq!(week_labels(&c), vec!["Dziś", "pt. 27"]);
        let days = &c.week.unwrap().days;
        assert_eq!(days[0].events, vec![line("cały dzień", "Imieniny", None)]);
        assert_eq!(days[1].events, vec![line("19:00–21:00", "Kino", None)]);
    }

    #[test]
    fn one_day_window_still_features_tomorrow_after_the_switch() {
        let events = [
            vevent(1, "Pianino", "20261126T171500", "20261126T181500", false),
            vevent(
                2,
                "Nocny pociąg",
                "20261125T220000",
                "20261126T020000",
                false,
            ),
            vevent(3, "Kino", "20261127T190000", "20261127T210000", false),
        ];
        let c = cal_view(warsaw(2026, 11, 25, 20, 0), &events, 1);
        assert_eq!(c.heading, "JUTRO");
        assert_eq!(
            c.featured,
            vec![
                line("do 2:00", "Nocny pociąg", None),
                line("17:15–18:15", "Pianino", None),
            ]
        );
        assert_eq!(c.week.unwrap().empty, Some("Brak wydarzeń"));
        // Before the switch the window is just today.
        let c = cal_view(warsaw(2026, 11, 25, 7, 0), &events, 1);
        assert_eq!(c.heading, "DZISIAJ");
        assert_eq!(c.featured, vec![line("od 22:00", "Nocny pociąg", None)]);
        assert_eq!(c.week.unwrap().empty, Some("Brak wydarzeń"));
    }

    #[test]
    fn switch_waits_for_switch_at_even_when_today_is_done() {
        let c = cal_view(warsaw(2026, 11, 25, 17, 0), &[], 7);
        assert_eq!(c.heading, "DZISIAJ");
        let c = cal_view(warsaw(2026, 11, 25, 18, 0), &[], 7);
        assert_eq!(c.heading, "JUTRO");
    }

    #[test]
    fn events_crossing_midnight_get_open_ended_times() {
        let events = [
            vevent(1, "Obóz", "20261124T100000", "20261126T100000", false),
            vevent(2, "Noc", "20261124T200000", "20261125T090000", false),
            vevent(3, "Do północy", "20261125T220000", "20261126T000000", false),
            vevent(4, "Impreza", "20261125T230000", "20261126T010000", false),
        ];
        let c = cal_view(warsaw(2026, 11, 25, 7, 0), &events, 7);
        assert_eq!(
            c.featured,
            vec![
                line("cały dzień", "Obóz", None),
                line("do 9:00", "Noc", None),
                line("22:00–0:00", "Do północy", None),
                line("od 23:00", "Impreza", None),
            ]
        );
        assert!(c.week.unwrap().days.is_empty());
    }

    #[test]
    fn multi_day_all_day_event_is_listed_under_each_day() {
        let events = [vevent(1, "Wycieczka", "20261126", "20261129", true)];
        let c = cal_view(warsaw(2026, 11, 25, 7, 0), &events, 3);
        assert_eq!(c.featured_empty, Some("Brak wydarzeń"));
        assert!(c.featured.is_empty());
        assert_eq!(week_labels(&c), vec!["Jutro", "pt. 27"]);
    }

    #[test]
    fn empty_calendar_says_so_in_both_sections() {
        let c = cal_view(warsaw(2026, 11, 25, 7, 0), &[], 7);
        assert_eq!(c.featured_empty, Some("Brak wydarzeń"));
        let week = c.week.unwrap();
        assert!(week.days.is_empty());
        assert_eq!(week.empty, Some("Brak wydarzeń"));
        assert_eq!(c.more, None);
    }

    fn hourly_events(day: u32, n: usize, location: Option<&str>) -> Vec<String> {
        (0..n)
            .map(|i| {
                let ev = vevent(
                    i,
                    &format!("Wydarzenie {i}"),
                    &format!("202611{day}T{:02}0000", 8 + i),
                    &format!("202611{day}T{:02}3000", 8 + i),
                    false,
                );
                match location {
                    Some(l) => located(ev, l),
                    None => ev,
                }
            })
            .collect()
    }

    fn shown(c: &CalendarCol) -> usize {
        c.featured.len()
            + c.week
                .as_ref()
                .map_or(0, |w| w.days.iter().map(|d| d.events.len()).sum())
    }

    #[test]
    fn calendar_count_includes_collapsed_featured_events() {
        let now = warsaw(2026, 11, 25, 7, 0);
        let c = cal_view(now, &hourly_events(25, 12, Some("Hala")), 7);
        assert!(c.featured.len() < 12 && c.more.is_some(), "{:?}", c.more);
        assert_eq!(c.count.as_deref(), Some("12"));
        let none = cal_view(now, &hourly_events(26, 2, None), 7);
        assert_eq!(none.count, None);
    }

    #[test]
    fn week_overflow_collapses_to_more_line() {
        let now = warsaw(2026, 11, 25, 7, 0);
        // "Brak wydarzeń" today (28px), week label (36px) and day label (26px),
        // then 28px rows: 9 rows take 342px and fit the 365px column.
        let c = cal_view(now, &hourly_events(26, 9, Some("Hala")), 7);
        assert_eq!((shown(&c), c.more), (9, None));
        // The 15px stale note leaves 350px; reserving 25px for "+N więcej" leaves
        // a 325px budget: of 10 rows (370px), 8 fit.
        let stale = cal_view_fetched(now, &hourly_events(26, 10, None), 7, Duration::hours(3));
        assert!(stale.note.is_some());
        assert_eq!(shown(&stale), 8);
        assert_eq!(stale.more.as_deref(), Some("+2 więcej"));
        // 10 rows (370px) overflow: 8 fit the 340px budget.
        let c = cal_view(now, &hourly_events(26, 10, None), 7);
        assert_eq!(shown(&c), 8);
        assert_eq!(c.more.as_deref(), Some("+2 więcej"));
    }

    #[test]
    fn featured_rows_with_locations_take_room_first() {
        let now = warsaw(2026, 11, 25, 7, 0);
        // Located rows are 44px. 6 (264px) plus the empty week (66px) fit.
        let c = cal_view(now, &hourly_events(25, 6, Some("Hala")), 7);
        assert_eq!((shown(&c), c.more), (6, None));
        assert!(c.week.is_some());
        // 7 (308px) leave no room for the empty week, which is dropped silently.
        let c = cal_view(now, &hourly_events(25, 7, Some("Hala")), 7);
        assert_eq!((shown(&c), c.more), (7, None));
        assert!(c.week.is_none());
        // 8 (352px) still fit; the empty week has no room and must not push
        // an event into "+N więcej".
        let c = cal_view(now, &hourly_events(25, 8, Some("Hala")), 7);
        assert_eq!((shown(&c), c.more), (8, None));
        assert!(c.week.is_none());
        // 9 (396px) overflow the 345px budget: 7 fit.
        let c = cal_view(now, &hourly_events(25, 9, Some("Hala")), 7);
        assert_eq!(shown(&c), 7);
        assert_eq!(c.more.as_deref(), Some("+2 więcej"));
        // A week event that no longer fits is counted as hidden.
        let mut events = hourly_events(25, 7, Some("Hala"));
        events.push(vevent(
            99,
            "Jutro",
            "20261126T100000",
            "20261126T110000",
            false,
        ));
        let c = cal_view(now, &events, 7);
        assert_eq!(shown(&c), 7);
        assert_eq!(c.more.as_deref(), Some("+1 więcej"));
    }

    #[test]
    fn header_splits_the_date_and_uses_the_compact_weather_format() {
        let now = warsaw(2026, 11, 25, 7, 0);
        let s = sample_inputs(now);
        let h = family_header(&s, now);
        assert_eq!(
            (h.weekday.as_str(), h.rest.as_str()),
            ("Środa,", "25 listopada")
        );
        let w = h.weather.as_ref().unwrap();
        assert_eq!(w.temp, "4°");
        assert_eq!(w.condition, "Pochmurno");
        assert_eq!(w.icon, "cloudy");
        assert_eq!(detail(&h), Some("↑6° ↓1° · deszcz 30% od 15:00"));
        assert_eq!(h.note, None);

        let now = warsaw(2026, 11, 25, 19, 0);
        let s = sample_inputs(now);
        assert_eq!(
            detail(&family_header(&s, now)),
            Some("jutro: ↑3° ↓−1° · śnieg")
        );
    }

    #[test]
    fn missing_weather_leaves_the_header_note() {
        let now = warsaw(2026, 11, 25, 7, 0);
        let mut s = sample_inputs(now);
        s.weather = None;
        let h = family_header(&s, now);
        assert_eq!(h.weather, None);
        assert_eq!(h.note.as_deref(), Some(pl::WEATHER_UNAVAILABLE));
    }

    fn detail(h: &Header) -> Option<&str> {
        h.weather.as_ref()?.detail.as_deref()
    }

    #[test]
    fn weather_fetched_yesterday_is_matched_by_date() {
        // Forecast covers the 25th and 26th; it is now the 26th, then the 27th.
        let now = warsaw(2026, 11, 26, 7, 0);
        let s = sample_inputs(now);
        assert_eq!(detail(&family_header(&s, now)), Some("↑3° ↓−1°"));
        let now = warsaw(2026, 11, 26, 19, 0);
        let s = sample_inputs(now);
        assert_eq!(detail(&family_header(&s, now)), None);
        let now = warsaw(2026, 11, 27, 7, 0);
        let s = sample_inputs(now);
        assert_eq!(detail(&family_header(&s, now)), None);
    }

    #[test]
    fn precip_before_current_hour_is_ignored() {
        let now = warsaw(2026, 11, 25, 16, 0);
        let s = sample_inputs(now);
        assert_eq!(detail(&family_header(&s, now)), Some("↑6° ↓1°"));
        let now = warsaw(2026, 11, 25, 15, 20);
        let s = sample_inputs(now);
        assert!(
            detail(&family_header(&s, now))
                .unwrap()
                .ends_with("deszcz 30% od 15:00")
        );
    }

    #[test]
    fn weather_from_before_midnight_is_not_drawn_as_current() {
        // Fetched at 23:55, now 00:05: yesterday's temperature is not current.
        let now = warsaw(2026, 11, 25, 0, 5);
        let mut s = sample_inputs(now);
        s.weather.as_mut().unwrap().fetched_at = now.with_timezone(&Utc) - Duration::minutes(10);
        let h = family_header(&s, now);
        assert_eq!(h.weather, None);
        assert_eq!(h.note.as_deref(), Some("stan na wt. 23:55"));

        // Fetched just now, but the conditions are from 23:45 yesterday.
        let mut s = sample_inputs(now);
        s.weather.as_mut().unwrap().data.current_at =
            Some(date(2026, 11, 24).and_hms_opt(23, 45, 0).unwrap());
        let h = family_header(&s, now);
        assert_eq!(h.weather, None);
        assert_eq!(h.note.as_deref(), Some("stan na 0:00"));
    }

    #[test]
    fn stale_and_missing_sources_set_notes() {
        let now = warsaw(2026, 11, 25, 12, 0);
        let mut s = sample_inputs(now);
        s.weather.as_mut().unwrap().fetched_at = now.with_timezone(&Utc) - Duration::hours(4);
        s.calendar = None;
        let v = build(&s.inputs(now));
        assert_eq!(v.header.note.as_deref(), Some("stan na 8:00"));
        assert!(v.header.weather.is_some());
        assert_eq!(v.calendar.note.as_deref(), Some("Kalendarz niedostępny"));
        assert!(v.calendar.featured.is_empty());
        assert_eq!(v.calendar.featured_empty, None);
        assert!(v.calendar.week.is_none());

        s.weather = None;
        let v = build(&s.inputs(now));
        assert_eq!(v.header.note.as_deref(), Some("Pogoda niedostępna"));
        assert_eq!(v.header.weather, None);
        assert_eq!(v.header.rest, "25 listopada");
    }

    fn family_header(s: &Sample, now: DateTime<Tz>) -> Header {
        build(&s.inputs(now)).header
    }

    #[test]
    fn stale_calendar_keeps_data_with_note() {
        let now = warsaw(2026, 11, 25, 12, 0);
        let mut s = sample_inputs(now);
        s.calendar.as_mut().unwrap().fetched_at = now.with_timezone(&Utc) - Duration::hours(3);
        let v = build(&s.inputs(now));
        assert_eq!(v.calendar.note.as_deref(), Some("stan na 9:00"));
        assert!(!v.calendar.featured.is_empty());
    }

    #[test]
    fn fixtures_build_and_serialize() {
        let m = sample_view_morning();
        assert_eq!(m.kids.len(), 2);
        assert_eq!(
            m.kids[0].featured.as_ref().unwrap().title(),
            "Dziś · 8:00–14:25"
        );
        let e = sample_view_evening();
        assert_eq!(
            e.kids[1].featured.as_ref().unwrap().title(),
            "Jutro · 8:00–11:40"
        );
        let w = worst_case_view();
        assert_eq!(w.calendar.more.as_deref(), Some("+5 więcej"));
        assert!(w.calendar.note.is_some());
        assert_eq!(w.kids[0].featured.as_ref().unwrap().lessons.len(), 9);
        serde_json::to_string(&w).unwrap();
    }
}

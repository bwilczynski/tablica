//! Polish on-screen strings and formatters. Plain lookup tables: chrono's locale
//! formatting does not produce genitive month names.

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime};
use chrono_tz::Tz;

pub const OVERDUE_HEADER: &str = "Zaległe";
pub const TODAY_HEADER: &str = "Dziś";
pub const TOMORROW_HEADER: &str = "Jutro";
/// Shown by the template for a day without tasks.
#[allow(dead_code)] // rendered by the template, not by Rust
pub const EMPTY_DAY: &str = "—";
pub const TASKS_NO_DATA: &str = "Zadania: brak danych";
pub const DUE_TODAY: &str = "dziś";
pub const DUE_YESTERDAY: &str = "wczoraj";

const WEEKDAYS_LONG: [&str; 7] = [
    "Poniedziałek",
    "Wtorek",
    "Środa",
    "Czwartek",
    "Piątek",
    "Sobota",
    "Niedziela",
];
const WEEKDAYS_SHORT2: [&str; 7] = ["pn", "wt", "śr", "cz", "pt", "sb", "nd"];
const MONTHS_GENITIVE: [&str; 12] = [
    "stycznia",
    "lutego",
    "marca",
    "kwietnia",
    "maja",
    "czerwca",
    "lipca",
    "sierpnia",
    "września",
    "października",
    "listopada",
    "grudnia",
];

fn weekday_idx(d: NaiveDate) -> usize {
    d.weekday().num_days_from_monday() as usize
}

/// "Niedziela, 29 listopada"
pub fn date_header(d: NaiveDate) -> String {
    format!(
        "{}, {} {}",
        weekday_long(d),
        d.day(),
        MONTHS_GENITIVE[d.month0() as usize]
    )
}

/// "Wtorek"
pub fn weekday_long(d: NaiveDate) -> &'static str {
    WEEKDAYS_LONG[weekday_idx(d)]
}

/// "pt"
pub fn weekday_short2(d: NaiveDate) -> &'static str {
    WEEKDAYS_SHORT2[weekday_idx(d)]
}

/// "24.11"
pub fn dd_mm(d: NaiveDate) -> String {
    format!("{:02}.{:02}", d.day(), d.month())
}

/// "nd. 29.11"
pub fn abs_header(d: NaiveDate) -> String {
    format!("{}. {}", weekday_short2(d), dd_mm(d))
}

/// "+2 więcej"
pub fn more(n: usize) -> String {
    format!("+{n} więcej")
}

/// "+3 zaległe"
pub fn overdue_more(n: usize) -> String {
    format!("+{n} zaległe")
}

/// "09:00"
pub fn hhmm(t: NaiveTime) -> String {
    t.format("%H:%M").to_string()
}

/// "Zadania: stan na 13:45", dated ("28.11 23:40") when `at` is before `today`.
pub fn tasks_stale(at: DateTime<Tz>, today: NaiveDate) -> String {
    let time = hhmm(at.time());
    if at.date_naive() < today {
        format!("Zadania: stan na {} {time}", dd_mm(at.date_naive()))
    } else {
        format!("Zadania: stan na {time}")
    }
}

//! Polish on-screen strings and formatters. Plain lookup tables: chrono's locale
//! formatting does not produce genitive month names.

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime};
use chrono_tz::Tz;
use tablica_weather::{Condition, PrecipKind};

/// Shown instead of the dashboard when there is no `[homelab]` section.
pub const HOMELAB_PLACEHOLDER: &str = "Homelab: wkrótce";
pub const OVERDUE_HEADER: &str = "Zaległe";
pub const TODAY_HEADER: &str = "Dziś";
pub const UPCOMING_HEADER: &str = "Wkrótce";
/// Shown under the mug, when nothing is overdue or due this week.
pub const EMPTY_TODAY: &str = "Możesz iść na kawę.";
pub const TASKS_NO_DATA: &str = "Zadania: brak danych";
pub const DUE_TODAY: &str = "dziś";
pub const DUE_YESTERDAY: &str = "wczoraj";
pub const DUE_TOMORROW: &str = "jutro";
pub const DUE_DAY_AFTER: &str = "pojutrze";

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

/// The header's two date parts: ("Niedziela,", "29 listopada").
pub fn date_parts(d: NaiveDate) -> (String, String) {
    (
        format!("{},", weekday_long(d)),
        format!("{} {}", d.day(), MONTHS_GENITIVE[d.month0() as usize]),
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

/// A coming day: "jutro", "pojutrze", then "cz. 03.12".
pub fn relative_day(d: NaiveDate, today: NaiveDate) -> String {
    match (d - today).num_days() {
        1 => DUE_TOMORROW.to_string(),
        2 => DUE_DAY_AFTER.to_string(),
        _ => abs_header(d),
    }
}

/// "2 dni temu"; every count from 2 takes "dni".
pub fn days_ago(n: i64) -> String {
    format!("{n} dni temu")
}

/// "+2 więcej"
pub fn more(n: usize) -> String {
    format!("+{n} więcej")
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

// ---- right column: health -------------------------------------------------

/// The label above the calm state's status rows.
pub const HOMELAB_LABEL: &str = "Homelab";
pub const FORECAST_LABEL: &str = "Prognoza";
pub const ROW_INTERNET: &str = "Internet";
pub const ROW_NETWORK: &str = "Sieć";
pub const ROW_NAS: &str = "NAS";
pub const ROW_DISK: &str = "Dysk";
pub const ROW_UPDATES: &str = "Aktualizacje";
pub const ROW_ALARMS: &str = "Alarmy";
/// A row value that could not be read.
pub const UNKNOWN: &str = "?";
/// A row value that is fine but has no number.
pub const OK: &str = "✓";
pub const UPDATES_MARK: &str = "↑";
/// U+26A0: Inter has no flag glyph (U+2691).
pub const ALARMS_MARK: &str = "⚠";

pub const UNIFI_NO_DATA: &str = "UniFi: brak danych";
pub const NAS_NO_DATA: &str = "NAS: brak danych";
pub const WEATHER_NO_DATA: &str = "Pogoda: brak danych";
pub const DEVICES_PROBLEM: &str = "Urządzenia: problem";
pub const WIFI_PROBLEM: &str = "Wi-Fi: problemy";
pub const WIRED_PROBLEM: &str = "Sieć przewodowa: problemy";
pub const NAS_WARNING: &str = "NAS: ostrzeżenie";
pub const VOLUMES_PROBLEM: &str = "Wolumin: problem";
pub const DISKS_PROBLEM: &str = "Dyski: problem";
pub const BACKUPS_PROBLEM: &str = "Kopia zapasowa: problem";
pub const CONTAINERS_PROBLEM: &str = "Kontenery: problem";
pub const TWYDO_SYNC: &str = "Twydo: synchronizacja";
pub const ROW_DNS: &str = "DNS";
pub const DNS_DOWN: &str = "DNS nie działa";
pub const DNS_NO_ANSWER: &str = "Pi-hole nie odpowiada";
pub const DNS_BLOCKING_OFF: &str = "DNS: blokowanie wyłączone";
pub const DNS_HOME_ZONE: &str = "DNS: brak strefy domowej";
pub const DNS_NO_DATA: &str = "DNS: brak danych";

/// Polish plural form index: 0 for one, 1 for 2–4 (not 12–14), 2 otherwise.
fn plural(n: usize) -> usize {
    match (n % 10, n % 100) {
        _ if n == 1 => 0,
        (2..=4, r) if !(12..=14).contains(&r) => 1,
        _ => 2,
    }
}

/// "1 urządzenie offline", "2 urządzenia offline", "5 urządzeń offline"
pub fn devices_offline(n: usize) -> String {
    let word = ["urządzenie", "urządzenia", "urządzeń"][plural(n)];
    format!("{n} {word} offline")
}

/// "przerwa", "przerwy", "przerw"
pub fn przerwy(n: usize) -> &'static str {
    ["przerwa", "przerwy", "przerw"][plural(n)]
}

/// "1 klient", "21 klientów" (a masculine-personal noun: 2–4 take the genitive too).
pub fn clients(n: usize) -> String {
    if n == 1 {
        "1 klient".to_string()
    } else {
        format!("{n} klientów")
    }
}

/// "Internet 1 nie działa"
pub fn wan_down(name: &str) -> String {
    format!("{name} nie działa")
}

/// "Internet 1: słabe łącze"
pub fn wan_weak(name: &str) -> String {
    format!("{name}: słabe łącze")
}

/// "od 14:20"
pub fn since(at: &str) -> String {
    format!("od {at}")
}

/// "działa Internet 2"
pub fn works(name: &str) -> String {
    format!("działa {name}")
}

/// "120 ms"
pub fn ms(n: i64) -> String {
    format!("{n} ms")
}

/// "97%", followed by " w 24h" when the window is a day.
pub fn availability(pct: f64, day_window: bool) -> String {
    if day_window {
        format!("{pct:.0}% w 24h")
    } else {
        format!("{pct:.0}%")
    }
}

/// "2 przerwy w 24h"
pub fn outages(n: usize) -> String {
    format!("{n} {} w 24h", przerwy(n))
}

/// "73%"
pub fn percent(pct: f64) -> String {
    format!("{pct:.0}%")
}

/// "2 do adopcji"
pub fn devices_pending(n: usize) -> String {
    format!("{n} do adopcji")
}

// Notes after a row's or chip's value, for an area at info.

/// The mark of an area at info, in place of `✓`.
pub const INFO_MARK: &str = "⚠";
/// Between a value and its note, and between notes.
pub const NOTE_SEP: &str = " · ";
/// A volume or pool being repaired.
pub const REPAIRING: &str = "odbudowa";

/// "2 przerwy": past outages, without the window.
pub fn outages_note(n: usize) -> String {
    format!("{n} {}", przerwy(n))
}

/// "99,8%": cut, not rounded, to one decimal, so it never reads as 100%.
pub fn availability_note(pct: f64) -> String {
    let tenths = (pct * 10.0).floor() as i64;
    format!("{},{}%", tenths / 10, tenths % 10)
}

/// "Internet 2: 1 przerwa"
pub fn named(name: &str, note: &str) -> String {
    format!("{name}: {note}")
}

/// "1 aktualizuje", "3 aktualizują"
pub fn upgrading(n: usize) -> String {
    let verb = if plural(n) == 1 {
        "aktualizują"
    } else {
        "aktualizuje"
    };
    format!("{n} {verb}")
}

/// "1 w konfiguracji": provisioning or adopting.
pub fn configuring(n: usize) -> String {
    format!("{n} w konfiguracji")
}

/// "2 słabe Wi-Fi": clients with a poor Wi-Fi experience.
pub fn poor_wifi(n: usize) -> String {
    format!("{n} słabe Wi-Fi")
}

/// "+2"
pub fn more_cards(n: usize) -> String {
    format!("+{n}")
}

/// "14:20" on `today`, otherwise "28.11 23:40".
pub fn stamp(at: DateTime<Tz>, today: NaiveDate) -> String {
    let time = hhmm(at.time());
    if at.date_naive() == today {
        time
    } else {
        format!("{} {time}", dd_mm(at.date_naive()))
    }
}

/// "stan na 13:45", dated ("stan na 28.11 23:40") when from an earlier day.
pub fn as_of(at: DateTime<Tz>, today: NaiveDate) -> String {
    format!("stan na {}", stamp(at, today))
}

/// Cuts `s` to `max` characters, the last being "…".
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

// ---- right column: weather ------------------------------------------------

/// Rounded whole degrees with a typographic minus ("−2°"); never "−0°".
pub fn temp(c: f32) -> String {
    let r = c.round() as i32;
    if r < 0 {
        format!("−{}°", -r)
    } else {
        format!("{r}°")
    }
}

/// "↑6° ↓1°"
pub fn high_low(max: f32, min: f32) -> String {
    format!("↑{} ↓{}", temp(max), temp(min))
}

/// "Pochmurno"
pub fn condition(c: Condition) -> &'static str {
    match c {
        Condition::Clear => "Bezchmurnie",
        Condition::PartlyCloudy => "Częściowe zachmurzenie",
        Condition::Cloudy => "Pochmurno",
        Condition::Fog => "Mgła",
        Condition::Rain => "Deszcz",
        Condition::Snow => "Śnieg",
        Condition::Storm => "Burza",
    }
}

/// "deszcz od 15:00"
pub fn precip(kind: PrecipKind, at: NaiveTime) -> String {
    let word = match kind {
        PrecipKind::Rain => "deszcz",
        PrecipKind::Snow => "śnieg",
    };
    format!("{word} od {}", hhmm(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_day_forms() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let on = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        assert_eq!(relative_day(on(1), today), "jutro");
        assert_eq!(relative_day(on(2), today), "pojutrze");
        assert_eq!(relative_day(on(3), today), "cz. 03.12");
        assert_eq!(relative_day(on(6), today), "nd. 06.12");
    }

    #[test]
    fn days_ago_forms() {
        assert_eq!(days_ago(2), "2 dni temu");
        assert_eq!(days_ago(6), "6 dni temu");
    }
}

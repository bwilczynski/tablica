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

// ---- header: weather and freshness ---------------------------------------

pub const WEATHER_NO_DATA: &str = "Pogoda: brak danych";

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

// ---- right pane: status board, in English ---------------------------------

/// The status board's strings. The right pane is in English; everything else
/// stays Polish.
pub(crate) mod en {
    use chrono::{DateTime, NaiveDate};
    use chrono_tz::Tz;

    pub const NETWORK: &str = "Network";
    pub const NAS: &str = "NAS";
    pub const STORAGE: &str = "Storage";
    pub const DISKS: &str = "Disks";
    pub const CONTAINERS: &str = "Containers";
    pub const BACKUPS: &str = "Backups";
    pub const UPDATES: &str = "Updates";
    pub const DNS: &str = "DNS";
    pub const TWYDO_SYNC: &str = "Twydo sync";
    /// A no-data tile's line 1, in place of the numbers.
    pub const WAN: &str = "WAN";
    pub const WIFI: &str = "Wi-Fi";
    pub const LAN: &str = "LAN";
    pub const OFFLINE: &str = "offline";
    pub const NO_DATA: &str = "no data";
    pub const SIGNAL_OK: &str = "signal OK";
    pub const FIRMWARE_OK: &str = "firmware OK";
    /// The wired tile's line 3 when the firmware updates could not be read.
    pub const FIRMWARE_UNKNOWN: &str = "firmware ?";
    pub const PROBLEM: &str = "problem";
    pub const PIHOLE_DOWN: &str = "Pi-hole not answering";
    pub const BLOCKING_OFF: &str = "blocking off";
    /// A value that could not be read.
    pub const UNKNOWN: &str = "?";
    /// A big number that could not be read.
    pub const DASH: &str = "–";
    /// Between the parts of a note or a strip.
    pub const SEP: &str = " · ";
    /// Between an area's problem lines on a row's second line.
    pub const PROBLEM_SEP: &str = "; ";
    /// The strip's label for devices waiting to be adopted.
    pub const PENDING: &str = "pending";

    fn counted(n: usize, one: &str, many: &str) -> String {
        format!("{n} {}", if n == 1 { one } else { many })
    }

    /// The largest whole unit: "14 min", "5 h", "1 day", "12 days"; never "0 min".
    pub fn uptime(secs: i64) -> String {
        let secs = secs.max(0);
        if secs >= 86_400 {
            counted((secs / 86_400) as usize, "day", "days")
        } else if secs >= 3600 {
            format!("{} h", secs / 3600)
        } else {
            format!("{} min", (secs / 60).max(1))
        }
    }

    /// "up 12 days"
    pub fn up(secs: i64) -> String {
        format!("up {}", uptime(secs))
    }

    /// "down 14 min"
    pub fn down(secs: i64) -> String {
        format!("down {}", uptime(secs))
    }

    /// "99.98%"; a full "100%" without decimals, which would not fit a tile.
    pub fn pct2(pct: f64) -> String {
        match format!("{pct:.2}") {
            s if s == "100.00" => "100%".to_string(),
            s => format!("{s}%"),
        }
    }

    /// "73%"
    pub fn pct0(pct: f64) -> String {
        format!("{pct:.0}%")
    }

    /// "13 ms"
    pub fn ms(n: i64) -> String {
        format!("{n} ms")
    }

    /// "41°C"
    pub fn deg(c: i64) -> String {
        format!("{c}°C")
    }

    /// "1 AP", "3 APs"
    pub fn aps(n: usize) -> String {
        counted(n, "AP", "APs")
    }

    /// "2 sw."
    pub fn switches(n: usize) -> String {
        format!("{n} sw.")
    }

    /// The word after a client count: "client", "clients".
    pub fn clients(n: usize) -> &'static str {
        if n == 1 { "client" } else { "clients" }
    }

    /// "2 weak"
    pub fn weak(n: usize) -> String {
        format!("{n} weak")
    }

    /// "1 FW update", "2 FW updates"
    pub fn fw_updates(n: usize) -> String {
        counted(n, "FW update", "FW updates")
    }

    /// "5/5 devices"
    pub fn devices(online: usize, total: usize) -> String {
        format!("{online}/{total} devices")
    }

    /// "⚠ 1 alarm", "⚠ 3 alarms"
    pub fn alarms(n: usize) -> String {
        format!("⚠ {}", counted(n, "alarm", "alarms"))
    }

    /// "1 task", "2 tasks"
    pub fn tasks(n: usize) -> String {
        counted(n, "task", "tasks")
    }

    /// "2 behind"
    pub fn behind(n: usize) -> String {
        format!("{n} behind")
    }

    /// "2 unchecked": containers whose release could not be looked up.
    pub fn unchecked(n: usize) -> String {
        format!("{n} unchecked")
    }

    /// "19/21"
    pub fn ratio(n: usize, total: usize) -> String {
        format!("{n}/{total}")
    }

    /// "as of 14:05" today, "as of 17.12" from an earlier day.
    pub fn as_of(at: DateTime<Tz>, today: NaiveDate) -> String {
        if at.date_naive() == today {
            format!("as of {}", at.format("%H:%M"))
        } else {
            format!("as of {}", at.format("%d.%m"))
        }
    }

    /// "via Internet 2"
    pub fn via(name: &str) -> String {
        format!("via {name}")
    }

    /// "1 outage", "2 outages"
    pub fn outages(n: usize) -> String {
        counted(n, "outage", "outages")
    }

    /// "Internet 2 offline"
    pub fn wan_offline(name: &str) -> String {
        format!("{name} {OFFLINE}")
    }

    /// "Internet 2: 2 outages"
    pub fn named(name: &str, what: &str) -> String {
        format!("{name}: {what}")
    }

    /// "offline: Garage AP, Attic SW"
    pub fn listed(label: &str, names: &[&str]) -> String {
        format!("{label}: {}", names.join(", "))
    }

    /// "home zone missing: nas.home.example"
    pub fn home_zone(name: &str) -> String {
        format!("home zone missing: {name}")
    }
}

#[cfg(test)]
mod en_tests {
    use super::en;
    use chrono::{NaiveDate, TimeZone};
    use chrono_tz::Europe::Warsaw;

    #[test]
    fn en_formatters() {
        for (secs, want) in [
            (14 * 60, "14 min"),
            (5 * 3600, "5 h"),
            (86_400, "1 day"),
            (12 * 86_400, "12 days"),
            (59, "1 min"),
            (3599, "59 min"),
            (86_399, "23 h"),
        ] {
            assert_eq!(en::uptime(secs), want, "{secs}");
        }
        assert_eq!(en::up(12 * 86_400), "up 12 days");
        assert_eq!(en::down(14 * 60), "down 14 min");
        assert_eq!(en::pct2(99.98), "99.98%");
        // "100.00%" does not fit a tile.
        assert_eq!(en::pct2(100.0), "100%");
        assert_eq!(en::pct2(99.999), "100%");
        assert_eq!(en::pct0(73.0), "73%");
        assert_eq!(en::aps(1), "1 AP");
        assert_eq!(en::aps(3), "3 APs");
        assert_eq!(en::switches(2), "2 sw.");
        assert_eq!(en::clients(1), "client");
        assert_eq!(en::clients(17), "clients");
        assert_eq!(en::weak(2), "2 weak");
        assert_eq!(en::fw_updates(1), "1 FW update");
        assert_eq!(en::fw_updates(2), "2 FW updates");
        assert_eq!(en::devices(5, 5), "5/5 devices");
        assert_eq!(en::alarms(1), "⚠ 1 alarm");
        assert_eq!(en::alarms(3), "⚠ 3 alarms");
        assert_eq!(en::tasks(1), "1 task");
        assert_eq!(en::tasks(2), "2 tasks");
        assert_eq!(en::behind(2), "2 behind");
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let at = |d, h, m| Warsaw.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        assert_eq!(en::as_of(at(18, 14, 5), today), "as of 14:05");
        assert_eq!(en::as_of(at(17, 23, 40), today), "as of 17.12");
        assert_eq!(en::via("Internet 2"), "via Internet 2");
        assert_eq!(en::outages(1), "1 outage");
        assert_eq!(en::outages(2), "2 outages");
        assert_eq!(
            en::home_zone("nas.home.example"),
            "home zone missing: nas.home.example"
        );
        assert_eq!(
            [
                en::NETWORK,
                en::NAS,
                en::TWYDO_SYNC,
                en::OFFLINE,
                en::NO_DATA
            ],
            ["Network", "NAS", "Twydo sync", "offline", "no data"]
        );
        assert_eq!(
            [
                en::SIGNAL_OK,
                en::FIRMWARE_OK,
                en::PROBLEM,
                en::PIHOLE_DOWN,
                en::BLOCKING_OFF
            ],
            [
                "signal OK",
                "firmware OK",
                "problem",
                "Pi-hole not answering",
                "blocking off"
            ]
        );
    }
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

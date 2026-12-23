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
/// Shown under the mug in the morning, when nothing is overdue or due this week.
pub const FREE_MORNING: &str = "Możesz iść na kawę.";
/// Shown under the sloth from noon, when nothing is overdue or due this week.
pub const FREE_AFTERNOON: &str = "Nic nie musisz.";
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

// ---- right pane: status board ---------------------------------

/// Polish strings fitted to the status board.
pub(crate) mod pl {
    use chrono::{DateTime, NaiveDate};
    use chrono_tz::Tz;

    pub const NETWORK: &str = "Sieć";
    pub const NAS: &str = "NAS";
    pub const STORAGE: &str = "Wolumen";
    pub const DISKS: &str = "Dyski";
    pub const CONTAINERS: &str = "Kontenery";
    pub const BACKUPS: &str = "Kopie zapasowe";
    /// The row of a backup in progress.
    pub const BACKUP: &str = "Kopia zapasowa";
    pub const UPDATES: &str = "Aktualizacje";
    pub const DNS: &str = "DNS";
    pub const TWYDO_SYNC: &str = "Synchr. Twydo";
    pub const WIFI: &str = "Wi-Fi";
    pub const LAN: &str = "LAN";
    pub const OFFLINE: &str = "awaria";
    pub const NO_DATA: &str = "brak danych";
    pub const SIGNAL_OK: &str = "sygnał OK";
    pub const FIRMWARE_OK: &str = "FW OK";
    /// The wired network's firmware updates could not be read.
    pub const FIRMWARE_UNKNOWN: &str = "FW ?";
    pub const PROBLEM: &str = "problem";
    pub const PIHOLE_DOWN: &str = "Pi-hole nie odpowiada";
    pub const BLOCKING_OFF: &str = "blokowanie wyłączone";
    /// A value that could not be read.
    pub const UNKNOWN: &str = "?";
    /// A big number that could not be read.
    pub const DASH: &str = "–";
    /// Between the parts of a value or a caption.
    pub const SEP: &str = " · ";
    /// Between an area's problem lines.
    pub const PROBLEM_SEP: &str = "; ";
    /// The calm board's list of what needs attention.
    pub const TO_CHECK: &str = "Do sprawdzenia";
    /// The calm board with nothing to check.
    pub const ALL_OK: &str = "Wszystko działa";
    /// The item for offline and pending UniFi devices.
    pub const DEVICES: &str = "Urządzenia";
    /// The WAN figure's label, and its item.
    pub const INTERNET: &str = "internet";
    pub const INTERNET_ITEM: &str = "Internet";
    pub const MS: &str = "ms";

    /// "Dyski, kontenery i DNS działają": the areas that are fine. The other
    /// areas' names are plural; "DNS" alone takes the singular verb.
    pub fn ok_line(names: &[&str]) -> String {
        let verb = if names == [DNS] {
            "działa"
        } else {
            "działają"
        };
        let list = match names {
            [] => String::new(),
            [one] => (*one).to_string(),
            [init @ .., last] => format!("{} i {last}", init.join(", ")),
        };
        let mut chars = list.chars();
        let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
        format!("{}{} {verb}", first.unwrap_or_default(), chars.as_str())
    }

    /// "kontenery · DNS": what the all-ok board checked.
    pub fn checked(names: &[&str]) -> String {
        names.join(SEP)
    }

    fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
        if n == 1 {
            one
        } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
            few
        } else {
            many
        }
    }

    fn counted(n: usize, one: &str, few: &str, many: &str) -> String {
        format!("{n} {}", plural(n, one, few, many))
    }

    /// The largest whole unit: "14 min", "5 h", "1 dzień", "12 dni"; never "0 min".
    pub fn uptime(secs: i64) -> String {
        let secs = secs.max(0);
        if secs >= 86_400 {
            counted((secs / 86_400) as usize, "dzień", "dni", "dni")
        } else if secs >= 3600 {
            format!("{} h", secs / 3600)
        } else {
            format!("{} min", (secs / 60).max(1))
        }
    }

    /// "od 12 dni"
    pub fn since(secs: i64) -> String {
        if (86_400..172_800).contains(&secs) {
            "od 1 dnia".to_string()
        } else {
            format!("od {}", uptime(secs))
        }
    }

    /// "99,98%"; a full "100%" without decimals.
    pub fn pct2(pct: f64) -> String {
        match format!("{pct:.2}") {
            s if s == "100.00" => "100%".to_string(),
            s => format!("{}%", s.replace('.', ",")),
        }
    }

    /// "73%"
    pub fn pct0(pct: f64) -> String {
        format!("{pct:.0}%")
    }

    /// "41°C"
    pub fn deg(c: i64) -> String {
        format!("{c}°C")
    }

    /// "1 AP", "3 AP"
    pub fn aps(n: usize) -> String {
        format!("{n} AP")
    }

    /// "2 przeł."
    pub fn switches(n: usize) -> String {
        format!("{n} przeł.")
    }

    /// The word after a client count: "klient", "klientów".
    pub fn clients(n: usize) -> &'static str {
        if n == 1 { "klient" } else { "klientów" }
    }

    /// "2 słabych"
    pub fn weak(n: usize) -> String {
        format!("{n} {}", if n == 1 { "słaby" } else { "słabych" })
    }

    /// "1 akt. FW", "2 akt. FW"
    pub fn fw_updates(n: usize) -> String {
        format!("{n} akt. FW")
    }

    /// "1 zadanie", "2 zadania"
    pub fn tasks(n: usize) -> String {
        counted(n, "zadanie", "zadania", "zadań")
    }

    /// "w toku 4%", or "w toku" without a percentage.
    pub fn in_progress(pct: Option<u8>) -> String {
        pct.map_or_else(|| "w toku".to_string(), |p| format!("w toku {p}%"))
    }

    /// "2 do aktualizacji"
    pub fn behind(n: usize) -> String {
        format!("{n} do aktualizacji")
    }

    /// "2 niesprawdz.": containers whose release could not be looked up.
    pub fn unchecked(n: usize) -> String {
        format!("{n} niesprawdz.")
    }

    /// "19/21"
    pub fn ratio(n: usize, total: usize) -> String {
        format!("{n}/{total}")
    }

    /// "stan na 14:05" today, "stan na 17.12" from an earlier day.
    pub fn as_of(at: DateTime<Tz>, today: NaiveDate) -> String {
        if at.date_naive() == today {
            format!("stan na {}", at.format("%H:%M"))
        } else {
            format!("stan na {}", at.format("%d.%m"))
        }
    }

    /// "→ Internet 2"
    pub fn via(name: &str) -> String {
        format!("→ {name}")
    }

    /// "1 przerwa", "2 przerwy"
    pub fn outages(n: usize) -> String {
        counted(n, "przerwa", "przerwy", "przerw")
    }

    /// "Internet 2: 2 przerwy"
    pub fn named(name: &str, what: &str) -> String {
        format!("{name}: {what}")
    }

    /// "brak strefy lokalnej: nas.home.example"
    pub fn home_zone(name: &str) -> String {
        format!("brak strefy lokalnej: {name}")
    }

    /// synoctl supplies English problem lines. Translate their known formats
    /// at display time, preserving identifiers, versions and unfamiliar text.
    /// Only a scrub drops its pool and volumes: they don't fit its row.
    pub fn nas_problem(area: &str, problem: &str) -> String {
        if matches!(area, CONTAINERS | BACKUPS | UPDATES) {
            if let Some((state, names)) = problem.split_once(": ") {
                let label = match state {
                    "dead" => "awaria",
                    "restarting" => "restart",
                    "paused" => "wstrzymane",
                    "stopped" => "zatrzymane",
                    "failed" => "nieudane",
                    "canceled" => "anulowane",
                    "error" => "błąd",
                    "warning" => "ostrzeżenie",
                    "suspended" => "wstrzymane",
                    "result unknown" => "nieznany wynik",
                    "checking" => "sprawdzanie",
                    "cannot read releases" => "nie można odczytać wydań",
                    _ => state,
                };
                // A task's reason follows its name in brackets.
                let names =
                    names.replace("(destination corrupted)", "(uszkodzone miejsce docelowe)");
                return named(label, &names);
            }
        } else if area == STORAGE || area == DISKS {
            if let Some((id, usage)) = problem.split_once("% used (")
                && let Some((used, total)) = usage.split_once(" of ")
            {
                return format!("{id}% zajęte ({used} z {total}");
            }
            let (status_line, suffix) = problem
                .split_once(" (")
                .map_or((problem, None), |(line, suffix)| (line, Some(suffix)));
            // A scrub carries its progress after the state: "scrubbing 12%".
            let (status_line, progress) = match status_line.rsplit_once(' ') {
                Some((line, p)) if p.ends_with('%') => (line, Some(p)),
                _ => (status_line, None),
            };
            if let Some((name, status)) = status_line.rsplit_once(' ') {
                if status == "scrubbing" {
                    return progress
                        .map_or_else(|| "sprawdzanie".to_string(), |p| format!("sprawdzanie {p}"));
                }
                let label = match status {
                    "repairing" => "naprawa",
                    "degraded" => "degradacja",
                    "crashed" => "awaria",
                    "unknown" => "nieznany stan",
                    "warning" => "ostrzeżenie",
                    "failing" => "usterka",
                    "critical" => "stan krytyczny",
                    _ => return problem.to_string(),
                };
                let name = name
                    .strip_prefix("pool ")
                    .map_or_else(|| name.to_string(), |id| format!("pula {id}"));
                let mut translated = named(&name, label);
                if let Some(progress) = progress {
                    translated.push(' ');
                    translated.push_str(progress);
                }
                if let Some(suffix) = suffix {
                    translated.push_str(" (");
                    translated.push_str(suffix);
                }
                return translated;
            }
        }
        problem.to_string()
    }

    /// Twydo's headline is supplied by the gateway, including list names.
    pub fn sync_headline(headline: &str) -> String {
        let translated = match headline {
            "Sync failing" => "Błąd synchronizacji",
            "Sync stalled" => "Synchronizacja wstrzymana",
            "Sync is off" => "Synchronizacja wyłączona",
            "List discovery failed" => "Nie udało się pobrać list",
            "1 conflict" => "1 konflikt",
            _ => {
                if let Some(n) = headline
                    .strip_suffix(" conflicts")
                    .and_then(|n| n.parse().ok())
                {
                    return counted(n, "konflikt", "konflikty", "konfliktów");
                }
                if let Some(n) = headline
                    .strip_suffix(" lists were emptied")
                    .and_then(|n| n.parse().ok())
                {
                    return format!("Opróżniono {}", counted(n, "listę", "listy", "list"));
                }
                if let Some(name) = headline.strip_suffix(" was emptied on the server") {
                    return format!("Opróżniono {name} na serwerze");
                }
                if let Some(name) = headline.strip_suffix(" was emptied here") {
                    return format!("Opróżniono {name} lokalnie");
                }
                if let Some(detail) = headline.strip_prefix("Sync stalled: ") {
                    return named("Synchronizacja wstrzymana", detail);
                }
                return headline.to_string();
            }
        };
        translated.to_string()
    }
}

#[cfg(test)]
mod pl_tests {
    use super::pl;
    use chrono::{NaiveDate, TimeZone};
    use chrono_tz::Europe::Warsaw;

    #[test]
    fn ok_line_joins_in_polish() {
        assert_eq!(pl::ok_line(&["dyski"]), "Dyski działają");
        // DNS alone is singular.
        assert_eq!(pl::ok_line(&["DNS"]), "DNS działa");
        assert_eq!(pl::ok_line(&["dyski", "DNS"]), "Dyski i DNS działają");
        assert_eq!(
            pl::ok_line(&["dyski", "kontenery", "DNS"]),
            "Dyski, kontenery i DNS działają"
        );
        assert_eq!(pl::checked(&["kontenery", "DNS"]), "kontenery · DNS");
    }

    #[test]
    fn source_messages_preserve_identifiers() {
        for (area, source, expected) in [
            (
                pl::STORAGE,
                "pool reuse_1 degraded (volume_1)",
                "pula reuse_1: degradacja (volume_1)",
            ),
            (
                pl::STORAGE,
                "volume_1 95% used (9 TB of 10 TB)",
                "volume_1 95% zajęte (9 TB z 10 TB)",
            ),
            (
                pl::STORAGE,
                "pool reuse_1 scrubbing 12% (volume_1)",
                "sprawdzanie 12%",
            ),
            (
                pl::STORAGE,
                "pool reuse_1 scrubbing (volume_1)",
                "sprawdzanie",
            ),
            (pl::DISKS, "sda failing", "sda: usterka"),
            (pl::DISKS, "sda 60°C", "sda 60°C"),
            (pl::CONTAINERS, "paused: stopped", "wstrzymane: stopped"),
            (
                pl::BACKUPS,
                "error: Backup to LOCAL (destination corrupted)",
                "błąd: Backup to LOCAL (uszkodzone miejsce docelowe)",
            ),
            (
                pl::BACKUPS,
                "error: Backup to LOCAL (some new error), Backup to REMOTE",
                "błąd: Backup to LOCAL (some new error), Backup to REMOTE",
            ),
            (pl::UPDATES, "app v1 → v2", "app v1 → v2"),
        ] {
            assert_eq!(pl::nas_problem(area, source), expected);
        }
        assert_eq!(pl::sync_headline("22 conflicts"), "22 konflikty");
        assert_eq!(
            pl::sync_headline("12 lists were emptied"),
            "Opróżniono 12 list"
        );
        assert_eq!(pl::sync_headline("Sync failing"), "Błąd synchronizacji");
        assert_eq!(
            pl::sync_headline("\"Tasks\" was emptied on the server"),
            "Opróżniono \"Tasks\" na serwerze"
        );
        assert_eq!(pl::sync_headline("Unknown headline"), "Unknown headline");
    }

    #[test]
    fn pl_formatters() {
        for (secs, want) in [
            (14 * 60, "14 min"),
            (5 * 3600, "5 h"),
            (86_400, "1 dzień"),
            (12 * 86_400, "12 dni"),
            (59, "1 min"),
            (3599, "59 min"),
            (86_399, "23 h"),
        ] {
            assert_eq!(pl::uptime(secs), want, "{secs}");
        }
        assert_eq!(pl::since(12 * 86_400), "od 12 dni");
        assert_eq!(pl::since(14 * 60), "od 14 min");
        assert_eq!(pl::since(86_400), "od 1 dnia");
        assert_eq!(pl::pct2(99.98), "99,98%");
        assert_eq!(pl::pct2(100.0), "100%");
        assert_eq!(pl::pct2(99.999), "100%");
        assert_eq!(pl::pct0(73.0), "73%");
        assert_eq!(pl::aps(1), "1 AP");
        assert_eq!(pl::aps(3), "3 AP");
        assert_eq!(pl::switches(2), "2 przeł.");
        assert_eq!(pl::clients(1), "klient");
        assert_eq!(pl::clients(17), "klientów");
        assert_eq!(pl::clients(22), "klientów");
        assert_eq!(pl::clients(12), "klientów");
        assert_eq!(pl::weak(2), "2 słabych");
        assert_eq!(pl::fw_updates(1), "1 akt. FW");
        assert_eq!(pl::fw_updates(2), "2 akt. FW");
        assert_eq!(pl::tasks(1), "1 zadanie");
        assert_eq!(pl::tasks(2), "2 zadania");
        assert_eq!(pl::tasks(5), "5 zadań");
        assert_eq!(pl::in_progress(Some(4)), "w toku 4%");
        assert_eq!(pl::in_progress(Some(0)), "w toku 0%");
        assert_eq!(pl::in_progress(None), "w toku");
        assert_eq!(pl::behind(2), "2 do aktualizacji");
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let at = |d, h, m| Warsaw.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        assert_eq!(pl::as_of(at(18, 14, 5), today), "stan na 14:05");
        assert_eq!(pl::as_of(at(17, 23, 40), today), "stan na 17.12");
        assert_eq!(pl::via("Internet 2"), "→ Internet 2");
        assert_eq!(pl::outages(1), "1 przerwa");
        assert_eq!(pl::outages(2), "2 przerwy");
        assert_eq!(
            pl::home_zone("nas.home.example"),
            "brak strefy lokalnej: nas.home.example"
        );
        assert_eq!(
            [
                pl::NETWORK,
                pl::NAS,
                pl::TWYDO_SYNC,
                pl::OFFLINE,
                pl::NO_DATA
            ],
            ["Sieć", "NAS", "Synchr. Twydo", "awaria", "brak danych"]
        );
        assert_eq!(
            [
                pl::SIGNAL_OK,
                pl::FIRMWARE_OK,
                pl::PROBLEM,
                pl::PIHOLE_DOWN,
                pl::BLOCKING_OFF
            ],
            [
                "sygnał OK",
                "FW OK",
                "problem",
                "Pi-hole nie odpowiada",
                "blokowanie wyłączone"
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

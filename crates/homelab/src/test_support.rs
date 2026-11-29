//! Sample data for tests (the mockup's tasks, health and weather).

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use tablica_core::cache::Stamped;

use tablica_weather::{Condition, Daily, HourlyPrecip, PrecipKind, Weather};

use crate::synology::{AreaState, SynologySnapshot};
use crate::twydo::{TaskKind, TaskRow, TwydoSnapshot};
use crate::unifi::{DevicesState, Level, UnifiSnapshot, WanState, WifiState, WiredState};

pub fn task(uid: &str, title: &str, kind: TaskKind, due: Option<&str>, done: bool) -> TaskRow {
    TaskRow {
        uid: uid.into(),
        title: title.into(),
        kind,
        due: due.map(String::from),
        completed: done,
    }
}

/// The mockup's calm state, fetched at `now`.
pub fn sample_twydo(now: DateTime<Tz>) -> Stamped<TwydoSnapshot> {
    use TaskKind::{Checklist, Task};
    Stamped {
        data: TwydoSnapshot {
            today: now.date_naive(),
            overdue: vec![task("o1", "Wysłać umowę", Task, Some("2 days ago"), false)],
            days: [
                vec![
                    task(
                        "d1",
                        "Zgłoszenie do księgowej",
                        Task,
                        Some("Today 18:00"),
                        false,
                    ),
                    task("d2", "Zaplanować płatności", Task, Some("Today"), false),
                ],
                vec![
                    task(
                        "t1",
                        "Wystawić fakturę",
                        Task,
                        Some("Tomorrow 10:00"),
                        false,
                    ),
                    task("t2", "Zamówić kawę", Task, Some("Tomorrow"), false),
                ],
                vec![
                    task("a1", "Miesięczny bilans", Checklist, Some("Tue"), false),
                    task("a2", "Odebrać paczkę", Task, Some("Tue"), false),
                ],
            ],
            completed_today: vec![task(
                "c1",
                "Wymienić kluczyk w aucie",
                Task,
                Some("Today"),
                true,
            )],
            sync_attention: None,
        },
        fetched_at: now.with_timezone(&Utc),
    }
}

/// The mockup's healthy site: Internet 1 at 13 ms, Internet 2 idle, 21 clients,
/// 3 alarms and no firmware updates.
pub fn calm_unifi(now: DateTime<Tz>) -> Stamped<UnifiSnapshot> {
    let wan = |name: &str| WanState {
        name: name.into(),
        level: Level::Ok,
        idle: false,
        connected: true,
        down_since: None,
        latency_ms: None,
        availability: None,
        availability_period_s: None,
        outages_24h: 0,
    };
    let mut primary = wan("Internet 1");
    primary.latency_ms = Some(13);
    primary.availability = Some(99.9);
    primary.availability_period_s = Some(86400);
    let mut spare = wan("Internet 2");
    spare.idle = true;
    spare.connected = false;
    Stamped {
        data: UnifiSnapshot {
            wans: vec![primary, spare],
            devices: DevicesState {
                level: Level::Ok,
                names: vec![],
            },
            wifi: WifiState {
                level: Level::Ok,
                clients: Some(14),
                poor_clients: vec![],
            },
            wired: WiredState {
                level: Level::Ok,
                clients: Some(7),
            },
            alarms: Some(3),
            updates: Some(0),
        },
        fetched_at: now.with_timezone(&Utc),
    }
}

/// The mockup's healthy NAS: 21/21 containers, the fullest volume at 73%, and a
/// backup in synoctl's permanent `checking` state (rated info).
pub fn calm_synology(now: DateTime<Tz>) -> Stamped<SynologySnapshot> {
    let ok = || {
        Some(AreaState {
            level: Level::Ok,
            problems: vec![],
        })
    };
    let at = now.with_timezone(&Utc);
    Stamped {
        data: SynologySnapshot {
            system: ok(),
            volumes: ok(),
            disks: ok(),
            containers: ok(),
            backups: Some(AreaState {
                level: Level::Ok,
                problems: vec!["checking: Backup to SNAIL".into()],
            }),
            containers_running: Some((21, 21)),
            stopped_containers: vec![],
            volume_used_pct: Some(73.0),
            status_at: at,
        },
        fetched_at: at,
    }
}

/// The mockup's weather on `now`'s day: 4°, cloudy, rain from 15:00, then
/// rain, sun and snow on the next three days.
pub fn sample_weather(now: DateTime<Tz>) -> Stamped<Weather> {
    let today = now.date_naive();
    let day = |n: u64, max_c: f32, min_c: f32, condition: Condition| Daily {
        date: today + chrono::Days::new(n),
        max_c,
        min_c,
        condition,
    };
    let hour = |h: u32, probability: u8| HourlyPrecip {
        at: today.and_hms_opt(h, 0, 0).unwrap(),
        probability,
        kind: PrecipKind::Rain,
    };
    Stamped {
        data: Weather {
            current_temp_c: 4.2,
            current: Condition::Cloudy,
            today: day(0, 6.0, 1.0, Condition::Cloudy),
            tomorrow: day(1, 5.0, 2.0, Condition::Rain),
            later: vec![
                day(2, 7.0, 0.0, Condition::Clear),
                day(3, 3.0, -2.0, Condition::Snow),
            ],
            hourly: vec![hour(13, 70), hour(14, 10), hour(15, 60), hour(16, 80)],
        },
        fetched_at: now.with_timezone(&Utc),
    }
}

//! Sample data for tests (the mockup's tasks, health and weather).

use std::sync::Arc;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chrono_tz::Europe::Warsaw;
use chrono_tz::Tz;
use tablica_core::cache::Stamped;
use tablica_core::dashboard::Dashboard;

use tablica_weather::{Condition, Daily, HourlyPrecip, PrecipKind, Weather, WeatherConfig};

use crate::config::{
    HomelabConfig, PiholeConfig, SynologyConfig, TwydoConfig, UnifiAuth, UnifiConfig,
};
use crate::dashboard::{HomelabCaches, HomelabDashboard};
use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, SynologySnapshot, UpdatesCount};
use crate::twydo::{TaskKind, TaskRow, TwydoSnapshot};
use crate::unifi::{DevicesState, Level, UnifiSnapshot, WanState, WifiState, WiredState};

pub fn task(uid: &str, title: &str, kind: TaskKind, due: Option<&str>, done: bool) -> TaskRow {
    TaskRow {
        uid: uid.into(),
        title: title.into(),
        kind,
        due: due.map(String::from),
        completed: done,
        due_date: None,
        repeats: false,
    }
}

/// An open task due on `due_date`, for the upcoming list.
pub fn task_on(uid: &str, title: &str, due_date: NaiveDate) -> TaskRow {
    TaskRow {
        due_date: Some(due_date),
        ..task(uid, title, TaskKind::Task, None, false)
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
                vec![TaskRow {
                    repeats: true,
                    ..task("a1", "Miesięczny bilans", Checklist, Some("Tue"), false)
                }],
            ],
            upcoming: vec![],
            sync_attention: None,
        },
        fetched_at: now.with_timezone(&Utc),
    }
}

/// The mockup's healthy site: Internet 1 at 13 ms, Internet 2 idle, 3 APs and 17 Wi-Fi
/// clients, 2 switches and 9 wired clients, 5/5 devices,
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
        uptime_s: None,
    };
    let mut primary = wan("Internet 1");
    primary.latency_ms = Some(13);
    primary.availability = Some(99.98);
    primary.availability_period_s = Some(86400);
    primary.uptime_s = Some(1_036_800);
    let mut spare = wan("Internet 2");
    spare.idle = true;
    spare.connected = false;
    Stamped {
        data: UnifiSnapshot {
            wans: vec![primary, spare],
            devices: DevicesState {
                online: Some(5),
                total: Some(5),
                ..DevicesState::new(Level::Ok)
            },
            wifi: WifiState {
                level: Level::Ok,
                access_points: 3,
                clients: Some(17),
                poor_clients: vec![],
            },
            wired: WiredState {
                level: Level::Ok,
                switches: 2,
                clients: Some(9),
            },
            alarms: Some(3),
            updates: Some(0),
        },
        fetched_at: now.with_timezone(&Utc),
    }
}

/// The mockup's healthy NAS: up 34 days at 41°C, 21/21 containers, the fullest
/// volume at 73%, 2 of 5 containers behind on releases (info), and a backup in
/// synoctl's permanent `checking` state (rated info, shown as ok).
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
                problems: vec!["checking: Backup to offsite".into()],
            }),
            running_backup: None,
            updates: Some(AreaState {
                level: Level::Info,
                problems: vec!["app1 v1.0.0 → v1.1.0".into(), "app2 v1.0.0 → v1.1.0".into()],
            }),
            uptime_s: Some(34 * 86_400),
            temperature_c: Some(41),
            volume_used_pct: Some(73.0),
            disk_count: Some(4),
            hottest_disk_c: Some(38),
            containers_running: Some((21, 21)),
            backup_tasks: Some(2),
            update_counts: Some(UpdatesCount {
                behind: 2,
                up_to_date: 3,
                total: 5,
            }),
            status_at: at,
        },
        fetched_at: at,
    }
}

/// `calm_synology` with every area ok: its packages up to date, so nothing is
/// at info.
pub fn all_ok_synology(now: DateTime<Tz>) -> Stamped<SynologySnapshot> {
    let mut s = calm_synology(now);
    s.data.updates = Some(AreaState {
        level: Level::Ok,
        problems: vec![],
    });
    s.data.update_counts = Some(UpdatesCount {
        behind: 0,
        up_to_date: 5,
        total: 5,
    });
    s
}

/// A Pi-hole that answers, blocks and resolves the home zone.
pub fn calm_pihole(now: DateTime<Tz>) -> Stamped<PiholeSnapshot> {
    Stamped {
        data: PiholeSnapshot {
            blocking: true,
            home_zone: Some(true),
        },
        fetched_at: now.with_timezone(&Utc),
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
            current_at: Some(now.naive_local()),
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

/// A local time in Warsaw.
pub fn warsaw(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Tz> {
    Warsaw.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
}

/// Every source configured; the hosts are never contacted by the tests.
pub fn sample_config() -> HomelabConfig {
    HomelabConfig {
        twydo: Some(TwydoConfig {
            url: "ws://twydo".into(),
            key: "k".into(),
        }),
        unifi: Some(UnifiConfig {
            host: "unifi".into(),
            auth: UnifiAuth::ApiKey("k".into()),
            site: "default".into(),
            insecure_tls: false,
        }),
        synology: Some(SynologyConfig {
            host: "nas".into(),
            username: "u".into(),
            password: "p".into(),
            insecure_tls: false,
            auth_version: 6,
            github_token: None,
        }),
        pihole: Some(PiholeConfig {
            server: "192.0.2.53:53".parse().unwrap(),
            blocked_name: "doubleclick.net".into(),
            home_name: Some("nas.home.example".into()),
        }),
        weather: Some(WeatherConfig {
            latitude: 52.2,
            longitude: 21.0,
        }),
    }
}

/// The screens the render tests and previews cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleState {
    /// The mockup's "everything works".
    Calm,
    /// The mockup's "something is wrong": Internet 1 down, weak Wi-Fi
    /// clients, the wired network, containers and a backup in trouble, a hot
    /// NAS, and a day overflowing into "+N więcej".
    Problems,
    /// The mockup's "a source cannot be reached": the NAS fails, Twydo is stale.
    NoData,
    /// Sunday 23:40 tasks and weather rendered on Monday 07:00.
    MidnightOutage,
}

/// When `state` is rendered.
pub fn sample_now(state: SampleState) -> DateTime<Tz> {
    match state {
        SampleState::MidnightOutage => warsaw(2026, 11, 30, 7, 0),
        _ => warsaw(2026, 11, 29, 14, 30),
    }
}

fn put<T: serde::Serialize + serde::de::DeserializeOwned + Clone>(
    cache: &tablica_core::cache::SourceCache<T>,
    stamped: Stamped<T>,
) {
    cache.put(stamped.data, stamped.fetched_at).unwrap();
}

/// Caches holding `state`'s data.
pub fn sample_caches(state: SampleState) -> HomelabCaches {
    let now = sample_now(state);
    let caches = HomelabCaches::default();
    match state {
        SampleState::Calm => {
            put(&caches.twydo, sample_twydo(now));
            put(&caches.unifi, calm_unifi(now));
            put(&caches.synology, calm_synology(now));
            put(&caches.pihole, calm_pihole(now));
            put(&caches.weather, sample_weather(now));
        }
        SampleState::Problems => {
            put(&caches.twydo, busy_twydo(now));
            put(&caches.unifi, problem_unifi(now));
            put(&caches.synology, problem_synology(now));
            put(&caches.pihole, calm_pihole(now));
            put(&caches.weather, sample_weather(now));
        }
        SampleState::NoData => {
            let earlier = warsaw(2026, 11, 29, 13, 45);
            put(&caches.twydo, sample_twydo(earlier));
            put(&caches.unifi, calm_unifi(now));
            put(&caches.synology, calm_synology(earlier));
            caches
                .synology
                .record_error("connection refused".into(), now.with_timezone(&Utc));
            put(&caches.pihole, calm_pihole(now));
            put(&caches.weather, sample_weather(now));
        }
        SampleState::MidnightOutage => {
            let sunday = warsaw(2026, 11, 29, 23, 40);
            put(&caches.twydo, sample_twydo(sunday));
            put(&caches.unifi, calm_unifi(now));
            put(&caches.synology, calm_synology(now));
            put(&caches.pihole, calm_pihole(now));
            put(&caches.weather, sample_weather(sunday));
        }
    }
    caches
}

/// The fully configured homelab dashboard over `state`'s caches.
pub fn seeded_homelab(state: SampleState) -> Arc<dyn Dashboard> {
    Arc::new(HomelabDashboard::seeded(
        sample_config(),
        Warsaw,
        sample_caches(state),
    ))
}

/// Seven open tasks today, so the day overflows into "+N więcej".
fn busy_twydo(now: DateTime<Tz>) -> Stamped<TwydoSnapshot> {
    use TaskKind::Task;
    let mut s = sample_twydo(now);
    s.data.overdue.clear();
    s.data.days[0] = [
        ("Zgłoszenie do księgowej", Some("Today 18:00")),
        ("Zaplanować płatności", Some("Today")),
        ("Podlać kwiaty", None),
        ("Oddać książki", None),
        ("Zadzwonić do serwisu", None),
        ("Przelew za prąd", None),
        ("Kupić baterie", None),
    ]
    .iter()
    .enumerate()
    .map(|(i, (title, due))| task(&format!("d{i}"), title, Task, *due, false))
    .collect();
    s
}

/// Internet 1 down since 14:20 with Internet 2 carrying the traffic, two
/// weak Wi-Fi clients, and the wired network in trouble.
fn problem_unifi(now: DateTime<Tz>) -> Stamped<UnifiSnapshot> {
    let mut s = calm_unifi(now);
    let [primary, spare] = &mut s.data.wans[..] else {
        unreachable!()
    };
    primary.level = Level::Error;
    primary.connected = false;
    primary.latency_ms = None;
    primary.down_since = Some(warsaw(2026, 11, 29, 14, 20).with_timezone(&Utc));
    spare.idle = false;
    spare.connected = true;
    spare.latency_ms = Some(21);
    s.data.wifi.level = Level::Info;
    s.data.wifi.clients = Some(15);
    s.data.wifi.poor_clients = vec!["Tablet".into(), "Speaker".into()];
    s.data.alarms = Some(5);
    s.data.wired.level = Level::Warn;
    s.data.updates = Some(1);
    s
}

/// Two containers stopped, a failed backup task, and the NAS running hot.
fn problem_synology(now: DateTime<Tz>) -> Stamped<SynologySnapshot> {
    let mut s = calm_synology(now);
    s.data.system = Some(AreaState {
        level: Level::Warn,
        problems: vec!["temperature warning".into()],
    });
    s.data.temperature_c = Some(58);
    s.data.backups = Some(AreaState {
        level: Level::Error,
        problems: vec!["failed: Cloud".into()],
    });
    s.data.containers = Some(AreaState {
        level: Level::Warn,
        // synoctl groups the names of one status into one line.
        problems: vec!["stopped: immich_server, grafana".into()],
    });
    s.data.containers_running = Some((19, 21));
    s
}

/// The three health sources and Twydo's sync headline, for board tests.
pub struct Health {
    pub unifi: Stamped<UnifiSnapshot>,
    pub synology: Stamped<SynologySnapshot>,
    pub pihole: Stamped<PiholeSnapshot>,
    pub sync: Option<&'static str>,
}

/// Every problem at once, Twydo sync included, with texts too long to fit.
pub fn worst_health(now: DateTime<Tz>) -> Health {
    let long = "A very long problem description that will never fit in the column";
    let mut unifi = calm_unifi(now);
    for w in &mut unifi.data.wans {
        w.idle = false;
        w.connected = true;
        w.level = Level::Error;
        w.latency_ms = Some(1200);
        w.availability = Some(71.4);
        w.outages_24h = 14;
    }
    unifi.data.devices.level = Level::Error;
    unifi.data.devices.offline = (0..9).map(|i| format!("Access Point Floor {i}")).collect();
    unifi.data.wifi.level = Level::Warn;
    unifi.data.wired.level = Level::Warn;
    unifi.data.updates = Some(12);
    unifi.data.alarms = Some(999);
    let mut synology = calm_synology(now);
    let bad = || {
        Some(AreaState {
            level: Level::Error,
            problems: vec![long.into(), long.into()],
        })
    };
    synology.data.system = bad();
    synology.data.volumes = bad();
    synology.data.disks = bad();
    synology.data.containers = bad();
    synology.data.backups = bad();
    synology.data.updates = bad();
    let mut pihole = calm_pihole(now);
    pihole.data.blocking = false;
    pihole.data.home_zone = Some(false);
    Health {
        unifi,
        synology,
        pihole,
        sync: Some("Sync stalled: remote calendar refused the change"),
    }
}

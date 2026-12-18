//! UniFi health snapshot, read through the `unifictl` library.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use unifictl::config::{Auth, Secret};
use unifictl::model::{SiteStatus, StatusArea, Verdict, WanStatus};
use unifictl::service::Service;
use unifictl::unifi::client::UnifiClient;

use crate::config::{UnifiAuth, UnifiConfig};

/// An area's state. `Info` is history or something in progress: a `⚠` on its
/// row, never a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Error,
    Unknown,
}

impl From<Verdict> for Level {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Ok | Verdict::Idle => Level::Ok,
            Verdict::Info => Level::Info,
            Verdict::Warn => Level::Warn,
            Verdict::Error => Level::Error,
            Verdict::Unknown => Level::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WanState {
    pub name: String,
    pub level: Level,
    pub idle: bool,
    pub connected: bool,
    pub down_since: Option<DateTime<Utc>>,
    pub latency_ms: Option<i64>,
    pub availability: Option<f64>,
    pub availability_period_s: Option<i64>,
    pub outages_24h: usize,
    /// Seconds connected; `None` when the link is down or unreported.
    #[serde(default)]
    pub uptime_s: Option<i64>,
}

/// Devices that are not connected, by what the owner can do about them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DevicesState {
    pub level: Level,
    /// Offline names.
    pub offline: Vec<String>,
    /// Names waiting to be adopted.
    pub pending: Vec<String>,
    /// Upgrading, provisioning or adopting: settles on its own.
    pub in_progress: Vec<InProgress>,
    /// Devices online; `None` when the area is missing.
    #[serde(default)]
    pub online: Option<usize>,
    #[serde(default)]
    pub total: Option<usize>,
}

impl DevicesState {
    pub fn new(level: Level) -> Self {
        Self {
            level,
            offline: Vec::new(),
            pending: Vec::new(),
            in_progress: Vec::new(),
            online: None,
            total: None,
        }
    }
}

/// unifictl's transition state, `upgrading`, `provisioning` or `adopting`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InProgress {
    pub name: String,
    pub state: String,
}

/// unifictl's state for a device waiting to be adopted.
const PENDING: &str = "pending";
/// unifictl's state for a device taking new firmware.
pub(crate) const UPGRADING: &str = "upgrading";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WifiState {
    pub level: Level,
    #[serde(default)]
    pub access_points: usize,
    pub clients: Option<usize>,
    pub poor_clients: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WiredState {
    pub level: Level,
    #[serde(default)]
    pub switches: usize,
    pub clients: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnifiSnapshot {
    /// Controller order.
    pub wans: Vec<WanState>,
    pub devices: DevicesState,
    pub wifi: WifiState,
    pub wired: WiredState,
    /// `None`: could not be read.
    pub alarms: Option<usize>,
    /// Device firmware updates only; `None` when the area is unknown.
    pub updates: Option<usize>,
}

/// Maps the controller's status report; an area missing from it is `Unknown`.
pub fn map_status(status: &SiteStatus, fetched_at: DateTime<Utc>) -> UnifiSnapshot {
    let mut snap = UnifiSnapshot {
        wans: Vec::new(),
        devices: DevicesState::new(Level::Unknown),
        wifi: WifiState {
            level: Level::Unknown,
            access_points: 0,
            clients: None,
            poor_clients: Vec::new(),
        },
        wired: WiredState {
            level: Level::Unknown,
            switches: 0,
            clients: None,
        },
        alarms: None,
        updates: None,
    };
    for row in &status.rows {
        let level = Level::from(row.verdict);
        match &row.area {
            StatusArea::Wan { wan, outages_24h } => snap.wans.push(WanState {
                name: wan.name.clone(),
                level,
                idle: row.verdict == Verdict::Idle,
                connected: wan.status == WanStatus::Connected,
                down_since: wan.downtime.map(|s| fetched_at - TimeDelta::seconds(s)),
                latency_ms: wan.latency,
                availability: wan.availability,
                availability_period_s: wan.availability_period,
                outages_24h: outages_24h.len(),
                uptime_s: wan.uptime,
            }),
            StatusArea::Devices {
                online,
                total,
                offline,
                transitioning,
                ..
            } => {
                let (pending, in_progress): (Vec<_>, Vec<_>) =
                    transitioning.iter().partition(|t| t.state == PENDING);
                snap.devices = DevicesState {
                    level,
                    online: Some(*online),
                    total: Some(*total),
                    offline: offline.iter().map(|d| d.name.clone()).collect(),
                    pending: pending.iter().map(|t| t.device.name.clone()).collect(),
                    in_progress: in_progress
                        .iter()
                        .map(|t| InProgress {
                            name: t.device.name.clone(),
                            state: t.state.to_string(),
                        })
                        .collect(),
                };
            }
            StatusArea::Wifi {
                access_points,
                clients,
                poor_clients,
                ..
            } => {
                snap.wifi = WifiState {
                    level,
                    access_points: *access_points,
                    clients: *clients,
                    poor_clients: poor_clients.iter().map(|c| c.name.clone()).collect(),
                };
            }
            StatusArea::Wired { switches, clients } => {
                snap.wired = WiredState {
                    level,
                    switches: *switches,
                    clients: *clients,
                };
            }
            StatusArea::Alarms { count, .. } => snap.alarms = *count,
            StatusArea::Updates { updates, .. } => {
                // The console OS update is deliberately not counted.
                snap.updates = (level != Level::Unknown).then_some(updates.len());
            }
        }
    }
    snap
}

/// Reads the site's status. Each request is bounded by `timeout`; the error
/// text never carries a credential.
pub async fn fetch(cfg: &UnifiConfig, timeout: Duration) -> Result<UnifiSnapshot, String> {
    let cfg = cfg.clone();
    tokio::task::spawn_blocking(move || {
        let auth = match cfg.auth {
            UnifiAuth::ApiKey(k) => Auth::ApiKey(Secret::Literal(k)),
            UnifiAuth::Session { username, password } => Auth::Session {
                username,
                password: Secret::Literal(password),
            },
        };
        let client = UnifiClient::with_base_url(
            format!("https://{}", cfg.host),
            auth,
            cfg.site,
            cfg.insecure_tls,
        )
        .map_err(|e| e.to_string())?
        .with_timeout(timeout);
        let now = Utc::now();
        let status = Service::new(Box::new(client), 0)
            .status(now.timestamp_millis(), &jiff::tz::TimeZone::system())
            .map_err(|e| e.to_string())?;
        Ok(map_status(&status, now))
    })
    .await
    .map_err(|e| format!("unifi task: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use unifictl::model::{
        DeviceRef, DeviceTransition, FirmwareUpdate, PoorClient, StatusRow, Wan, WanOutage,
    };

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap()
    }

    fn wan(name: &str, status: WanStatus) -> Wan {
        Wan {
            id: name.into(),
            name: name.into(),
            ip_address: "1.2.3.4".into(),
            status,
            uptime: None,
            downtime: None,
            availability: None,
            availability_period: None,
            latency: None,
            dns_servers: vec![],
        }
    }

    fn wan_row(verdict: Verdict, wan: Wan, outages: usize) -> StatusRow {
        StatusRow {
            verdict,
            unavailable: None,
            area: StatusArea::Wan {
                wan,
                outages_24h: (0..outages)
                    .map(|_| WanOutage {
                        start: String::new(),
                        end: String::new(),
                        duration_seconds: 60,
                        start_ms: 0,
                        end_ms: 0,
                    })
                    .collect(),
            },
        }
    }

    fn row(verdict: Verdict, area: StatusArea) -> StatusRow {
        StatusRow {
            verdict,
            unavailable: None,
            area,
        }
    }

    fn dref(name: &str) -> DeviceRef {
        DeviceRef::new(name.into(), name.into())
    }

    fn calm() -> SiteStatus {
        let mut w1 = wan("Internet 1", WanStatus::Connected);
        w1.latency = Some(13);
        w1.availability = Some(99.9);
        w1.availability_period = Some(86400);
        SiteStatus {
            controller: None,
            rows: vec![
                wan_row(Verdict::Ok, w1, 0),
                wan_row(Verdict::Idle, wan("Internet 2", WanStatus::Connected), 0),
                row(
                    Verdict::Ok,
                    StatusArea::Devices {
                        online: 7,
                        total: 7,
                        offline: vec![],
                        transitioning: vec![],
                    },
                ),
                row(
                    Verdict::Ok,
                    StatusArea::Wifi {
                        access_points: 2,
                        clients: Some(14),
                        poor_clients: vec![],
                    },
                ),
                row(
                    Verdict::Ok,
                    StatusArea::Wired {
                        switches: 3,
                        clients: Some(7),
                    },
                ),
                row(
                    Verdict::Info,
                    StatusArea::Alarms {
                        count: Some(3),
                        latest: None,
                    },
                ),
                row(
                    Verdict::Ok,
                    StatusArea::Updates {
                        updates: vec![],
                        console: None,
                    },
                ),
            ],
        }
    }

    #[test]
    fn maps_calm_site() {
        let s = map_status(&calm(), now());
        assert_eq!(s.wans.len(), 2);
        assert_eq!(s.wans[0].name, "Internet 1");
        assert_eq!(s.wans[0].level, Level::Ok);
        assert!(s.wans[0].connected && !s.wans[0].idle);
        assert_eq!(s.wans[0].latency_ms, Some(13));
        assert_eq!(s.wans[0].down_since, None);
        assert_eq!(s.wans[0].outages_24h, 0);
        assert!(s.wans[1].idle && s.wans[1].connected);
        assert_eq!(s.wans[1].level, Level::Ok);
        assert_eq!(
            s.devices,
            DevicesState {
                online: Some(7),
                total: Some(7),
                ..DevicesState::new(Level::Ok)
            }
        );
        assert_eq!(s.wifi.clients, Some(14));
        assert_eq!(s.wired.clients, Some(7));
        assert_eq!(s.alarms, Some(3));
        assert_eq!(s.updates, Some(0));
    }

    #[test]
    fn maps_counts_and_wan_uptime() {
        let mut st = calm();
        if let StatusArea::Wan { wan, .. } = &mut st.rows[0].area {
            wan.uptime = Some(1_036_800);
        }
        st.rows[2].area = StatusArea::Devices {
            online: 5,
            total: 5,
            offline: vec![],
            transitioning: vec![],
        };
        st.rows[3].area = StatusArea::Wifi {
            access_points: 3,
            clients: Some(17),
            poor_clients: vec![],
        };
        st.rows[4].area = StatusArea::Wired {
            switches: 2,
            clients: Some(9),
        };
        let s = map_status(&st, now());
        assert_eq!(s.wans[0].uptime_s, Some(1_036_800));
        assert_eq!(s.wans[1].uptime_s, None);
        assert_eq!((s.wifi.access_points, s.wifi.clients), (3, Some(17)));
        assert_eq!((s.wired.switches, s.wired.clients), (2, Some(9)));
        assert_eq!((s.devices.online, s.devices.total), (Some(5), Some(5)));
        let missing = map_status(
            &SiteStatus {
                controller: None,
                rows: vec![],
            },
            now(),
        );
        assert_eq!(
            (missing.devices.online, missing.devices.total),
            (None, None)
        );
    }

    #[test]
    fn disconnected_wan_has_down_since() {
        let mut w = wan("Internet 1", WanStatus::Disconnected);
        w.downtime = Some(600);
        let st = SiteStatus {
            controller: None,
            rows: vec![wan_row(Verdict::Error, w, 2)],
        };
        let s = map_status(&st, now());
        assert!(!s.wans[0].connected);
        assert_eq!(s.wans[0].level, Level::Error);
        assert_eq!(s.wans[0].down_since, Some(now() - TimeDelta::seconds(600)));
        assert_eq!(s.wans[0].outages_24h, 2);
    }

    #[test]
    fn idle_wan_is_flagged_idle() {
        let st = SiteStatus {
            controller: None,
            rows: vec![wan_row(
                Verdict::Idle,
                wan("Internet 2", WanStatus::Disconnected),
                0,
            )],
        };
        let w = &map_status(&st, now()).wans[0];
        assert!(w.idle);
        assert_eq!(w.level, Level::Ok);
    }

    #[test]
    fn offline_devices_are_named() {
        let st = SiteStatus {
            controller: None,
            rows: vec![
                row(
                    Verdict::Error,
                    StatusArea::Devices {
                        online: 5,
                        total: 7,
                        offline: vec![dref("SW-Garage")],
                        transitioning: vec![DeviceTransition {
                            device: dref("AP-Salon"),
                            state: "upgrading",
                        }],
                    },
                ),
                row(
                    Verdict::Warn,
                    StatusArea::Wifi {
                        access_points: 2,
                        clients: Some(3),
                        poor_clients: vec![PoorClient {
                            id: "c".into(),
                            name: "Kindle".into(),
                            experience: 30,
                        }],
                    },
                ),
            ],
        };
        let s = map_status(&st, now());
        assert_eq!(s.devices.level, Level::Error);
        assert_eq!(s.devices.offline, vec!["SW-Garage"]);
        assert!(s.devices.pending.is_empty());
        assert_eq!(
            s.devices.in_progress,
            vec![InProgress {
                name: "AP-Salon".into(),
                state: "upgrading".into()
            }]
        );
        assert_eq!(s.wifi.level, Level::Warn);
        assert_eq!(s.wifi.poor_clients, vec!["Kindle"]);
    }

    #[test]
    fn info_is_its_own_level_and_idle_is_ok() {
        assert_eq!(Level::from(Verdict::Info), Level::Info);
        assert_eq!(Level::from(Verdict::Idle), Level::Ok);
        assert_eq!(Level::from(Verdict::Ok), Level::Ok);
    }

    #[test]
    fn pending_devices_are_kept_apart_from_those_in_progress() {
        let st = SiteStatus {
            controller: None,
            rows: vec![row(
                Verdict::Warn,
                StatusArea::Devices {
                    online: 4,
                    total: 7,
                    offline: vec![],
                    transitioning: ["pending", "provisioning", "pending"]
                        .iter()
                        .enumerate()
                        .map(|(i, state)| DeviceTransition {
                            device: dref(&format!("AP-{i}")),
                            state,
                        })
                        .collect(),
                },
            )],
        };
        let d = map_status(&st, now()).devices;
        assert_eq!(d.level, Level::Warn);
        assert!(d.offline.is_empty());
        assert_eq!(d.pending, vec!["AP-0", "AP-2"]);
        assert_eq!(
            d.in_progress,
            vec![InProgress {
                name: "AP-1".into(),
                state: "provisioning".into()
            }]
        );
    }

    #[test]
    fn single_unknown_area_is_question_mark() {
        let mut st = calm();
        st.rows[3] = StatusRow {
            verdict: Verdict::Unknown,
            unavailable: Some("clients".into()),
            area: StatusArea::Wifi {
                access_points: 0,
                clients: None,
                poor_clients: vec![],
            },
        };
        let s = map_status(&st, now());
        assert_eq!(s.wifi.level, Level::Unknown);
        assert_eq!(s.wifi.clients, None);
        assert_eq!(s.wired.level, Level::Ok);
        assert_eq!(s.wired.clients, Some(7));
        assert_eq!(s.devices.level, Level::Ok);
    }

    #[test]
    fn missing_area_is_unknown() {
        let s = map_status(
            &SiteStatus {
                controller: None,
                rows: vec![],
            },
            now(),
        );
        assert!(s.wans.is_empty());
        assert_eq!(s.devices.level, Level::Unknown);
        assert_eq!(s.alarms, None);
        assert_eq!(s.updates, None);
    }

    #[test]
    fn console_update_is_not_counted() {
        let mut st = calm();
        st.rows[6] = row(
            Verdict::Warn,
            StatusArea::Updates {
                updates: vec![FirmwareUpdate {
                    device: dref("AP-Salon"),
                    from: "1".into(),
                    to: "2".into(),
                }],
                console: Some(unifictl::model::ConsoleUpdate {
                    name: "UDM".into(),
                    version: None,
                    update_available: true,
                }),
            },
        );
        assert_eq!(map_status(&st, now()).updates, Some(1));
    }

    #[test]
    fn availability_period_is_kept() {
        let mut w = wan("Internet 1", WanStatus::Connected);
        w.availability_period = Some(3600);
        let st = SiteStatus {
            controller: None,
            rows: vec![wan_row(Verdict::Ok, w, 0)],
        };
        assert_eq!(
            map_status(&st, now()).wans[0].availability_period_s,
            Some(3600)
        );
    }

    #[test]
    fn snapshot_round_trips_through_serde() {
        let s = map_status(&calm(), now());
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<UnifiSnapshot>(&j).unwrap(), s);
    }
}

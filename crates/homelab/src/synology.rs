//! Synology health snapshot, read through the `synoctl` library.

use std::time::Duration;

use chrono::{DateTime, Utc};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synoctl::config::Password;
use synoctl::dsm::client::DsmClient;
use synoctl::model::docker::{ContainerList, ContainerStatus};
use synoctl::model::{NasStatus, StatusArea, StatusRow, Verdict, VolumeList};
use synoctl::service::{ContainerFilter, Service, VolumeFilter};

use crate::config::SynologyConfig;
use crate::unifi::Level;

impl From<Verdict> for Level {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Ok => Level::Ok,
            Verdict::Info => Level::Info,
            Verdict::Warn => Level::Warn,
            Verdict::Error => Level::Error,
            Verdict::Unknown => Level::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AreaState {
    pub level: Level,
    /// synoctl's own lines, in English.
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SynologySnapshot {
    pub system: Option<AreaState>,
    pub volumes: Option<AreaState>,
    pub disks: Option<AreaState>,
    pub containers: Option<AreaState>,
    /// `None` for an area: its package is not installed, so it has no row.
    pub backups: Option<AreaState>,
    /// (running, total); `None` when the list could not be read.
    pub containers_running: Option<(usize, usize)>,
    pub stopped_containers: Vec<String>,
    /// The fullest volume; `None` when unreadable or without sizes.
    pub volume_used_pct: Option<f64>,
    /// Taken right after `status()` returned; the cache's `fetched_at`.
    pub status_at: DateTime<Utc>,
}

fn area_state(rows: &[StatusRow], area: StatusArea) -> Option<AreaState> {
    rows.iter().find(|r| r.area == area).map(|r| AreaState {
        level: r.verdict.into(),
        problems: r.problems.clone(),
    })
}

/// Backups' info is the permanent `checking` state: never shown, so `Ok`.
fn quiet_info(mut area: Option<AreaState>) -> Option<AreaState> {
    if let Some(a) = area.as_mut().filter(|a| a.level == Level::Info) {
        a.level = Level::Ok;
    }
    area
}

/// Maps the NAS status report (the `Updates` row is ignored) and the two
/// list reads. Fails when no area could be read at all.
pub fn map_status(
    status: &NasStatus,
    containers: Option<&ContainerList>,
    volumes: Option<&VolumeList>,
) -> Result<SynologySnapshot, String> {
    let rows = &status.rows;
    let system = area_state(rows, StatusArea::System);
    let volumes_state = area_state(rows, StatusArea::Volumes);
    let disks = area_state(rows, StatusArea::Disks);
    let containers_state = area_state(rows, StatusArea::Containers);
    let backups = quiet_info(area_state(rows, StatusArea::Backups));

    let all_unknown = [&system, &volumes_state, &disks, &containers_state, &backups]
        .into_iter()
        .flatten()
        .all(|s| s.level == Level::Unknown);
    if all_unknown {
        return Err("no data from the NAS".into());
    }

    let stopped_containers = containers
        .map(|l| {
            l.items
                .iter()
                .filter(|c| c.status != ContainerStatus::Running)
                .map(|c| c.name.clone())
                .collect()
        })
        .unwrap_or_default();
    let containers_running = containers.map(|l| {
        let running = l
            .items
            .iter()
            .filter(|c| c.status == ContainerStatus::Running)
            .count();
        (running, l.items.len())
    });
    let volume_used_pct = volumes.and_then(|l| {
        l.items
            .iter()
            .filter_map(|v| v.used_percent())
            .max_by(f64::total_cmp)
    });

    Ok(SynologySnapshot {
        system,
        volumes: volumes_state,
        disks,
        containers: containers_state,
        backups,
        containers_running,
        stopped_containers,
        volume_used_pct,
        status_at: Utc::now(),
    })
}

pub async fn fetch(cfg: &SynologyConfig, timeout: Duration) -> Result<SynologySnapshot, String> {
    let cfg = cfg.clone();
    tokio::task::spawn_blocking(move || {
        let client = DsmClient::with_base_url(
            format!("https://{}", cfg.host),
            cfg.host,
            cfg.username,
            Password::Literal(cfg.password),
            cfg.auth_version,
            cfg.insecure_tls,
        )
        .map_err(|e| e.to_string())?
        .with_timeout(timeout);
        let service = Service::new(Box::new(client), jiff::tz::TimeZone::system());
        let status = service.status(Timestamp::now());
        let status_at = Utc::now();
        let containers = service.list_containers(&ContainerFilter::default()).ok();
        let volumes = service.list_volumes(&VolumeFilter::default()).ok();
        let mut snap = map_status(&status, containers.as_ref(), volumes.as_ref())?;
        snap.status_at = status_at;
        Ok(snap)
    })
    .await
    .map_err(|e| format!("synology task: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use synoctl::dsm::fixtures::FixtureApi;
    use synoctl::model::docker::{Container, ContainerResources};
    use synoctl::model::{Volume, VolumeStatus};

    fn row(area: StatusArea, verdict: Verdict, problems: &[&str]) -> StatusRow {
        StatusRow {
            area,
            verdict,
            summary: String::new(),
            problems: problems.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn calm() -> NasStatus {
        NasStatus {
            rows: vec![
                row(StatusArea::System, Verdict::Ok, &[]),
                row(StatusArea::Volumes, Verdict::Ok, &[]),
                row(StatusArea::Disks, Verdict::Ok, &[]),
                row(StatusArea::Containers, Verdict::Ok, &[]),
                row(
                    StatusArea::Backups,
                    Verdict::Info,
                    &["checking: Backup to SNAIL"],
                ),
                row(StatusArea::Updates, Verdict::Warn, &["2 updates"]),
            ],
        }
    }

    fn container(name: &str, status: ContainerStatus) -> Container {
        Container {
            id: name.into(),
            name: name.into(),
            status,
            image: "img".into(),
            resources: ContainerResources {
                cpu_percent: 0.0,
                memory_bytes: 0,
                memory_percent: 0.0,
            },
        }
    }

    fn volume(used: i64, total: i64) -> Volume {
        Volume {
            id: "v".into(),
            name: "v".into(),
            status: VolumeStatus::Normal,
            raid_type: "shr".into(),
            file_system: "btrfs".into(),
            total_bytes: total,
            used_bytes: used,
        }
    }

    #[test]
    fn maps_calm_nas() {
        let s = map_status(&calm(), None, None).unwrap();
        assert_eq!(s.system.unwrap().level, Level::Ok);
        assert_eq!(
            s.backups,
            Some(AreaState {
                level: Level::Ok,
                problems: vec!["checking: Backup to SNAIL".into()],
            })
        );
    }

    #[test]
    fn verdicts_map_to_levels() {
        assert_eq!(Level::from(Verdict::Info), Level::Info);
        assert_eq!(Level::from(Verdict::Warn), Level::Warn);
        assert_eq!(Level::from(Verdict::Error), Level::Error);
        assert_eq!(Level::from(Verdict::Unknown), Level::Unknown);
    }

    /// `checking` is a permanent state: its info is never shown.
    #[test]
    fn backup_info_stays_ok_and_a_repair_is_info() {
        let mut st = calm();
        st.rows[1] = row(StatusArea::Volumes, Verdict::Info, &["volume_1 repairing"]);
        let s = map_status(&st, None, None).unwrap();
        assert_eq!(s.backups.unwrap().level, Level::Ok);
        assert_eq!(s.volumes.unwrap().level, Level::Info);
    }

    #[test]
    fn missing_package_area_is_none() {
        let mut st = calm();
        st.rows
            .retain(|r| !matches!(r.area, StatusArea::Containers | StatusArea::Backups));
        let s = map_status(&st, None, None).unwrap();
        assert!(s.containers.is_none());
        assert!(s.backups.is_none());
        assert!(s.system.is_some());
    }

    #[test]
    fn stopped_containers_named() {
        let list = ContainerList {
            items: vec![
                container("a", ContainerStatus::Running),
                container("b", ContainerStatus::Stopped),
                container("c", ContainerStatus::Running),
            ],
        };
        let s = map_status(&calm(), Some(&list), None).unwrap();
        assert_eq!(s.containers_running, Some((2, 3)));
        assert_eq!(s.stopped_containers, vec!["b".to_string()]);
    }

    #[test]
    fn list_failure_gives_none_numbers() {
        let s = map_status(&calm(), None, None).unwrap();
        assert_eq!(s.containers_running, None);
        assert!(s.stopped_containers.is_empty());
        assert_eq!(s.volume_used_pct, None);
    }

    #[test]
    fn all_unknown_is_a_failed_poll() {
        let st = NasStatus {
            rows: vec![
                row(StatusArea::System, Verdict::Unknown, &[]),
                row(StatusArea::Volumes, Verdict::Unknown, &[]),
                row(StatusArea::Disks, Verdict::Unknown, &[]),
                row(StatusArea::Updates, Verdict::Ok, &[]),
            ],
        };
        assert_eq!(
            map_status(&st, None, None).unwrap_err(),
            "no data from the NAS"
        );
    }

    #[test]
    fn fullest_volume_wins() {
        let list = VolumeList {
            items: vec![volume(50, 100), volume(90, 100), volume(10, 100)],
        };
        let s = map_status(&calm(), None, Some(&list)).unwrap();
        assert_eq!(s.volume_used_pct, Some(90.0));
    }

    #[test]
    fn checking_backup_through_real_status() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synology");
        let service = Service::new(
            Box::new(FixtureApi::load(&dir).unwrap()),
            jiff::tz::TimeZone::UTC,
        );
        let status = service.status("2026-11-29T12:00:00Z".parse().unwrap());
        let s = map_status(&status, None, None).unwrap();
        let backups = s.backups.expect("backups row");
        assert_eq!(backups.level, Level::Ok);
        assert!(backups.problems[0].starts_with("checking:"), "{backups:?}");
    }
}

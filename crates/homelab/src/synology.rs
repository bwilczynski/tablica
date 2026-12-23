//! Synology health snapshot, read through the `synoctl` library: one
//! `status` call carries the verdicts and the numbers behind them.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use synoctl::config::Password;
use synoctl::dsm::DsmApi;
use synoctl::dsm::client::DsmClient;
use synoctl::model::{AreaData, NasStatus, StatusArea, StatusRow, Verdict};
use synoctl::releases::{HttpReleases, Releases};
use synoctl::service::Service;

use crate::config::SynologyConfig;
use crate::unifi::Level;

/// How long a release lookup is reused.
const RELEASES_TTL: Duration = Duration::from_secs(6 * 3600);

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

/// Containers by release state, from the `Updates` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatesCount {
    pub behind: usize,
    pub up_to_date: usize,
    pub total: usize,
}

/// Hyper Backup at work, from the `Backups` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningBackup {
    /// `None` when DSM reports no progress, or several tasks run.
    pub pct: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SynologySnapshot {
    pub system: Option<AreaState>,
    pub volumes: Option<AreaState>,
    pub disks: Option<AreaState>,
    pub containers: Option<AreaState>,
    /// `None` for an area: its package is not installed, so it has no row.
    pub backups: Option<AreaState>,
    /// Kept apart from `backups`, whose other tasks may have problems.
    #[serde(default)]
    pub running_backup: Option<RunningBackup>,
    /// Keeps the area's level; the numbers are in `update_counts`.
    pub updates: Option<AreaState>,
    pub uptime_s: Option<i64>,
    pub temperature_c: Option<i64>,
    /// The fullest volume; `None` when unreadable or without sizes.
    pub volume_used_pct: Option<f64>,
    pub disk_count: Option<usize>,
    pub hottest_disk_c: Option<i64>,
    /// (running, total); `None` when the list could not be read.
    pub containers_running: Option<(usize, usize)>,
    pub backup_tasks: Option<usize>,
    /// `None` when the area is absent or unknown.
    pub update_counts: Option<UpdatesCount>,
    /// Taken right after `status()` returned; the cache's `fetched_at`.
    pub status_at: DateTime<Utc>,
}

fn area_row(rows: &[StatusRow], area: StatusArea) -> Option<&StatusRow> {
    rows.iter().find(|r| r.area == area)
}

fn area_state(row: Option<&StatusRow>) -> Option<AreaState> {
    row.map(|r| AreaState {
        level: r.verdict.into(),
        problems: r.problems.clone(),
    })
}

/// Takes synoctl's "running: Task A (4%), Task B" line out of the backups
/// area. A line with ", " may name several tasks, so its percentage is dropped.
fn take_running(area: &mut Option<AreaState>) -> Option<RunningBackup> {
    let problems = &mut area.as_mut()?.problems;
    let i = problems.iter().position(|p| p.starts_with("running: "))?;
    let line = problems.remove(i);
    let pct = line
        .strip_suffix("%)")
        .filter(|l| !l.contains(", "))
        .and_then(|l| l.rsplit_once(" ("))
        .and_then(|(_, n)| n.parse().ok())
        .filter(|n| *n <= 100);
    Some(RunningBackup { pct })
}

/// Backups' info is the permanent `checking` state (a running backup is read
/// apart, by `take_running`): never shown, so `Ok`.
fn quiet_info(mut area: Option<AreaState>) -> Option<AreaState> {
    if let Some(a) = area.as_mut().filter(|a| a.level == Level::Info) {
        a.level = Level::Ok;
    }
    area
}

/// Maps the NAS status report. Fails when no area but `Updates` could be
/// read at all.
pub fn map_status(status: &NasStatus) -> Result<SynologySnapshot, String> {
    let rows = &status.rows;
    let row = |a| area_row(rows, a);
    let system = area_state(row(StatusArea::System));
    let volumes = area_state(row(StatusArea::Volumes));
    let disks = area_state(row(StatusArea::Disks));
    let containers = area_state(row(StatusArea::Containers));
    let mut backups = quiet_info(area_state(row(StatusArea::Backups)));
    let running_backup = take_running(&mut backups);
    let updates = area_state(row(StatusArea::Updates));

    let all_unknown = [&system, &volumes, &disks, &containers, &backups]
        .into_iter()
        .flatten()
        .all(|s| s.level == Level::Unknown);
    if all_unknown {
        return Err("no data from the NAS".into());
    }

    let data = |a| row(a).and_then(|r| r.data.as_ref());
    let (uptime_s, temperature_c) = match data(StatusArea::System) {
        Some(AreaData::System {
            uptime_seconds,
            temperature_c,
            ..
        }) => (Some(*uptime_seconds), Some(*temperature_c)),
        _ => (None, None),
    };
    let volume_used_pct = match data(StatusArea::Volumes) {
        Some(AreaData::Volumes { items, .. }) => items
            .iter()
            .filter_map(|v| v.used_percent())
            .max_by(f64::total_cmp),
        _ => None,
    };
    let (disk_count, hottest_disk_c) = match data(StatusArea::Disks) {
        Some(AreaData::Disks {
            count, hottest_c, ..
        }) => (Some(*count), *hottest_c),
        _ => (None, None),
    };
    let containers_running = match data(StatusArea::Containers) {
        Some(AreaData::Containers { running, total, .. }) => Some((*running, *total)),
        _ => None,
    };
    let backup_tasks = match data(StatusArea::Backups) {
        Some(AreaData::Backups { tasks, .. }) => Some(*tasks),
        _ => None,
    };
    let update_counts = match data(StatusArea::Updates) {
        Some(AreaData::Updates {
            behind,
            up_to_date,
            total,
            ..
        }) => Some(UpdatesCount {
            behind: *behind,
            up_to_date: *up_to_date,
            total: *total,
        }),
        _ => None,
    };

    Ok(SynologySnapshot {
        system,
        volumes,
        disks,
        containers,
        backups,
        running_backup,
        updates,
        uptime_s,
        temperature_c,
        volume_used_pct,
        disk_count,
        hottest_disk_c,
        containers_running,
        backup_tasks,
        update_counts,
        status_at: Utc::now(),
    })
}

/// A service whose release sources come from image labels, kept in `dir`
/// when there is one.
pub(crate) fn service(
    api: Box<dyn DsmApi>,
    releases: Box<dyn Releases>,
    dir: Option<PathBuf>,
) -> Service {
    let s = Service::new(api, jiff::tz::TimeZone::system()).with_updates(
        releases,
        Vec::new(),
        "tablica config".to_string(),
    );
    match dir {
        Some(dir) => s.with_cache_dir(dir),
        None => s,
    }
}

/// One `status` call; `cache_dir` keeps the label sources and the release
/// lookups between polls.
pub async fn fetch(
    cfg: &SynologyConfig,
    cache_dir: &Path,
    timeout: Duration,
) -> Result<SynologySnapshot, String> {
    let cfg = cfg.clone();
    let dir = cache_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        // Without a cache the NAS is still read; only lookups repeat.
        let dir = match std::fs::create_dir_all(&dir) {
            Ok(()) => Some(dir),
            Err(e) => {
                tracing::warn!("synology cache dir {}: {e}; not caching", dir.display());
                None
            }
        };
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
        let releases = HttpReleases::new(dir.as_deref(), RELEASES_TTL, cfg.github_token.clone())
            .map_err(|e| e.to_string())?;
        let service = service(Box::new(client), Box::new(releases), dir);
        let status = service.status(Timestamp::now());
        let status_at = Utc::now();
        let mut snap = map_status(&status)?;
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
    use synoctl::releases::FixtureReleases;

    fn row(area: StatusArea, verdict: Verdict, problems: &[&str]) -> StatusRow {
        StatusRow {
            area,
            verdict,
            summary: String::new(),
            problems: problems.iter().map(|s| s.to_string()).collect(),
            data: None,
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
                    &["checking: Backup to offsite"],
                ),
                row(StatusArea::Updates, Verdict::Info, &["2 updates"]),
            ],
        }
    }

    fn fixtures_dir(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn status_service(api: FixtureApi, cache: &std::path::Path) -> Service {
        service(
            Box::new(api),
            Box::new(FixtureReleases::load(&fixtures_dir("synology-status")).unwrap()),
            Some(cache.to_path_buf()),
        )
    }

    fn status_of(service: &Service) -> NasStatus {
        service.status("2026-11-29T12:00:00Z".parse().unwrap())
    }

    #[test]
    fn maps_calm_nas() {
        let s = map_status(&calm()).unwrap();
        assert_eq!(s.system.unwrap().level, Level::Ok);
        assert_eq!(
            s.backups,
            Some(AreaState {
                level: Level::Ok,
                problems: vec!["checking: Backup to offsite".into()],
            })
        );
        assert_eq!(s.uptime_s, None);
        assert_eq!(s.update_counts, None);
    }

    #[test]
    fn maps_area_data() {
        let dir = tempfile::tempdir().unwrap();
        let api = FixtureApi::load(&fixtures_dir("synology-status")).unwrap();
        let s = map_status(&status_of(&status_service(api, dir.path()))).unwrap();
        assert_eq!(s.uptime_s, Some(360_000));
        assert_eq!(s.temperature_c, Some(41));
        assert!((s.volume_used_pct.unwrap() - 73.0).abs() < 0.01);
        assert_eq!(s.disk_count, Some(4));
        assert_eq!(s.hottest_disk_c, Some(38));
        assert_eq!(s.containers_running, Some((21, 21)));
        assert_eq!(s.backup_tasks, Some(2));
        assert_eq!(
            s.update_counts,
            Some(UpdatesCount {
                behind: 2,
                up_to_date: 3,
                total: 5
            })
        );
        assert_eq!(s.updates.unwrap().level, Level::Info);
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
        let s = map_status(&st).unwrap();
        assert_eq!(s.backups.unwrap().level, Level::Ok);
        assert_eq!(s.volumes.unwrap().level, Level::Info);
    }

    #[test]
    fn missing_package_area_is_none() {
        let mut st = calm();
        st.rows
            .retain(|r| !matches!(r.area, StatusArea::Containers | StatusArea::Backups));
        let s = map_status(&st).unwrap();
        assert!(s.containers.is_none());
        assert!(s.backups.is_none());
        assert!(s.system.is_some());
    }

    #[test]
    fn nas_unreadable_ignores_updates_row() {
        let st = NasStatus {
            rows: vec![
                row(StatusArea::System, Verdict::Unknown, &[]),
                row(StatusArea::Volumes, Verdict::Unknown, &[]),
                row(StatusArea::Disks, Verdict::Unknown, &[]),
                row(StatusArea::Updates, Verdict::Ok, &[]),
            ],
        };
        assert_eq!(map_status(&st).unwrap_err(), "no data from the NAS");
    }

    #[test]
    fn updates_unknown_maps_to_none_counts() {
        let mut st = calm();
        st.rows[5] = row(StatusArea::Updates, Verdict::Unknown, &[]);
        let s = map_status(&st).unwrap();
        assert_eq!(s.update_counts, None);
        assert_eq!(s.updates.unwrap().level, Level::Unknown);
    }

    #[test]
    fn fullest_volume_wins() {
        let dir = tempfile::tempdir().unwrap();
        let mut api = FixtureApi::load(&fixtures_dir("synology")).unwrap();
        let first = api.storage.volumes[0].clone();
        api.storage.volumes = [50, 90, 10]
            .iter()
            .enumerate()
            .map(|(i, used)| {
                let mut v = first.clone();
                v.id = format!("volume_{}", i + 1);
                v.size.total = "100".into();
                v.size.used = used.to_string();
                v
            })
            .collect();
        let s = map_status(&status_of(&status_service(api, dir.path()))).unwrap();
        assert_eq!(s.volume_used_pct, Some(90.0));
    }

    #[test]
    fn reads_the_nas_without_a_cache_dir() {
        let api = FixtureApi::load(&fixtures_dir("synology")).unwrap();
        let releases = FixtureReleases::load(&fixtures_dir("synology-status")).unwrap();
        let st = status_of(&service(Box::new(api), Box::new(releases), None));
        let s = map_status(&st).unwrap();
        assert!(s.volumes.is_some() && s.containers.is_some(), "{s:?}");
    }

    #[test]
    fn backup_checking_stays_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let api = FixtureApi::load(&fixtures_dir("synology")).unwrap();
        let s = map_status(&status_of(&status_service(api, dir.path()))).unwrap();
        let backups = s.backups.expect("backups row");
        assert_eq!(backups.level, Level::Ok);
        assert!(backups.problems[0].starts_with("checking:"), "{backups:?}");
    }

    /// The fixture's task 3 running at 42%, its other task as `other` leaves it.
    fn running_status(other: impl FnOnce(&mut FixtureApi)) -> SynologySnapshot {
        let dir = tempfile::tempdir().unwrap();
        let mut api = FixtureApi::load(&fixtures_dir("synology-status")).unwrap();
        api.backup_statuses.get_mut(&3).unwrap().progress = Some(42);
        let tasks = &mut api.backup_tasks.as_mut().unwrap().task_list;
        let t = tasks.iter_mut().find(|t| t.task_id == 3).unwrap();
        t.state = "backupable".into();
        t.status = "backup".into();
        other(&mut api);
        map_status(&status_of(&status_service(api, dir.path()))).unwrap()
    }

    #[test]
    fn running_backup_leaves_the_area() {
        let s = running_status(|api| {
            let tasks = &mut api.backup_tasks.as_mut().unwrap().task_list;
            tasks.retain(|t| t.task_id == 3);
        });
        assert_eq!(s.running_backup, Some(RunningBackup { pct: Some(42) }));
        assert_eq!(
            s.backups,
            Some(AreaState {
                level: Level::Ok,
                problems: vec![],
            })
        );
    }

    #[test]
    fn running_backup_beside_an_error() {
        let s = running_status(|api| {
            api.backup_statuses.get_mut(&4).unwrap().last_bkp_result = "failed".into();
            let tasks = &mut api.backup_tasks.as_mut().unwrap().task_list;
            let t = tasks.iter_mut().find(|t| t.task_id == 4).unwrap();
            t.state = "backupable".into();
            t.status = "none".into();
        });
        assert_eq!(s.running_backup, Some(RunningBackup { pct: Some(42) }));
        let backups = s.backups.unwrap();
        assert_eq!(backups.level, Level::Error);
        assert_eq!(backups.problems.len(), 1, "{backups:?}");
        assert!(backups.problems[0].starts_with("failed: "), "{backups:?}");
    }

    #[test]
    fn running_backup_percentage() {
        for (line, pct) in [
            ("running: Task A (4%)", Some(4)),
            ("running: Task A (0%)", Some(0)),
            ("running: Task A (100%)", Some(100)),
            ("running: Task A", None),
            ("running: Task A (4%), Task B (50%)", None),
            ("running: Task A (4%), Task B", None),
            ("running: Task A, Task B (4%)", None),
            ("running: Task (weekly) (4%)", Some(4)),
            ("running: Task 50%", None),
            ("running: Task (x%)", None),
            ("running: Task (999%)", None),
            ("running: ", None),
        ] {
            let mut st = calm();
            st.rows[4] = row(StatusArea::Backups, Verdict::Info, &["checking: C", line]);
            let s = map_status(&st).unwrap();
            assert_eq!(s.running_backup, Some(RunningBackup { pct }), "{line}");
            assert_eq!(s.backups.unwrap().problems, ["checking: C"], "{line}");
        }
        assert_eq!(map_status(&calm()).unwrap().running_backup, None);
    }

    #[test]
    fn old_cache_has_no_running_backup() {
        let mut json = serde_json::to_value(map_status(&calm()).unwrap()).unwrap();
        json.as_object_mut()
            .unwrap()
            .remove("running_backup")
            .unwrap();
        let s: SynologySnapshot = serde_json::from_value(json).unwrap();
        assert_eq!(s.running_backup, None);
    }

    /// A restore-only task (its destination corrupted) takes no more
    /// backups: an error with DSM's reason, though its last run succeeded.
    #[test]
    fn restore_only_backup_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mut api = FixtureApi::load(&fixtures_dir("synology")).unwrap();
        api.backup_tasks.as_mut().unwrap().task_list[0].state = "restore_only".into();
        let st = api.backup_statuses.get_mut(&3).unwrap();
        st.last_bkp_result = "done".into();
        st.last_bkp_error = "SYNO.SDS.Backup.Application:error:status_target_broken".into();
        let s = map_status(&status_of(&status_service(api, dir.path()))).unwrap();
        let backups = s.backups.expect("backups row");
        assert_eq!(backups.level, Level::Error);
        assert_eq!(
            backups.problems,
            ["error: Backup to LOCAL (destination corrupted)"]
        );
    }

    /// Source labels read on the first poll are reused from the cache dir
    /// when the container read fails on the next.
    #[test]
    fn label_sources_survive_failed_inspection() {
        let dir = tempfile::tempdir().unwrap();
        let api = FixtureApi::load(&fixtures_dir("synology-status")).unwrap();
        let first = map_status(&status_of(&status_service(api, dir.path()))).unwrap();
        assert_eq!(first.update_counts.unwrap().total, 5);

        let mut api = FixtureApi::load(&fixtures_dir("synology-status")).unwrap();
        api.fail_only = vec!["container"];
        let second = map_status(&status_of(&status_service(api, dir.path()))).unwrap();
        assert_eq!(second.update_counts, first.update_counts);
    }
}

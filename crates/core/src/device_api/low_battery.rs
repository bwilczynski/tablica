//! Whether a device is shown the low-battery screen.
//!
//! Switches on after `READINGS_TO_SWITCH_ON` non-zero check-ins in a row below
//! `ON_BELOW_VOLTS`, off at a check-in of `OFF_AT_VOLTS` or more; in between it
//! stays as it was. A missing, zero or nonsensical voltage changes nothing.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Utc};
use tokio::sync::oneshot;
use tracing::warn;

use crate::dashboard::View;
use crate::history::{History, LowBatteryRow};
use crate::render::LOW_BATTERY_TEMPLATE;

/// Below this a check-in counts toward switching on.
pub const ON_BELOW_VOLTS: f64 = 3.50;
/// At or above this the screen switches off.
pub const OFF_AT_VOLTS: f64 = 3.60;
/// Low check-ins in a row that switch the screen on.
pub const READINGS_TO_SWITCH_ON: u8 = 2;
/// How long a device on the low-battery screen sleeps: 12 hours.
pub const LOW_BATTERY_REFRESH_SECS: u32 = 43_200;

/// The low-battery screen's view; the template takes no data.
pub fn low_battery_view() -> View {
    View {
        template: LOW_BATTERY_TEMPLATE,
        context: minijinja::Value::UNDEFINED,
    }
}

/// Feeds one check-in's voltage into `row`.
pub fn observe_row(row: &mut LowBatteryRow, volts: Option<f64>) {
    let Some(v) = volts.filter(|v| v.is_finite() && *v > 0.0) else {
        return;
    };
    if v >= OFF_AT_VOLTS {
        *row = LowBatteryRow::default();
    } else if row.is_on {
        // Latched: only recovery changes anything, so nothing is rewritten.
    } else if v < ON_BELOW_VOLTS {
        row.below = row.below.saturating_add(1).min(READINGS_TO_SWITCH_ON);
        row.is_on = row.below >= READINGS_TO_SWITCH_ON;
    } else {
        row.below = 0;
    }
}

#[derive(Default)]
struct Inner {
    /// Per MAC: the row and when it last changed.
    states: HashMap<String, (LowBatteryRow, DateTime<Utc>)>,
    /// MACs whose current row is not known to be stored.
    unsaved: HashSet<String>,
    /// MACs with a save job waiting for the save thread.
    queued: HashSet<String>,
    /// Callers waiting for the next save of a MAC.
    waiters: HashMap<String, Vec<oneshot::Sender<()>>>,
    /// Per MAC: whether the last reply showed the low-battery screen.
    served_low: HashMap<String, bool>,
}

/// Every device's low-battery state, kept in `history.db`.
///
/// Saves run one at a time on a dedicated thread, and each writes the MAC's
/// row as it is when the save starts, so the last commit is always the newest
/// state. The thread keeps the retry bookkeeping, so a cancelled request
/// cannot lose a pending save.
pub struct LowBatteryStates {
    inner: Arc<Mutex<Inner>>,
    /// `None` when history is disabled or its startup read failed: memory only.
    saver: Option<Sender<String>>,
    history: Arc<History>,
}

fn lock(inner: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LowBatteryStates {
    /// Loads every stored row. When that fails the state starts empty and is
    /// never written this run, so an unread row cannot be overwritten.
    pub fn load(history: Arc<History>) -> Self {
        let inner = Arc::new(Mutex::new(Inner::default()));
        let saver = match history.low_battery() {
            Ok(rows) => {
                lock(&inner).states = rows
                    .into_iter()
                    .map(|(mac, row, at)| (mac, (row, at)))
                    .collect();
                spawn_saver(history.clone(), inner.clone())
            }
            Err(e) => {
                if history.is_available() {
                    warn!("low-battery state unavailable, kept in memory only: {e:#}");
                }
                None
            }
        };
        LowBatteryStates {
            inner,
            saver,
            history,
        }
    }

    /// Feeds a check-in's voltage in and returns whether the low-battery screen
    /// is on. Waits for the save when the state changed or an earlier save failed.
    pub async fn observe(&self, mac: &str, volts: Option<f64>) -> bool {
        let (on, wait) = {
            let mut inner = lock(&self.inner);
            let now = self.history.now();
            let entry = inner
                .states
                .entry(mac.to_owned())
                .or_insert((LowBatteryRow::default(), now));
            let before = entry.0;
            observe_row(&mut entry.0, volts);
            if entry.0 != before {
                entry.1 = now;
                inner.unsaved.insert(mac.to_owned());
            }
            let on = inner.states[mac].0.is_on;
            let wait = match &self.saver {
                Some(saver) if inner.unsaved.contains(mac) => {
                    let (done, wait) = oneshot::channel();
                    inner.waiters.entry(mac.to_owned()).or_default().push(done);
                    if inner.queued.insert(mac.to_owned()) && saver.send(mac.to_owned()).is_err() {
                        inner.queued.remove(mac);
                        inner.waiters.remove(mac);
                        None
                    } else {
                        Some(wait)
                    }
                }
                _ => None,
            };
            (on, wait)
        };
        if let Some(wait) = wait {
            let _ = wait.await;
        }
        on
    }

    /// Whether a save job for `mac` is waiting for the save thread.
    #[cfg(test)]
    fn is_queued(&self, mac: &str) -> bool {
        lock(&self.inner).queued.contains(mac)
    }

    /// Records which screen went out to `mac`; true when it may differ from what
    /// the panel showed before (always on the first reply after a start).
    pub fn served(&self, mac: &str, low: bool) -> bool {
        lock(&self.inner).served_low.insert(mac.to_owned(), low) != Some(low)
    }
}

fn spawn_saver(history: Arc<History>, inner: Arc<Mutex<Inner>>) -> Option<Sender<String>> {
    let (tx, rx) = mpsc::channel::<String>();
    let spawned = std::thread::Builder::new()
        .name("low-battery-save".into())
        .spawn(move || {
            for mac in rx {
                let (state, waiters) = {
                    let mut inner = lock(&inner);
                    inner.queued.remove(&mac);
                    let waiters = inner.waiters.remove(&mac).unwrap_or_default();
                    (inner.states.get(&mac).copied(), waiters)
                };
                if let Some((row, at)) = state {
                    let result = history.save_low_battery(&mac, row, at);
                    let mut inner = lock(&inner);
                    match result {
                        Ok(()) => {
                            if inner.states.get(&mac) == Some(&(row, at)) {
                                inner.unsaved.remove(&mac);
                            }
                        }
                        Err(e) => {
                            warn!(device = %mac, "saving the low-battery state failed: {e:#}")
                        }
                    }
                }
                for done in waiters {
                    let _ = done.send(());
                }
            }
        });
    match spawned {
        Ok(_) => Some(tx),
        Err(e) => {
            warn!("low-battery state kept in memory only: cannot start the save thread: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use chrono::{DateTime, Utc};

    use super::*;
    use crate::history::{History, LowBatteryRow};

    fn run(volts: &[f64]) -> bool {
        let mut s = LowBatteryRow::default();
        volts.iter().for_each(|v| observe_row(&mut s, Some(*v)));
        s.is_on
    }

    fn t0() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-03T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn open(dir: &std::path::Path) -> Arc<History> {
        let h = History::open(dir, Arc::new(t0));
        assert!(h.is_available());
        Arc::new(h)
    }

    /// The rows as stored, read on a separate connection.
    fn stored(dir: &std::path::Path) -> Vec<(String, bool, i64, i64)> {
        let conn = rusqlite::Connection::open(dir.join("history.db")).unwrap();
        let mut stmt = conn
            .prepare("SELECT device, is_on, below, at FROM low_battery ORDER BY device")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// Waits (off the runtime) for a stalled save to start.
    async fn started(rx: std::sync::mpsc::Receiver<()>) {
        tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5)))
            .await
            .unwrap()
            .expect("the save started");
    }

    /// Waits until a save job for `mac` is queued behind the running one.
    async fn queued(states: &LowBatteryStates, mac: &str) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !states.is_queued(mac) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the save was queued");
    }

    #[test]
    fn low_battery_one_low_reading_is_not_enough() {
        assert!(!run(&[3.49]));
    }
    #[test]
    fn low_battery_two_low_readings_switch_on() {
        assert!(run(&[3.49, 3.40]));
    }
    #[test]
    fn low_battery_reading_at_threshold_breaks_the_streak() {
        assert!(!run(&[3.49, 3.50, 3.49]));
    }
    #[test]
    fn low_battery_stays_on_between_thresholds() {
        assert!(run(&[3.49, 3.49, 3.55, 3.59]));
    }
    #[test]
    fn low_battery_switches_off_at_3_60() {
        assert!(!run(&[3.49, 3.49, 3.60]));
    }
    #[test]
    fn low_battery_needs_two_lows_again_after_off() {
        assert!(!run(&[3.49, 3.49, 4.1, 3.49]));
    }

    #[test]
    fn low_battery_ignores_zero_missing_and_garbage() {
        let mut s = LowBatteryRow::default();
        observe_row(&mut s, Some(3.49));
        for v in [
            Some(0.0),
            None,
            Some(-1.0),
            Some(f64::NAN),
            Some(f64::INFINITY),
        ] {
            observe_row(&mut s, v);
        }
        observe_row(&mut s, Some(3.48));
        assert!(s.is_on);
    }

    #[test]
    fn low_battery_no_battery_never_switches_on() {
        let mut s = LowBatteryRow::default();
        for _ in 0..5 {
            observe_row(&mut s, Some(0.0));
            observe_row(&mut s, None);
        }
        assert!(!s.is_on);
    }

    #[tokio::test]
    async fn low_battery_state_survives_reload() {
        let dir = tempfile::tempdir().unwrap();
        let states = LowBatteryStates::load(open(dir.path()));
        states.observe("AA", Some(3.45)).await;
        states.observe("AA", Some(3.44)).await;
        states.observe("BB", Some(3.45)).await; // one low: streak only
        let reloaded = LowBatteryStates::load(open(dir.path()));
        assert!(reloaded.observe("AA", None).await);
        assert!(reloaded.observe("AA", Some(3.52)).await);
        assert!(reloaded.observe("BB", Some(3.45)).await); // second low after restart
    }

    #[tokio::test]
    async fn low_battery_disabled_history_is_memory_only() {
        let states = LowBatteryStates::load(Arc::new(History::disabled()));
        states.observe("AA", Some(3.45)).await;
        assert!(states.observe("AA", Some(3.45)).await);
    }

    #[tokio::test]
    async fn low_battery_failed_write_is_retried() {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let states = LowBatteryStates::load(history.clone());
        states.observe("AA", Some(3.45)).await;
        history.hooks.failing_saves.store(1, Ordering::Relaxed);
        assert!(states.observe("AA", Some(3.45)).await);
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), false, 1, t0().timestamp())]
        );
        assert!(states.observe("AA", None).await); // no change: retries
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), true, 2, t0().timestamp())]
        );
        let reloaded = LowBatteryStates::load(open(dir.path()));
        assert!(reloaded.observe("AA", None).await);
    }

    #[tokio::test]
    async fn low_battery_failed_read_disables_writes() {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let first = LowBatteryStates::load(history.clone());
        first.observe("AA", Some(3.45)).await;
        first.observe("AA", Some(3.45)).await;
        history.hooks.fail_read.store(true, Ordering::Relaxed);
        let states = LowBatteryStates::load(history);
        assert!(!states.observe("AA", Some(3.45)).await); // memory: {off, 1}
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), true, 2, t0().timestamp())]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn low_battery_saves_are_ordered_per_device() {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let states = Arc::new(LowBatteryStates::load(history.clone()));
        let (release, start) = history.stall_next_save();
        let first = tokio::spawn({
            let states = states.clone();
            async move { states.observe("AA", Some(3.45)).await }
        });
        started(start).await; // the first save is held
        let second = tokio::spawn({
            let states = states.clone();
            async move { states.observe("AA", Some(3.45)).await }
        });
        queued(&states, "AA").await; // the second waits behind it
        release.send(()).unwrap();
        assert!(!first.await.unwrap());
        assert!(second.await.unwrap());
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), true, 2, t0().timestamp())]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn low_battery_cancelled_save_is_still_retried() {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let states = Arc::new(LowBatteryStates::load(history.clone()));
        states.observe("AA", Some(3.45)).await;
        history.hooks.failing_saves.store(1, Ordering::Relaxed);
        let (release, start) = history.stall_next_save();
        let task = tokio::spawn({
            let states = states.clone();
            async move { states.observe("AA", Some(3.45)).await }
        });
        started(start).await;
        task.abort();
        let _ = task.await;
        release.send(()).unwrap(); // the held save now fails, with nobody waiting
        assert!(states.observe("AA", None).await);
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), true, 2, t0().timestamp())]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn low_battery_save_waits_out_a_lock() {
        let dir = tempfile::tempdir().unwrap();
        let history = open(dir.path());
        let states = Arc::new(LowBatteryStates::load(history.clone()));
        states.observe("AA", Some(3.45)).await;
        // A short lock: the one state-changing save waits it out.
        let blocker = rusqlite::Connection::open(dir.path().join("history.db")).unwrap();
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
        let task = tokio::spawn({
            let states = states.clone();
            async move { states.observe("AA", Some(3.45)).await }
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        blocker.execute_batch("COMMIT").unwrap();
        assert!(task.await.unwrap());
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), true, 2, t0().timestamp())]
        );
        // A lock held past the deadline: the save fails, memory moves on.
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
        assert!(!states.observe("AA", Some(3.60)).await);
        blocker.execute_batch("COMMIT").unwrap();
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), true, 2, t0().timestamp())]
        );
        assert!(!states.observe("AA", None).await); // retried
        assert_eq!(
            stored(dir.path()),
            [("AA".into(), false, 0, t0().timestamp())]
        );
    }

    #[tokio::test]
    async fn low_battery_latched_state_is_stable_until_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let tick = Arc::new(std::sync::atomic::AtomicI64::new(0));
        let clock = {
            let tick = tick.clone();
            Arc::new(move || t0() + chrono::TimeDelta::seconds(tick.load(Ordering::SeqCst)))
        };
        let history = Arc::new(History::open(dir.path(), clock));
        let states = LowBatteryStates::load(history);
        states.observe("AA", Some(3.45)).await;
        tick.store(60, Ordering::SeqCst);
        assert!(states.observe("AA", Some(3.45)).await);
        let latched = [("AA".to_owned(), true, 2, t0().timestamp() + 60)];
        assert_eq!(stored(dir.path()), latched);
        for (n, v) in [3.40, 3.55, 3.30, 3.59].into_iter().enumerate() {
            tick.store(120 + n as i64 * 60, Ordering::SeqCst);
            assert!(states.observe("AA", Some(v)).await, "{v}");
            assert_eq!(stored(dir.path()), latched, "{v}");
        }
    }

    #[test]
    fn low_battery_malformed_stored_streak_does_not_overflow() {
        let mut s = LowBatteryRow {
            is_on: false,
            below: u8::MAX,
        };
        observe_row(&mut s, Some(3.40));
        assert_eq!(
            s,
            LowBatteryRow {
                is_on: true,
                below: READINGS_TO_SWITCH_ON
            }
        );
    }

    #[test]
    fn low_battery_streak_is_capped() {
        let mut s = LowBatteryRow::default();
        for _ in 0..300 {
            observe_row(&mut s, Some(3.40));
        }
        assert_eq!(
            s,
            LowBatteryRow {
                is_on: true,
                below: READINGS_TO_SWITCH_ON
            }
        );
    }

    #[tokio::test]
    async fn low_battery_served_reports_screen_changes() {
        let states = LowBatteryStates::load(Arc::new(History::disabled()));
        assert!(states.served("AA", false)); // first after start: unknown panel
        assert!(!states.served("AA", false));
        assert!(states.served("AA", true));
        assert!(!states.served("AA", true));
        assert!(states.served("AA", false));
    }
}

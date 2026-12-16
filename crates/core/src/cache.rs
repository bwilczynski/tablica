//! JSON-backed cache holding the last good data of one source.

use std::io;
use std::path::PathBuf;
use std::sync::RwLock;

use chrono::{DateTime, Duration, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Data together with the moment it was fetched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stamped<T> {
    pub data: T,
    pub fetched_at: DateTime<Utc>,
}

/// Version stamped on every cache file this build writes; a file with any
/// other version loads as outdated.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The cache file as read: `version` is missing in files from before it was added.
#[derive(Deserialize)]
struct StoredOwned<T> {
    data: T,
    fetched_at: DateTime<Utc>,
    #[serde(default)]
    version: Option<String>,
}

/// The cache file as written.
#[derive(Serialize)]
struct StoredRef<'a, T> {
    data: &'a T,
    fetched_at: DateTime<Utc>,
    version: &'a str,
}

struct Inner<T> {
    stamped: Option<Stamped<T>>,
    /// The data was loaded from a file another version wrote, and no fetch
    /// has replaced it yet.
    outdated: bool,
    error: Option<(DateTime<Utc>, String)>,
}

/// A source's freshness without its payload.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CacheStatus {
    pub fetched_at: Option<DateTime<Utc>>,
    /// True while the last refresh failed and no success has followed.
    pub failing: bool,
}

/// Last good data of one source, mirrored to a JSON file when it has a path.
///
/// Errors are kept in memory only.
pub struct SourceCache<T> {
    path: Option<PathBuf>,
    inner: RwLock<Inner<T>>,
}

impl<T> SourceCache<T> {
    /// A cache that lives only in memory and never touches the filesystem.
    pub fn memory() -> Self {
        Self {
            path: None,
            inner: RwLock::new(Inner {
                stamped: None,
                outdated: false,
                error: None,
            }),
        }
    }
}

impl<T: Serialize + DeserializeOwned + Clone> SourceCache<T> {
    /// Loads the file if present; a corrupt or unreadable file is logged and ignored.
    ///
    /// A file written by another version is loaded but marked outdated: see
    /// [`Self::is_outdated`].
    pub fn open(path: PathBuf) -> Self {
        let stored = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<StoredOwned<T>>(&bytes) {
                Ok(s) => Some(s),
                Err(e) => {
                    tracing::warn!("ignoring corrupt cache {}: {e}", path.display());
                    None
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                tracing::warn!("cannot read cache {}: {e}", path.display());
                None
            }
        };
        let outdated = stored
            .as_ref()
            .is_some_and(|s| s.version.as_deref() != Some(VERSION));
        if outdated {
            tracing::info!(
                "cache {} was written by another version; refetching soon",
                path.display()
            );
        }
        Self {
            path: Some(path),
            inner: RwLock::new(Inner {
                stamped: stored.map(|s| Stamped {
                    data: s.data,
                    fetched_at: s.fetched_at,
                }),
                outdated,
                error: None,
            }),
        }
    }

    pub fn get(&self) -> Option<Stamped<T>> {
        self.read().stamped.clone()
    }

    /// True while the data came from a file another version wrote (fields it
    /// lacks sit at their defaults), until the next successful [`Self::put`].
    /// Pollers should refetch such data right away, however fresh it looks.
    pub fn is_outdated(&self) -> bool {
        self.read().outdated
    }

    /// Stores the data and writes it atomically (temp file, then rename).
    ///
    /// The in-memory value is updated even when the write fails, and a
    /// successful put clears the recorded error.
    pub fn put(&self, data: T, at: DateTime<Utc>) -> io::Result<()> {
        let stamped = Stamped {
            data,
            fetched_at: at,
        };
        let result = self.write_file(&stamped);
        let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
        inner.stamped = Some(stamped);
        inner.outdated = false;
        inner.error = None;
        result
    }

    pub fn record_error(&self, msg: String, at: DateTime<Utc>) {
        let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
        inner.error = Some((at, msg));
    }

    pub fn last_error(&self) -> Option<(DateTime<Utc>, String)> {
        self.read().error.clone()
    }

    /// Freshness and failure state under one read lock; clones no payload.
    pub fn status(&self) -> CacheStatus {
        let inner = self.read();
        CacheStatus {
            fetched_at: inner.stamped.as_ref().map(|s| s.fetched_at),
            failing: inner.error.is_some(),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Inner<T>> {
        self.inner.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write_file(&self, stamped: &Stamped<T>) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let stored = StoredRef {
            data: &stamped.data,
            fetched_at: stamped.fetched_at,
            version: VERSION,
        };
        let bytes = serde_json::to_vec(&stored).map_err(io::Error::other)?;
        let mut tmp = path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let written = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        written
    }
}

/// `/healthz` entry for one source: when it was fetched, whether it is stale,
/// and the last refresh error.
pub fn source_health<T: Serialize + DeserializeOwned + Clone>(
    cache: &SourceCache<T>,
    now: DateTime<Utc>,
    max_age: Duration,
) -> serde_json::Value {
    let fetched_at = cache.get().map(|s| s.fetched_at);
    serde_json::json!({
        "fetched_at": fetched_at.map(|t| t.to_rfc3339()),
        "stale": fetched_at.is_none_or(|t| is_stale(t, now, max_age)),
        "last_error": cache.last_error().map(|(_, msg)| msg),
    })
}

/// True when the data is strictly older than `max_age`.
pub fn is_stale(fetched_at: DateTime<Utc>, now: DateTime<Utc>, max_age: Duration) -> bool {
    now - fetched_at > max_age
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 25, h, 0, 0).unwrap()
    }

    #[test]
    fn put_then_reopen_returns_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let cache = SourceCache::<Vec<String>>::open(path.clone());
        assert!(cache.get().is_none());
        cache.put(vec!["a".into()], t(8)).unwrap();
        let reopened = SourceCache::<Vec<String>>::open(path);
        let got = reopened.get().unwrap();
        assert_eq!(got.data, vec!["a".to_string()]);
        assert_eq!(got.fetched_at, t(8));
    }

    #[test]
    fn file_from_this_version_is_not_outdated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        SourceCache::<u32>::open(path.clone()).put(1, t(8)).unwrap();
        assert!(!SourceCache::<u32>::open(path).is_outdated());
    }

    #[test]
    fn file_from_another_version_is_loaded_but_outdated_until_put() {
        let dir = tempfile::tempdir().unwrap();
        for (name, file) in [
            (
                "unversioned.json",
                r#"{"data":1,"fetched_at":"2026-11-25T08:00:00Z"}"#,
            ),
            (
                "older.json",
                r#"{"data":1,"fetched_at":"2026-11-25T08:00:00Z","version":"0.0.1"}"#,
            ),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, file).unwrap();
            let cache = SourceCache::<u32>::open(path.clone());
            assert_eq!(cache.get().unwrap().data, 1, "{name}");
            assert_eq!(cache.get().unwrap().fetched_at, t(8), "{name}");
            assert!(cache.is_outdated(), "{name}");
            cache.put(2, t(9)).unwrap();
            assert!(!cache.is_outdated(), "{name}");
            assert!(!SourceCache::<u32>::open(path).is_outdated(), "{name}");
        }
    }

    #[test]
    fn empty_cache_is_not_outdated() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!SourceCache::<u32>::open(dir.path().join("c.json")).is_outdated());
        assert!(!SourceCache::<u32>::memory().is_outdated());
    }

    #[test]
    fn corrupt_file_yields_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        std::fs::write(&path, "{ not json").unwrap();
        let cache = SourceCache::<Vec<String>>::open(path);
        assert!(cache.get().is_none());
    }

    #[test]
    fn put_does_not_leave_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SourceCache::<u32>::open(dir.path().join("c.json"));
        cache.put(1, t(8)).unwrap();
        cache.put(2, t(9)).unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("c.json")]);
    }

    #[test]
    fn memory_cache_keeps_data_and_writes_nothing() {
        let c: SourceCache<u32> = SourceCache::memory();
        assert!(c.path.is_none());
        assert!(c.get().is_none());
        assert_eq!(
            c.status(),
            CacheStatus {
                fetched_at: None,
                failing: false
            }
        );
        c.put(7, t(9)).unwrap();
        assert_eq!(c.get().unwrap().data, 7);
        assert_eq!(
            c.status(),
            CacheStatus {
                fetched_at: Some(t(9)),
                failing: false
            }
        );
        c.record_error("x".into(), t(10));
        assert_eq!(c.last_error(), Some((t(10), "x".to_string())));
        assert!(c.status().failing);
        c.put(8, t(11)).unwrap();
        assert!(c.last_error().is_none());
        assert_eq!(c.get().unwrap().data, 8);
    }

    #[test]
    fn stale_boundaries() {
        let max = Duration::hours(2);
        assert!(!is_stale(t(8), t(10), max));
        assert!(is_stale(t(8), t(10) + Duration::seconds(1), max));
    }

    #[test]
    fn errors_are_memory_only_and_cleared_by_put() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.json");
        let cache = SourceCache::<u32>::open(path.clone());
        cache.record_error("boom".into(), t(8));
        assert_eq!(cache.last_error(), Some((t(8), "boom".to_string())));
        cache.put(1, t(9)).unwrap();
        assert!(cache.last_error().is_none());
        cache.record_error("again".into(), t(10));
        assert!(SourceCache::<u32>::open(path).last_error().is_none());
    }

    #[test]
    fn cache_is_send_sync() {
        fn assert_ss<X: Send + Sync>() {}
        assert_ss::<SourceCache<Vec<String>>>();
    }

    #[test]
    fn status_reflects_put_and_error() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SourceCache::<Vec<String>>::open(dir.path().join("c.json"));
        let status = |f, failing| CacheStatus {
            fetched_at: f,
            failing,
        };
        assert_eq!(cache.status(), status(None, false));
        cache.put(vec![], t(1)).unwrap();
        assert_eq!(cache.status(), status(Some(t(1)), false));
        cache.record_error("boom".to_owned(), t(2));
        assert_eq!(cache.status(), status(Some(t(1)), true));
        cache.put(vec![], t(3)).unwrap();
        assert_eq!(cache.status(), status(Some(t(3)), false));
    }
}

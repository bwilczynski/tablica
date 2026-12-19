//! The homelab dashboard's plug-in entry: caches, pollers and the view.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::board_view::SourceInput;
use crate::config::{HomelabConfig, PiholeConfig, SynologyConfig, TwydoConfig, UnifiConfig};
use crate::dns::Retry;
use crate::pihole::{self, PiholeSnapshot};
use crate::synology::{self, SynologySnapshot};
use crate::tasks_view::{TWYDO_EVERY, TWYDO_STALE_AFTER};
use crate::twydo::TwydoSnapshot;
use crate::twydo::client::fetch_snapshot;
use crate::unifi::{self, UnifiSnapshot};
use crate::view::{self, ViewInputs};
use crate::weather_view::WEATHER_STALE_AFTER;
use tablica_core::cache::{SourceCache, source_health};
use tablica_core::dashboard::{Dashboard, SourceState, View};
use tablica_core::diagnostics::{Row, Section, source_row};
use tablica_core::metrics::Recorder;
use tablica_core::polling::{IntervalPolicy, Outcome, run_poller};
use tablica_weather::{Weather, WeatherConfig};

pub(crate) const NAME: &str = "homelab";

const HEALTH_EVERY: Duration = Duration::from_secs(5 * 60);
const WEATHER_EVERY: Duration = Duration::from_secs(30 * 60);
const INTERVAL_SPREAD: f64 = 0.2;
const FORECAST_DAYS: u8 = 4;

const TWYDO_TIMEOUT: Duration = Duration::from_secs(20);
/// Per request of the blocking UniFi and DSM clients.
const LIBRARY_TIMEOUT: Duration = Duration::from_secs(60);
const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Older than this, a source counts as stale for health, diagnostics and metrics.
const SOURCE_MAX_AGE: chrono::Duration = TWYDO_STALE_AFTER;
const WEATHER_MAX_AGE: chrono::Duration = WEATHER_STALE_AFTER;

const OPEN_METEO: &str = "https://api.open-meteo.com";

/// The homelab sources' last good data, in memory only: task titles never reach
/// the data directory.
pub struct HomelabCaches {
    pub twydo: SourceCache<TwydoSnapshot>,
    pub unifi: SourceCache<UnifiSnapshot>,
    pub synology: SourceCache<SynologySnapshot>,
    pub pihole: SourceCache<PiholeSnapshot>,
    pub weather: SourceCache<Weather>,
}

impl Default for HomelabCaches {
    fn default() -> Self {
        Self {
            twydo: SourceCache::memory(),
            unifi: SourceCache::memory(),
            synology: SourceCache::memory(),
            pihole: SourceCache::memory(),
            weather: SourceCache::memory(),
        }
    }
}

/// The homelab dashboard: Twydo tasks on the left, the status board on the right.
/// Without a `[homelab]` section it shows the placeholder and polls nothing.
pub struct HomelabDashboard {
    cfg: Option<HomelabConfig>,
    tz: Tz,
    caches: Arc<HomelabCaches>,
    http: reqwest::Client,
    weather_base: String,
    /// Holds `homelab/synoctl`, the NAS's release lookups and label sources.
    data_dir: PathBuf,
}

impl HomelabDashboard {
    /// Builds the dashboard; no network traffic.
    pub fn new(cfg: Option<HomelabConfig>, tz: Tz, data_dir: &Path) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .timeout(HTTP_TIMEOUT)
            .build()
            .context("building the http client")?;
        Ok(Self {
            cfg,
            tz,
            caches: Arc::new(HomelabCaches::default()),
            http,
            weather_base: OPEN_METEO.to_owned(),
            data_dir: data_dir.to_path_buf(),
        })
    }

    /// The unconfigured dashboard: the placeholder, no pollers.
    pub fn placeholder(tz: Tz) -> Self {
        Self {
            cfg: None,
            tz,
            caches: Arc::new(HomelabCaches::default()),
            http: reqwest::Client::new(),
            weather_base: OPEN_METEO.to_owned(),
            data_dir: PathBuf::new(),
        }
    }

    /// A dashboard over pre-filled caches, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seeded(cfg: HomelabConfig, tz: Tz, caches: HomelabCaches) -> Self {
        Self {
            cfg: Some(cfg),
            tz,
            caches: Arc::new(caches),
            http: reqwest::Client::new(),
            weather_base: OPEN_METEO.to_owned(),
            data_dir: PathBuf::new(),
        }
    }

    /// Id, cache and max age of every configured source, in display order.
    fn configured_sources(&self) -> Vec<(&'static str, &dyn Probe, chrono::Duration)> {
        let Some(cfg) = &self.cfg else {
            return Vec::new();
        };
        let c = &*self.caches;
        let all: [(&'static str, bool, &dyn Probe, chrono::Duration); 5] = [
            ("twydo", cfg.twydo.is_some(), &c.twydo, SOURCE_MAX_AGE),
            ("unifi", cfg.unifi.is_some(), &c.unifi, SOURCE_MAX_AGE),
            (
                "synology",
                cfg.synology.is_some(),
                &c.synology,
                SOURCE_MAX_AGE,
            ),
            ("pihole", cfg.pihole.is_some(), &c.pihole, SOURCE_MAX_AGE),
            (
                "weather",
                cfg.weather.is_some(),
                &c.weather,
                WEATHER_MAX_AGE,
            ),
        ];
        all.into_iter()
            .filter(|(_, on, _, _)| *on)
            .map(|(id, _, cache, max_age)| (id, cache, max_age))
            .collect()
    }
}

/// A source cache's freshness, whatever its payload type.
trait Probe {
    fn health(&self, now: DateTime<Utc>, max_age: chrono::Duration) -> serde_json::Value;
    fn row(&self, label: &str, now: DateTime<Utc>, max_age: chrono::Duration) -> Row;
    fn state(&self, id: &str, now: DateTime<Utc>, max_age: chrono::Duration) -> SourceState;
}

impl<T: Serialize + DeserializeOwned + Clone> Probe for SourceCache<T> {
    fn health(&self, now: DateTime<Utc>, max_age: chrono::Duration) -> serde_json::Value {
        source_health(self, now, max_age)
    }

    fn row(&self, label: &str, now: DateTime<Utc>, max_age: chrono::Duration) -> Row {
        source_row(label, self, now, max_age)
    }

    fn state(&self, id: &str, now: DateTime<Utc>, max_age: chrono::Duration) -> SourceState {
        SourceState::from_status(id, self.status(), now, max_age)
    }
}

impl Dashboard for HomelabDashboard {
    fn load_templates(&self, env: &mut minijinja::Environment<'static>) {
        minijinja_embed::load_templates!(*env);
    }

    /// One poller per configured source, until `shutdown` is cancelled.
    fn spawn_pollers(
        self: Arc<Self>,
        shutdown: CancellationToken,
        recorder: Recorder,
    ) -> Vec<JoinHandle<()>> {
        let Some(cfg) = self.cfg.clone() else {
            return Vec::new();
        };
        let spawn = |id: &'static str, every: Duration| Poller {
            id,
            every,
            tz: self.tz,
            shutdown: shutdown.clone(),
            recorder: &recorder,
        };
        let mut handles = Vec::new();
        if let Some(c) = cfg.twydo {
            let caches = self.caches.clone();
            handles.push(spawn("twydo", TWYDO_EVERY).start(move || {
                let (c, caches) = (c.clone(), caches.clone());
                async move { poll_twydo(&c, &caches.twydo, TWYDO_TIMEOUT).await }
            }));
        }
        if let Some(c) = cfg.unifi {
            let caches = self.caches.clone();
            handles.push(spawn("unifi", HEALTH_EVERY).start(move || {
                let (c, caches) = (c.clone(), caches.clone());
                async move { poll_unifi(&c, &caches.unifi, LIBRARY_TIMEOUT).await }
            }));
        }
        if let Some(c) = cfg.synology {
            let caches = self.caches.clone();
            let dir = self.data_dir.join("homelab/synoctl");
            handles.push(spawn("synology", HEALTH_EVERY).start(move || {
                let (c, caches, dir) = (c.clone(), caches.clone(), dir.clone());
                async move { poll_synology(&c, &caches.synology, &dir, LIBRARY_TIMEOUT).await }
            }));
        }
        if let Some(c) = cfg.pihole {
            let caches = self.caches.clone();
            handles.push(spawn("pihole", HEALTH_EVERY).start(move || {
                let (c, caches) = (c.clone(), caches.clone());
                async move { poll_pihole(&c, &caches.pihole, pihole::RETRY).await }
            }));
        }
        if let Some(c) = cfg.weather {
            let this = self.clone();
            handles.push(spawn("weather", WEATHER_EVERY).start(move || {
                let this = this.clone();
                async move { this.poll_weather(&c).await }
            }));
        }
        handles
    }

    fn view(&self, now: DateTime<Tz>) -> anyhow::Result<View> {
        let c = &self.caches;
        let twydo = c.twydo.get();
        let weather = c.weather.get();
        let unifi = c.unifi.get();
        let synology = c.synology.get();
        let pihole = c.pihole.get();
        let view = view::build(
            now,
            self.cfg.as_ref(),
            ViewInputs {
                twydo: twydo.as_ref(),
                weather: weather.as_ref(),
                unifi: SourceInput {
                    data: unifi.as_ref(),
                    failing: c.unifi.status().failing,
                },
                synology: SourceInput {
                    data: synology.as_ref(),
                    failing: c.synology.status().failing,
                },
                pihole: SourceInput {
                    data: pihole.as_ref(),
                    failing: c.pihole.status().failing,
                },
            },
        );
        Ok(View {
            template: "homelab.html",
            context: minijinja::Value::from_serialize(&view),
        })
    }

    fn switch_at(&self) -> Option<NaiveTime> {
        None
    }

    fn health(&self, now: DateTime<Utc>) -> serde_json::Value {
        let entries = self.configured_sources().into_iter();
        serde_json::Value::Object(
            entries
                .map(|(id, cache, max_age)| (id.to_owned(), cache.health(now, max_age)))
                .collect(),
        )
    }

    fn diagnostics(&self, now: DateTime<Utc>) -> Vec<Section> {
        if self.cfg.is_none() {
            return Vec::new();
        }
        vec![Section {
            title: "Sources".to_owned(),
            rows: self
                .configured_sources()
                .into_iter()
                .map(|(id, cache, max_age)| cache.row(id, now, max_age))
                .collect(),
        }]
    }

    fn sources(&self, now: DateTime<Utc>) -> Vec<SourceState> {
        self.configured_sources()
            .into_iter()
            .map(|(id, cache, max_age)| cache.state(id, now, max_age))
            .collect()
    }
}

impl HomelabDashboard {
    async fn poll_weather(&self, cfg: &WeatherConfig) -> Outcome {
        let r = tablica_weather::fetch(&self.http, &self.weather_base, cfg, self.tz, FORECAST_DAYS)
            .await
            .map_err(|e| e.to_string());
        store("weather", &self.caches.weather, r, |_| Utc::now())
    }
}

/// What one source's poller needs besides its job.
struct Poller<'a> {
    id: &'static str,
    every: Duration,
    tz: Tz,
    shutdown: CancellationToken,
    recorder: &'a Recorder,
}

impl Poller<'_> {
    /// Runs `job` every `every` (jittered) until shutdown, reporting as `homelab/<id>`.
    fn start<F, Fut>(self, job: F) -> JoinHandle<()>
    where
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = Outcome> + Send + 'static,
    {
        let policy = IntervalPolicy::new(self.every, INTERVAL_SPREAD, rand::make_rng());
        tokio::spawn(run_poller(
            self.id.into(),
            self.tz,
            policy,
            self.shutdown,
            self.recorder.source(NAME, self.id),
            job,
        ))
    }
}

async fn poll_twydo(
    cfg: &TwydoConfig,
    cache: &SourceCache<TwydoSnapshot>,
    timeout: Duration,
) -> Outcome {
    let r = fetch_snapshot(&cfg.url, &cfg.key, timeout)
        .await
        .map_err(|e| e.to_string());
    store("twydo", cache, r, |_| Utc::now())
}

async fn poll_unifi(
    cfg: &UnifiConfig,
    cache: &SourceCache<UnifiSnapshot>,
    timeout: Duration,
) -> Outcome {
    let r = unifi::fetch(cfg, timeout).await;
    store("unifi", cache, r, |_| Utc::now())
}

async fn poll_synology(
    cfg: &SynologyConfig,
    cache: &SourceCache<SynologySnapshot>,
    cache_dir: &Path,
    timeout: Duration,
) -> Outcome {
    let r = synology::fetch(cfg, cache_dir, timeout).await;
    // Stamped when the status was read, not when the snapshot was stored.
    store("synology", cache, r, |s| s.status_at)
}

async fn poll_pihole(
    cfg: &PiholeConfig,
    cache: &SourceCache<PiholeSnapshot>,
    retry: Retry,
) -> Outcome {
    let r = pihole::fetch(cfg, retry).await;
    store("pihole", cache, r, |_| Utc::now())
}

/// Stores a good result stamped by `at`, or records the error and keeps the old data.
/// Error texts carry no credentials and no task titles.
fn store<T: Serialize + DeserializeOwned + Clone>(
    id: &str,
    cache: &SourceCache<T>,
    result: Result<T, String>,
    at: impl FnOnce(&T) -> DateTime<Utc>,
) -> Outcome {
    match result {
        Ok(data) => {
            let at = at(&data);
            if let Err(e) = cache.put(data, at) {
                warn!("{id}: cannot store the snapshot: {e}");
            }
            info!("{id} refreshed");
            Outcome::Ok
        }
        Err(msg) => {
            warn!("{id} refresh failed: {msg}");
            cache.record_error(msg, Utc::now());
            Outcome::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::UnifiAuth;
    use crate::test_support::{SampleState, sample_caches, sample_config, sample_now};
    use crate::twydo::client::fake_gateway::{self as fake, Script};
    use chrono::TimeZone;
    use chrono_tz::Europe::Warsaw;

    fn seeded() -> HomelabDashboard {
        HomelabDashboard::seeded(sample_config(), Warsaw, sample_caches(SampleState::Calm))
    }

    #[test]
    fn unconfigured_shows_placeholder() {
        let d = HomelabDashboard::placeholder(Warsaw);
        let now = Warsaw.with_ymd_and_hms(2026, 11, 25, 7, 0, 0).unwrap();
        let view = d.view(now).unwrap();
        assert_eq!(view.template, "homelab.html");
        assert_eq!(
            view.context.get_attr("placeholder").unwrap().to_string(),
            "Homelab: wkrótce"
        );
        let utc = now.with_timezone(&Utc);
        assert_eq!(d.health(utc), serde_json::json!({}));
        assert!(d.diagnostics(utc).is_empty());
        assert!(d.sources(utc).is_empty());
        assert!(d.switch_at().is_none());
    }

    #[test]
    fn view_uses_caches() {
        let d = seeded();
        let ctx = d.view(sample_now(SampleState::Calm)).unwrap().context;
        let tasks = ctx.get_attr("tasks").unwrap();
        let dzis = tasks
            .get_attr("sections")
            .unwrap()
            .get_item_by_index(1)
            .unwrap();
        assert_eq!(dzis.get_attr("title").unwrap().to_string(), "Dziś");
        let right = ctx.get_attr("right").unwrap();
        let tiles = right
            .get_attr("network")
            .unwrap()
            .get_attr("tiles")
            .unwrap();
        assert_eq!(tiles.len(), Some(3));
    }

    #[tokio::test]
    async fn failed_poll_records_error_and_keeps_data() {
        let caches = sample_caches(SampleState::Calm);
        let before = caches.unifi.get().unwrap();
        let cfg = UnifiConfig {
            host: "127.0.0.1:1".into(),
            auth: UnifiAuth::ApiKey("k".into()),
            site: "default".into(),
            insecure_tls: false,
        };
        let outcome = poll_unifi(&cfg, &caches.unifi, Duration::from_secs(1)).await;
        assert_eq!(outcome, Outcome::Failed);
        assert_eq!(caches.unifi.get().unwrap(), before);
        assert!(caches.unifi.status().failing);
        assert!(caches.unifi.last_error().is_some());
    }

    #[tokio::test]
    async fn pihole_poll_failure_records_error() {
        use crate::dns::fake;
        let (server, _) = fake::serve(Default::default()).await;
        let caches = HomelabCaches::default();
        let pihole = PiholeConfig {
            server,
            blocked_name: "doubleclick.net".into(),
            home_name: None,
        };
        let retry = Retry {
            tries: 1,
            timeout: Duration::from_millis(100),
        };
        assert_eq!(
            poll_pihole(&pihole, &caches.pihole, retry).await,
            Outcome::Failed
        );
        // Through the dashboard, so the health entry is wired to this cache.
        let cfg = HomelabConfig {
            pihole: Some(pihole),
            ..sample_config()
        };
        let d = HomelabDashboard::seeded(cfg, Warsaw, caches);
        let health = d.health(Utc::now());
        assert_eq!(
            health["pihole"]["last_error"],
            format!("example.com: no answer from {server}")
        );
        assert!(health["unifi"]["last_error"].is_null());
        let failing: Vec<_> = d
            .sources(Utc::now())
            .into_iter()
            .filter(|s| s.failing)
            .map(|s| s.id)
            .collect();
        assert_eq!(failing, ["pihole"]);
    }

    #[tokio::test]
    async fn refused_twydo_keeps_previous_snapshot() {
        let caches = sample_caches(SampleState::Calm);
        let before = caches.twydo.get().unwrap();
        let refusal = serde_json::json!({
            "code": -32000,
            "message": "invalid views.get params",
            "data": { "kind": "invalid" },
        });
        let (url, rec) = fake::start(Script(vec![fake::Conn::Refuse(refusal)])).await;
        let cfg = TwydoConfig {
            url,
            key: "k".into(),
        };
        let outcome = poll_twydo(&cfg, &caches.twydo, Duration::from_secs(5)).await;
        assert_eq!(outcome, Outcome::Failed);
        assert_eq!(rec.lock().unwrap().headers.len(), 1);
        assert_eq!(caches.twydo.get().unwrap(), before);
        assert!(caches.twydo.status().failing);
    }

    #[test]
    fn sources_and_diagnostics_list_configured_sources_only() {
        let now = sample_now(SampleState::Calm).with_timezone(&Utc);
        let full = seeded();
        let ids: Vec<_> = full.sources(now).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["twydo", "unifi", "synology", "pihole", "weather"]);
        assert!(full.sources(now).iter().all(|s| !s.stale && !s.failing));
        let sections = full.diagnostics(now);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].title, "Sources");
        let labels: Vec<_> = sections[0].rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["twydo", "unifi", "synology", "pihole", "weather"]);
        let health = full.health(now);
        assert_eq!(health.as_object().unwrap().len(), 5);
        assert_eq!(health["weather"]["stale"], false);

        let cfg = HomelabConfig {
            twydo: None,
            weather: None,
            ..sample_config()
        };
        let partial = HomelabDashboard::seeded(cfg, Warsaw, HomelabCaches::default());
        let ids: Vec<_> = partial.sources(now).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["unifi", "synology", "pihole"]);
        assert!(partial.sources(now).iter().all(|s| s.stale));
        let labels: Vec<_> = partial.diagnostics(now)[0]
            .rows
            .iter()
            .map(|r| r.label.clone())
            .collect();
        assert_eq!(labels, ["unifi", "synology", "pihole"]);
        let health = partial.health(now);
        let keys: Vec<_> = health.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["pihole", "synology", "unifi"]);
        assert!(health["unifi"]["fetched_at"].is_null());
    }

    #[test]
    fn stale_weather_uses_its_own_max_age() {
        let caches = sample_caches(SampleState::Calm);
        let at = sample_now(SampleState::Calm).with_timezone(&Utc);
        let w = caches.weather.get().unwrap().data;
        caches
            .weather
            .put(w, at - chrono::Duration::minutes(45))
            .unwrap();
        let t = caches.twydo.get().unwrap().data;
        caches
            .twydo
            .put(t, at - chrono::Duration::minutes(45))
            .unwrap();
        let d = HomelabDashboard::seeded(sample_config(), Warsaw, caches);
        let stale: Vec<_> = d.sources(at).into_iter().map(|s| (s.id, s.stale)).collect();
        let of = |id: &str| stale.iter().find(|s| s.0 == id).unwrap().1;
        assert!(of("twydo"));
        assert!(!of("weather"));
    }

    #[tokio::test]
    async fn weather_poll_asks_for_four_days() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/forecast"))
            .and(query_param("forecast_days", "4"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../weather/tests/fixtures/forecast.json")),
            )
            .expect(1)
            .mount(&server)
            .await;
        let mut d = HomelabDashboard::seeded(sample_config(), Warsaw, HomelabCaches::default());
        d.weather_base = server.uri();
        let cfg = sample_config().weather.unwrap();
        assert_eq!(d.poll_weather(&cfg).await, Outcome::Ok);
        assert!(d.caches.weather.get().is_some());
        assert!(!d.caches.weather.status().failing);
    }

    #[tokio::test]
    async fn unconfigured_spawns_no_pollers() {
        let d = Arc::new(HomelabDashboard::placeholder(Warsaw));
        let handles = d.spawn_pollers(CancellationToken::new(), Recorder::new(&[], &[]));
        assert!(handles.is_empty());
    }
}

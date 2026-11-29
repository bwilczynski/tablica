# Homelab Dashboard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the "Homelab: wkrótce" placeholder with the two-column homelab dashboard:
Twydo tasks on the left, and on the right weather plus UniFi/Synology health that adapts to
problems.

**Architecture:** The `tablica-homelab` crate gets four in-memory sources, each polled every
5–30 minutes into a `SourceCache`:
- Twydo, through its gateway over WebSocket JSON-RPC with the `display` role.
- UniFi, through the `unifictl` library.
- Synology, through the `synoctl` library.
- Open-Meteo weather, through a new shared `tablica-weather` crate moved out of `family`.

Pure view-model builders turn the cached snapshots into a serializable `HomelabView`, which
`homelab.html` renders. Each source stores its own mapped, serde-able snapshot (never the
library's types), so view building is pure and fully unit-testable.

**Tech Stack:**
- Rust 2024, tokio, minijinja + takumi (existing render path).
- `tokio-tungstenite` for the gateway WebSocket.
- `unifictl` and `synoctl` as git dependencies (blocking reqwest, used in `spawn_blocking`).

**Spec:** `docs/superpowers/specs/2026-11-29-homelab-dashboard-design.md` (mockup:
`docs/superpowers/specs/2026-11-29-homelab-dashboard-mockup.html`). Read both before any task.

## Global Constraints

- Twydo is a client-only integration. Tablica never reads Twydo's vdir/CalDAV. It only calls
  `views.get` over `/ws` with `Authorization: Bearer <key>` (role `display`).
- No change to Twydo, `unifictl` or `synoctl` behaviour. Depend on them by tag:
  - `unifictl = { git = "https://github.com/bwilczynski/unifictl", tag = "v0.4.4" }`
  - `synoctl = { git = "https://github.com/bwilczynski/synoctl", tag = "v0.3.0" }`
- Homelab caches are **in memory** (task titles must not be written to tablica's data dir).
- Screen: 800×480, four greys `#000 #555 #aaa #fff`, font Inter, Polish everywhere. The only
  exception is the small English detail lines (synoctl `problems`, Twydo sync `headline`),
  which are shown as is.
- Never a problem card for: UniFi `alarms`, UniFi `updates`, synoctl `updates` (not used at
  all), backups rated `info` (`checking`), a WAN rated `idle`.
- At most 3 problem cards, then `+N`. Cards order: error, then warn, then grey "brak danych",
  each in source order (UniFi, Synology, Twydo).
- All on-screen strings live in `crates/homelab/src/text.rs` (as the family crate keeps
  them under `text/`).
- `mise run lint` (clippy `-D warnings` + fmt) and `mise run test` must pass after each task.
- Every task that creates a module also declares it in `crates/homelab/src/lib.rs` in the
  same task, and adds the dependencies it needs, dev-dependencies included, in that task.
  After a filtered `cargo test -p … <filter>`, check that the summary shows **more than 0**
  tests run.
- Blocking library calls get per-request client timeouts through the clients' own
  `with_timeout`. `tokio::time::timeout` around a `spawn_blocking` does not stop the
  thread. Each source has at most one poll in flight, which `run_poller` already
  guarantees because it awaits the job. On shutdown the runtime waits at most 500 ms
  (`shutdown_timeout`) for blocking work and then exits. Per-request HTTP timeouts bound
  individual requests only; a poll may issue several requests and is not guaranteed to
  finish before exit.
- Commit messages follow Conventional Commits and carry **no** AI attribution trailer.

## Review Focus

1. **A timed task crosses its deadline between the three `views.get` calls**: it appears in
   both `next_3_days.today` and `today.overdue`. Expected: shown once, under Zaległe (Task 4
   test `dedupe_prefers_overdue_over_day`).
2. **Twydo/weather outage through midnight**: Sunday's snapshot rendered Monday morning.
   Expected: no "Dziś"/"Jutro" on Sunday data, absolute headers, no Zaległe, dated
   `stan na`, no current-weather block (Task 5 `outage_through_midnight_uses_absolute_headers`,
   Task 8 `weather_from_yesterday_is_not_drawn`, Task 9 render test).
3. **One unreadable UniFi/DSM area vs a whole source down**: a single `unknown` row must show
   `?`, not a grey card. The synoctl all-unknown result must be a failed poll, not cached
   data (Task 6 `single_unknown_area_is_question_mark`, Task 7
   `all_unknown_is_a_failed_poll`).
4. **Long titles and many tasks**: titles ellipsized, the longest day cut first with
   `+N więcej`, every day header still drawn (Task 5 `overflow_cuts_longest_day_first`,
   Task 9 worst-case render).
5. **Unparseable or unexpected Twydo `due` text** (a future Twydo wording): the row renders
   with no date or time, and the render never fails (Task 5
   `unknown_due_text_renders_without_time`).

---

## File Structure

```
crates/weather/                    NEW crate tablica-weather (moved from family)
  Cargo.toml
  src/lib.rs                       Weather, Daily, HourlyPrecip, Condition, PrecipKind,
                                   WeatherConfig, WeatherError, parse, fetch, first_precip
crates/family/src/sources/weather.rs   DELETED (re-exported from tablica-weather)
crates/family/src/text/mod.rs      Condition/PrecipKind re-exported from tablica-weather
crates/family/src/{refresh.rs,config.rs,view.rs,sources/mod.rs}  imports updated
crates/core/src/cache.rs           + SourceCache::memory()
crates/homelab/
  Cargo.toml                       + deps
  src/lib.rs                       entry(), parse(); re-exports
  src/config.rs                    HomelabConfig + parsing          (Task 3)
  src/text.rs                      every Polish string + plurals    (Tasks 3–8)
  src/twydo/mod.rs                 snapshot types, assemble()       (Task 4)
  src/twydo/client.rs              WS JSON-RPC fetch, pair()        (Task 4)
  src/tasks_view.rs                left column view model           (Task 5)
  src/unifi.rs                     fetch + map to UnifiSnapshot     (Task 6)
  src/synology.rs                  fetch + map to SynologySnapshot  (Task 7)
  src/health_view.rs               right column view model          (Task 8)
  src/view.rs                      HomelabView + build()            (Task 8)
  src/dashboard.rs                 HomelabDashboard, pollers, caches (Task 9)
  src/test_support.rs              sample snapshots (feature test-support) (Tasks 5–9)
  src/render_tests.rs              render + previews                 (Task 9)
  templates/homelab.html           the screen                        (Task 9)
  templates/icons/*.svg            weather icons (copies of family's) + warn.svg, clock.svg
crates/tablica/src/main.rs         + `twydo-pair` subcommand         (Task 10)
crates/tablica/src/{render_tests.rs,config_tests.rs}  updated       (Tasks 3, 9)
README.md, config.sample.toml      docs                              (Task 11)
```

---

### Task 1: Move the Open-Meteo source into a shared `tablica-weather` crate

The homelab dashboard is the second one that needs weather. The crates design says a source
moves to a shared crate exactly then.

**Files:**
- Create: `crates/weather/Cargo.toml`, `crates/weather/src/lib.rs`
- Delete: `crates/family/src/sources/weather.rs` (its tests move with it)
- Modify: `crates/family/Cargo.toml`, `crates/family/src/sources/mod.rs`,
  `crates/family/src/text/mod.rs`, `crates/family/src/config.rs`,
  `crates/family/src/refresh.rs`, `crates/family/src/view.rs`,
  `crates/family/src/dashboard.rs`, `crates/family/src/test_support.rs`

**Interfaces:**
- Produces (in `tablica_weather`):
  - `pub struct Weather { current_temp_c, current: Condition, today: Daily, tomorrow: Daily, #[serde(default)] later: Vec<Daily>, hourly: Vec<HourlyPrecip> }`.
    `later` holds the days after tomorrow. It must stay `#[serde(default)]` so existing
    family `weather.json` caches still load.
  - `impl Weather { pub fn day(&self, date: NaiveDate) -> Option<&Daily> }`, which now
    also searches `later`.
  - `impl Weather { pub fn first_precip(&self, day: NaiveDate, from_hour: u32, threshold: u8) -> Option<&HourlyPrecip> }`.
    This is the family's existing `h.at.date() == day && h.at.hour() >= from_hour && h.probability >= threshold` rule.
  - `pub const PRECIP_THRESHOLD: u8 = 30;`
  - `pub struct Daily`, `pub struct HourlyPrecip`, `pub enum Condition`, `pub enum PrecipKind`,
    `pub struct WeatherConfig { latitude: f64, longitude: f64 }`: unchanged shapes.
  - `pub enum WeatherError { Http(reqwest::Error), Status(u16), Parse(&'static str) }`,
    using `thiserror` with the same messages as family's `SourceError`.
  - `pub fn parse(json: &str) -> Result<Weather, WeatherError>`
  - `pub async fn fetch(client: &reqwest::Client, base_url: &str, cfg: &WeatherConfig, tz: Tz, forecast_days: u8) -> Result<Weather, WeatherError>`
  - `pub fn condition_from_wmo(code: u16) -> Condition`
- Family keeps `forecast_days = 2`, and `impl From<WeatherError> for SourceError` maps
  variant to variant.

- [ ] **Step 1: Create the crate and move the code and tests.** The workspace glob
  `crates/*` picks the crate up. Add the dependencies `chrono`, `chrono-tz`, `reqwest`,
  `serde`, `serde_json`, `thiserror` and `tracing`, and the dev-dependencies `wiremock` and
  `tokio` (macros, rt). Adapt the moved tests as follows:
  - Move `crates/family/tests/fixtures/weather/forecast.json` to
    `crates/weather/tests/fixtures/forecast.json` and fix its `include_str!` path.
  - The moved fetch tests call `fetch(..., 2)` and assert `WeatherError`, not `SourceError`.
  - `later` is `pub`. Family's `test_support::weather()` literal sets `later: vec![]`.
- [ ] **Step 2: Write the new failing tests in `crates/weather/src/lib.rs`**

```rust
#[test]
fn parse_keeps_days_after_tomorrow_in_later() {
    // a 4-day response: daily.time = 2026-11-29..2026-12-02
    let w = parse(&four_day_json()).unwrap();
    assert_eq!(w.today.date, d(2026, 11, 29));
    assert_eq!(w.tomorrow.date, d(2026, 11, 30));
    assert_eq!(w.later.iter().map(|x| x.date).collect::<Vec<_>>(), [d(2026, 12, 1), d(2026, 12, 2)]);
    assert_eq!(w.day(d(2026, 12, 2)).unwrap().date, d(2026, 12, 2));
}

#[test]
fn cache_without_later_loads() {
    let w: Weather = serde_json::from_str(TWO_DAY_CACHE_JSON).unwrap();
    assert!(w.later.is_empty());
}

#[tokio::test]
async fn fetch_sends_forecast_days() {
    // wiremock: query_param("forecast_days", "4") matches; fetch(..., 4) returns Ok
}

#[test]
fn first_precip_skips_earlier_hours_and_low_probability() {
    // hourly: 14:00 80%, 15:00 20%, 16:00 40% → first_precip(day, 15, 30) is 16:00
}
```

- [ ] **Step 3: Run `cargo test -p tablica-weather` and confirm the new tests fail.**
- [ ] **Step 4: Implement `later`, `forecast_days`, `first_precip` and `PRECIP_THRESHOLD`.**
  `parse` fills `today` from index 0, `tomorrow` from index 1, and `later` from indexes 2 onward.
- [ ] **Step 5: Point the family crate at `tablica_weather`:**
  - `sources::weather` and `text::{Condition, PrecipKind}` become `pub use` re-exports.
  - `WeatherConfig` comes from the new crate.
  - `refresh_weather_once` calls `fetch(..., 2)` and maps the error with
    `SourceError::from`. It **keeps calling `fail(...)`** on the error path, not an early
    `?`, so `last_error` is still recorded (the test near `refresh.rs:487` must stay green).
  - `view.rs` uses `w.first_precip(today, hour, PRECIP_THRESHOLD)`.
- [ ] **Step 6: Run `mise run test` and `mise run lint`.** Expected: all pass, including
  family's `pre_split_cache_files_load_unchanged` and every view test, unchanged.
- [ ] **Step 7: Commit:** `refactor: move the Open-Meteo source into a shared weather crate`

---

### Task 2: In-memory `SourceCache`

**Files:**
- Modify: `crates/core/src/cache.rs`

**Interfaces:**
- Produces: `impl<T> SourceCache<T> { pub fn memory() -> Self }`. `path` becomes
  `Option<PathBuf>`. `put` skips the file and returns `Ok(())` when `path` is `None`.
  `open` is unchanged for callers.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn memory_cache_keeps_data_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cwd_before = std::fs::read_dir(dir.path()).unwrap().count();
    let c: SourceCache<u32> = SourceCache::memory();
    c.put(7, t(9)).unwrap();
    assert_eq!(c.get().unwrap().data, 7);
    c.record_error("x".into(), t(10));
    assert!(c.status().failing);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), cwd_before);
}
```

- [ ] **Step 2: Run `cargo test -p tablica-core memory_cache` and confirm it FAILs
  (no `memory`).**
- [ ] **Step 3: Implement `SourceCache::memory()`.**
- [ ] **Step 4: Run `mise run test`. Expected: PASS.**
- [ ] **Step 5: Commit:** `feat: add an in-memory source cache`

---

### Task 3: `[homelab]` config

**Files:**
- Create: `crates/homelab/src/config.rs`, `crates/homelab/src/text.rs` (empty module with a
  doc comment for now)
- Modify: `crates/homelab/src/lib.rs` (`parse` uses it; `pub mod config; mod text;`),
  `crates/homelab/Cargo.toml` (add `tablica-weather`, `tracing`; dev: `tempfile`),
  `crates/tablica/src/config_tests.rs`

**Interfaces:**
- Produces (`tablica_homelab::config`):

```rust
pub struct HomelabConfig {
    pub twydo: Option<TwydoConfig>,
    pub unifi: Option<UnifiConfig>,
    pub synology: Option<SynologyConfig>,
    pub weather: Option<tablica_weather::WeatherConfig>,
}
pub struct TwydoConfig { pub url: String, pub key: String }            // key from key_secret/key_env
pub struct UnifiConfig { pub host: String, pub auth: UnifiAuth, pub site: String, pub insecure_tls: bool }
pub enum UnifiAuth { ApiKey(String), Session { username: String, password: String } }
pub struct SynologyConfig { pub host: String, pub username: String, pub password: String,
                            pub insecure_tls: bool, pub auth_version: u32 /* default 6 */ }
pub fn parse_config(section: Option<&toml::Value>, secrets: &Secrets) -> Result<Option<HomelabConfig>, ConfigError>;
```

  `Debug` impls redact every secret, using `tablica_core::config::REDACTED` as family does.
  `None` (no `[homelab]`, or a `[homelab]` with none of the four subsections) means the
  placeholder stays. `parse` in `lib.rs` therefore still always returns `Some(...)`: it
  wraps `Option<HomelabConfig>`.
- TOML keys, exactly as in the spec's Config section:
  - `[homelab.twydo] url, key_secret|key_env`
  - `[homelab.unifi] host, api_key_secret|api_key_env` **or**
    `username_secret|username_env + password_secret|password_env`, `site` (default
    `"default"`), `insecure_tls` (default `false`)
  - `[homelab.synology] host, username_secret|username_env, password_secret|password_env,
    insecure_tls` (default `false`), `auth_version` (default `6`)
  - `[homelab.weather] latitude, longitude`
- Errors use `ConfigError::Dashboard { section: "homelab", message }`. UniFi with both or
  neither auth form is an error: `"[homelab.unifi] needs api_key_* or username_*/password_*"`.

- [ ] **Step 1: Write failing tests in `config.rs`.** Use a temp secrets dir, following
  `crates/family/src/config.rs` tests:
  - `missing_section_is_none`
  - `empty_section_is_none`
  - `full_section_parses`: all four, secrets read from files, `site`/`insecure_tls`/`auth_version` defaults applied
  - `unifi_needs_exactly_one_auth`
  - `debug_redacts_secrets`: `format!("{cfg:?}")` contains no secret value
- [ ] **Step 2: Run `cargo test -p tablica-homelab config` and confirm they FAIL.**
- [ ] **Step 3: Implement it.** Use raw serde shapes plus `secrets.resolve(owner, key, secret, env)`.
- [ ] **Step 4: In `crates/tablica/src/config_tests.rs`, keep
  `homelab_section_with_keys_is_ignored` passing.** Unknown keys are ignored, not denied.
  Add `homelab_twydo_secret_missing_is_an_error`.
- [ ] **Step 5: Run `mise run test` and `mise run lint`. Expected: PASS.**
- [ ] **Step 6: Commit:** `feat: parse the [homelab] config section`

---

### Task 4: Twydo client and snapshot

**Files:**
- Create: `crates/homelab/src/twydo/mod.rs`, `crates/homelab/src/twydo/client.rs`
- Modify: `Cargo.toml` (workspace: `tokio-tungstenite = { version = "0.28", default-features = false, features = ["connect", "handshake"] }`, `futures-util = "0.3"`), `crates/homelab/Cargo.toml` (`tokio-tungstenite`, `futures-util`, `reqwest`; dev: `wiremock`, `tokio` with `macros`/`rt`/`net`), `crates/homelab/src/lib.rs` (`pub mod twydo;`, plus `pub use twydo::client::pair as twydo_pair;`)

**Interfaces:**
- Wire types (private, `serde::Deserialize`, unknown fields ignored), from
  `twydo/schema/released.openrpc.json`:
  - `ViewsGetResult { epoch: String, revision: u64, today: NaiveDate, now: DateTime<FixedOffset>, sections: Vec<ViewSection>, sync: Option<SyncSummary> }`
  - `ViewSection { group: String, date: Option<NaiveDate>, rows: Vec<ViewRow> }`
  - `ViewRow { uid: String, title: String, depth: u8, kind: String, due: Option<String>, completed: bool }`
  - `SyncSummary { attention: bool, headline: Option<String> }`

  `group` stays a `String` because the set is open. If `today` is missing in a reply (an
  older daemon), derive it from `now.date_naive()`.
- Produces (stored in the cache, so `Serialize + Deserialize + Clone + PartialEq + Debug`):

```rust
pub enum TaskKind { Task, Checklist, Project }       // "Task"/"Checklist"/"Project"; unknown → Task
pub struct TaskRow { pub uid: String, pub title: String, pub kind: TaskKind, pub due: Option<String>, pub completed: bool }
pub struct TwydoSnapshot {
    pub today: NaiveDate,
    pub overdue: Vec<TaskRow>,
    pub days: [Vec<TaskRow>; 3],          // today, tomorrow, day after (open rows only)
    pub completed_today: Vec<TaskRow>,
    pub sync_attention: Option<String>,   // Some(headline or "") when sync.attention
}
pub(crate) fn assemble(next3: ViewsGetResult, today_view: ViewsGetResult, done: ViewsGetResult) -> Result<TwydoSnapshot, TwydoError>;
pub enum TwydoError { Connect(String), Rpc { code: i64, message: String }, Protocol(&'static str), Incoherent }
// client.rs
pub async fn fetch_snapshot(url: &str, key: &str, timeout: Duration) -> Result<TwydoSnapshot, TwydoError>;
pub async fn pair(http: &reqwest::Client, url: &str, code: &str) -> Result<String, TwydoError>;
```

- `assemble` rules:
  - All three replies must have equal `(epoch, revision, today)`, else
    `Err(TwydoError::Incoherent)`.
  - Keep only rows with `depth == 0`.
  - `days[0..3]` come from the `next_3_days` sections whose `group` is `today`, `tomorrow`
    or `day_after_tomorrow`.
  - `overdue` comes from the `today` view's `overdue` section.
  - `completed_today` comes from the `done` view's `completed` section whose
    `date == today`.
  - De-duplicate by `uid` with precedence **completed > overdue > day section**. Drop the
    lower-precedence copy and keep the order within each list.
- `fetch_snapshot`:
  - Build the URL by turning `url` into `ws(s)://…/ws`; `http` becomes `ws` and `https`
    becomes `wss`. For `wss`, add the tokio-tungstenite `rustls-tls-webpki-roots` feature.
  - Add the header `Authorization: Bearer <key>` and connect.
  - Send three JSON-RPC 2.0 text frames with ids 1–3:
    `{"jsonrpc":"2.0","id":N,"method":"views.get","params":{"view":"next_3_days"|"today"|"done"}}`.
  - Read until all three ids have answered. Ignore frames without an `id` (notifications)
    and answer ping frames.
  - Close, then `assemble`.
  - On `Incoherent`, retry the whole fetch **once**. The whole call is bounded by `timeout`.
  - Never log the key or task titles.
- `pair`: `POST {url}/pair` with `{"code": code}`. On 200, return `body["key"]`; on 401,
  return `Rpc{code:401, message:"invalid or expired pairing code"}`.

- [ ] **Step 1: Write the failing `assemble` tests in `twydo/mod.rs`.** Build the
  `ViewsGetResult`s with a small helper:
  - `assemble_maps_sections_to_days`
  - `assemble_skips_child_rows`: a `depth 1` row is gone
  - `completed_today_only`: a `completed` section dated yesterday is ignored
  - `dedupe_prefers_overdue_over_day`: the same uid in `next_3_days.today` and
    `today.overdue` appears only in `overdue`
  - `dedupe_prefers_completed`
  - `incoherent_revision_is_rejected`, `incoherent_today_is_rejected`
  - `sync_attention_carries_headline`
- [ ] **Step 2: Write the failing client tests in `twydo/client.rs`.** Use a fake server on
  `127.0.0.1:0` with `tokio_tungstenite::accept_hdr_async`, which records the request
  headers and answers each `views.get` from canned JSON:
  - `sends_bearer_and_three_views`
  - `retries_once_on_incoherent_then_succeeds`: the first connection answers with
    mismatched revisions, the second with coherent ones
  - `incoherent_twice_is_an_error`
  - `rpc_error_is_reported`: the server answers request id 1 with the gateway's real
    refusal shape,
    `{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"not allowed for this device","data":{"kind":"invalid"}}}`.
    Assert `Err(TwydoError::Rpc { code: -32000, .. })`, not a timeout.
  - `times_out`: the server never answers; `fetch_snapshot(.., 200ms)` returns `Err`
  - `pair_returns_key`, `pair_bad_code_is_401`: use wiremock
- [ ] **Step 3: Run `cargo test -p tablica-homelab twydo` and confirm they FAIL.**
- [ ] **Step 4: Implement `assemble`, `fetch_snapshot` and `pair`.**
- [ ] **Step 5: Run `cargo test -p tablica-homelab twydo` and `mise run lint`. Expected: PASS.**
- [ ] **Step 6: Commit:** `feat: read Twydo views through the gateway's display role`

---

### Task 5: Left column view model (tasks)

**Files:**
- Create (and declare in `lib.rs`): `crates/homelab/src/tasks_view.rs`, `crates/homelab/src/test_support.rs`
  (behind `#[cfg(any(test, feature = "test-support"))]`, with the feature declared in
  `Cargo.toml` as family does)
- Modify: `crates/homelab/src/text.rs`

**Interfaces:**
- Consumes: `TwydoSnapshot`, `TaskRow`, `TaskKind` (Task 4); `tablica_core::cache::Stamped`.
- Produces:

```rust
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct TaskColumn {
    pub date: String,                 // "Niedziela, 29 listopada" — the render date, always
    pub note: Option<String>,         // "Zadania: stan na 13:45" / "Zadania: stan na 28.11 23:40" / "Zadania: brak danych"
    pub overdue: Option<Section>,     // None when empty or snapshot from an earlier day
    pub days: Vec<Section>,           // always 3 unless cold start (then empty)
}
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Section { pub title: String, pub count: Option<String>, pub rows: Vec<Row>, pub more: Option<String>, pub empty: bool }
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Row { pub title: String, pub right: Option<String>, pub done: bool, pub square: bool }
pub const TWYDO_EVERY: Duration = 5 min; pub const TWYDO_STALE_AFTER: chrono::Duration = 10 min;
pub fn build_tasks(snapshot: Option<&Stamped<TwydoSnapshot>>, now: DateTime<Tz>) -> TaskColumn;
pub fn parse_due(due: &str) -> Due;   // pub(crate)
pub enum Due { DayOffset { days: i64, time: Option<NaiveTime> }, Other { time: Option<NaiveTime> } }
// days is a signed offset from today: Today 0, Yesterday −1, Tomorrow +1, "N days ago" −N
pub(crate) fn column_px(col: &TaskColumn) -> u32;   // the same costs the overflow uses
```

- **Text, in `text.rs`:**
  - `date_header(d)`: "Niedziela, 29 listopada" (weekday and month-genitive arrays as
    family's `pl.rs`).
  - Headers `"Zaległe"`, `"Dziś"`, `"Jutro"`.
  - `weekday_long(d)`: "Wtorek".
  - `abs_header(d)`: "nd. 29.11", using weekday abbreviations `pn. wt. śr. cz. pt. sb. nd.`
  - `more(n)`: "+N więcej".
  - `EMPTY_DAY`: "—".
  - `tasks_stale(at, today)`: "Zadania: stan na HH:MM", or "Zadania: stan na dd.mm HH:MM"
    when `at` is from an earlier day.
  - `TASKS_NO_DATA`: "Zadania: brak danych".
  - Overdue labels: `"wczoraj"`; `weekday_short2(d)` gives `pn wt śr cz pt sb nd`;
    `dd_mm(d)` gives "24.11".
  - Hours print as `HH:MM` with a leading zero (`09:00`), as in the mockup and spec.
- **`parse_due` grammar** (from `twydo_core::format::relative_date`), with an optional
  trailing ` HH:MM`:
  - `Today` → 0, `Yesterday` → −1, `Tomorrow` → +1, `N days ago` → −N (signed; use
    checked arithmetic, and treat overflow as `Other`).
  - Anything else (weekday, `6 Nov`, `6 Nov 2027`) → `Other`.
  - A trailing ` HH:MM` is parsed only when the prefix is one of these forms or a known
    `Other` form. An unrecognized prefix, even one followed by a valid time, yields
    `Other { time: None }`, so the row renders with no time and never panics.
- **Rules:**
  - **Days:** `days[i]` gets its title from `["Dziś", "Jutro", weekday_long(today+2)]`.
    Rows are open rows, then for `i == 0` the `completed_today` rows with `done: true`.
    `right` is the trailing time (`18:00`) when present. `square` is set for
    Checklist/Project.
  - **Count:** set only on Dziś and only when the section has rows: `"done/total"`, e.g. `"1/3"`.
  - **Empty:** a day with no rows has `empty: true`. The template shows `—`.
  - **Overdue:** with `age = -days` (computed once), `right` follows the age. 0 gives the
    time, or `"dziś"` when there is no time. 1 gives `"wczoraj"`. 2–6 give
    `weekday_short2`. 7 or more give `dd_mm`. Both are computed from
    `snapshot.today − age`. `Other` gives no label.
  - **Overflow:** the budget is `COLUMN_PX = 404`; costs are `HEADER_PX = 32` for a section
    header, `ROW_PX = 32` per row, `MORE_PX = 24` for a more line and `NOTE_PX = 20` for a
    note. First cap Zaległe at 3 rows plus a more line. Then, while the total is over budget,
    take the day with the most visible rows (ties go to the later day) that still has more
    than 1 row. Hide its last visible row: completed rows go before open ones, then the
    last in order. Add a more line the first time. If it still does not fit, apply these
    fallbacks in order, re-checking after each:
    1. Shrink Zaległe to 1 row plus its more line.
    2. Shrink days to 0 visible rows, longest first, so the header is followed only by
       `+N więcej`.
    3. Drop Zaległe entirely (its header too) and add `"+N zaległe"` to the note.

    Day headers are never dropped. Worst case: 3 headers + 3 more lines + a note =
    188 px ≤ 404. The template uses these exact heights, with fixed-height `.t`, `.dh`,
    `.more` and `.stale` rules matching the constants.
  - **Stale:** if `now − fetched_at > TWYDO_STALE_AFTER`, set `note = tasks_stale(...)`.
  - **Earlier day:** if `snapshot.today < now.date_naive()`, then:
    - day titles become `abs_header(snapshot.today + i)`;
    - drop days before the render date;
    - set `overdue = None`;
    - make the note dated;
    - set no counts.
  - **Cold start:** with no snapshot, `note = TASKS_NO_DATA` and `days` and `overdue` are empty.

- [ ] **Step 1: Write the failing tests in `tasks_view.rs`.** Use `test_support::sample_twydo(now)`,
  the mockup's tasks (Wysłać umowę overdue since Friday, and so on):
  - `parse_due_forms`: each of `Today`, `Yesterday`, `Tomorrow`, `3 days ago`, `Mon`,
    `6 Nov`, `6 Nov 2027` **with and without** ` 09:30`, plus `garbage` and `Someday 10:00`
    (→ `Other { time: None }`)
  - `unknown_due_text_renders_without_time`
  - `sections_and_titles`: titles `["Dziś","Jutro","Wtorek"]` on Sunday 2026-11-29
  - `dzis_count_includes_completed`: `"1/3"`
  - `completed_rows_follow_open_rows_and_are_done`
  - `overdue_labels`: 0 days with 09:00 gives `"09:00"`, 1 gives `"wczoraj"`, 2 on Sunday
    gives `"pt"`, 8 gives `"21.11"`
  - `overdue_capped_at_three`: 5 overdue gives 3 rows and `more == "+2 więcej"`
  - `empty_day_keeps_header`
  - `overflow_cuts_longest_day_first`: Dziś with 9 rows and the others with 2 → Dziś
    shows `+N więcej`, the others are untouched, and each day keeps at least 1 row
  - `stale_note_after_ten_minutes`
  - `heavy_load_fits_the_column`: 6 overdue, 12 rows per day, a stale note, and long
    titles → `column_px(&col) <= 404`, all three day headers present, every hidden count
    reported
  - `extreme_load_drops_overdue_into_note`: a case where fallback 3 triggers
  - `outage_through_midnight_uses_absolute_headers`: the snapshot's today is 2026-11-29,
    rendered 2026-11-30 07:00 → titles `["pn. 30.11","wt. 01.12"]`, no overdue,
    note `"Zadania: stan na 29.11 23:40"`
  - `cold_start_shows_no_data`
- [ ] **Step 2: Run `cargo test -p tablica-homelab tasks_view` and confirm they FAIL.**
- [ ] **Step 3: Implement the text helpers and `build_tasks`.**
- [ ] **Step 4: Run the tests and lint. Expected: PASS.**
- [ ] **Step 5: Commit:** `feat: build the homelab task column`

---

### Task 6: UniFi health snapshot

**Files:**
- Create: `crates/homelab/src/unifi.rs`
- Modify: `crates/homelab/Cargo.toml` (`unifictl` git dep at tag `v0.4.4`, `jiff = "0.2"`), `crates/homelab/src/lib.rs` (`pub mod unifi;`)

**Interfaces:**
- Consumes: `UnifiConfig` (Task 3).
- Produces (cached, serde):

```rust
pub enum Level { Ok, Warn, Error, Unknown }          // from unifictl Verdict: ok|info|idle→Ok, warn→Warn, error→Error, unknown→Unknown
pub struct WanState { pub name: String, pub level: Level, pub idle: bool, pub connected: bool,
                      pub down_since: Option<DateTime<Utc>>, pub latency_ms: Option<i64>,
                      pub availability: Option<f64>, pub availability_period_s: Option<i64>,
                      pub outages_24h: usize }
pub struct UnifiSnapshot {
    pub wans: Vec<WanState>,                          // controller order
    pub devices: (Level, Vec<String>),               // offline + transitioning names ("AP-Salon (upgrading)")
    pub wifi: (Level, Option<usize>, Vec<String>),   // level, clients, poor client names
    pub wired: (Level, Option<usize>),
    pub alarms: Option<usize>,                        // None = could not be read (shown "?")
    pub updates: Option<usize>,                       // device firmware updates only (console OS update excluded, per spec); None if the area is unknown
}
pub fn map_status(status: &unifictl::model::SiteStatus, fetched_at: DateTime<Utc>) -> UnifiSnapshot;
pub async fn fetch(cfg: &UnifiConfig, timeout: Duration) -> Result<UnifiSnapshot, String>;
```

  Replace the tuple fields with small named structs if clearer (`DevicesState`,
  `WifiState`, `WiredState`). Keep the names in later tasks consistent with that choice.
- `map_status`:
  - `down_since = fetched_at − downtime` seconds.
  - `idle` is `verdict == Idle`.
  - `connected` is `wan.status == WanStatus::Connected`.
  - An area missing from `rows` maps to `Level::Unknown`, with `None`/empty data.
- `fetch`:
  - Inside **one** `tokio::task::spawn_blocking` closure, build
    `UnifiClient::with_base_url(format!("https://{host}"), auth, site, insecure_tls)?.with_timeout(timeout)`, wrap
    it in `Service::new(Box::new(client), 0)`, and call
    `status(now_ms, &jiff::tz::TimeZone::system())`.
  - Map the result inside the closure as well.
  - The `Err` text is the error's `Display`, never a credential.
  - Do not wrap the call in `tokio::time::timeout`. The client's per-request timeout bounds it.
  - `UnifiAuth::ApiKey(k)` becomes `Auth::ApiKey(Secret::Literal(k))`; `Session` likewise.

- [ ] **Step 1: Write the failing tests.** Build `SiteStatus` values by hand; all model
  fields are `pub`:
  - `maps_calm_site`: the live example from the spec (Internet 1 connected at 13 ms,
    Internet 2 idle, 7/7 devices, 14 + 7 clients, 3 alarms, no updates)
  - `disconnected_wan_has_down_since`
  - `idle_wan_is_flagged_idle`
  - `offline_devices_are_named`
  - `single_unknown_area_is_question_mark`: wifi `unknown` → `Level::Unknown` and
    clients `None`; the other areas are unaffected
  - `console_update_is_not_counted`: one device firmware update plus a console OS update
    → `updates == Some(1)`
  - `availability_period_is_kept`: `availability_period: Some(3600)` → `Some(3600)`
- [ ] **Step 2: Run `cargo test -p tablica-homelab unifi` and confirm they FAIL.**
- [ ] **Step 3: Implement `map_status` and `fetch`.** `fetch` gets no unit test (network).
  Its error path is covered in Task 9 through a poll against an unreachable host
  (`127.0.0.1:1`) with a short timeout.
- [ ] **Step 4: Run the tests, `cargo build` and lint. Expected: PASS.** The git dependency
  resolves, and `Cargo.lock` is updated and committed.
- [ ] **Step 5: Commit:** `feat: read UniFi health through the unifictl library`

---

### Task 7: Synology health snapshot

**Files:**
- Create: `crates/homelab/src/synology.rs`
- Modify: `crates/homelab/Cargo.toml` (`synoctl` git dep at tag `v0.3.0`), `crates/homelab/src/lib.rs` (`pub mod synology;`)

**Interfaces:**
- Consumes: `SynologyConfig` (Task 3), `Level` (Task 6).
- Produces (cached, serde):

```rust
pub struct AreaState { pub level: Level, pub problems: Vec<String> }      // problems: synoctl strings, English
pub struct SynologySnapshot {
    pub system: Option<AreaState>, pub volumes: Option<AreaState>, pub disks: Option<AreaState>,
    pub containers: Option<AreaState>, pub backups: Option<AreaState>,   // None = package not installed (row absent)
    pub containers_running: Option<(usize, usize)>,   // from list_containers; None if it failed
    pub stopped_containers: Vec<String>,              // names of non-running containers
    pub volume_used_pct: Option<f64>,                 // fullest volume; None if list_volumes failed or no sizes
    pub status_at: DateTime<Utc>,                     // taken right after status() returned; this is the cache's fetched_at
}
pub fn map_status(status: &synoctl::model::NasStatus, containers: Option<&ContainerList>, volumes: Option<&VolumeList>) -> Result<SynologySnapshot, String>;
pub async fn fetch(cfg: &SynologyConfig, timeout: Duration) -> Result<SynologySnapshot, String>;
```

- `map_status`:
  - Levels map from synoctl's `Verdict`: `ok` and `info` → `Ok`, `warn` → `Warn`,
    `error` → `Error`, `unknown` → `Unknown`.
  - The `Updates` row is ignored.
  - Return `Err("no data from the NAS")` when every present in-scope area (system, volumes,
    disks, containers, backups) is `Unknown`. That is the "brak danych" case and makes the
    poll a failure.
- `fetch`:
  - Inside one `spawn_blocking`, build
    `DsmClient::with_base_url(format!("https://{host}"), host, username, Password::Literal(password), auth_version, insecure_tls)?.with_timeout(timeout)`
    and `Service::new(Box::new(client), jiff::tz::TimeZone::system())`. Use the default
    `NoReleases`, with no `with_updates`.
  - Call `status(Timestamp::now())` and record `status_at = Utc::now()` immediately. Then
    call `list_containers(&ContainerFilter::default()).ok()` and
    `list_volumes(&VolumeFilter::default()).ok()`, then `map_status`.
  - Task 9's poller stores the snapshot with `fetched_at = snapshot.status_at`, so the list
    reads never set freshness. No `tokio::time::timeout`: the client's per-request timeout
    bounds every call.
  - `stopped_containers` from the list feeds only the calm/chip numbers. The containers
    **card** uses the status row's `problems` (Task 8).

- [ ] **Step 1: Write the failing tests:**
  - `maps_calm_nas`: the live example; backups verdict `info` with the
    `"checking: Backup to SNAIL"` problem maps to `Level::Ok`
  - `backup_checking_is_not_a_problem`: pins `info → Ok`
  - `missing_package_area_is_none`
  - `stopped_containers_named`
  - `list_failure_gives_none_numbers`
  - `all_unknown_is_a_failed_poll`
  - `fullest_volume_wins`
  - `checking_backup_through_real_status`: pins the upstream behaviour the spec asks to
    catch.
    - Add the dev-dependency `synoctl = { git, tag = "v0.3.0", features = ["fixtures"] }`.
    - Copy synoctl v0.3.0's fixture directory (the layout `FixtureApi::load` reads) into
      `crates/homelab/tests/fixtures/synology/`, with one backup task whose status is
      `checking` and whose last result is `success`.
    - Run `Service::new(Box::new(FixtureApi::load(dir)?), tz).status(ts)` and pass the
      result through `map_status`. Assert that `backups.level == Level::Ok`.
- [ ] **Step 2: Run `cargo test -p tablica-homelab synology` and confirm they FAIL.**
- [ ] **Step 3: Implement it.**
- [ ] **Step 4: Run the tests, the build and lint. Expected: PASS. Commit `Cargo.lock`.**
- [ ] **Step 5: Commit:** `feat: read Synology health through the synoctl library`

---

### Task 8: Right column and whole-screen view model

**Files:**
- Create (and declare in `lib.rs`): `crates/homelab/src/health_view.rs`, `crates/homelab/src/view.rs`
- Modify: `crates/homelab/src/text.rs`, `crates/homelab/src/test_support.rs`

**Interfaces:**
- Consumes:
  - `Stamped<UnifiSnapshot>` (Task 6), `Stamped<SynologySnapshot>` (Task 7),
    `Stamped<tablica_weather::Weather>` (Task 1).
  - Each source's `CacheStatus` (`failing`).
  - `TwydoSnapshot::sync_attention` and `TaskColumn` (Tasks 4 and 5).
- Produces:

```rust
pub struct HealthInputs<'a> {
    pub now: DateTime<Tz>,
    pub weather: Option<&'a Stamped<Weather>>,
    pub unifi: Option<SourceInput<'a, UnifiSnapshot>>,      // None = not configured
    pub synology: Option<SourceInput<'a, SynologySnapshot>>,
    pub twydo_sync: Option<&'a str>,                          // Some(headline) when attention
}
pub struct SourceInput<'a, T> { pub data: Option<&'a Stamped<T>>, pub failing: bool }
#[derive(Serialize)] pub struct RightColumn {
    pub calm: bool,
    pub weather: Option<WeatherBlock>,      // None: no weather or only from an earlier day
    pub rows: Vec<StatusRow>,               // calm state only
    pub cards: Vec<Card>,                   // problem state only, ≤ 3
    pub more_cards: Option<String>,         // "+N"
    pub chips: Vec<String>,                 // problem state only: "Internet 13 ms", "Sieć", "NAS", "Dysk 73%"
    pub counts: Option<String>,             // "↑ 1 · ⚑ 3", parts hidden at 0
}
#[derive(Serialize)] pub struct WeatherBlock { pub icon: &'static str, pub temp: String, pub condition: String,
    pub high_low: String /* "↑6° ↓1°" */, pub precip: Option<String> /* "deszcz od 15:00" */,
    pub forecast: Vec<ForecastDay> /* the 3 days after today that the forecast covers */, pub note: Option<String> }
#[derive(Serialize)] pub struct ForecastDay { pub label: String /* "pn" */, pub high_low: String /* "5° / 2°" */, pub word: String /* "deszcz" */ }
#[derive(Serialize)] pub struct StatusRow { pub label: String, pub value: String, pub quiet: bool, pub bar_pct: Option<u8> }
#[derive(Serialize)] pub struct Card { pub headline: String, pub detail: Option<String>, pub grey: bool }
pub fn build_right(inputs: &HealthInputs) -> RightColumn;
// view.rs
#[derive(Serialize)] pub struct HomelabView { pub placeholder: Option<String>, pub tasks: Option<TaskColumn>, pub right: Option<RightColumn> }
```

- **Weather:**
  - The current block is drawn only if `fetched_at` (in tz) is on the render date.
  - The note `stan na HH:MM` appears when it is older than `WEATHER_STALE_AFTER = 60 min`
    (two 30-minute polls).
  - Forecast days are `today+1..=today+3` that `Weather::day` covers.
  - `precip` = `first_precip(today, now.hour(), PRECIP_THRESHOLD)`, shown as
    `"deszcz od 15:00"` or `"śnieg od 15:00"`.
  - Icons use family's names (`clear`, `partly-cloudy`, …).
  - Forecast words: `Clear → "słońce"`, `PartlyCloudy → "przejaśn."`, `Cloudy → "chmury"`,
    `Fog → "mgła"`, `Rain → "deszcz"`, `Snow → "śnieg"`, `Storm → "burza"`.
- **Source "no data":** the latest poll failed (`failing`), as the spec says. Cache age is
  used only for the freshness text. The result is a grey card, `"UniFi: brak danych"` or `"NAS: brak danych"`, with detail
  `stan na HH:MM` (dated `dd.mm HH:MM` when from an earlier day, `None` on a cold start).
  That source then contributes no rows, chips, counts or other cards.
- **Black/normal cards:** use `text.rs` for every headline.
  - **WAN** (one card per WAN with `Warn|Error`, not `idle`):
    - Disconnected: `"{name} nie działa"`, detail `"od HH:MM"` plus `" · działa {other}"`
      when another WAN is connected.
    - Connected: `"{name}: słabe łącze"`, detail the parts present among `"{n} ms"`,
      `"{a:.0}%"` followed by `" w 24h"` only when `availability_period_s == Some(86400)`,
      and `"{k} {przerwy(k)} w 24h"` (1 przerwa, 2–4 przerwy, 5+ przerw), joined with
      `" · "`. The card exists because of the upstream verdict; tablica adds no thresholds.
  - **devices** Warn/Error: `text::devices_offline(n)` (`1 urządzenie offline`,
    `2 urządzenia offline`, `5 urządzeń offline`), detail names joined with `", "`.
  - **wifi:** `"Wi-Fi: problemy"`, detail the poor-client names (at most 3).
  - **wired:** `"Sieć przewodowa: problemy"`, no detail.
  - **NAS system:** `"NAS: ostrzeżenie"`.
  - **volumes:** `"Wolumin: problem"`.
  - **disks:** `"Dyski: problem"`.
  - **backups:** `"Kopia zapasowa: problem"`.
  - **containers:** the evidence comes from the **status row**, not the later list. The
    headline is `text::containers_stopped(n)` with `n = problems.len()` when the row has
    problems, else `"Kontenery: problem"`. Forms: `1 kontener stoi`, `2 kontenery stoją`,
    `5 kontenerów stoi`. The detail is `problems.join(", ")`.
  - For every synoctl card, the detail is `problems.join("; ")` (containers: `", "`).
  - **Twydo sync:** `"Twydo: synchronizacja"`, detail the headline.
- **Truncation:** a detail is cut to 40 characters with `…`.
- **Calm rows**, in order:
  - Internet: the first connected WAN's latency `"13 ms"`, or `"✓"` with none.
  - Sieć: `text::clients(n)`, giving `"1 klient"` or `"21 klientów"`, or `"?"`.
  - NAS: `"21/21"`, `"?"` when the list failed, `"✓"` when Container Manager is absent.
  - Dysk: `"73%"` with `bar_pct`, or `"?"`.
  - Aktualizacje (quiet): hidden at 0.
  - Alarmy (quiet): hidden at 0.
  - A row with **any** `Unknown` constituent area gets the value `"?"`. For example, NAS is
    `"?"` when system or disks is unknown, even if the container count is known.
  - An unknown alarm count (`None`) shows Alarmy `"?"`, which is distinct from 0 (hidden).
    No WAN rows at all shows Internet `"?"`. A connected WAN without latency shows `"✓"`.
  - Rows of an unconfigured source are absent.
- **Chips** (problem state):
  - `"Internet {latency}"`: every WAN that is not idle is Ok, and none is Unknown.
  - `"Sieć"`: devices, wifi and wired all Ok.
  - `"NAS"`: system, disks, containers and backups all Ok or absent.
  - `"Dysk {pct}"`: volumes Ok.
  - An area with a card removes its chip.
  - An area that is Unknown (and has no card) replaces its chip with a `"? {label}"` chip
    (`"? NAS"`), so the omission is explained in problem mode too.
- **`calm = cards.is_empty()`.** In calm state `cards` and `chips` are empty; otherwise
  `rows` is empty.

- [ ] **Step 1: Write the failing tests in `health_view.rs`.** Use
  `test_support::{calm_unifi, calm_synology, sample_weather}`:
  - `calm_matches_mockup_state_1`: rows
    `[("Internet","13 ms"),("Sieć","21 klientów"),("NAS","21/21"),("Dysk","73%"),("Alarmy","3")]`,
    with Aktualizacje hidden at 0 updates
  - `wan_down_and_containers_stopped_matches_mockup_state_2`: cards
    `["Internet 1 nie działa","2 kontenery stoją"]`, details
    `["od 14:20 · działa Internet 2","immich_server, grafana"]`, chips
    `["Sieć","Dysk 73%"]`
  - `idle_wan_never_carded`
  - `connected_slow_wan_card`
  - `alarms_and_updates_never_carded`: alarms 40 and updates 3 give no cards, and
    `counts == "↑ 3 · ⚑ 40"` (problem state forced by another card)
  - `backup_info_not_carded`
  - `no_data_is_grey_and_hides_source`: matches mockup state 3; the NAS card is grey,
    `"NAS: brak danych"` / `"stan na 13:45"`, and the chips are `["Internet 13 ms","Sieć"]`
  - `failed_latest_poll_is_no_data_immediately`: data fetched 2 minutes ago plus `failing`
    → grey card with `"stan na …"`
  - `partial_unknown_shows_question_mark`: calm NAS with disks unknown → NAS row `"?"`.
    In problem mode the chip is `"? NAS"`.
  - `unknown_alarm_count_is_question_mark`
  - `containers_card_uses_status_problems`: the status row has 2 problems while the list
    says all running → card `"2 kontenery stoją"` with the problems as detail, and the
    calm number from the list
  - `short_availability_window_has_no_24h_label`: `availability_period_s = 3600` → detail
    has no `"w 24h"` after the percentage
  - `cards_capped_at_three_with_more`: 5 problems give 3 cards and `"+2"`, error before warn
    before grey
  - `twydo_sync_card`
  - `weather_from_yesterday_is_not_drawn`
  - `forecast_covers_three_days_after_today`
  - `stale_weather_note`
  - `plurals`: `devices_offline(1|2|5)`, `containers_stopped(1|2|5)`, `przerwy(1|3|5)`,
    `clients(1|21)`
- [ ] **Step 2: Run `cargo test -p tablica-homelab health_view` and confirm they FAIL.**
- [ ] **Step 3: Implement `text.rs` additions, `build_right`, and `view::build(...)`.**
  `view::build(now, cfg: Option<&HomelabConfig>, caches…) -> HomelabView` returns
  `placeholder: Some("Homelab: wkrótce")` and nothing else when `cfg` is `None`.
- [ ] **Step 4: Run the tests and lint. Expected: PASS.**
- [ ] **Step 5: Commit:** `feat: build the homelab health column`

---

### Task 9: Dashboard wiring, pollers, template and render tests

**Files:**
- Create: `crates/homelab/src/dashboard.rs`, `crates/homelab/src/render_tests.rs`,
  `crates/homelab/templates/icons/{clear,partly-cloudy,cloudy,fog,rain,snow,storm}.svg`
  (byte-identical copies of family's), `crates/homelab/templates/icons/{warn,clock}.svg`
- Modify: `crates/homelab/src/lib.rs`, `crates/homelab/templates/homelab.html`,
  `crates/homelab/Cargo.toml` (`rand`; dev: `png`),
  `crates/tablica/src/render_tests.rs`, `crates/tablica/Cargo.toml` (dev: homelab
  `test-support`)

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `pub struct HomelabDashboard { cfg: Option<HomelabConfig>, tz: Tz, caches: Arc<HomelabCaches>, http: reqwest::Client, weather_base: String }`
  - `pub struct HomelabCaches { twydo, unifi, synology, weather: SourceCache<_> }`, all
    `SourceCache::memory()`.
  - `HomelabDashboard::placeholder(tz)`, plus `HomelabDashboard::seeded(...)` under
    test-support.
  - `pub fn seeded_homelab(state: SampleState) -> Arc<dyn Dashboard>`, where `SampleState`
    is `Calm | Problems | NoData | MidnightOutage`, for the tablica crate's tests.
- **Pollers:** use `run_poller` with an `IntervalPolicy` per configured source:
  - twydo, unifi and synology every 5 min;
  - weather every 30 min with `forecast_days = 4`;
  - spread 0.2.
  - Metrics ids are `twydo`, `unifi`, `synology` and `weather`, via
    `recorder.source("homelab", id)`.
  - On `Ok`, `cache.put(snapshot, now)`. Synology uses `snapshot.status_at` instead of
    `now`. On `Err`, `cache.record_error(msg, now)` and `Outcome::Failed`.
  - Request timeouts: 20 s for Twydo, 60 s for UniFi and Synology.
- **`view()`** calls `view::build`. **`health()`** returns `source_health` per configured
  source. **`diagnostics()`** returns a "Sources" section with a `source_row` each.
  **`sources()`** returns a `SourceState` each, with max age 10 min (weather: 60 min).
- **Template** `homelab.html`: port the mockup's `.scr` CSS and markup (the "everything
  works" and "something is wrong" frames) and drive it from `HomelabView`:
  - Placeholder when `placeholder` is set.
  - Left column from `tasks`, with `.dh.od` for overdue, `.t.x` for done rows and `.b.cl`
    for square boxes.
  - Right column: when `right.calm`, the `.wx` block plus rows; otherwise `.wxs` plus
    cards (`.prob`/`.prob.grey`) plus the chips line.
  - Icons via `{% include "icons/" ~ name ~ ".svg" %}`.

- [ ] **Step 1: Write the failing dashboard tests in `dashboard.rs`:**
  - `unconfigured_shows_placeholder`: replaces the old placeholder test
  - `view_uses_caches`: seeded caches → `view().context.tasks.days[0].title == "Dziś"`
  - `failed_poll_records_error_and_keeps_data`: run the unifi job once against
    `127.0.0.1:1` with a 1 s timeout; the cache keeps its seed and `status().failing`
  - `sources_and_diagnostics_list_configured_sources_only`
  - `incoherent_twydo_keeps_previous_snapshot`: seed the Twydo cache, then run the Twydo job
    once against Task 4's fake server answering incoherently on both attempts. The cache
    keeps its seed and `status().failing` is true.
- [ ] **Step 2: Write the failing render tests in `render_tests.rs`:**
  - `each_sample_state_renders_800x480_2bit`: one test per `SampleState`
  - `worst_case_fits`: long titles and 12 tasks a day still render under `MAX_PNG_BYTES`
  - `embedded_and_dir_templates_match`
  - `write_previews`: writes `target/preview/homelab-{calm,problems,nodata,midnight}-2bit.png`
- [ ] **Step 3: Run `cargo test -p tablica-homelab` and confirm they FAIL.**
- [ ] **Step 4: Implement the dashboard, pollers and template.** Update
  `crates/tablica/src/render_tests.rs`:
  - The served/active dashboards use `seeded_homelab(SampleState::Calm)` wherever they
    built `HomelabDashboard` directly.
  - `dir_templates_reload_after_edit` keeps rendering the **placeholder** view
    (`HomelabDashboard::placeholder(tz)`), so its `font-size: 48px` edit still changes the
    PNG. The placeholder branch of `homelab.html` keeps that rule.
  - Keep `flat_templates()` working: the shared weather icon names are byte-identical.
- [ ] **Step 5: Run `mise run test` and `mise run lint`. Expected: PASS.** Open the four
  previews and compare them with the mockup frames by eye. Note any visual gaps in the task
  report rather than silently tuning.
- [ ] **Step 6: Commit:** `feat: render the homelab dashboard`

---

### Task 10: `tablica twydo-pair`

**Files:**
- Modify: `crates/tablica/src/main.rs`, `crates/tablica/Cargo.toml` (dev: `wiremock`).
  The binary calls `tablica_homelab::twydo_pair` (re-exported in Task 4) with a
  `reqwest::Client` that homelab builds. Expose
  `pub async fn twydo_pair_url(url: &str, code: &str) -> anyhow::Result<String>` in
  homelab, so tablica does not need `reqwest` directly.

**Interfaces:**
- Consumes: `tablica_homelab::twydo_pair_url` (defined in this task on top of Task 4's `pair`).
- Produces: `tablica twydo-pair --url <URL> --code <CODE>`. It prints only the key to
  stdout and exits with 0. On error it prints to stderr and exits with 1. It needs no
  config file.

- [ ] **Step 1: Write the failing test.** Add a `capture_tests.rs`-style test, or a unit
  test on an extracted `async fn run_pair(url, code, out: &mut impl Write)`: a wiremock
  `/pair` answering `{"device":"tablica","key":"k123"}` → output `"k123\n"`.
- [ ] **Step 2: Run it and confirm it FAILs.**
- [ ] **Step 3: Implement the subcommand.**
- [ ] **Step 4: Run `mise run test` and lint. Expected: PASS.**
- [ ] **Step 5: Commit:** `feat: add twydo-pair to pair tablica with the Twydo gateway`

---

### Task 11: Documentation

**Files:**
- Modify: `README.md`: replace "Planned → Homelab dashboard" with a "Homelab dashboard"
  feature section:
  - what it shows;
  - the problem rules in one short list;
  - Twydo pairing (the spec's three steps, with `sudo docker compose …`);
  - the DSM account note (a dedicated user, likely admin, no 2FA; check it with
    `synoctl status`);
  - the shared Docker network requirement.
  Add the new preview images to `docs/images/` if the family's README images are generated
  the same way (`cargo test write_previews`).
- Modify: `config.sample.toml`: the `[homelab.*]` sections from the spec, commented.

- [ ] **Step 1: Write the docs.** Make sure `config.sample.toml` still loads: the existing
  test that parses the sample must pass with the new sections present and their secrets
  absent. If it reads secrets, keep the sections commented out.
- [ ] **Step 2: Run `mise run test`. Expected: PASS.**
- [ ] **Step 3: Commit:** `docs: describe the homelab dashboard`

---

## Out of scope (follow-ups, not in this plan)

- Homelab repo (`~/Projects/homelab/homelab`) changes:
  - the shared `twydo-gateway` network (twydo stack, pinned `172.30.1.0/24`);
  - tablica joining it as external;
  - secrets, and the services table / ARCHITECTURE.md entries.
- Restricting `/preview` (issue #24).

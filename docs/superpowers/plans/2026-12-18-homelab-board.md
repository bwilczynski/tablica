# Homelab Status Board Implementation Plan

> Superseded: the board this plan built was replaced by the calm board
> (`specs/2026-12-22-homelab-calm-board-design.md`).

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the homelab right pane (forecast + calm rows / problem cards) with one English status board: three network tiles and NAS rows, problems shown in place.

**Architecture:** synoctl's `status` gains typed per-area data (Task 1, its own repo). tablica maps the extra UniFi and synoctl fields into its in-memory snapshots, a new `board_view.rs` builds the board view model, and one atomic switch-over task replaces `health_view.rs`, the forecast and the old template part. Height fitting follows the task column's pattern: constants mirrored in CSS, a computed budget, pixel-band render tests.

**Tech Stack:** Rust workspace (`mise run lint`, `mise run test`), MiniJinja templates rendered by Takumi, serde, unifictl v0.5.0, synoctl (new release), Inter via `measure.rs`.

**Spec:** `docs/superpowers/specs/2026-12-18-homelab-board-design.md` (mockup: `2026-12-18-homelab-board-mockup.html`).

## Global Constraints

- Right pane text is English; header and task column stay Polish.
- Colours: only `#000 #555 #aaa #fff`. Tiles `1px solid #555`, radius 8; warn `2px dashed #000`; error black fill; no-data `#555` fill, white text.
- Rows 18px, 33px high; second line 14px/600; tile big line 22px/800; tile small lines 13px.
- Column height budget: `COLUMN_PX` = 480 − `HEADER_PX` − 24 (387); reuse the constant from `tasks_view.rs` (move it to `pub(crate)`).
- Decimal separator `.` in the English pane (`99.98%`).
- tablica makes no UniFi or DSM request beyond `unifictl status` and `synoctl status` (synoctl's own label-source discovery is cached via `with_cache_dir`). Release lookups go to GitHub/Codeberg, cached.
- Never parse synoctl `summary` strings. `problems` lines may be shown verbatim as second lines.
- Board looks follow the library verdicts (see Task 4 table). One kept exception: routine backup `checking` (Info) is shown as Ok, as today (`quiet_info`).
- Homelab snapshots live in memory only (`SourceCache::memory()`); no on-disk cache migration is needed.
- `mise run lint && mise run test` pass at every commit (both repos). No `allow(dead_code)` left behind after Task 5.
- No agent attribution in commits.

## Review Focus

1. More than one WAN, all WANs idle, or none reported. Tests in Task 4.
2. A package not installed (area row absent) vs. NAS cold start vs. NAS failing after a good poll. Tests in Task 4.
3. Updates: release lookup failed, nothing tracked (`0` total), partially unknown. Tests in Tasks 3 and 4.
4. Long names (containers, devices, DNS home name) in second lines, the strip and tiles: visible ellipsis inside the column. Test in Task 5.
5. Everything failing at once: fits 387px by the drop order, every row still drawn. Tests in Tasks 4 and 5.

---

### Task 1: synoctl — typed data on status rows

Repo: synoctl (github.com/bwilczynski/synoctl), branch `feat/status-data` from `main` (v0.4.0).

**Files:**
- Modify: `src/model/mod.rs` (`StatusRow`, new `AreaData`)
- Modify: `src/service/status.rs` (each `*_row` fills `data`)
- Modify: any `StatusRow { .. }` literal in `src/render/**` and tests
- Test: `src/service/status.rs` tests module

**Interfaces:**
- Produces:
  ```rust
  pub struct StatusRow { pub area, pub verdict, pub summary, pub problems,
      #[serde(skip_serializing_if = "Option::is_none")] pub data: Option<AreaData> }
  #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
  #[serde(rename_all = "camelCase", tag = "kind")]
  pub enum AreaData {
      System { uptime_seconds: i64, temperature_c: i64, temperature_warning: bool },
      Volumes { items: Vec<Volume> },              // existing model::Volume
      Disks { count: usize, hottest_c: Option<i64> },
      Containers { running: usize, total: usize },
      Backups { tasks: usize },
      Updates { behind: usize, up_to_date: usize, total: usize },
  }
  ```
  `data` is `None` on `Unknown` rows. Verdicts, summaries, problems and CLI text are unchanged.

- [ ] **Step 1:** Failing tests `status_rows_carry_data` (fixture NAS: each area's `data` equals the fixture's values) and `unknown_rows_carry_no_data`.
- [ ] **Step 2:** `cargo test status_rows_carry_data` → FAIL (no field `data`).
- [ ] **Step 3:** Add the types; fill `data` in `system_row`, `volumes_row` (reuse `volumes(st)`), `disks_row`, `containers_row`, `backups_row`, `updates_row`; `unknown()` sets `None`.
- [ ] **Step 4:** `mise run lint && mise run test` → PASS; `status -o json` differs from before only by the added `data` keys.
- [ ] **Step 5:** Commit `feat!: typed data on status rows`. Ask the user, then push the branch. **Task done** when the branch is pushed; its head SHA is what Task 3 pins. Release (`v0.5.0`) happens later, see Task 6.

### Task 2: tablica — UniFi snapshot fields and samples

**Files:** Modify `crates/homelab/src/unifi.rs` (+ tests), `crates/homelab/src/test_support.rs`, and any existing assertion that depended on the old sample values (`health_view.rs`, `render_tests.rs`).

**Interfaces:**
- Produces: `WanState.uptime_s: Option<i64>`, `WifiState.access_points: usize`, `WiredState.switches: usize`, `DevicesState.online: Option<usize>`, `DevicesState.total: Option<usize>` (`None` when the Devices area is missing). All with `#[serde(default)]`.
- `test_support::calm_unifi` becomes: WAN `Internet 1` latency 13, availability 99.98, period 86400, uptime 1_036_800 (12 days); spare idle as now; 3 APs, 17 Wi-Fi clients; 2 switches, 9 wired clients; devices 5/5; alarms 3; updates 0.

- [ ] **Step 1:** Failing test `maps_counts_and_wan_uptime`: status with `Wan{uptime: Some(1_036_800)}`, `Wifi{access_points: 3, clients: Some(17)}`, `Wired{switches: 2, clients: Some(9)}`, `Devices{online: 5, total: 5}` → those values.
- [ ] **Step 2:** Run `cargo test -p tablica-homelab unifi` → FAIL.
- [ ] **Step 3:** Map the fields; update the sample; fix assertions that change with it (e.g. client counts in health_view tests).
- [ ] **Step 4:** `mise run lint && mise run test` → PASS.
- [ ] **Step 5:** Commit `feat(homelab): map AP, switch, device counts and WAN uptime`.

### Task 3: tablica — Synology from `status` only, with release lookups

**Files:** `crates/homelab/Cargo.toml` (both synoctl entries → `git` + `rev = "<Task 1 SHA>"`, dev entry keeps `features = ["fixtures"]`), `Cargo.lock`, `crates/homelab/src/synology.rs`, `crates/homelab/src/config.rs`, `config.sample.toml`, `crates/homelab/src/lib.rs`, `crates/homelab/src/dashboard.rs`, `crates/homelab/src/health_view.rs` (migrate its `map_status` caller and uses of removed fields), `crates/homelab/src/test_support.rs`, fixtures under `crates/homelab/tests/fixtures/synology*/`.

**Interfaces:**
- Produces:
  ```rust
  pub struct SynologySnapshot {
      pub system, volumes, disks, containers, backups, updates: Option<AreaState>,
      pub uptime_s: Option<i64>, pub temperature_c: Option<i64>,
      pub volume_used_pct: Option<f64>,            // fullest volume, Volume::used_percent()
      pub disk_count: Option<usize>, pub hottest_disk_c: Option<i64>,
      pub containers_running: Option<(usize, usize)>,
      pub backup_tasks: Option<usize>,
      pub update_counts: Option<UpdatesCount>,     // None: area absent or Unknown
      pub status_at: DateTime<Utc>,
  }
  pub struct UpdatesCount { pub behind: usize, pub up_to_date: usize, pub total: usize }
  pub fn map_status(status: &NasStatus) -> Result<SynologySnapshot, String>
  pub async fn fetch(cfg: &SynologyConfig, cache_dir: &Path, timeout: Duration) -> Result<SynologySnapshot, String>
  ```
  `updates` keeps the area's level; `update_counts` its numbers. `stopped_containers` is removed. The "no data from the NAS" rule keeps ignoring Updates, and `quiet_info` stays for Backups `checking`.
- `HomelabDashboard::new(cfg, tz, data_dir: &Path)`; `ParsedHomelab::prepare` passes `ctx.data_dir`. Release cache dir: `data_dir.join("homelab/synoctl")`, created on first use.
- Service: one helper `fn service(api: Box<dyn DsmApi>, releases: Box<dyn Releases>, dir: PathBuf) -> Service` = `Service::new(api, tz).with_updates(releases, Vec::new(), "tablica config".to_string()).with_cache_dir(dir)`. `fetch` builds `HttpReleases::new(Some(&dir), Duration::from_secs(6 * 3600), cfg.github_token.clone()).map_err(|e| e.to_string())?`; `dir` is an owned `PathBuf` moved into the `spawn_blocking` closure. Tests pass `FixtureReleases`, never `HttpReleases`.
- Config: `SynologyConfig.github_token: Option<String>`; raw TOML `github_token`, resolved through the same secret mechanism as `password`; redacted in the custom `Debug`.

- [ ] **Step 1:** Failing tests:
  `maps_area_data` (fixture → uptime, 41°C, 73%, 4 disks/38°C, 21/21, 2 tasks, updates 2/3/5);
  `nas_unreadable_ignores_updates_row` (all areas Unknown except an Ok Updates row → `Err`);
  `updates_unknown_maps_to_none_counts`;
  `backup_checking_stays_quiet`;
  `label_sources_survive_failed_inspection` (helper with `FixtureApi` + `FixtureReleases` + temp dir: first `status()` discovers sources from container labels; then a `FixtureApi` whose container-detail read fails; second `status()` still reports the same `update_counts`);
  config: `github_token_absent`, `github_token_present`, `github_token_redacted_in_debug`, `github_token_bad_type_error_hides_value` (a non-string token value: the parse error text does not contain it).
- [ ] **Step 2:** `cargo test -p tablica-homelab synology` and `cargo test -p tablica-homelab config` → FAIL.
- [ ] **Step 3:** Implement; migrate `health_view.rs` (it reads `containers_running`/`volume_used_pct` the same way; its stopped-names test uses the Containers problems instead).
- [ ] **Step 4:** `mise run lint && mise run test` → PASS.
- [ ] **Step 5:** Commit `feat(homelab)!: read the NAS from synoctl status alone`.

### Task 4: tablica — board view model and English strings

**Files:** Create `crates/homelab/src/board_view.rs`; modify `crates/homelab/src/text.rs` (new `pub(crate) mod en`), `crates/homelab/src/lib.rs` (`mod board_view;`). `HealthInputs`/`SourceInput` stay defined in `health_view.rs` and are imported from there until Task 5 moves them. Both new modules carry `#![cfg_attr(not(test), allow(dead_code))]`, removed in Task 5.

**Interfaces:**
- `text::en` (examples are test values): `uptime(secs)` → `"14 min"`, `"5 h"`, `"1 day"`, `"12 days"` (largest unit, floor; under 60 s → `"1 min"`); `up(s)` `"up 12 days"`; `down(s)` `"down 14 min"`; `pct2(f64)` `"99.98%"`; `pct0(f64)` `"73%"`; `aps(n)` `"1 AP"`/`"3 APs"`; `switches(n)` `"2 sw."`; `clients(n)` `"client"`/`"clients"`; `weak(n)` `"2 weak"`; `fw_updates(n)` `"1 FW update"`/`"2 FW updates"`; `devices(on, total)` `"5/5 devices"`; `alarms(n)` `"⚠ 1 alarm"`/`"⚠ 3 alarms"`; `tasks(n)`; `behind(n)` `"2 behind"`; `as_of(at, today)` `"as of 14:05"` / `"as of 17.12"`; `via(name)` `"via Internet 2"`; `outages(n)` `"1 outage"`/`"2 outages"`; consts `NETWORK "Network"`, `NAS "NAS"`, `STORAGE`, `DISKS`, `CONTAINERS`, `BACKUPS`, `UPDATES`, `DNS`, `TWYDO_SYNC "Twydo sync"`, `OFFLINE "offline"`, `NO_DATA "no data"`, `SIGNAL_OK "signal OK"`, `FIRMWARE_OK "firmware OK"`, `PROBLEM "problem"`, `PIHOLE_DOWN "Pi-hole not answering"`, `BLOCKING_OFF "blocking off"`, `fn home_zone(name) "home zone missing: {name}"`.
- Board types, all `#[derive(Serialize, Debug, Clone, PartialEq)]`:
  ```rust
  #[serde(rename_all = "lowercase")] pub enum Look { Ok, Info, Warn, Error, Nodata }
  pub struct Board { pub network: Option<Network>, pub rows: Option<RowSection>, pub twydo: Option<Row> }
  pub struct Network { pub note: Option<String>, pub tiles: Vec<Tile>, pub strip: Option<Strip> }
  pub struct Tile { pub icon: &'static str /* "wan"|"wifi"|"lan" */, pub look: Look,
                    pub top: String, pub big: String, pub unit: Option<String>, pub foot: String }
  pub struct Strip { pub look: Look, pub text: String }
  pub struct RowSection { pub label: &'static str /* "NAS", or "DNS" without a NAS */,
                          pub note: Option<String>, pub hot: bool, pub rows: Vec<Row> }
  pub struct Row { pub look: Look, pub mark: &'static str /* ✓ ⚠ ✕ ? */, pub label: String,
                   pub value: String, pub note: Option<String>, pub bar_pct: Option<u8>,
                   pub line2: Option<String> }
  pub fn build_board(inputs: &HealthInputs) -> Board
  pub(crate) fn height(b: &Board) -> u32
  ```
  Heights (mirrored in the template CSS with a comment in both): section label 20, section gap 12, tiles 92, strip 26, row 33, line2 +20.

**Verdict → look** (the library decides the level; the board only draws it):

| Source state | Library level | Look |
|---|---|---|
| poor Wi-Fi clients | Info | tile normal, foot `weak(n)` in black 700 |
| containers behind on updates | Info | `⚠ Updates`, value `behind(n)` |
| stopped / paused / restarting container | Warn | `⚠ Containers`, value `19/21`, line2 = problems |
| dead container, failed/canceled/error backup, degraded volume, failing disk | Error | black row, `✕`, line2 |
| Wi-Fi/wired subsystem warn/error | Warn/Error | dashed/black tile, foot `PROBLEM` (no reason in the API) |
| WAN connected, warn/error | Warn/Error | dashed/black tile, foot `outages(n)` if > 0 else `PROBLEM` |
| WAN connected, info (past outages) | Info | tile normal, foot `outages(n)` in black 700 |
| backup `checking` | Info → shown Ok (exception) | `✓ Backups`, no line2 |
| WAN disconnected, not idle | Error | black tile, top `offline`, foot `via(other)` if another WAN is connected else `down(..)` |

**Other rules:**
- WAN tile = first WAN in controller order that is not idle; if all idle, the first WAN with look Ok; zero WANs → Nodata tile (`top` `"WAN"`, big `"–"`, foot `NO_DATA`).
- A failing non-primary WAN, offline/pending devices and in-progress devices share the strip; one line, highest level first: failing WAN (`"Internet 2 offline"`), then `offline: a, b`, then `pending: …`, then info `upgrading: …`; parts joined `" · "`, look = worst level.
- Network note: `devices(on,total)` then `alarms(n)` when > 0, joined `" · "`; parts with unknown values left out.
- NAS rows in order Storage, Disks, Containers, Backups, Updates, DNS. An area missing from a good snapshot is omitted. Updates: `None` counts with area Unknown → `? Updates` quiet, value `"?"`; total 0 → row omitted; behind > 0 → `⚠`, `behind(n)`; nothing behind and `up_to_date == total` → `✓ Updates`, value `"{up_to_date}/{total}"`; nothing behind and `up_to_date < total` → `? Updates` quiet, value `"{up_to_date}/{total}"`, note `"{total - up_to_date} unchecked"`.
- `line2` only on Warn/Error rows = the area's `problems` joined `"; "`. Info rows use `note`.
- NAS cold start (configured, never fetched) → rows Storage, Disks, Containers, Backups as Nodata, label note `NO_DATA`. NAS failing with a cached snapshot → the cached snapshot's row set, all Nodata, note `as_of(fetched_at)`. Nodata styling applies only to NAS-derived rows; the DNS row always follows Pi-hole's own state. Same for UniFi: three Nodata tiles.
- DNS: Pi-hole failing → error row, line2 `PIHOLE_DOWN`; blocking off → warn, line2 `BLOCKING_OFF`; home zone missing → warn, line2 `home_zone(name)`; never fetched → Nodata row. Without NAS, the section label is `DNS` and holds only this row.
- NAS system warn (temperature) → `hot = true` (label temperature drawn as a black tag).
- Twydo sync attention → `twydo: Some(Row{look: Warn, mark: "⚠", label: TWYDO_SYNC, line2: Some(headline)})`.
- Fit: while `height(&b) > COLUMN_PX`, drop in order: twydo `line2`; the strip; `line2` of rows from the last row up. Rows and tiles are never dropped.

- [ ] **Step 1:** Failing tests:
  `en_formatters` (table of every example above, plus 59 s, 3599 s, 86_399 s, 86_400 s);
  `calm_board` (exact tiles `13 ms`/`99.98%`/`up 12 days`, `3 APs`/`17`+`clients`/`signal OK`, `2 sw.`/`9`+`clients`/`firmware OK`; note `5/5 devices · ⚠ 3 alarms`; NAS note `up 34 days · 41°C`; rows `73%`, `4 · 38°C`, `21/21`, `2 tasks`, `2 behind`, DNS);
  `wan_down_reads_down_for`; `wan_down_with_spare_reads_via`; `all_wans_idle_is_ok`; `no_wans_is_nodata_tile`; `weak_wan_shows_outages`; `failing_secondary_wan_goes_to_strip`; `strip_orders_wan_before_devices`;
  `poor_wifi_is_info_with_weak_count`; `wired_error_without_fw_updates_reads_problem`;
  `stopped_containers_warn_keeps_count_and_line2` (`19/21`, line2 `stopped: immich, paperless`); `dead_container_is_error_row`; `failed_backup_line2`; `backup_checking_has_no_line2`;
  `updates_unknown_row`, `updates_zero_total_omitted`, `updates_all_current`, `updates_partly_unchecked`;
  `weak_wan_error_without_outages_reads_problem`, `info_wan_shows_outages`;
  `nas_failing_dns_healthy`, `nas_and_dns_failing`;
  `real_reports_flow_to_board` (a synoctl fixture `status()` with a stopped container through `synology::map_status`, and a unifictl `SiteStatus` with poor clients through `unifi::map_status`, then `build_board`: Containers row Warn with line2, Wi-Fi tile Info with `weak(n)`);
  `hot_nas_sets_hot`; `missing_area_is_omitted`;
  `nas_cold_start_rows_are_nodata`; `nas_failing_uses_cached_rows_with_as_of`; `unifi_failing_is_nodata_tiles`;
  `pihole_failing_is_dns_error`; `pihole_blocking_off_warn`; `dns_without_nas_has_dns_label`; `healthy_nas_with_failing_dns`;
  `twydo_sync_row`;
  `drop_order_stages` (build a board needing 1, 2, then 3+ drops; assert exactly which `line2`/strip are gone at each stage, all rows present, `height <= COLUMN_PX`).
- [ ] **Step 2:** `cargo test -p tablica-homelab board_view` and `cargo test -p tablica-homelab text` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `mise run lint && mise run test` → PASS.
- [ ] **Step 5:** Commit `feat(homelab): status board view model`.

### Task 5: tablica — switch the right pane to the board (atomic)

**Files:** `crates/homelab/src/view.rs`, `unifi.rs` (drop `UPGRADING` if no longer used), `weather_view.rs` (remove forecast and its tests), `dashboard.rs`, `render_tests.rs`, `test_support.rs` (problem/worst-case sample states for the board), `templates/homelab.html`, create `templates/icons/wan.svg`, `wifi.svg`, `lan.svg` (24-unit, 2px stroke, `currentColor`, from the mockup), delete `health_view.rs` (move `HealthInputs`/`SourceInput` into `board_view.rs`, migrate every import), `text.rs` (remove Polish right-pane strings and fns no longer used), `lib.rs`; remove the `allow(dead_code)` attributes; `docs/images/homelab-calm.png`, `docs/images/homelab-problems.png`.

**Interfaces:**
- Consumes: Task 4's `Board`, `build_board`, `height`.
- Produces: `HomelabView.right: Option<Board>`; `WeatherParts` without `forecast`; weather alone no longer sets `any_right`.

- [ ] **Step 1:** Update/failing tests:
  `view.rs`: `fully_configured_has_both_columns` (`right.network.is_some()`), `weather_alone_has_no_right_column` (tasks full width), forecast assertions removed;
  render: `board_calm_renders` (2-bit 800×480; tile border pixels are the `#555` grey), `board_states_render` (warn tile dashed: alternating ink along its top edge; error tile and error row: black runs; nodata tile: `#555` fill; hot tag: black run in the NAS label; strip drawn; DNS error row black; nodata row text drawn in `#555`, not black),
  `board_last_row_is_drawn` for calm and worst case: compute the last row's band from `height()` (top = `HEADER_PX` + 12, bottom = top + `height(&b)`), assert bottom ≤ 480 − 12, and, as in `calm_full_last_row_is_drawn`, blank that row's label in a copy of the view and assert pixels differ inside the band and are identical below it,
  `long_text_ends_in_ellipsis` (200-char container name in line2, device strip, and a long WAN name: the rendered HTML has `text-overflow: ellipsis` on those elements and the pixel run ends inside the column with the `…` glyph's ink pattern, compared against a render of the text truncated by hand to the same width),
  keep `placeholder_renders_800x480_2bit`, `embedded_and_dir_templates_match`, and the PNG size/bit-depth checks.
- [ ] **Step 2:** `cargo test -p tablica-homelab` → FAIL.
- [ ] **Step 3:** Implement: wire `build_board` in `view.rs`; rewrite the right part of the template per the spec (tiles, strip, rows with line2, hot tag), CSS heights equal to Task 4's constants; delete `.fc/.fd/.prob/.chips/.morec` styles and the old builder.
- [ ] **Step 4:** `mise run lint && mise run test` → PASS. Run `cargo test -p tablica-homelab write_previews`, then copy `target/preview/homelab-calm-2bit.png` → `docs/images/homelab-calm.png` and `target/preview/homelab-problems-2bit.png` → `docs/images/homelab-problems.png`; look at both.
- [ ] **Step 5:** Commit `feat(homelab)!: status board replaces the forecast and cards`.

### Task 6: pin the released synoctl

- [ ] **Step 1:** User merges the synoctl PR and the release-plz release PR → tag `v0.5.0`.
- [ ] **Step 2:** Set both synoctl entries in `crates/homelab/Cargo.toml` to `tag = "v0.5.0"` (dev entry keeps `features = ["fixtures"]`); `cargo update -p synoctl`.
- [ ] **Step 3:** `mise run lint && mise run test` → PASS.
- [ ] **Step 4:** Commit `build(homelab): synoctl v0.5.0` (Cargo.toml + Cargo.lock). tablica's PR merges only after this commit.

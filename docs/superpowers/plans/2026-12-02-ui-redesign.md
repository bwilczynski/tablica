# Shared dashboard redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the family and homelab dashboards one look (Direction B + dithered greys): a shared header and shared styles owned by core, included by both dashboard templates.

**Architecture:** Core gains a `Header` view type and three shared templates (styles, header, weather icons) registered into every dashboard's MiniJinja environment; a template directory falls back to them. Each dashboard builds a `Header` in its view model, includes the shared partials, and keeps only its own layout CSS. Layout heights mirrored in Rust are recomputed from the new CSS.

**Tech Stack:** Rust 2024, MiniJinja + minijinja-embed, Takumi 2.22.1 (HTML/CSS → bitmap), Inter, 2-bit PNG.

**Spec:** `docs/superpowers/specs/2026-12-02-ui-redesign-design.md`. Visual reference: the "Direction B" family screen and the "Direction B + dithered greys" homelab screens in `docs/superpowers/specs/2026-12-02-ui-redesign-mockup.html` (CSS there is the starting point; copy class names and values from it).

## Global Constraints

- 800×480, only #000 #555 #aaa #fff, font family "Inter".
- PNG ≤ `MAX_PNG_BYTES` (90 000) for every preview, including worst-case views.
- Dot tiles: 2×2 SVG data URIs, `background-size: 2px 2px; image-rendering: pixelated`.
  `d1` = one #aaa pixel + three #fff; `d2` = #aaa/#fff checkerboard. Exact URIs are in the mockup's `.d1`/`.d2` rules.
- Text on a dithered fill is #000, never #555.
- Key text sizes do not shrink below today's: task titles 21px (roomy 23px), lesson subject 16px, calendar event title 15px.
- Every `*_PX` constant keeps a doc comment naming the CSS rule it mirrors.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check` and `cargo test --workspace` pass after every task (`mise run lint`, `mise run test`).
- Commits: conventional commits, no agent attribution trailers.

## Review Focus

1. **No weather at all / weather from yesterday** — the header shows the date alone on the left, and the "unavailable"/"stan na" note on the right instead of a blank gap. (Task 1 test `header_without_weather_shows_the_note`, Task 3 test `stale_weather_moves_to_the_header_note`.)
2. **Negative and two-digit temperatures** (−12°, 31°) — header detail and forecast tiles keep their layout; nothing overlaps the date. (Task 1 test `header_weather_stays_right_aligned_for_wide_temperatures`.)
3. **Busy days** — the worst-case views of both dashboards still fit the size limit and every row the budget admits is fully drawn (no clipped lesson or task). (Existing worst-case tests, re-anchored in Tasks 2 and 3.)
4. **Homelab without a right column** (Twydo only) and **without Twydo** (health only) — the header still spans the width with the date; the full-width task column still uses `FULL_W`. (Task 3 tests `full_width_tasks_keep_the_header`, `health_only_view_has_a_header`.)
5. **Custom template directory holding only a dashboard's template** — still renders, shared partials come from core; a shared file placed in the directory overrides core's. (Task 1 tests `dir_without_shared_templates_falls_back_to_core`, `dir_shared_template_overrides_core`.)

---

### Task 1: Core shared header, styles and weather icons

**Files:**
- Create: `crates/core/src/header.rs` (the `Header` view type)
- Create: `crates/core/templates/shared/styles.css.html`, `crates/core/templates/shared/header.html`, `crates/core/templates/shared/icons/{clear,partly-cloudy,cloudy,fog,rain,snow,storm}.svg` (moved from `crates/family/templates/icons/`, identical to homelab's copies)
- Modify: `crates/core/src/lib.rs` (`pub mod header;`), `crates/core/src/render/mod.rs` (register shared templates; dir fallback), `crates/weather/src/lib.rs` (`Condition::icon`)
- Test: `crates/core/src/render/mod.rs` tests module

**Interfaces:**
- Produces:
  - `tablica_core::header::Header { weekday: String, rest: String, weather: Option<HeaderWeather>, note: Option<String> }` (`Serialize`, `Debug`, `Clone`, `PartialEq`). `weekday` is e.g. `"Środa,"` (with the comma), `rest` `"25 listopada"`.
  - `tablica_core::header::HeaderWeather { icon: &'static str, temp: String, condition: String, detail: Option<String> }`.
  - `tablica_core::render::SHARED_TEMPLATES: &[(&str, &str)]` — `("shared/styles.css.html", …)`, `("shared/header.html", …)`, `("shared/icons/<name>.svg", …)` via `include_str!`.
  - `tablica_weather::Condition::icon(self) -> &'static str` returning `clear|partly-cloudy|cloudy|fog|rain|snow|storm`.
  - Template contract: a dashboard template puts `{% include "shared/styles.css.html" %}` inside its `<style>` and `{% include "shared/header.html" %}` where the header goes; the header reads the context key `header`.
  - Shared CSS classes (from the mockup): `.hd` header (66px + 3px bottom rule), `.lbl` / `.lbl.inv` / `.lbl .n`, `.pill` / `.pill.inv` / `.pill.big`, `.it` item with `.m` bar (`.m.q` grey), `.d1` / `.d2` dot fills, root `.scr` sizing and tabular figures.

- [ ] **Step 1: Write failing tests** in the render tests module:
  - `shared_header_renders_in_every_dashboard_env`: a stub dashboard whose template is `<style>{% include "shared/styles.css.html" %}</style><div class="scr">{% include "shared/header.html" %}</div>`, rendered with a `header` holding weather; assert PNG 800×480 and ink in the left 300px of rows 10..60 (date) and the right 250px of rows 10..60 (weather).
  - `header_without_weather_shows_the_note`: `weather: None, note: Some("Pogoda niedostępna")` → ink on the right half of rows 10..60.
  - `header_weather_stays_right_aligned_for_wide_temperatures`: temps `"4°"` and `"−12°"` — the rightmost inked column in rows 10..60 is within 30px of x=782 in both renders, and nothing inked between x=380 and the weather's leftmost ink in either.
  - `dir_without_shared_templates_falls_back_to_core`: `TemplateSource::Dir` of a temp dir holding only `stub.html` (the stub above) renders identically to the embedded env.
  - `dir_shared_template_overrides_core`: same dir plus a `shared/header.html` containing a full-width black div → render differs and is mostly black in rows 0..60.
  - In `crates/weather/src/lib.rs`: `condition_icons_name_the_shared_svgs` asserting each variant's `icon()` and that `crates/core/templates/shared/icons/{name}.svg` exists.

- [ ] **Step 2: Run** `cargo test -p tablica-core render:: && cargo test -p tablica-weather` — expected FAIL (missing module/templates).

- [ ] **Step 3: Implement.**
  - `header.rs` types as above.
  - Shared templates: copy the mockup's shared CSS (tokens, `.hd`, `.lbl`, `.pill`, `.it`, `.d1`, `.d2`); header markup = mockup `.B .hd` (weekday black, rest #555; weather: icon 40px from `shared/icons/{{ header.weather.icon }}.svg`, temp, condition line, then `note` if set else `detail`; with no weather, `note` alone right-aligned).
  - `embedded_env`: after `dashboard.load_templates`, add every `SHARED_TEMPLATES` entry not already present.
  - `Templates::Dir`: wrap `path_loader(&dir)` in a loader closure that returns the file when present, else the `SHARED_TEMPLATES` entry for that name.
  - `Condition::icon` in the weather crate.

- [ ] **Step 4: Run** `cargo test -p tablica-core && cargo test -p tablica-weather` — PASS.

- [ ] **Step 5: Commit** `feat(core): shared header, styles and weather icons for dashboards`.

---

### Task 2: Family dashboard on the shared look

**Files:**
- Modify: `crates/family/src/view.rs` (header, calendar count, title split, height constants), `crates/family/src/text/pl.rs` (header date parts, compact high/low), `crates/family/templates/family.html` (rewrite)
- Delete: `crates/family/templates/icons/` (now in core)
- Test: `crates/family/src/view.rs` tests, `crates/family/src/render_tests.rs`

**Interfaces:**
- Consumes: `Header`, `HeaderWeather`, `Condition::icon`, shared template contract (Task 1).
- Produces: `FamilyView.header: tablica_core::header::Header` (family's own `Header` struct removed). `CalendarCol.count: Option<String>` — number of featured events, `None` when zero. `Featured { day: String, hours: Option<String>, .. }` and `Summary { day: String, hours: Option<String>, .. }` replace `title` (e.g. day `"Dziś"`, hours `"8:00–14:25"`; summary day `"czw."`).

- [ ] **Step 1: Update/write failing view tests:**
  - `header_splits_the_date_and_uses_the_compact_weather_format`: morning sample → `weekday == "Środa,"`, `rest == "25 listopada"`, `weather.detail == Some("↑6° ↓1° · deszcz 30% od 15:00")`; evening → `Some("jutro: ↑3° ↓−1° · śnieg")`.
  - `missing_weather_leaves_the_header_note`: no weather → `weather == None`, `note == Some(pl::WEATHER_UNAVAILABLE)`.
  - `featured_day_and_hours_are_separate`: replace every `title` assertion (`"Dziś · 8:00–14:25"` → day `"Dziś"`, hours `Some("8:00–14:25")`; same for summaries).
  - `calendar_count_counts_featured_events`: two featured events → `Some("2")`; none → `None`.
- [ ] **Step 2: Run** `cargo test -p tablica-family` — FAIL.
- [ ] **Step 3: Implement** the view changes. `pl::temp` uses U+2212 for negatives (as homelab's `text::temp`). `pl::high_low` becomes `"↑{max} ↓{min}"`. `build_header` maps to core `Header`; icons via `Condition::icon` (delete family `icon()`).
- [ ] **Step 4: Rewrite `family.html`** to the mockup's Direction B family screen: include shared styles and header; calendar column 276px with `.lbl` + count, `.it` items (black bar featured, `.m.q` later days), `.dl` day labels; kid columns: `.kh` name + `.pill.inv.big` "{{ day }} {{ hours }}", lessons `.ls` (`.s.x` cancelled, `.pill.inv` flag, `.e` event line with outlined `.pill`), after-lesson events `.aft`, summary `.sum` outlined #aaa box pinned to the bottom with `.sh` (day + hours), subjects, events; vertical 2px #aaa rules. Keep the existing behaviours: `compact_lessons`, `with-event` row heights, `line-clamp` limits, notes, "+N więcej".
- [ ] **Step 5: Recompute height constants** in `view.rs` from the new CSS (`CALENDAR_PX` = column height under the first label, `SECTION_PX`, `DAY_PX`, `EVENT_PX`, `LOCATION_PX`, `FOCUS_PX`, `LESSON_PX`, `COMPACT_LESSON_PX`, `LESSON_EVENT_PX`, `DAY_EVENT_PX`, `DAY_EVENTS_SEP_PX`, `DAY_EVENTS_MORE_PX`, `SUMMARY_PX`), each doc comment naming its rule. Update view tests whose expectations depended on the old budgets only where the new budget legitimately changes what fits, and say so in the commit body.
- [ ] **Step 6: Run** `cargo test -p tablica-family` (includes `worst_case_family_render_fits_size_limit`, `secondary_subject_lines_respect_the_rendered_limit`, `embedded_and_dir_templates_match`; update `dir_reload_after_editing_included_svg` to edit `shared/icons/cloudy.svg` placed in the dir). PASS. Run `write_previews` and inspect `target/preview/family-{morning,evening,worst,school-events,day-events-overflow,summary-events}-2bit.png` against the mockup: no clipped rows, no overlaps.
- [ ] **Step 7: Commit** `feat(family): shared header and redesigned columns`.

---

### Task 3: Homelab dashboard on the shared look

**Files:**
- Modify: `crates/homelab/src/view.rs` (header), `crates/homelab/src/health_view.rs` (drop `WeatherBlock`; forecast on the right column), `crates/homelab/src/tasks_view.rs` (date out; constants), `crates/homelab/src/text.rs` (date parts), `crates/homelab/templates/homelab.html` (rewrite)
- Delete: weather SVGs in `crates/homelab/templates/icons/` (keep clock, coffee, error, warn)
- Test: `crates/homelab/src/view.rs`, `health_view.rs`, `tasks_view.rs` tests, `crates/homelab/src/render_tests.rs`

**Interfaces:**
- Consumes: Task 1 types and templates.
- Produces: `HomelabView.header: Option<Header>` (`None` only for the placeholder). `TaskColumn.date` removed. `RightColumn.weather` removed; `RightColumn.forecast: Vec<ForecastDay>` with `ForecastDay { label: String, icon: &'static str, high: String, low: String }` (`word` and `high_low` removed). Header weather detail = `[high_low, precip]` joined by `" · "`; the stale "stan na" text goes to `Header.note`.

- [ ] **Step 1: Failing tests:**
  - `header_carries_the_date_and_current_weather`: calm sample → weekday `"Niedziela,"`, rest `"29 listopada"`, temp `"4°"`, condition `"Pochmurno"`, detail `Some("↑6° ↓1° · deszcz od 15:00")`.
  - `stale_weather_moves_to_the_header_note`: weather fetched 2h ago → `note` is the `text::as_of` string; weather from yesterday → `weather == None`.
  - `forecast_moves_to_the_right_column_with_icons`: three days with `label`, `icon`, `high`, `low` (low may be `"−2°"`).
  - `full_width_tasks_keep_the_header` (Twydo only) and `health_only_view_has_a_header` (no Twydo): `header.is_some()`.
- [ ] **Step 2: Run** `cargo test -p tablica-homelab` — FAIL.
- [ ] **Step 3: Implement** the view changes; icons via `Condition::icon`.
- [ ] **Step 4: Rewrite `homelab.html`** to the mockup's "Direction B + dithered greys" homelab screens: shared styles + header; left `.L` 450px task column (labels, `.lbl.inv` overdue, overdue right label as black pill, existing roomy/compact/two-line/mug/stale/more behaviour), right column 350px after a 2px #aaa rule: calm = "Prognoza" `.fd.d1` tiles (no outline, radius 8, icon 30px, high bold / low weight 500, both black) then "Homelab" status rows with #aaa rules and rounded disk bar; problems = cards radius 10 (`error` black, `warn` `.d2` fill with black text/icon, `nodata` #555 white), footer chips as outlined `.pill.big` at the bottom. Placeholder unchanged.
- [ ] **Step 5: Recompute** `COLUMN_PX` (480 − header 69 − column paddings), `SPLIT_W`, `FULL_W` and any row constant the CSS changed; update render-test anchors `COL_X`, `COL_Y`, `R_LEFT`, `R_RIGHT`. Delete the calm-weather pixel tests superseded by Task 1's header tests (`calm_weather_*`, `compact_weather_line_leaves_out_the_condition`); keep `signed_forecast_temperatures_fit_on_one_line_inside_each_card` re-pointed at the new tiles, and `crowded_split_view_draws_each_card_in_its_grey` updated so a warn card is the dot pattern (both #aaa and #fff present inside it) and an error card is black.
- [ ] **Step 6: Run** `cargo test -p tablica-homelab` — PASS. Run `write_previews` and inspect `target/preview/homelab-*-2bit.png` (calm, problems, nodata, worst, cold, weather-only, empty-today, upcoming, long-titles, crowded, info-rows).
- [ ] **Step 7: Commit** `feat(homelab): shared header, forecast tiles and dithered warning cards`.

---

### Task 4: Workspace tests, screenshots and docs

**Files:**
- Modify: `crates/tablica/src/render_tests.rs` (flat `--templates` layout no longer needs dashboard weather icons), `README.md`, `docs/images/{family-morning,family-evening,homelab-calm,homelab-problems}.png`

- [ ] **Step 1:** Run `cargo test --workspace`; fix the flat-dir tests so `flat_templates()` still copies each crate's `templates/` and the shared partials come from the fallback.
- [ ] **Step 2:** Regenerate the four README screenshots from `target/preview` (family morning/evening 2-bit, homelab calm/problems 2-bit) and copy them over `docs/images/`. Update README alt text and any sentence describing the grey header or the homelab weather block.
- [ ] **Step 3:** `mise run lint && mise run test` — PASS.
- [ ] **Step 4: Commit** `docs: refresh screenshots for the shared redesign`.

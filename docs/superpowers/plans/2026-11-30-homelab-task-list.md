# Homelab Task List Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A roomier homelab task column: two-line titles, Zaległe + Dziś in at least the top half
with roomy rows, a coffee-mug empty state, and a `Wkrótce` fallback, all fed by one new Twydo
`dashboard` view.

**Architecture:** Twydo's daemon composes its existing core views (Today, Next 3 Days, Done, All)
into one `views.get {view: "dashboard"}` result and adds a machine-readable `due_date` to every
row. Tablica makes that single request, measures titles with Inter's advance widths to know which
wrap, and fits a top half (Zaległe + Dziś, roomy) and a bottom half (coming days or `Wkrótce`,
compact) separately.

**Tech Stack:** Rust. Twydo: `twydo-daemon`, `twydo-gateway` (schemars/OpenRPC). Tablica:
`tablica-homelab` crate, MiniJinja template rendered by Takumi, `skrifa` for font metrics.

**Spec:** `docs/superpowers/specs/2026-11-30-homelab-task-list-design.md`

## Repos and worktrees

- **Twydo** (Tasks 1–2): `~/Projects/twydo`. Work in a new worktree:
  `git -C ~/Projects/twydo worktree add -b feat/dashboard-view ~/.herdr/worktrees/twydo/dashboard-view main`.
  Use absolute paths. Twydo's `AGENTS.md` ground rules apply: synthetic fixture content only.
- **Tablica** (Tasks 3–7): `/home/bwilczynski/.herdr/worktrees/tablica/feat-homelab-task-list`
  (branch `feat/homelab-task-list`).
- No compile-time link between the repos. Tablica's tests use its fake gateway.

## Global Constraints

- Commit messages: Conventional Commits. **No agent attribution** (no `Co-Authored-By`, no
  "Generated with" line).
- Wire name of the new view: `"dashboard"`. Twydo `PROTOCOL` goes from `4` to `5`.
- Upcoming rows: open, `depth == 0`, `due_date > today + 2 days`, from All's `next7_days`,
  `next2_weeks`, `next30_days`, `future` sections, **in All's order** (not re-sorted by date),
  **the first 10** of that order. A future-start task due inside the window sits in `future`
  after the dated groups. That is fine: it is the phone's order.
- `open_count` of the dashboard result = open rows in `overdue`, `today`, `tomorrow`,
  `day_after_tomorrow`. **Upcoming rows are not counted.**
- `today`, `tomorrow`, `day_after_tomorrow` sections are always present in a dashboard result,
  even when empty. Other sections are omitted when empty.
- No fallback in tablica for daemons or gateways without `dashboard`.
- Polish copy: `Wkrótce` (upcoming header), `Możesz iść na kawę.` (empty Dziś).
- Column budget: 404 px under the date. The stale note (20 px) comes off before the split. The
  top half (Zaległe + Dziś) gets at least `(404 − note) / 2` and takes whatever the bottom leaves.
  The bottom never takes from the top, **except** when the bottom's minimum (headers plus bare
  `+N więcej` lines) exceeds its half. Then it takes exactly its minimum.
- Row heights: compact 32 px (one line) / 56 px (two lines). Roomy 40 / 68 px. Titles clamp at
  two lines with `…`. An oversized word breaks anywhere (`overflow-wrap: anywhere`).
- Text widths come from the template, not guessed. Column content width is **403 px** in the
  split layout (450 − 2×22 padding − 3 border) and **756 px** in the full-width layout
  (800 − 2×22). The row has a checkbox (18 px compact, 22 px roomy), a 10 px gap, the title, and
  when there is a right label another 10 px gap, then the label (8 px left padding, 17 px,
  **weight 600**). Titles are 21 px (compact) / 23 px (roomy), weight 400.
- Empty Dziś: the mug (header + `MUG_PX`) when it fits. Otherwise the text alone as one roomy
  row (owner-approved fallback).
- E-ink: only the greys `#000 #555 #aaa #fff`.

## Review Focus

1. **A title made of one very long word** (a URL): it counts as two lines and breaks inside the
   word, with no ink outside the title box. Task 3 (`unbreakable_word_counts_as_two_lines`),
   Task 7 (`oversized_word_breaks_inside_its_box`).
2. **Right labels** (`18:00`, `wczoraj`, `pt. 04.12`) narrowing the title in both layouts.
   Task 5 (`right_label_narrows_title`), Task 7 (`near_threshold_titles_render_as_measured`).
3. **Stale note + tight top half:** Dziś keeps at least one row while Zaległe goes to the note,
   `+N` matches what is hidden, and the column stays ≤ 404 px. Task 5
   (`dzis_keeps_a_row_before_zalegle_keeps_any`, `heavy_load_fits_the_column`).
4. **An old daemon or old gateway** refusing `dashboard`: the error names the reason, without the
   gateway's message. Task 4 (`old_gateway_is_reported_as_too_old`).
5. **Everything for today completed:** struck-through rows, no mug, count `n/n`. Task 5
   (`all_done_today_shows_rows_not_mug`).

---

### Task 1: Twydo — `due_date` on every view row

**Files:**
- Modify: `crates/twydo-daemon/src/protocol/views.rs` (`ViewRow`)
- Modify: `crates/twydo-daemon/src/server/views.rs` (`fn row`)
- Modify: `schema/tdo.openrpc.json` (blessed), `docs/protocol.md`
- Test: `crates/twydo-daemon/tests/views.rs`

**Interfaces:**
- Produces: `ViewRow.due_date: Option<NaiveDate>`, serialized as `"due_date": "YYYY-MM-DD"` and
  skipped when `None` (`#[serde(default, skip_serializing_if = "Option::is_none")]`). Doc
  comment: the due day in the configured timezone, no time.

- [ ] **Step 1: Write the failing test** `row_due_date_is_the_day_in_daemon_timezone` in
  `tests/views.rs`, using the existing `fx()` and `start(&fx, |_| {})`. Get `"today"` and `"all"`:
  `row(&v, "late").due_date == Some(2026-11-16)`, `row(&v, "now").due_date == Some(2026-11-17)`
  (from `DUE:20261117T170000`), `row(&all, "loose").due_date == None`. Also extend
  `zoned_due_is_dated_in_the_daemon_timezone` to assert `due_date` matches the day it already
  checks.
- [ ] **Step 2: Run it and see it fail.**
  `cargo test -p twydo-daemon --test views row_due_date` → compile error (no field `due_date`).
- [ ] **Step 3: Implement.** Add the field. In `fn row`, set it from
  `t.due.as_ref().map(|d| day_in(d, now))` (`day_in` already exists in this file).
- [ ] **Step 4: Run the views tests.** `cargo test -p twydo-daemon --test views` → all pass.
- [ ] **Step 5: Bless the schema.** `TWYDO_BLESS=1 cargo test -p twydo-daemon --test schema`, then
  `cargo test -p twydo-daemon --test schema` → passes, including the breaking-change check
  against `released.openrpc.json`.
- [ ] **Step 6: Document.** In `docs/protocol.md`'s `views.get` paragraph, add one sentence:
  rows carry `due_date`, the due day in the configured timezone (absent without a due date), for
  clients that format dates themselves. `python3 tools/check_links.py` passes.
- [ ] **Step 7: Commit.** `feat(daemon): add due_date to view rows`

### Task 2: Twydo — the `dashboard` view

**Files:**
- Modify: `crates/twydo-daemon/src/protocol/views.rs` (`ViewName::Dashboard`)
- Modify: `crates/twydo-daemon/src/server/views.rs` (`resolve`, `get`, new dashboard functions)
- Modify: `crates/twydo-daemon/src/lib.rs` (`PROTOCOL = 5`)
- Modify: `schema/tdo.openrpc.json`, `docs/protocol.md`, `docs/gateway.md`
- Test: `crates/twydo-daemon/tests/views.rs`, unit tests in `server/views.rs`, and the gateway's
  existing bridge/role tests (`crates/twydo-gateway`)

**Interfaces:**
- Consumes: `ViewRow.due_date` (Task 1).
- Produces:
  - `ViewName::Dashboard` (`"dashboard"`).
  - `resolve` returns `Result<Resolved, RpcError>` with
    `pub(crate) enum Resolved { Core(View), Dashboard }`. The existing `list` check stays first,
    so `{"view":"dashboard","list":…}` is refused (`invalid`) like any non-list view. The
    exhaustive match gets `ViewName::Dashboard => Resolved::Dashboard`. `get` matches on
    `Resolved`. `Core` keeps today's path unchanged.
  - `struct DashboardParts { overdue, today, completed_today, tomorrow, day_after, upcoming: Vec<(SectionKey, Vec<ViewRow>)> }`
    (all `Vec<ViewRow>` except `upcoming`), filled from `build_view` over `View::Today`
    (Overdue group), `View::Next3Days` (Today/Tomorrow/DayAfterTomorrow), `View::Done`
    (`CompletedOn(today)`) and `View::All` (the four upcoming groups), `depth == 0` rows only,
    via the existing `row()`.
  - `fn merge_dashboard(parts: DashboardParts, today: NaiveDate) -> Vec<ViewSection>`: pure.
    Applies precedence completed > overdue > day > upcoming by uid, then the upcoming filter and
    cap (Global Constraints), then emits sections in order: `overdue`, `today`, `completed`
    (`date = today`), `tomorrow`, `day_after_tomorrow`, then the upcoming keys. Labels from
    `group_label`.
  - Result: `title: "Dashboard"`, `capture` = default list, `open_count` per Global Constraints.
  - Not in `views.list`. No core change.

- [ ] **Step 1: Write the failing tests.**
  - Unit, in `server/views.rs`: `merge_prefers_completed_then_overdue_then_day`, with the
    *same uid* given in completed, overdue, today and upcoming inputs → it appears only in
    `completed`. Same uid in overdue and tomorrow → only `overdue`.
    `merge_keeps_empty_day_sections`, `merge_caps_upcoming_at_ten_in_input_order`,
    `merge_drops_upcoming_due_within_two_days_or_undated`.
  - Integration, in `tests/views.rs`, with a synthetic `dash_fx()` (clock 2026-11-17, UTC):
    - `dashboard_sections_in_order`: one task of each kind → keys
      `[Overdue, Today, Completed, Tomorrow, DayAfterTomorrow, Next7Days, Next30Days]`
      (the fixture's dated groups).
    - `dashboard_upcoming_follows_all_order`: tasks due 11-21 and 12-05, plus a future-start task
      (`DTSTART` 11-19) due 11-22. The upcoming uids equal the order of `build_view(.., View::All, ..)`
      filtered the same way, and the future-start task is in `Future`, after 11-21.
    - `dashboard_upcoming_capped_at_ten`: 12 tasks due 11-21..12-02 → exactly the first 10 of All's
      order.
    - `dashboard_skips_children`: a parent due 11-25 with a child (`RELATED-TO`) → no row has
      `depth > 0`.
    - `dashboard_open_count_excludes_upcoming`.
    - `dashboard_refuses_list_param`: `{"view":"dashboard","list":"inbox"}` → `ErrorKind::Invalid`.
    - Protocol 5: update the existing protocol/hello assertion to `PROTOCOL == 5`.
  - Gateway: a display-role device's `views.get {"view":"dashboard"}` is forwarded and answered
    (add to the existing role tests next to the ones for `next_3_days`).
- [ ] **Step 2: Run and see them fail.** `cargo test -p twydo-daemon` and
  `cargo test -p twydo-gateway`.
- [ ] **Step 3: Implement** the interfaces above. Bump `PROTOCOL` to 5.
- [ ] **Step 4: Run.** `cargo test -p twydo-daemon` and `cargo test -p twydo-gateway` → pass.
- [ ] **Step 5: Bless and check the schema** as in Task 1, Step 5.
- [ ] **Step 6: Document.**
  - `docs/protocol.md`: add `dashboard` to the view list, and a short paragraph listing its
    sections, the precedence, the upcoming filter/order/cap, the always-present day sections,
    `open_count`, and that it is not in `views.list`.
  - `docs/gateway.md`: the display device reads `dashboard`. A gateway older than this release
    refuses it as invalid params.
  - Note: an upgraded gateway keeps serving existing views to phones unchanged. Unix-socket
    clients (TUI/CLI) must match the daemon's protocol exactly, as always. They ship in the same
    binary.
  - `python3 tools/check_links.py` passes.
- [ ] **Step 7: Full check.** `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` pass.
- [ ] **Step 8: Commit.** `feat(daemon): add a dashboard view for display devices`

### Task 3: Tablica — title measurement

**Files:**
- Modify: `Cargo.toml` (workspace dep `skrifa = "=0.48.0"`), `crates/homelab/Cargo.toml`
- Create: `crates/homelab/src/measure.rs` (+ `mod measure;` in `lib.rs`)

**Interfaces:**
- Produces:
  - `pub(crate) fn text_width(s: &str, font_px: f32, weight: f32) -> f32`: the sum of Inter
    advance widths at `font_px`. The location is set on the `wght` axis
    (`font.axes().location([("wght", weight)])`; Inter.ttf is variable). A char with no glyph
    counts as the width of `0`.
  - `pub(crate) fn lines(s: &str, font_px: f32, width: f32) -> u8`: `1` or `2`, weight 400.
    Greedy wrap on ASCII spaces into `width * (1.0 - MARGIN)`. Returns `2` when a second line
    is needed, including whenever any single word is wider than the line (the template breaks
    it anywhere).
  - `pub(crate) const MARGIN: f32 = 0.04;`
  - The font is loaded once (`LazyLock`) from
    `include_bytes!("../../../assets/fonts/Inter.ttf")`.

- [ ] **Step 1: Write failing unit tests** in `measure.rs`:
  - `wider_text_measures_wider`: `"WWW" > "iii"` at 21 px.
  - `width_scales_with_size`: 42 px ≈ 2× 21 px, within 0.5.
  - `bold_measures_wider`: `"18:00"` at weight 600 > at weight 400.
  - `short_title_is_one_line`: `"Zamówić kawę"`, 21, 375 → 1.
  - `long_title_is_two_lines`: an 80-char Polish sentence, 21, 375 → 2.
  - `unbreakable_word_counts_as_two_lines`: a 60-char URL → 2.
  - `margin_tips_near_edge_to_two`: a title measuring 0.98 × the width → 2.
- [ ] **Step 2: Run and see them fail.** `cargo test -p tablica-homelab measure` → unresolved
  module.
- [ ] **Step 3: Implement** with `skrifa::FontRef`, `charmap().map`, and
  `glyph_metrics(Size::new(font_px), &location).advance_width`.
- [ ] **Step 4: Run.** `cargo test -p tablica-homelab measure` → pass.
- [ ] **Step 5: Commit.** `feat(homelab): measure task titles with Inter's metrics`

### Task 4: Tablica — read the `dashboard` view

**Files:**
- Modify: `crates/homelab/src/twydo/mod.rs` (`ViewRow`, `TaskRow`, `TwydoSnapshot`, `assemble`,
  `TwydoError`)
- Modify: `crates/homelab/src/twydo/client.rs` (single request, fake gateway)
- Modify: `crates/homelab/src/test_support.rs` (`task`, `sample_twydo`),
  `crates/tablica/tests/process.rs` (it scripts the old three views)

**Interfaces:**
- Produces:
  - `TaskRow.due_date: Option<NaiveDate>` (serde default). `ViewRow.due_date` likewise.
  - `TwydoSnapshot.upcoming: Vec<TaskRow>`: the rows of `next7_days`, `next2_weeks`,
    `next30_days`, `future`, in received order.
  - `pub(crate) fn assemble(view: ViewsGetResult) -> TwydoSnapshot`: maps sections by `group`
    (`completed` only when `date == Some(today)`). Keeps the existing `depth == 0` and open-only
    filters and the uid dedupe as a guard.
  - `TwydoError::Incoherent` and the retry in `fetch_snapshot` are removed.
  - An error reply to the dashboard request with `data.kind == "invalid"` (both an old daemon,
    "unknown view", and an old gateway, code `-32000`, "invalid views.get params", send that
    kind) becomes
    `TwydoError::Protocol("twydo too old: needs the dashboard view (protocol 5)")`. Other errors
    stay `Rpc`.
  - `test_support::task(...)` keeps its signature and sets `due_date: None`. Add
    `pub fn task_on(uid: &str, title: &str, due_date: NaiveDate) -> TaskRow` for upcoming rows.
    `sample_twydo` gets `upcoming: vec![]`.

- [ ] **Step 1: Rewrite the tests.** In `twydo/mod.rs`, replace the multi-view `assemble`
  tests with single-view ones:
  - `assemble_maps_sections_to_fields` covers **all nine** keys: overdue, today, completed
    (today), tomorrow, day_after_tomorrow, and the four upcoming keys in order with `due_date`.
  - `assemble_skips_child_rows`, `completed_today_only`, `sync_attention_carries_headline`,
    `missing_today_falls_back_to_now`.
  - Drop the `incoherent_*` tests.

  In `client.rs` tests:
  - `sends_one_dashboard_request`: the fake gateway sees exactly `[(1, "dashboard")]`.
  - `old_gateway_is_reported_as_too_old`: the gateway replies
    `{"code": -32000, "message": "invalid views.get params", "data": {"kind": "invalid"}}` → the
    `Protocol` error above. Its `to_string()` contains `protocol 5` and not `invalid views.get`.
- [ ] **Step 2: Run and see them fail.** `cargo test -p tablica-homelab twydo` → failures.
- [ ] **Step 3: Implement** the interfaces above. `fetch_once` sends one frame
  (`id: 1, view: "dashboard"`) and waits for reply 1.
- [ ] **Step 4: Run.** `cargo test --workspace` → pass.
- [ ] **Step 5: Commit.** `feat(homelab): read tasks from Twydo's dashboard view`

### Task 5: Tablica — two-line rows, the two halves, empty Dziś

**Files:**
- Modify: `crates/homelab/src/tasks_view.rs`, `crates/homelab/src/view.rs` (pass the layout),
  `crates/homelab/src/text.rs`

**Interfaces:**
- Consumes: `measure::lines`, `measure::text_width` (Task 3).
- Produces (view model, serialized to the template):
  - `pub fn build_tasks(snapshot, now, full: bool) -> TaskColumn`. `view.rs` passes
    `full = true` when the right column is absent (the template's `.L.full`).
  - `Row { title, right, done, square, two_lines: bool }`
  - `Section { title, count, rows, more, empty, roomy: bool }`
  - `TaskColumn { date, note, overdue: Option<Section>, today: Option<Section>, empty_today: Option<EmptyToday>, days: Vec<Section>, top_px: u32 }`
    - `today`: Dziś, roomy. `None` in outage mode (snapshot from an earlier day), where `days`
      holds every remaining day, as today.
    - `top_px`: the height of the top block (Zaległe + Dziś). `0` in outage mode.
  - `EmptyToday { mug: bool }`. Set iff Dziś has no open rows and nothing completed today. The
    Dziś header stays (no count), with no `—` row.
  - `text::EMPTY_TODAY = "Możesz iść na kawę."`
  - Constants (Task 7 mirrors them in the template): `ROW_PX = 32`, `ROW2_PX = 56`,
    `ROOMY_PX = 40`, `ROOMY2_PX = 68`, `HEADER_PX = 32`, `MORE_PX = 24`, `NOTE_PX = 20`,
    `MUG_PX = 120`, `TITLE_FONT = 21.0`, `ROOMY_FONT = 23.0`, `LABEL_FONT = 17.0`,
    `LABEL_WEIGHT = 600.0`, `SPLIT_W = 403.0`, `FULL_W = 756.0`, `GAP = 10.0`,
    `LABEL_PAD = 8.0`, `BOX = 18.0`, `ROOMY_BOX = 22.0`.
  - `fn title_width(full: bool, roomy: bool, right: Option<&str>) -> f32` =
    `width − box − GAP − right.map_or(0, |r| GAP + LABEL_PAD + text_width(r, LABEL_FONT, LABEL_WEIGHT))`.

Fitting, normal mode. Let `avail = 404 − note`, where `note` is 0 or `NOTE_PX`. Re-run steps
1–2 whenever a note appears.
1. **Bottom.** Fit `days` (compact) into `max(avail − avail/2, bottom minimum)` with the existing
   rules: cut the longest day to one row, then to a bare `+N więcej`, summing real row heights.
   The bottom minimum is every day's header plus a bare `+N` (or `—`).
2. **Top budget.** `top_px = avail − bottom height`.
3. **Top**, in this order, stopping as soon as it fits:
   1. Cut Dziś from the end down to one row (completed rows are last, so they go first).
   2. Shrink Zaległe to one row.
   3. Drop Zaległe into the note (`+N zaległe`). If this adds a note, recompute from step 1.
   4. Cut Dziś to a bare `+N więcej`.

   For an empty Dziś, its body is the mug (`MUG_PX`) when header + mug fits after Zaległe has
   been through 3.1–3.2 above. Otherwise it is the text as one roomy row (40 px). If that still
   does not fit, step 3.3 applies. The body is reserved inside this fitting, never added after.
4. Zaległe rows are roomy, still capped at 3.

- [ ] **Step 1: Write/adjust failing tests** in `tasks_view.rs`:
  - `long_title_takes_two_lines`: a 90-char title in Dziś → `two_lines`, height 68.
  - `right_label_narrows_title`: for both `full` values, build a title by appending words until
    `lines(.., title_width(full, true, None))` is 1 and
    `lines(.., title_width(full, true, Some("18:00")))` is 2. The built row is `two_lines`.
  - `full_layout_fits_longer_titles`: the same 60-char title is two lines split, one line full.
  - `top_half_gets_at_least_half`: 1 Dziś row, 8 Jutro rows → `top_px >= 202`, bottom cut.
  - `top_grows_when_bottom_is_short`: 9 Dziś rows, 1 row on each other day →
    `top_px == 404 − bottom height` and > 202.
  - `overdue_rows_are_roomy`: `overdue.roomy`, row heights 40.
  - `dzis_keeps_a_row_before_zalegle_keeps_any`: a 200 px bottom (8+8 Jutro/day-after rows,
    budget via `build_with_budget`), one two-line Dziś row, 3 two-line Zaległe rows → Dziś
    keeps its row and Zaległe is in the note.
  - `empty_today_shows_mug`, `all_done_today_shows_rows_not_mug` (only completed rows →
    `empty_today == None`, count `1/1`).
  - `empty_today_with_tight_overdue_fits`: a stale note, a 192 px top, one two-line Zaległe row
    plus `+N` → no mug, the text row, and Zaległe moves to the note if needed.
    `column_px <= 404`.
  - Keep and update `overflow_*`, `heavy_load_fits_the_column`,
    `extreme_load_drops_overdue_into_note` (budget 200: the bottom takes its minimum),
    `shrinking_overdue_comes_before_hiding_day_rows` to the new heights. Keep the `+N` == hidden
    checks (`total_of`). Assert `column_px(&col) <= budget` in every fitting test.
  - Outage tests (`outage_*`): `today == None`, `top_px == 0`, titles unchanged.
- [ ] **Step 2: Run and see them fail.** `cargo test -p tablica-homelab tasks_view`.
- [ ] **Step 3: Implement** the model and fitting above. `column_px` sums both halves and the
  note.
- [ ] **Step 4: Run.** `cargo test -p tablica-homelab tasks_view` → pass.
  `cargo test --workspace` may fail only in render tests (the template is still old); Task 7
  fixes those.
- [ ] **Step 5: Commit.** `feat(homelab): two-line task rows, a roomy top half and an empty day`

### Task 6: Tablica — `Wkrótce`

**Files:**
- Modify: `crates/homelab/src/tasks_view.rs`, `crates/homelab/src/text.rs`

**Interfaces:**
- Consumes: `TwydoSnapshot.upcoming` (Task 4), the Task 5 fitting.
- Produces:
  - `text::UPCOMING_HEADER = "Wkrótce"`
  - `text::upcoming_date(d: NaiveDate, today: NaiveDate) -> String`: `abs_header(d)`
    (`pt. 04.12`) when `(d − today) < 7` days, else `dd_mm(d)` (`04.12`).
- Rule: in normal mode, when tomorrow and the day after both have no rows and `upcoming` is
  non-empty, `days` is one compact section titled `Wkrótce` with the upcoming rows
  (`right = upcoming_date(due_date, today)`, no time; rows without `due_date` are skipped).
  It is fitted to the bottom budget by cutting from the end with `+N więcej`. Without upcoming
  rows, the two empty day sections stay.

- [ ] **Step 1: Write failing tests:**
  - `wkrotce_replaces_two_empty_days`: titles `["Wkrótce"]`, right labels `pt. 04.12` and
    `15.12` for today 2026-11-30.
  - `wkrotce_needs_both_days_empty`: Jutro empty, the day after has a row → no Wkrótce.
  - `no_upcoming_keeps_empty_days`.
  - `wkrotce_overflow_counts_hidden`.
  - `outage_never_uses_wkrotce_or_mug`.
  - In `text.rs`: `upcoming_date_forms`.
- [ ] **Step 2: Run and see them fail.** `cargo test -p tablica-homelab`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** `cargo test -p tablica-homelab` → pass, except render tests (Task 7).
- [ ] **Step 5: Commit.** `feat(homelab): show upcoming tasks when the next two days are empty`

### Task 7: Tablica — template, render tests, screenshots, docs

**Files:**
- Modify: `crates/homelab/templates/homelab.html`
- Create: `crates/homelab/templates/icons/coffee.svg`
- Modify: `crates/homelab/src/render_tests.rs`, `crates/homelab/src/test_support.rs`
  (sample states if needed), `docs/images/homelab-*.png`, `README.md` (alt text if the calm
  screenshot's content changes)
- Modify: `docs/superpowers/specs/2026-11-29-homelab-dashboard-design.md`: a short note at the
  left-column section pointing to the 2026-11-30 spec.

**Interfaces:**
- Consumes: the Task 5–6 view model and constants.
- Template rules:
  - When `tasks.today`, the top block is a flex column with `height: {{ tasks.top_px }}px`,
    holding Zaległe (if any), then Dziś.
  - `.t` gets `.l2` (two lines), and sections get `.roomy`. Heights must equal the `*_PX`
    constants. The title (`.ti`) gets `white-space: normal; overflow-wrap: anywhere;
    line-clamp: 2` with `line-height` 24 px (compact) / 28 px (roomy). Checkbox 18/22 px. The
    gaps and label padding/weight match the Task 5 constants.
  - Empty Dziś: the coffee SVG (black strokes, steam in `#555`) centred above `EMPTY_TODAY`, in
    a block exactly `MUG_PX` tall. When `mug` is false, a roomy grey row with the text.
  - Update the comment listing the mirrored heights and widths.

- [ ] **Step 1: Add render tests.** Each finds a row's box from the known constants and
  inspects the PNG:
  - `near_threshold_titles_render_as_measured`: in both split and full layouts, a labeled row
    whose title measures just under one line, and one just over. The one-line row has no ink in
    its second-line band. The two-line row has title ink in its second-line band. Neither has
    ink between the title box's right edge and the label.
  - `oversized_word_breaks_inside_its_box`: a 60-char URL title has ink on both lines and none
    to the right of the title box.
  - `empty_today_renders_mug`: ink in the mug box, and the text present in the HTML.
  - `wkrotce_renders`.
  - Add the new states to `write_previews` (`empty-today`, `upcoming`, `long-titles`).
  - `worst_case_fits` stays and must pass.
- [ ] **Step 2: Run and see them fail.** `cargo test -p tablica-homelab render`.
- [ ] **Step 3: Update the template and add the SVG.**
- [ ] **Step 4: Run everything.** `cargo test --workspace` and
  `cargo clippy --workspace --all-targets -- -D warnings` → pass, including
  `embedded_and_dir_templates_match`.
- [ ] **Step 5: Look at the previews.** Open each `target/preview/homelab-*-2bit.png`. Check
  that no row is clipped, the mug is crisp, and two-line titles break where expected. Copy the
  README screenshots as the README describes (around line 236).
- [ ] **Step 6: Commit.** `feat(homelab): render roomy task rows, the coffee mug and Wkrótce`,
  then `docs: refresh homelab screenshots`.

## Deviations from the spec

- The spec says an old daemon's refusal shows the existing problem card. Twydo fetch failures
  don't raise cards: they make tasks go stale, and the error shows in logs and diagnostics. The
  plan makes the error message itself say what to do (Task 4). No new card.
- The spec counted every open section in `open_count`. The plan excludes upcoming rows, and the
  spec is updated to match.
- The bottom half may exceed its half only to fit its own minimum (headers and bare `+N`
  lines). That case only arises with very small test budgets.

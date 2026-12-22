# Homelab board: info rows Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show areas at info level as quiet grey rows on the calm board: under the big ✓ when nothing is wrong, at the end of "Do sprawdzenia" otherwise.

**Architecture:** `calm::unfitted` collects info areas into their own `Vec<Item>` instead of the fine-areas list. It decides the footer first, from the whole board (figures, NAS row, problem items). If the footer is `AllOk`, the info items become `Board::notes`, drawn under a smaller ✓; otherwise they are appended after the sorted problems in `check.items` (creating the list if only figures or the NAS row had a problem). `height`/`fit` count and trim them; the template draws `Look::Info` rows grey with an `info.svg` mark.

**Tech Stack:** Rust, minijinja templates, takumi renderer (2-bit PNG), existing helpers in `render_tests.rs`, `board_view/calm/tests.rs`, `test_support.rs`.

**Spec:** `docs/superpowers/specs/2026-12-22-homelab-info-rows-design.md`

## Global Constraints

- Polish copy only through `text::pl`; a reason with no translation passes through as today.
- Every template size is mirrored by a constant at the top of `board_view/calm.rs`, and the CSS comment names it.
- Info is never drawn black or bold, never with ⚠.
- Backups never make an info row (`synology::quiet_info`); spare WANs at info stay unlisted; figures unchanged.
- No real names, hosts or counts in tests, docs or fixtures (public repo).
- `calm_synology()` has updates at `Level::Info` (the everyday state). Tests that need no info use a new `all_ok_synology()`; realistic render tests keep the sample.

## Review Focus

- More info rows than fit under the ✓, at the real `COLUMN_PX`: the last give way behind one "+N więcej"; the ✓ block stays. (Task 2 `five_notes_fit_the_column`, Task 3 `notes_overflow_stays_in_column`.)
- A problem only in a figure or the NAS row (WAN down, hot NAS) plus info: no ✓, a "Do sprawdzenia" list holding the info rows. (Task 2 `figure_problem_lists_info`.)
- Info next to missing data: order error, warn, missing data, info. (Task 2 `info_rows_close_the_list`.)
- Storage at info (scrub): an info row "Miejsce"; the NAS row keeps its bar and no mark. (Task 2 `storage_scrub_is_an_info_row`.)
- No info at all: the board is as today: 56px tick, no rule. (Task 3 `calm_has_no_rules` on the all-ok fixture, `all_ok_without_notes_has_no_notes_block`.)

---

### Task 1: Translate a data scrub

**Files:**
- Modify: `crates/homelab/src/text.rs` (`pl::nas_problem`, storage/disks branch, ~line 389)
- Test: `crates/homelab/src/text.rs` (`source_messages_preserve_identifiers` table, ~line 480)

**Interfaces:**
- Produces: `pl::nas_problem(pl::STORAGE, "pool p1 scrubbing 12% (volume_1)") == "pula p1: sprawdzanie 12% (volume_1)"`; `"pool p1 scrubbing (volume_1)"` → `"pula p1: sprawdzanie (volume_1)"`.

- [ ] **Step 1:** Add both cases to the `source_messages_preserve_identifiers` table.
- [ ] **Step 2:** Run `cargo test -p tablica-homelab text::tests`; expect FAIL (English back).
- [ ] **Step 3:** In the storage/disks branch, peel a trailing ` N%` token off the status line before the `rsplit_once(' ')` status match and append it after the label; add `"scrubbing" => "sprawdzanie"`.
- [ ] **Step 4:** Run `cargo test -p tablica-homelab`; expect PASS.
- [ ] **Step 5:** Commit `feat(homelab): translate a NAS data scrub`.

### Task 2: Info items on the board model

**Files:**
- Modify: `crates/homelab/src/board_view/calm.rs`
- Modify: `crates/homelab/src/board_view.rs` (`Look::mark`: `Look::Info => ""`; check no other view prints an info mark)
- Modify: `crates/homelab/src/test_support.rs` (add `all_ok_synology(now)`: `calm_synology` with updates at `Level::Ok`, `behind == 0`, all checked)
- Test: `crates/homelab/src/board_view/calm/tests.rs`

**Interfaces:**
- Produces: `Board { notes: Vec<Item>, notes_more: Option<String>, .. }` (serialized; the notes block shows when either is non-empty).
- Constants: `ALL_OK_PX: u32 = 82` (tick 44 + gap 6 + title 32), `ALL_OK_CHECKED_PX: u32 = 26` (gap 6 + checked line 20, only when `checked` is non-empty), `NOTES_HEAD_PX: u32 = 13` (margin 8 + rule 1 + padding 4).
- `height(b)`: today's figures + NAS + list + ok line, plus, when the notes block shows, `ALL_OK_PX + ALL_OK_CHECKED_PX (if checked) + NOTES_HEAD_PX + ITEM_PX * notes.len() + MORE_PX (if notes_more)`. Without notes the big ✓ still adds 0.
- `fit`: ok line first (as today); then `notes` popped from the end, `notes_more = text::more(hidden)`, stopping when `notes` is empty; then check items as today (info items are last there, so they go first).
- An info `Item`: `look: Look::Info`, `mark: ""`, value = first part of `row.note` split on `pl::PROBLEM_SEP`, else `row.value` (updates: `pl::behind(n)` or the unchecked note, as `updates_row` builds it).

- [ ] **Step 1: Write the failing tests** (on `all_ok_synology` unless stated)
  - Replace `info_areas_not_listed` with `info_area_is_a_quiet_note`: disks at info `["volume_1 repairing"]` → `check == None`, footer `AllOk` whose `checked` lacks "dyski", `notes == [Item { look: Info, mark: "", label: pl::DISKS, value: pl::nas_problem(pl::DISKS, "volume_1 repairing") }]`.
  - `storage_scrub_is_an_info_row`: volumes at info `["pool p1 scrubbing 12% (volume_1)"]` → one note, label `pl::STORAGE`, value `"pula p1: sprawdzanie 12% (volume_1)"`; `nas.mark == None`, `nas.bar_pct` unchanged.
  - `updates_info_row_uses_counts`: on `calm_synology` → one note `pl::UPDATES` whose value equals what `updates_row` shows (`pl::behind` of the fixture's count).
  - `devices_in_progress_are_a_note`: one `InProgress`, devices `Level::Info`, no offline/pending → note `pl::DEVICES`, value `"1"`.
  - `info_rows_close_the_list`: containers at warn, a stale UniFi, disks at info → `check.items` looks `[Warn, Nodata, Info]`, `count == 3`, `notes` empty.
  - `figure_problem_lists_info`: primary WAN disconnected, disks at info, no other items → footer not `AllOk`, `check.items == [the info item]`, `notes` empty.
  - `five_notes_fit_the_column`: storage, disks, containers, updates at info plus devices in progress → after `build`, `height(&b) <= COLUMN_PX`, `notes.len() + hidden == 5`, `notes_more == Some(text::more(hidden))`, `hidden >= 1`.
- [ ] **Step 2:** Run `cargo test -p tablica-homelab board_view::calm`; expect FAIL to compile (`notes` missing).
- [ ] **Step 3: Implement**
  - `Item::info(label, value)`; private `info_value(&Row) -> String` as above.
  - `nas()`: an info row (storage included) goes to a new `info: &mut Vec<Item>` parameter instead of `ok_areas`.
  - `network_items()`: devices with only `in_progress` and `d.level == Level::Info` push `Item::info(pl::DEVICES, n)` into `info`.
  - `unfitted()`: sort problems as today; compute the footer from figures, NAS, problem items and ok areas; if `AllOk`, `notes = info`; else append `info` to the items and build `check` if the combined list is non-empty.
  - Update existing calm tests that assumed the calm fixture's updates were fine (switch them to `all_ok_synology` or expect the note).
- [ ] **Step 4:** Run `cargo test -p tablica-homelab`; expect PASS.
- [ ] **Step 5:** Commit `feat(homelab): info areas as quiet rows on the board`.

### Task 3: Draw info rows

**Files:**
- Create: `crates/homelab/templates/icons/info.svg` (circled "i", 24×24 viewBox, `currentColor`, like `check.svg`)
- Modify: `crates/homelab/templates/homelab.html`
- Test: `crates/homelab/src/render_tests.rs`

**Interfaces:**
- Consumes: `right.notes`, `right.notes_more`, `Item.look == "info"`, the Task 2 constants.

- [ ] **Step 1: Write the failing tests**
  - Point `calm_screen()` (used by `calm_has_no_rules` and friends) at `all_ok_synology`, and add `info_screen()` (the sample, plus a storage scrub) to `write_previews` as `"info"`.
  - `info_rows_are_quiet`: render `info_screen`; for each note's 36px band: the mark cell (first 18px) has ink, the label and value regions have grey ink and no black (`0`) pixel; the ✓ block above the rule has black ink; one #aaa rule run spans the column above the first note.
  - `info_row_in_list_is_quiet`: a warn area plus an info area; the info band has no black pixel, the warn band has.
  - `notes_overflow_stays_in_column`: the five-info-area board; the "+N więcej" row's ink ends above `BOARD_TOP + COLUMN_PX`.
  - `all_ok_without_notes_has_no_notes_block`: render HTML of `calm_screen()`; it has no `class="notes"` and no `allok small`.
- [ ] **Step 2:** Run `cargo test -p tablica-homelab render_tests`; expect FAIL.
- [ ] **Step 3: Implement in the template**
  - With notes: `.allok.small` (tick 44px, gap 6); then `<div class="notes">` (`margin-top: 8px; border-top: 1px solid #aaa; padding-top: 4px; flex-shrink: 0`), one `.ci.info` per note, `.more` for `notes_more`.
  - `.ci.info { color: #555; } .ci.info .lb, .ci.info .v { font-weight: 500; }`; `.ci .mk svg { width: 18px; height: 18px; }`; the mark cell includes `icons/info.svg` when `i.look == "info"`, else `i.mark`. The same row in `.chk`.
  - Extend the `.R` CSS comment with ALL_OK_PX, ALL_OK_CHECKED_PX and NOTES_HEAD_PX.
- [ ] **Step 4:** Run `cargo test --workspace` and `cargo clippy --workspace --all-targets`; expect PASS; look at `target/preview/homelab-info-2bit.png` and `homelab-calm-2bit.png`.
- [ ] **Step 5:** Commit `feat(homelab): draw info rows grey with an info mark`.

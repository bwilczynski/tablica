# Homelab Running Backup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show a running Hyper Backup as its own quiet info row on the homelab board.

**Architecture:** `map_status` moves synoctl's `running: …` line out of the backups area into a typed snapshot field; the calm board turns that field into an info item.

**Tech Stack:** Rust, synoctl library, minijinja templates (unchanged).

**Spec:** `docs/superpowers/specs/2026-12-23-homelab-running-backup-design.md`

## Global Constraints

- synoctl tag `v0.6.0`, in both dependency lines of `crates/homelab/Cargo.toml`.
- Row label "Kopia zapasowa"; value "w toku N%" or "w toku".
- `checking` stays hidden. No task names on the row, in fixtures only generic ones.

## Review Focus

- Another task in error: both rows show, the error's reasons without the running line (Tasks 1, 2).
- Several tasks running, even if only one reports progress: no percentage (Task 1).
- 0% is a percentage, not missing (Task 1).
- A `%` or brackets in a task name does not panic; a name ending in "(N%)" is the spec's accepted limit (Task 1).
- A snapshot cached before the change still loads (Task 1).

### Task 1: The running backup in the snapshot

**Files:** Modify `crates/homelab/Cargo.toml`, `Cargo.lock`, `crates/homelab/src/synology.rs` (tests included), `crates/homelab/src/test_support.rs`.

**Produces:** `pub struct RunningBackup { pub pct: Option<u8> }` and
`#[serde(default)] pub running_backup: Option<RunningBackup>` on `SynologySnapshot`.

- [ ] Bump synoctl; existing tests pass.
- [ ] Tests: `running_backup_leaves_the_area` (fixture API, task running at 42: `pct == Some(42)`, area `Ok`, no problems), `running_backup_beside_an_error` (area `Error`, only the error line), `running_backup_percentage` (table over the line's shapes, each beside a `checking` line, which stays as the area's quiet reason), `old_cache_has_no_running_backup`. They fail to compile.
- [ ] Implement `fn take_running(area: &mut Option<AreaState>) -> Option<RunningBackup>`: removes the `running: ` line; the percentage is a closing `(N%)`, 0 to 100, when the line has no ", ".
- [ ] Tests pass; commit.

### Task 2: The row

**Files:** Modify `crates/homelab/src/text.rs`, `crates/homelab/src/board_view/calm.rs`, `calm/tests.rs`, `README.md`.

**Consumes:** `SynologySnapshot::running_backup`. **Produces:** `pl::BACKUP`, `pl::in_progress(pct: Option<u8>) -> String`.

- [ ] Tests: `running_backup_is_a_note` (big ✓, one note "Kopia zapasowa" / "w toku 4%", "kopie" not among the fine areas), `running_backup_beside_a_failed_one` (error item first, info item last, count 2), `stale_nas_has_no_running_backup` (a failed poll: no backup row, only the stale NAS item), and `pl::in_progress` for `Some(4)`, `Some(0)`, `None`. They fail.
- [ ] Implement in `calm::nas`; mention the row in the README's info sentence.
- [ ] Lint and all tests pass; look at a rendered preview; commit.

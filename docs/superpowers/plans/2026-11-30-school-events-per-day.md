# School Events Per Day Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show Librus school events only for the featured day (matched inline, unmatched appended after the lessons) and for the next-day summary (one compact line), dropping the multi-day "WYDARZENIA SZKOLNE" section.

**Architecture:** All selection and space budgeting happens in `build_kid` in `crates/family/src/view.rs`; the minijinja template `crates/family/templates/family.html` only renders the view. Lesson matching (`event_lesson`) is kept unchanged; `school_events_section`, `SchoolEvents`, `SchoolEventLine` and `KidCol.school_events` are deleted.

**Tech Stack:** Rust, minijinja templates rendered to 800×480 PNG, `cargo test`.

**Spec:** `docs/superpowers/specs/2026-11-30-school-events-per-day-design.md`

## Global Constraints

- Only events dated on the featured day or on the summary day are ever shown; nothing further ahead.
- Summary events only when the summary day is in the future (before `switch_at`); after `switch_at` the summary (today) has no events.
- Featured day = today: all of today's events stay until the switch (no "already passed" filter).
- Unmatched row text: `title · subject` (subject only when present); time `pl::hm(start)` or empty.
- Featured/summary days are chosen exactly as today (`build_kid`): before `switch_at` featured = today if it has lessons else first future school day, summary = next school day after featured; from `switch_at` inclusive featured = first future school day, summary = today only if today has lessons (no events).
- Summary event line (up to 2 physical lines, events before subjects): every event of that day (matched included), each `title · subject` plus ` HH:MM` when timed, joined with `", "`.
- Overflow copy: `pl::more(n)` ("+N więcej").
- Template row heights are mirrored by the `*_PX` constants in `view.rs`; keep them in sync.

## Review Focus

- Featured day with only matched events: no separator, no empty block (Task 1 `matched_only_day_has_no_separator_rows`).
- Event on a weekend / non-school day between featured day and next school day (Friday morning → Monday summary): must not appear (Task 1 `friday_morning_summary_shows_monday_events_only`).
- Many unmatched events on a full day: "+N więcej", summary dropped, nothing overflows the 370px column (Task 1 `unmatched_overflow_collapses_to_more_and_drops_summary`, `separator_budget_matches_more_only_and_no_room`; Task 2 `day_events_overflow_render_fits_size_limit`).
- Event time already passed today but before `switch_at` still shown; at exactly `switch_at` a later-today event is shown nowhere (Task 1 `todays_events_stay_until_the_switch`).
- Holiday/weekend morning (no lessons today): today's events hidden, featured and summary days are the next two school days (Task 1 `no_lessons_today_uses_the_next_two_school_days`).
- Ambiguous match (two candidate lessons) falls into the unmatched rows, not lost (Task 1 updated `school_events_use_lesson_numbers_and_leave_ambiguous_matches_separate`).

---

### Task 1: View model and selection rules

**Files:**
- Modify: `crates/family/src/view.rs` (structs ~L102-147, constants L35-43, `build_kid` L514-614, `featured_timetable_height`, delete `school_events_section` L676-723, tests module)
- Modify: `crates/family/src/text/pl.rs` (delete `SCHOOL_EVENTS_HEADING`)

**Interfaces:**
- Produces (serialized to the template):
  - `Featured { title: String, lessons: Vec<LessonLine>, events: Vec<DayEventLine>, more: Option<String> }` — `events`/`more` are the unmatched rows of the featured day.
  - `DayEventLine { time: String, title: String }`
  - `Summary { title, subjects, subject_line_limit: u32, events: Option<String>, event_line_limit: u32 }`
  - `KidCol` loses `school_events`; keeps `compact_lessons`, `school_calendar_note`.
- Constants: delete `SCHOOL_EVENT_PX`, `SCHOOL_SECTION_PX`, `SCHOOL_MORE_PX`; add `DAY_EVENT_PX: u32 = 22` (the template pins `.sev` to `height: 22px`, border-box, and resets the reused `.hr` padding-top to 0), `DAY_EVENTS_SEP_PX: u32 = 1` (2px top border, -1px margin), `DAY_EVENTS_MORE_PX: u32 = 15` (template keeps a scoped `margin-top: 0` on the overflow line). Summary event and subject lines both use `NOTE_PX` (15) per line; `event_line_limit` max 2.

Rules inside `build_kid`:
- `featured_events`: events with `date == featured_day`; each either annotates its matched lesson (`event_lesson`, as today) or goes to unmatched. Sort unmatched by `start` (`None` first).
- `compact_lessons = any lesson annotated || !unmatched.is_empty()` (summary-day events never compact the table).
- Budget: `remaining = CALENDAR_PX.saturating_sub(featured_timetable_height(&kid))`; optional blocks use `checked_sub` (as the current code does). Unmatched rows: `available = remaining.checked_sub(DAY_EVENTS_SEP_PX)`; all fit → all; otherwise `visible = (available - DAY_EVENTS_MORE_PX) / DAY_EVENT_PX` (checked) and `more = pl::more(hidden)`, `visible` may be 0 (more-only); if separator + more-line do not fit, show nothing and budget nothing. The separator is rendered and budgeted iff `!events.is_empty() || more.is_some()`. Subtract used height.
- Summary (before switch only, so summary day > today): `events` = all events with `date == summary_day`, sorted by `start`, formatted per Global Constraints, `None` when empty. After `SUMMARY_PX`, `lines = space / NOTE_PX`; `event_line_limit = min(2, lines)` when events exist; `subject_line_limit = lines - event_line_limit`; set `subjects = None` when its limit is 0; drop the summary only when `SUMMARY_PX` does not fit, or it has events/subjects but `lines == 0`.

- [ ] **Step 1: Replace the school-event tests** in the `tests` module (use `standard_tt()`: Wed 25 Matematyka 8:00/WF 13:40, Thu 26 Fizyka 8:55/Chemia 12:45, Fri 27 Muzyka, Mon 30 Plastyka; `switch_at` 18:00). A helper `ev(date, title, subject: Option<&str>, start: Option<NaiveTime>) -> SchoolEvent` with `id: None, lesson_number: None`.

```rust
#[test] fn unmatched_events_of_the_featured_day_follow_the_lessons() {
    // events: Sprawdzian/matematyka 25th; Zebranie z rodzicami 25th 17:00;
    // Egzamin/"Nie ma takiej lekcji" 25th; Kartkówka/Chemia 26th;
    // Wczorajsze spotkanie 24th; Dzień otwarty 27th 11:00
    let kid = build_one(warsaw(2026, 11, 25, 7, 0), &tt);
    let dump = format!("{kid:?}");
    let f = kid.featured.as_ref().unwrap();
    assert_eq!(f.lessons[0].events.as_deref(), Some("Sprawdzian"));
    assert_eq!(f.events, vec![
        DayEventLine { time: "".into(), title: "Egzamin · Nie ma takiej lekcji".into() },
        DayEventLine { time: "17:00".into(), title: "Zebranie z rodzicami".into() },
    ]);
    assert_eq!(f.more, None);
    assert_eq!(kid.summary.as_ref().unwrap().events.as_deref(), Some("Kartkówka · Chemia"));
    assert!(!dump.contains("Dzień otwarty") && !dump.contains("Wczorajsze"));
}
#[test] fn evening_features_tomorrow_and_today_summary_has_no_events() {
    // same tt at 19:00: lessons[1].events == Some("Kartkówka"), f.events empty,
    // summary title starts "Dziś", summary.events == None, no "Zebranie" anywhere
}
#[test] fn matched_only_day_has_no_separator_rows() {
    // only Sprawdzian/matematyka on 25th → f.events.is_empty(), f.more == None
}
#[test] fn todays_events_stay_until_the_switch() {
    // Zebranie 25th 17:00, now 17:30 → still in f.events
    // Zebranie 25th 19:00, now 18:00 (switch, inclusive) → appears nowhere
}
#[test] fn no_lessons_today_uses_the_next_two_school_days() {
    // kid_tt: 25th no entry, 26th Fizyka, 27th Muzyka; events "A" 25th, "B" 26th (unmatched), "C" 27th
    // 7:00 → featured 26th with f.events == ["B"], summary 27th events == Some("C"), "A" nowhere
    // 18:00 → featured 26th, kid.summary None
}
#[test] fn separator_budget_matches_more_only_and_no_room() {
    // fill the column with lessons so that exactly SEP + MORE fits → f.events empty, f.more == Some(pl::more(n))
    // one lesson more (or a stale note) so not even that fits → f.events empty, f.more None
}
#[test] fn friday_morning_summary_shows_monday_events_only() {
    // now Fri 27 7:00; events: Sat 28 "Kiermasz", Mon 30 "Wycieczka" 8:00
    // summary title starts "pon.", summary.events == Some("Wycieczka 8:00"),
    // "Kiermasz" appears nowhere
}
#[test] fn unmatched_overflow_collapses_to_more_and_drops_summary() {
    // 9 lessons 8..17 on 25th, Fizyka on 26th, stale (fetched_at -2 days),
    // school_calendar_failed, 10 unmatched "Zebranie {n}" on 25th
    // → kid.summary None, f.more.is_some(), f.events.len() >= 1
    //   and f.more == Some(pl::more(10 - f.events.len()))
}
#[test] fn summary_events_take_lines_before_subjects() {
    // 10 lessons on 25th + stale note: 370-33-260-15-27 = 35 → 2 lines;
    // 26th has 3 subjects and an event → event_line_limit == 2, subjects == None
    // 9 lessons, no note: 76 → 5 lines → event_line_limit == 2, subject_line_limit == 3
}
```

Keep and adapt: `secondary_subjects_wrap_into_the_remaining_space` (expected limits unchanged — no events), `inline_assessments_count_against_the_secondary_day_in_morning_and_evening` (replace `school_events.is_none()` with `featured.events.is_empty()`), `school_events_use_lesson_numbers_and_leave_ambiguous_matches_separate` (assert "Sprawdzian" and "Konsultacje" are in `featured.events` titles). Delete `school_events_follow_the_featured_lesson_and_keep_meetings_separate` and `school_events_and_stale_notes_take_priority_over_a_second_day`.

- [ ] **Step 2: Run** `cargo test -p tablica-family view::` . Expected: compile errors on `DayEventLine`, `Featured.events`, `Summary.events`.

- [ ] **Step 3: Implement** the structs, constants and rules above in `view.rs`; delete `school_events_section`, `SchoolEvents`, `SchoolEventLine`, `pl::SCHOOL_EVENTS_HEADING`. A helper `fn event_label(event: &SchoolEvent) -> String` builds `title · subject`.

- [ ] **Step 4: Run** `cargo test -p tablica-family view::` — all PASS. (Render tests may fail until Task 2; that is expected only for template-dependent assertions.)

- [ ] **Step 5: Commit** `fix: limit school events to the featured and next school day`.

### Task 2: Template, render tests, previews and screenshots

**Files:**
- Modify: `crates/family/templates/family.html`
- Modify: `crates/family/src/render_tests.rs` (`family_preview`, `school_events_view`, `secondary_subject_lines_respect_the_rendered_limit`)
- Modify: `docs/images/family-morning.png`, `docs/images/family-evening.png`, `README.md` (alt text L7, L30)

**Interfaces:**
- Consumes: Task 1 `Featured.events`, `Featured.more`, `DayEventLine`, `Summary.events`, `Summary.event_line_limit`.

- [ ] **Step 1: Template.** Delete the `kid.school_events` block and `.school-event*`/`.school-heading`/`.school-more` CSS. After the lesson loop: if `kid.featured.events or kid.featured.more` (same rule as the view's budget), a `<div class="sep">` (`border-top: 2px solid #000; margin-top: -1px; flex-shrink: 0`) then per event `<div class="sev"><div class="hr">{{ ev.time }}</div><div class="ttl">{{ ev.title }}</div></div>` (`.sev`: flex, `height: 22px; padding: 2px 4px; font-size: 13px; line-height: 17px; border-bottom: 1px solid #000; flex-shrink: 0`; `.sev .hr { padding-top: 0; }`), then `kid.featured.more` as `<div class="more day-events-more">` (`margin-top: 0; line-height: 15px; font-size: 12px`). In the summary, after subjects: `<div class="small" style="font-weight:700; line-height:15px; line-clamp: {{ kid.summary.event_line_limit }}; overflow:hidden; flex-shrink:0">{{ kid.summary.events }}</div>`. Match the approved mockup (spec "Approved mockup").

- [ ] **Step 2: Render data.** `family_preview`: Kid 1 = Sprawdzian · Ułamki/Matematyka on 25th, Kartkówka · Budowa atomu/Chemia on 26th; Kid 2 = Zebranie z rodzicami 25th 17:00 (unmatched, shows a separator in the morning), Wyjście do teatru 26th (no subject), Dzień otwarty 27th (never shown). `school_events_view`: keep worst case, move "Dzień otwarty" to 26th so the summary line is exercised. `secondary_subject_lines_respect_the_rendered_limit`: keep, pointing at a kid whose summary has subjects. Add `day_events_overflow_view()`: worst-case inputs, stale timetable, `school_calendar_failed`, 10 unmatched events on 25th for Kid 1; add test `day_events_overflow_render_fits_size_limit` (800×480, ≤ `MAX_PNG_BYTES`, view has `more.is_some()`) and a `family-day-events-overflow-2bit` job in `write_previews`.

- [ ] **Step 3: Run** `cargo test -p tablica-family` — all PASS, including `worst_case_family_render_fits_size_limit` and `embedded_and_dir_templates_match`.

- [ ] **Step 4: Look at previews.** `cargo test write_previews`; read `target/preview/family-morning-2bit.png`, `family-evening-2bit.png`, `family-school-events-2bit.png`, `family-day-events-overflow-2bit.png`, `family-morning-1bit.png`. Check: nothing cut at the column bottom (overflow preview: "+N więcej" and both notes fully visible), separator only on Kid 2 morning, Kid 1 morning summary shows "Kartkówka · Budowa atomu · Chemia", evening summaries have no event line. Fix `*_PX` constants if the measured heights differ.

- [ ] **Step 5: Screenshots.** Copy `family-morning-2bit.png` → `docs/images/family-morning.png`, `family-evening-2bit.png` → `docs/images/family-evening.png`; update the README alt texts to describe the new layout.

- [ ] **Step 6: Run** `cargo clippy --all-targets -- -D warnings` and `cargo test` — clean.

- [ ] **Step 7: Commit** `fix: render school events after the day's lessons` (template, render tests, images, README).

# Homelab task list: roomier Dziś, two-line titles, upcoming fallback

Status: draft for review. Extends the left column of
[the homelab dashboard design](2026-11-29-homelab-dashboard-design.md). Touches two repos:
tablica and Twydo.

## Why

The task column looks cramped when there is a lot to do and empty when there is little. Long
titles are cut to one line, so they can't be read from across the room. Today's tasks look the
same as tomorrow's. On a quiet day the whole column is three headers and three `—`.

## What the owner asked for

1. A task title can take **two lines**.
2. **Dziś takes about half** of the column. Its rows are **roomier**. When Dziś has nothing, it
   shows a **funny illustration** that says there is nothing to do today.
3. **The rest of the column** is for the coming days: Jutro and the day after. If **both** are
   empty, it shows **upcoming tasks** instead, so the screen never looks empty.
4. Twydo gets a **dedicated `dashboard` view**, so tablica makes one request instead of
   several. **No fallback** for older daemons: tablica and Twydo are upgraded together.

## Goals, non-goals, anti-goals

- **Goals:** every title readable in up to two lines. A Dziś section you notice first. A column
  that is never blank. One Twydo request per poll.
- **Non-goals:** changing the right column, the stale/cold-start rules, or which tasks Twydo
  counts as today/overdue. No list names or colours on rows (unchanged).
- **Anti-goals:**
  - Tablica re-deriving Twydo's date logic. It still shows what the phone shows.
  - Rows that overflow or clip mid-line. Every row is drawn whole, or hidden behind `+N więcej`.
  - The `+N` counts disagreeing with what is actually hidden.

## Approaches considered (data source)

- **A. New `dashboard` view in Twydo. Chosen by the owner.** One `views.get` returns every
  section the column needs, from one daemon state. Tablica drops the coherence check across
  three results and the dedupe logic, and never downloads the whole task list. Costs a change
  in both repos and a coordinated upgrade.
- **B. A fourth request (`all`) from tablica.** Only one repo changes, but every poll pulls all
  open tasks (about 500) to show a few rows, and tablica keeps all the merging. Rejected.
- **No fallback:** an older daemon refuses `dashboard` as an unknown view. Tablica treats that
  like any other Twydo failure (stale tasks, then a problem card). The owner upgrades both.

## Part 1: Twydo `dashboard` view

A new `ViewName::Dashboard` (`"dashboard"` on the wire) in `views.get`. It is built by the
daemon in `server/views.rs` from the same published snapshot and clock as every other view, by
composing the existing core views. **No new core date logic.**

Sections, in this order, each a normal `ViewSection` with existing `SectionKey`s:

| Section | Source | Rows |
|---|---|---|
| `overdue` | `View::Today`'s `overdue` group | open, as today |
| `today` | `View::Next3Days`'s `today` group | open |
| `completed` (`date` = today) | `View::Done`'s group for today | completed today |
| `tomorrow` | `View::Next3Days`'s `tomorrow` group | open |
| `day_after_tomorrow` | `View::Next3Days`'s `day_after_tomorrow` group | open |
| `next7_days` / `next2_weeks` / `next30_days` / `future` | `View::All`'s groups of those keys | open, top level only, **with a due date after the day after tomorrow**, **at most 10 rows in total** across these sections, in All's order |

- **Machine-readable due date** (*my call*). `ViewRow` gains an optional `due_date`
  (`YYYY-MM-DD`, the due date in the configured timezone, no time), sent in every view, not
  just the dashboard. `due` (relative English text) stays as it is. Without this, tablica would
  have to turn `"Fri"` back into a date, which is re-deriving Twydo's date logic. Adding it to
  every view keeps one row shape.
- **Upcoming filter** (*my call*). All's `future` group also holds tasks with a future start,
  whatever their due date. The dashboard keeps only upcoming rows whose due date is after the
  day after tomorrow, which drops undated tasks and tasks due sooner. Those already appear in
  their own day, or are not "coming up" in a useful sense.

- **Precedence**, as tablica does today: completed > overdue > day section. A uid already
  placed is not repeated. Twydo now does this dedupe, not tablica.
- **Top level only.** The dashboard view drops child rows (`depth > 0`), since the display
  never draws them. That keeps the result small.
- **Empty sections are still sent** for `today`, `tomorrow` and `day_after_tomorrow`, so a
  client can tell "empty" from "missing". Others are omitted when empty.
- The upcoming sections are always sent when they have rows. Tablica decides whether to show
  them. The cap keeps the result small.
- `title` is `"Dashboard"`, `capture` is the default list (as for other non-Today views),
  `open_count` counts the open rows in `overdue`, `today`, `tomorrow` and `day_after_tomorrow`;
  upcoming rows are not counted. `sync` and `reminders` as for every view.
- The `display` role already allows `views.get`, so no permission change.
- Not in the sidebar (`views.list`), and not in the TUI.
- **Upcoming order:** All's order, first 10, not re-sorted by date. A future-start task due inside
  the window sits in `future`, after the dated groups, as on the phone.
- **Protocol:** `view` is an open enum. An upgraded gateway keeps serving existing views to
  phones unchanged. A gateway or daemon without this view refuses it as invalid params.
  Unix-socket clients must match the daemon's protocol exactly, as always. Bump `PROTOCOL` to 5
  so tablica can name the generation it needs in its error. Regenerate the OpenRPC schema
  (`schema/tdo.openrpc.json`). Update `docs/protocol.md` and `docs/gateway.md`.
- **Tests:** in the daemon's view tests: section order, dedupe precedence, the 10-row cap,
  children dropped, empty day sections present, the upcoming due-date filter, and `due_date`
  on rows of an ordinary view.

## Part 2: tablica

### Data

- `TwydoSnapshot` gains `upcoming: Vec<TaskRow>` (the rows of the four upcoming sections,
  in order), and `TaskRow` gains `due_date: Option<NaiveDate>`. Everything else keeps its shape.
- A matched old stack (old gateway and old daemon) refuses the unknown view as invalid params,
  error kind `invalid`. Tablica keeps only the kind, so it treats `invalid` on `views.get` as
  "Twydo needs protocol ≥ 5". A mixed stack whose hello fails may instead surface as a closed
  connection; generic closes are not mapped to a version error.
- The client sends **one** `views.get {view: "dashboard"}` per poll. `assemble` maps sections to
  fields by key and keeps the `completed`-dated-today filter. The three-view coherence check and
  `TwydoError::Incoherent` go away.
- A refusal of the view (error kind `invalid`, from an old daemon or an old gateway) becomes an
  error that says Twydo needs updating (protocol 5). Like any Twydo failure, it makes the tasks go
  stale and shows in logs and diagnostics. There is no problem card for it.

### Layout (left column, 404 px under the date)

```
┌──────────────────────────────┐
│ Poniedziałek, 30 listopada   │  date (unchanged)
├──────────────────────────────┤
│ ZALEGŁE                    2 │  ┐
│ ○ Oddać książki      wczoraj │  │
│ DZIŚ                     1/4 │  │ top half: ~202 px or more
│ ○ Zadzwonić do hydraulika    │  │ roomy rows: 23 px text,
│   w sprawie pieca      18:00 │  │ two lines when needed
│ ○ Wystawić fakturę           │  │
│ ● ̶Z̶a̶p̶ł̶a̶c̶i̶ć̶ ̶r̶a̶c̶h̶u̶n̶e̶k̶       │  ┘
│ JUTRO                        │  ┐
│ ○ Kupić filtry do wody       │  │ bottom half
│ WTOREK                       │  │ compact rows (as today),
│ ○ Przegląd auta        09:00 │  ┘ two lines when needed
└──────────────────────────────┘
```

- **Top half = Zaległe + Dziś.** It gets **at least half** (202 px). *My call:* if the bottom
  half needs less than its half, the top half takes the spare height, so Dziś is not cut while
  space sits unused. The bottom half never takes space from the top.
- **Roomy rows (Zaległe and Dziś):** about 23 px text, a bigger checkbox, and more vertical
  padding. A one-line row is about 40 px, a two-line row about 68 px. Zaległe rows are the same
  height as Dziś rows (owner's decision). Zaległe stays capped at 3 rows. The builder tunes the
  numbers and mirrors them in the `*_PX` constants.
- **Bottom half = Jutro + day after**, compact rows as today (21 px text) with two-line wrap.
  A one-line row is 32 px, a two-line row about 56 px. One day empty → its header and `—` as
  today.
- **Both days empty → `Wkrótce`.** The two day sections are replaced by one section titled
  `Wkrótce`, listing upcoming tasks (compact rows) until the bottom half is full, then
  `+N więcej` for the rest of the (capped) list. The right side of each row shows the task's
  `due_date`: `pt. 04.12` within a week of today, `04.12` beyond. Date only, no time. If there
  are no upcoming tasks either, the two day headers with `—` stay as today.
- **The stale note** (and Zaległe pushed into it) comes off the 404 px **before** the split.
  The top half's minimum is half of what is left.
- **During an outage through midnight** (snapshot from an earlier day, absolute headers):
  *my call*, the column falls back to today's single fitted list. No halves, no roomy rows, no
  illustration, no `Wkrótce`, but titles still wrap to two lines. The existing outage tests
  keep their meaning.

### Two-line titles

- A title wraps at word boundaries to **at most two lines**. A longer title ends the second
  line with `…` (CSS `line-clamp: 2`, which Takumi supports, as the family template uses).
- **Fitting needs real heights.** `tasks_view.rs` decides which rows fit by adding up fixed row
  heights. Now a row's height depends on whether its title wraps. Tablica measures each title
  with the **Inter font's advance widths** (via `skrifa`, already in the dependency tree through
  Takumi) at the row's font size and text width, and breaks greedily on spaces, like the
  renderer. A one-line or two-line decision is all it needs.
- To absorb small differences from the renderer, the measured width uses a **safety margin of a
  few percent**. A title close to the edge counts as two lines. This wastes a little space at
  worst and never clips.
- The text width is the row width minus the checkbox, the gap, and the right-hand time label
  when present. The builder derives it from the template's CSS and keeps it next to the other
  mirrored constants.
- A render test covers one title that measures just under one line and one just over, so a
  drift between measuring and rendering shows up.

### Empty Dziś: the illustration

- When Dziś has no open rows **and** nothing completed today, the top half shows an
  illustration with a line of text, centred in the space that Zaległe leaves.
- A quiet IT nod (owner's decision): a **steaming coffee mug** with the text
  **"Możesz iść na kawę."** underneath. Nothing else. Inline SVG, black strokes on white, only
  the four greys, so it stays sharp on the e-ink panel.
- When everything for today is **done** (completed today, no open rows), Dziś shows its
  completed rows as now. The illustration is only for a day with nothing on it.
- The header stays (`DZIŚ`, no count) above the illustration.

### Overflow, top half

Same idea as now, but within the half:

1. Hide completed rows first (they are last).
2. Then cut Dziś's open rows from the end, ending with `+N więcej`, keeping at least one row.
3. Then shrink Zaległe to one row, then to the note (as today).

The bottom half is fitted on its own with the existing "cut the longest day first" rule.

### Tests

- View-model tests: the top half gets at least 202 px. It grows when the bottom half needs less.
  The `Wkrótce` fallback appears only when both days are empty. Two-line titles change the fit.
  The empty-Dziś flag is set only when Dziś has neither open nor completed rows. The `+N` counts
  match what is hidden.
- Render tests (existing harness): the empty-Dziś illustration, the `Wkrótce` fallback, a
  two-line title, and a heavy day. Refresh the README screenshots.
- Twydo client tests switch to the single `dashboard` request.

## Left to the builder

- Exact pixel sizes, paddings and the SVG drawing, within the sizes above.
- The safety margin's exact value.
- How to organise the font-measurement code (a small module in `homelab`, loading the same
  `assets/fonts/Inter.ttf` that `core` embeds).
- Implementation order across the two repos. Twydo must be released (or run from source)
  before tablica's change can be checked against it.

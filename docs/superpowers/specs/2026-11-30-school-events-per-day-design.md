# School events per day in the family timetable

## Intent

Librus school calendar events ("wydarzenia szkolne") must be tied to the day
they happen. The first implementation (a6bf3d8) listed upcoming events from
many days ahead (even more than a week) in a separate "WYDARZENIA SZKOLNE"
section, which is not what the family wants to see on the board. What matters:
what happens at school on the featured day, plus a heads-up about the next
school day (e.g. a test tomorrow).

## Goals

- **Featured day table** (today before `switch_at`, next school day after):
  - Events matched to a lesson stay inline under that lesson (existing
    `event_lesson` matching is kept unchanged).
  - Unmatched events of **that day only** are appended after the last lesson:
    a 2px separator, then one row per event in the lesson-row layout: time
    column (event start, blank if none) and bold "title · subject" (subject
    only when present).
  - No separator when the day has no unmatched events (or none fit at all).
  - When the featured day is today, all of today's events stay visible until
    the switch time (no hiding of events whose time has passed).
- **Next-day summary** (only before `switch_at`, i.e. when the summary day is
  in the future):
  - A compact bold event line (up to two lines, ellipsized beyond) under the
    subject list with **all** events of that day, matched ones included,
    joined with ", "; each formatted "title · subject" plus " HH:MM" when
    there is a start time.
- Which days are featured/summarized is unchanged: before `switch_at` the
  featured day is today if it has lessons, otherwise the first future school
  day, and the summary is the school day after the featured one. From
  `switch_at` (inclusive) the featured day is the first future school day and
  the summary is today (only if today has lessons) — with no events.
- "Following day" means the next school day the summary already shows
  (Friday morning → Monday). Events on non-school days are never shown.

## Non-goals / removed

- The "WYDARZENIA SZKOLNE" section, its heading constant, and any listing of
  events beyond the featured day and the next school day.

## Space budget

- Featured-day unmatched rows come before the summary. If they do not fit, the
  last visible row becomes "+N więcej".
- In the summary, the event line gets up to two lines before the subject
  list; subjects are clamped first (approved trade-off: on a full day the
  subject list may lose its line to the events).
- Compact lesson rows are used when the featured day has events (inline or
  appended); summary-only events do not compact the table.
- Kept as is: the
  "Wydarzenia szkolne nieodświeżone" note, the stale-timetable note.

## Approaches

Only one sensible way: keep matching in `crates/family/src/view.rs`
(`build_kid`) and change where unmatched events go. Patching the old
multi-day section would keep logic built for the wrong model, so
`school_events_section` and its view types are replaced, not adapted.

## Approved mockup

Morning: Kid 1 has "Sprawdzian · Ułamki" under Matematyka, no separator, and
summary "czw. · 8:55–13:30 / Fizyka, Chemia, Geografia / **Kartkówka ·
Chemia**". Kid 2 has a separator and a "17:00 Zebranie z rodzicami" row;
Friday's events are not shown anywhere.

## Left to the builder

- Exact CSS and `*_PX` height constants (keep them mirrored with the template).
- Test restructuring; refresh `docs/images/family-*.png` the same way the
  previous commit did.

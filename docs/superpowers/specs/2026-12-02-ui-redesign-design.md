# UI redesign: one look for both dashboards (Direction B + dithered greys)

Mockups: `2026-12-02-ui-redesign-mockup.html` (all four directions, browser-drawn).
Device renders: `2026-12-02-ui-redesign-renders/index.html` (every direction through
tablica's own renderer, 2-bit and 1-bit, pixel-exact). The chosen screens are the
"Direction B" family screen and the two "Direction B + dithered greys" homelab screens.

## Why

The family and homelab dashboards were designed at different times and look like two
products: the family screen has a grey-filled header and grey day bars with heavy black
rules; the homelab screen has no header, its weather lives in the right column and
changes shape between the calm and problem states. The goal is one modern, consistent
visual language across both, inspired by TRMNL's showcases, without losing information
or making the screens harder to read at a glance.

## Goals

- Both dashboards share one frame and one set of building blocks (below).
- The same header on both: date on the left, current weather on the right.
- Lighter structure: thin grey rules instead of heavy black ones, no muddy #aaa fills
  behind text.
- Black keeps one meaning across both screens: act now (overdue, outage, substitution).
- Two dot-pattern greys (dithering) for light fills where a box needs separation
  without an outline.
- README screenshots refreshed to the new look.

## Non-goals

- No new data sources or new information. Every item on today's screens stays; only
  the forecast's condition word becomes an icon.
- The diagnostics screen (`crates/core/templates/diag.html`) keeps its look. It can
  adopt the building blocks later.
- No change to the image pipeline (quantizer, PNG encoding). Dithering is done in CSS.
- No 1-bit-specific design. All devices run 2-bit; at 1-bit the light dot patterns turn
  white (they are built from #aaa), which is accepted.

## Anti-goals

- Anything that makes the screen less readable from across a room: no smaller key text
  (task titles, lesson subjects, event titles keep at least today's size).
- Grey text on a dot pattern: it speckles on the device (seen in the renders). Text on
  a dithered fill is always black.
- Losing rows to the redesign on a busy day beyond what the header costs (see
  Constraints): fewer visible tasks or lessons than today is a regression to call out.

## Constraints

- 800×480, four greys only (#000, #555, #aaa, #fff), Inter, rendered by Takumi 2.22.1.
- PNG ≤ 90 KB. The dithered renders measure 10–13 KB.
- Layout heights are mirrored in Rust and must stay equal to the templates:
  `crates/family/src/view.rs` (`CALENDAR_PX`, `SECTION_PX`, `DAY_PX`, `EVENT_PX`,
  `FOCUS_PX`, `LESSON_PX`, `SUMMARY_PX`, …) and `crates/homelab/src/tasks_view.rs`
  (`COLUMN_PX`, `HEADER_PX`, `ROW_PX`, …, `SPLIT_W`, `FULL_W`). The pixel tests in
  both `render_tests.rs` files depend on them (`COL_X`, `COL_Y`, `R_LEFT`, `R_RIGHT`).
- The homelab task column gets shorter: today the date takes 40px inside the left
  column; the shared header takes about 69px across the full width. Expect roughly
  one row fewer in the task column on a busy day (the mockup's calm screen dropped the
  "Wtorek" section). This is the accepted cost of B.

## Approaches considered

| Direction | What it is | Trade-off |
|---|---|---|
| A, Panels | White rounded panels on a black frame; date and weather in a black bar along the bottom. | Most TRMNL-like and gains ~24px height, but heavy ink and a bigger change. |
| A + dither | A with a charcoal dot-pattern frame and light dotted fills. | Softer than A; texture is visible up close. |
| B, Open | White header on top, open columns, thin grey rules. | Calm, close to today's layout; costs the task column about one row. |
| **B + dither (chosen)** | B, with dotted fills on the forecast tiles and warning cards. | Keeps B's calm while adding TRMNL's texture where boxes need separation. |

Chosen by the user after comparing device renders of all four.

## The design

### Shared building blocks

Defined once and used by both templates (see Builder notes for how).

- **Header** (66px + 3px black bottom rule, white): date left, 30px weight 800, weekday
  black and the rest #555 ("Środa," + "25 listopada"). Weather right: icon 40px, temp
  36px weight 800, then two lines: condition 15px bold, detail 12px #555. The stale or
  unavailable note replaces the detail line.
- **Section label**: 12px weight 800 uppercase, letter-spacing .08em, 2px black rule
  under it; an optional count on the right, 13px weight 700 #555. Overdue variant:
  black bar with white text and a white count, rounded 6px.
- **Tag (pill)**: rounded 5px, 18px tall, 11px weight 800. Outlined (1.5px black) for
  information ("Sprawdzian", footer chips at 22px/13px), black-filled for "act now"
  ("zast.", the overdue day "pt", the kid's featured-day range at 22px/13px).
- **Item bar**: a 4px rounded bar left of an item. Black for the featured day's
  calendar events and a featured-day school event after the last lesson; #aaa for
  later days' events.
- **Row rule**: 1px #aaa between list rows. Heavy black rules remain only under
  section labels and the header.
- **Dot-pattern fills** (2×2 tiles, pixel-exact, `image-rendering: pixelated`):
  - `d1` light, about 92% white: one #aaa pixel and three #fff.
  - `d2` medium, about 83% white: #aaa and #fff in a checkerboard.
- **Numbers** use tabular figures where the font allows.

### Family dashboard

- Shared header. The weather detail adopts homelab's compact format
  ("↑6° ↓1° · deszcz 30% od 15:00"; evening: "jutro: ↑3° ↓−1° · śnieg").
- Columns divided by 2px #aaa vertical rules, no fills. Calendar column 276px, kid
  columns share the rest.
- **Calendar**: "Dzisiaj"/"Jutro" section label with the event count; events as items
  with a black bar, title 15px bold, time 13px right, location 12px #555 below.
  "Następne dni" section; each day as a small #555 uppercase label over a 1px #aaa
  rule (replacing the grey bands); its events with #aaa bars. "+N więcej" unchanged.
- **Kid column**: kid name 17px weight 800 on the left, the featured day's title as a
  black pill on the right ("Dziś 8:00–14:25" / "Jutro 8:55–13:30"), then a 2px black
  rule. Lessons: time 13px #555 in a 40px column, subject 16px weight 500, #aaa rules;
  cancelled = struck through and #555; substitution = black "zast." pill; lesson
  events on a second line as an outlined pill (event kind) plus #555 detail text.
  Featured-day school events after lessons: item bar + time + bold title.
- **Next-day summary**: a box with a 2px #aaa outline, radius 8, pinned to the column
  bottom: title bold + range #555 on one line, subjects 12px #555, events 12px bold.
  (Plain B; the family screen gets no dithering.)

### Homelab dashboard

- Shared header with the current weather in both states. The right column no longer
  draws weather itself: the big calm-state weather block and the problem-state compact
  weather line both go.
- Left task column 450px, right column 350px, 2px #aaa rule between. Full-width task
  column when there is no right column, as today.
- **Tasks**: section labels as above, overdue label black. Rows keep today's metrics
  (compact and roomy, one or two lines); the overdue day label becomes a black pill;
  checkbox, done, "+N więcej", empty-day mug and stale note behave as today.
- **Calm right column**: "Prognoza" label, three forecast tiles filled with `d1`, no
  outline, radius 8: day 12px uppercase, condition icon 30px, high in bold and low in
  weight 500, both black. Then "Homelab" label and the status rows: check icon, label,
  value right, #aaa rules; the disk bar becomes a rounded track with a rounded fill;
  the quiet alarm row stays #555.
- **Problem right column**: cards at radius 10. Outage: black with white text and
  icon. Warning: `d2` fill, no outline, black headline, detail and icon. No data:
  #555 fill with white text, as today. Footer chips become outlined pills at the
  column bottom.

### Placeholder

The homelab placeholder (whole screen message) is unchanged.

## Builder notes (decided here, as the designer's calls)

- **Sharing the building blocks (user's decision)**: written once, in core, and
  included by both dashboards; no copies. Core owns two shared templates:
  - a styles partial with the tokens and building blocks (header, label, pill, item
    bar, row rule, dot tiles), which each dashboard template includes inside its
    `<style>`;
  - a header partial that renders the shared header from a `header` value in the
    view context, together with the weather icons it needs.
  Core registers them into every dashboard's environment, next to the dashboard's own
  bundle, and both dashboards' templates `{% include %}` them. Each dashboard template
  keeps only its own layout rules.
- **Template directories (`--templates`)**: kept working, not designed for. When a
  shared template isn't in the directory, the loader falls back to core's built-in
  copy, so a directory holding only a dashboard's own template still renders. (The
  user doesn't use this feature; removing it is a separate decision, out of scope.)
- **Header data**: one `Header` view type in core (date split into weekday and rest,
  weather temp/icon/condition/detail/note), used by both dashboards' views. Homelab's
  calm and compact weather structs fold into it plus the forecast tiles.
- **Weather icons**: the family and homelab crates carry identical copies of the
  weather icon SVGs today; they move to core with the header partial. Homelab's own
  status icons (warn, error, clock, coffee) stay in homelab.
- **Forecast icons**: each forecast day carries an icon name from the same set the
  header uses; the condition word is dropped from the tile.
- **Section counts on the calendar**: the featured section shows its event count.
- **Heights**: every `*_PX` constant and test anchor is recomputed from the new CSS,
  and each constant's doc comment keeps saying which CSS rule it mirrors.
- **Screenshots**: regenerate `docs/images/*.png` from the preview tests once the
  templates settle.

## Left to the builder

- Exact paddings and gaps where the mockup and the height budget disagree; the budget
  wins, as long as the key text sizes above hold.
- Whether the evening family state needs any tweak beyond swapping titles (check it
  in the preview renders).

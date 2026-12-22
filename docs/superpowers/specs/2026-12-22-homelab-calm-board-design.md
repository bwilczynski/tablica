# Homelab right pane: a calmer status board

Mockups: the "Homelab status board, calmer" design canvas (private to the owner), rows
"C, wyśrodkowane · wszystko OK" and "C, wyśrodkowane · problemy". They are HTML
approximations at the pane's real size (350×412), not renders from tablica's engine.

## Why

The right pane is too busy at a glance: small notes everywhere (beside each section
label, under each tile, on second lines), too many borders (tile boxes, the strip box,
dividers under every row), and too many separate elements (a ✓ on every row, three lines
per tile). The board should say "all fine" or "these three things need you" from across
the room, and show the few numbers worth glancing at.

## Goals

- Three network figures at the top, no boxes: internet, Wi-Fi, LAN. Each is the
  existing icon (`templates/icons/wan|wifi|lan.svg`) on the same line as a big number,
  with one small label under both; the three are centred in their thirds.
  - Internet: latency, the number with a small "ms". Label "internet".
  - Wi-Fi: client count. Label "klientów" (plural form as today).
  - LAN: wired client count. Label "klientów".
- One NAS row under the figures: "NAS", the storage bar and the used percentage.
- A "Do sprawdzenia" section listing only what needs attention, one line per item, the
  worst first, with no second lines. It is absent when nothing needs attention.
- When nothing needs attention, the space below the NAS row holds a large ✓ and
  "Wszystko działa", with a small grey line under it naming what was checked.
- When some things need attention, one grey "✓ … działają" line at the bottom names the
  areas that are fine.

## Non-goals

- The left (task) column and the shared header: unchanged.
- Data collection: no new requests, no new fields from `unifictl`/`synoctl`/Pi-hole.
- Showing every value the board shows today (see Dropped).

## Anti-goals

- Boxes, divider lines or per-row ✓ marks creeping back.
- A problem that is real but nowhere on the board.
- Stale data that looks live.
- Anything clipped without an ellipsis, or spilling past the pane.

## Approaches

Considered with mockups of a calm and a problem state each:

- **A. Only what's wrong.** No numbers when all is fine; problems one line each. Rejected:
  loses the figures worth glancing at (latency, clients, disk space).
- **B. One flat list.** Tiles become rows; no boxes, dividers, notes or second lines.
  Rejected: still nine rows of equal weight, so a problem doesn't stand out much more than
  today.
- **C. Big figures and a "to check" list (chosen).** Keeps the glanceable numbers, lists
  only problems, folds the rest into one line. Refined in review: the figures became
  internet / Wi-Fi / LAN with icons on the left of each number, centred; the NAS space
  moved to its own row; an all-fine state got the large ✓.

## The design

```
 🌐 NN ms   ᯤ NN      ⧉ NN         (icons left of the number, each figure centred)
 internet   klientów  klientów
 NAS               [██████░░] NN%

            ( ✓ )
       Wszystko działa
 kontenery · kopie · aktualizacje · DNS
```

```
┌──────────┐
│🌐 awaria │ ᯤ NN      ⧉ NN
│→ <WAN>   │ N słabych ⚠ problem
└──────────┘
 ⚠ NAS                NN°C · NN%
 DO SPRAWDZENIA                  N
 ▓✕ Kopie zapasowe       <task>▓   (black row)
 ⚠ Kontenery              NN/NN
 ⚠ Aktualizacje               N
 ✓ Dyski i DNS działają            (grey, at the bottom)
```

### Network figures

- Each figure takes its level from the same source as today's tile.
- **Ok:** number and grey label as above.
- **Info / warn:** the label turns black and bold and carries the short reason today's
  tile foot carries ("N słabych", "problem", "N przerw"); warn prefixes it with ⚠.
- **Error:** the figure becomes a black block, slightly wider than the other two, with a
  smaller word ("awaria") and the foot text ("→ <spare WAN>", "od N h", "problem").
- **No data:** "–" (the existing `pl::DASH`) with label "brak danych", grey.
- The WAN figure's number is latency, not availability. Availability moves to the WAN's
  "Do sprawdzenia" row when the WAN is weak (my call: availability matters only when it
  drops).

### NAS row

- "NAS", the storage bar, the used percentage. Look follows storage's level.
- When the NAS reports a temperature warning, the row gains ⚠ and the temperature before
  the percentage ("NN°C · NN%"). The normal temperature is not shown.

### "Do sprawdzenia"

- A section label (the existing `.lbl` style) with the item count on the right.
- One row per area at warn or error, worst first, then in today's order. Error rows are
  black, as today; warn rows carry ⚠ and a bold label.
- Areas that can appear: Disks, Containers, Backups, Updates (NAS), DNS, Twydo sync, and
  the network items today's strip carries (my call: the strip goes; a failing spare WAN
  becomes a row named after it, offline/pending devices one row "Urządzenia" with the
  count). Storage problems show on the NAS row, not as a list row.
- A row's value is today's first-line value; where that's empty (DNS, Twydo) it is the
  first problem text, ellipsized. No second lines.
- ~~**Info** areas are not listed.~~ Superseded: info areas get quiet rows, see
  [2026-12-22-homelab-info-rows-design.md](2026-12-22-homelab-info-rows-design.md).
- When the list does not fit, the last rows give way to one "+N więcej" row (my call;
  reuses `text::more`).

### Bottom line

- With nothing listed: the large ✓ block, centred in the space left.
- With something listed: "✓ <areas> działają", grey, bottom of the pane, naming the
  configured areas that are ok or info (Polish list joining, "i" before the last). Left
  out when no area is ok, or when the list needs the room.

### Stale and missing data

- Today a failing source shows "stan na HH:MM" beside its section label. Labels have no
  notes now, so (my call): a stale or never-fetched UniFi or NAS is itself a "Do
  sprawdzenia" item, "Sieć" or "NAS", valued "stan na HH:MM" or "brak danych", look nodata
  (grey), and its figures or NAS row show "–".
- Pi-hole keeps today's rule: a failing Pi-hole is the finding, an error item "DNS" valued
  "Pi-hole nie odpowiada"; a never-fetched Pi-hole is a nodata item "DNS".
- The large ✓ never shows while any item is listed, stale ones included.

### Unconfigured sources

- No UniFi: no figures; the NAS row moves to the top.
- No Synology: no NAS row; DNS still appears in the list or the ✓ line.
- Nothing configured: the board is empty, as today.

### Dropped from today

The devices-online and alarm-count note, the NAS uptime and normal temperature, WAN
availability when healthy, WAN uptime, access point and switch counts, firmware status
("FW OK"), the "N zadania" style counts on ok rows, ok rows themselves, and all second
lines (e.g. the names of stopped containers).

## Left to the builder

- Exact pixel sizes, mirrored in `board_view.rs` constants and the template as today,
  and the new `fit` order.
- Struct shapes for the new model; `Tile`/`Strip`/`RowSection` may go.
- Updating `board_view/tests.rs`, `render_tests.rs` and the `docs/images` screenshots
  (from `cargo test write_previews`), and the README's alt text for them.

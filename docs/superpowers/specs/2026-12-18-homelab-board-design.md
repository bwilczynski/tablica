# Homelab right pane: one status board

> Superseded by `2026-12-22-homelab-calm-board-design.md`: the tiles, strip and NAS
> rows described here were replaced by the calm board.

Mockup: `2026-12-18-homelab-board-mockup.html` (v5; the chosen border is the dark gray
hairline, `#555` 1px). It is a fragment for the brainstorm frame, so open it through the
companion, or read it as markup.

## Why

The right pane spends a third of its height on a three-day forecast that the header already
summarises, and the homelab rows under it say little more than "✓". The pane should carry
more homelab state: how the Internet, Wi-Fi and wired network are doing, and what the NAS
is up to. When something breaks, the problem should show where that thing lives on the
screen, not replace the whole pane with cards.

## Goals

- Drop the forecast tiles from the right pane. The header's current weather stays.
- **Network**: three tiles, one each for WAN, Wi-Fi and wired, with an icon each.
- **NAS**: rows for storage, disks, containers, backups, updates; DNS (Pi-hole) stays as
  a row.
- Uptime where the status reports carry it: the WAN, and the NAS.
- One layout in every state. A problem changes its own tile or row; nothing switches to a
  separate card screen.
- Every value comes from `unifictl status` and `synoctl status` alone: tablica makes no
  other request to either controller.
- The right pane is in English. The header and the task column stay Polish.

## Non-goals

- Uptime of access points or switches (needs UniFi's device list: another request).
- Last or next backup run times (needs a per-task request in synoctl).
- Pi-hole statistics; anything already out of scope in the Pi-hole spec.
- Translating the header or the task column.
- Grafana dashboards and metrics: unchanged.

## Anti-goals

- Parsing synoctl's human-readable `summary` strings for numbers.
- Two looks for the right pane (calm board plus card screen).
- Any state where a value is clipped without an ellipsis, or a row spills past the pane.

## Approaches

- **A. One board, always (chosen).** The calm/problem split goes; every tile and row
  carries its own level and an optional detail line. Problems without a home of their own
  (offline UniFi devices, Twydo sync) use the space freed at the bottom. Card and chip code
  is deleted. One layout to fit and test.
- **B. Board when calm, card screen for heavy trouble.** Keeps today's card screen as a
  fallback for no-data or many simultaneous problems. Rejected: two looks, two code paths,
  two sets of fit tests, and the screen jumps between them.
- For the NAS numbers: **structured fields in synoctl's status (chosen)** vs. parsing its
  summary strings (rejected: breaks when wording changes) vs. keeping tablica's extra
  `list_containers`/`list_volumes` calls (rejected: the goal is status only).

## Layout (calm)

Right column as today: `flex: 1` beside the 450px task column, 12px 18px padding, ~313px
content width, 387px tall under the header.

```
NETWORK                       5/5 devices · ⚠ 3 alarms
┌──────────┐┌──────────┐┌──────────┐
│(globe)13 ms││(wifi) 3 APs││(lan) 2 sw.│
│ 99,98%   ││ 17 clients││ 9 clients │
│ up 12 days││ signal OK ││ firmware OK│
└──────────┘└──────────┘└──────────┘
NAS                            up 34 days · 41°C
✓ Storage              [██████░░]  73%
✓ Disks                         4 · 38°C
✓ Containers                       21/21
✓ Backups                        2 tasks
⚠ Updates                       2 behind
✓ DNS
```

- **Section labels** as today's `.lbl` (12px, 800, uppercase, 2px rule). The right side of
  the label is a quiet note (12px, 600, `#555`).
  - Network: `{online}/{total} devices`, then `⚠ {n} alarms` when alarms > 0
    (`alarm`/`alarms`). Either part is left out when unknown.
  - NAS: `up {uptime} · {temp}°C`; `no data` when synoctl cannot read the system.
- **Tiles**: three equal columns, 6px gap, `1px solid #555`, radius 8, padding 6px 7px.
  - Line 1: 22px icon + a 13px/700 label. WAN: latency (`13 ms`). Wi-Fi: `{n} APs`
    (`1 AP`). Wired: `{n} sw.`.
  - Line 2 (big, 22px/800): WAN availability `99,98%` (no "SLA" label; the decimal comma
    is kept as in the mockups, builder may switch to a point for English, see below).
    Wi-Fi and wired: client count with a 13px/600 `clients` suffix.
  - Line 3 (13px/500, `#555`, ellipsis): WAN `up {uptime}`; Wi-Fi `signal OK` or
    `{n} weak`; wired `firmware OK` or `{n} FW update(s)` (UniFi firmware updates, which
    cover all devices, shown on the wired tile as in the mockup).
- **Rows** as today's `.row` (18px, 33px high, `#aaa` divider), mark `✓`/`⚠`/`✗` (Inter has no `✕`) then
  label, value right-aligned bold, note in regular weight after ` · `.
  - Storage: today's bar plus percent of the fullest volume.
  - Disks: `{count}` · `{hottest}°C`.
  - Containers: `{running}/{total}`.
  - Backups: `{n} tasks` (`task`).
  - Updates: the look is synoctl's level; the counts give the text. `{n} behind` when
    containers are behind (synoctl rates that info); otherwise `{up}/{total}`, plus the
    plain note `{total - up} unchecked` when `up < total` (an Ok area stays Ok, not
    no-data). Unknown
    reads `? Updates ?`; warn and error carry their problems on the second line; no
    tracked containers (`total` 0) omits the row. The NAS updates row is new: today it is
    ignored.
  - DNS: bare `✓ DNS` as today.
- Uptime format: `{n} min`, `{n} h`, `{n} day(s)`; the largest unit only.

## States

Level → look, for tiles and rows alike:

| Level | Tile | Row |
|---|---|---|
| ok / idle | hairline `#555` | `✓`, plain |
| info | as ok; the note says what is happening (e.g. `upgrading`) | `⚠`, plain, note |
| warn | `2px dashed #000`, line 3 becomes the reason in black 700 | `⚠`, plain, value or note says why |
| error | black fill, white text, reason on line 3 | black fill, radius 6, `✗` |
| unknown / no data | `#555` fill, white text, `no data` (+ `as of {time}` when cached) | `?` mark, `#555` text |

Levels come from the libraries, unchanged: a stopped container is a warning (`⚠`, plain
row, names on line 2); black error rows are what the libraries call errors (dead
containers, failed backups, degraded or critically full volumes, failing disks). One kept
exception: routine backup `checking` (info) shows as `✓`, as today. Weak Wi-Fi clients and containers behind on updates are info.
The wired API gives no reason, so a failing wired tile reads `problem`.

A row with a list of names gets a **second line** (14px/600, indented under the label)
instead of cramming them after the value. The value stays on the right of line 1.
Example: `⚠ Containers … 19/21` / `stopped: immich, paperless`. Same for backups
(`failed: Cloud`), volumes, disks, and DNS (`blocking off`, `home zone missing: {name}`,
`Pi-hole not answering`).

Problems by source:

- **WAN** down: tile error; line 1 `offline`; line 2 availability; line 3
  `down {duration}`; with a second WAN connected, line 3 `via {other}` instead. Weak WAN
  (connected, warn/error): line 3 gives outages (`2 outages`), else `problem`. Past
  outages only (info): plain tile, line 3 `{n} outages`. Several WANs:
  the tile shows the first WAN in controller order that is not idle; a failing secondary
  WAN shows as a strip (below).
- **Wi-Fi**: weak clients are info: plain tile, line 3 `{n} weak` in black. A Wi-Fi
  subsystem warn/error: dashed/black tile, line 3 `problem`.
- **Wired** warn/error: dashed/black, line 3 the reason UniFi gives, else `problem`.
- **Devices** offline or pending: the Network label's count drops (`4/5 devices`), and a
  **strip** under the tiles names them: `offline: Garage AP, …` (warn = dashed, error =
  black, one line, ellipsis). Upgrading/provisioning: an info strip (`upgrading: …`).
- **NAS** system warning (temperature): the NAS label's temperature turns into a black tag.
- **Twydo sync** attention: a last row `⚠ Twydo sync` with its headline in the row's
  note on line 1 (ellipsized in the column), no second line.
- **Source unreadable** (UniFi or NAS failing, or never fetched): its tiles or rows all
  take the no-data look; the section label note shows `as of {time}` from the cache.
  A NAS never fetched shows all five rows, Updates included, as `?`.

Height budget: label 20 + tiles 92 + gap 12 + label 20 + 6 rows × 33 = 342 of 387. The
worst case adds a device strip (~26), two two-line rows (+2 × 20) and the Twydo row (33
plus 20): more than fits. Fixed priority when it does not fit: the strip goes first, then second lines from the
bottom up; rows themselves never drop. A dropped second line is not lost: its text moves
into that row's note (after an existing note, joined by ` · `), where line 1 ellipsizes
it, so the reason survives. The Twydo row has no second line (its headline is already
the note), so its height is one row, 33. The builder fits this with the existing measurement helpers (`measure.rs`) and a
worst-case render test, as for the task column.

## synoctl change (separate repo, released before tablica's change merges)

`StatusRow` gains typed data per area, the way `unifictl`'s `StatusArea` carries it. Shape
is the builder's call; it must expose, with no extra DSM requests (all come from calls
`status()` already makes):

- System: `uptime_seconds`, `temperature_c`, and whether the temperature warning is set.
- Volumes: per volume `id`, `status`, `used_bytes`, `total_bytes` (enough for the fullest
  volume's percent).
- Disks: count, hottest `temperature_c`.
- Containers: `running`, `total`. Names stay in `problems` (`stopped: a, b`), which
  tablica shows verbatim as a row's second line: display text, not parsed.
- Backups: task count (names likewise from `problems`).
- Updates: `behind`, `up_to_date`, `total` (and the existing problem text).

Existing verdicts, `summary`/`problems` strings and the CLI output stay as they are. New
release `v0.5.0` (breaking: `StatusRow` gains a field). tablica develops against the
synoctl branch revision and switches to the tag before its own change merges.

## tablica change

- `synology.rs`: read `status()` only; drop `list_containers` and `list_volumes`. The
  snapshot gains uptime, temperatures, disk count, backup task count and update counts.
  The Updates row needs synoctl's release lookups: tablica wires `HttpReleases` (GitHub/
  Codeberg, cached 6 h under tablica's cache dir, optional `github_token_secret` / `github_token_env`; a literal `github_token` in the
  config is refused) with sources
  from image labels. These are requests to release hosts, not to the NAS.
  Homelab snapshots are in memory only (`SourceCache::memory()`), so the shape change
  needs no cache migration. The release cache is a small on-disk cache under the
  dashboard's `data_dir` (`homelab/synoctl`).
- `unifi.rs`: also map WAN `uptime`, Wi-Fi `access_points`, wired `switches`, devices
  `online`/`total`.
- `health_view.rs`: replaced by a board view model: `network` (label note, three tiles,
  optional strip) and `nas` (label note, rows), plus the optional Twydo row. Cards, chips,
  `MAX_CARDS`, `more_cards` and counts go.
- `view.rs`/`weather_view.rs`: the forecast leaves the right column. Weather alone no
  longer earns a right column; the header keeps the current weather.
- `templates/homelab.html`: new tile, strip and two-line row styles; forecast and card
  styles removed. Icons: globe, Wi-Fi, network in `templates/icons/`.
- `text.rs`: an English block for the right pane, kept apart from the Polish strings.
  Polish right-pane strings that are no longer used are removed.
- Tests: `render_tests.rs` gains calm, each problem state, no-data, and a worst-case fit
  test; previews in `docs/images/` regenerated.

## Left to the builder

- Exact Rust shape of synoctl's typed status data.
- Decimal separator for the English pane (`99.98%` is the English norm; the mockups
  show `99,98%`). Builder's call: point.
- Icon artwork (24-unit line icons, 2px stroke, matching the mockup).
- Pluralisation helpers and uptime rounding details.

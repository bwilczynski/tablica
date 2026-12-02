# Actionable warnings

## Problem

Short Internet outages put a black `Internet: słabe łącze · 2 przerwy w 24h` card on the
homelab dashboard for up to 24 hours. unifictl rates a **connected** WAN `warn` for any
outage in the last 24h, availability under 99.9% or latency of 50 ms or more. None of
that can be acted on once the line is back. Error and warn cards also look the same.

## Rule

A verdict means, in both libraries:

- **error / warn**: wrong now, and the owner can do something about it. tablica shows a card.
- **info**: history, something in progress, or nothing to do. tablica marks the
  matching row `⚠`, with a short note where one fits. No card.

## unifictl (`src/service/status.rs`)

| Case | Before | After |
|---|---|---|
| WAN down, not since boot | error | error |
| Connected WAN, outages in 24h | warn | **info** |
| Connected WAN, availability < 99.9% after rounding to two decimals (99.899% is 99.90%: good) | warn | **info** |
| Connected WAN, latency 50–99 ms (fair) | warn | **info** |
| Connected WAN, latency ≥ 100 ms (poor) | warn | warn |
| `stat/health` `wan` / `www` warning or error | warn / error | unchanged |
| Devices offline | error | error |
| Device pending adoption | warn | warn |
| Devices upgrading / provisioning / adopting | warn | **info** |
| Poor Wi-Fi clients | warn | **info** |
| `stat/health` `wlan` / `lan` warning | warn | warn |
| Alarms in 24h | warn | **info** |
| Updates | info | info |

Notes:

- "Connected" is the gateway's interface up bit, which can stay up while the Internet
  behind it is gone. The controller's `wan`/`www` subsystem status is the only signal for
  that case, so it is never downgraded. Only unifictl's own history-based checks are.
- Latency is the controller's `uptime_stats` average over its `time_period`, not a live
  probe, so a `poor` warn can outlast the slow spell. Accepted: 100 ms average is rare
  and worth a look.
- `Verdict::worse` ranks `info` above `ok` and `idle` (and below `warn`), so combining an
  `ok` check with an `info` one keeps the `info`. `unknown` keeps its rank of 0.
- The devices row's JSON already separates `offline` and `transitioning` (with `state`),
  so tablica can tell pending from in-progress without a model change.

Breaking for scripts watching `warn`: minor release (v0.5.0). README, the status design
doc and tests are updated.

## synoctl (`src/service/status.rs`, `src/service/volumes.rs`)

| Case | Before | After |
|---|---|---|
| Volume or pool explicitly `degraded` | warn | **error** |
| Volume or pool in a state synoctl does not know | warn (as degraded) | warn (new `unknown` state) |
| Volume or pool repairing | warn | **info** |
| Everything else | unchanged | unchanged |

Notes:

- `VolumeStatus` gains an `Unknown` variant for unrecognised DSM states, so a new DSM
  word is never promoted to error.
- `synoctl status` exits 1 on a degraded volume, since the row is now `error`. The README
  says so, and a CLI test covers it.
- The volumes row lists its problems worst first (error, then warn, then info; traversal
  order within each), so a repairing pool never pushes a degraded or 95%-full volume out
  of a shortened line. A test mixes the three.
- Containers paused or stopped stay **warn**: the owner wants to react.

Minor release (v0.4.0). README table and tests are updated.

## tablica

### Levels

`Level` gains `Info`; `Verdict::Info` maps to it instead of `Ok`. Areas whose info is
never shown: UniFi `updates` and `alarms` (count rows already), synoctl `backups`
`checking` (a permanent state) and synoctl `updates` (unused). These stay `Ok`.

### Devices

`DevicesState` keeps `offline`, `pending` (state `pending`) and `in_progress`
(upgrading, provisioning, adopting) apart instead of one `names` list.

- Offline devices: error card `N urządzenia offline`, counting offline only.
- Pending, no offline: warn card `N do adopcji`, the names as detail.
- In progress only: info, Sieć note `1 aktualizuje` for upgrading, `1 w konfiguracji`
  otherwise (one count per kind, joined with ` · `).

### Rows and chips

An area at `info` gets `⚠` instead of `✓` on its row (calm) or chip (problem state), with
a note after the value:

| Row | Note |
|---|---|
| Internet | past outages `2 przerwy`; without any, availability `99,8%` (one decimal, so it never reads as 100%); latency stays the value |
| Sieć | `1 aktualizuje`, `1 w konfiguracji`, `2 słabe Wi-Fi` |
| NAS | none (no NAS area is info after the filter above) |
| Dysk | `odbudowa` |

- **Several WANs:** the value is still the first connected WAN's latency. A note about
  any other WAN is prefixed with its name (`Internet 2: 1 przerwa`). When a fair latency
  is all that explains another WAN's info, its latency is the note (`Internet 2: 62 ms`).
  With one non-idle WAN, the name is left out.
- **Width:** the note is fitted last. The label, the base value and the Dysk bar are
  laid out first, and the note is ellipsised into what is left (`.row .v` gets
  `overflow: hidden; text-overflow: ellipsis`). In the 306 px split column, the note
  may vanish entirely; the `⚠` alone still carries the meaning.
- **Missing data:** an unknown area keeps `?` and gets no note. A repair whose usage could not be read
  (the volume list failed) keeps `⚠` and `odbudowa`: the row shows `?` for the number,
  the chip `⚠ Dysk · odbudowa`. A WAN whose verdict is
  info with no field to explain it (none today) shows `⚠` with no note.

### Cards

Order stays: error, warn, no data; source order within each. At most 3, then `+N`.

| Kind | Background | Text (headline and detail) | Icon |
|---|---|---|---|
| error | `#000` | white | new `error.svg`: octagon with `!` |
| warn | `#aaa` | black | `warn.svg` triangle, drawn in black |
| no data | `#555` | white | `clock.svg` (unchanged) |

`Card.grey: bool` becomes `Card.kind: "error" | "warn" | "nodata"`. The icons use
`currentColor`, and `.prob .pd` inherits the card's colour instead of hard-coding white.

A render test covers a crowded split view (an error, a warn and a no-data card, plus
chips with `⚠`), quantised to the panel's four greys.

### Earlier spec

`2026-11-29-homelab-dashboard-design.md` gets "superseded by
2026-12-02-actionable-warnings-design.md" markers on: the Internet value and chip
visibility (lines 119–121), the problem-card style (223–224), the WAN cards (235–241),
the chip rule that folds ok/info/idle together (242–245) and "What counts as a problem".

## Rollout

1. unifictl: branch, change, test, PR (release v0.5.0 via release-plz on merge).
2. synoctl: branch, change, test, PR (release v0.4.0).
3. tablica (`feat/actionable-warnings`): bump both tags once released, then levels,
   devices, rows, cards, render tests and docs screenshots.

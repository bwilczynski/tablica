# Homelab dashboard: design

Date: 2026-11-29
Status: draft
Mockup: [`2026-11-29-homelab-dashboard-mockup.html`](2026-11-29-homelab-dashboard-mockup.html)

## Intent

The `office` TRMNL (800×480, 2-bit grey, refreshed every 15 minutes) shows the homelab
dashboard. Today that is a "Homelab: wkrótce" placeholder (`crates/homelab`). It sits at
the owner's desk. The screen should answer two questions at a glance:

1. **What do I have to do in the next few days?** These are Twydo tasks, shown as the phone
   shows them.
2. **Is anything in the homelab broken?** These are the UniFi network and the Synology NAS.

The answer to the second question is almost always "no". So the homelab half stays quiet
while everything works and gives the space to a large weather widget. When something
breaks, the weather shrinks and the problem takes its place. **The layout adapts to the
data.**

Compared with the family dashboard, this screen has bigger type, more air, bigger visuals
and fewer words.

## Goals

- Two columns. On the left, tasks (the main view, about 56% of the width). On the right,
  weather plus homelab health.
- The tasks match Twydo's **Next 3 Days** view on the phone. Two things are added:
  overdue tasks in a **Zaległe** section on top, and **tasks completed today**, greyed out
  and struck through, inside **Dziś**.
- The right column has two states:
  - **Calm:** a big weather block and one quiet row per homelab area.
  - **Problem:** weather drops to one line, each problem becomes a black card, and the
    healthy areas collapse into one line.
- The dashboard gets UniFi and Synology health from the `unifictl` and `synoctl` library
  code, so their ok/warn logic is not rewritten.
- When a source is down, the screen keeps its last good data and says how old it is. This
  matches the family dashboard.
- Polish on screen.

## Non-goals

- Any change to Twydo, `unifictl` or `synoctl` behaviour. Tablica is only a client.
- Interaction beyond what tablica already has (the diagnostics button stays as is).
- History, graphs or trends. Grafana has those.
- Showing every metric the CLIs know (ports, radios, per-disk temperatures). Only the
  summary goes on screen.

## Anti-goals (a failure even if it works)

- **Tablica reads Twydo's data directly**, through the vdir, its files, or CalDAV. Twydo's
  data is private to the Twydo container. Tablica only sees what the gateway's read-only
  `display` role hands out.
- **The task list disagrees with the phone**, for example a task in a different day, or
  an overdue task missing. Tablica must not re-derive Twydo's date logic.
- **Noise raises alarms.** UniFi alarms (mostly IPS), the Hyper Backup "checking" state (one target is off
  during the day by design) and pending updates must never produce a problem card.
- **A crowded screen.** If it reads like the family dashboard (lots of small text), it has
  failed.
- **Old data under today's labels.** A snapshot taken yesterday must never appear as
  today's Dziś, today's weather or today's forecast.

## Approaches considered

### Where task data comes from (the main decision)

- **A. Use `twydo-core` and read the vdir read-only.** Tablica mounts Twydo's `/data/vdir`
  and runs `twydo-core`'s own view code. The result matches the phone by construction.
  **Rejected:** another application would read Twydo's private data, and the two would be
  pinned to the same Twydo version.
- **B. Read the VTODOs from CalDAV directly**, like the family calendar reads ICS.
  **Rejected:** tablica would have to reimplement overdue/today/repeat/checklist rules and
  2Do's own fields. It would drift from the phone, and it also reads the data directly.
- **C. Ask the Twydo gateway as a paired read-only device. Chosen.** The gateway already
  has a `display` role. That role is limited to `views.get`, `views.list`, `tasks.get`,
  `events.subscribe` and `events.unsubscribe` and cannot write anything. It also already has server-to-server
  access: `POST /pair` returns the device key as JSON, and `/ws` accepts
  `Authorization: Bearer <key>` without the browser Origin check (`twydo-gateway`
  `http.rs`, `Via::Bearer`). `views.get` returns finished views (sections, rows, flags),
  computed by the daemon. Twydo needs no change, and access can be revoked with
  `tdo gateway revoke`.

### Homelab health

The library halves of `unifictl` and `synoctl`, as git dependencies (the owner's choice).
The Go `homelab-api` covers the same backends and was not considered further.

Both use blocking `reqwest`. Their API traits are `Sync` but not `Send`, and each
`Service` owns its boxed client. So a prepared service cannot be moved into a Tokio
`spawn_blocking` closure. Instead, **each poll builds the client and the service and uses
them inside one `spawn_blocking` closure**, then returns plain owned data. That costs a
login per poll (every 5 minutes), which is acceptable. A long-lived worker thread that
reuses the session is an optimisation the builder may choose instead.

- **unifictl:** `service::Service::new(Box::new(UnifiClient::new(&Config)?), history_days)`,
  then `Service::status(now_ms, &jiff::tz::TimeZone) -> Result<SiteStatus>`. It returns
  `Err` only when the device list or the network config cannot be read. Otherwise any
  area it cannot read comes back as an `unknown` row. Rows are structured (`wan`,
  `devices` with `offline`/`transitioning`, `wifi`/`wired` counts, `alarms` count,
  `updates` list) and carry no problem text. Known limits, accepted as they are: an
  optional check that fails can be left out silently, and a missing `stat/health`
  status counts as ok. The `alarms` count covers **all** high and very-high system-log
  events in 24 hours, not only IPS.
- **synoctl:** `service::Service::new(Box<dyn DsmApi>, TimeZone)`, then
  `Service::status(jiff::Timestamp) -> NasStatus`, which cannot fail: an area it cannot
  read becomes `unknown`. Rows hold a `verdict`, a `summary` string and `problems` strings.
  The numbers the screen needs (running/total containers, volume usage) come from the
  service's own list calls (containers, `list_volumes`), not from parsing `summary`.
  synoctl's `Config` also needs `timezone`, `auth_version` and `updates`. Tablica sets
  `updates` empty and keeps the default `NoReleases`, so no external release lookups are
  made. `status()` still runs its update path and lists the tracked containers. That is a
  local DSM call, and the cost is accepted. The `updates` area is not shown (see
  Aktualizacje below).
- **synoctl packages:** DSM may not have Hyper Backup or Container Manager installed. An
  area for a missing package is left out of `NasStatus`. Tablica draws no row and no
  card for it, and the NAS row then shows `✓` with no number.

The `status` modules are private in both crates, so the calls above go through
`service::Service`. If a needed call is not public, the builder makes the smallest
visibility change upstream. That is the one acceptable change to these crates.

### Right column behaviour

The owner was shown two mockups and picked **A**: status rows that become alert cards.
The alternative was **B**: a tile grid where a broken tile grows across the column. The
mockup file shows the chosen design.

## Layout (800×480)

See the mockup for the three reference states: everything works, something is wrong, and
a source cannot be reached. Four greys: `#000 #555 #aaa #fff`. Font: Inter, as in the
family dashboard.

### Left column: tasks (about 450 px)

> **Superseded in part.** The task column's layout (a roomy top half for Zaległe and Dziś,
> two-line titles, the empty-Dziś mug, the `Wkrótce` fallback) and its data source (Twydo's
> `dashboard` view) are now described in
> [2026-11-30-homelab-task-list-design.md](2026-11-30-homelab-task-list-design.md).

- **Date** at the top in large type: `Niedziela, 29 listopada`.
- **Sections**, in this order:
  1. **Zaległe**: the `today` view's `overdue` section. That is Twydo's Today-eligible
     overdue tasks: hidden and archived lists, lists excluded from Today, and
     future-start tasks are already filtered out by Twydo, as on the phone. Drawn only
     when it is not empty. The header is inverted (black). Each row shows its due day on
     the right, computed from the day offset in `due` (`Today …`, `Yesterday`,
     `N days ago`, each optionally followed by ` HH:MM`, which is stripped):
     0 days (a timed task due earlier today) → its time (`09:00`), 1 day → `wczoraj`,
     2–6 days → weekday abbreviation (`pt`), 7 or more → `dd.mm` (`24.11`). At most 3
     rows, then `+N więcej`.
  2. **Dziś**: the `next_3_days` `today` section, with open tasks first in Twydo's order.
     After them come tasks completed today (from the `done` view's `completed` section
     dated today), greyed out and struck through. The header shows `done/total`
     (`1/3`), where total counts open and completed-today rows, with no count when the
     day is empty.
  3. **Jutro**: the `next_3_days` `tomorrow` section.
  4. **Weekday name** (`Wtorek`): the `day_after_tomorrow` section.

  The three day headers are **always drawn**. An empty day shows a single grey `—`.
- **Row:** an empty circle (a square for a checklist or project), the title (one line,
  cut with an ellipsis), and the due time on the right when the task has one (`18:00`).
  No list name or colour.
- **Only top-level rows** (`depth == 0`). Checklist items and project children that the
  views expand are not drawn.
- **Overflow:** if the sections do not fit, the longest day is cut first and ends with
  `+N więcej` (each cut day keeps at least one row). Zaległe is capped at 3 rows.
- **Stale:** once Twydo's last success is older than two poll intervals, the last good
  tasks stay and `Zadania: stan na HH:MM` appears under the date. If the snapshot's
  `today` is an earlier day than the render date, the note carries the date
  (`stan na 28.11 23:40`). The section headers are then **absolute dates**
  (`nd. 29.11`, `pn. 30.11`…) taken from the snapshot, never Dziś/Jutro. Days before the
  render date are dropped, and the Zaległe section is not drawn.
- **Cold start** (no Twydo snapshot yet, since caches live in memory): the column shows
  the date and a grey `Zadania: brak danych`.
- **Twydo sync attention:** if `views.get` reports `sync.attention`, it becomes a problem
  card on the right (`Twydo: synchronizacja`). The detail is the daemon's English
  `headline`, shown as is.

### Right column, calm state (no problems)

- **Weather, large:** an icon of about 90 px, the current temperature (about 76 px),
  conditions, today's high and low, and when rain or snow is likely, as the family
  dashboard's Open-Meteo source gives them.
- **Forecast:** a row of 3 boxes for the three days after today (on Sunday: pn, wt, śr),
  each with the weekday, high/low, and one word or an icon. The family source asks only
  for `forecast_days=2` and keeps today and tomorrow, so the homelab needs 4 days. It
  runs its own weather poller from `[homelab.weather]`. Whether the Open-Meteo code moves
  to `core` or gets a days parameter is left to the builder.
- **Weather freshness:** each forecast box is keyed by its date, and days before the
  render date are dropped. If the snapshot is older than two poll intervals, `stan na
  HH:MM` (with the date if it is from an earlier day) appears under the current
  conditions. Current temperature and conditions from an earlier day are not drawn; the
  day is that of Open-Meteo's `current.time` (local), so a response produced before
  midnight and received after it counts as yesterday's. If
  there is no weather at all (cold start, or only data from an earlier day), the weather
  block is left out and the homelab rows move up.
- **Homelab** label, then one row per area. Each has a tick, a short name and one value:

  | Row | Value | Source |
  |---|---|---|
  | Internet | latency of the first connected WAN, in controller order (`13 ms`), or `✓` with no number if it has none. If several are connected, still only the first | unifictl `wan` rows |
  | Sieć | connected clients, Wi-Fi + wired (`21 klientów`) | unifictl `wifi` + `wired` |
  | NAS | running/total containers (`21/21`) | synoctl container list |
  | Dysk | volume usage bar + % (the fullest volume if there are several) | synoctl `list_volumes` |
  | Aktualizacje (grey) | count of UniFi devices with a firmware update. The row is hidden at 0 | unifictl `updates` |
  | Alarmy (grey) | high/very-high system-log events in 24h (mostly IPS) | unifictl `alarms` count |

  > **Superseded in part** by [2026-12-02-actionable-warnings-design.md](2026-12-02-actionable-warnings-design.md): an area at `info`
  > gets `⚠` instead of the tick, on its row here and on its chip in the problem state,
  > with a short note after the value (Internet: past outages or availability, naming any
  > other WAN; Sieć: devices in progress and poor Wi-Fi; Dysk: `odbudowa`).

  An area that came back `unknown` while the rest of its source was read shows `?` as
  its value. It gets no card.

  Container image updates (synoctl `updates`) are **not** shown. The owner chose this: the
  check needs per-image release sources and a GitHub token, and `synoctl status` already
  covers it.

### Right column, problem state

Tablica enters this state when at least one problem exists (rules below).

- Weather becomes **one line**: a small icon, temperature, conditions, high/low and rain
  time.
- **Problem cards**, in order of severity (error before warn, then source order): a white
  icon, a headline of at most about 22 characters, and one detail line. The headline is
  tablica's own Polish wording per area (`Kontenery: problem`, `Dysk prawie pełny`,
  `2 urządzenia offline`). The containers card counts nothing: synoctl groups the names
  of one status into one `problems` string (`stopped: immich_server, grafana`), so a
  count of strings is not a count of containers, and the status may be restarting or
  paused rather than stopped. The detail line is also built by tablica. For unifictl it
  comes from the row's fields, such as the names of offline devices. For synoctl it
  comes from the row's `problems` strings, joined with `; ` and shortened to one line
  (`stopped: immich_server, grafana`). These strings are English, and like Twydo's sync headline
  they are **shown as is** in the small detail line. Headlines are always Polish. At
  most 3 cards, then `+N` on the last line.

  > **Superseded in part** by [2026-12-02-actionable-warnings-design.md](2026-12-02-actionable-warnings-design.md): cards are styled by
  > kind. Error is black with white text and an octagon icon, warn is light grey (`#aaa`)
  > with black text and the triangle, no data stays dark grey (`#555`) with the clock.
  > Pending devices get their own warn card (`N do adopcji`); the offline card counts
  > offline devices only.
- **WAN cards:**
  - A **disconnected** WAN (warn/error, not `idle`): `<name> nie działa`, detail
    `od HH:MM` from its `downtime`, plus `działa <other name>` when another WAN is
    connected.
  - A **connected** WAN with warn/error (latency, availability, past outages in 24h, or an
    error it inherits from the subsystem): `<name>: słabe łącze`, detail with whichever
    applies (`120 ms`, `97% w 24h`, `2 przerwy w 24h`).

  > **Superseded** by [2026-12-02-actionable-warnings-design.md](2026-12-02-actionable-warnings-design.md): unifictl now rates past
  > outages, availability under 99.9% (graded after rounding to two decimals, so 99.899%
  > is good) and a fair latency `info`, so a connected WAN gets a card only for a poor
  > latency or the controller's own `wan`/`www` status. The rest is a `⚠` and a note on
  > the Internet row or chip.
- **Healthy areas** go into one line at the bottom, as chips, plus the grey counts
  `↑ 1 · ⚑ 3`. Each chip groups library areas, and a chip is drawn only when **all** its
  areas are ok/info/idle. A chip with any area that has a card, or that is unknown, is
  left out (the card or the `?` says why):

  > **Superseded in part** by [2026-12-02-actionable-warnings-design.md](2026-12-02-actionable-warnings-design.md): ok and idle still
  > draw `✓`, but an area at `info` draws `⚠` and a note after the chip's value.

  | Chip | Areas |
  |---|---|
  | Internet | unifictl `wan` |
  | Sieć | unifictl `devices`, `wifi`, `wired` |
  | NAS | synoctl `system`, `disks`, `containers`, `backups` |
  | Dysk 73% | synoctl `volumes` |

### What counts as a problem

> **Superseded** by [2026-12-02-actionable-warnings-design.md](2026-12-02-actionable-warnings-design.md): warn and error mean wrong
> now and worth acting on, and get a card. `info` (history, something in progress) marks
> the area's row or chip `⚠` instead. unifictl's past outages, availability, fair latency,
> devices in progress, poor Wi-Fi and alarms are `info`; synoctl's degraded volume is
> `error` and a repair `info`. UniFi alarms and updates and synoctl's backup `checking`
> stay `ok`.

- An area whose verdict is **warn** or **error** gets a card. This uses the libraries'
  own verdicts and adds no thresholds. This covers UniFi `devices` (offline or
  transitioning APs and switches), `wifi`/`wired`, and synoctl `system`, `volumes`,
  `disks`, `containers` and `backups`.
- Exceptions that never get a card, whatever their verdict:
  - **UniFi `alarms`**: count only, shown as `Alarmy`.
  - **UniFi `updates`**: count only. The synoctl `updates` area is not used at all.
- **Backups** follow synoctl's verdict: warn (`warning`, `suspended`, result unknown) and
  error (`error`, `canceled`) get a card. The permanent `checking` state is rated `info`
  by synoctl, so it never does. A test pins this down, so a future synoctl change that
  rates `checking` higher is caught.
- **WAN:** every `wan` row is judged on its own verdict. `idle` (a WAN down since the
  gateway booted, like the unused Internet 2) never gets a card. warn/error does. No
  primary WAN is configured.
- **No data from a source:** for UniFi, `status()` returned `Err`. For Synology, every
  in-scope area (`system`, `volumes`, `disks`, `containers`, `backups`) came back
  `unknown`, since its `status()` cannot fail. Areas for packages that are not installed
  do not count. This can mean the NAS is down, but also a login or permission failure,
  so the wording does not claim the device is down. The last good data stays. The
  source becomes a **grey** card, `NAS: brak danych` / `UniFi: brak danych`, with
  `stan na HH:MM` (and the date if it is from an earlier day). On a cold start with no
  data yet, the card has no `stan na`. It is grey rather than black because the
  homelab may be fine; only tablica cannot see it. A single `unknown` area is not this
  case (see `?` above).
- **Synology list calls:** the container and volume lists are read after `status()` in
  the same closure. If one fails, its number shows `?`. The cards still follow
  `status()`'s verdicts. When the two disagree (for example `status()` says a
  container is stopped but the list read later says all are running), the card wins, and
  the number shows what the list read. The source's freshness is the time `status()`
  succeeded.

## Data sources

All are polled by the homelab crate in the background into in-memory caches, as the
family crate does. Each keeps its last good value and when it was fetched. Rendering
never waits for a fetch.

| Source | How | Interval (default) |
|---|---|---|
| Twydo | WebSocket JSON-RPC to the gateway, `Authorization: Bearer`. Per poll: `views.get {view: next_3_days}`, `{view: today}`, `{view: done}` | 5 min |
| UniFi | `unifictl` library: site status, in `spawn_blocking` | 5 min |
| Synology | `synoctl` library: NAS status + container list + volumes, in `spawn_blocking` | 5 min |
| Weather | Open-Meteo, today plus 3 days, its own poller from `[homelab.weather]` | as in family |

### Twydo specifics

- **Connection:** one short-lived WebSocket per poll (connect, 3 calls, close). Tablica does
  not keep a subscription. The device refreshes every 15 minutes, so push buys nothing.
- **A coherent snapshot:** the three replies are sampled separately, so a midnight
  rollover or a write between calls could mix them. Tablica accepts a poll only if all
  three replies carry the same `epoch`, `revision` and `today`. Otherwise it retries the
  whole poll once and, if they still differ, keeps the previous snapshot. The new snapshot
  replaces the old one in a single swap. Even at the same revision, a timed task can
  cross its deadline between calls and appear both in `next_3_days` `today` and in
  `today` `overdue`. Rows are therefore de-duplicated by `uid`, with precedence
  completed > overdue > day section.
- **Dates and times:** `ViewRow.due` is English relative text from
  `twydo_core::format::relative_date` (`Yesterday`, `Today 17:00`, `Mon`, `6 Nov`,
  `3 days ago`, each optionally followed by ` HH:MM`). Tablica takes only the trailing
  ` HH:MM` (the time in the day sections) and the day offset (`Today` / `Yesterday` /
  `N days ago`, for Zaległe, see Layout).
  Section headers are tablica's own Polish labels, keyed by `group`, never the daemon's
  `label`. An unparseable `due` is shown without a date rather than failing the render.
- **Completed today:** the `done` view is not paged. It returns all completed tasks
  (measured at about 270 B per row). With roughly 500 tasks in total that is small, but
  tablica keeps only the `completed` section whose `date` is the daemon's `today`. It uses
  the result's `today` and `now`, not its own clock, for "today".
- **Pairing (one-time, by the owner, on the NAS):**
  1. In the Twydo Compose directory:
     `sudo docker compose exec twydo tdo gateway pair tablica --role display` prints a
     code.
  2. In the tablica Compose directory, after both stacks are on the shared network (the
     `twydo` hostname resolves only there):
     `sudo docker compose exec tablica tablica twydo-pair --url http://twydo:8787 --code <code>`.
     This new subcommand calls `POST /pair` and prints the key.
  3. The owner saves the key as `twydo_display_key` in tablica's secrets directory and
     restarts tablica. Tablica never writes the key itself.

### Health specifics

- UniFi and Synology credentials come from secret files, the same as every other secret.
  Tablica builds the libraries' `Config` structs itself and never reads
  `~/.config/unifictl` or `~/.config/synoctl`. Their on-disk response caches are disabled
  (`cache_ttl = 0`), because tablica caches in memory.
- synoctl's `updates` config is left empty, so no GitHub lookups are made.

## Config

```toml
[[device]]
name = "office"
dashboard = "homelab"

[homelab.twydo]
url = "http://twydo:8787"            # gateway, reached over a shared Docker network
key_secret = "twydo_display_key"

[homelab.unifi]
host = "192.168.1.1"
api_key_secret = "unifi_api_key"     # or the auth mode unifictl uses
site = "default"
insecure_tls = true

[homelab.synology]
host = "nas.local:5001"
username_secret = "dsm_user"
password_secret = "dsm_password"
insecure_tls = true

[homelab.weather]                    # same shape as [family.weather]
latitude = 52.0
longitude = 21.0
```

Any section can be left out, and its part of the screen is then not drawn. With no
`[homelab]` at all, the placeholder stays.

## Deployment (homelab repo, not tablica)

All NAS commands use `sudo docker compose …`, as the homelab repo requires.

- The Twydo gateway is published only on `127.0.0.1:19080` on the NAS, which tablica's
  container cannot reach. Add a shared network, the same pattern as `monitoring`. The
  **twydo stack owns it**: it is a named network (for example `twydo-gateway`) with a
  pinned subnet. It is shared, so it does not follow the port-prefix numbering; like
  `monitoring` (`172.30.0.0/24`), it takes a low block, for example `172.30.1.0/24`.
  Record it in the homelab services table. The tablica stack joins it as
  `external: true`, so the twydo stack has to be up first. Tablica then calls
  `http://twydo:8787` with the bearer key. The phone's path through the DSM reverse proxy
  is unchanged.
- New secrets in tablica's secrets directory: the Twydo display key, the UniFi
  credentials, and the DSM username and password.
- **DSM account:** the owner creates a dedicated `tablica` user. Storage, Hyper Backup
  and Container Manager normally need **administrator** group membership (synoctl
  README), and 2FA is not supported, so the account will likely be an admin without 2FA.
  Before relying on it, check it with `synoctl status` using that account. SETUP.md
  documents this.
- **Known exposure, out of scope:** `/preview/homelab.png` and the device image URLs are
  unauthenticated, so task titles are readable by anyone who can reach tablica (LAN and
  tailnet through the proxy), as the family calendar already is. Tracked separately in
  issue #24.

## Metrics and diagnostics

- The new sources report through the existing source-status and poller metrics (ids
  `twydo`, `unifi`, `synology`, `weather`).
- The homelab dashboard's diagnostics section lists each source's freshness, as the family
  dashboard's does.

## Testing

- Render tests for the three mockup states, plus overflow (a long day, many overdue
  tasks), an empty day, a cold start, and **an outage through midnight** (snapshot from
  Sunday 23:40 rendered on Monday 07:00: absolute headers, no Zaległe, dated `stan na`,
  no stale weather). Use fixture data in the style of the family crate's tests.
- Unit tests for the problem rules: each exception above, the 3-card cap, chip
  grouping, the WAN cases (disconnected, connected but slow, idle), missing packages, and
  "no data" vs warn.
- Unit tests for the `due` parsing: every `relative_date` form with and without
  ` HH:MM`, and an unknown one.
- A Twydo client test against a fake WebSocket server: the bearer header is sent, 3
  calls are made, mismatched `revision`/`today` leads to a retry and then keeps the old
  snapshot, a duplicate `uid` is de-duplicated, plus timeouts and a refused method.

## Left to the builder

- Exact pixel sizes and spacing, within the mockup's look. Check on the device.
- Icon set (weather and status) and how it is embedded.
- Headline wording per area beyond the examples, kept short and Polish.
- Whether the Open-Meteo source moves into `core` or is shared another way.
- Timeouts and backoff for each source.

## Calls made without asking (check these)

- No list name or colour on task rows.
- Checklist and project children are hidden. A checklist shows a square box instead of
  `2/5` progress, because `ViewRow` carries no item counts.
- Zaległe is capped at 3 rows. Overflow cuts the longest day first.
- Completed tasks are only those completed **today**, shown in Dziś. Tasks finished early
  for a later day are not shown under that day. (Confirmed by the owner.)
- The day-after-tomorrow header is the weekday name, not "Pojutrze".
- Twydo's sync attention becomes a problem card.
- An unreachable source is a grey card, not black.
- Polling every 5 minutes, with one short-lived WebSocket per poll.
- A `tablica twydo-pair` subcommand handles the one-time pairing.
- The `alarms` row is renamed `Alarmy` (the owner's choice), since it counts all
  high-severity events, not only IPS.
- Problem cards follow the libraries' own verdicts, with no thresholds added in tablica.
  Backups follow synoctl's verdict (`checking` is info). Each WAN is judged alone, and
  `idle` is ignored.
- One unreadable area shows `?`. Only a failure of the whole source gives the grey card,
  worded `brak danych` rather than "not responding".
- The Internet row shows the first connected WAN only.
- English detail text (synoctl problems, Twydo sync headline) is shown as is. Headlines
  are Polish.
- Dziś counts as `done/total`. Empty days keep their header with a grey `—`.
- After an outage through midnight, old tasks get absolute date headers, and old weather
  is not drawn.
- Each health poll logs in again (the service is built inside the blocking closure).
- The shared Docker network is owned by the twydo stack, on a low pinned subnet.
- The 3-day forecast covers the three days after today, from its own weather poller.
- Aktualizacje counts UniFi firmware only and is hidden at 0. (The owner chose to drop
  container updates.)

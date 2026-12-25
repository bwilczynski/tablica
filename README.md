# tablica

A small, self-hosted backend for TRMNL e-ink displays, built for a single household and
configured once.

<p align="center">
  <img src="docs/images/family-morning.png" width="800" alt="Morning family dashboard with the shared calendar, a maths test under its lesson, a parent meeting after the last lesson, and tomorrow's quiz in the next-day summary">
</p>

<p align="center"><em>The family dashboard as the device shows it (sample data).</em></p>

## Features

### Family dashboard

- **Calendar:** today's events at the top, then the rest of the week grouped by day,
  from a shared iCloud calendar (ICS). Recurring events, exceptions and all-day events
  are handled, locations are shown under the title, and anything that does not fit
  collapses into a "+N więcej" line.
- **School timetables:** one column per kid from Librus Synergia, with each lesson's
  start time, cancelled lessons struck through and substitutions flagged. Tests and
  other lesson-linked events appear beneath the subject. Meetings and other school
  events appear in a separate section. A second day is summarised when space permits.
- **Weather:** in the header, shared with the homelab dashboard: current temperature and
  conditions from Open-Meteo, today's high and low, and when rain or snow is likely.
- **Follows the day:** in the morning it features today's lessons; after a configurable
  time (`switch_at`) it moves on to the next school day and tomorrow's forecast.

<p align="center">
  <img src="docs/images/family-evening.png" width="600" alt="Evening family dashboard with tomorrow's lessons featured, a chemistry quiz under its lesson, a theatre trip after the last lesson, and today's lesson times summarised">
</p>

<p align="center"><em>The same dashboard after <code>switch_at</code>: tomorrow comes first.</em></p>

### Under the hood

- **Gentle on Librus:** each kid's timetable is polled more often in the hours before
  school and the evening before a school day, sparsely during lessons and hardly at all
  on days off, with random jitter and the kids staggered apart.
- **Crisp on e-ink:** 2-bit grayscale images (4 shades), with a 1-bit option for each
  device.
- **Polish on screen:** everything the dashboards show is in Polish.
- **No browser needed:** HTML/CSS templates are laid out and rendered in Rust. Pass
  `--templates <dir>` to `tablica serve` to use your own templates; edits are picked up
  without a restart.
- **Survives outages:** when a source is down, the screen keeps the last good data with
  a "stan na …" (as of) note; the homelab status board lists the source as stale
  instead.
- **Battery-friendly:** refreshes every 15 minutes between wake and sleep times, wakes
  just after `switch_at` so the switch shows up on time, and sleeps through the night.
- **Configured, not managed:** one config file, secrets kept in files, and no admin UI
  and no database server.
- **One container:** a single Rust binary, published as a multi-arch (amd64/arm64)
  Docker image.

### Diagnostics

Each device has a diagnostics screen: battery level and drain estimate, Wi-Fi signal,
the last reset that was not a normal wake, the last device log, and a section from its
dashboard (for the family dashboard, how fresh each source is).

- **What is recorded:** the telemetry headers each device sends with `/api/display`
  (battery voltage, RSSI, wake time, reset reason, firmware and so on) and the log bodies
  it posts to `/api/log`. Recording never changes or delays a device reply.
- **Storage:** a SQLite file at `data_dir/history.db`. Readings and logs are kept for 90
  days, and at most 2,000 log rows and 20,000 readings per device. The file does not
  shrink: it stays at its high-water mark, and freed space is reused. If the file is
  corrupt it is set aside as `history.db.corrupt-*` (the newest 3 sets are kept) and a
  fresh one is started. Any other problem (or a fresh file that fails too) disables
  history: the screen says history is unavailable and the server carries on.
- **Low-battery state:** `history.db` also keeps, per device, whether the low-battery
  screen is on. It is read once at startup and written only when it changes, so the
  screen survives a restart. Retention never prunes it. With history unavailable it is
  kept in memory only.
- **Browser access:** `/preview/diag.png?device=<name>` renders the screen as a PNG, with
  optional `depth=1` or `2` and an RFC 3339 `at=` to see the history as of an earlier
  moment. The dashboard's sections are always current, whatever `at` says.
  `/preview/low-battery.png` renders the low-battery screen, with optional `depth=1` or `2`.

On a TRMNL 7.5″ (OG) DIY Kit, set `diagnostics_button = true` in its
`[[device]]` section and restart Tablica. Single-click KEY3 once to pick up the
setting. Double-click KEY3 to see battery status and diagnostics. Double-click
again or single-click to return to the dashboard, or wait two minutes for the
automatic return.
This uses the kit’s guest-mode button assignment. To disable it, remove the
setting, restart Tablica and single-click KEY3 again.

The firmware reports the press in a `special_function` header. If Tablica runs
behind a reverse proxy, the proxy must pass headers with underscores. nginx
drops them by default, so set `underscores_in_headers on;` in its `http` block.
If it doesn't, a double-click leaves the screen white: the device clears the
dashboard and Tablica, never seeing the press, sends a reply the device does
not draw. A working press fetches an `/images/diag1-….png` image.

### Low battery

The TRMNL firmware never stops on its own as the battery drains. Tablica watches
each device's `Battery-Voltage`: after two check-ins in a row below 3.50 V it shows
"Niski poziom baterii / Podłącz ładowarkę" instead of the dashboard, on any
dashboard, and has the device wake only every 12 hours to slow the drain. A
check-in at 3.60 V or more brings the dashboard back, so after charging press the
button. A diagnostics double-click still shows diagnostics.

### Metrics

Set `metrics_listen` in `config.toml` (for example `"0.0.0.0:9101"`) to expose Prometheus
metrics. Without it there is no metrics listener. It must differ from `listen`.

- **Trust boundary:** the metrics listener serves only `GET /metrics`, and the main
  listener has no `/metrics`. In the container the port is not published or proxied, so
  it is reachable by containers on the Docker networks tablica joins and by the Docker
  host, not by the LAN or tailnet. It is not exclusive to Prometheus. Joining the
  `monitoring` network also makes the main API on port 8080 reachable by peers on that
  network; everything it serves is already reachable from the LAN and tailnet through
  the DSM proxy.
- **What is exported:** device names; device model and firmware; battery, Wi-Fi signal
  (RSSI), resets and the check-in schedule (last seen, next check-in); source health
  and fetch outcomes and durations, labelled by opaque source ids (`calendar`,
  `timetable-kid{N}` and so on); HTTP request and render counts and durations; the
  history store; and build and process stats. No MACs, secrets or error text. Anyone
  who can reach the metrics port, as above, can read them.
- **First scrape:** the reset, fetch, problem-request and render-failure counters start
  at zero, so `increase()` sees their first event. One that happens before
  Prometheus's first scrape of a freshly started process can still be missed.
- **Dashboard:** `contrib/grafana/tablica.json` is a Grafana dashboard for it (datasource
  named `Prometheus`, queries scoped to `job="tablica"`).

### Homelab dashboard

<p align="center">
  <img src="docs/images/homelab-calm.png" width="800" alt="Homelab dashboard when everything works: the date and weather in the header, tasks on the left in three sections, overdue, today with times and the coming days with jutro and pojutrze, a repeat icon on the monthly task; on the right a status board in Polish: three figures with icons for internet latency, Wi-Fi clients and wired clients, a NAS row with its storage bar, and a large check mark reading Wszystko działa over the areas it checked">
</p>

<p align="center"><em>The homelab dashboard when everything works (sample data).</em></p>

- **Tasks:** open tasks for the coming week, as in Twydo's Next 7 Days view, from a
  [Twydo](#twydo-pairing) gateway, in up to three sections: overdue ("2 dni temu"), today
  (with the time, when a task has one) and the next six days under "Wkrótce" ("jutro",
  "pojutrze", then the date). Completed tasks and empty sections are left out, and a
  repeating task shows a repeat icon. With nothing overdue and nothing due this week, a
  coffee mug in the morning and a sloth in a hammock from noon.
- **Weather:** current conditions in the header (Open-Meteo).
- **Status board:** the right pane, in Polish, built to read at a glance. Three figures
  from UniFi: internet latency, Wi-Fi clients and wired clients, each with its icon. A
  NAS row with the storage bar from a Synology NAS. Under them, "Do sprawdzenia" lists
  what needs attention, one line each, worst first: disks, containers, backups and
  updates on the NAS, DNS from Pi-hole, Twydo sync, a failing spare WAN, and offline or
  pending UniFi devices. Grey info rows, such as a running backup, close the list. With
  nothing to check, a large ✓ "Wszystko działa", the info rows under it; otherwise a
  grey line names the areas that are fine. Everything comes from `unifictl status` and
  `synoctl status`, with no other request to either.

<p align="center">
  <img src="docs/images/homelab-problems.png" width="600" alt="Homelab dashboard with problems: a black internet figure reading awaria and the spare link it switched to; the Wi-Fi figure with its weak clients; the wired figure marked as a problem; a warning NAS row with its temperature; a Do sprawdzenia list with a black backups row and a containers warning; and a grey line naming the areas that still work">
</p>

<p align="center"><em>The same dashboard with problems (sample data).</em></p>

What counts as a problem:

- Levels come from the UniFi and Synology libraries; tablica adds no thresholds of its
  own. A warning is a `⚠` row, or a figure with its reason in bold; an error a black row
  (`✗`), or a black figure. An area rated info (a data scrub, containers behind on
  releases) is a quiet grey row, which keeps the big ✓; a figure (past outages, weak
  Wi-Fi clients) shows its reason under the number. A running Hyper Backup is such a
  row too, next to any problem with another backup task, with its progress when DSM
  reports it and only one task runs. A backup task in the `checking` state is not shown.
- Network problems show on their figure: a down internet link reads "awaria" with the
  spare it switched to, or how long it has been down. A weak link is also listed, with
  its availability. Storage problems and a hot NAS show on the NAS row.
- When the list does not fit, the line naming the fine areas goes first, then items from
  the bottom up, behind one "+N więcej" row. Long texts are cut short with `…`.
- A WAN that has been down since the gateway booted (`idle`) is never a problem.
- A source with no fresh data is a grey "Do sprawdzenia" row, "brak danych", or "stan na
  …" when older data exists, and its figures or NAS row show "–", as the homelab itself
  may be fine. Pi-hole is the exception: no answer is an error row ("Pi-hole nie
  odpowiada").
- Pi-hole is checked with real DNS lookups sent straight to it, not its API. No answer
  for `example.com` is an error; blocking off (the `blocked_name` not coming back as
  `0.0.0.0`), or the `home_name` not resolving, is a warning.

Configure it with the `[homelab.*]` sections in `config.sample.toml`. Any section can
be left out and its part of the screen is not drawn; with no `[homelab]` at all, the
dashboard shows a placeholder. The homelab snapshots are kept in memory, so after a
restart each source shows "brak danych" until its first poll lands.

Update tracking makes outbound requests to GitHub and Codeberg for the latest release of
each container whose image is pinned to a version tag (not `latest` or a digest),
cached for 6 hours. The repository comes from the container's
`org.opencontainers.image.source` label, or from the image name for a `ghcr.io` image;
a container with neither, or one not looked up yet, counts as unchecked. An optional
token lifts
GitHub's rate limit: name a secret file with `github_token_secret` or an environment
variable with `github_token_env` (a literal `github_token` in the config is refused).
Those release lookups are cached in a small on-disk cache in `data_dir/homelab/synoctl`.

<a id="twydo-pairing"></a>
**Twydo version.** This version needs Twydo 0.10 (protocol 8), in both the daemon and the
gateway: the tasks are Twydo's Next 7 Days view. Upgrade Twydo and tablica together: a
Twydo of another protocol generation stops tasks from loading (they go stale, and a
"twydo protocol mismatch" or "twydo too old" error shows in the logs and diagnostics). A
gateway that cannot reach its daemon, as when only one of the two was upgraded, shows as
"connection closed early".

**Twydo pairing.** The tasks need a display key from the Twydo gateway, once:

1. In the Twydo Compose directory, print a pairing code:
   `sudo docker compose exec twydo tdo gateway pair tablica --role display`
2. In the tablica Compose directory, redeem it inside the tablica container:
   `sudo docker compose exec tablica tablica twydo-pair --url http://twydo:8787 --code <code>`
3. Save the printed key as the secret file named by `key_secret` (`twydo_display_key`)
   and restart tablica. Tablica never writes the key itself.

Tablica must be able to reach the gateway, for example through a Docker network shared by
both stacks (the `twydo` hostname resolves only there).

**Synology account.** Use a dedicated DSM user. Storage, Hyper Backup and Container
Manager status normally need administrator membership, and 2FA is not supported, so it
will likely be an admin without 2FA. Check it first with
[`synoctl status`](https://github.com/bwilczynski/synoctl) using that account.

## Running

Use the compose example in `contrib/docker/docker-compose.yaml`:

1. Copy `config.sample.toml` to `./data/config.toml` and edit it. `./data` is mounted at
   `/data` in the container and also holds the cache. It must be writable by uid 1000
   (`sudo chown -R 1000:1000 data`).
2. Put each secret in its own file under `./secrets/`, named as in the config
   (`trmnl_kitchen_key`, `librus_kid1_password` and so on). Compose mounts them at
   `/run/secrets/`.
3. Run `docker compose -f contrib/docker/docker-compose.yaml up -d`. The server listens
   on port 8080, and `/healthz` reports its state.

To capture Librus fixtures from a real account, run
`tablica capture librus --config <config> --secrets-dir <dir> --out <dir>`.

## Contributing

To check the diagnostics button without a device, build Tablica and the
`TRMNL_7inch5_OG_DIY_Kit` target from the
[TRMNL v1.8.19 firmware](https://github.com/usetrmnl/trmnl-firmware/tree/v1.8.19).
With the [upstream simulator harness](https://github.com/usetrmnl/trmnl-firmware/blob/v1.8.19/spec/README.md)
set up, run this from the firmware checkout's `spec/` directory:

```sh
ENVS=TRMNL_7inch5_OG_DIY_Kit:full TABLICA_BIN=/path/to/tablica/target/debug/tablica \
  bundle exec rspec /path/to/tablica/tests/trmnl/diagnostics_spec.rb
```

The repository is a Cargo workspace:

- `crates/core` (`tablica-core`): device API, rendering, polling, cache, config and
  server. It knows nothing about any particular dashboard.
- `crates/family` (`tablica-family`): the family dashboard.
- `crates/homelab` (`tablica-homelab`): the homelab dashboard.
- `crates/tablica`: the binary, which lists the dashboards in `entries()` in `main.rs`.

```sh
mise run lint    # clippy and rustfmt, whole workspace
mise run test    # cargo test --workspace
```

### Adding a dashboard

1. Create `crates/<name>`, with a name of 5 to 7 lowercase letters. Copy `crates/homelab`
   for the shape: `Cargo.toml`, a `build.rs` that embeds `templates/`, and `src/lib.rs`.
   The name must be unique and not one of `timezone`, `base_url`, `listen`, `data_dir`,
   `schedule`, `device` or `metrics_listen`.
2. Construct a `DashboardEntry` and implement `ParsedDashboard` and `Dashboard` from
   `tablica-core`, and export an `entry()` function:
   - parsing the `[<name>]` config section happens offline;
   - `prepare` opens caches and clients, without touching the network;
   - `spawn_pollers` runs after the server has bound its port;
   - `health` returns sanitized JSON only (no secrets, no raw error text).
3. Optionally override `Dashboard::diagnostics` to list what the dashboard knows about
   its sources on the diagnostics screen. Use `diagnostics::source_row` to turn a source's
   cache into a row with its age and status.
4. Optionally override `Dashboard::sources` to expose source freshness metrics. Pollers
   pass `recorder.source(<entry name>, <id>)` to `run_poller`, and those ids must match
   the ids `sources()` returns. Use opaque ids, never user-facing labels.
5. Add the crate as a dependency of `crates/tablica` and add its `entry()` to `entries()`
   in `crates/tablica/src/main.rs`.

Caches for a new dashboard go under `data_dir/<name>/`. No release configuration is
needed: releases cover the whole repository.

`cargo test write_previews` renders the dashboards with sample data into
`target/preview/`; the screenshots in `docs/images/` come from there.

Commits and pull request titles follow [Conventional Commits](https://www.conventionalcommits.org/).
`feat`, `fix` and `perf` changes open a release PR (version bump and `CHANGELOG.md`) via
[release-please](https://github.com/googleapis/release-please); merging it tags the
version, creates a GitHub release and publishes the image to
`ghcr.io/bwilczynski/tablica` as `<version>` and `latest`. Other types (`refactor`, `chore`,
`docs`, ...) do not open one unless marked breaking (`!`). The release workflow needs the
`RELEASE_PLZ_TOKEN` repository secret (historical name): a fine-grained PAT for this repository
with Contents and Pull requests read/write, and possibly Issues read/write for the release labels.

If a release fails after the tag was pushed, the image still publishes: create the missing
release by hand from the existing tag, with that version's `CHANGELOG.md` section as notes
(`gh release create vX.Y.Z --notes-file ...`). If the release PR is left labelled
`autorelease: pending` after its release exists, relabel it `autorelease: tagged` so
release-please does not retry it.

## License

MIT, see [LICENSE](LICENSE). The Librus login flow is ported from
[librus-api](https://github.com/Mati365/librus-api) (MIT), and the Inter font is under
the SIL Open Font License; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

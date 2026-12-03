# Low-battery screen

## Why

The TRMNL firmware has no software low-voltage cutoff. It wakes, reads the battery,
fetches an image and sleeps, however low the cell gets. Only the pack's own protection
circuit and brownout stand between the cell and over-discharge, and the firmware README
warns that a cell drained too far can't be recharged by the device. TRMNL's hosted
service handles this on the server: below a per-model threshold it replaces the content
with a "Low battery / Please charge your TRMNL" screen. None of the self-hosted backends
serve a screen; larapaper and kuroshiro only send notifications.

tablica should do what the hosted service does, and also slow the drain: serve a
"charge me" screen and ask the device to wake far less often.

## Goals

- Any device whose battery is low gets the low-battery screen instead of its dashboard,
  whichever dashboard it is assigned (homelab, family, future ones).
- While the screen is on, the device wakes every 12 hours.
- Charging and pressing the button brings the dashboard back on that wake.

## Non-goals

- Notifications and alerts. The owner alerts from Grafana on the battery metrics
  tablica already exports.
- Config options. Thresholds and the interval are constants.
- A "hide the screen" setting for always-plugged devices (TRMNL has one). A plugged-in
  device never reads low.

## Anti-goals

- Flapping between the dashboard and the low-battery screen on noisy readings.
- A frozen dashboard that looks current while the device sleeps for hours: that is why
  the whole screen is replaced, header included.

## The screen

Polish, like the dashboards. Nothing else: no header, no date, no voltage, no hint about
the button.

```
┌──────────────────────────────────────────────────────────┐
│                                                          │
│                    ┌───────────┐                         │
│                    │           │▐   empty-battery icon   │
│                    └───────────┘                         │
│                                                          │
│                Niski poziom baterii                      │
│                 Podłącz ładowarkę                        │
│                                                          │
└──────────────────────────────────────────────────────────┘
```

Rendered through the normal pipeline at the device's bit depth (1-bit and 2-bit), with
its own inline styles like `diag.html`.

## Behaviour

| Rule | Value |
|---|---|
| Switches on | two check-ins in a row below **3.50 V** (5% on `diagnostics::battery` curve) |
| Switches off | a check-in at **3.60 V** or higher |
| Between 3.50 and 3.60 V | stays as it was |
| `Battery-Voltage` missing or `0` | means no battery or no reading: never counts toward switching on, leaves the state unchanged |
| `refresh_rate` while on | **43 200 s** (12 h), ignoring the wake/sleep schedule and `switch_at` |
| Diagnostics button press | shows diagnostics as today, not the low-battery screen |

The state ("is the screen on, and how many low readings in a row") is kept per device
MAC in memory and saved to a `low_battery` table in `history.db` whenever it changes,
then loaded before the server starts answering. A restart neither drops nor invents it.
(Replaying the reading history was considered and dropped: the 7-day window it reads can
miss the reading that switched the screen on, and the replay would race the first
check-ins.) When history is disabled or the read fails, every device starts off, with a
warning, and the state lives in memory only. Each change is written straight away, before the
reply; a restart restores whatever the last successful write committed. A failed write
is logged and retried on that device's next check-in. The first reply to each device after a start forces a full refresh,
since the panel may be showing either screen.

## Approach

Considered:

1. **Core-level screen, swapped in by `display()`** (chosen). One template in core next
   to `diag.html`; `display()` in `crates/core/src/device_api/mod.rs` decides before
   asking the dashboard to render. Every dashboard gets it without changes, just as
   diagnostics works today.
2. Each dashboard draws its own low-battery view: duplicated in every dashboard for no
   gain.
3. A pre-rendered PNG asset: needs one per bit depth and bypasses the shared fonts and
   styles; rendering a template is no more work.

## Left to the builder

- Icon drawing (SVG or CSS) and exact sizes, in keeping with the redesign's styles.
- Exact image filename prefix. It must differ from the dashboard's (as `diag1-` does), so
  the firmware keeps the two screens apart and the access log shows which one went out.
- Tests: threshold and hysteresis, the 0 V case, the refresh rate, diagnostics winning
  over the screen, restart restore, render checks for both bit depths.

A preview at `/preview/low-battery.png?depth=1|2` shows the screen in a browser.

//! The right pane of the homelab dashboard: network tiles, NAS rows and the
//! Twydo sync row. The libraries decide each area's level; the
//! board only draws it.

use std::cmp::Reverse;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;

use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, SynologySnapshot};
use crate::tasks_view::COLUMN_PX;
use crate::text::pl;
use crate::unifi::{Level, UnifiSnapshot};

// Mirrored by the `.R` styles in `templates/homelab.html`; keep them equal.
/// A section label with its rule.
pub(crate) const LABEL_PX: u32 = 20;
/// Between the network and the rows; `TIGHT_GAP_PX` when the board is full.
pub(crate) const GAP_PX: u32 = 18;
pub(crate) const TIGHT_GAP_PX: u32 = 12;
pub(crate) const TILES_PX: u32 = 92;
pub(crate) const STRIP_PX: u32 = 26;
/// With its 1px divider; the last row has none and is 32.
pub(crate) const ROW_PX: u32 = 33;
/// A row's second line.
pub(crate) const LINE2_PX: u32 = 20;

/// What the board is built from. `None` for a source: not configured.
pub struct HealthInputs<'a> {
    pub now: DateTime<Tz>,
    pub unifi: Option<SourceInput<'a, UnifiSnapshot>>,
    pub synology: Option<SourceInput<'a, SynologySnapshot>>,
    pub pihole: Option<SourceInput<'a, PiholeSnapshot>>,
    /// The configured `home_name`, named when the home zone is missing.
    pub pihole_home: Option<&'a str>,
    /// Twydo's sync headline when it reports attention.
    pub twydo_sync: Option<&'a str>,
}

/// A configured source's last good data and whether its latest poll failed.
pub struct SourceInput<'a, T> {
    pub data: Option<&'a Stamped<T>>,
    pub failing: bool,
}

/// How a tile, strip or row is drawn.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Ok,
    Info,
    Warn,
    Error,
    Nodata,
}

impl Look {
    fn of(level: Level) -> Self {
        match level {
            Level::Ok => Look::Ok,
            Level::Info => Look::Info,
            Level::Warn => Look::Warn,
            Level::Error => Look::Error,
            Level::Unknown => Look::Nodata,
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Look::Ok => "✓",
            Look::Info | Look::Warn => "⚠",
            Look::Error => "✗",
            Look::Nodata => "?",
        }
    }

    fn is_problem(self) -> bool {
        matches!(self, Look::Warn | Look::Error)
    }

    /// Strip order: the worst first.
    fn rank(self) -> u8 {
        match self {
            Look::Ok | Look::Nodata => 0,
            Look::Info => 1,
            Look::Warn => 2,
            Look::Error => 3,
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Board {
    pub network: Option<Network>,
    pub rows: Option<RowSection>,
    pub twydo: Option<Row>,
    /// The gap above the rows closed to `TIGHT_GAP_PX`: the first thing
    /// `fit` gives up.
    pub tight: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Network {
    /// "Sieć".
    pub label: &'static str,
    /// Right of the label: devices and alarms, or how old the data is.
    pub note: Option<String>,
    /// WAN, Wi-Fi, wired.
    pub tiles: Vec<Tile>,
    pub strip: Option<Strip>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Tile {
    /// "wan", "wifi" or "lan".
    pub icon: &'static str,
    pub look: Look,
    pub top: String,
    pub big: String,
    /// A small suffix after `big`: "klientów".
    pub unit: Option<String>,
    pub foot: String,
}

/// One line under the tiles: a failing spare WAN and devices to look at.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Strip {
    pub look: Look,
    pub text: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct RowSection {
    /// "NAS", or "DNS" without a NAS.
    pub label: &'static str,
    /// Right of the label: the NAS uptime, or how old the data is.
    pub note: Option<String>,
    /// After the note: the NAS temperature, "41°C".
    pub temp: Option<String>,
    /// The NAS reports a temperature warning: `temp` is drawn as a black tag.
    pub hot: bool,
    pub rows: Vec<Row>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Row {
    pub look: Look,
    /// ✓ ⚠ ✗ ?
    pub mark: &'static str,
    pub label: String,
    pub value: String,
    /// After the value: an info area's problems, or Updates' unchecked count.
    pub note: Option<String>,
    /// Storage's bar.
    pub bar_pct: Option<u8>,
    /// Warn and error only: the area's problems.
    pub line2: Option<String>,
}

impl Row {
    fn new(look: Look, label: &str, value: impl Into<String>) -> Self {
        Row {
            look,
            mark: look.mark(),
            label: label.to_string(),
            value: value.into(),
            note: None,
            bar_pct: None,
            line2: None,
        }
    }

    fn nodata(label: &str) -> Self {
        Row::new(Look::Nodata, label, "")
    }
}

/// What a configured source has to show.
enum Source<'a, T> {
    Live(&'a T),
    /// The latest poll failed; the last good data and "stan na …".
    Stale(&'a T, String),
    /// Never fetched.
    Cold,
}

fn source<'a, T>(input: &SourceInput<'a, T>, now: DateTime<Tz>) -> Source<'a, T> {
    match input.data {
        Some(s) if !input.failing => Source::Live(&s.data),
        Some(s) => Source::Stale(
            &s.data,
            pl::as_of(
                s.fetched_at.with_timezone(&now.timezone()),
                now.date_naive(),
            ),
        ),
        None => Source::Cold,
    }
}

fn join(parts: Vec<String>, sep: &str) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(sep))
}

pub fn build_board(inputs: &HealthInputs) -> Board {
    let mut b = Board {
        network: inputs.unifi.as_ref().map(|u| network(u, inputs.now)),
        rows: row_section(inputs),
        twydo: inputs.twydo_sync.map(|headline| Row {
            note: Some(pl::sync_headline(headline)),
            ..Row::new(Look::Warn, pl::TWYDO_SYNC, "")
        }),
        tight: false,
    };
    fit(&mut b);
    b
}

// ---- network --------------------------------------------------------------

fn network(input: &SourceInput<UnifiSnapshot>, now: DateTime<Tz>) -> Network {
    let nodata = |note: String| Network {
        label: pl::NETWORK,
        note: Some(note),
        tiles: vec![
            nodata_tile("wan", pl::WAN),
            nodata_tile("wifi", pl::WIFI),
            nodata_tile("lan", pl::LAN),
        ],
        strip: None,
    };
    match source(input, now) {
        Source::Live(u) => {
            let primary = primary_wan(u);
            Network {
                label: pl::NETWORK,
                note: network_note(u),
                tiles: vec![wan_tile(u, primary, now), wifi_tile(u), lan_tile(u)],
                strip: strip(u, primary),
            }
        }
        Source::Stale(_, as_of) => nodata(as_of),
        Source::Cold => nodata(pl::NO_DATA.to_string()),
    }
}

fn nodata_tile(icon: &'static str, top: &str) -> Tile {
    Tile {
        icon,
        look: Look::Nodata,
        top: top.to_string(),
        big: pl::DASH.to_string(),
        unit: None,
        foot: pl::NO_DATA.to_string(),
    }
}

/// "5/5 urządzeń · ⚠ 3 alarmy"; parts not known are left out.
fn network_note(u: &UnifiSnapshot) -> Option<String> {
    let mut parts = Vec::new();
    if let (Some(on), Some(total)) = (u.devices.online, u.devices.total) {
        parts.push(pl::devices(on, total));
    }
    if let Some(n) = u.alarms.filter(|&n| n > 0) {
        parts.push(pl::alarms(n));
    }
    join(parts, pl::SEP)
}

/// The tile's WAN: the first not idle in controller order; with all idle, the
/// first that is ok.
fn primary_wan(u: &UnifiSnapshot) -> Option<usize> {
    u.wans
        .iter()
        .position(|w| !w.idle)
        .or_else(|| u.wans.iter().position(|w| Look::of(w.level) == Look::Ok))
        .or_else(|| (!u.wans.is_empty()).then_some(0))
}

fn wan_tile(u: &UnifiSnapshot, primary: Option<usize>, now: DateTime<Tz>) -> Tile {
    let Some(i) = primary else {
        return nodata_tile("wan", pl::WAN);
    };
    let w = &u.wans[i];
    let look = Look::of(w.level);
    let big = w
        .availability
        .map_or_else(|| pl::DASH.to_string(), pl::pct2);
    if !w.connected && !w.idle {
        let spare = u
            .wans
            .iter()
            .enumerate()
            .find(|(j, o)| *j != i && o.connected);
        let foot = match (spare, w.down_since) {
            (Some((_, o)), _) => pl::via(&o.name),
            (None, Some(t)) => pl::since((now.with_timezone(&Utc) - t).num_seconds()),
            (None, None) => pl::PROBLEM.to_string(),
        };
        return Tile {
            icon: "wan",
            look: Look::Error,
            top: pl::OFFLINE.to_string(),
            big,
            unit: None,
            foot,
        };
    }
    if look == Look::Nodata {
        return nodata_tile("wan", pl::WAN);
    }
    let outages = (w.outages_24h > 0).then(|| pl::outages(w.outages_24h));
    let foot = match look {
        Look::Warn | Look::Error => outages.unwrap_or_else(|| pl::PROBLEM.to_string()),
        Look::Info if outages.is_some() => outages.unwrap_or_default(),
        _ => w.uptime_s.map(pl::since).unwrap_or_default(),
    };
    Tile {
        icon: "wan",
        look,
        top: w.latency_ms.map_or_else(|| pl::WAN.to_string(), pl::ms),
        big,
        unit: None,
        foot,
    }
}

/// The big client count and its "klientów" suffix.
fn client_count(n: Option<usize>) -> (String, Option<String>) {
    match n {
        Some(n) => (n.to_string(), Some(pl::clients(n).to_string())),
        None => (pl::DASH.to_string(), None),
    }
}

fn wifi_tile(u: &UnifiSnapshot) -> Tile {
    let look = Look::of(u.wifi.level);
    if look == Look::Nodata {
        return nodata_tile("wifi", pl::WIFI);
    }
    let weak = u.wifi.poor_clients.len();
    let foot = if look.is_problem() {
        pl::PROBLEM.to_string()
    } else if weak > 0 {
        pl::weak(weak)
    } else {
        pl::SIGNAL_OK.to_string()
    };
    let (big, unit) = client_count(u.wifi.clients);
    Tile {
        icon: "wifi",
        look,
        top: pl::aps(u.wifi.access_points),
        big,
        unit,
        foot,
    }
}

/// UniFi's firmware updates cover every device; they are shown here, unless
/// the wired area itself is failing.
fn lan_tile(u: &UnifiSnapshot) -> Tile {
    let look = Look::of(u.wired.level);
    if look == Look::Nodata {
        return nodata_tile("lan", pl::LAN);
    }
    let foot = match u.updates {
        _ if look.is_problem() => pl::PROBLEM.to_string(),
        Some(n) if n > 0 => pl::fw_updates(n),
        Some(_) => pl::FIRMWARE_OK.to_string(),
        None => pl::FIRMWARE_UNKNOWN.to_string(),
    };
    let (big, unit) = client_count(u.wired.clients);
    Tile {
        icon: "lan",
        look,
        top: pl::switches(u.wired.switches),
        big,
        unit,
        foot,
    }
}

/// Failing spare WANs, offline and pending devices, then those in progress;
/// the worst level first, one line.
fn strip(u: &UnifiSnapshot, primary: Option<usize>) -> Option<Strip> {
    let mut parts: Vec<(Look, String)> = Vec::new();
    for (j, w) in u.wans.iter().enumerate() {
        let look = Look::of(w.level);
        if Some(j) == primary || w.idle || !look.is_problem() {
            continue;
        }
        let text = if !w.connected {
            pl::wan_offline(&w.name)
        } else if w.outages_24h > 0 {
            pl::named(&w.name, &pl::outages(w.outages_24h))
        } else {
            pl::named(&w.name, pl::PROBLEM)
        };
        parts.push((look, text));
    }
    let d = &u.devices;
    let devices = match Look::of(d.level) {
        Look::Error => Look::Error,
        _ => Look::Warn,
    };
    fn names(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    if !d.offline.is_empty() {
        parts.push((devices, pl::listed(pl::DISCONNECTED, &names(&d.offline))));
    }
    if !d.pending.is_empty() {
        parts.push((devices, pl::listed(pl::PENDING, &names(&d.pending))));
    }
    // By state, in the order first seen: "upgrading: a, b".
    let mut states: Vec<(&str, Vec<&str>)> = Vec::new();
    for p in &d.in_progress {
        match states.iter_mut().find(|(s, _)| *s == p.state) {
            Some((_, names)) => names.push(&p.name),
            None => states.push((&p.state, vec![&p.name])),
        }
    }
    for (state, names) in states {
        parts.push((Look::Info, pl::listed(pl::device_state(state), &names)));
    }
    parts.sort_by_key(|(look, _)| Reverse(look.rank()));
    let look = parts.first()?.0;
    Some(Strip {
        look,
        text: parts
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
            .join(pl::SEP),
    })
}

// ---- NAS and DNS rows -----------------------------------------------------

fn row_section(inputs: &HealthInputs) -> Option<RowSection> {
    let dns = inputs
        .pihole
        .as_ref()
        .map(|p| dns_row(p, inputs.pihole_home));
    let Some(nas) = &inputs.synology else {
        return dns.map(|d| RowSection {
            label: pl::DNS,
            note: None,
            temp: None,
            hot: false,
            rows: vec![d],
        });
    };
    let (note, temp, hot, mut rows) = match source(nas, inputs.now) {
        Source::Live(s) => (
            match &s.system {
                Some(a) if a.level == Level::Unknown => Some(pl::NO_DATA.to_string()),
                _ => s.uptime_s.map(pl::since),
            },
            s.temperature_c.map(pl::deg),
            s.system.as_ref().is_some_and(|a| a.level == Level::Warn),
            nas_rows(s),
        ),
        Source::Stale(s, as_of) => (
            Some(as_of),
            None,
            false,
            nas_rows(s).iter().map(|r| Row::nodata(&r.label)).collect(),
        ),
        Source::Cold => (
            Some(pl::NO_DATA.to_string()),
            None,
            false,
            [
                pl::STORAGE,
                pl::DISKS,
                pl::CONTAINERS,
                pl::BACKUPS,
                pl::UPDATES,
            ]
            .map(Row::nodata)
            .to_vec(),
        ),
    };
    rows.extend(dns);
    Some(RowSection {
        label: pl::NAS,
        note,
        temp,
        hot,
        rows,
    })
}

/// Storage, Disks, Containers, Backups, Updates; an area the NAS does not
/// report is left out.
fn nas_rows(s: &SynologySnapshot) -> Vec<Row> {
    let storage = area_row(pl::STORAGE, &s.volumes, s.volume_used_pct.map(pl::pct0)).map(|r| Row {
        bar_pct: s
            .volume_used_pct
            .filter(|_| r.look != Look::Nodata)
            .map(|p| p.round().clamp(0.0, 100.0) as u8),
        ..r
    });
    let disks = s.disk_count.map(|n| match s.hottest_disk_c {
        Some(c) => format!("{n}{}{}", pl::SEP, pl::deg(c)),
        None => n.to_string(),
    });
    [
        storage,
        area_row(pl::DISKS, &s.disks, disks),
        area_row(
            pl::CONTAINERS,
            &s.containers,
            s.containers_running.map(|(r, t)| pl::ratio(r, t)),
        ),
        area_row(pl::BACKUPS, &s.backups, s.backup_tasks.map(pl::tasks)),
        updates_row(s),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// An area's row: info gets its problems as the note, warn and error as the
/// second line.
fn area_row(label: &str, area: &Option<AreaState>, value: Option<String>) -> Option<Row> {
    let a = area.as_ref()?;
    let look = Look::of(a.level);
    let problems = join(
        a.problems
            .iter()
            .map(|p| pl::nas_problem(label, p))
            .collect(),
        pl::PROBLEM_SEP,
    );
    Some(Row {
        note: problems.clone().filter(|_| look == Look::Info),
        line2: problems.filter(|_| look.is_problem()),
        ..Row::new(
            look,
            label,
            value.unwrap_or_else(|| pl::UNKNOWN.to_string()),
        )
    })
}

fn updates_row(s: &SynologySnapshot) -> Option<Row> {
    let a = s.updates.as_ref()?;
    let look = Look::of(a.level);
    if look.is_problem() {
        let value = s.update_counts.map_or_else(
            || pl::UNKNOWN.to_string(),
            |c| {
                if c.behind > 0 {
                    pl::behind(c.behind)
                } else {
                    pl::ratio(c.up_to_date, c.total)
                }
            },
        );
        return Some(Row {
            line2: join(
                a.problems
                    .iter()
                    .map(|p| pl::nas_problem(pl::UPDATES, p))
                    .collect(),
                pl::PROBLEM_SEP,
            ),
            ..Row::new(look, pl::UPDATES, value)
        });
    }
    // Ok or info from here: synoctl's level is the look, the counts the text.
    let c = match s.update_counts {
        Some(c) if look != Look::Nodata => c,
        _ => return Some(Row::new(Look::Nodata, pl::UPDATES, pl::UNKNOWN)),
    };
    if c.total == 0 {
        return None;
    }
    if c.behind > 0 {
        return Some(Row::new(look, pl::UPDATES, pl::behind(c.behind)));
    }
    Some(Row {
        note: (c.up_to_date < c.total).then(|| pl::unchecked(c.total - c.up_to_date)),
        ..Row::new(look, pl::UPDATES, pl::ratio(c.up_to_date, c.total))
    })
}

/// Pi-hole's own state: a failing Pi-hole is the finding, not missing data.
fn dns_row(input: &SourceInput<PiholeSnapshot>, home: Option<&str>) -> Row {
    let p = match input.data {
        _ if input.failing => {
            return Row {
                line2: Some(pl::PIHOLE_DOWN.to_string()),
                ..Row::new(Look::Error, pl::DNS, "")
            };
        }
        None => return Row::nodata(pl::DNS),
        Some(s) => &s.data,
    };
    let mut problems = Vec::new();
    if !p.blocking {
        problems.push(pl::BLOCKING_OFF.to_string());
    }
    if p.home_zone == Some(false) {
        problems.push(pl::home_zone(home.unwrap_or(pl::UNKNOWN)));
    }
    let look = if problems.is_empty() {
        Look::Ok
    } else {
        Look::Warn
    };
    Row {
        line2: join(problems, pl::PROBLEM_SEP),
        ..Row::new(look, pl::DNS, "")
    }
}

// ---- fit ------------------------------------------------------------------

fn row_height(r: &Row) -> u32 {
    ROW_PX + if r.line2.is_some() { LINE2_PX } else { 0 }
}

/// The board's height in pixels, as the template draws it. The last row has
/// no divider (`.row:last-child`), so it is 1px shorter.
pub(crate) fn height(b: &Board) -> u32 {
    let network = b.network.as_ref().map_or(0, |n| {
        LABEL_PX + TILES_PX + if n.strip.is_some() { STRIP_PX } else { 0 }
    });
    let all_rows = b.rows.iter().flat_map(|s| &s.rows).chain(&b.twydo);
    let rows = b.rows.as_ref().map_or(0, |_| LABEL_PX) + all_rows.map(row_height).sum::<u32>()
        - u32::from(b.rows.as_ref().is_some_and(|s| !s.rows.is_empty()) || b.twydo.is_some());
    let gap = if network > 0 && rows > 0 {
        gap_px(b)
    } else {
        0
    };
    network + gap + rows
}

/// The gap between the network and the rows, when both are drawn.
pub(crate) fn gap_px(b: &Board) -> u32 {
    if b.tight { TIGHT_GAP_PX } else { GAP_PX }
}

/// Drops a row's second line; its text moves to the first line's note, where
/// it is ellipsized, so a reason survives.
fn drop_line2(r: &mut Row) {
    if let Some(l2) = r.line2.take() {
        r.note = Some(match r.note.take() {
            Some(n) => format!("{n} · {l2}"),
            None => l2,
        });
    }
}

/// Gives up, until the board fits: the wider gap, the Twydo row's second
/// line, the strip, then rows' second lines from the last up. Rows and tiles
/// stay. The wider gap comes back if the board fits with it once the rest is
/// shed.
fn fit(b: &mut Board) {
    if fits(b) {
        return;
    }
    b.tight = true;
    shed(b);
    b.tight = false;
    if !fits(b) {
        b.tight = true;
    }
}

fn fits(b: &Board) -> bool {
    height(b) <= COLUMN_PX
}

fn shed(b: &mut Board) {
    if fits(b) {
        return;
    }
    if let Some(t) = &mut b.twydo {
        drop_line2(t);
    }
    if fits(b) {
        return;
    }
    if let Some(n) = &mut b.network {
        n.strip = None;
    }
    let count = b.rows.as_ref().map_or(0, |s| s.rows.len());
    for i in (0..count).rev() {
        if fits(b) {
            return;
        }
        if let Some(s) = &mut b.rows {
            drop_line2(&mut s.rows[i]);
        }
    }
}

#[cfg(test)]
mod tests;

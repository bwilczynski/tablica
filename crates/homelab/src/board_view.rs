//! The homelab sources, read for the right pane. The libraries decide each
//! area's level; the helpers here turn a snapshot into a tile (one network
//! area) or a row (one NAS area or DNS), which `calm` lays out.

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;

use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, SynologySnapshot};
use crate::text::pl;
use crate::unifi::{Level, UnifiSnapshot};

pub mod calm;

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

/// How a figure, row or item is drawn.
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
            // Info is drawn with its own icon, not a character.
            Look::Info => "",
            Look::Warn => "⚠",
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

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tile {
    /// "wan", "wifi" or "lan".
    pub icon: &'static str,
    pub look: Look,
    pub top: String,
    pub big: String,
    /// A small suffix after `big`: "klientów".
    pub unit: Option<String>,
    pub foot: String,
}

/// One NAS area or DNS: its level, value and problems.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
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
pub(crate) enum Source<'a, T> {
    Live(&'a T),
    /// The latest poll failed: "stan na …", from the last good data's time.
    Stale(String),
    /// Never fetched.
    Cold,
}

pub(crate) fn source<'a, T>(input: &SourceInput<'a, T>, now: DateTime<Tz>) -> Source<'a, T> {
    match input.data {
        Some(s) if !input.failing => Source::Live(&s.data),
        Some(s) => Source::Stale(pl::as_of(
            s.fetched_at.with_timezone(&now.timezone()),
            now.date_naive(),
        )),
        None => Source::Cold,
    }
}

fn join(parts: Vec<String>, sep: &str) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(sep))
}

// ---- network --------------------------------------------------------------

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

/// The figure's WAN: the first not idle in controller order; with all idle, the
/// first that is ok.
pub(crate) fn primary_wan(u: &UnifiSnapshot) -> Option<usize> {
    u.wans
        .iter()
        .position(|w| !w.idle)
        .or_else(|| u.wans.iter().position(|w| Look::of(w.level) == Look::Ok))
        .or_else(|| (!u.wans.is_empty()).then_some(0))
}

/// The primary WAN, read once for its figure and its item.
pub(crate) struct WanView {
    pub look: Look,
    pub latency_ms: Option<i64>,
    pub availability: Option<f64>,
    /// Down: via the spare, or for how long; weak: the outages; ok: uptime.
    pub foot: String,
    /// Disconnected and not idle.
    pub down: bool,
}

/// `None`: no WAN, or one without data.
pub(crate) fn wan_view(
    u: &UnifiSnapshot,
    primary: Option<usize>,
    now: DateTime<Tz>,
) -> Option<WanView> {
    let i = primary?;
    let w = &u.wans[i];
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
        return Some(WanView {
            look: Look::Error,
            latency_ms: w.latency_ms,
            availability: w.availability,
            foot,
            down: true,
        });
    }
    let look = Look::of(w.level);
    if look == Look::Nodata {
        return None;
    }
    let outages = (w.outages_24h > 0).then(|| pl::outages(w.outages_24h));
    let foot = match look {
        Look::Warn | Look::Error => outages.unwrap_or_else(|| pl::PROBLEM.to_string()),
        Look::Info if outages.is_some() => outages.unwrap_or_default(),
        _ => w.uptime_s.map(pl::since).unwrap_or_default(),
    };
    Some(WanView {
        look,
        latency_ms: w.latency_ms,
        availability: w.availability,
        foot,
        down: false,
    })
}

/// The big client count and its "klientów" suffix.
fn client_count(n: Option<usize>) -> (String, Option<String>) {
    match n {
        Some(n) => (n.to_string(), Some(pl::clients(n).to_string())),
        None => (pl::DASH.to_string(), None),
    }
}

pub(crate) fn wifi_tile(u: &UnifiSnapshot) -> Tile {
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
pub(crate) fn lan_tile(u: &UnifiSnapshot) -> Tile {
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

// ---- NAS and DNS rows -----------------------------------------------------

/// Storage, Disks, Containers, Backups, Updates; an area the NAS does not
/// report is left out.
pub(crate) fn nas_rows(s: &SynologySnapshot) -> Vec<Row> {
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

/// An area's row: info gets its problems as the note, warn and error as
/// `line2`.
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
pub(crate) fn dns_row(input: &SourceInput<PiholeSnapshot>, home: Option<&str>) -> Row {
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

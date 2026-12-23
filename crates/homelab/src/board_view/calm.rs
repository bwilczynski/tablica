//! The calm status board: three network figures, the NAS row, a list of what
//! needs checking, and an all-ok mark when nothing does.
//!
//! It reads the snapshots through the parent's helpers, which decide every
//! area's level; this module only decides what is shown, and where.

use std::cmp::Reverse;

use chrono::DateTime;
use chrono_tz::Tz;
use serde::Serialize;

use super::{
    HealthInputs, Look, Row, Source, SourceInput, Tile, dns_row, lan_tile, nas_rows, primary_wan,
    source, wan_view, wifi_tile,
};
use crate::measure;
use crate::pihole::PiholeSnapshot;
use crate::synology::SynologySnapshot;
use crate::tasks_view::COLUMN_PX;
use crate::text::{self, pl};
use crate::unifi::{Level, UnifiSnapshot};

// Mirrored by the `.R` styles in `templates/homelab.html`; keep them equal.
/// The figures: an 8px margin, the 36px number line and the 18px label.
pub(crate) const FIGURES_PX: u32 = 62;
/// Above the NAS row, under the figures only.
pub(crate) const NAS_GAP_PX: u32 = 12;
pub(crate) const NAS_ROW_PX: u32 = 36;
/// A 14px gap, the 20px "Do sprawdzenia" label and a 4px gap.
pub(crate) const LIST_HEAD_PX: u32 = 38;
pub(crate) const ITEM_PX: u32 = 36;
pub(crate) const MORE_PX: u32 = 24;
/// The big ✓ with notes under it: the 44px tick, a 6px gap and the 32px title.
pub(crate) const ALL_OK_PX: u32 = 82;
/// Under that title: a 6px gap and the 20px line naming the fine areas.
pub(crate) const ALL_OK_CHECKED_PX: u32 = 26;
/// Above the notes: an 8px gap, the 1px rule and 4px under it.
pub(crate) const NOTES_HEAD_PX: u32 = 13;
/// One line of the ok line; a long one wraps to two.
pub(crate) const OK_LINE_PX: u32 = 24;
/// The column's content width beside the tasks, which the ok line wraps in.
pub(crate) const CONTENT_PX: f32 = 312.0;
/// The same without the tasks, when the board takes the whole width.
pub(crate) const FULL_CONTENT_PX: f32 = 764.0;
/// The ok line's text: 16px, the ✓ at weight 800, the rest at 500.
const OK_FONT: f32 = 16.0;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Board {
    /// Internet, Wi-Fi, LAN; empty without UniFi.
    pub figures: Vec<Figure>,
    pub nas: Option<NasRow>,
    /// "Do sprawdzenia"; `None` when nothing needs attention.
    pub check: Option<CheckList>,
    pub footer: Footer,
    /// Areas at info, under the big ✓; with anything to check they close the
    /// list instead.
    pub notes: Vec<Item>,
    /// "+N więcej" under the notes, for those `fit` hid.
    pub notes_more: Option<String>,
    /// The areas that are fine, by their short names; kept for `fit`.
    #[serde(skip)]
    pub ok_areas: Vec<&'static str>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Figure {
    /// "wan", "wifi" or "lan": the icon's file.
    pub icon: &'static str,
    pub look: Look,
    pub big: String,
    /// A small suffix after `big`: "ms".
    pub unit: Option<String>,
    pub label: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct NasRow {
    /// "NAS".
    pub label: &'static str,
    pub look: Look,
    /// ⚠ or ✗ when the row is a problem.
    pub mark: Option<&'static str>,
    pub bar_pct: Option<u8>,
    pub value: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct CheckList {
    /// "Do sprawdzenia".
    pub label: &'static str,
    /// Every item, also those `fit` hid behind `more`.
    pub count: usize,
    pub items: Vec<Item>,
    /// "+N więcej".
    pub more: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Item {
    pub look: Look,
    pub mark: &'static str,
    pub label: String,
    pub value: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Footer {
    /// The big ✓ and "Wszystko działa"; `checked` names the areas under it.
    AllOk {
        title: &'static str,
        checked: String,
    },
    /// "✓ Dyski i DNS działają"; `two_lines` when it is too long for one.
    OkLine {
        text: String,
        two_lines: bool,
    },
    Empty,
}

impl Item {
    /// A quiet row: an area at info, drawn grey with the info mark.
    fn info(label: impl Into<String>, value: impl Into<String>) -> Self {
        Item::new(Look::Info, label, value)
    }

    fn new(look: Look, label: impl Into<String>, value: impl Into<String>) -> Self {
        Item {
            look,
            mark: look.mark(),
            label: label.into(),
            value: value.into(),
        }
    }
}

/// The board, fitted to the column; `full` when there is no task column and
/// the board takes the whole width.
pub fn build(inputs: &HealthInputs, full: bool) -> Board {
    let width = if full { FULL_CONTENT_PX } else { CONTENT_PX };
    let mut b = unfitted(inputs, width);
    fit(&mut b, COLUMN_PX);
    b
}

fn unfitted(inputs: &HealthInputs, width: f32) -> Board {
    let mut items = Vec::new();
    let mut info = Vec::new();
    let mut ok_areas = Vec::new();
    let figures = inputs
        .unifi
        .as_ref()
        .map_or_else(Vec::new, |u| network(u, inputs.now, &mut items, &mut info));
    let nas = inputs
        .synology
        .as_ref()
        .map(|s| nas(s, inputs.now, &mut items, &mut info, &mut ok_areas));
    if let Some(p) = &inputs.pihole {
        dns(p, inputs.pihole_home, &mut items, &mut ok_areas);
    }
    if let Some(headline) = inputs.twydo_sync {
        items.push(Item::new(
            Look::Warn,
            pl::TWYDO_SYNC,
            pl::sync_headline(headline),
        ));
    }
    // Stable: ties keep the order above.
    items.sort_by_key(|i| Reverse(i.look.rank()));
    let footer = footer(&figures, nas.as_ref(), &items, &ok_areas, width);
    // Under the big ✓ the info stands apart; otherwise it closes the list.
    let notes = if matches!(footer, Footer::AllOk { .. }) {
        info
    } else {
        items.append(&mut info);
        Vec::new()
    };
    Board {
        figures,
        nas,
        check: (!items.is_empty()).then_some(CheckList {
            label: pl::TO_CHECK,
            count: items.len(),
            items,
            more: None,
        }),
        footer,
        notes,
        notes_more: None,
        ok_areas,
    }
}

fn footer(
    figures: &[Figure],
    nas: Option<&NasRow>,
    items: &[Item],
    ok_areas: &[&str],
    width: f32,
) -> Footer {
    // Anything but fine or informative, missing data included, rules out the big ✓.
    let fine = |l: Look| matches!(l, Look::Ok | Look::Info);
    let problem = figures.iter().any(|f| !fine(f.look)) || nas.is_some_and(|n| !fine(n.look));
    if figures.is_empty() && nas.is_none() && items.is_empty() && ok_areas.is_empty() {
        Footer::Empty
    } else if items.is_empty() && !problem {
        Footer::AllOk {
            title: pl::ALL_OK,
            checked: pl::checked(ok_areas),
        }
    } else if ok_areas.is_empty() {
        Footer::Empty
    } else {
        let text = pl::ok_line(ok_areas);
        Footer::OkLine {
            two_lines: ok_line_wraps(&text, width),
            text,
        }
    }
}

/// Whether "✓ {text}" overflows one line `width` wide, with the same free
/// margin the task titles keep.
fn ok_line_wraps(text: &str, width: f32) -> bool {
    let w = measure::text_width("✓", OK_FONT, 800.0)
        + measure::text_width(&format!(" {text}"), OK_FONT, 500.0);
    w > width * (1.0 - measure::MARGIN)
}

// ---- fit -----------------------------------------------------------------

/// The board's height as the template draws it. The big ✓ takes the space
/// left, so it adds nothing.
pub(crate) fn height(b: &Board) -> u32 {
    let figures = if b.figures.is_empty() { 0 } else { FIGURES_PX };
    let nas = b.nas.as_ref().map_or(0, |_| {
        NAS_ROW_PX + if b.figures.is_empty() { 0 } else { NAS_GAP_PX }
    });
    let list = b.check.as_ref().map_or(0, |c| {
        LIST_HEAD_PX + ITEM_PX * c.items.len() as u32 + c.more.as_ref().map_or(0, |_| MORE_PX)
    });
    let footer = match &b.footer {
        Footer::OkLine { two_lines, .. } => OK_LINE_PX * if *two_lines { 2 } else { 1 },
        // Alone, the big ✓ takes the space left; with notes it has its size.
        Footer::AllOk { checked, .. } if has_notes(b) => {
            ALL_OK_PX
                + if checked.is_empty() {
                    0
                } else {
                    ALL_OK_CHECKED_PX
                }
                + NOTES_HEAD_PX
                + ITEM_PX * b.notes.len() as u32
                + b.notes_more.as_ref().map_or(0, |_| MORE_PX)
        }
        Footer::AllOk { .. } | Footer::Empty => 0,
    };
    figures + nas + list + footer
}

/// Whether the notes block is drawn: some notes, or only their "+N więcej".
pub(crate) fn has_notes(b: &Board) -> bool {
    !b.notes.is_empty() || b.notes_more.is_some()
}

/// Gives up, until the board fits `budget`: the ok line (whole, never cut
/// short), then notes from the last up, then items from the last up (info
/// first, as it closes the list), each behind one "+N więcej" row. The big ✓
/// only comes with no items, so it always fits.
pub(crate) fn fit(b: &mut Board, budget: u32) {
    if height(b) <= budget {
        return;
    }
    if matches!(b.footer, Footer::OkLine { .. }) {
        b.footer = Footer::Empty;
    }
    let total = b.notes.len();
    while height(b) > budget && b.notes.pop().is_some() {
        b.notes_more = Some(text::more(total - b.notes.len()));
    }
    while height(b) > budget {
        let Some(c) = b.check.as_mut() else { return };
        if c.items.pop().is_none() {
            return;
        }
        c.more = Some(text::more(c.count - c.items.len()));
    }
}

// ---- network --------------------------------------------------------------

fn nodata_figure(icon: &'static str) -> Figure {
    Figure {
        icon,
        look: Look::Nodata,
        big: pl::DASH.to_string(),
        unit: None,
        label: pl::NO_DATA.to_string(),
    }
}

/// The label under a figure: its own when fine, the reason otherwise.
fn label(look: Look, ok: String, foot: String) -> String {
    match look {
        Look::Ok => ok,
        Look::Info => foot,
        Look::Warn | Look::Error => format!("⚠ {foot}"),
        Look::Nodata => pl::NO_DATA.to_string(),
    }
}

/// A Wi-Fi or wired tile as a figure: the client count, "klientów" under it.
fn client_figure(t: Tile) -> Figure {
    if t.look == Look::Nodata {
        return nodata_figure(t.icon);
    }
    let ok = t.unit.unwrap_or_default();
    Figure {
        icon: t.icon,
        look: t.look,
        big: t.big,
        unit: None,
        label: label(t.look, ok, t.foot),
    }
}

fn network(
    input: &SourceInput<UnifiSnapshot>,
    now: DateTime<Tz>,
    items: &mut Vec<Item>,
    info: &mut Vec<Item>,
) -> Vec<Figure> {
    let u = match source(input, now) {
        Source::Live(u) => u,
        Source::Stale(as_of) => return stale(pl::NETWORK, as_of, items),
        Source::Cold => return stale(pl::NETWORK, pl::NO_DATA.to_string(), items),
    };
    let primary = primary_wan(u);
    let wan = match wan_view(u, primary, now) {
        None => nodata_figure("wan"),
        Some(w) if w.down => Figure {
            icon: "wan",
            look: Look::Error,
            big: pl::OFFLINE.to_string(),
            unit: None,
            label: w.foot,
        },
        Some(w) => {
            if w.look.is_problem() {
                items.push(Item::new(
                    w.look,
                    pl::INTERNET_ITEM,
                    w.availability
                        .map_or_else(|| pl::UNKNOWN.to_string(), pl::pct2),
                ));
            }
            Figure {
                icon: "wan",
                look: w.look,
                big: w
                    .latency_ms
                    .map_or_else(|| pl::DASH.to_string(), |n| n.to_string()),
                unit: w.latency_ms.map(|_| pl::MS.to_string()),
                label: label(w.look, pl::INTERNET.to_string(), w.foot),
            }
        }
    };
    network_items(u, primary, items, info);
    vec![wan, client_figure(wifi_tile(u)), client_figure(lan_tile(u))]
}

/// A stale or never-fetched UniFi: three blank figures and one item.
fn stale(label: &str, value: String, items: &mut Vec<Item>) -> Vec<Figure> {
    items.push(Item::new(Look::Nodata, label, value));
    vec![
        nodata_figure("wan"),
        nodata_figure("wifi"),
        nodata_figure("lan"),
    ]
}

/// Failing spare WANs by name, then offline and pending devices as one item.
/// Devices only in progress are a quiet info row.
fn network_items(
    u: &UnifiSnapshot,
    primary: Option<usize>,
    items: &mut Vec<Item>,
    info: &mut Vec<Item>,
) {
    for (j, w) in u.wans.iter().enumerate() {
        let look = Look::of(w.level);
        if Some(j) == primary || w.idle || !look.is_problem() {
            continue;
        }
        let value = if !w.connected {
            pl::OFFLINE.to_string()
        } else if w.outages_24h > 0 {
            pl::outages(w.outages_24h)
        } else {
            pl::PROBLEM.to_string()
        };
        items.push(Item::new(look, w.name.clone(), value));
    }
    let d = &u.devices;
    let n = d.offline.len() + d.pending.len();
    if n > 0 {
        let look = if d.level == Level::Error {
            Look::Error
        } else {
            Look::Warn
        };
        items.push(Item::new(look, pl::DEVICES, n.to_string()));
    } else if d.level == Level::Info && !d.in_progress.is_empty() {
        info.push(Item::info(pl::DEVICES, d.in_progress.len().to_string()));
    }
}

// ---- NAS and DNS ----------------------------------------------------------

/// An area's short name in the ok line and under the big ✓.
fn ok_name(label: &str) -> Option<&'static str> {
    Some(match label {
        pl::DISKS => "dyski",
        pl::CONTAINERS => "kontenery",
        pl::BACKUPS => "kopie",
        pl::UPDATES => "aktualizacje",
        pl::DNS => "DNS",
        _ => return None,
    })
}

fn nas(
    input: &SourceInput<SynologySnapshot>,
    now: DateTime<Tz>,
    items: &mut Vec<Item>,
    info: &mut Vec<Item>,
    ok_areas: &mut Vec<&'static str>,
) -> NasRow {
    let blank = NasRow {
        label: pl::NAS,
        look: Look::Nodata,
        mark: None,
        bar_pct: None,
        value: pl::DASH.to_string(),
    };
    let s = match source(input, now) {
        Source::Live(s) => s,
        Source::Stale(as_of) => {
            items.push(Item::new(Look::Nodata, pl::NAS, as_of));
            return blank;
        }
        Source::Cold => {
            items.push(Item::new(Look::Nodata, pl::NAS, pl::NO_DATA));
            return blank;
        }
    };
    if s.system.as_ref().is_some_and(|a| a.level == Level::Unknown) {
        items.push(Item::new(Look::Nodata, pl::NAS, pl::NO_DATA));
    }
    let mut storage: Option<Row> = None;
    for r in nas_rows(s) {
        let running = s.running_backup.filter(|_| r.label == pl::BACKUPS);
        if let Some(b) = running {
            info.push(Item::info(pl::BACKUP, pl::in_progress(b.pct)));
        }
        if r.look == Look::Info {
            // Storage too: its problems stay on the NAS row, but a scrub or a
            // repair would show nowhere.
            info.push(Item::info(r.label.clone(), info_value(&r)));
        }
        if r.label == pl::STORAGE {
            storage = Some(r);
        } else if r.look == Look::Info {
            // Listed above, so not among the fine areas.
        } else if r.look == Look::Ok && running.is_some() {
            // So is a running backup.
        } else if r.look == Look::Ok {
            ok_areas.extend(ok_name(&r.label));
        } else {
            // Warn, error, or an area that could not be read.
            items.push(Item::new(r.look, r.label, r.value));
        }
    }
    let hot = s.system.as_ref().is_some_and(|a| a.level == Level::Warn);
    let (mut look, bar_pct, pct) = match storage {
        Some(r) => (r.look, r.bar_pct, r.value),
        // A NAS that reports no storage is not known to be fine.
        None => (Look::Nodata, None, pl::DASH.to_string()),
    };
    let value = match s.temperature_c.filter(|_| hot) {
        Some(c) => format!("{}{}{pct}", pl::deg(c), pl::SEP),
        None => pct,
    };
    if hot && look.rank() < Look::Warn.rank() {
        look = Look::Warn;
    }
    NasRow {
        label: pl::NAS,
        look,
        mark: look.is_problem().then(|| look.mark()),
        bar_pct,
        value,
    }
}

/// An info row's value: the area's first reason, else its value (Updates
/// keeps no reasons: its value or the unchecked note).
fn info_value(r: &Row) -> String {
    r.note
        .as_deref()
        .and_then(|n| n.split(pl::PROBLEM_SEP).next())
        .map_or_else(|| r.value.clone(), str::to_string)
}

/// Pi-hole as an item when it needs attention, else a fine area. A failing
/// Pi-hole is the finding, not missing data.
fn dns(
    input: &SourceInput<PiholeSnapshot>,
    home: Option<&str>,
    items: &mut Vec<Item>,
    ok_areas: &mut Vec<&'static str>,
) {
    let r = dns_row(input, home);
    match r.look {
        Look::Ok | Look::Info => ok_areas.push("DNS"),
        Look::Nodata => items.push(Item::new(Look::Nodata, pl::DNS, pl::NO_DATA)),
        Look::Warn | Look::Error => {
            let first = r
                .line2
                .as_deref()
                .and_then(|l| l.split(pl::PROBLEM_SEP).next())
                .unwrap_or(pl::PROBLEM);
            items.push(Item::new(r.look, pl::DNS, first));
        }
    }
}

#[cfg(test)]
mod tests;

//! Renders the real homelab template, embedded and from a directory.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono_tz::Europe::Warsaw;

use crate::board_view::{self, Board, SourceInput, height};
use crate::dashboard::HomelabDashboard;
use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, SynologySnapshot};
use crate::test_support::{
    SampleState, calm_pihole, calm_synology, calm_unifi, sample_config, sample_now, sample_twydo,
    sample_weather, seeded_homelab, task,
};
use crate::twydo::TaskKind;
use crate::unifi::{Level, UnifiSnapshot};
use crate::view::{self, ViewInputs};
use tablica_core::config::BitDepth;
use tablica_core::dashboard::{Active, Dashboard, View};
use tablica_core::render::{MAX_PNG_BYTES, Renderer, TemplateSource};

const STATES: [SampleState; 4] = [
    SampleState::Calm,
    SampleState::Problems,
    SampleState::NoData,
    SampleState::MidnightOutage,
];

fn templates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("templates")
}

fn renderer(src: TemplateSource) -> Renderer {
    let homelab: Arc<dyn Dashboard> = Arc::new(HomelabDashboard::placeholder(Warsaw));
    Renderer::new(src, &Active::from([("homelab", homelab)])).unwrap()
}

fn state_view(state: SampleState) -> View {
    seeded_homelab(state).view(sample_now(state)).unwrap()
}

fn dims(png_bytes: &[u8]) -> (u32, u32, png::BitDepth) {
    let r = png::Decoder::new(std::io::Cursor::new(png_bytes))
        .read_info()
        .unwrap();
    (r.info().width, r.info().height, r.info().bit_depth)
}

fn render(state: SampleState) -> Vec<u8> {
    let png = renderer(TemplateSource::Embedded)
        .render("homelab", &state_view(state), BitDepth::Two)
        .unwrap();
    assert_eq!(dims(&png), (800, 480, png::BitDepth::Two), "{state:?}");
    assert!(png.len() <= MAX_PNG_BYTES, "{state:?}: {} bytes", png.len());
    png
}

fn placeholder_png() -> Vec<u8> {
    let view = HomelabDashboard::placeholder(Warsaw)
        .view(sample_now(SampleState::Calm))
        .unwrap();
    renderer(TemplateSource::Embedded)
        .render("homelab", &view, BitDepth::Two)
        .unwrap()
}

/// Each state draws something of its own, not the placeholder.
fn renders_distinctly(state: SampleState) {
    let png = render(state);
    assert!(png != placeholder_png(), "{state:?} drew the placeholder");
    for other in STATES.into_iter().filter(|s| *s != state) {
        assert!(png != render(other), "{state:?} looks like {other:?}");
    }
}

mod each_sample_state_renders_800x480_2bit {
    use super::*;

    #[test]
    fn calm() {
        renders_distinctly(SampleState::Calm);
    }

    #[test]
    fn problems() {
        renders_distinctly(SampleState::Problems);
    }

    #[test]
    fn nodata() {
        renders_distinctly(SampleState::NoData);
    }

    #[test]
    fn midnight_outage() {
        renders_distinctly(SampleState::MidnightOutage);
    }
}

/// The template's HTML for `view`, before rasterizing.
fn html(view: &View) -> String {
    let mut env = minijinja::Environment::new();
    HomelabDashboard::placeholder(Warsaw).load_templates(&mut env);
    tablica_core::render::register_shared(&mut env);
    env.get_template(view.template)
        .unwrap()
        .render(&view.context)
        .unwrap()
}

#[test]
fn labels_and_counts_come_from_the_view() {
    let calm = html(&state_view(SampleState::Calm));
    assert!(
        calm.contains(r#"<div class="lbl"><div>Sieć</div><div class="up">5&#x2f;5 urządzeń · ⚠ 3 alarmy</div>"#),
        "{calm}"
    );
    assert!(
        calm.contains(r#"<div class="lbl"><div>NAS</div><div class="nt"><div class="up">od 34 dni</div><div class="up">·</div><div class="up tp">41°C</div></div>"#),
        "{calm}"
    );
    assert!(calm.contains(r#"<div>Zaległe</div><div class="n">1</div>"#));
    assert!(!calm.contains("Prognoza"), "{calm}");
}

#[test]
fn placeholder_renders_800x480_2bit() {
    assert_eq!(dims(&placeholder_png()), (800, 480, png::BitDepth::Two));
}

// ---- The status board. ----
//
// Bands come from the view model and the `*_PX` constants of `board_view`,
// which the template mirrors.

/// The right column's content edges in the split view: `.R` starts after the
/// 450 px task column, has a 2 px rule and 18 px padding.
const R_LEFT: u32 = 470;
const R_RIGHT: u32 = 782;
/// The board's top: the shared header, then the 12px `.R` padding.
const BOARD_TOP: u32 = tablica_core::header::HEADER_PX + 12;
/// Three tiles, 100 px wide and 6 px apart, across the column.
const TILE_W: u32 = 100;
const TILE_GAP: u32 = 6;
/// A tile under its section label and its 8px margin.
const TILE_TOP: u32 = BOARD_TOP + board_view::LABEL_PX + 8;
const TILE_H: u32 = 84;

fn tile_xs(i: u32) -> Range<u32> {
    let left = R_LEFT + i * (TILE_W + TILE_GAP);
    left..left + TILE_W
}

/// The whole screen over the calm sample's Twydo and weather, with the
/// health sources as given.
fn board_screen(
    unifi: &tablica_core::cache::Stamped<UnifiSnapshot>,
    synology: &tablica_core::cache::Stamped<SynologySnapshot>,
    pihole: &tablica_core::cache::Stamped<PiholeSnapshot>,
    pihole_failing: bool,
    sync_attention: Option<&str>,
) -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut twydo = sample_twydo(now);
    twydo.data.sync_attention = sync_attention.map(String::from);
    let weather = sample_weather(now);
    view::build(
        now,
        Some(&sample_config()),
        ViewInputs {
            twydo: Some(&twydo),
            weather: Some(&weather),
            unifi: SourceInput {
                data: Some(unifi),
                failing: false,
            },
            synology: SourceInput {
                data: Some(synology),
                failing: false,
            },
            pihole: SourceInput {
                data: Some(pihole),
                failing: pihole_failing,
            },
        },
    )
}

fn board(v: &HomelabView) -> &Board {
    v.right.as_ref().expect("a board")
}

/// Every row's band, top to bottom, the Twydo row last.
fn row_bands(b: &Board) -> Vec<Range<u32>> {
    let mut y = BOARD_TOP;
    if let Some(n) = &b.network {
        y += board_view::LABEL_PX + board_view::TILES_PX;
        if n.strip.is_some() {
            y += board_view::STRIP_PX;
        }
        if b.rows.is_some() || b.twydo.is_some() {
            y += board_view::gap_px(b);
        }
    }
    let rows = b.rows.iter().flat_map(|s| s.rows.iter());
    let mut out = Vec::new();
    if b.rows.is_some() {
        y += board_view::LABEL_PX;
    }
    for r in rows.chain(b.twydo.iter()) {
        let h = board_view::ROW_PX
            + if r.line2.is_some() {
                board_view::LINE2_PX
            } else {
                0
            };
        out.push(y..y + h);
        y += h;
    }
    // The last row has no divider.
    if let Some(last) = out.last_mut() {
        last.end -= 1;
    }
    out
}

/// The NAS label's band, above its 2px rule.
fn nas_label_band(b: &Board) -> Range<u32> {
    let first = row_bands(b)[0].start;
    first - board_view::LABEL_PX..first - 6
}

/// Horizontal runs of `grey` at least `min` px long in row `y`, within `xs`.
fn hruns(px: &[u8], y: u32, xs: Range<u32>, grey: u8, min: u32) -> Vec<Range<u32>> {
    let mut out = Vec::new();
    let mut x = xs.start;
    while x < xs.end {
        let start = x;
        while x < xs.end && px[(y * 800 + x) as usize] == grey {
            x += 1;
        }
        if x - start >= min {
            out.push(start..x);
        }
        x = x.max(start + 1);
    }
    out
}

fn at(px: &[u8], x: u32, y: u32) -> u8 {
    px[(y * 800 + x) as usize]
}

/// The calm sample, as a view model.
fn calm_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    board_screen(
        &calm_unifi(now),
        &calm_synology(now),
        &calm_pihole(now),
        false,
        None,
    )
}

#[test]
fn board_calm_renders() {
    let v = calm_screen();
    let b = board(&v);
    assert_eq!(b.network.as_ref().unwrap().tiles.len(), 3);
    assert_eq!(b.rows.as_ref().unwrap().rows.len(), 6);
    let view = as_view(&v);
    let png = renderer(TemplateSource::Embedded)
        .render("homelab", &view, BitDepth::Two)
        .unwrap();
    assert_eq!(dims(&png), (800, 480, png::BitDepth::Two));
    let px = pixels(&view);
    // Quantised: the 2-bit panel draws only its four greys.
    assert!(px.iter().all(|p| [0, 85, 170, 255].contains(p)));
    // Each tile's hairline: #555 on its left and right edges, halfway down,
    // white just inside.
    let mid = TILE_TOP + TILE_H / 2;
    for i in 0..3 {
        let xs = tile_xs(i);
        assert_eq!(at(&px, xs.start, mid), 85, "tile {i} left edge");
        assert_eq!(at(&px, xs.end - 1, mid), 85, "tile {i} right edge");
        assert_eq!(at(&px, xs.start + 2, mid), 255, "tile {i} inside");
    }
    // A NAS that does not warn: no black tag in its label.
    let label = nas_label_band(b);
    assert!(
        label
            .clone()
            .all(|y| hruns(&px, y, R_LEFT..R_RIGHT, 0, 20).is_empty()),
        "black run in the calm NAS label {label:?}"
    );
    // Nothing below the board, nothing right of the column.
    let bottom = BOARD_TOP + height(b);
    assert!(!ink(&px, R_LEFT..R_RIGHT, bottom + 1..480));
    assert!(!ink(
        &px,
        R_RIGHT + 1..800,
        tablica_core::header::HEADER_PX..480
    ));
}

/// Tiles and strip in every look: WAN down (black), Wi-Fi unreadable (dark
/// grey), wired failing (dashed), an offline device (black strip); a hot
/// NAS, a disk error without details (a black row with no second line), and
/// update counts that could not be read (a no-data row).
fn states_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    let [primary, _] = &mut unifi.data.wans[..] else {
        unreachable!()
    };
    primary.level = Level::Error;
    primary.connected = false;
    primary.down_since = Some(now.with_timezone(&chrono::Utc) - chrono::TimeDelta::minutes(14));
    unifi.data.wifi.level = Level::Unknown;
    unifi.data.wired.level = Level::Warn;
    unifi.data.devices.level = Level::Error;
    unifi.data.devices.offline = vec!["Garage AP".into()];
    unifi.data.devices.online = Some(4);
    let mut synology = calm_synology(now);
    synology.data.system = Some(AreaState {
        level: Level::Warn,
        problems: vec![],
    });
    synology.data.temperature_c = Some(58);
    synology.data.disks = Some(AreaState {
        level: Level::Error,
        problems: vec![],
    });
    synology.data.update_counts = None;
    synology.data.updates = Some(AreaState {
        level: Level::Ok,
        problems: vec![],
    });
    board_screen(&unifi, &synology, &calm_pihole(now), false, None)
}

/// Pi-hole not answering: a black DNS row with its second line.
fn dns_down_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    board_screen(
        &calm_unifi(now),
        &calm_synology(now),
        &calm_pihole(now),
        true,
        None,
    )
}

#[test]
fn board_states_render() {
    let v = states_screen();
    let b = board(&v);
    let net = b.network.as_ref().unwrap();
    let looks: Vec<_> = net.tiles.iter().map(|t| t.look).collect();
    use board_view::Look;
    assert_eq!(looks, [Look::Error, Look::Nodata, Look::Warn]);
    assert_eq!(net.strip.as_ref().map(|s| s.look), Some(Look::Error));
    let rows = b.rows.as_ref().unwrap();
    assert!(rows.hot);
    let labels: Vec<_> = rows
        .rows
        .iter()
        .map(|r| (r.label.as_str(), r.look))
        .collect();
    assert_eq!(
        labels,
        [
            ("Miejsce", Look::Ok),
            ("Dyski", Look::Error),
            ("Kontenery", Look::Ok),
            ("Kopie zapasowe", Look::Ok),
            ("Aktualizacje", Look::Nodata),
            ("DNS", Look::Ok),
        ]
    );
    let px = pixels(&as_view(&v));
    let mid = TILE_TOP + TILE_H / 2;
    // WAN: a black tile, its padding black.
    let wan = tile_xs(0);
    assert!((wan.start + 2..wan.start + 6).all(|x| at(&px, x, mid) == 0));
    // Wi-Fi: dark grey fill.
    let wifi = tile_xs(1);
    assert!((wifi.start + 2..wifi.start + 6).all(|x| at(&px, x, mid) == 85));
    // Wired: a dashed frame, ink and white alternating along its top edge.
    let lan = tile_xs(2);
    let edge: Vec<bool> = (lan.start + 10..lan.end - 10)
        .map(|x| at(&px, x, TILE_TOP) < 255 || at(&px, x, TILE_TOP + 1) < 255)
        .collect();
    let flips = edge.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(flips >= 8, "dashed top edge: {flips} flips in {edge:?}");
    assert!(edge.iter().any(|&on| !on), "the dashed edge has gaps");
    // The strip: black under the tiles, across the column.
    // Above its text, clear of the rounded corners.
    let strip_y = TILE_TOP + TILE_H + 6 + 2;
    assert!(
        !hruns(&px, strip_y, R_LEFT..R_RIGHT, 0, 280).is_empty(),
        "black strip"
    );
    // The hot temperature, and only it: a black tag at the NAS label's right
    // end, about as wide as "58°C" and its padding.
    let label = nas_label_band(b);
    let tag: Vec<Range<u32>> = label
        .clone()
        .flat_map(|y| hruns(&px, y, R_LEFT..R_RIGHT, 0, 20))
        .collect();
    assert!(!tag.is_empty(), "hot tag in {label:?}");
    let widest = crate::measure::text_width("58°C", 12.0, 700.0).ceil() as u32 + 12;
    for run in &tag {
        assert!(run.end + 6 >= R_RIGHT, "tag {run:?} not at the right end");
        assert!(
            run.len() as u32 <= widest,
            "tag {run:?} wider than {widest}"
        );
    }
    let bands = row_bands(b);
    // Disks: a black row, wider than the column by its 8px.
    let disks = &bands[1];
    let y = disks.start + disks.len() as u32 / 2;
    assert!(
        (R_LEFT - 6..R_LEFT + 6).all(|x| at(&px, x, y) == 0),
        "disks row"
    );
    // Updates: no data, its text dark grey and never black.
    let updates = &bands[4];
    let text: Vec<u8> = (updates.start..updates.end - 1)
        .flat_map(|y| (R_LEFT..R_RIGHT).map(move |x| (x, y)))
        .map(|(x, y)| at(&px, x, y))
        .collect();
    assert!(text.contains(&85), "updates text drawn");
    assert!(!text.contains(&0), "updates text is grey, not black");

    let v = dns_down_screen();
    let b = board(&v);
    let dns = b.rows.as_ref().unwrap().rows.last().unwrap();
    assert_eq!((dns.label.as_str(), dns.look), ("DNS", Look::Error));
    assert_eq!(dns.line2.as_deref(), Some("Pi-hole nie odpowiada"));
    let px = pixels(&as_view(&v));
    let band = row_bands(b).last().unwrap().clone();
    assert_eq!(
        band.len() as u32,
        board_view::ROW_PX + board_view::LINE2_PX - 1
    );
    for y in [band.start + 4, band.end - 4] {
        assert!(
            (R_LEFT - 6..R_LEFT + 6).all(|x| at(&px, x, y) == 0),
            "dns row at {y}"
        );
    }
    // White text on it, on both lines.
    for half in [band.start..band.start + 32, band.start + 32..band.end - 1] {
        assert!(
            half.clone()
                .any(|y| (R_LEFT + 20..R_RIGHT - 8).any(|x| at(&px, x, y) == 255)),
            "dns text in {half:?}"
        );
    }
}

/// Every problem at once, Twydo sync included: the board drops second lines
/// and the strip to fit.
fn worst_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let long = "A very long problem description that will never fit in the column";
    let mut unifi = calm_unifi(now);
    for w in &mut unifi.data.wans {
        w.idle = false;
        w.connected = true;
        w.level = Level::Error;
        w.latency_ms = Some(1200);
        w.availability = Some(71.4);
        w.outages_24h = 14;
    }
    unifi.data.devices.level = Level::Error;
    unifi.data.devices.offline = (0..9).map(|i| format!("Access Point Floor {i}")).collect();
    unifi.data.wifi.level = Level::Warn;
    unifi.data.wired.level = Level::Warn;
    unifi.data.updates = Some(12);
    unifi.data.alarms = Some(999);
    let mut synology = calm_synology(now);
    let bad = || {
        Some(AreaState {
            level: Level::Error,
            problems: vec![long.into(), long.into()],
        })
    };
    synology.data.system = bad();
    synology.data.volumes = bad();
    synology.data.disks = bad();
    synology.data.containers = bad();
    synology.data.backups = bad();
    synology.data.updates = bad();
    let mut pihole = calm_pihole(now);
    pihole.data.blocking = false;
    pihole.data.home_zone = Some(false);
    board_screen(
        &unifi,
        &synology,
        &pihole,
        false,
        Some("Sync stalled: remote calendar refused the change"),
    )
}

/// Long titles everywhere, 12 tasks a day, 5 overdue, every area in trouble.
fn worst_case_view() -> View {
    let now = sample_now(SampleState::Calm);
    let long = "Bardzo długi tytuł zadania, który na pewno się nie zmieści w kolumnie";
    let mut v = worst_screen();
    let mut twydo = sample_twydo(now);
    let rows = |prefix: &str, due: &str| -> Vec<_> {
        (0..12)
            .map(|i| {
                let kind = if i % 3 == 0 {
                    TaskKind::Checklist
                } else {
                    TaskKind::Task
                };
                task(&format!("{prefix}{i}"), long, kind, Some(due), false)
            })
            .collect()
    };
    twydo.data.overdue = (0..5)
        .map(|i| {
            task(
                &format!("o{i}"),
                long,
                TaskKind::Task,
                Some("9 days ago"),
                false,
            )
        })
        .collect();
    twydo.data.days = [
        rows("a", "Today 23:59"),
        rows("b", "Tomorrow 10:00"),
        rows("c", "Tue"),
    ];
    v.tasks = Some(crate::tasks_view::build_tasks(Some(&twydo), now, false));
    as_view(&v)
}

/// Blanks the last row's label and checks the pixels change inside its band
/// and nowhere below it: the row is drawn, and within the board's height.
fn last_row_is_drawn(v: &HomelabView) {
    let b = board(v);
    let bottom = BOARD_TOP + height(b);
    assert!(bottom <= 480 - 12, "board ends at {bottom}");
    let band = row_bands(b).last().unwrap().clone();
    assert_eq!(band.end, bottom);
    let base = pixels(&as_view(v));
    let mut blank = v.clone();
    let right = blank.right.as_mut().unwrap();
    match (&mut right.twydo, &mut right.rows) {
        (Some(t), _) => t.label = String::new(),
        (None, Some(s)) => s.rows.last_mut().unwrap().label = String::new(),
        (None, None) => unreachable!(),
    }
    let px = pixels(&as_view(&blank));
    let differs = |ys: Range<u32>| {
        ys.into_iter()
            .any(|y| (R_LEFT - 8..R_RIGHT + 8).any(|x| at(&base, x, y) != at(&px, x, y)))
    };
    assert!(differs(band.clone()), "last row {band:?} not drawn");
    assert!(!differs(bottom..480), "changes below {bottom}");
}

#[test]
fn board_last_row_is_drawn() {
    let calm = calm_screen();
    assert!(board(&calm).twydo.is_none());
    last_row_is_drawn(&calm);

    let worst = worst_screen();
    let b = board(&worst);
    assert!(b.twydo.is_some());
    // The Twydo row is last, without a divider.
    assert_eq!(height(b), 20 + 92 + 18 + 20 + 6 * 33 + 33 - 1);
    last_row_is_drawn(&worst);
}

/// Six rows, the strip and one second line: exactly the column's 387 px.
fn full_budget_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    unifi.data.devices.level = Level::Warn;
    unifi.data.devices.offline = vec!["Garden AP".into()];
    let mut synology = calm_synology(now);
    synology.data.containers = Some(AreaState {
        level: Level::Warn,
        problems: vec!["stopped: app1".into()],
    });
    board_screen(&unifi, &synology, &calm_pihole(now), false, None)
}

#[test]
fn full_budget_board_draws_its_last_row() {
    let v = full_budget_screen();
    let b = board(&v);
    assert!(b.network.as_ref().unwrap().strip.is_some());
    let rows = &b.rows.as_ref().unwrap().rows;
    assert_eq!(rows.len(), 6);
    assert_eq!(rows.iter().filter(|r| r.line2.is_some()).count(), 1);
    assert_eq!(height(b), crate::tasks_view::COLUMN_PX);
    last_row_is_drawn(&v);
}

#[test]
fn second_line_moved_onto_the_first_ends_in_ellipsis() {
    let mut v = long_text_screen();
    let r = &mut v.right.as_mut().unwrap().rows.as_mut().unwrap().rows[2];
    r.note = r.line2.take();
    let b = board(&v);
    let band = row_bands(b)[2].clone();
    let px = pixels(&as_view(&v));
    let ys = band.start..band.start + 32;
    let end = last_ink(&px, R_LEFT..R_RIGHT, ys.clone(), 255).expect("no text");
    assert!(end + 12 >= R_RIGHT, "ends at {end}");
    let dots = crate::measure::text_width("…", 14.0, 400.0).ceil() as u32 + 1;
    let got = clusters(&px, end, dots, ys, 255);
    let last3 = &got[got.len().saturating_sub(3)..];
    assert_eq!(last3.len(), 3, "{got:?}");
    assert!(last3.iter().all(|&w| w <= 4), "{got:?} is not an ellipsis");
    assert!(
        last_ink(&px, R_LEFT..R_RIGHT, band.start + 33..band.end, 255).is_none(),
        "nothing below line 1"
    );
}

/// A 200-character container name, an offline device with a long name and a
/// long spare WAN name: each cut with `…` at its box's right edge.
fn long_text_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let name: String = "container-with-a-very-long-name-"
        .chars()
        .cycle()
        .take(200)
        .collect();
    let mut unifi = calm_unifi(now);
    let [primary, spare] = &mut unifi.data.wans[..] else {
        unreachable!()
    };
    primary.level = Level::Error;
    primary.connected = false;
    spare.idle = false;
    spare.connected = true;
    spare.name = "Backup Internet over the neighbours' fibre line".into();
    unifi.data.devices.level = Level::Warn;
    unifi.data.devices.offline = vec!["Access point in the garden shed behind the garage".into()];
    let mut synology = calm_synology(now);
    synology.data.containers = Some(AreaState {
        level: Level::Warn,
        problems: vec![format!("stopped: {name}")],
    });
    synology.data.updates = None;
    board_screen(&unifi, &synology, &calm_pihole(now), false, None)
}

/// The x of the rightmost pixel in the box that is not `bg`.
fn last_ink(px: &[u8], xs: Range<u32>, ys: Range<u32>, bg: u8) -> Option<u32> {
    xs.rev().find(|&x| ys.clone().any(|y| at(px, x, y) != bg))
}

/// The ink clusters, left to right, in the `w` px ending at `end`: their
/// widths, which tell the `…` glyph's three dots apart from letters.
fn clusters(px: &[u8], end: u32, w: u32, ys: Range<u32>, bg: u8) -> Vec<u32> {
    let mut out = Vec::new();
    let mut run = 0;
    for x in end + 1 - w..=end {
        if ys.clone().any(|y| at(px, x, y) != bg) {
            run += 1;
        } else if run > 0 {
            out.push(run);
            run = 0;
        }
    }
    if run > 0 {
        out.push(run);
    }
    out
}

/// One cut text: where it is drawn, in what, and how to put text there.
struct Cut {
    name: &'static str,
    xs: Range<u32>,
    ys: Range<u32>,
    bg: u8,
    font: f32,
    weight: f32,
    get: fn(&HomelabView) -> String,
    set: fn(&mut HomelabView, String),
}

#[test]
fn long_text_ends_in_ellipsis() {
    let v = long_text_screen();
    let b = board(&v);
    let net = b.network.as_ref().unwrap();
    assert!(net.strip.is_some());
    let html = html(&as_view(&v));
    for rule in [
        ".tile .tt, .tile .big, .tile .m { min-width: 0; overflow: hidden; text-overflow: ellipsis; }",
        ".strip .st { min-width: 0; overflow: hidden; text-overflow: ellipsis;",
        ".row .l2 {",
    ] {
        assert!(html.contains(rule), "{rule}");
    }
    let l2_rule = &html[html.find(".row .l2 {").unwrap()..];
    assert!(l2_rule[..l2_rule.find('}').unwrap()].contains("text-overflow: ellipsis"));

    let wan = tile_xs(0);
    let foot_top = TILE_TOP + 1 + 6 + 22 + 1 + 30 + 1;
    let strip_top = TILE_TOP + TILE_H + 6;
    let containers = row_bands(b)[2].clone();
    let cuts = [
        Cut {
            name: "WAN foot",
            xs: wan.start + 8..wan.end - 8,
            ys: foot_top..foot_top + 16,
            bg: 0,
            font: 13.0,
            weight: 600.0,
            get: |v| board(v).network.as_ref().unwrap().tiles[0].foot.clone(),
            set: |v, s| v.right.as_mut().unwrap().network.as_mut().unwrap().tiles[0].foot = s,
        },
        Cut {
            name: "strip",
            xs: R_LEFT + 8..R_RIGHT - 8,
            ys: strip_top + 2..strip_top + 18,
            bg: 255,
            font: 13.0,
            weight: 700.0,
            get: |v| {
                board(v)
                    .network
                    .as_ref()
                    .unwrap()
                    .strip
                    .as_ref()
                    .unwrap()
                    .text
                    .clone()
            },
            set: |v, s| {
                v.right
                    .as_mut()
                    .unwrap()
                    .network
                    .as_mut()
                    .unwrap()
                    .strip
                    .as_mut()
                    .unwrap()
                    .text = s
            },
        },
        Cut {
            name: "containers line 2",
            xs: R_LEFT + 20..R_RIGHT,
            ys: containers.start + 32..containers.end - 1,
            bg: 255,
            font: 14.0,
            weight: 600.0,
            get: |v| {
                board(v).rows.as_ref().unwrap().rows[2]
                    .line2
                    .clone()
                    .unwrap()
            },
            set: |v, s| v.right.as_mut().unwrap().rows.as_mut().unwrap().rows[2].line2 = Some(s),
        },
    ];
    let px = pixels(&as_view(&v));
    for c in cuts {
        let long = (c.get)(&v);
        let dots = crate::measure::text_width("…", c.font, c.weight).ceil() as u32 + 1;
        let end = last_ink(&px, c.xs.clone(), c.ys.clone(), c.bg)
            .unwrap_or_else(|| panic!("{}: no text", c.name));
        // Cut at the box's edge, not short of it.
        assert!(
            end + 12 >= c.xs.end,
            "{}: ends at {end}, box {:?}",
            c.name,
            c.xs
        );
        // By hand: the longest prefix that fits with "…", drawn without
        // needing a cut.
        let width = (c.xs.end - c.xs.start) as f32;
        let mut prefix: String = long.clone();
        while crate::measure::text_width(&format!("{prefix}…"), c.font, c.weight) > width - 2.0 {
            prefix.pop();
        }
        let mut by_hand = v.clone();
        (c.set)(&mut by_hand, format!("{}…", prefix.trim_end()));
        let hand = pixels(&as_view(&by_hand));
        let hand_end = last_ink(&hand, c.xs.clone(), c.ys.clone(), c.bg).unwrap();
        // The last three ink clusters: the three dots, a few px each, as in
        // the text cut by hand (a pixel either way for subpixel position).
        let last3 = |v: Vec<u32>| v[v.len().saturating_sub(3)..].to_vec();
        let got = last3(clusters(&px, end, dots, c.ys.clone(), c.bg));
        let want = last3(clusters(&hand, hand_end, dots, c.ys.clone(), c.bg));
        assert_eq!(got.len(), 3, "{}: {got:?}", c.name);
        assert_eq!(want.len(), 3, "{}: by hand {want:?}", c.name);
        assert!(
            got.iter().all(|&w| w <= 4),
            "{}: {got:?} is not an ellipsis",
            c.name
        );
        assert!(
            got.iter().zip(&want).all(|(g, w)| g.abs_diff(*w) <= 1),
            "{}: rendered {got:?}, by hand {want:?}",
            c.name
        );
    }
}

/// Every source configured and calm, but nothing fetched yet.
fn cold_start_view() -> View {
    let caches = crate::dashboard::HomelabCaches::default();
    let d = HomelabDashboard::seeded(sample_config(), Warsaw, caches);
    d.view(sample_now(SampleState::Calm)).unwrap()
}

/// Weather only: no task column, no homelab sources.
fn weather_only_view() -> View {
    let cfg = crate::config::HomelabConfig {
        twydo: None,
        unifi: None,
        synology: None,
        pihole: None,
        ..sample_config()
    };
    let caches = crate::test_support::sample_caches(SampleState::Calm);
    let d = HomelabDashboard::seeded(cfg, Warsaw, caches);
    d.view(sample_now(SampleState::Calm)).unwrap()
}

#[test]
fn worst_case_fits() {
    let r = renderer(TemplateSource::Embedded);
    for view in [
        worst_case_view(),
        cold_start_view(),
        weather_only_view(),
        as_view(&states_screen()),
        as_view(&dns_down_screen()),
        as_view(&long_text_screen()),
    ] {
        for depth in [BitDepth::Two, BitDepth::One] {
            let png = r.render("homelab", &view, depth).unwrap();
            assert_eq!((dims(&png).0, dims(&png).1), (800, 480));
            assert!(png.len() <= MAX_PNG_BYTES, "{} bytes", png.len());
        }
    }
}

#[test]
fn embedded_and_dir_templates_match() {
    let embedded = renderer(TemplateSource::Embedded);
    let dir = renderer(TemplateSource::Dir(templates_dir()));
    for state in STATES {
        let view = state_view(state);
        let a = embedded.render("homelab", &view, BitDepth::Two).unwrap();
        let b = dir.render("homelab", &view, BitDepth::Two).unwrap();
        assert_eq!(a, b, "{state:?}");
    }
}

/// Writes preview PNGs to `<workspace root>/target/preview/` for eyeballing against the mockup.
#[test]
fn write_previews() {
    let r = renderer(TemplateSource::Embedded);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    std::fs::create_dir_all(&out).unwrap();
    let jobs = [
        ("calm", state_view(SampleState::Calm)),
        ("problems", state_view(SampleState::Problems)),
        ("nodata", state_view(SampleState::NoData)),
        ("midnight", state_view(SampleState::MidnightOutage)),
        ("worst", worst_case_view()),
        ("cold", cold_start_view()),
        ("weather-only", weather_only_view()),
        ("empty-week", empty_week_view()),
        ("upcoming", upcoming_view()),
        ("tasks-crowded", tasks_crowded_view()),
        ("long-titles", long_titles_view()),
        ("board-states", as_view(&states_screen())),
        ("dns-down", as_view(&dns_down_screen())),
        ("long-text", as_view(&long_text_screen())),
    ];
    for (name, view) in jobs {
        let png = r.render("homelab", &view, BitDepth::Two).unwrap();
        std::fs::write(out.join(format!("homelab-{name}-2bit.png")), png).unwrap();
    }
}

// ---- The task column, pixel by pixel. ----
//
// Each test finds a row's box from the view model and the `*_PX` constants
// the template mirrors, then looks for ink in the rendered PNG.

use crate::measure::{lines, text_width};
use crate::tasks_view::{
    BOX, FULL_W, GAP, HEADER_PX, LABEL_FONT, LABEL_PAD, LABEL_WEIGHT, MORE_PX, MUG_PX, NOTE_PX,
    PILL_FONT, PILL_PAD, PILL_WEIGHT, REPEAT_W, ROW_PX, ROW2_PX, SPLIT_W, TITLE_FONT, TaskColumn,
    title_width,
};
use crate::twydo::{TaskRow, TwydoSnapshot};
use crate::view::HomelabView;
use tablica_core::cache::Stamped;

/// The column's left content edge: the `.L` padding.
const COL_X: u32 = 22;
/// The top of the first section: the shared header, then 12px `.L` padding.
const COL_Y: u32 = tablica_core::header::HEADER_PX + 12;

/// The task column over `twydo` at the calm sample time: split beside the
/// calm right column, or across the full width with no right column.
fn tasks_view(twydo: &Stamped<TwydoSnapshot>, full: bool) -> (View, TaskColumn) {
    let v = homelab_view(twydo, full);
    let col = v.tasks.clone().expect("task column");
    (as_view(&v), col)
}

/// The whole screen's view model for [`tasks_view`].
fn homelab_view(twydo: &Stamped<TwydoSnapshot>, full: bool) -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let cfg = if full {
        crate::config::HomelabConfig {
            unifi: None,
            synology: None,
            pihole: None,
            weather: None,
            ..sample_config()
        }
    } else {
        sample_config()
    };
    let (unifi, synology, weather) = (calm_unifi(now), calm_synology(now), sample_weather(now));
    let pihole = crate::test_support::calm_pihole(now);
    let v: HomelabView = view::build(
        now,
        Some(&cfg),
        ViewInputs {
            twydo: Some(twydo),
            weather: Some(&weather),
            unifi: SourceInput {
                data: Some(&unifi),
                failing: false,
            },
            synology: SourceInput {
                data: Some(&synology),
                failing: false,
            },
            pihole: SourceInput {
                data: Some(&pihole),
                failing: false,
            },
        },
    );
    assert_eq!(v.right.is_none(), full);
    v
}

fn as_view(v: &HomelabView) -> View {
    View {
        template: "homelab.html",
        context: minijinja::Value::from_serialize(v),
    }
}

/// Calm Twydo with nothing overdue, done or due: tests fill in the days.
fn bare_twydo() -> Stamped<TwydoSnapshot> {
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.overdue.clear();
    s.data.days = [vec![], vec![], vec![]];
    s
}

/// The 2-bit render of `view`, one byte per pixel (0 black .. 255 white).
fn pixels(view: &View) -> Vec<u8> {
    let png = renderer(TemplateSource::Embedded)
        .render("homelab", view, BitDepth::Two)
        .unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut out = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut out).unwrap();
    assert_eq!((info.width, info.height, info.line_size), (800, 480, 800));
    out
}

/// Whether any pixel in the box is not white. The box is cut at the
/// screen's bottom edge.
fn ink(px: &[u8], xs: std::ops::Range<u32>, ys: std::ops::Range<u32>) -> bool {
    (ys.start..ys.end.min(480)).any(|y| xs.clone().any(|x| px[(y * 800 + x) as usize] < 255))
}

/// A row's place on screen.
#[derive(Debug, Clone)]
struct RowBox {
    section: String,
    title: String,
    right: Option<String>,
    repeats: bool,
    two_lines: bool,
    /// The label is an overdue row's black tag.
    pill: bool,
    y: u32,
}

impl RowBox {
    fn h(&self) -> u32 {
        if self.two_lines { ROW2_PX } else { ROW_PX }
    }

    /// The vertical band of the title's first (0) or second (1) line, inset
    /// by 2 px so neighbouring lines' antialiasing does not count.
    fn line(&self, n: u32) -> std::ops::Range<u32> {
        let (pad, lh) = (4, 24);
        let top = self.y + pad + n * lh;
        top + 2..top + lh - 2
    }

    /// The title box, left to right.
    fn title_xs(&self, full: bool) -> std::ops::Range<u32> {
        let left = COL_X + (BOX + GAP) as u32;
        let w = title_width(full, self.right.as_deref(), self.pill, self.repeats);
        left..(left as f32 + w).floor() as u32
    }

    /// The repeat icon, left to right: just before the label, or at the
    /// row's right edge without one.
    fn repeat_xs(&self, full: bool) -> std::ops::Range<u32> {
        let label = self.right.as_deref().map_or(0.0, |r| {
            if self.pill {
                GAP + PILL_PAD + text_width(r, PILL_FONT, PILL_WEIGHT)
            } else {
                GAP + LABEL_PAD + text_width(r, LABEL_FONT, LABEL_WEIGHT)
            }
        });
        let end = COL_X as f32 + content_w(full) - label;
        (end - REPEAT_W) as u32..end as u32
    }

    /// The label's ink starts here: the row's right edge less the label.
    fn label_x(&self, full: bool) -> u32 {
        let label = self.right.as_deref().expect("a labeled row");
        (COL_X as f32 + content_w(full) - text_width(label, LABEL_FONT, LABEL_WEIGHT)).floor()
            as u32
    }
}

fn content_w(full: bool) -> f32 {
    if full { FULL_W } else { SPLIT_W }
}

/// Every row's box, walking the column the way the template stacks it.
fn row_boxes(col: &TaskColumn) -> Vec<RowBox> {
    let mut out = Vec::new();
    let mut y = COL_Y + if col.note.is_some() { NOTE_PX } else { 0 };
    for s in &col.sections {
        y += HEADER_PX;
        for r in &s.rows {
            let b = RowBox {
                section: s.title.clone(),
                title: r.title.clone(),
                right: r.right.clone(),
                repeats: r.repeats,
                two_lines: r.two_lines,
                pill: s.overdue,
                y,
            };
            y += b.h();
            out.push(b);
        }
        if s.more.is_some() {
            y += MORE_PX;
        }
    }
    out
}

/// Short Polish words, so a title can be grown to end close to any width.
const FILLERS: [&str; 12] = [
    "serwisu", "sprawie", "pieca", "pana", "tym", "nim", "do", "na", "co", "z", "i", "a",
];

/// Two titles for a row of `font` px text in `width` px: one grown word by
/// word while it still measures as one line, and the same grown on until it
/// is wider than the line itself.
fn near_threshold(font: f32, width: f32) -> (String, String) {
    let grow = |s: &str, ok: &dyn Fn(&str) -> bool| {
        FILLERS.iter().map(|w| format!("{s} {w}")).find(|t| ok(t))
    };
    let mut under = "Zadzwonić".to_string();
    while let Some(t) = grow(&under, &|t| lines(t, font, width) == 1) {
        under = t;
    }
    let mut over = under.clone();
    while text_width(&over, font, 400.0) <= width {
        over.push_str(" i");
    }
    let (u, o) = (
        text_width(&under, font, 400.0),
        text_width(&over, font, 400.0),
    );
    assert!(u > width * 0.92, "under: {u} of {width}");
    assert!(o < width * 1.1, "over: {o} of {width}");
    (under, over)
}

#[test]
fn near_threshold_titles_render_as_measured() {
    for full in [false, true] {
        // A Dziś row with its time and a Wkrótce row with its day, each alone
        // in the column, so below the row is blank.
        for (day, due, label) in [(0, "Today 18:00", "18:00"), (2, "Tue 18:00", "pojutrze")] {
            let (under, over) =
                near_threshold(TITLE_FONT, title_width(full, Some(label), false, false));
            for (title, two) in [(&under, false), (&over, true)] {
                let mut s = bare_twydo();
                s.data.days[day] = vec![task("d", title, TaskKind::Task, Some(due), false)];
                let (view, col) = tasks_view(&s, full);
                let px = pixels(&view);
                let boxes = row_boxes(&col);
                assert_eq!(boxes.len(), 1, "{boxes:?}");
                for b in &boxes {
                    let what = format!("full={full} {b:?}");
                    assert_eq!(b.right.as_deref(), Some(label), "{what}");
                    assert_eq!(b.two_lines, two, "{what}");
                    let xs = b.title_xs(full);
                    assert!(ink(&px, xs.clone(), b.line(0)), "no first line: {what}");
                    assert_eq!(ink(&px, xs.clone(), b.line(1)), two, "second line: {what}");
                    let gap = xs.end + 1..b.label_x(full) - 1;
                    assert!(!gap.is_empty(), "{what}");
                    assert!(
                        !ink(&px, gap.clone(), b.y..b.y + b.h()),
                        "ink between title and label in {gap:?}: {what}"
                    );
                    assert!(
                        ink(&px, b.label_x(full)..xs.end + 40, b.line(0)),
                        "label: {what}"
                    );
                }
            }
        }
    }
}

#[test]
fn repeat_icon_renders_before_the_label() {
    for full in [false, true] {
        let (under, _) = near_threshold(TITLE_FONT, title_width(full, Some("18:00"), false, true));
        let mut s = bare_twydo();
        s.data.days[0] = vec![
            task("a", &under, TaskKind::Task, Some("Today 18:00"), false),
            task("b", "Podlać kwiaty", TaskKind::Task, Some("Today"), false),
            task("c", "Zamówić kawę", TaskKind::Task, Some("Today"), false),
        ];
        s.data.days[0][0].repeats = true;
        s.data.days[0][1].repeats = true;
        let (view, col) = tasks_view(&s, full);
        let px = pixels(&view);
        let boxes = row_boxes(&col);
        assert_eq!(boxes.len(), 3, "{boxes:?}");
        for b in &boxes[..2] {
            let what = format!("full={full} {b:?}");
            assert!(b.repeats && !b.two_lines, "{what}");
            let icon = b.repeat_xs(full);
            assert!(ink(&px, icon.clone(), b.y + 4..b.y + 26), "no icon: {what}");
            // Nothing between the title box and the icon.
            let gap = b.title_xs(full).end + 1..icon.start - 1;
            assert!(
                !ink(&px, gap.clone(), b.y..b.y + b.h()),
                "ink in {gap:?}: {what}"
            );
        }
        let plain = &boxes[2];
        assert!(!plain.repeats);
        assert!(
            !ink(&px, plain.repeat_xs(full), plain.y..plain.y + plain.h()),
            "an icon on a plain row: {plain:?}"
        );
    }
}

#[test]
fn repeat_icon_beside_two_lines_and_a_black_tag() {
    // An overdue repeating task whose title takes two lines: the icon sits
    // before the tag, the title wraps inside its box, and nothing overlaps.
    for full in [false, true] {
        let (_, over) = near_threshold(
            TITLE_FONT,
            title_width(full, Some("2 dni temu"), true, true),
        );
        let mut s = bare_twydo();
        s.data.overdue = vec![TaskRow {
            repeats: true,
            ..task("o", &over, TaskKind::Task, Some("2 days ago"), false)
        }];
        let (view, col) = tasks_view(&s, full);
        let px = pixels(&view);
        let boxes = row_boxes(&col);
        assert_eq!(boxes.len(), 1, "{boxes:?}");
        let b = &boxes[0];
        let what = format!("full={full} {b:?}");
        assert!(b.pill && b.repeats && b.two_lines, "{what}");
        assert_eq!(b.right.as_deref(), Some("2 dni temu"), "{what}");
        let xs = b.title_xs(full);
        assert!(ink(&px, xs.clone(), b.line(1)), "no second line: {what}");
        let icon = b.repeat_xs(full);
        assert!(ink(&px, icon.clone(), b.y + 4..b.y + 26), "no icon: {what}");
        let gap = xs.end + 1..icon.start - 1;
        assert!(
            !ink(&px, gap.clone(), b.y..b.y + b.h()),
            "ink in {gap:?}: {what}"
        );
        // The tag starts a gap after the icon: blank between them, the black
        // tag right of it, its text inside.
        let tag = icon.end + GAP as u32;
        let between = icon.end + 1..tag - 1;
        assert!(
            !ink(&px, between.clone(), b.y..b.y + b.h()),
            "ink in {between:?}: {what}"
        );
        let edge = COL_X + content_w(full) as u32;
        let black = |x: u32, y: u32| px[(y * 800 + x) as usize] == 0;
        assert!(black(tag + 2, b.y + 6), "no tag at {tag}: {what}");
        assert!(black(edge - 3, b.y + 6), "tag short of the edge: {what}");
        assert!(
            (tag + 4..edge - 4).any(|x| !black(x, b.y + 15)),
            "no text in the tag: {what}"
        );
    }
}

#[test]
fn digit_titles_render_as_measured() {
    // Digits are drawn as tabular figures; a title of them that measures as
    // one line must render as one, and one digit more as two.
    for full in [false, true] {
        let width = title_width(full, None, false, false);
        let mut under = "Faktura ".to_string();
        while lines(&format!("{under}1"), TITLE_FONT, width) == 1 {
            under.push('1');
        }
        // Wider than the line itself, past the measuring margin. Measured
        // with proportional digits, this title would fit on one line.
        let mut over = under.clone();
        while text_width(&over, TITLE_FONT, 400.0) <= width {
            over.push('1');
        }
        for (title, two) in [(&under, false), (&over, true)] {
            let mut s = bare_twydo();
            s.data.days[0] = vec![task("d", title, TaskKind::Task, Some("Today"), false)];
            let (view, col) = tasks_view(&s, full);
            let px = pixels(&view);
            let b = &row_boxes(&col)[0];
            let what = format!("full={full} {b:?}");
            assert_eq!(b.two_lines, two, "{what}");
            assert_eq!(ink(&px, b.title_xs(full), b.line(1)), two, "{what}");
        }
    }
}

#[test]
fn oversized_word_breaks_inside_its_box() {
    let url = "https://example.com/very/long/path/that/never/breaks/at/all/";
    assert_eq!(url.len(), 60);
    let mut s = bare_twydo();
    s.data.days[0] = vec![task("d", url, TaskKind::Task, Some("Today"), false)];
    s.data.days[2] = vec![task("a", url, TaskKind::Task, Some("Tue"), false)];
    let (view, col) = tasks_view(&s, false);
    let px = pixels(&view);
    let boxes = row_boxes(&col);
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    // The column's right border starts at 447.
    let right_pad = COL_X + SPLIT_W as u32 + 1..447;
    // Dziś's row has no label and gets the whole width; Wkrótce's ends
    // before its day.
    assert_eq!(boxes[0].right, None);
    assert_eq!(boxes[1].right.as_deref(), Some("pojutrze"));
    for b in &boxes {
        assert!(b.two_lines, "{b:?}");
        let xs = b.title_xs(false);
        if b.right.is_none() {
            assert_eq!(xs.end, COL_X + SPLIT_W as u32, "{b:?}");
        } else {
            let gap = xs.end + 1..b.label_x(false) - 1;
            assert!(
                !ink(&px, gap.clone(), b.y..b.y + b.h()),
                "ink in {gap:?}: {b:?}"
            );
        }
        assert!(ink(&px, xs.clone(), b.line(0)), "first line: {b:?}");
        assert!(ink(&px, xs.clone(), b.line(1)), "second line: {b:?}");
        assert!(
            !ink(&px, right_pad.clone(), b.y..b.y + b.h()),
            "ink right of the title box: {b:?}"
        );
    }
}

#[test]
fn empty_week_renders_mug_centred() {
    let mut s = bare_twydo();
    // Due beyond the week: does not count.
    let today = sample_now(SampleState::Calm).date_naive();
    s.data.upcoming = vec![crate::test_support::task_on(
        "u",
        "Odnowić domenę",
        today + chrono::Days::new(12),
    )];
    let (view, col) = tasks_view(&s, false);
    assert!(col.sections.is_empty(), "{col:?}");
    assert_eq!(col.coffee, Some(crate::text::EMPTY_TODAY));
    let html = html(&view);
    assert!(html.contains(crate::text::EMPTY_TODAY), "{html}");
    assert!(!html.contains("Odnowić domenę"), "{html}");
    let px = pixels(&view);
    // The mug sits centred in the column, blank above and below.
    let end = 480 - 12;
    let y = COL_Y + (end - COL_Y - MUG_PX) / 2;
    let xs = COL_X..COL_X + SPLIT_W as u32;
    assert!(!ink(&px, xs.clone(), COL_Y + 1..y - 1), "ink above {y}");
    assert!(!ink(&px, xs.clone(), y + MUG_PX + 1..end - 1), "ink below");
    // Steam near the block's top, text near its bottom.
    assert!(ink(&px, xs.clone(), y..y + 16));
    assert!(ink(&px, xs, y + MUG_PX - 16..y + MUG_PX));
}

#[test]
fn coffee_text_comes_from_the_view_model() {
    let mut v = homelab_view(&bare_twydo(), false);
    let col = v.tasks.as_mut().unwrap();
    assert_eq!(col.coffee, Some(crate::text::EMPTY_TODAY));
    col.coffee = Some("Herbata też jest dobra.");
    let html = html(&as_view(&v));
    assert!(html.contains("Herbata też jest dobra."), "{html}");
    assert!(!html.contains(crate::text::EMPTY_TODAY), "{html}");
}

#[test]
fn no_mug_with_anything_in_the_week() {
    let mut s = bare_twydo();
    s.data.days[1] = vec![task(
        "t",
        "Zamówić kawę",
        TaskKind::Task,
        Some("Tomorrow"),
        false,
    )];
    let (view, col) = tasks_view(&s, false);
    assert_eq!(col.coffee, None);
    let html = html(&view);
    assert!(!html.contains(r#"class="mug""#), "{html}");
    // Jutro comes right under the header: nothing is kept for Dziś.
    let boxes = row_boxes(&col);
    assert_eq!(boxes[0].y, COL_Y + HEADER_PX);
    let px = pixels(&view);
    assert!(ink(&px, boxes[0].title_xs(false), boxes[0].line(0)));
}

#[test]
fn wkrotce_renders() {
    let today = sample_now(SampleState::Calm).date_naive();
    let mut s = bare_twydo();
    s.data.days[0] = vec![task(
        "d",
        "Zamówić kawę",
        TaskKind::Task,
        Some("Today"),
        false,
    )];
    s.data.upcoming = vec![
        crate::test_support::task_on("u1", "Przegląd auta", today + chrono::Days::new(5)),
        crate::test_support::task_on("u2", "Odnowić domenę", today + chrono::Days::new(6)),
        crate::test_support::task_on("u3", "Urodziny Ani", today + chrono::Days::new(12)),
    ];
    let (view, col) = tasks_view(&s, false);
    let html = html(&view);
    assert!(html.contains(r#"<div>Wkrótce</div>"#), "{html}");
    assert!(!html.contains("Urodziny Ani"), "{html}");
    let boxes: Vec<_> = row_boxes(&col)
        .into_iter()
        .filter(|b| b.section == "Wkrótce")
        .collect();
    assert_eq!(boxes.len(), 2, "{col:?}");
    let px = pixels(&view);
    for b in &boxes {
        assert!(html.contains(&b.title), "{b:?}");
        assert!(ink(&px, b.title_xs(false), b.line(0)), "{b:?}");
        assert!(
            ink(&px, b.label_x(false)..COL_X + SPLIT_W as u32, b.line(0)),
            "{b:?}"
        );
    }
}

/// Nothing overdue or due this week: the coffee mug.
fn empty_week_view() -> View {
    tasks_view(&bare_twydo(), false).0
}

/// The mockup's calm week: Zaległe, Dziś with a time, Wkrótce with
/// relative days, repeating tasks in each.
fn upcoming_view() -> View {
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.days[0][1] = TaskRow {
        repeats: true,
        ..task("d2", "Podlać kwiaty", TaskKind::Task, Some("Today"), false)
    };
    s.data.days[1][0].repeats = true;
    s.data.upcoming = upcoming(&[("Przegląd auta", 4, false), ("Odnowić domenę", 5, false)]);
    tasks_view(&s, false).0
}

/// The mockup's crowded week: every section cut to fit.
fn tasks_crowded_view() -> View {
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.overdue.push(TaskRow {
        repeats: true,
        ..task(
            "o2",
            "Zapłacić czynsz",
            TaskKind::Task,
            Some("Yesterday"),
            false,
        )
    });
    s.data.days[0] = vec![
        task(
            "d1",
            "Zgłoszenie do księgowej",
            TaskKind::Task,
            Some("Today 18:00"),
            false,
        ),
        TaskRow {
            repeats: true,
            ..task("d2", "Podlać kwiaty", TaskKind::Task, Some("Today"), false)
        },
        task(
            "d3",
            "Zaplanować płatności",
            TaskKind::Task,
            Some("Today"),
            false,
        ),
        task("d4", "Kupić baterie", TaskKind::Task, Some("Today"), false),
        task("d5", "Oddać książki", TaskKind::Task, Some("Today"), false),
    ];
    s.data.days[1][0].repeats = true;
    s.data.upcoming = upcoming(&[
        ("Przegląd auta", 3, false),
        ("Odnowić domenę", 4, false),
        ("Urodziny Ani", 5, true),
        ("Zamówić drewno", 6, false),
    ]);
    tasks_view(&s, false).0
}

/// Open tasks due `days` after the calm sample's today.
fn upcoming(rows: &[(&str, u64, bool)]) -> Vec<TaskRow> {
    let today = sample_now(SampleState::Calm).date_naive();
    rows.iter()
        .enumerate()
        .map(|(i, (t, days, rep))| TaskRow {
            repeats: *rep,
            ..crate::test_support::task_on(&format!("u{i}"), t, today + chrono::Days::new(*days))
        })
        .collect()
}

/// Titles that wrap, are clamped, or are one oversized word.
fn long_titles_view() -> View {
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.overdue = vec![task(
        "o",
        "Oddać do biblioteki książki wypożyczone jeszcze we wrześniu przez całą rodzinę",
        TaskKind::Task,
        Some("3 days ago"),
        false,
    )];
    s.data.days[0] = vec![
        task(
            "d1",
            "Zadzwonić do hydraulika w sprawie cieknącego zaworu pod zlewem w łazience na górze, pilnie",
            TaskKind::Task,
            Some("Today 18:00"),
            false,
        ),
        task(
            "d2",
            "Wystawić fakturę",
            TaskKind::Task,
            Some("Today"),
            false,
        ),
    ];
    s.data.days[1] = vec![task(
        "t1",
        "https://example.com/very/long/path/that/never/breaks/at/all/x",
        TaskKind::Task,
        Some("Tomorrow 10:00"),
        false,
    )];
    s.data.days[2] = vec![task(
        "a1",
        "Przejrzeć umowy z dostawcami internetu i prądu przed końcem roku",
        TaskKind::Checklist,
        Some("Tue"),
        false,
    )];
    tasks_view(&s, false).0
}

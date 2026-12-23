//! Renders the real homelab template, embedded and from a directory.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono_tz::Europe::Warsaw;

use crate::board_view::calm::{self, Board};
use crate::board_view::{Look, SourceInput};
use crate::dashboard::HomelabDashboard;
use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, SynologySnapshot};
use crate::test_support::{
    SampleState, all_ok_synology, calm_pihole, calm_synology, calm_unifi, sample_config,
    sample_now, sample_twydo, sample_weather, seeded_homelab, task, worst_health,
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
    let quiet = html(&state_view(SampleState::Calm));
    assert!(
        quiet.contains(r#"<div class="t">Wszystko działa</div>"#),
        "{quiet}"
    );
    assert!(quiet.contains(r#"<div>Zaległe</div><div class="n">1</div>"#));
    assert!(!quiet.contains("Prognoza"), "{quiet}");
    let busy = html(&as_view(&states_screen()));
    assert!(
        busy.contains(r#"<div class="lbl"><div>Do sprawdzenia</div><div class="n">3</div></div>"#),
        "{busy}"
    );
    assert!(busy.contains(r#"<div class="lb">NAS</div>"#), "{busy}");
}

#[test]
fn placeholder_renders_800x480_2bit() {
    assert_eq!(dims(&placeholder_png()), (800, 480, png::BitDepth::Two));
}

// ---- The status board. ----
//
// Bands come from the view model and the `*_PX` constants of `calm`, which
// the template mirrors.

/// The right column's content edges in the split view: `.R` starts after the
/// 450 px task column, has a 2 px rule and 18 px padding.
const R_LEFT: u32 = 470;
const R_RIGHT: u32 = 782;
/// The board's top: the shared header, then the 12px `.R` padding.
const BOARD_TOP: u32 = tablica_core::header::HEADER_PX + 12;
/// The figures' row, under its 8px margin: the 36px number line and the label.
const FIGS_TOP: u32 = BOARD_TOP + 8;
const FIGS_BOTTOM: u32 = BOARD_TOP + calm::FIGURES_PX;
/// The figures share the 312px less two 8px gaps; an error figure grows 1.5.
const FIG_GAP: u32 = 8;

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

/// Each figure's x range: equal shares of what is left after the gaps and
/// an error figure's 8px padding each side, an error figure's 1.5 times larger.
fn fig_xs(b: &Board) -> Vec<Range<u32>> {
    let fig: Vec<(f32, f32)> = b
        .figures
        .iter()
        .map(|f| {
            if f.look == Look::Error {
                (1.5, 16.0)
            } else {
                (1.0, 0.0)
            }
        })
        .collect();
    let padding: f32 = fig.iter().map(|f| f.1).sum();
    let free = (R_RIGHT - R_LEFT - FIG_GAP * (fig.len() as u32 - 1)) as f32 - padding;
    let total: f32 = fig.iter().map(|f| f.0).sum();
    let mut x = R_LEFT as f32;
    fig.iter()
        .map(|&(g, pad)| {
            let w = free * g / total + pad;
            let r = x.round() as u32..(x + w).round() as u32;
            x += w + FIG_GAP as f32;
            r
        })
        .collect()
}

/// The NAS row's band.
fn nas_band(b: &Board) -> Range<u32> {
    let top = if b.figures.is_empty() {
        BOARD_TOP
    } else {
        FIGS_BOTTOM + calm::NAS_GAP_PX
    };
    top..top + calm::NAS_ROW_PX
}

/// Every shown item's band, top to bottom, then the "+N więcej" row's.
fn item_bands(b: &Board) -> (Vec<Range<u32>>, Option<Range<u32>>) {
    let c = b.check.as_ref().expect("a list");
    let mut top = BOARD_TOP;
    if !b.figures.is_empty() {
        top += calm::FIGURES_PX;
    }
    if b.nas.is_some() {
        top = nas_band(b).end;
    }
    let mut y = top + calm::LIST_HEAD_PX;
    let items = c
        .items
        .iter()
        .map(|_| {
            y += calm::ITEM_PX;
            y - calm::ITEM_PX..y
        })
        .collect();
    let more = c.more.as_ref().map(|_| y..y + calm::MORE_PX);
    (items, more)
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

/// The pixels of a box, row by row.
fn area(px: &[u8], xs: Range<u32>, ys: Range<u32>) -> Vec<u8> {
    ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
        .map(|(x, y)| at(px, x, y))
        .collect()
}

/// The calm sample with every area fine, as a view model: the big ✓ alone.
fn calm_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    board_screen(
        &calm_unifi(now),
        &all_ok_synology(now),
        &calm_pihole(now),
        false,
        None,
    )
}

/// The calm sample (updates at info) plus a storage scrub: two notes under
/// the ✓.
fn info_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut synology = calm_synology(now);
    synology.data.volumes = Some(crate::synology::AreaState {
        level: Level::Info,
        problems: vec!["pool p1 scrubbing 12% (volume_1)".into()],
    });
    board_screen(&calm_unifi(now), &synology, &calm_pihole(now), false, None)
}

/// Everything fine and a backup running: one note under the ✓.
fn backup_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut synology = all_ok_synology(now);
    synology.data.running_backup = Some(crate::synology::RunningBackup { pct: Some(42) });
    board_screen(&calm_unifi(now), &synology, &calm_pihole(now), false, None)
}

/// Each note's band, the notes sitting at the column's foot above their
/// "+N więcej"; and that row's band.
fn note_bands(b: &Board) -> (Vec<Range<u32>>, Option<Range<u32>>) {
    let foot = BOARD_TOP + crate::tasks_view::COLUMN_PX;
    let more = b.notes_more.as_ref().map(|_| foot - calm::MORE_PX..foot);
    let end = more.as_ref().map_or(foot, |m| m.start);
    let start = end - calm::ITEM_PX * b.notes.len() as u32;
    let bands = (0..b.notes.len() as u32)
        .map(|i| start + i * calm::ITEM_PX..start + (i + 1) * calm::ITEM_PX)
        .collect();
    (bands, more)
}

/// Whether any pixel in the box is `grey`.
fn has(px: &[u8], xs: Range<u32>, ys: Range<u32>, grey: u8) -> bool {
    area(px, xs, ys).contains(&grey)
}

#[test]
fn info_rows_are_quiet() {
    let v = info_screen();
    let b = board(&v);
    assert_eq!(b.notes.len(), 2, "{:?}", b.notes);
    let px = pixels(&as_view(&v));
    let (bands, _) = note_bands(b);
    for band in &bands {
        let ys = band.start + 4..band.end - 4;
        // The mark: ink in its 18px cell, grey only.
        assert!(has(&px, R_LEFT..R_LEFT + 18, ys.clone(), 85), "no mark");
        assert!(!has(&px, R_LEFT..R_LEFT + 18, ys.clone(), 0), "black mark");
        // Label and value: grey, never black.
        assert!(has(&px, R_LEFT + 26..R_RIGHT, ys.clone(), 85), "no text");
        assert!(!has(&px, R_LEFT + 26..R_RIGHT, ys, 0), "black text");
    }
    // A rule above the first note, across the column.
    let first = bands[0].start;
    let rule = (first - calm::NOTES_HEAD_PX..first)
        .any(|y| hruns(&px, y, R_LEFT..R_RIGHT, 170, 300).len() == 1);
    assert!(rule, "no rule above the notes");
    // The ✓ block above it, in black.
    let top = nas_band(b).end;
    assert!(has(
        &px,
        R_LEFT..R_RIGHT,
        top..first - calm::NOTES_HEAD_PX,
        0
    ));
}

#[test]
fn info_row_in_list_is_quiet() {
    let now = sample_now(SampleState::Calm);
    let mut synology = calm_synology(now);
    synology.data.containers = Some(crate::synology::AreaState {
        level: Level::Warn,
        problems: vec![],
    });
    let v = board_screen(&calm_unifi(now), &synology, &calm_pihole(now), false, None);
    let b = board(&v);
    let looks: Vec<Look> = b
        .check
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.look)
        .collect();
    assert_eq!(looks, [Look::Warn, Look::Info]);
    let px = pixels(&as_view(&v));
    let (bands, _) = item_bands(b);
    let ys = |r: &Range<u32>| r.start + 4..r.end - 4;
    assert!(
        has(&px, R_LEFT..R_RIGHT, ys(&bands[0]), 0),
        "warn not black"
    );
    assert!(
        !has(&px, R_LEFT..R_RIGHT, ys(&bands[1]), 0),
        "info is black"
    );
    assert!(
        has(&px, R_LEFT..R_RIGHT, ys(&bands[1]), 85),
        "info not drawn"
    );
}

#[test]
fn notes_overflow_stays_in_column() {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    unifi.data.devices.level = Level::Info;
    unifi.data.devices.in_progress = vec![crate::unifi::InProgress {
        name: "ap".into(),
        state: "upgrading".into(),
    }];
    let mut synology = calm_synology(now);
    let info = |p: &str| {
        Some(crate::synology::AreaState {
            level: Level::Info,
            problems: vec![p.into()],
        })
    };
    synology.data.volumes = info("pool p1 scrubbing 12% (volume_1)");
    synology.data.disks = info("volume_1 repairing");
    synology.data.containers = info("restarting: app1");
    let v = board_screen(&unifi, &synology, &calm_pihole(now), false, None);
    let b = board(&v);
    assert!(b.notes_more.is_some(), "{:?}", b.notes);
    let px = pixels(&as_view(&v));
    let (bands, more) = note_bands(b);
    let more = more.unwrap();
    assert!(has(&px, R_LEFT..R_RIGHT, more.clone(), 85), "no +N więcej");
    let last = bands.last().unwrap();
    assert!(has(&px, R_LEFT..R_RIGHT, last.start + 4..last.end - 4, 85));
    assert!(more.end <= 480);
}

#[test]
fn all_ok_without_notes_has_no_notes_block() {
    let v = calm_screen();
    assert!(board(&v).notes.is_empty());
    let html = html(&as_view(&v));
    assert!(!html.contains(r#"class="notes""#));
    assert!(!html.contains("allok small"));
    assert!(html.contains(r#"class="allok""#));
}

#[test]
fn board_calm_renders() {
    let v = calm_screen();
    let b = board(&v);
    assert_eq!(b.figures.len(), 3);
    assert!(b.check.is_none());
    assert!(matches!(b.footer, calm::Footer::AllOk { .. }));
    let view = as_view(&v);
    let png = renderer(TemplateSource::Embedded)
        .render("homelab", &view, BitDepth::Two)
        .unwrap();
    assert_eq!(dims(&png), (800, 480, png::BitDepth::Two));
    let px = pixels(&view);
    // Quantised: the 2-bit panel draws only its four greys.
    assert!(px.iter().all(|p| [0, 85, 170, 255].contains(p)));
    // Each figure draws inside its share, roughly centred in it.
    for (i, xs) in fig_xs(b).into_iter().enumerate() {
        let first = (xs.clone()).find(|&x| (FIGS_TOP..FIGS_BOTTOM).any(|y| at(&px, x, y) < 255));
        let last = last_ink(&px, xs.clone(), FIGS_TOP..FIGS_BOTTOM, 255);
        let (Some(first), Some(last)) = (first, last) else {
            panic!("figure {i} not drawn in {xs:?}");
        };
        let (left, right) = (first - xs.start, xs.end - 1 - last);
        assert!(
            left.abs_diff(right) <= 12,
            "figure {i}: margins {left} and {right}"
        );
    }
    // The big ✓: ink around the middle of what is left under the NAS row.
    let below = nas_band(b).end..BOARD_TOP + crate::tasks_view::COLUMN_PX;
    let mid = (below.start + below.end) / 2;
    assert!(ink(&px, R_LEFT + 120..R_RIGHT - 120, mid - 40..mid + 40));
    // Nothing right of the column.
    assert!(!ink(
        &px,
        R_RIGHT + 1..800,
        tablica_core::header::HEADER_PX..480
    ));
}

#[test]
fn calm_has_no_rules() {
    let px = pixels(&as_view(&calm_screen()));
    for y in BOARD_TOP..480 {
        for grey in [0, 85, 170] {
            let runs = hruns(&px, y, R_LEFT..R_RIGHT, grey, 200);
            assert!(runs.is_empty(), "a rule at y={y}: {runs:?}");
        }
    }
}

#[test]
fn nas_row_renders() {
    let v = calm_screen();
    let b = board(&v);
    let nas = b.nas.as_ref().unwrap();
    let pct = u32::from(nas.bar_pct.unwrap());
    let px = pixels(&as_view(&v));
    let band = nas_band(b);
    let mid = (band.start + band.end) / 2;
    // The fill: its share of the 82px inside the bar's border and padding.
    let want = 82 * pct / 100;
    let runs = hruns(&px, mid, R_LEFT..R_RIGHT, 0, 20);
    assert!(
        runs.iter().any(|r| (r.len() as u32).abs_diff(want) <= 3),
        "fill of {want}px in {runs:?}"
    );
}

/// The network in every look: WAN down (black, larger), Wi-Fi unreadable
/// (grey), wired warning (bold label); a hot NAS, a disk error and update
/// counts that could not be read.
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
    let mut synology = calm_synology(now);
    synology.data.system = Some(AreaState {
        level: Level::Warn,
        problems: vec![],
    });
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

/// Pi-hole not answering: a black DNS item.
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
fn figures_render() {
    let v = states_screen();
    let b = board(&v);
    let looks: Vec<_> = b.figures.iter().map(|f| f.look).collect();
    assert_eq!(looks, [Look::Error, Look::Nodata, Look::Warn]);
    let px = pixels(&as_view(&v));
    let xs = fig_xs(b);
    // WAN: a black block across its larger share, near its top edge.
    let runs = hruns(&px, FIGS_TOP + 3, R_LEFT..R_RIGHT, 0, 60);
    let wan = runs.first().expect("black WAN block");
    assert!(wan.start <= xs[0].start + 6, "{wan:?} vs {:?}", xs[0]);
    assert!(
        (wan.len() as u32).abs_diff(xs[0].len() as u32) <= 8,
        "{wan:?} vs {:?}",
        xs[0]
    );
    // Wi-Fi: no data, grey and never black.
    let wifi = area(&px, xs[1].clone(), FIGS_TOP..FIGS_BOTTOM);
    assert!(
        wifi.contains(&85) && !wifi.contains(&0),
        "grey Wi-Fi figure"
    );
    // Wired: a bold black label.
    let label = area(&px, xs[2].clone(), FIGS_BOTTOM - 18..FIGS_BOTTOM);
    assert!(label.contains(&0), "black wired label");
    // The hot NAS: a warn row with the temperature.
    let nas = b.nas.as_ref().unwrap();
    assert_eq!((nas.look, nas.mark), (Look::Warn, Some("⚠")));
    assert!(nas.value.contains("°C"), "{}", nas.value);
}

#[test]
fn items_render() {
    let v = states_screen();
    let b = board(&v);
    let c = b.check.as_ref().unwrap();
    let rows: Vec<_> = c.items.iter().map(|i| (i.label.as_str(), i.look)).collect();
    assert_eq!(
        rows,
        [
            ("Urządzenia", Look::Error),
            ("Dyski", Look::Error),
            ("Aktualizacje", Look::Nodata),
        ]
    );
    let px = pixels(&as_view(&v));
    let (bands, more) = item_bands(b);
    assert!(more.is_none());
    // Errors: black past the column's left edge by 8px.
    for band in &bands[..2] {
        let y = (band.start + band.end) / 2;
        assert!(
            (R_LEFT - 6..R_LEFT).all(|x| at(&px, x, y) == 0),
            "error item at {y}"
        );
    }
    // No data: grey text, never black.
    let nodata = area(&px, R_LEFT..R_RIGHT, bands[2].clone());
    assert!(nodata.contains(&85) && !nodata.contains(&0), "grey item");

    let v = dns_down_screen();
    let b = board(&v);
    let dns = &b.check.as_ref().unwrap().items[0];
    assert_eq!(
        (dns.label.as_str(), dns.look, dns.value.as_str()),
        ("DNS", Look::Error, "Pi-hole nie odpowiada")
    );
    let px = pixels(&as_view(&v));
    let band = item_bands(b).0[0].clone();
    let y = (band.start + band.end) / 2;
    assert!((R_LEFT - 6..R_LEFT).all(|x| at(&px, x, y) == 0));
    // White text on it.
    assert!(area(&px, R_LEFT + 20..R_RIGHT - 8, band).contains(&255));
}

/// Every problem at once, Twydo sync included: the list ends in "+N więcej".
fn worst_screen() -> HomelabView {
    let h = worst_health(sample_now(SampleState::Calm));
    board_screen(&h.unifi, &h.synology, &h.pihole, false, h.sync)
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

/// Blanks the last item's label and value and checks the pixels change
/// inside its band and nowhere below the board: the item is drawn, and
/// within the board's height.
fn last_item_is_drawn(v: &HomelabView) {
    let b = board(v);
    let bottom = BOARD_TOP + calm::height(b);
    assert!(bottom <= 480 - 12, "board ends at {bottom}");
    let band = item_bands(b).0.last().unwrap().clone();
    let base = pixels(&as_view(v));
    let mut blank = v.clone();
    let c = blank.right.as_mut().unwrap().check.as_mut().unwrap();
    let last = c.items.last_mut().unwrap();
    last.label = String::new();
    last.value = String::new();
    let px = pixels(&as_view(&blank));
    let differs = |ys: Range<u32>| {
        ys.into_iter()
            .any(|y| (R_LEFT - 8..R_RIGHT + 8).any(|x| at(&base, x, y) != at(&px, x, y)))
    };
    assert!(differs(band.clone()), "last item {band:?} not drawn");
    assert!(!differs(bottom..480), "changes below {bottom}");
}

#[test]
fn error_nas_row_keeps_its_gap() {
    let v = worst_screen();
    let b = board(&v);
    assert_eq!(b.nas.as_ref().unwrap().look, Look::Error);
    let px = pixels(&as_view(&v));
    let band = nas_band(b);
    for y in [band.start + 3, band.end - 3] {
        assert!(
            (R_LEFT - 6..R_LEFT).all(|x| at(&px, x, y) == 0),
            "NAS row not black at {y}, band {band:?}"
        );
    }
    assert!(
        (R_LEFT - 6..R_LEFT).all(|x| at(&px, x, band.start - 4) == 255),
        "NAS row starts above its band {band:?}"
    );
}

/// The `…` at the end of a line: the last three ink clusters, a few px each.
fn ends_in_ellipsis(px: &[u8], ys: Range<u32>, bg: u8, font: f32, weight: f32) -> bool {
    let Some(end) = last_ink(px, R_LEFT..R_RIGHT, ys.clone(), bg) else {
        return false;
    };
    let dots = crate::measure::text_width("…", font, weight).ceil() as u32 + 1;
    let got = clusters(px, end, dots, ys, bg);
    got.len() >= 3 && got[got.len() - 3..].iter().all(|&w| w <= 4)
}

#[test]
fn short_label_leaves_its_value_whole() {
    let v = dns_down_screen();
    let b = board(&v);
    let band = item_bands(b).0[0].clone();
    let px = pixels(&as_view(&v));
    assert!(
        !ends_in_ellipsis(&px, band.start + 4..band.end - 4, 0, 18.0, 800.0),
        "Pi-hole nie odpowiada was cut"
    );
}

#[test]
fn all_ok_names_every_area() {
    let v = calm_screen();
    let b = board(&v);
    let below = nas_band(b).end..BOARD_TOP + crate::tasks_view::COLUMN_PX;
    let px = pixels(&as_view(&v));
    // The checked line: the lowest ink under the ✓ and its title.
    let bottom = (below.clone())
        .rev()
        .find(|&y| (R_LEFT..R_RIGHT).any(|x| at(&px, x, y) < 255))
        .unwrap();
    assert!(
        !ends_in_ellipsis(&px, bottom - 12..bottom + 1, 255, 13.0, 500.0),
        "the checked areas were cut"
    );
}

#[test]
fn last_item_is_drawn_when_full() {
    for v in [worst_screen(), full_budget_screen()] {
        let b = board(&v);
        let c = b.check.as_ref().unwrap();
        assert!(c.more.is_some(), "{c:?}");
        last_item_is_drawn(&v);
        // The "+N więcej" row is drawn under it.
        let more = item_bands(b).1.unwrap();
        let px = pixels(&as_view(&v));
        assert!(ink(&px, R_LEFT..R_RIGHT, more), "more row");
    }
}

/// Seven problems, all warn: five items and "+2 więcej".
fn full_budget_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    unifi.data.devices.level = Level::Warn;
    unifi.data.devices.offline = vec!["Garden AP".into()];
    let mut synology = calm_synology(now);
    let warn = || {
        Some(AreaState {
            level: Level::Warn,
            problems: vec!["x".into()],
        })
    };
    synology.data.disks = warn();
    synology.data.containers = warn();
    synology.data.backups = warn();
    synology.data.updates = warn();
    let mut pihole = calm_pihole(now);
    pihole.data.blocking = false;
    board_screen(&unifi, &synology, &pihole, false, Some("Sync failing"))
}

/// A long spare WAN name and a long Twydo headline: each cut with `…`; the
/// ok line under them wraps.
fn long_text_screen() -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    let spare = &mut unifi.data.wans[1];
    spare.idle = false;
    spare.connected = true;
    spare.level = Level::Error;
    spare.name = "Backup Internet over the neighbours' fibre line and then some more".into();
    board_screen(
        &unifi,
        // Every NAS area fine, so the ok line names five and wraps.
        &all_ok_synology(now),
        &calm_pihole(now),
        false,
        Some("Sync stalled because the remote calendar refused every change made today"),
    )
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

#[test]
fn long_text_ends_in_ellipsis() {
    let v = long_text_screen();
    let b = board(&v);
    let html = html(&as_view(&v));
    for rule in [
        ".ci .lb { min-width: 0; overflow: hidden; text-overflow: ellipsis; flex: 0 0 auto; max-width: 55%;",
        ".ci .v { margin-left: auto; min-width: 0; overflow: hidden; text-overflow: ellipsis;",
    ] {
        assert!(html.contains(rule), "{rule}");
    }
    let c = b.check.as_ref().unwrap();
    let labels: Vec<_> = c.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels[1], "Synchr. Twydo", "{labels:?}");
    let px = pixels(&as_view(&v));
    let (bands, _) = item_bands(b);
    // The spare WAN: black, its text inside the column.
    let spare = bands[0].clone();
    let end = last_ink(&px, R_LEFT..R_RIGHT + 8, spare.start + 4..spare.end - 4, 0);
    assert!(end.is_some_and(|e| e < R_RIGHT + 8), "{end:?}");
    // Twydo's headline: cut at the column's edge with three dots.
    let twydo = bands[1].clone();
    let ys = twydo.start + 4..twydo.end - 4;
    let end = last_ink(&px, R_LEFT..R_RIGHT, ys.clone(), 255).expect("no text");
    assert!(end + 12 >= R_RIGHT, "ends at {end}");
    let dots = crate::measure::text_width("…", 18.0, 800.0).ceil() as u32 + 1;
    let got = clusters(&px, end, dots, ys, 255);
    let last3 = &got[got.len().saturating_sub(3)..];
    assert_eq!(last3.len(), 3, "{got:?}");
    assert!(last3.iter().all(|&w| w <= 5), "{got:?} is not an ellipsis");
    // The ok line, at the column's foot: too long for one line, so it wraps
    // to a second one instead of being cut.
    assert!(matches!(
        b.footer,
        calm::Footer::OkLine {
            two_lines: true,
            ..
        }
    ));
    let foot = BOARD_TOP + crate::tasks_view::COLUMN_PX;
    let first = foot - 2 * calm::OK_LINE_PX..foot - calm::OK_LINE_PX;
    let second = foot - calm::OK_LINE_PX..foot;
    assert!(
        last_ink(&px, R_LEFT..R_RIGHT, first, 255).is_some(),
        "no first ok line"
    );
    let end = last_ink(&px, R_LEFT..R_RIGHT, second, 255).expect("no second ok line");
    assert!(end + 40 < R_RIGHT, "second ok line ends at {end}: cut?");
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
        ("empty-week-morning", as_view(&free_week_screen(8))),
        ("empty-week", as_view(&free_week_screen(14))),
        ("upcoming", upcoming_view()),
        ("tasks-crowded", tasks_crowded_view()),
        ("long-titles", long_titles_view()),
        ("board-states", as_view(&states_screen())),
        ("dns-down", as_view(&dns_down_screen())),
        ("long-text", as_view(&long_text_screen())),
        ("info", as_view(&info_screen())),
        ("backup", as_view(&backup_screen())),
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
    BOX, COFFEE_PX, FULL_W, GAP, HEADER_PX, LABEL_FONT, LABEL_PAD, LABEL_WEIGHT, MORE_PX, NOTE_PX,
    PILL_FONT, PILL_PAD, PILL_WEIGHT, REPEAT_W, ROW_PX, ROW2_PX, SLOTH_PX, SPLIT_W, TITLE_FONT,
    TaskColumn, title_width,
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
fn empty_week_renders_picture_centred() {
    for (hour, height) in [(8, COFFEE_PX), (14, SLOTH_PX)] {
        let v = free_week_screen(hour);
        let free = v.tasks.as_ref().unwrap().free.expect("a picture");
        let view = as_view(&v);
        let html = html(&view);
        assert!(html.contains(free.text), "{html}");
        let class = format!(r#"class="free {}""#, free.picture);
        assert!(html.contains(&class), "{html}");
        let px = pixels(&view);
        // The picture sits centred in the column, blank above and below.
        let end = 480 - 12;
        let y = COL_Y + (end - COL_Y - height) / 2;
        let xs = COL_X..COL_X + SPLIT_W as u32;
        assert!(!ink(&px, xs.clone(), COL_Y + 1..y - 1), "ink above {y}");
        assert!(!ink(&px, xs.clone(), y + height + 1..end - 1), "ink below");
        // The drawing near the block's top, text near its bottom.
        assert!(ink(&px, xs.clone(), y..y + 16));
        assert!(ink(&px, xs, y + height - 16..y + height));
    }
}

#[test]
fn free_week_text_comes_from_the_view_model() {
    let mut v = free_week_screen(14);
    let free = v.tasks.as_mut().unwrap().free.as_mut().unwrap();
    free.text = "Herbata też jest dobra.";
    let html = html(&as_view(&v));
    assert!(html.contains("Herbata też jest dobra."), "{html}");
    assert!(!html.contains(crate::text::FREE_AFTERNOON), "{html}");
}

#[test]
fn no_picture_with_anything_in_the_week() {
    let mut s = bare_twydo();
    s.data.days[1] = vec![task(
        "t",
        "Zamówić kawę",
        TaskKind::Task,
        Some("Tomorrow"),
        false,
    )];
    let (view, col) = tasks_view(&s, false);
    assert_eq!(col.free, None);
    let html = html(&view);
    assert!(!html.contains(r#"class="free "#), "{html}");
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

/// Nothing overdue or due this week, as the column looks at `hour`.
fn free_week_screen(hour: u32) -> HomelabView {
    use chrono::Timelike;
    let mut v = homelab_view(&bare_twydo(), false);
    let now = sample_now(SampleState::Calm).with_hour(hour).unwrap();
    let twydo = Stamped {
        fetched_at: now.with_timezone(&chrono::Utc),
        ..bare_twydo()
    };
    v.tasks = Some(crate::tasks_view::build_tasks(Some(&twydo), now, false));
    v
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

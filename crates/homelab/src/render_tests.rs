//! Renders the real homelab template, embedded and from a directory.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono_tz::Europe::Warsaw;

use crate::dashboard::HomelabDashboard;
use crate::health_view::SourceInput;
use crate::synology::AreaState;
use crate::test_support::{
    SampleState, calm_synology, calm_unifi, sample_config, sample_now, sample_twydo,
    sample_weather, seeded_homelab, task,
};
use crate::twydo::TaskKind;
use crate::unifi::Level;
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
    env.get_template(view.template)
        .unwrap()
        .render(&view.context)
        .unwrap()
}

/// The compact weather line holds icon, temperature, high/low and rain only:
/// with the condition word the rain time was cut off.
#[test]
fn compact_weather_line_leaves_out_the_condition() {
    let html = html(&state_view(SampleState::Problems));
    let start = html
        .find(r#"<div class="wxs">"#)
        .expect("compact weather line");
    let end = start + html[start..].find(r#"<div class="prob"#).unwrap();
    let line = &html[start..end];
    assert!(line.contains("↑6° ↓1° · deszcz od 15:00"), "{line}");
    assert!(!line.contains("Pochmurno"), "{line}");
}

fn calm_weather_pixels(
    renderer: &Renderer,
    weather: tablica_core::cache::Stamped<tablica_weather::Weather>,
) -> Vec<u8> {
    let state = SampleState::Calm;
    let caches = crate::test_support::sample_caches(state);
    caches
        .weather
        .put(weather.data, weather.fetched_at)
        .unwrap();
    let dashboard = HomelabDashboard::seeded(sample_config(), Warsaw, caches);
    let view = dashboard.view(sample_now(state)).unwrap();
    let png = renderer.render("homelab", &view, BitDepth::Two).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height, info.line_size), (800, 480, 800));
    pixels
}

#[test]
fn calm_weather_details_stay_in_place_as_temperature_changes() {
    let mut weather = sample_weather(sample_now(SampleState::Calm));
    weather.data.current = tablica_weather::Condition::Clear;
    weather.data.today.max_c = -2.0;
    weather.data.today.min_c = -25.0;
    let renderer = renderer(TemplateSource::Embedded);
    let reference = calm_weather_pixels(&renderer, weather.clone());
    assert!(
        reference
            .as_chunks::<800>()
            .0
            .iter()
            .skip(18)
            .take(92)
            .any(|row| { row[648..778].iter().any(|&pixel| pixel < 255) })
    );
    for temperature in [-4.0, -28.0, 35.0] {
        weather.data.current_temp_c = temperature;
        let actual = calm_weather_pixels(&renderer, weather.clone());
        let details_match = reference
            .as_chunks::<800>()
            .0
            .iter()
            .zip(actual.as_chunks::<800>().0.iter())
            .skip(18)
            .take(92)
            .all(|(reference, actual)| reference[648..778] == actual[648..778]);
        assert!(details_match, "weather details shifted at {temperature}°");
    }
}

#[test]
fn calm_weather_draws_the_degree_symbol_at_the_end_of_a_wide_temperature() {
    let mut weather = sample_weather(sample_now(SampleState::Calm));
    weather.data.current_temp_c = -88.0;
    let renderer = renderer(TemplateSource::Embedded);
    let pixels = calm_weather_pixels(&renderer, weather);
    let rightmost_ink = |rows: std::ops::Range<usize>| {
        pixels
            .as_chunks::<800>()
            .0
            .iter()
            .skip(rows.start)
            .take(rows.len())
            .filter_map(|row| row[528..648].iter().rposition(|&pixel| pixel < 255))
            .max()
            .expect("temperature has ink in both halves")
    };
    // The raised degree sign extends beyond the digits. An ellipsis sits on the baseline.
    assert!(rightmost_ink(18..64) > rightmost_ink(64..110) + 8);
}

#[test]
fn calm_weather_with_long_details_keeps_the_forecast_in_place() {
    let now = sample_now(SampleState::Calm);
    let mut weather = sample_weather(now);
    let renderer = renderer(TemplateSource::Embedded);
    let reference = calm_weather_pixels(&renderer, weather.clone());
    weather.data.current = tablica_weather::Condition::PartlyCloudy;
    weather.data.current_temp_c = -28.0;
    weather.data.today.max_c = -12.0;
    weather.data.today.min_c = -28.0;
    weather.fetched_at -= chrono::Duration::minutes(90);
    let actual = calm_weather_pixels(&renderer, weather);
    let forecast_edge = |pixels: &[u8]| {
        pixels
            .as_chunks::<800>()
            .0
            .iter()
            .skip(110)
            .position(|row| row[490] != 255)
            .map(|row| row + 110)
    };
    assert_eq!(forecast_edge(&reference), Some(120));
    assert_eq!(forecast_edge(&actual), Some(120));
}

#[test]
fn signed_forecast_temperatures_fit_on_one_line_inside_each_card() {
    let mut weather = sample_weather(sample_now(SampleState::Calm));
    let renderer = renderer(TemplateSource::Embedded);
    let reference = calm_weather_pixels(&renderer, weather.clone());
    weather.data.tomorrow.max_c = -12.0;
    weather.data.tomorrow.min_c = -25.0;
    for day in &mut weather.data.later {
        day.max_c = -88.0;
        day.min_c = -99.0;
    }
    let actual = calm_weather_pixels(&renderer, weather);

    // Only the middle line inside each card should change. Borders, labels,
    // and everything below the cards should stay in place.
    let card_interiors = [474..567, 579..672, 684..776];
    let mut changed_cards = [false; 3];
    for (index, (&reference, &actual)) in reference.iter().zip(&actual).enumerate() {
        if reference == actual {
            continue;
        }
        let (x, y) = (index % 800, index / 800);
        assert!(
            (145..165).contains(&y),
            "forecast changed outside its temperature line at ({x}, {y})"
        );
        let card = card_interiors
            .iter()
            .position(|interior| interior.contains(&x));
        changed_cards[card.expect("temperature ink stays inside its card")] = true;
    }
    assert_eq!(changed_cards, [true; 3]);
}

#[test]
fn labels_and_counts_come_from_the_view() {
    let calm = html(&state_view(SampleState::Calm));
    assert!(calm.contains(r#"<div class="lbl">Homelab</div>"#));
    assert!(calm.contains(r#"<div>Zaległe</div><div class="cnt">1</div>"#));
}

#[test]
fn placeholder_renders_800x480_2bit() {
    assert_eq!(dims(&placeholder_png()), (800, 480, png::BitDepth::Two));
}

/// Long titles everywhere, 12 tasks a day, 5 overdue, every area in trouble.
fn worst_case_view() -> View {
    let now = sample_now(SampleState::Calm);
    let long = "Bardzo długi tytuł zadania, który na pewno się nie zmieści w kolumnie";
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
    twydo.data.sync_attention = Some("Sync stalled: remote calendar refused the change".into());

    let mut unifi = calm_unifi(now);
    for w in &mut unifi.data.wans {
        w.idle = false;
        w.connected = true;
        w.level = Level::Error;
        w.latency_ms = Some(1200);
        w.availability = Some(71.4);
        w.availability_period_s = Some(86400);
        w.outages_24h = 14;
    }
    unifi.data.devices.level = Level::Error;
    unifi.data.devices.offline = (0..9).map(|i| format!("Access Point Piętro {i}")).collect();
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

    let weather = sample_weather(now);
    let v = view::build(
        now,
        Some(&sample_config()),
        ViewInputs {
            twydo: Some(&twydo),
            weather: Some(&weather),
            unifi: SourceInput {
                data: Some(&unifi),
                failing: false,
            },
            synology: SourceInput {
                data: Some(&synology),
                failing: false,
            },
        },
    );
    View {
        template: "homelab.html",
        context: minijinja::Value::from_serialize(&v),
    }
}

/// A split view with one card of each kind (error, warn, no data) and an
/// Internet chip carrying `⚠` and a note too long for the column.
fn crowded_view() -> View {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    let [primary, spare] = &mut unifi.data.wans[..] else {
        unreachable!()
    };
    primary.level = Level::Info;
    primary.outages_24h = 2;
    spare.idle = false;
    spare.connected = true;
    spare.level = Level::Info;
    spare.latency_ms = Some(31);
    spare.availability = Some(99.12);
    unifi.data.devices.level = Level::Error;
    unifi.data.devices.offline = vec!["SW-Garaż".into()];
    unifi.data.wired.level = Level::Warn;
    unifi.data.updates = Some(1);
    let synology = calm_synology(now);
    let (twydo, weather) = (sample_twydo(now), sample_weather(now));
    let v = view::build(
        now,
        Some(&sample_config()),
        ViewInputs {
            twydo: Some(&twydo),
            weather: Some(&weather),
            unifi: SourceInput {
                data: Some(&unifi),
                failing: false,
            },
            synology: SourceInput {
                data: Some(&synology),
                failing: true,
            },
        },
    );
    as_view(&v)
}

/// A calm split view whose Internet and Sieć rows carry `⚠` and notes too
/// long for the 306 px column, and whose disk is being repaired.
fn info_rows_view() -> View {
    let now = sample_now(SampleState::Calm);
    let mut unifi = calm_unifi(now);
    let [primary, spare] = &mut unifi.data.wans[..] else {
        unreachable!()
    };
    primary.level = Level::Info;
    primary.outages_24h = 2;
    spare.idle = false;
    spare.connected = true;
    spare.level = Level::Info;
    spare.outages_24h = 7;
    unifi.data.devices.level = Level::Info;
    unifi.data.devices.in_progress = ["upgrading", "provisioning"]
        .iter()
        .map(|state| crate::unifi::InProgress {
            name: "AP".into(),
            state: state.to_string(),
        })
        .collect();
    unifi.data.wifi.level = Level::Info;
    unifi.data.wifi.poor_clients = vec!["Kindle".into(), "TV".into(), "Echo".into()];
    let mut synology = calm_synology(now);
    synology.data.volumes = Some(AreaState {
        level: Level::Info,
        problems: vec!["volume_1 repairing".into()],
    });
    let (twydo, weather) = (sample_twydo(now), sample_weather(now));
    let v = view::build(
        now,
        Some(&sample_config()),
        ViewInputs {
            twydo: Some(&twydo),
            weather: Some(&weather),
            unifi: SourceInput {
                data: Some(&unifi),
                failing: false,
            },
            synology: SourceInput {
                data: Some(&synology),
                failing: false,
            },
        },
    );
    as_view(&v)
}

/// The right column's content edges in the split view: `.R` starts after the
/// 450 px task column and has 22 px padding.
const R_LEFT: u32 = 472;
const R_RIGHT: u32 = 778;

/// Vertical runs of one grey at least `min` px tall in column `x`, top to
/// bottom, white left out.
fn runs(px: &[u8], x: u32, min: u32) -> Vec<(u8, std::ops::Range<u32>)> {
    let mut out = Vec::new();
    let mut y = 0;
    while y < 480 {
        let v = px[(y * 800 + x) as usize];
        let start = y;
        while y < 480 && px[(y * 800 + x) as usize] == v {
            y += 1;
        }
        if v != 255 && y - start >= min {
            out.push((v, start..y));
        }
    }
    out
}

#[test]
fn crowded_split_view_draws_each_card_in_its_grey() {
    let view = crowded_view();
    let html = html(&view);
    for kind in ["error", "warn", "nodata"] {
        assert!(
            html.contains(&format!(r#"<div class="prob {kind}">"#)),
            "{kind}: {html}"
        );
    }
    assert!(html.contains("⚠ Internet 13 ms"), "{html}");
    assert!(html.contains("Internet 2: 99,1%"), "{html}");
    assert!(!html.contains("grey"), "{html}");

    let px = pixels(&view);
    // Quantised: the 2-bit panel draws only its four greys.
    assert!(px.iter().all(|p| [0, 85, 170, 255].contains(p)));
    // Inside each card's left padding, below its rounded corner.
    let cards = runs(&px, R_LEFT + 4, 30);
    let greys: Vec<u8> = cards.iter().map(|(v, _)| *v).collect();
    assert_eq!(greys, [0, 170, 85], "{cards:?}");
    // Text: white on the error and no-data cards, black on the warn card.
    // Clear of the rounded corners on the right.
    let text = |ys: &std::ops::Range<u32>, grey: u8| {
        ys.clone()
            .any(|y| (R_LEFT + 50..R_RIGHT - 8).any(|x| px[(y * 800 + x) as usize] == grey))
    };
    assert!(text(&cards[0].1, 255), "error card text");
    assert!(text(&cards[1].1, 0), "warn card text");
    assert!(!text(&cards[1].1, 255), "warn card has no white");
    assert!(text(&cards[2].1, 255), "no-data card text");
    // The icon, in the card's text colour.
    let icon = |ys: &std::ops::Range<u32>, grey: u8| {
        ys.clone()
            .any(|y| (R_LEFT + 12..R_LEFT + 42).any(|x| px[(y * 800 + x) as usize] == grey))
    };
    assert!(icon(&cards[0].1, 255) && icon(&cards[1].1, 0) && icon(&cards[2].1, 255));
    // The chips' long note is cut at the column's edge.
    let chips_top = cards[2].1.end;
    assert!(ink(&px, R_LEFT..R_RIGHT, chips_top..470));
    assert!(!ink(&px, R_RIGHT + 1..800, chips_top..480));
}

#[test]
fn error_icon_is_an_octagon_and_icons_follow_the_card_colour() {
    let dir = templates_dir().join("icons");
    let error = std::fs::read_to_string(dir.join("error.svg")).unwrap();
    assert!(
        error.contains("<polygon") || error.contains("<path"),
        "{error}"
    );
    for icon in ["error.svg", "warn.svg", "clock.svg"] {
        let svg = std::fs::read_to_string(dir.join(icon)).unwrap();
        assert!(svg.contains(r#"stroke="currentColor""#), "{icon}: {svg}");
        assert!(!svg.contains("#fff"), "{icon}: {svg}");
    }
}

#[test]
fn info_rows_cut_their_notes_inside_the_column() {
    let view = info_rows_view();
    let html = html(&view);
    assert!(html.contains("⚠ Internet"), "{html}");
    assert!(html.contains("⚠ Sieć"), "{html}");
    assert!(html.contains("⚠ Dysk"), "{html}");
    assert!(html.contains("odbudowa"), "{html}");
    let px = pixels(&view);
    // The whole right column, top to bottom, stays inside its padding.
    assert!(!ink(&px, R_RIGHT + 1..800, 0..480));
    // The Dysk bar is still drawn: its 90 px border, black, in the column.
    let bar = (0..480).any(|y| {
        px[(y * 800 + R_LEFT) as usize..(y * 800 + R_RIGHT) as usize]
            .windows(86)
            .any(|w| w.iter().all(|&p| p == 0))
    });
    assert!(bar, "no disk bar");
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
        ..sample_config()
    };
    let caches = crate::test_support::sample_caches(SampleState::Calm);
    let d = HomelabDashboard::seeded(cfg, Warsaw, caches);
    d.view(sample_now(SampleState::Calm)).unwrap()
}

#[test]
fn worst_case_fits() {
    let r = renderer(TemplateSource::Embedded);
    for view in [worst_case_view(), cold_start_view(), weather_only_view()] {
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
        ("empty-today", empty_today_view()),
        ("upcoming", upcoming_view()),
        ("long-titles", long_titles_view()),
        ("crowded", crowded_view()),
        ("info-rows", info_rows_view()),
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
    BOX, FULL_W, GAP, HEADER_PX, LABEL_FONT, LABEL_WEIGHT, MORE_PX, MUG_PX, NOTE_PX, ROOMY_BOX,
    ROOMY_FONT, ROOMY_PX, ROOMY2_PX, ROW_PX, ROW2_PX, SPLIT_W, Section, TITLE_FONT, TaskColumn,
    title_width,
};
use crate::twydo::TwydoSnapshot;
use crate::view::HomelabView;
use tablica_core::cache::Stamped;

/// The column's left content edge: the `.L` padding.
const COL_X: u32 = 22;
/// The top of the first section: padding 18, date 34, its margin 6.
const COL_Y: u32 = 58;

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
            weather: None,
            ..sample_config()
        }
    } else {
        sample_config()
    };
    let (unifi, synology, weather) = (calm_unifi(now), calm_synology(now), sample_weather(now));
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
    s.data.completed_today.clear();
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

/// Whether any pixel in the box is not white.
fn ink(px: &[u8], xs: std::ops::Range<u32>, ys: std::ops::Range<u32>) -> bool {
    ys.into_iter()
        .any(|y| xs.clone().any(|x| px[(y * 800 + x) as usize] < 255))
}

/// A row's place on screen.
#[derive(Debug, Clone)]
struct RowBox {
    section: String,
    title: String,
    right: Option<String>,
    roomy: bool,
    two_lines: bool,
    y: u32,
}

impl RowBox {
    fn h(&self) -> u32 {
        match (self.roomy, self.two_lines) {
            (false, false) => ROW_PX,
            (false, true) => ROW2_PX,
            (true, false) => ROOMY_PX,
            (true, true) => ROOMY2_PX,
        }
    }

    /// The vertical band of the title's first (0) or second (1) line, inset
    /// by 2 px so neighbouring lines' antialiasing does not count.
    fn line(&self, n: u32) -> std::ops::Range<u32> {
        let (pad, lh) = if self.roomy { (6, 28) } else { (4, 24) };
        let top = self.y + pad + n * lh;
        top + 2..top + lh - 2
    }

    /// The title box, left to right.
    fn title_xs(&self, full: bool) -> std::ops::Range<u32> {
        let check = if self.roomy { ROOMY_BOX } else { BOX };
        let left = COL_X + (check + GAP) as u32;
        let w = title_width(full, self.roomy, self.right.as_deref());
        left..(left as f32 + w).floor() as u32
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
    let mut walk = |s: &Section, y: &mut u32| {
        *y += HEADER_PX;
        for r in &s.rows {
            let b = RowBox {
                section: s.title.clone(),
                title: r.title.clone(),
                right: r.right.clone(),
                roomy: s.roomy,
                two_lines: r.two_lines,
                y: *y,
            };
            *y += b.h();
            out.push(b);
        }
        if s.empty {
            *y += if s.roomy { ROOMY_PX } else { ROW_PX };
        }
        if s.more.is_some() {
            *y += MORE_PX;
        }
    };
    if col.today.is_some() {
        let top = y;
        col.overdue
            .iter()
            .chain(&col.today)
            .for_each(|s| walk(s, &mut y));
        y = top + col.top_px;
    }
    col.days.iter().for_each(|s| walk(s, &mut y));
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
    assert!(u > width * 0.93, "under: {u} of {width}");
    assert!(o < width * 1.1, "over: {o} of {width}");
    (under, over)
}

#[test]
fn near_threshold_titles_render_as_measured() {
    for full in [false, true] {
        let roomy = near_threshold(ROOMY_FONT, title_width(full, true, Some("18:00")));
        let compact = near_threshold(TITLE_FONT, title_width(full, false, Some("18:00")));
        for (pick, two) in [(0, false), (1, true)] {
            let get = |p: &(String, String)| if pick == 0 { p.0.clone() } else { p.1.clone() };
            let mut s = bare_twydo();
            // The row is the last one in its half, so below it is blank.
            s.data.days[0] = vec![task(
                "d",
                &get(&roomy),
                TaskKind::Task,
                Some("Today 18:00"),
                false,
            )];
            s.data.days[2] = vec![task(
                "a",
                &get(&compact),
                TaskKind::Task,
                Some("Tue 18:00"),
                false,
            )];
            let (view, col) = tasks_view(&s, full);
            let px = pixels(&view);
            let boxes = row_boxes(&col);
            assert_eq!(boxes.len(), 2, "{boxes:?}");
            for b in &boxes {
                let what = format!("full={full} {b:?}");
                assert_eq!(b.right.as_deref(), Some("18:00"), "{what}");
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
    for b in &boxes {
        assert!(b.two_lines && b.right.is_none(), "{b:?}");
        let xs = b.title_xs(false);
        assert_eq!(xs.end, COL_X + SPLIT_W as u32, "{b:?}");
        assert!(ink(&px, xs.clone(), b.line(0)), "first line: {b:?}");
        assert!(ink(&px, xs.clone(), b.line(1)), "second line: {b:?}");
        assert!(
            !ink(&px, right_pad.clone(), b.y..b.y + b.h()),
            "ink right of the title box: {b:?}"
        );
    }
}

/// Asserts the top block holds `h` px of ink-bearing content centred in the
/// space from `from` to the block's end, with blank bands above and below.
fn assert_centred(px: &[u8], col: &TaskColumn, from: u32, h: u32) -> std::ops::Range<u32> {
    let end = COL_Y + col.top_px;
    let y = from + (end - from - h) / 2;
    let xs = COL_X..COL_X + SPLIT_W as u32;
    assert!(y >= from + 8, "no room to centre: {from}..{end} for {h}");
    assert!(!ink(px, xs.clone(), from + 1..y - 1), "ink above {y}");
    assert!(
        !ink(px, xs.clone(), y + h + 1..end - 1),
        "ink below {}",
        y + h
    );
    y..y + h
}

#[test]
fn empty_today_renders_mug() {
    let mut s = bare_twydo();
    s.data.days[1] = vec![task(
        "t",
        "Zamówić kawę",
        TaskKind::Task,
        Some("Tomorrow"),
        false,
    )];
    let (view, col) = tasks_view(&s, false);
    assert_eq!(col.empty_today.map(|e| e.mug), Some(true), "{col:?}");
    assert!(html(&view).contains(crate::text::EMPTY_TODAY));
    let px = pixels(&view);
    // The mug sits centred in what Dziś's header leaves of the top block.
    let mug = assert_centred(&px, &col, COL_Y + HEADER_PX, MUG_PX);
    let xs = COL_X..COL_X + SPLIT_W as u32;
    // Steam near the block's top, text near its bottom: the block is where
    // it should be, not merely somewhere inside the blank-checked span.
    assert!(ink(&px, xs.clone(), mug.start..mug.start + 16), "{mug:?}");
    assert!(ink(&px, xs.clone(), mug.end - 16..mug.end), "{mug:?}");
}

#[test]
fn empty_today_text_comes_from_the_view_model() {
    let mut s = bare_twydo();
    s.data.days[1] = vec![task("t", "Kawa", TaskKind::Task, Some("Tomorrow"), false)];
    let mut v = homelab_view(&s, false);
    let e = v.tasks.as_mut().unwrap().empty_today.as_mut().unwrap();
    assert_eq!(e.text, crate::text::EMPTY_TODAY);
    e.text = "Herbata też jest dobra.";
    let html = html(&as_view(&v));
    assert!(html.contains("Herbata też jest dobra."), "{html}");
    assert!(!html.contains(crate::text::EMPTY_TODAY), "{html}");
}

#[test]
fn empty_today_without_room_renders_the_text_row() {
    // Zaległe 72 + Dziś's header 32 + the mug 120 = 224 > 212, the top half
    // left by two full days below.
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.days[0].clear();
    s.data.completed_today.clear();
    s.data.days[2].push(task(
        "a2",
        "Odebrać paczkę",
        TaskKind::Task,
        Some("Tue"),
        false,
    ));
    let (view, col) = tasks_view(&s, false);
    assert_eq!(col.empty_today.map(|e| e.mug), Some(false), "{col:?}");
    assert_eq!(col.top_px, 212, "{col:?}");
    let html = html(&view);
    assert!(html.contains(crate::text::EMPTY_TODAY), "{html}");
    assert!(!html.contains(r#"class="mug""#), "{html}");
    let px = pixels(&view);
    // One roomy row, centred under Zaległe and Dziś's header.
    let row = assert_centred(&px, &col, COL_Y + 2 * HEADER_PX + ROOMY_PX, ROOMY_PX);
    let xs = COL_X + (ROOMY_BOX + GAP) as u32..COL_X + SPLIT_W as u32;
    assert!(ink(&px, xs, row.start + 8..row.start + 32), "{row:?}");
}

#[test]
fn top_block_clips_its_overflow() {
    // A view model that claims a smaller top block than its rows need: the
    // rows must be cut at the block's edge, not drawn over the bottom half.
    let mut s = bare_twydo();
    s.data.days[0] = (0..3)
        .map(|i| {
            task(
                &format!("d{i}"),
                "Zamówić kawę",
                TaskKind::Task,
                Some("Today"),
                false,
            )
        })
        .collect();
    let mut v = homelab_view(&s, false);
    let col = v.tasks.as_mut().unwrap();
    col.days.clear();
    col.top_px = HEADER_PX + ROOMY_PX;
    let px = pixels(&as_view(&v));
    let end = COL_Y + HEADER_PX + ROOMY_PX;
    assert!(!ink(&px, COL_X..COL_X + SPLIT_W as u32, end + 1..470));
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
        crate::test_support::task_on("u2", "Odnowić domenę", today + chrono::Days::new(12)),
    ];
    let (view, col) = tasks_view(&s, false);
    let html = html(&view);
    assert!(html.contains(r#"<div>Wkrótce</div>"#), "{html}");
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

/// Dziś with nothing on it, the mug under Zaległe.
fn empty_today_view() -> View {
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.days[0].clear();
    s.data.completed_today.clear();
    tasks_view(&s, false).0
}

/// Nothing tomorrow or the day after: Wkrótce lists what is coming.
fn upcoming_view() -> View {
    let today = sample_now(SampleState::Calm).date_naive();
    let mut s = sample_twydo(sample_now(SampleState::Calm));
    s.data.days[1].clear();
    s.data.days[2].clear();
    s.data.upcoming = [
        ("Przegląd auta", 3),
        ("Odnowić domenę tablica.example", 5),
        (
            "Wymienić filtr w oczyszczaczu powietrza w sypialni na piętrze",
            9,
        ),
        ("Zapłacić podatek od nieruchomości", 15),
        ("Urodziny Ani", 20),
        ("Zamówić drewno", 30),
    ]
    .iter()
    .enumerate()
    .map(|(i, (t, d))| {
        crate::test_support::task_on(&format!("u{i}"), t, today + chrono::Days::new(*d))
    })
    .collect();
    tasks_view(&s, false).0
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

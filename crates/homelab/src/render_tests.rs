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
    tablica_core::render::register_shared(&mut env);
    env.get_template(view.template)
        .unwrap()
        .render(&view.context)
        .unwrap()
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
    // Three tiles across the 470..782 content, 8px apart.
    let card_interiors = [472..567, 579..674, 685..780];
    let mut changed_cards = [false; 3];
    for (index, (&reference, &actual)) in reference.iter().zip(&actual).enumerate() {
        if reference == actual {
            continue;
        }
        let (x, y) = (index % 800, index / 800);
        assert!(
            (160..190).contains(&y),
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
    assert!(calm.contains(r#"<div class="lbl">Prognoza</div>"#));
    assert!(calm.contains(r#"<div class="lbl sp">Homelab</div>"#));
    assert!(calm.contains(r#"<div>Zaległe</div><div class="n">1</div>"#));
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
    let pihole = crate::test_support::calm_pihole(now);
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
            pihole: SourceInput {
                data: Some(&pihole),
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
    let pihole = crate::test_support::calm_pihole(now);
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
            pihole: SourceInput {
                data: Some(&pihole),
                failing: false,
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
    let pihole = crate::test_support::calm_pihole(now);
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
            pihole: SourceInput {
                data: Some(&pihole),
                failing: false,
            },
        },
    );
    as_view(&v)
}

/// The right column's content edges in the split view: `.R` starts after the
/// 450 px task column, has a 2 px rule and 18 px padding.
const R_LEFT: u32 = 470;
const R_RIGHT: u32 = 782;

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
            html.contains(&format!(r#"<div class="prob {kind}"#)),
            "{kind}: {html}"
        );
    }
    assert!(html.contains("⚠ Internet 13 ms"), "{html}");
    assert!(html.contains("Internet 2: 99,1%"), "{html}");
    let markup = &html[html.find("</style>").unwrap()..];
    assert!(!markup.contains("grey"), "{markup}");

    let px = pixels(&view);
    // Quantised: the 2-bit panel draws only its four greys.
    assert!(px.iter().all(|p| [0, 85, 170, 255].contains(p)));
    // Inside each card's left padding, below its rounded corner: the error
    // card solid black, the no-data card solid dark grey, and between them
    // the warn card's dot pattern, light grey on every other row.
    let x = R_LEFT + 4;
    let solid = runs(&px, x, 30);
    let greys: Vec<u8> = solid.iter().map(|(v, _)| *v).collect();
    assert_eq!(greys, [0, 85], "{solid:?}");
    let between = solid[0].1.end..solid[1].1.start;
    let dots: Vec<u32> = between
        .clone()
        .filter(|&y| px[(y * 800 + x) as usize] == 170)
        .collect();
    // The longest chain two rows apart; antialiased card edges add strays.
    let mut chains: Vec<Vec<u32>> = Vec::new();
    for &y in &dots {
        match chains.last_mut() {
            Some(c) if y - c[c.len() - 1] == 2 => c.push(y),
            _ => chains.push(vec![y]),
        }
    }
    let chain = chains.iter().max_by_key(|c| c.len()).unwrap();
    let warn = chain[0]..chain[chain.len() - 1] + 1;
    assert!(warn.len() >= 30, "warn card {warn:?} in {dots:?}");
    let cards = [solid[0].clone(), (170, warn), solid[1].clone()];
    // Text: white on the error and no-data cards, black on the dotted warn card.
    // Clear of the rounded corners on the right.
    let text = |ys: &std::ops::Range<u32>, grey: u8| {
        ys.clone()
            .any(|y| (R_LEFT + 50..R_RIGHT - 8).any(|x| px[(y * 800 + x) as usize] == grey))
    };
    assert!(text(&cards[0].1, 255), "error card text");
    assert!(text(&cards[1].1, 0), "warn card text");
    assert!(
        text(&cards[1].1, 255) && text(&cards[1].1, 170),
        "warn card is the dot pattern"
    );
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
    // The right column under the shared header (whose rule spans the screen)
    // stays inside its padding.
    let body = tablica_core::header::HEADER_PX..480;
    assert!(!ink(&px, R_RIGHT + 1..800, body.clone()));
    // The Dysk bar is still drawn: the straight top of its rounded 90 px
    // border, a black run of 70..=90 px with white on both sides (the section
    // labels' rules span the whole column, so they are longer).
    let bar = body.into_iter().any(|y| {
        let row = &px[(y * 800 + R_LEFT) as usize..(y * 800 + R_RIGHT) as usize];
        let mut runs = row.split(|&p| p != 0).map(<[u8]>::len);
        runs.any(|n| (70..=90).contains(&n))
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
        pihole: None,
        ..sample_config()
    };
    let caches = crate::test_support::sample_caches(SampleState::Calm);
    let d = HomelabDashboard::seeded(cfg, Warsaw, caches);
    d.view(sample_now(SampleState::Calm)).unwrap()
}

/// The calm split view from the sample caches, with UniFi and Pi-hole as given.
fn calm_split(unifi: &Stamped<crate::unifi::UnifiSnapshot>, pihole_failing: bool) -> HomelabView {
    let now = sample_now(SampleState::Calm);
    let (twydo, weather, synology) = (sample_twydo(now), sample_weather(now), calm_synology(now));
    let pihole = crate::test_support::calm_pihole(now);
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
                data: Some(&synology),
                failing: false,
            },
            pihole: SourceInput {
                data: Some(&pihole),
                failing: pihole_failing,
            },
        },
    )
}

/// Calm, with the most rows the column gets: both quiet rows shown.
fn calm_full() -> HomelabView {
    let mut unifi = calm_unifi(sample_now(SampleState::Calm));
    unifi.data.updates = Some(1);
    calm_split(&unifi, false)
}

fn calm_full_view() -> View {
    as_view(&calm_full())
}

/// Pi-hole not answering, everything else healthy: one black card and chips.
fn dns_down_view() -> View {
    as_view(&calm_split(
        &calm_unifi(sample_now(SampleState::Calm)),
        true,
    ))
}

#[test]
fn calm_full_last_row_is_drawn() {
    let full = calm_full();
    let right = full.right.as_ref().unwrap();
    let labels: Vec<&str> = right.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Internet",
            "Sieć",
            "DNS",
            "NAS",
            "Dysk",
            "Aktualizacje",
            "Alarmy"
        ]
    );
    // The column clips what overflows. Blank one row's label and see where
    // the pixels change: the last row's label must be drawn as tall as the
    // row above it, below it.
    let base = pixels(&as_view(&full));
    let label_band = |row: usize| -> std::ops::Range<u32> {
        let mut blank = full.clone();
        blank.right.as_mut().unwrap().rows[row].label = String::new();
        let px = pixels(&as_view(&blank));
        let changed: Vec<u32> = (0..480u32)
            .filter(|y| {
                (R_LEFT..R_RIGHT)
                    .any(|x| base[(y * 800 + x) as usize] != px[(y * 800 + x) as usize])
            })
            .collect();
        assert!(!changed.is_empty(), "row {row} label is not drawn");
        changed[0]..changed[changed.len() - 1] + 1
    };
    let (above, last) = (label_band(5), label_band(6));
    assert!(last.start >= above.end, "{above:?} {last:?}");
    assert!(
        last.len() + 1 >= above.len(),
        "last label clipped: {above:?} {last:?}"
    );
    assert!(last.end < 480);
}

#[test]
fn dns_down_is_one_error_card() {
    let v = calm_split(&calm_unifi(sample_now(SampleState::Calm)), true);
    let right = v.right.unwrap();
    let headlines: Vec<&str> = right.cards.iter().map(|c| c.headline.as_str()).collect();
    assert_eq!(headlines, ["DNS nie działa"]);
    assert!(!right.chips.iter().any(|c| c.text.contains("DNS")));
}

#[test]
fn worst_case_fits() {
    let r = renderer(TemplateSource::Embedded);
    for view in [
        worst_case_view(),
        cold_start_view(),
        weather_only_view(),
        calm_full_view(),
        dns_down_view(),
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
        ("crowded", crowded_view()),
        ("info-rows", info_rows_view()),
        ("calm-full", calm_full_view()),
        ("dns-down", dns_down_view()),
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

#[test]
fn more_cards_line_stays_above_the_footer() {
    let view = worst_case_view();
    let html = html(&view);
    assert!(html.contains(r#"<div class="morec">"#), "{html}");
    assert!(html.contains(r#"<div class="chips">"#), "{html}");
    let px = pixels(&view);
    // Below the last card: the "+N" line, a blank gap, then the chips.
    let cards_end = runs(&px, R_LEFT + 4, 30).last().unwrap().1.end;
    let inked: Vec<bool> = (cards_end..480)
        .map(|y| ink(&px, R_LEFT..R_RIGHT, y..y + 1))
        .collect();
    let mut bands = 0;
    for (i, &on) in inked.iter().enumerate() {
        if on && (i == 0 || !inked[i - 1]) {
            bands += 1;
        }
    }
    assert!(
        bands >= 2,
        "the +N line and the chips are not apart: {bands}"
    );
}

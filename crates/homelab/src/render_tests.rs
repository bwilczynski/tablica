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
    unifi.data.devices.names = (0..9).map(|i| format!("Access Point Piętro {i}")).collect();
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
    ];
    for (name, view) in jobs {
        let png = r.render("homelab", &view, BitDepth::Two).unwrap();
        std::fs::write(out.join(format!("homelab-{name}-2bit.png")), png).unwrap();
    }
}

//! Renders the real family templates, embedded and from a directory.

use std::path::{Path, PathBuf};

use crate::sources::librus::school_calendar::SchoolEvent;
use crate::test_support::{
    date, sample_inputs, sample_view_morning, seeded_family, time, warsaw, worst_case_inputs,
    worst_case_view,
};
use crate::view::FamilyView;
use tablica_core::config::BitDepth;
use tablica_core::dashboard::{Active, View};
use tablica_core::render::{MAX_PNG_BYTES, Renderer, TemplateSource};

fn templates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("templates")
}

fn renderer(src: TemplateSource) -> Renderer {
    let dir = tempfile::tempdir().unwrap();
    Renderer::new(src, &Active::from([("family", seeded_family(dir.path()))])).unwrap()
}

fn family_view(view: FamilyView) -> View {
    View {
        template: "family.html",
        context: minijinja::Value::from_serialize(view),
    }
}

fn dims(png_bytes: &[u8]) -> (u32, u32, png::BitDepth) {
    let r = png::Decoder::new(std::io::Cursor::new(png_bytes))
        .read_info()
        .unwrap();
    (r.info().width, r.info().height, r.info().bit_depth)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn family_render_is_valid_png() {
    let r = renderer(TemplateSource::Embedded);
    for (depth, bits) in [
        (BitDepth::Two, png::BitDepth::Two),
        (BitDepth::One, png::BitDepth::One),
    ] {
        let png = r
            .render("family", &family_view(sample_view_morning()), depth)
            .unwrap();
        assert_eq!(dims(&png), (800, 480, bits));
        assert!(png.len() <= MAX_PNG_BYTES, "{} bytes", png.len());
    }
}

#[test]
fn worst_case_family_render_fits_size_limit() {
    let r = renderer(TemplateSource::Embedded);
    for depth in [BitDepth::Two, BitDepth::One] {
        let png = r
            .render("family", &family_view(worst_case_view()), depth)
            .unwrap();
        assert_eq!((dims(&png).0, dims(&png).1), (800, 480));
        assert!(png.len() <= MAX_PNG_BYTES, "{} bytes", png.len());
    }
}

#[test]
fn secondary_subject_lines_respect_the_rendered_limit() {
    let renderer = renderer(TemplateSource::Embedded);
    let render = |limit| {
        let mut view = school_events_view();
        view.kids[1].summary.as_mut().unwrap().subject_line_limit = limit;
        renderer
            .render("family", &family_view(view), BitDepth::Two)
            .unwrap()
    };
    let two_lines = render(2);
    assert!(render(1) != two_lines);
    assert!(render(3) != two_lines);
}

#[test]
fn day_events_overflow_render_fits_size_limit() {
    let view = day_events_overflow_view();
    assert!(view.kids[0].featured.as_ref().unwrap().more.is_some());
    let png = renderer(TemplateSource::Embedded)
        .render("family", &family_view(view), BitDepth::Two)
        .unwrap();
    assert_eq!((dims(&png).0, dims(&png).1), (800, 480));
    assert!(png.len() <= MAX_PNG_BYTES, "{} bytes", png.len());
}

#[test]
fn embedded_and_dir_templates_match() {
    let embedded = renderer(TemplateSource::Embedded);
    let dir = renderer(TemplateSource::Dir(templates_dir()));
    let view = family_view(sample_view_morning());
    let a = embedded.render("family", &view, BitDepth::Two).unwrap();
    let b = dir.render("family", &view, BitDepth::Two).unwrap();
    assert_eq!(a, b);
}

/// Writes preview PNGs to `<workspace root>/target/preview/` for eyeballing against the mockup.
#[test]
fn write_previews() {
    let r = renderer(TemplateSource::Embedded);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    std::fs::create_dir_all(&out).unwrap();
    let jobs = [
        ("family-morning-2bit", family_preview(7), BitDepth::Two),
        ("family-evening-2bit", family_preview(19), BitDepth::Two),
        ("family-morning-1bit", family_preview(7), BitDepth::One),
        ("family-worst-2bit", worst_case_view(), BitDepth::Two),
        (
            "family-school-events-2bit",
            school_events_view(),
            BitDepth::Two,
        ),
        (
            "family-day-events-overflow-2bit",
            day_events_overflow_view(),
            BitDepth::Two,
        ),
        (
            "family-summary-events-2bit",
            summary_events_view(),
            BitDepth::Two,
        ),
    ];
    for (name, view, depth) in jobs {
        let png = r.render("family", &family_view(view), depth).unwrap();
        assert!(png.len() <= MAX_PNG_BYTES, "{name}: {} bytes", png.len());
        std::fs::write(out.join(format!("{name}.png")), png).unwrap();
    }
}

fn family_preview(hour: u32) -> FamilyView {
    let now = warsaw(2026, 11, 25, hour, 0);
    let mut sample = sample_inputs(now);
    sample.timetables[0].as_mut().unwrap().data.school_events = vec![
        SchoolEvent {
            id: None,
            date: date(2026, 11, 25),
            title: "Sprawdzian · Ułamki".into(),
            subject: Some("Matematyka".into()),
            lesson_number: None,
            start: None,
        },
        SchoolEvent {
            id: None,
            date: date(2026, 11, 26),
            title: "Kartkówka · Budowa atomu".into(),
            subject: Some("Chemia".into()),
            lesson_number: None,
            start: None,
        },
    ];
    sample.timetables[1].as_mut().unwrap().data.school_events = vec![
        SchoolEvent {
            id: None,
            date: date(2026, 11, 25),
            title: "Zebranie z rodzicami".into(),
            subject: None,
            lesson_number: None,
            start: Some(time(17, 0)),
        },
        SchoolEvent {
            id: None,
            date: date(2026, 11, 26),
            title: "Wyjście do teatru".into(),
            subject: None,
            lesson_number: None,
            start: None,
        },
        SchoolEvent {
            id: None,
            date: date(2026, 11, 27),
            title: "Dzień otwarty".into(),
            subject: None,
            lesson_number: None,
            start: Some(time(11, 0)),
        },
    ];
    crate::view::build(&sample.inputs(now))
}

fn school_events_view() -> FamilyView {
    let now = warsaw(2026, 11, 25, 7, 0);
    let mut sample = worst_case_inputs(now);
    let today = date(2026, 11, 25);
    let mut events: Vec<_> = [
        ("Edukacja wczesnoszkolna", "Kartkówka · Godziny"),
        ("Język angielski rozszerzony", "Projekt · Moje miasto"),
        ("Matematyka", "Sprawdzian · Ułamki"),
        ("Muzyka", "Przesłuchanie"),
    ]
    .into_iter()
    .map(|(subject, title)| SchoolEvent {
        id: None,
        date: today,
        title: title.into(),
        subject: Some(subject.into()),
        lesson_number: None,
        start: None,
    })
    .collect();
    events.extend([
        SchoolEvent {
            id: None,
            date: today,
            title: "Zebranie z rodzicami".into(),
            subject: None,
            lesson_number: None,
            start: Some(time(17, 0)),
        },
        SchoolEvent {
            id: None,
            date: date(2026, 11, 26),
            title: "Dzień otwarty".into(),
            subject: None,
            lesson_number: None,
            start: Some(time(11, 0)),
        },
    ]);
    sample.timetables[0].as_mut().unwrap().data.school_events = events;
    crate::view::build(&sample.inputs(now))
}

#[test]
fn dir_reload_after_editing_included_svg() {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&templates_dir(), tmp.path());
    let r = renderer(TemplateSource::Dir(tmp.path().to_path_buf()));
    let view = family_view(sample_view_morning());
    // The sample's current weather is cloudy, so the header includes this icon.
    let icon = tmp.path().join("icons/cloudy.svg");
    assert!(icon.exists());
    let before = r.render("family", &view, BitDepth::Two).unwrap();
    std::fs::write(
        &icon,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="0" y="0" width="24" height="24" fill="black"/></svg>"#,
    )
    .unwrap();
    let after = r.render("family", &view, BitDepth::Two).unwrap();
    assert_ne!(before, after);
}

/// A full first day whose unmatched events overflow into "+N więcej".
fn day_events_overflow_view() -> FamilyView {
    let now = warsaw(2026, 11, 25, 7, 0);
    let mut sample = worst_case_inputs(now);
    let tt = sample.timetables[0].as_mut().unwrap();
    tt.fetched_at -= chrono::Duration::days(2);
    tt.data.school_calendar_failed = true;
    tt.data.school_events = (1..=10)
        .map(|n| SchoolEvent {
            id: None,
            date: date(2026, 11, 25),
            title: format!("Zebranie klasowe {n}"),
            subject: None,
            lesson_number: None,
            start: Some(time(16, n)),
        })
        .collect();
    crate::view::build(&sample.inputs(now))
}

/// A next school day with more events than its two-line summary line holds.
fn summary_events_view() -> FamilyView {
    let now = warsaw(2026, 11, 25, 7, 0);
    let mut sample = sample_inputs(now);
    sample.timetables[0].as_mut().unwrap().data.school_events = [
        ("Kartkówka · Budowa atomu", Some("Chemia"), None),
        ("Sprawdzian · Mechanika", Some("Fizyka"), None),
        (
            "Wycieczka do Centrum Nauki Kopernik",
            None,
            Some(time(12, 0)),
        ),
        ("Zebranie z rodzicami", None, Some(time(17, 0))),
    ]
    .into_iter()
    .map(|(title, subject, start)| SchoolEvent {
        id: None,
        date: date(2026, 11, 26),
        title: title.into(),
        subject: subject.map(str::to_owned),
        lesson_number: None,
        start,
    })
    .collect();
    crate::view::build(&sample.inputs(now))
}

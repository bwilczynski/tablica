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
    // The sample's current weather is cloudy, so the shared header includes
    // this icon; a copy in the directory overrides core's.
    let icon = tmp.path().join("shared/icons/cloudy.svg");
    std::fs::create_dir_all(icon.parent().unwrap()).unwrap();
    let core_icon =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/templates/shared/icons/cloudy.svg");
    std::fs::copy(core_icon, &icon).unwrap();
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

// ---- Kid column rows, pixel by pixel. ----

/// 8-bit grey pixels of a 2-bit render, row-major.
fn gray(png_bytes: &[u8]) -> Vec<u8> {
    let mut d = png::Decoder::new(std::io::Cursor::new(png_bytes));
    d.set_transformations(png::Transformations::EXPAND);
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    buf
}

/// The y of each light-grey row rule in the first kid column: a run of
/// #aaa pixels across x 500..520, the column's right end.
fn kid1_rules(px: &[u8]) -> Vec<u32> {
    (0..480u32)
        .filter(|&y| (500..520u32).all(|x| px[(y * 800 + x) as usize] == 170))
        .collect()
}

/// Kid 1's full day with an assessment under every lesson, a stale
/// timetable and a failed school-calendar refresh: more rows than fit.
fn lessons_overflow_view() -> FamilyView {
    let now = warsaw(2026, 11, 25, 7, 0);
    let mut sample = worst_case_inputs(now);
    let today = date(2026, 11, 25);
    let tt = sample.timetables[0].as_mut().unwrap();
    tt.fetched_at = now.with_timezone(&chrono::Utc) - chrono::Duration::days(2);
    tt.data.school_calendar_failed = true;
    let subjects: Vec<String> = tt
        .data
        .days
        .values()
        .next()
        .unwrap()
        .iter()
        .map(|l| l.subject.clone())
        .collect();
    tt.data.school_events = subjects
        .into_iter()
        .map(|subject| SchoolEvent {
            id: None,
            date: today,
            title: "Kartkówka · Powtórka".into(),
            subject: Some(subject),
            lesson_number: None,
            start: None,
        })
        .collect();
    crate::view::build(&sample.inputs(now))
}

#[test]
fn kid_rows_keep_their_budgeted_height_and_all_are_drawn() {
    use crate::view::{COMPACT_LESSON_PX, DAY_EVENT_PX, LESSON_EVENT_PX, LESSON_PX};
    let r = renderer(TemplateSource::Embedded);
    for (name, view) in [
        ("morning", family_preview(7)),
        ("worst", worst_case_view()),
        ("school-events", school_events_view()),
        ("overflow", day_events_overflow_view()),
        ("lessons-overflow", lessons_overflow_view()),
    ] {
        let kid = &view.kids[0];
        let featured = kid.featured.as_ref().unwrap();
        let row = if kid.compact_lessons {
            COMPACT_LESSON_PX
        } else {
            LESSON_PX
        };
        let mut mins: Vec<u32> = featured
            .lessons
            .iter()
            .map(|l| row + LESSON_EVENT_PX * u32::from(!l.events.is_empty()))
            .collect();
        mins.extend(featured.events.iter().map(|_| DAY_EVENT_PX));
        let png = r
            .render("family", &family_view(view.clone()), BitDepth::Two)
            .unwrap();
        let rules = kid1_rules(&gray(&png));
        assert_eq!(rules.len(), mins.len(), "{name}: rules at {rules:?}");
        // Each row ends at its rule; the first starts under the 2px black rule
        // that closes the name row (69 header + 12 padding + 30 name row).
        let mut top = 69 + 12 + 30;
        for (i, (&y, &min)) in rules.iter().zip(&mins).enumerate() {
            assert!(
                y + 1 - top >= min,
                "{name}: row {i} is {}px, budget {min}",
                y + 1 - top
            );
            top = y + 1;
        }
        // A "+N więcej" line under the rows fits above the column's bottom.
        if featured.more.is_some() {
            let last = rules.last().copied().unwrap_or(top);
            assert!(
                last + 1 + 15 <= 480 - 12,
                "{name}: +N line cut off below {last}"
            );
        }
    }
    let v = lessons_overflow_view();
    assert!(
        v.kids[0].featured.as_ref().unwrap().more.is_some(),
        "the fixture overflows"
    );
}

#[test]
fn a_long_event_description_leaves_room_for_the_next_event() {
    use crate::view::LessonEvent;
    let long = LessonEvent {
        kind: Some("Sprawdzian".into()),
        detail: Some("Ułamki zwykłe i dziesiętne, działania i zadania tekstowe".into()),
    };
    let next = LessonEvent {
        kind: Some("Kartkówka".into()),
        detail: Some("Wiersz".into()),
    };
    let render = |events: Vec<LessonEvent>| {
        let mut v = family_preview(7);
        v.kids[0].featured.as_mut().unwrap().lessons[0].events = events;
        let png = renderer(TemplateSource::Embedded)
            .render("family", &family_view(v), BitDepth::Two)
            .unwrap();
        gray(&png)
    };
    let (one, two) = (render(vec![long.clone()]), render(vec![long, next]));
    // Kid 1's first lesson row, under its name row.
    let differs = (111..170u32)
        .any(|y| (276..538u32).any(|x| one[(y * 800 + x) as usize] != two[(y * 800 + x) as usize]));
    assert!(differs, "the second event is pushed out of sight");
}

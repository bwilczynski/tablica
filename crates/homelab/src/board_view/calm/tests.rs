use super::*;
use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, RunningBackup, SynologySnapshot};
use crate::tasks_view::COLUMN_PX;
use crate::test_support::{all_ok_synology, calm_pihole, calm_synology, calm_unifi, worst_health};
use crate::text;
use crate::text::pl;
use crate::unifi::{InProgress, Level, UnifiSnapshot};
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use chrono_tz::Europe::Warsaw;
use chrono_tz::Tz;
use tablica_core::cache::Stamped;

// Fixture helpers, as in `board_view/tests.rs`, which goes with the old board.

const HOME: &str = "nas.home.example";

fn now() -> DateTime<Tz> {
    Warsaw.with_ymd_and_hms(2026, 12, 18, 14, 30, 0).unwrap()
}

struct Fx {
    u: Stamped<UnifiSnapshot>,
    s: Stamped<SynologySnapshot>,
    p: Stamped<PiholeSnapshot>,
    sync: Option<&'static str>,
}

/// Every area ok: nothing at info.
fn calm() -> Fx {
    Fx {
        s: all_ok_synology(now()),
        ..sample()
    }
}

/// The mockup's sample: updates are at info.
fn sample() -> Fx {
    Fx {
        u: calm_unifi(now()),
        s: calm_synology(now()),
        p: calm_pihole(now()),
        sync: None,
    }
}

fn ok<T>(s: &Stamped<T>) -> Option<SourceInput<'_, T>> {
    Some(SourceInput {
        data: Some(s),
        failing: false,
    })
}

fn failing<T>(s: Option<&Stamped<T>>) -> Option<SourceInput<'_, T>> {
    Some(SourceInput {
        data: s,
        failing: true,
    })
}

fn cold<'a, T>() -> Option<SourceInput<'a, T>> {
    Some(SourceInput {
        data: None,
        failing: false,
    })
}

fn inputs<'a>(
    unifi: Option<SourceInput<'a, UnifiSnapshot>>,
    synology: Option<SourceInput<'a, SynologySnapshot>>,
    pihole: Option<SourceInput<'a, PiholeSnapshot>>,
    sync: Option<&'a str>,
) -> HealthInputs<'a> {
    HealthInputs {
        now: now(),
        unifi,
        synology,
        pihole,
        pihole_home: Some(HOME),
        twydo_sync: sync,
    }
}

impl Fx {
    fn board(&self) -> Board {
        build(
            &inputs(ok(&self.u), ok(&self.s), ok(&self.p), self.sync),
            false,
        )
    }
}

fn area(level: Level, problems: &[&str]) -> Option<AreaState> {
    Some(AreaState {
        level,
        problems: problems.iter().map(|s| s.to_string()).collect(),
    })
}

fn fig<'b>(b: &'b Board, icon: &str) -> &'b Figure {
    b.figures.iter().find(|f| f.icon == icon).expect(icon)
}

fn items(b: &Board) -> Vec<(Look, &str, &str)> {
    b.check.as_ref().map_or_else(Vec::new, |c| {
        c.items
            .iter()
            .map(|i| (i.look, i.label.as_str(), i.value.as_str()))
            .collect()
    })
}

fn item<'b>(b: &'b Board, label: &str) -> &'b Item {
    b.check
        .as_ref()
        .and_then(|c| c.items.iter().find(|i| i.label == label))
        .expect(label)
}

fn has_item(b: &Board, label: &str) -> bool {
    items(b).iter().any(|(_, l, _)| *l == label)
}

// ---- calm ---------------------------------------------------------------

#[test]
fn calm_is_all_ok() {
    let fx = calm();
    let b = fx.board();
    let latency = fx.u.data.wans[0].latency_ms.unwrap().to_string();
    let wifi = fx.u.data.wifi.clients.unwrap();
    let lan = fx.u.data.wired.clients.unwrap();
    assert_eq!(
        b.figures,
        vec![
            Figure {
                icon: "wan",
                look: Look::Ok,
                big: latency,
                unit: Some(pl::MS.into()),
                label: pl::INTERNET.into(),
            },
            Figure {
                icon: "wifi",
                look: Look::Ok,
                big: wifi.to_string(),
                unit: None,
                label: pl::clients(wifi).into(),
            },
            Figure {
                icon: "lan",
                look: Look::Ok,
                big: lan.to_string(),
                unit: None,
                label: pl::clients(lan).into(),
            },
        ]
    );
    let pct = fx.s.data.volume_used_pct.unwrap();
    assert_eq!(
        b.nas,
        Some(NasRow {
            label: pl::NAS,
            look: Look::Ok,
            mark: None,
            bar_pct: Some(pct.round() as u8),
            value: pl::pct0(pct),
        })
    );
    assert_eq!(b.check, None);
    assert_eq!(
        b.footer,
        Footer::AllOk {
            title: pl::ALL_OK,
            checked: pl::checked(&["dyski", "kontenery", "kopie", "aktualizacje", "DNS"]),
        }
    );
}

// ---- network figures ----------------------------------------------------

#[test]
fn wan_down_figure_is_error() {
    let mut fx = calm();
    let w = &mut fx.u.data.wans[0];
    w.level = Level::Error;
    w.connected = false;
    w.down_since = Some((now() - TimeDelta::minutes(14)).with_timezone(&Utc));
    let b = fx.board();
    let f = fig(&b, "wan");
    assert_eq!(
        (f.look, f.big.as_str(), f.unit.as_deref(), f.label.as_str()),
        (Look::Error, pl::OFFLINE, None, "od 14 min")
    );
    // The figure says it; no item repeats it.
    assert!(!has_item(&b, pl::INTERNET_ITEM));
}

#[test]
fn weak_wan_is_listed() {
    let mut fx = calm();
    fx.u.data.wans[0].level = Level::Warn;
    fx.u.data.wans[0].outages_24h = 2;
    let availability = fx.u.data.wans[0].availability.unwrap();
    let b = fx.board();
    let f = fig(&b, "wan");
    assert_eq!(
        (f.look, f.label.clone()),
        (Look::Warn, format!("⚠ {}", pl::outages(2)))
    );
    let i = item(&b, pl::INTERNET_ITEM);
    assert_eq!(
        (i.look, i.mark, i.value.clone()),
        (Look::Warn, "⚠", pl::pct2(availability))
    );
    assert!(!matches!(b.footer, Footer::AllOk { .. }));
}

#[test]
fn wifi_info_label_is_foot_and_not_listed() {
    let mut fx = calm();
    fx.u.data.wifi.level = Level::Info;
    fx.u.data.wifi.poor_clients = vec!["a".into(), "b".into()];
    let b = fx.board();
    let f = fig(&b, "wifi");
    assert_eq!((f.look, f.label.clone()), (Look::Info, pl::weak(2)));
    assert_eq!(b.check, None);
    assert!(matches!(b.footer, Footer::AllOk { .. }));
}

#[test]
fn spare_wan_and_devices_become_items() {
    let mut fx = calm();
    let spare = &mut fx.u.data.wans[1];
    spare.idle = false;
    spare.connected = false;
    spare.level = Level::Error;
    let spare_name = spare.name.clone();
    let d = &mut fx.u.data.devices;
    d.level = Level::Warn;
    d.offline = vec!["ap".into(), "sw".into()];
    d.pending = vec!["new".into()];
    d.in_progress = vec![InProgress {
        name: "up".into(),
        state: "upgrading".into(),
    }];
    let b = fx.board();
    assert_eq!(
        items(&b),
        vec![
            (Look::Error, spare_name.as_str(), pl::OFFLINE),
            (Look::Warn, pl::DEVICES, "3"),
        ]
    );
}

#[test]
fn spare_wan_with_outages_is_valued_by_them() {
    let mut fx = calm();
    let spare = &mut fx.u.data.wans[1];
    spare.idle = false;
    spare.connected = true;
    spare.level = Level::Warn;
    spare.outages_24h = 3;
    let name = spare.name.clone();
    assert_eq!(item(&fx.board(), &name).value, pl::outages(3));
}

// ---- the list -----------------------------------------------------------

#[test]
fn items_worst_first() {
    let mut fx = calm();
    fx.s.data.containers = area(Level::Warn, &["stopped: x"]);
    fx.s.data.backups = area(Level::Error, &["failed: y"]);
    fx.s.data.disks = area(Level::Warn, &[]);
    fx.sync = Some("sync stuck");
    let b = fx.board();
    let labels: Vec<_> = items(&b).iter().map(|(_, l, _)| *l).collect();
    assert_eq!(
        labels,
        vec![pl::BACKUPS, pl::DISKS, pl::CONTAINERS, pl::TWYDO_SYNC]
    );
    let c = b.check.as_ref().unwrap();
    assert_eq!((c.count, c.more.as_deref()), (4, None));
    assert_eq!(item(&b, pl::BACKUPS).mark, "✗");
    assert_eq!(
        item(&b, pl::TWYDO_SYNC).value,
        pl::sync_headline("sync stuck")
    );
    // The fine areas still get their line.
    assert_eq!(
        b.footer,
        Footer::OkLine {
            text: pl::ok_line(&["aktualizacje", "DNS"]),
            two_lines: false,
        }
    );
}

// ---- info ----------------------------------------------------------------

fn note_items(b: &Board) -> Vec<(Look, &str, &str, &str)> {
    b.notes
        .iter()
        .map(|i| (i.look, i.mark, i.label.as_str(), i.value.as_str()))
        .collect()
}

#[test]
fn info_area_is_a_quiet_note() {
    let mut fx = calm();
    fx.s.data.disks = area(Level::Info, &["volume_1 repairing"]);
    let b = fx.board();
    assert_eq!(b.check, None);
    let repairing = pl::nas_problem(pl::DISKS, "volume_1 repairing");
    assert_eq!(
        note_items(&b),
        vec![(Look::Info, "", pl::DISKS, repairing.as_str())]
    );
    assert_eq!(
        b.footer,
        Footer::AllOk {
            title: pl::ALL_OK,
            checked: pl::checked(&["kontenery", "kopie", "aktualizacje", "DNS"]),
        }
    );
}

#[test]
fn storage_scrub_is_an_info_row() {
    let mut fx = calm();
    fx.s.data.volumes = area(Level::Info, &["pool p1 scrubbing 12% (volume_1)"]);
    let b = fx.board();
    assert_eq!(
        note_items(&b),
        vec![(Look::Info, "", pl::STORAGE, "sprawdzanie 12%")]
    );
    let nas = b.nas.unwrap();
    assert_eq!((nas.mark, nas.bar_pct), (None, Some(73)));
}

#[test]
fn running_backup_is_a_note() {
    let mut fx = calm();
    fx.s.data.running_backup = Some(RunningBackup { pct: Some(4) });
    let b = fx.board();
    assert_eq!(b.check, None);
    assert_eq!(
        note_items(&b),
        vec![(Look::Info, "", "Kopia zapasowa", "w toku 4%")]
    );
    assert_eq!(
        b.footer,
        Footer::AllOk {
            title: pl::ALL_OK,
            checked: pl::checked(&["dyski", "kontenery", "aktualizacje", "DNS"]),
        }
    );
}

#[test]
fn running_backup_beside_a_failed_one() {
    let mut fx = calm();
    fx.s.data.backups = area(Level::Error, &["failed: y"]);
    fx.s.data.running_backup = Some(RunningBackup { pct: None });
    let b = fx.board();
    let rows: Vec<_> = items(&b).into_iter().map(|(l, n, _)| (l, n)).collect();
    assert_eq!(
        rows,
        vec![(Look::Error, pl::BACKUPS), (Look::Info, pl::BACKUP)]
    );
    assert_eq!(item(&b, pl::BACKUP).value, "w toku");
    assert_eq!(b.check.as_ref().unwrap().count, 2);
}

#[test]
fn stale_nas_has_no_running_backup() {
    let mut fx = calm();
    fx.s.data.running_backup = Some(RunningBackup { pct: Some(4) });
    let b = build(
        &inputs(ok(&fx.u), failing(Some(&fx.s)), ok(&fx.p), None),
        false,
    );
    let rows: Vec<_> = items(&b).into_iter().map(|(l, n, _)| (l, n)).collect();
    assert_eq!(rows, vec![(Look::Nodata, pl::NAS)]);
    assert!(b.notes.is_empty());
}

#[test]
fn updates_info_row_uses_counts() {
    let b = sample().board();
    assert_eq!(
        note_items(&b),
        vec![(Look::Info, "", pl::UPDATES, pl::behind(2).as_str())]
    );
}

#[test]
fn devices_in_progress_are_a_note() {
    let mut fx = calm();
    let d = &mut fx.u.data.devices;
    d.level = Level::Info;
    d.in_progress = vec![InProgress {
        name: "ap".into(),
        state: "upgrading".into(),
    }];
    let b = fx.board();
    assert_eq!(note_items(&b), vec![(Look::Info, "", pl::DEVICES, "1")]);
}

#[test]
fn info_rows_close_the_list() {
    let mut fx = calm();
    fx.s.data.containers = area(Level::Warn, &[]);
    fx.s.data.disks = area(Level::Info, &["volume_1 repairing"]);
    let b = build(
        &inputs(failing(Some(&fx.u)), ok(&fx.s), ok(&fx.p), None),
        false,
    );
    let looks: Vec<Look> = items(&b).into_iter().map(|(l, _, _)| l).collect();
    assert_eq!(looks, vec![Look::Warn, Look::Nodata, Look::Info]);
    assert_eq!(b.check.as_ref().unwrap().count, 3);
    assert!(b.notes.is_empty());
}

#[test]
fn figure_problem_lists_info() {
    let mut fx = calm();
    let w = &mut fx.u.data.wans[0];
    w.level = Level::Error;
    w.connected = false;
    fx.s.data.disks = area(Level::Info, &["volume_1 repairing"]);
    let b = fx.board();
    assert!(!matches!(b.footer, Footer::AllOk { .. }));
    let repairing = pl::nas_problem(pl::DISKS, "volume_1 repairing");
    assert_eq!(items(&b), vec![(Look::Info, pl::DISKS, repairing.as_str())]);
    assert!(b.notes.is_empty());
}

#[test]
fn five_notes_fit_the_column() {
    let mut fx = sample();
    fx.s.data.volumes = area(Level::Info, &["pool p1 scrubbing 12% (volume_1)"]);
    fx.s.data.disks = area(Level::Info, &["volume_1 repairing"]);
    fx.s.data.containers = area(Level::Info, &["restarting: app1"]);
    let d = &mut fx.u.data.devices;
    d.level = Level::Info;
    d.in_progress = vec![InProgress {
        name: "ap".into(),
        state: "upgrading".into(),
    }];
    let b = fx.board();
    assert!(height(&b) <= COLUMN_PX, "{}", height(&b));
    assert!(matches!(b.footer, Footer::AllOk { .. }));
    let hidden = 5 - b.notes.len();
    assert!(hidden >= 1, "{:?}", b.notes);
    assert_eq!(b.notes_more, Some(text::more(hidden)));
}

#[test]
fn hot_nas_row() {
    let mut fx = calm();
    fx.s.data.system = area(Level::Warn, &["hot"]);
    let deg = fx.s.data.temperature_c.unwrap();
    let pct = fx.s.data.volume_used_pct.unwrap();
    let nas = fx.board().nas.unwrap();
    assert_eq!(
        (nas.look, nas.mark, nas.value),
        (
            Look::Warn,
            Some("⚠"),
            format!("{}{}{}", pl::deg(deg), pl::SEP, pl::pct0(pct))
        )
    );
}

#[test]
fn storage_problem_stays_on_nas_row() {
    let mut fx = calm();
    fx.s.data.volumes = area(Level::Error, &["pool degraded"]);
    let b = fx.board();
    let nas = b.nas.as_ref().unwrap();
    assert_eq!((nas.look, nas.mark), (Look::Error, Some("✗")));
    assert!(!has_item(&b, pl::STORAGE));
    assert!(!matches!(b.footer, Footer::AllOk { .. }));
}

#[test]
fn dns_and_twydo_value_is_first_problem() {
    let mut fx = calm();
    fx.p.data.blocking = false;
    fx.p.data.home_zone = Some(false);
    let b = fx.board();
    assert_eq!(
        (item(&b, pl::DNS).look, item(&b, pl::DNS).value.as_str()),
        (Look::Warn, pl::BLOCKING_OFF)
    );

    let fx = calm();
    let down = build(
        &inputs(ok(&fx.u), ok(&fx.s), failing(Some(&fx.p)), None),
        false,
    );
    assert_eq!(
        (
            item(&down, pl::DNS).look,
            item(&down, pl::DNS).value.as_str()
        ),
        (Look::Error, pl::PIHOLE_DOWN)
    );
    let never = build(&inputs(ok(&fx.u), ok(&fx.s), cold(), None), false);
    assert_eq!(
        (
            item(&never, pl::DNS).look,
            item(&never, pl::DNS).value.as_str()
        ),
        (Look::Nodata, pl::NO_DATA)
    );
}

// ---- stale and cold -----------------------------------------------------

#[test]
fn stale_unifi_is_nodata() {
    let mut fx = calm();
    fx.u.fetched_at = (now() - TimeDelta::minutes(25)).with_timezone(&Utc);
    let b = build(
        &inputs(failing(Some(&fx.u)), ok(&fx.s), ok(&fx.p), None),
        false,
    );
    assert_eq!(b.figures.len(), 3);
    for f in &b.figures {
        assert_eq!(
            (f.look, f.big.as_str(), f.label.as_str()),
            (Look::Nodata, pl::DASH, pl::NO_DATA),
            "{}",
            f.icon
        );
    }
    let i = item(&b, pl::NETWORK);
    assert_eq!((i.look, i.value.as_str()), (Look::Nodata, "stan na 14:05"));
    assert!(!matches!(b.footer, Footer::AllOk { .. }));
}

#[test]
fn stale_and_cold_nas() {
    let mut fx = calm();
    fx.s.fetched_at = (now() - TimeDelta::minutes(25)).with_timezone(&Utc);
    for (input, value) in [
        (failing(Some(&fx.s)), "stan na 14:05"),
        (cold(), pl::NO_DATA),
    ] {
        let b = build(&inputs(ok(&fx.u), input, ok(&fx.p), None), false);
        assert_eq!(
            b.nas,
            Some(NasRow {
                label: pl::NAS,
                look: Look::Nodata,
                mark: None,
                bar_pct: None,
                value: pl::DASH.into(),
            })
        );
        let i = item(&b, pl::NAS);
        assert_eq!((i.look, i.value.as_str()), (Look::Nodata, value));
        assert_eq!(items(&b).len(), 1, "one item for the whole NAS");
    }
}

// ---- partial configurations ---------------------------------------------

#[test]
fn only_unifi() {
    let fx = calm();
    let b = build(&inputs(ok(&fx.u), None, None, None), false);
    assert_eq!((b.figures.len(), b.nas.is_none()), (3, true));
    assert_eq!(b.check, None);
    assert_eq!(
        b.footer,
        Footer::AllOk {
            title: pl::ALL_OK,
            checked: String::new()
        }
    );
}

#[test]
fn only_pihole() {
    let fx = calm();
    let b = build(&inputs(None, None, ok(&fx.p), None), false);
    assert!(b.figures.is_empty() && b.nas.is_none() && b.check.is_none());
    assert_eq!(
        b.footer,
        Footer::AllOk {
            title: pl::ALL_OK,
            checked: pl::checked(&["DNS"])
        }
    );
}

#[test]
fn figure_warn_without_items_gives_ok_line() {
    let mut fx = calm();
    fx.u.data.wired.level = Level::Warn;
    let b = fx.board();
    assert_eq!(fig(&b, "lan").label, format!("⚠ {}", pl::PROBLEM));
    assert_eq!(b.check, None);
    assert_eq!(
        b.footer,
        Footer::OkLine {
            text: pl::ok_line(&["dyski", "kontenery", "kopie", "aktualizacje", "DNS"]),
            two_lines: true,
        }
    );
    // Two lines are reserved for it.
    assert_eq!(
        height(&b),
        FIGURES_PX + NAS_GAP_PX + NAS_ROW_PX + 2 * OK_LINE_PX
    );
}

#[test]
fn ok_line_fits_one_line_at_full_width() {
    let mut fx = calm();
    fx.u.data.wired.level = Level::Warn;
    let b = build(&inputs(ok(&fx.u), ok(&fx.s), ok(&fx.p), None), true);
    assert!(
        matches!(
            b.footer,
            Footer::OkLine {
                two_lines: false,
                ..
            }
        ),
        "{:?}",
        b.footer
    );
    assert_eq!(
        height(&b),
        FIGURES_PX + NAS_GAP_PX + NAS_ROW_PX + OK_LINE_PX
    );
}

#[test]
fn nothing_configured_is_empty() {
    let b = build(&inputs(None, None, None, None), false);
    assert!(b.figures.is_empty() && b.nas.is_none() && b.check.is_none());
    assert_eq!(b.footer, Footer::Empty);
}

#[test]
fn no_ok_areas_gives_empty_footer() {
    let fx = calm();
    let b = build(&inputs(None, None, failing(Some(&fx.p)), None), false);
    assert!(b.check.is_some());
    assert_eq!(b.footer, Footer::Empty);
}

// ---- fit ----------------------------------------------------------------

/// The calm sources with `n` NAS-and-network problems, all warn.
fn with_problems(n: usize) -> Fx {
    let mut fx = calm();
    let mut left = n;
    let mut warn = |a: &mut Option<AreaState>| {
        if left > 0 {
            *a = area(Level::Warn, &["x"]);
            left -= 1;
        }
    };
    warn(&mut fx.s.data.disks);
    warn(&mut fx.s.data.containers);
    warn(&mut fx.s.data.backups);
    warn(&mut fx.s.data.updates);
    if left > 0 {
        fx.p.data.blocking = false;
        left -= 1;
    }
    if left > 0 {
        fx.sync = Some("stuck");
        left -= 1;
    }
    if left > 0 {
        fx.u.data.devices.offline = vec!["ap".into()];
        left -= 1;
    }
    assert_eq!(left, 0, "at most 7 problems");
    fx
}

#[test]
fn worst_case_fits_with_more() {
    let h = worst_health(now());
    let b = build(
        &inputs(ok(&h.unifi), ok(&h.synology), ok(&h.pihole), h.sync),
        false,
    );
    let c = b.check.as_ref().unwrap();
    assert!(height(&b) <= COLUMN_PX, "{}", height(&b));
    assert!(c.items.len() < c.count);
    assert_eq!(c.more, Some(text::more(c.count - c.items.len())));
    assert_eq!(c.count, 9);
    assert!(matches!(b.footer, Footer::Empty | Footer::OkLine { .. }));
}

#[test]
fn ok_line_goes_before_items() {
    let mut b = with_problems(3).board();
    assert!(matches!(b.footer, Footer::OkLine { .. }));
    let budget = height(&b) - 1;
    fit(&mut b, budget);
    assert_eq!(b.footer, Footer::Empty);
    let c = b.check.as_ref().unwrap();
    assert_eq!((c.items.len(), c.more.as_deref()), (3, None));
}

#[test]
fn items_fill_budget() {
    // Six fit once the ok line goes.
    let b = with_problems(6).board();
    let c = b.check.as_ref().unwrap();
    assert_eq!((c.items.len(), c.more.as_deref()), (6, None));
    assert_eq!(b.footer, Footer::Empty);
    // Seven do not: five and "+2 więcej".
    let b = with_problems(7).board();
    let c = b.check.as_ref().unwrap();
    assert_eq!(
        (c.count, c.items.len(), c.more.as_deref()),
        (7, 5, Some("+2 więcej"))
    );
    assert!(height(&b) <= COLUMN_PX);
}

#[test]
fn calm_board_height_is_its_parts() {
    let b = calm().board();
    assert_eq!(height(&b), FIGURES_PX + NAS_GAP_PX + NAS_ROW_PX);
}

#[test]
fn nodata_area_is_listed() {
    let mut fx = calm();
    fx.s.data.update_counts = None;
    let b = fx.board();
    let i = item(&b, pl::UPDATES);
    assert_eq!((i.look, i.value.as_str()), (Look::Nodata, pl::UNKNOWN));
    assert!(!matches!(b.footer, Footer::AllOk { .. }));
}

#[test]
fn nodata_figure_or_nas_row_is_not_all_ok() {
    let mut fx = calm();
    fx.u.data.wifi.level = Level::Unknown;
    assert!(!matches!(fx.board().footer, Footer::AllOk { .. }));
    let mut fx = calm();
    fx.s.data.volumes = area(Level::Unknown, &[]);
    assert!(!matches!(fx.board().footer, Footer::AllOk { .. }));
}

#[test]
fn nas_without_storage_is_nodata() {
    let mut fx = calm();
    fx.s.data.volumes = None;
    let b = fx.board();
    let nas = b.nas.as_ref().unwrap();
    assert_eq!((nas.look, nas.value.as_str()), (Look::Nodata, pl::DASH));
    assert!(!matches!(b.footer, Footer::AllOk { .. }));
}

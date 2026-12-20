use super::*;
use crate::pihole::PiholeSnapshot;
use crate::synology::{AreaState, SynologySnapshot, UpdatesCount};
use crate::tasks_view::COLUMN_PX;
use crate::test_support::{calm_pihole, calm_synology, calm_unifi};
use crate::unifi::{InProgress, Level, UnifiSnapshot};
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use chrono_tz::Europe::Warsaw;
use chrono_tz::Tz;
use tablica_core::cache::Stamped;

const HOME: &str = "nas.home.example";

fn now() -> DateTime<Tz> {
    Warsaw.with_ymd_and_hms(2026, 12, 18, 14, 30, 0).unwrap()
}

fn earlier(h: u32, m: u32) -> DateTime<Tz> {
    Warsaw.with_ymd_and_hms(2026, 12, 18, h, m, 0).unwrap()
}

struct Fx {
    u: Stamped<UnifiSnapshot>,
    s: Stamped<SynologySnapshot>,
    p: Stamped<PiholeSnapshot>,
}

fn calm() -> Fx {
    Fx {
        u: calm_unifi(now()),
        s: calm_synology(now()),
        p: calm_pihole(now()),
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
) -> HealthInputs<'a> {
    HealthInputs {
        now: now(),
        unifi,
        synology,
        pihole,
        pihole_home: Some(HOME),
        twydo_sync: None,
    }
}

impl Fx {
    fn all(&self) -> HealthInputs<'_> {
        inputs(ok(&self.u), ok(&self.s), ok(&self.p))
    }

    fn board(&self) -> Board {
        build_board(&self.all())
    }
}

fn area(level: Level, problems: &[&str]) -> Option<AreaState> {
    Some(AreaState {
        level,
        problems: problems.iter().map(|s| s.to_string()).collect(),
    })
}

fn net(b: &Board) -> &Network {
    b.network.as_ref().expect("network section")
}

fn tile<'b>(b: &'b Board, icon: &str) -> &'b Tile {
    net(b).tiles.iter().find(|t| t.icon == icon).expect(icon)
}

fn section(b: &Board) -> &RowSection {
    b.rows.as_ref().expect("row section")
}

fn row<'b>(b: &'b Board, label: &str) -> &'b Row {
    section(b)
        .rows
        .iter()
        .find(|r| r.label == label)
        .expect(label)
}

fn labels(b: &Board) -> Vec<&str> {
    section(b).rows.iter().map(|r| r.label.as_str()).collect()
}

fn tile_of(
    icon: &'static str,
    look: Look,
    top: &str,
    big: &str,
    unit: Option<&str>,
    foot: &str,
) -> Tile {
    Tile {
        icon,
        look,
        top: top.into(),
        big: big.into(),
        unit: unit.map(String::from),
        foot: foot.into(),
    }
}

fn nodata_tiles() -> Vec<Tile> {
    vec![
        tile_of("wan", Look::Nodata, "WAN", "–", None, "brak danych"),
        tile_of("wifi", Look::Nodata, "Wi-Fi", "–", None, "brak danych"),
        tile_of("lan", Look::Nodata, "LAN", "–", None, "brak danych"),
    ]
}

fn nodata_row(label: &str) -> Row {
    Row {
        look: Look::Nodata,
        mark: "?",
        label: label.into(),
        value: String::new(),
        note: None,
        bar_pct: None,
        line2: None,
    }
}

// ---- calm ---------------------------------------------------------------

#[test]
fn calm_board() {
    let b = calm().board();
    let n = net(&b);
    assert_eq!(n.note.as_deref(), Some("5/5 urządzeń · ⚠ 3 alarmy"));
    assert_eq!(n.strip, None);
    assert_eq!(
        n.tiles,
        vec![
            tile_of("wan", Look::Ok, "13 ms", "99,98%", None, "od 12 dni"),
            tile_of(
                "wifi",
                Look::Ok,
                "3 AP",
                "17",
                Some("klientów"),
                "sygnał OK"
            ),
            tile_of("lan", Look::Ok, "2 przeł.", "9", Some("klientów"), "FW OK"),
        ]
    );
    let sec = section(&b);
    assert_eq!(sec.label, "NAS");
    assert_eq!(
        (sec.note.as_deref(), sec.temp.as_deref(), sec.hot),
        (Some("od 34 dni"), Some("41°C"), false)
    );
    let summary: Vec<_> = sec
        .rows
        .iter()
        .map(|r| (r.look, r.mark, r.label.as_str(), r.value.as_str()))
        .collect();
    assert_eq!(
        summary,
        vec![
            (Look::Ok, "✓", "Miejsce", "73%"),
            (Look::Ok, "✓", "Dyski", "4 · 38°C"),
            (Look::Ok, "✓", "Kontenery", "21/21"),
            (Look::Ok, "✓", "Kopie zapasowe", "2 zadania"),
            (Look::Info, "⚠", "Aktualizacje", "2 do aktualizacji"),
            (Look::Ok, "✓", "DNS", ""),
        ]
    );
    assert_eq!(row(&b, "Miejsce").bar_pct, Some(73));
    assert!(
        sec.rows
            .iter()
            .all(|r| r.line2.is_none() && r.note.is_none())
    );
    assert_eq!(b.twydo, None);
    // The last row has no divider.
    assert_eq!(height(&b), 347);
}

#[test]
fn nothing_configured_is_empty() {
    let b = build_board(&inputs(None, None, None));
    assert_eq!(
        b,
        Board {
            network: None,
            rows: None,
            twydo: None,
            tight: false
        }
    );
    assert_eq!(height(&b), 0);
}

// ---- WAN ----------------------------------------------------------------

#[test]
fn wan_down_reads_down_for() {
    let mut fx = calm();
    let w = &mut fx.u.data.wans[0];
    w.level = Level::Error;
    w.connected = false;
    w.latency_ms = None;
    w.uptime_s = None;
    w.availability = Some(99.02);
    w.down_since = Some((now() - TimeDelta::minutes(14)).with_timezone(&Utc));
    assert_eq!(
        tile(&fx.board(), "wan"),
        &tile_of("wan", Look::Error, "awaria", "99,02%", None, "od 14 min")
    );
}

#[test]
fn wan_down_with_spare_reads_via() {
    let mut fx = calm();
    let [primary, spare] = &mut fx.u.data.wans[..] else {
        unreachable!()
    };
    primary.level = Level::Error;
    primary.connected = false;
    primary.down_since = Some((now() - TimeDelta::minutes(10)).with_timezone(&Utc));
    spare.idle = false;
    spare.connected = true;
    let b = fx.board();
    let t = tile(&b, "wan");
    assert_eq!((t.look, t.top.as_str()), (Look::Error, "awaria"));
    assert_eq!(t.foot, "→ Internet 2");
    assert_eq!(net(&b).strip, None);
}

#[test]
fn all_wans_idle_is_ok() {
    let mut fx = calm();
    for w in &mut fx.u.data.wans {
        w.idle = true;
    }
    let b = fx.board();
    assert_eq!(
        tile(&b, "wan"),
        &tile_of("wan", Look::Ok, "13 ms", "99,98%", None, "od 12 dni")
    );
    assert_eq!(net(&b).strip, None);
}

#[test]
fn no_wans_is_nodata_tile() {
    let mut fx = calm();
    fx.u.data.wans.clear();
    assert_eq!(tile(&fx.board(), "wan"), &nodata_tiles()[0]);
}

#[test]
fn weak_wan_shows_outages() {
    let mut fx = calm();
    fx.u.data.wans[0].level = Level::Warn;
    fx.u.data.wans[0].outages_24h = 2;
    let b = fx.board();
    let t = tile(&b, "wan");
    assert_eq!(
        (t.look, t.top.as_str(), t.foot.as_str()),
        (Look::Warn, "13 ms", "2 przerwy")
    );
}

#[test]
fn weak_wan_error_without_outages_reads_problem() {
    let mut fx = calm();
    fx.u.data.wans[0].level = Level::Error;
    let b = fx.board();
    let t = tile(&b, "wan");
    assert_eq!((t.look, t.foot.as_str()), (Look::Error, "problem"));
}

#[test]
fn info_wan_shows_outages() {
    let mut fx = calm();
    fx.u.data.wans[0].level = Level::Info;
    fx.u.data.wans[0].outages_24h = 1;
    let b = fx.board();
    let t = tile(&b, "wan");
    assert_eq!((t.look, t.foot.as_str()), (Look::Info, "1 przerwa"));
}

// ---- strip --------------------------------------------------------------

#[test]
fn failing_secondary_wan_goes_to_strip() {
    let mut fx = calm();
    let spare = &mut fx.u.data.wans[1];
    spare.idle = false;
    spare.connected = false;
    spare.level = Level::Error;
    let b = fx.board();
    assert_eq!(tile(&b, "wan").top, "13 ms");
    assert_eq!(
        net(&b).strip,
        Some(Strip {
            look: Look::Error,
            text: "Internet 2: awaria".into()
        })
    );
}

#[test]
fn strip_orders_wan_before_devices() {
    let mut fx = calm();
    let spare = &mut fx.u.data.wans[1];
    spare.idle = false;
    spare.connected = false;
    spare.level = Level::Error;
    let d = &mut fx.u.data.devices;
    d.level = Level::Error;
    d.offline = vec!["Garage AP".into(), "Attic SW".into()];
    d.pending = vec!["New AP".into()];
    d.in_progress = vec![InProgress {
        name: "Office AP".into(),
        state: "upgrading".into(),
    }];
    d.online = Some(2);
    let b = fx.board();
    assert_eq!(net(&b).note.as_deref(), Some("2/5 urządzeń · ⚠ 3 alarmy"));
    assert_eq!(
        net(&b).strip,
        Some(Strip {
            look: Look::Error,
            text: "Internet 2: awaria · brak łączności: Garage AP, Attic SW · oczekują na adopcję: New AP · \
                   aktualizacja: Office AP"
                .into()
        })
    );

    // Highest level first: a weak spare WAN follows offline devices.
    let spare = &mut fx.u.data.wans[1];
    spare.connected = true;
    spare.level = Level::Warn;
    spare.outages_24h = 2;
    fx.u.data.devices.pending.clear();
    assert_eq!(
        net(&fx.board()).strip.as_ref().unwrap().text,
        "brak łączności: Garage AP, Attic SW · Internet 2: 2 przerwy · aktualizacja: Office AP"
    );
}

#[test]
fn upgrading_alone_is_an_info_strip() {
    let mut fx = calm();
    fx.u.data.devices.level = Level::Info;
    fx.u.data.devices.in_progress = vec![InProgress {
        name: "Office AP".into(),
        state: "upgrading".into(),
    }];
    assert_eq!(
        net(&fx.board()).strip,
        Some(Strip {
            look: Look::Info,
            text: "aktualizacja: Office AP".into()
        })
    );
}

// ---- Wi-Fi and wired ----------------------------------------------------

#[test]
fn poor_wifi_is_info_with_weak_count() {
    let mut fx = calm();
    fx.u.data.wifi.level = Level::Info;
    fx.u.data.wifi.poor_clients = vec!["Kindle".into(), "Phone".into()];
    assert_eq!(
        tile(&fx.board(), "wifi"),
        &tile_of(
            "wifi",
            Look::Info,
            "3 AP",
            "17",
            Some("klientów"),
            "2 słabych"
        )
    );
}

#[test]
fn wifi_warn_without_weak_clients_reads_problem() {
    let mut fx = calm();
    fx.u.data.wifi.level = Level::Warn;
    let b = fx.board();
    let t = tile(&b, "wifi");
    assert_eq!((t.look, t.foot.as_str()), (Look::Warn, "problem"));
}

#[test]
fn wired_error_without_fw_updates_reads_problem() {
    let mut fx = calm();
    fx.u.data.wired.level = Level::Error;
    let b = fx.board();
    let t = tile(&b, "lan");
    assert_eq!((t.look, t.foot.as_str()), (Look::Error, "problem"));

    // A failure is not hidden behind pending firmware.
    fx.u.data.wired.level = Level::Warn;
    fx.u.data.updates = Some(1);
    let b = fx.board();
    let t = tile(&b, "lan");
    assert_eq!((t.look, t.foot.as_str()), (Look::Warn, "problem"));

    fx.u.data.wired.level = Level::Info;
    let b = fx.board();
    let t = tile(&b, "lan");
    assert_eq!((t.look, t.foot.as_str()), (Look::Info, "1 akt. FW"));
}

#[test]
fn wifi_warn_with_weak_clients_reads_problem() {
    let mut fx = calm();
    fx.u.data.wifi.level = Level::Error;
    fx.u.data.wifi.poor_clients = vec!["Kindle".into()];
    let b = fx.board();
    let t = tile(&b, "wifi");
    assert_eq!((t.look, t.foot.as_str()), (Look::Error, "problem"));
}

#[test]
fn one_client_is_singular() {
    let mut fx = calm();
    fx.u.data.wired.clients = Some(1);
    fx.u.data.wifi.access_points = 1;
    let b = fx.board();
    assert_eq!(tile(&b, "lan").unit.as_deref(), Some("klient"));
    assert_eq!(tile(&b, "wifi").top, "1 AP");
}

// ---- NAS rows -----------------------------------------------------------

#[test]
fn stopped_containers_warn_keeps_count_and_line2() {
    let mut fx = calm();
    fx.s.data.containers = area(Level::Warn, &["stopped: immich, paperless"]);
    fx.s.data.containers_running = Some((19, 21));
    let b = fx.board();
    assert_eq!(
        row(&b, "Kontenery"),
        &Row {
            look: Look::Warn,
            mark: "⚠",
            label: "Kontenery".into(),
            value: "19/21".into(),
            note: None,
            bar_pct: None,
            line2: Some("zatrzymane: immich, paperless".into()),
        }
    );
}

#[test]
fn dead_container_is_error_row() {
    let mut fx = calm();
    fx.s.data.containers = area(Level::Error, &["dead: immich", "stopped: paperless"]);
    fx.s.data.containers_running = Some((19, 21));
    let b = fx.board();
    let r = row(&b, "Kontenery");
    assert_eq!(
        (r.look, r.mark, r.value.as_str()),
        (Look::Error, "✗", "19/21")
    );
    assert_eq!(
        r.line2.as_deref(),
        Some("awaria: immich; zatrzymane: paperless")
    );
}

#[test]
fn failed_backup_line2() {
    let mut fx = calm();
    fx.s.data.backups = area(Level::Error, &["failed: Cloud"]);
    let b = fx.board();
    let r = row(&b, "Kopie zapasowe");
    assert_eq!(
        (r.look, r.mark, r.value.as_str()),
        (Look::Error, "✗", "2 zadania")
    );
    assert_eq!(r.line2.as_deref(), Some("nieudane: Cloud"));
}

#[test]
fn backup_checking_has_no_line2() {
    let fx = calm();
    assert!(fx.s.data.backups.as_ref().unwrap().problems[0].starts_with("checking"));
    let b = fx.board();
    let r = row(&b, "Kopie zapasowe");
    assert_eq!((r.look, r.mark), (Look::Ok, "✓"));
    assert_eq!((r.line2.as_deref(), r.note.as_deref()), (None, None));
}

#[test]
fn info_area_uses_note() {
    let mut fx = calm();
    fx.s.data.volumes = area(Level::Info, &["volume_1 repairing"]);
    let b = fx.board();
    let r = row(&b, "Miejsce");
    assert_eq!((r.look, r.mark, r.value.as_str()), (Look::Info, "⚠", "73%"));
    assert_eq!(r.note.as_deref(), Some("volume_1: naprawa"));
    assert_eq!(r.line2, None);
}

#[test]
fn updates_unknown_row() {
    let mut fx = calm();
    fx.s.data.updates = area(Level::Unknown, &[]);
    fx.s.data.update_counts = None;
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!((r.look, r.mark, r.value.as_str()), (Look::Nodata, "?", "?"));
}

#[test]
fn updates_look_is_synoctls_level() {
    let mut fx = calm();
    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 0,
        up_to_date: 5,
        total: 5,
    });
    fx.s.data.updates = area(Level::Info, &[]);
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!((r.look, r.value.as_str()), (Look::Info, "5/5"));

    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 2,
        up_to_date: 3,
        total: 5,
    });
    fx.s.data.updates = area(Level::Ok, &[]);
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!((r.look, r.value.as_str()), (Look::Ok, "2 do aktualizacji"));
}

#[test]
fn updates_follow_the_area_level() {
    let mut fx = calm();
    let all_current = Some(UpdatesCount {
        behind: 0,
        up_to_date: 5,
        total: 5,
    });
    fx.s.data.update_counts = all_current;
    fx.s.data.updates = area(Level::Warn, &["cannot read releases: app3"]);
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!((r.look, r.mark, r.value.as_str()), (Look::Warn, "⚠", "5/5"));
    assert_eq!(r.line2.as_deref(), Some("nie można odczytać wydań: app3"));

    fx.s.data.updates = area(Level::Error, &["broken"]);
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!(
        (r.look, r.mark, r.line2.as_deref()),
        (Look::Error, "✗", Some("broken"))
    );

    fx.s.data.updates = area(Level::Unknown, &[]);
    let b = fx.board();
    assert_eq!(
        row(&b, "Aktualizacje"),
        &Row::new(Look::Nodata, "Aktualizacje", "?")
    );

    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 2,
        up_to_date: 3,
        total: 5,
    });
    let b = fx.board();
    assert_eq!(
        row(&b, "Aktualizacje"),
        &Row::new(Look::Nodata, "Aktualizacje", "?")
    );

    fx.s.data.updates = area(Level::Warn, &["app1 v1 → v2"]);
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!(
        (r.look, r.value.as_str()),
        (Look::Warn, "2 do aktualizacji")
    );
    assert_eq!(r.line2.as_deref(), Some("app1 v1 → v2"));
}

#[test]
fn unknown_storage_has_no_bar() {
    let mut fx = calm();
    fx.s.data.volumes = area(Level::Unknown, &[]);
    let b = fx.board();
    let r = row(&b, "Miejsce");
    assert_eq!((r.look, r.bar_pct), (Look::Nodata, None));
}

#[test]
fn updates_zero_total_omitted() {
    let mut fx = calm();
    fx.s.data.updates = area(Level::Ok, &[]);
    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 0,
        up_to_date: 0,
        total: 0,
    });
    assert_eq!(
        labels(&fx.board()),
        ["Miejsce", "Dyski", "Kontenery", "Kopie zapasowe", "DNS"]
    );
}

#[test]
fn updates_all_current() {
    let mut fx = calm();
    fx.s.data.updates = area(Level::Ok, &[]);
    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 0,
        up_to_date: 5,
        total: 5,
    });
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!((r.look, r.mark, r.value.as_str()), (Look::Ok, "✓", "5/5"));
    assert_eq!(r.note, None);
}

#[test]
fn updates_partly_unchecked() {
    let mut fx = calm();
    fx.s.data.updates = area(Level::Ok, &[]);
    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 0,
        up_to_date: 3,
        total: 5,
    });
    let b = fx.board();
    let r = row(&b, "Aktualizacje");
    assert_eq!((r.look, r.mark, r.value.as_str()), (Look::Ok, "✓", "3/5"));
    assert_eq!(r.note.as_deref(), Some("2 niesprawdz."));
}

#[test]
fn hot_nas_sets_hot() {
    let mut fx = calm();
    fx.s.data.system = area(Level::Warn, &["system temperature warning"]);
    let b = fx.board();
    let sec = section(&b);
    // Only the temperature is the tag.
    assert_eq!(
        (sec.note.as_deref(), sec.temp.as_deref(), sec.hot),
        (Some("od 34 dni"), Some("41°C"), true)
    );
}

#[test]
fn missing_area_is_omitted() {
    let mut fx = calm();
    fx.s.data.backups = None;
    fx.s.data.backup_tasks = None;
    assert_eq!(
        labels(&fx.board()),
        ["Miejsce", "Dyski", "Kontenery", "Aktualizacje", "DNS"]
    );
}

// ---- sources without data ----------------------------------------------

#[test]
fn nas_cold_start_rows_are_nodata() {
    let fx = calm();
    let b = build_board(&inputs(ok(&fx.u), cold(), ok(&fx.p)));
    let sec = section(&b);
    assert_eq!(sec.label, "NAS");
    assert_eq!(sec.note.as_deref(), Some("brak danych"));
    assert_eq!((sec.temp.as_deref(), sec.hot), (None, false));
    assert_eq!(
        sec.rows[..5],
        [
            "Miejsce",
            "Dyski",
            "Kontenery",
            "Kopie zapasowe",
            "Aktualizacje"
        ]
        .map(nodata_row)
    );
    assert_eq!(sec.rows[5].label, "DNS");
    assert_eq!(sec.rows[5].look, Look::Ok);
}

#[test]
fn nas_system_unknown_says_no_data() {
    let mut fx = calm();
    fx.s.data.system = area(Level::Unknown, &["cannot read system"]);
    let b = fx.board();
    let sec = section(&b);
    assert_eq!(sec.note.as_deref(), Some("brak danych"));
}

#[test]
fn nas_failing_uses_cached_rows_with_as_of() {
    let mut fx = calm();
    fx.s = calm_synology(earlier(13, 45));
    fx.s.data.backups = None;
    fx.s.data.system = area(Level::Warn, &[]);
    let b = build_board(&inputs(ok(&fx.u), failing(Some(&fx.s)), ok(&fx.p)));
    let sec = section(&b);
    assert_eq!(sec.note.as_deref(), Some("stan na 13:45"));
    assert_eq!((sec.temp.as_deref(), sec.hot), (None, false));
    assert_eq!(
        sec.rows[..4],
        ["Miejsce", "Dyski", "Kontenery", "Aktualizacje"].map(nodata_row)
    );
    assert_eq!(sec.rows.len(), 5);
}

#[test]
fn nas_failing_dns_healthy() {
    let fx = calm();
    let b = build_board(&inputs(ok(&fx.u), failing(Some(&fx.s)), ok(&fx.p)));
    let sec = section(&b);
    assert!(sec.rows[..5].iter().all(|r| r.look == Look::Nodata));
    let dns = row(&b, "DNS");
    assert_eq!(
        (dns.look, dns.mark, dns.line2.as_deref()),
        (Look::Ok, "✓", None)
    );
}

#[test]
fn nas_and_dns_failing() {
    let fx = calm();
    let b = build_board(&inputs(
        ok(&fx.u),
        failing(Some(&fx.s)),
        failing(Some(&fx.p)),
    ));
    assert!(section(&b).rows[..5].iter().all(|r| r.look == Look::Nodata));
    let dns = row(&b, "DNS");
    assert_eq!((dns.look, dns.mark), (Look::Error, "✗"));
    assert_eq!(dns.line2.as_deref(), Some("Pi-hole nie odpowiada"));
}

#[test]
fn unifi_failing_is_nodata_tiles() {
    let mut fx = calm();
    fx.u = calm_unifi(earlier(14, 28));
    fx.u.data.devices.offline = vec!["Garage AP".into()];
    let b = build_board(&inputs(failing(Some(&fx.u)), ok(&fx.s), ok(&fx.p)));
    assert_eq!(
        net(&b),
        &Network {
            label: "Sieć",
            note: Some("stan na 14:28".into()),
            tiles: nodata_tiles(),
            strip: None,
        }
    );
    let b = build_board(&inputs(cold(), ok(&fx.s), ok(&fx.p)));
    assert_eq!(net(&b).note.as_deref(), Some("brak danych"));
    assert_eq!(net(&b).tiles, nodata_tiles());
}

#[test]
fn unknown_wifi_area_is_a_nodata_tile() {
    let mut fx = calm();
    fx.u.data.wifi.level = Level::Unknown;
    fx.u.data.wifi.clients = None;
    assert_eq!(tile(&fx.board(), "wifi"), &nodata_tiles()[1]);
}

// ---- DNS ----------------------------------------------------------------

#[test]
fn pihole_failing_is_dns_error() {
    let fx = calm();
    let b = build_board(&inputs(ok(&fx.u), ok(&fx.s), failing(Some(&fx.p))));
    let dns = row(&b, "DNS");
    assert_eq!((dns.look, dns.mark), (Look::Error, "✗"));
    assert_eq!(dns.line2.as_deref(), Some("Pi-hole nie odpowiada"));

    let b = build_board(&inputs(ok(&fx.u), ok(&fx.s), cold()));
    assert_eq!(row(&b, "DNS"), &nodata_row("DNS"));
}

#[test]
fn pihole_blocking_off_warn() {
    let mut fx = calm();
    fx.p.data.blocking = false;
    let b = fx.board();
    let dns = row(&b, "DNS");
    assert_eq!((dns.look, dns.mark), (Look::Warn, "⚠"));
    assert_eq!(dns.line2.as_deref(), Some("blokowanie wyłączone"));

    fx.p.data.blocking = true;
    fx.p.data.home_zone = Some(false);
    let b = fx.board();
    let dns = row(&b, "DNS");
    assert_eq!(dns.look, Look::Warn);
    assert_eq!(
        dns.line2.as_deref(),
        Some("brak strefy lokalnej: nas.home.example")
    );
}

#[test]
fn dns_without_nas_has_dns_label() {
    let fx = calm();
    let b = build_board(&inputs(ok(&fx.u), None, ok(&fx.p)));
    let sec = section(&b);
    assert_eq!(
        (sec.label, sec.note.as_deref(), sec.temp.as_deref(), sec.hot),
        ("DNS", None, None, false)
    );
    assert_eq!(labels(&b), ["DNS"]);
}

#[test]
fn healthy_nas_with_failing_dns() {
    let fx = calm();
    let b = build_board(&inputs(ok(&fx.u), ok(&fx.s), failing(Some(&fx.p))));
    let sec = section(&b);
    assert_eq!(
        (sec.note.as_deref(), sec.temp.as_deref()),
        (Some("od 34 dni"), Some("41°C"))
    );
    assert_eq!(row(&b, "Kontenery").look, Look::Ok);
    assert_eq!(row(&b, "DNS").look, Look::Error);
}

#[test]
fn nas_without_pihole_has_no_dns_row() {
    let fx = calm();
    let b = build_board(&inputs(ok(&fx.u), ok(&fx.s), None));
    assert!(!labels(&b).contains(&"DNS"));
}

// ---- Twydo --------------------------------------------------------------

#[test]
fn twydo_sync_row() {
    // The reason sits in the note on line 1.
    let fx = calm();
    let mut i = inputs(None, ok(&fx.s), ok(&fx.p));
    i.twydo_sync = Some("Sync stalled");
    assert_eq!(
        build_board(&i).twydo,
        Some(Row {
            look: Look::Warn,
            mark: "⚠",
            label: "Synchr. Twydo".into(),
            value: String::new(),
            note: Some("Synchronizacja wstrzymana".into()),
            bar_pct: None,
            line2: None,
        })
    );
}

// ---- real reports -------------------------------------------------------

#[test]
fn real_reports_flow_to_board() {
    use synoctl::dsm::fixtures::FixtureApi;
    use synoctl::releases::FixtureReleases;
    use unifictl::model::{
        PoorClient, SiteStatus, StatusArea as UArea, StatusRow as URow, Verdict, Wan, WanStatus,
    };

    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synology-status");
    let mut api = FixtureApi::load(&dir).unwrap();
    for c in api
        .containers
        .as_mut()
        .unwrap()
        .containers
        .iter_mut()
        .take(2)
    {
        c.state.running = false;
        c.status = "exited".into();
    }
    let cache = tempfile::tempdir().unwrap();
    let service = crate::synology::service(
        Box::new(api),
        Box::new(FixtureReleases::load(&dir).unwrap()),
        Some(cache.path().to_path_buf()),
    );
    let nas = crate::synology::map_status(&service.status("2026-12-18T12:00:00Z".parse().unwrap()))
        .unwrap();

    let urow = |verdict, area| URow {
        verdict,
        unavailable: None,
        area,
    };
    let site = SiteStatus {
        controller: None,
        rows: vec![
            urow(
                Verdict::Ok,
                UArea::Wan {
                    wan: Wan {
                        id: "wan1".into(),
                        name: "Internet 1".into(),
                        ip_address: "192.0.2.1".into(),
                        status: WanStatus::Connected,
                        uptime: Some(3600),
                        downtime: None,
                        availability: Some(100.0),
                        availability_period: Some(86400),
                        latency: Some(9),
                        dns_servers: vec![],
                    },
                    outages_24h: vec![],
                },
            ),
            urow(
                Verdict::Info,
                UArea::Wifi {
                    access_points: 2,
                    clients: Some(11),
                    poor_clients: ["Kindle", "Phone"]
                        .iter()
                        .map(|n| PoorClient {
                            id: n.to_string(),
                            name: n.to_string(),
                            experience: 30,
                        })
                        .collect(),
                },
            ),
            urow(
                Verdict::Ok,
                UArea::Wired {
                    switches: 1,
                    clients: Some(4),
                },
            ),
        ],
    };
    let at = now().with_timezone(&Utc);
    let u = Stamped {
        data: crate::unifi::map_status(&site, at),
        fetched_at: at,
    };
    let s = Stamped {
        data: nas,
        fetched_at: at,
    };
    let b = build_board(&inputs(ok(&u), ok(&s), None));
    let c = row(&b, "Kontenery");
    assert_eq!(
        (c.look, c.mark, c.value.as_str()),
        (Look::Warn, "⚠", "19/21")
    );
    assert_eq!(c.line2.as_deref(), Some("zatrzymane: app1, app2"));
    let w = tile(&b, "wifi");
    assert_eq!(
        (w.look, w.top.as_str(), w.foot.as_str()),
        (Look::Info, "2 AP", "2 słabych")
    );
    assert_eq!(tile(&b, "wan").top, "9 ms");
}

// ---- fit ----------------------------------------------------------------

/// Strip, Twydo second line (never present now) and row second lines, as `(strip, twydo, rows)`.
fn extras(b: &Board) -> (bool, bool, Vec<&str>) {
    (
        net(b).strip.is_some(),
        b.twydo.as_ref().is_some_and(|t| t.line2.is_some()),
        section(b)
            .rows
            .iter()
            .filter(|r| r.line2.is_some())
            .map(|r| r.label.as_str())
            .collect(),
    )
}

#[test]
fn drop_order_stages() {
    // Stage 1: the Twydo row is one line, its reason in the note.
    let fx = calm();
    let mut i = fx.all();
    i.twydo_sync = Some("Sync stalled");
    let b = build_board(&i);
    assert_eq!(extras(&b), (false, false, vec![]));
    assert_eq!(
        b.twydo.as_ref().unwrap().note.as_deref(),
        Some("Synchronizacja wstrzymana")
    );
    assert_eq!(height(&b), 380);

    // Stage 2: a device strip goes next.
    let mut fx = calm();
    fx.u.data.devices.level = Level::Warn;
    fx.u.data.devices.offline = vec!["Garage AP".into()];
    let mut i = fx.all();
    i.twydo_sync = Some("Sync stalled");
    let b = build_board(&i);
    assert_eq!(extras(&b), (false, false, vec![]));
    // With the strip gone, the wider gap fits again.
    assert!(!b.tight);
    assert_eq!(height(&b), 380);
    // ... which fits on its own.
    let b = fx.board();
    assert_eq!(extras(&b), (true, false, vec![]));

    // Stage 3: then second lines, from the last row up.
    fx.s.data.update_counts = Some(UpdatesCount {
        behind: 0,
        up_to_date: 0,
        total: 0,
    });
    fx.s.data.containers = area(Level::Warn, &["stopped: immich"]);
    fx.s.data.backups = area(Level::Error, &["failed: Cloud"]);
    fx.p.data.blocking = false;
    let mut i = fx.all();
    i.twydo_sync = Some("Sync stalled");
    let b = build_board(&i);
    assert_eq!(
        extras(&b),
        (false, false, vec!["Kontenery", "Kopie zapasowe"])
    );
    assert_eq!(
        labels(&b),
        ["Miejsce", "Dyski", "Kontenery", "Kopie zapasowe", "DNS"]
    );
    assert!(b.twydo.is_some());
    assert_eq!(height(&b), 387);
    assert!(height(&b) <= COLUMN_PX);
}

#[test]
fn dropped_second_line_moves_to_the_note() {
    let mut r = Row::new(Look::Warn, "Kontenery", "2/3");
    r.line2 = Some("stopped: immich".into());
    drop_line2(&mut r);
    assert_eq!(
        (r.line2, r.note.as_deref()),
        (None, Some("stopped: immich"))
    );
    let mut r = Row::new(Look::Warn, "Aktualizacje", "3/5");
    r.note = Some("2 niesprawdz.".into());
    r.line2 = Some("why".into());
    drop_line2(&mut r);
    assert_eq!(r.note.as_deref(), Some("2 niesprawdz. · why"));
}

#[test]
fn heights_add_up() {
    let mut fx = calm();
    fx.s.data.containers = area(Level::Warn, &["stopped: immich"]);
    let mut i = inputs(None, ok(&fx.s), ok(&fx.p));
    i.twydo_sync = Some("x");
    let b = build_board(&i);
    // Label 20, six rows with one second line, then the Twydo row: one line
    // and last, without a divider.
    assert_eq!(height(&b), 20 + 6 * 33 + 20 + 33 - 1);
    i.twydo_sync = None;
    assert_eq!(height(&build_board(&i)), 20 + 6 * 33 + 20 - 1);
}

#[test]
fn strip_fits_beside_six_rows_and_one_second_line() {
    let mut fx = calm();
    fx.u.data.devices.level = Level::Warn;
    fx.u.data.devices.offline = vec!["Garage AP".into()];
    fx.s.data.containers = area(Level::Warn, &["stopped: immich"]);
    let b = fx.board();
    assert_eq!(labels(&b).len(), 6);
    assert_eq!(extras(&b), (true, false, vec!["Kontenery"]));
    assert!(b.tight);
    assert_eq!(height(&b), 20 + 92 + 26 + 12 + 20 + 6 * 33 + 20 - 1);
    assert_eq!(height(&b), COLUMN_PX);
}

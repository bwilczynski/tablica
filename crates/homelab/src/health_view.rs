//! The right column of the homelab dashboard: weather and homelab health.

use chrono::{DateTime, Days, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::{Stamped, is_stale};
use tablica_weather::{Condition, PRECIP_THRESHOLD, Weather};

use crate::synology::{AreaState, SynologySnapshot};
use crate::text;
use crate::unifi::{DevicesState, Level, UnifiSnapshot};

const MAX_CARDS: usize = 3;
const DETAIL_MAX_CHARS: usize = 40;
const WIFI_DETAIL_NAMES: usize = 3;
const FORECAST_DAYS: u64 = 3;
/// UniFi's availability window that earns the "w 24h" label.
const DAY_WINDOW_S: i64 = 86400;

/// Older than this (two 30-minute polls), the weather carries a "stan na" note.
pub const WEATHER_STALE_AFTER: chrono::Duration = chrono::Duration::minutes(60);

pub struct HealthInputs<'a> {
    pub now: DateTime<Tz>,
    pub weather: Option<&'a Stamped<Weather>>,
    /// `None`: not configured.
    pub unifi: Option<SourceInput<'a, UnifiSnapshot>>,
    pub synology: Option<SourceInput<'a, SynologySnapshot>>,
    /// Twydo's sync headline when it reports attention.
    pub twydo_sync: Option<&'a str>,
}

/// A configured source's last good data and whether its latest poll failed.
pub struct SourceInput<'a, T> {
    pub data: Option<&'a Stamped<T>>,
    pub failing: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct RightColumn {
    pub calm: bool,
    /// The heading above `rows`.
    pub label: &'static str,
    pub weather: Option<WeatherBlock>,
    pub rows: Vec<StatusRow>,
    pub cards: Vec<Card>,
    pub more_cards: Option<String>,
    pub chips: Vec<String>,
    pub counts: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct WeatherBlock {
    /// One of `clear|partly-cloudy|cloudy|fog|rain|snow|storm`.
    pub icon: &'static str,
    pub temp: String,
    pub condition: String,
    pub high_low: String,
    pub precip: Option<String>,
    pub forecast: Vec<ForecastDay>,
    pub note: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ForecastDay {
    pub label: String,
    pub high_low: String,
    pub word: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct StatusRow {
    /// The glyph before the label: `✓`, or `↑`/`⚠` on the grey count rows.
    pub mark: &'static str,
    pub label: String,
    pub value: String,
    pub quiet: bool,
    pub bar_pct: Option<u8>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Card {
    pub headline: String,
    pub detail: Option<String>,
    pub grey: bool,
}

/// Card order: errors, then warnings, then sources without data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Error,
    Warn,
    NoData,
}

fn severity(level: Level) -> Option<Severity> {
    match level {
        Level::Error => Some(Severity::Error),
        Level::Warn => Some(Severity::Warn),
        Level::Ok | Level::Unknown => None,
    }
}

/// Cards in source order, each with its severity.
#[derive(Default)]
struct Cards(Vec<(Severity, Card)>);

impl Cards {
    fn push(&mut self, sev: Severity, headline: impl Into<String>, detail: Option<String>) {
        self.0.push((
            sev,
            Card {
                headline: headline.into(),
                detail: detail
                    .filter(|d| !d.is_empty())
                    .map(|d| text::truncate(&d, DETAIL_MAX_CHARS)),
                grey: sev == Severity::NoData,
            },
        ));
    }
}

fn join(parts: Vec<String>, sep: &str) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(sep))
}

pub fn build_right(inputs: &HealthInputs) -> RightColumn {
    let now = inputs.now;
    let mut cards = Cards::default();
    let unifi = live(inputs.unifi.as_ref(), text::UNIFI_NO_DATA, now, &mut cards);
    let synology = live(inputs.synology.as_ref(), text::NAS_NO_DATA, now, &mut cards);
    if let Some(u) = unifi {
        unifi_cards(u, now, &mut cards);
    }
    if let Some(s) = synology {
        synology_cards(s, &mut cards);
    }
    if let Some(headline) = inputs.twydo_sync {
        cards.push(Severity::Warn, text::TWYDO_SYNC, Some(headline.to_string()));
    }
    let mut cards = cards.0;
    // Stable: source order is kept within a severity.
    cards.sort_by_key(|(sev, _)| *sev);
    let more_cards = (cards.len() > MAX_CARDS).then(|| text::more_cards(cards.len() - MAX_CARDS));
    let cards: Vec<Card> = cards.into_iter().take(MAX_CARDS).map(|(_, c)| c).collect();

    let calm = cards.is_empty();
    let mut col = RightColumn {
        calm,
        label: text::HOMELAB_LABEL,
        weather: inputs.weather.and_then(|w| weather_block(w, now)),
        rows: Vec::new(),
        cards,
        more_cards,
        chips: Vec::new(),
        counts: None,
    };
    if calm {
        col.rows = [
            unifi.map(unifi_rows),
            synology.map(synology_rows),
            unifi.map(unifi_quiet_rows),
        ]
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    } else {
        col.chips = unifi.map(unifi_chips).unwrap_or_default();
        col.chips
            .extend(synology.map(synology_chips).unwrap_or_default());
        col.counts = unifi.and_then(counts);
    }
    col
}

/// The source's data when its latest poll succeeded; otherwise a grey card.
fn live<'a, T>(
    input: Option<&SourceInput<'a, T>>,
    no_data: &str,
    now: DateTime<Tz>,
    cards: &mut Cards,
) -> Option<&'a T> {
    let input = input?;
    match input.data {
        Some(s) if !input.failing => Some(&s.data),
        data => {
            let as_of = data.map(|s| {
                text::as_of(
                    s.fetched_at.with_timezone(&now.timezone()),
                    now.date_naive(),
                )
            });
            cards.push(Severity::NoData, no_data, as_of);
            None
        }
    }
}

fn unifi_cards(u: &UnifiSnapshot, now: DateTime<Tz>, cards: &mut Cards) {
    for (i, w) in u.wans.iter().enumerate() {
        let Some(sev) = severity(w.level).filter(|_| !w.idle) else {
            continue;
        };
        if w.connected {
            let mut parts: Vec<String> = w.latency_ms.map(text::ms).into_iter().collect();
            if let Some(a) = w.availability {
                parts.push(text::availability(
                    a,
                    w.availability_period_s == Some(DAY_WINDOW_S),
                ));
            }
            if w.outages_24h > 0 {
                parts.push(text::outages(w.outages_24h));
            }
            cards.push(sev, text::wan_weak(&w.name), join(parts, " · "));
        } else {
            let mut parts: Vec<String> = w
                .down_since
                .map(|t| {
                    text::since(&text::stamp(
                        t.with_timezone(&now.timezone()),
                        now.date_naive(),
                    ))
                })
                .into_iter()
                .collect();
            let other = u
                .wans
                .iter()
                .enumerate()
                .find(|(j, o)| *j != i && o.connected);
            if let Some((_, o)) = other {
                parts.push(text::works(&o.name));
            }
            cards.push(sev, text::wan_down(&w.name), join(parts, " · "));
        }
    }
    let DevicesState { level, names } = &u.devices;
    if let Some(sev) = severity(*level) {
        let headline = if names.is_empty() {
            text::DEVICES_PROBLEM.to_string()
        } else {
            text::devices_offline(names.len())
        };
        cards.push(sev, headline, join(names.clone(), ", "));
    }
    if let Some(sev) = severity(u.wifi.level) {
        let names = u
            .wifi
            .poor_clients
            .iter()
            .take(WIFI_DETAIL_NAMES)
            .cloned()
            .collect();
        cards.push(sev, text::WIFI_PROBLEM, join(names, ", "));
    }
    if let Some(sev) = severity(u.wired.level) {
        cards.push(sev, text::WIRED_PROBLEM, None);
    }
}

fn synology_cards(s: &SynologySnapshot, cards: &mut Cards) {
    let joined = |area: &Option<AreaState>, headline: &str, cards: &mut Cards| {
        if let Some((sev, a)) = problem(area) {
            cards.push(sev, headline, join(a.problems.clone(), "; "));
        }
    };
    joined(&s.system, text::NAS_WARNING, cards);
    joined(&s.volumes, text::VOLUMES_PROBLEM, cards);
    joined(&s.disks, text::DISKS_PROBLEM, cards);
    // The status row's own problems are the evidence, not the later list. They
    // group names per status, so the headline counts nothing.
    joined(&s.containers, text::CONTAINERS_PROBLEM, cards);
    joined(&s.backups, text::BACKUPS_PROBLEM, cards);
}

fn problem(area: &Option<AreaState>) -> Option<(Severity, &AreaState)> {
    let a = area.as_ref()?;
    Some((severity(a.level)?, a))
}

fn is_unknown(area: &Option<AreaState>) -> bool {
    area.as_ref().is_some_and(|a| a.level == Level::Unknown)
}

fn row(label: &str, value: impl Into<String>) -> StatusRow {
    StatusRow {
        mark: text::OK,
        label: label.to_string(),
        value: value.into(),
        quiet: false,
        bar_pct: None,
    }
}

fn quiet_row(label: &str, mark: &'static str, count: Option<usize>) -> Option<StatusRow> {
    let value = match count {
        Some(0) => return None,
        Some(n) => n.to_string(),
        None => text::UNKNOWN.to_string(),
    };
    Some(StatusRow {
        mark,
        quiet: true,
        ..row(label, value)
    })
}

/// The Internet value: the first connected WAN's latency, `✓` without one;
/// `None` when unknown (no WAN rows, or a non-idle WAN unknown).
fn internet_value(u: &UnifiSnapshot) -> Option<String> {
    if u.wans.is_empty() || u.wans.iter().any(|w| !w.idle && w.level == Level::Unknown) {
        return None;
    }
    let latency = u
        .wans
        .iter()
        .find(|w| w.connected)
        .and_then(|w| w.latency_ms);
    Some(latency.map_or_else(|| text::OK.to_string(), text::ms))
}

fn network_levels(u: &UnifiSnapshot) -> [Level; 3] {
    [u.devices.level, u.wifi.level, u.wired.level]
}

/// Wi-Fi plus wired clients; `None` when any network area is unknown.
fn network_clients(u: &UnifiSnapshot) -> Option<usize> {
    if network_levels(u).contains(&Level::Unknown) {
        return None;
    }
    Some(u.wifi.clients? + u.wired.clients?)
}

fn unifi_rows(u: &UnifiSnapshot) -> Vec<StatusRow> {
    vec![
        row(
            text::ROW_INTERNET,
            internet_value(u).unwrap_or_else(|| text::UNKNOWN.to_string()),
        ),
        row(
            text::ROW_NETWORK,
            network_clients(u).map_or_else(|| text::UNKNOWN.to_string(), text::clients),
        ),
    ]
}

/// The grey count rows, which come after the NAS rows.
fn unifi_quiet_rows(u: &UnifiSnapshot) -> Vec<StatusRow> {
    [
        quiet_row(text::ROW_UPDATES, text::UPDATES_MARK, u.updates),
        quiet_row(text::ROW_ALARMS, text::ALARMS_MARK, u.alarms),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn nas_areas(s: &SynologySnapshot) -> [&Option<AreaState>; 4] {
    [&s.system, &s.disks, &s.containers, &s.backups]
}

/// "21/21"; `✓` without Container Manager; `?` when an area is unknown or the
/// container list failed.
pub(crate) fn nas_value(s: &SynologySnapshot) -> String {
    if nas_areas(s).into_iter().any(is_unknown) {
        return text::UNKNOWN.to_string();
    }
    if s.containers.is_none() {
        return text::OK.to_string();
    }
    s.containers_running
        .map_or_else(|| text::UNKNOWN.to_string(), |(r, t)| format!("{r}/{t}"))
}

/// The fullest volume's usage; `None` when unknown or unread.
fn disk_pct(s: &SynologySnapshot) -> Option<f64> {
    if is_unknown(&s.volumes) {
        return None;
    }
    s.volume_used_pct
}

fn synology_rows(s: &SynologySnapshot) -> Vec<StatusRow> {
    let disk = match disk_pct(s) {
        Some(pct) => StatusRow {
            bar_pct: Some(pct.round().clamp(0.0, 100.0) as u8),
            ..row(text::ROW_DISK, text::percent(pct))
        },
        None => row(text::ROW_DISK, text::UNKNOWN),
    };
    vec![row(text::ROW_NAS, nas_value(s)), disk]
}

/// A chip: left out when an area has a card, `? label` when one is unknown,
/// otherwise `✓ label` with its value.
fn chip(has_card: bool, value: Option<String>, label: &str) -> Option<String> {
    if has_card {
        return None;
    }
    Some(match value {
        None => format!("{} {label}", text::UNKNOWN),
        Some(v) if v.is_empty() || v == text::OK => format!("{} {label}", text::OK),
        Some(v) => format!("{} {label} {v}", text::OK),
    })
}

fn has_problem(levels: impl IntoIterator<Item = Level>) -> bool {
    levels.into_iter().any(|l| severity(l).is_some())
}

fn unifi_chips(u: &UnifiSnapshot) -> Vec<String> {
    let wan_card = has_problem(u.wans.iter().filter(|w| !w.idle).map(|w| w.level));
    let levels = network_levels(u);
    let network_value = (!levels.contains(&Level::Unknown)).then(String::new);
    [
        chip(wan_card, internet_value(u), text::ROW_INTERNET),
        chip(has_problem(levels), network_value, text::ROW_NETWORK),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn synology_chips(s: &SynologySnapshot) -> Vec<String> {
    let areas = nas_areas(s);
    let nas_card = has_problem(areas.into_iter().flatten().map(|a| a.level));
    let nas_value = (!areas.into_iter().any(is_unknown)).then(String::new);
    let disk_card = has_problem(s.volumes.iter().map(|a| a.level));
    [
        chip(nas_card, nas_value, text::ROW_NAS),
        chip(disk_card, disk_pct(s).map(text::percent), text::ROW_DISK),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// "↑ 1 · ⚠ 3", parts hidden at 0.
fn counts(u: &UnifiSnapshot) -> Option<String> {
    let part = |mark: &str, n: Option<usize>| match n {
        Some(0) => None,
        Some(n) => Some(format!("{mark} {n}")),
        None => Some(format!("{mark} {}", text::UNKNOWN)),
    };
    let parts: Vec<String> = [
        part(text::UPDATES_MARK, u.updates),
        part(text::ALARMS_MARK, u.alarms),
    ]
    .into_iter()
    .flatten()
    .collect();
    join(parts, " · ")
}

fn icon(c: Condition) -> &'static str {
    match c {
        Condition::Clear => "clear",
        Condition::PartlyCloudy => "partly-cloudy",
        Condition::Cloudy => "cloudy",
        Condition::Fog => "fog",
        Condition::Rain => "rain",
        Condition::Snow => "snow",
        Condition::Storm => "storm",
    }
}

/// `None` when the weather was fetched, or its current conditions are for, an
/// earlier day than `now`: a response produced before midnight can arrive after it.
/// A cache without `current_at` goes by the fetch time alone.
fn weather_block(stamped: &Stamped<Weather>, now: DateTime<Tz>) -> Option<WeatherBlock> {
    let today = now.date_naive();
    let fetched = stamped.fetched_at.with_timezone(&now.timezone());
    let w = &stamped.data;
    let current_day = w.current_at.map(|t| t.date());
    if fetched.date_naive() != today || current_day.is_some_and(|d| d != today) {
        return None;
    }
    let forecast = (1..=FORECAST_DAYS)
        .filter_map(|n| today.checked_add_days(Days::new(n)))
        .filter_map(|date| {
            w.day(date).map(|d| ForecastDay {
                label: text::weekday_short2(date).to_string(),
                high_low: text::forecast_high_low(d.max_c, d.min_c),
                word: text::forecast_word(d.condition).to_string(),
            })
        })
        .collect();
    Some(WeatherBlock {
        icon: icon(w.current),
        temp: text::temp(w.current_temp_c),
        condition: text::condition(w.current).to_string(),
        high_low: w
            .day(today)
            .map(|d| text::high_low(d.max_c, d.min_c))
            .unwrap_or_default(),
        precip: w
            .first_precip(today, now.hour(), PRECIP_THRESHOLD)
            .map(|h| text::precip(h.kind, h.at.time())),
        forecast,
        note: is_stale(
            stamped.fetched_at,
            now.with_timezone(&Utc),
            WEATHER_STALE_AFTER,
        )
        .then(|| text::as_of(fetched, today)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{calm_synology, calm_unifi, sample_weather};
    use chrono::TimeZone;
    use chrono_tz::Europe::Warsaw;

    fn now() -> DateTime<Tz> {
        Warsaw.with_ymd_and_hms(2026, 11, 29, 14, 30, 0).unwrap()
    }

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Warsaw
            .with_ymd_and_hms(2026, 11, 29, h, m, 0)
            .unwrap()
            .with_timezone(&Utc)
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

    fn inputs<'a>(
        weather: Option<&'a Stamped<Weather>>,
        unifi: Option<SourceInput<'a, UnifiSnapshot>>,
        synology: Option<SourceInput<'a, SynologySnapshot>>,
    ) -> HealthInputs<'a> {
        HealthInputs {
            now: now(),
            weather,
            unifi,
            synology,
            twydo_sync: None,
        }
    }

    fn area(level: Level, problems: &[&str]) -> Option<AreaState> {
        Some(AreaState {
            level,
            problems: problems.iter().map(|s| s.to_string()).collect(),
        })
    }

    fn rows(col: &RightColumn) -> Vec<(&str, &str)> {
        col.rows
            .iter()
            .map(|r| (r.label.as_str(), r.value.as_str()))
            .collect()
    }

    fn headlines(col: &RightColumn) -> Vec<&str> {
        col.cards.iter().map(|c| c.headline.as_str()).collect()
    }

    fn details(col: &RightColumn) -> Vec<Option<&str>> {
        col.cards.iter().map(|c| c.detail.as_deref()).collect()
    }

    /// Calm UniFi plus a NAS whose system area warns, to force problem state.
    fn problem_with_unifi(u: &Stamped<UnifiSnapshot>) -> RightColumn {
        let mut s = calm_synology(now());
        s.data.system = area(Level::Warn, &[]);
        build_right(&inputs(None, ok(u), ok(&s)))
    }

    #[test]
    fn calm_matches_mockup_state_1() {
        let (w, u, s) = (
            sample_weather(now()),
            calm_unifi(now()),
            calm_synology(now()),
        );
        let col = build_right(&inputs(Some(&w), ok(&u), ok(&s)));
        assert!(col.calm);
        assert!(col.cards.is_empty() && col.chips.is_empty());
        assert_eq!(col.counts, None);
        assert_eq!(col.more_cards, None);
        assert_eq!(
            rows(&col),
            [
                ("Internet", "13 ms"),
                ("Sieć", "21 klientów"),
                ("NAS", "21/21"),
                ("Dysk", "73%"),
                ("Alarmy", "3"),
            ]
        );
        assert_eq!(col.rows[3].bar_pct, Some(73));
        assert!(col.rows[..4].iter().all(|r| !r.quiet));
        assert!(col.rows[4].quiet);

        let wx = col.weather.expect("weather block");
        assert_eq!(wx.icon, "cloudy");
        assert_eq!(wx.temp, "4°");
        assert_eq!(wx.condition, "Pochmurno");
        assert_eq!(wx.high_low, "↑6° ↓1°");
        assert_eq!(wx.precip.as_deref(), Some("deszcz od 15:00"));
        assert_eq!(wx.note, None);
        let fc: Vec<(&str, &str, &str)> = wx
            .forecast
            .iter()
            .map(|d| (d.label.as_str(), d.high_low.as_str(), d.word.as_str()))
            .collect();
        assert_eq!(
            fc,
            [
                ("pn", "5° / 2°", "deszcz"),
                ("wt", "7° / 0°", "słońce"),
                ("śr", "3° / −2°", "śnieg"),
            ]
        );
    }

    #[test]
    fn updates_row_shown_when_nonzero() {
        let mut u = calm_unifi(now());
        u.data.updates = Some(1);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(
            rows(&col),
            [
                ("Internet", "13 ms"),
                ("Sieć", "21 klientów"),
                ("Aktualizacje", "1"),
                ("Alarmy", "3"),
            ]
        );
        assert!(col.rows[2].quiet);
        let marks: Vec<_> = col.rows.iter().map(|r| r.mark).collect();
        assert_eq!(marks, ["✓", "✓", "↑", "⚠"]);
    }

    #[test]
    fn wan_down_and_containers_problem_matches_mockup_state_2() {
        let mut u = calm_unifi(now());
        let w = &mut u.data.wans;
        w[0].level = Level::Error;
        w[0].connected = false;
        w[0].latency_ms = None;
        w[0].down_since = Some(at(14, 20));
        w[1].idle = false;
        w[1].connected = true;
        w[1].latency_ms = Some(25);
        u.data.updates = Some(1);
        let mut s = calm_synology(now());
        s.data.containers = area(Level::Warn, &["stopped: immich_server, grafana"]);
        s.data.containers_running = Some((19, 21));

        let col = build_right(&inputs(None, ok(&u), ok(&s)));
        assert!(!col.calm);
        assert!(col.rows.is_empty());
        assert_eq!(
            headlines(&col),
            ["Internet 1 nie działa", "Kontenery: problem"]
        );
        assert_eq!(
            details(&col),
            [
                Some("od 14:20 · działa Internet 2"),
                Some("stopped: immich_server, grafana")
            ]
        );
        assert!(col.cards.iter().all(|c| !c.grey));
        assert_eq!(col.chips, ["✓ Sieć", "✓ Dysk 73%"]);
        assert_eq!(col.counts.as_deref(), Some("↑ 1 · ⚠ 3"));
    }

    #[test]
    fn wan_down_from_an_earlier_day_is_dated() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Error;
        u.data.wans[0].connected = false;
        u.data.wans[0].down_since = Some(at(0, 0) - chrono::Duration::minutes(20));
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(details(&col), [Some("od 28.11 23:40")]);
    }

    #[test]
    fn idle_wan_never_carded() {
        let mut u = calm_unifi(now());
        // Even with a bad verdict attached, an idle WAN is ignored.
        u.data.wans[1].level = Level::Error;
        let col = build_right(&inputs(None, ok(&u), None));
        assert!(col.calm);
        assert_eq!(col.rows[0].value, "13 ms");
    }

    #[test]
    fn connected_slow_wan_card() {
        let mut u = calm_unifi(now());
        let w = &mut u.data.wans[0];
        w.level = Level::Warn;
        w.latency_ms = Some(120);
        w.availability = Some(97.0);
        w.outages_24h = 2;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(headlines(&col), ["Internet 1: słabe łącze"]);
        assert_eq!(
            details(&col),
            [Some("120 ms · 97% w 24h · 2 przerwy w 24h")]
        );
        assert_eq!(col.chips, ["✓ Sieć"]);
    }

    #[test]
    fn short_availability_window_has_no_24h_label() {
        let mut u = calm_unifi(now());
        let w = &mut u.data.wans[0];
        w.level = Level::Warn;
        w.latency_ms = None;
        w.availability = Some(97.0);
        w.availability_period_s = Some(3600);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(details(&col), [Some("97%")]);
    }

    #[test]
    fn alarms_and_updates_never_carded() {
        let mut u = calm_unifi(now());
        u.data.alarms = Some(40);
        u.data.updates = Some(3);
        let col = problem_with_unifi(&u);
        assert_eq!(headlines(&col), ["NAS: ostrzeżenie"]);
        assert_eq!(col.counts.as_deref(), Some("↑ 3 · ⚠ 40"));
    }

    #[test]
    fn counts_hide_zero_parts() {
        let mut u = calm_unifi(now());
        u.data.alarms = Some(0);
        assert_eq!(problem_with_unifi(&u).counts, None);
        u.data.updates = Some(2);
        assert_eq!(problem_with_unifi(&u).counts.as_deref(), Some("↑ 2"));
    }

    #[test]
    fn backup_info_not_carded() {
        let mut s = calm_synology(now());
        s.data.backups = area(Level::Ok, &["checking: Backup to SNAIL"]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert!(col.calm);
    }

    #[test]
    fn no_data_is_grey_and_hides_source() {
        let (w, u) = (sample_weather(now()), calm_unifi(now()));
        let mut s = calm_synology(now());
        s.fetched_at = at(13, 45);
        s.data.containers = area(Level::Error, &["x"]);
        let col = build_right(&inputs(Some(&w), ok(&u), failing(Some(&s))));
        assert!(!col.calm);
        assert_eq!(headlines(&col), ["NAS: brak danych"]);
        assert_eq!(details(&col), [Some("stan na 13:45")]);
        assert!(col.cards[0].grey);
        assert_eq!(col.chips, ["✓ Internet 13 ms", "✓ Sieć"]);
        assert_eq!(col.counts.as_deref(), Some("⚠ 3"));
        assert!(col.rows.is_empty());
        assert!(col.weather.is_some());
    }

    #[test]
    fn failed_latest_poll_is_no_data_immediately() {
        let mut u = calm_unifi(now());
        u.fetched_at = at(14, 28);
        let col = build_right(&inputs(None, failing(Some(&u)), None));
        assert_eq!(headlines(&col), ["UniFi: brak danych"]);
        assert_eq!(details(&col), [Some("stan na 14:28")]);
        assert!(col.cards[0].grey);
        assert!(col.chips.is_empty());
        assert_eq!(col.counts, None);
    }

    #[test]
    fn no_data_from_an_earlier_day_is_dated_and_cold_start_has_no_time() {
        let mut s = calm_synology(now());
        s.fetched_at = at(0, 0) - chrono::Duration::minutes(20);
        let col = build_right(&inputs(None, None, failing(Some(&s))));
        assert_eq!(details(&col), [Some("stan na 28.11 23:40")]);

        let col = build_right(&inputs(None, None, failing(None)));
        assert_eq!(details(&col), [None]);
        // Not polled yet: still no data to show.
        let col = build_right(&inputs(
            None,
            None,
            Some(SourceInput {
                data: None,
                failing: false,
            }),
        ));
        assert_eq!(headlines(&col), ["NAS: brak danych"]);
    }

    #[test]
    fn partial_unknown_shows_question_mark() {
        let mut s = calm_synology(now());
        s.data.disks = area(Level::Unknown, &[]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert!(col.calm);
        assert_eq!(rows(&col), [("NAS", "?"), ("Dysk", "73%")]);

        let mut u = calm_unifi(now());
        u.data.devices = DevicesState {
            level: Level::Error,
            names: vec!["SW-Garage".into()],
        };
        let col = build_right(&inputs(None, ok(&u), ok(&s)));
        assert_eq!(headlines(&col), ["1 urządzenie offline"]);
        assert_eq!(details(&col), [Some("SW-Garage")]);
        assert_eq!(col.chips, ["✓ Internet 13 ms", "? NAS", "✓ Dysk 73%"]);
    }

    #[test]
    fn unknown_unifi_areas_show_question_marks() {
        let mut u = calm_unifi(now());
        u.data.wifi.level = Level::Unknown;
        u.data.wifi.clients = None;
        u.data.wans.clear();
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(rows(&col)[..2], [("Internet", "?"), ("Sieć", "?")]);
        let col = problem_with_unifi(&u);
        assert_eq!(col.chips, ["? Internet", "? Sieć", "✓ Dysk 73%"]);
    }

    #[test]
    fn connected_wan_without_latency_is_a_tick() {
        let mut u = calm_unifi(now());
        u.data.wans[0].latency_ms = None;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(col.rows[0].value, "✓");
        assert_eq!(problem_with_unifi(&u).chips[0], "✓ Internet");
    }

    #[test]
    fn unknown_alarm_count_is_question_mark() {
        let mut u = calm_unifi(now());
        u.data.alarms = None;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(
            col.rows
                .last()
                .map(|r| (r.label.as_str(), r.value.as_str())),
            Some(("Alarmy", "?"))
        );
        u.data.alarms = Some(0);
        let col = build_right(&inputs(None, ok(&u), None));
        assert!(col.rows.iter().all(|r| r.label != "Alarmy"));
    }

    #[test]
    fn containers_card_uses_status_problems() {
        let mut s = calm_synology(now());
        s.data.containers = area(Level::Warn, &["stopped: immich_server, grafana"]);
        // The list, read later, says all run.
        assert_eq!(s.data.containers_running, Some((21, 21)));
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(headlines(&col), ["Kontenery: problem"]);
        assert_eq!(details(&col), [Some("stopped: immich_server, grafana")]);
        assert_eq!(nas_value(&s.data), "21/21");

        s.data.containers = area(Level::Error, &[]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(headlines(&col), ["Kontenery: problem"]);
        assert_eq!(details(&col), [None]);
    }

    /// synoctl groups one status's names into one problem line, so two stopped
    /// containers are a single line: the headline names no count and no status.
    #[test]
    fn containers_card_through_real_status() {
        use synoctl::dsm::fixtures::FixtureApi;
        use synoctl::service::Service;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/synology-containers");
        let service = Service::new(
            Box::new(FixtureApi::load(&dir).unwrap()),
            jiff::tz::TimeZone::UTC,
        );
        let status = service.status("2026-11-29T12:00:00Z".parse().unwrap());
        let mut s = calm_synology(now());
        s.data = crate::synology::map_status(&status, None, None).unwrap();
        let containers = s.data.containers.as_ref().expect("containers row");
        assert_eq!(containers.level, Level::Warn);
        assert_eq!(
            containers.problems,
            ["restarting: redis", "stopped: loki, n8n"]
        );

        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(headlines(&col), ["Kontenery: problem"]);
        assert_eq!(
            details(&col),
            [Some("restarting: redis; stopped: loki, n8n")]
        );
        assert!(col.cards.iter().all(|c| !c.grey));
    }

    #[test]
    fn nas_without_container_manager_is_a_tick() {
        let mut s = calm_synology(now());
        s.data.containers = None;
        s.data.containers_running = None;
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(rows(&col), [("NAS", "✓"), ("Dysk", "73%")]);
        s.data.containers = area(Level::Ok, &[]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(rows(&col), [("NAS", "?"), ("Dysk", "73%")]);
    }

    #[test]
    fn synology_cards_join_problems() {
        let mut s = calm_synology(now());
        s.data.system = area(Level::Warn, &["fan degraded"]);
        s.data.volumes = area(Level::Error, &["volume1 crashed", "volume2 degraded"]);
        s.data.disks = area(Level::Warn, &[]);
        s.data.backups = area(Level::Error, &["error: Backup to SNAIL"]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(
            headlines(&col),
            [
                "Wolumin: problem",
                "Kopia zapasowa: problem",
                "NAS: ostrzeżenie"
            ]
        );
        assert_eq!(
            details(&col),
            [
                Some("volume1 crashed; volume2 degraded"),
                Some("error: Backup to SNAIL"),
                Some("fan degraded"),
            ]
        );
        assert_eq!(col.more_cards.as_deref(), Some("+1"));
    }

    #[test]
    fn wifi_and_wired_cards() {
        let mut u = calm_unifi(now());
        u.data.wifi.level = Level::Warn;
        u.data.wifi.poor_clients = ["Kindle", "TV", "Echo", "Roomba"]
            .map(String::from)
            .to_vec();
        u.data.wired.level = Level::Warn;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(
            headlines(&col),
            ["Wi-Fi: problemy", "Sieć przewodowa: problemy"]
        );
        assert_eq!(details(&col), [Some("Kindle, TV, Echo"), None]);
        assert_eq!(col.chips, ["✓ Internet 13 ms"]);
    }

    #[test]
    fn long_detail_is_truncated() {
        let mut s = calm_synology(now());
        let long = "a".repeat(30);
        s.data.system = area(Level::Warn, &[&long, &long]);
        let col = build_right(&inputs(None, None, ok(&s)));
        let d = col.cards[0].detail.as_deref().unwrap();
        assert_eq!(d.chars().count(), 40);
        assert!(d.ends_with('…'));
    }

    #[test]
    fn cards_capped_at_three_with_more() {
        let u = calm_unifi(now());
        let mut s = calm_synology(now());
        s.data.system = area(Level::Warn, &[]);
        s.data.disks = area(Level::Error, &[]);
        s.data.backups = area(Level::Warn, &[]);
        let mut i = inputs(None, failing(Some(&u)), ok(&s));
        i.twydo_sync = Some("Sync stalled");
        let col = build_right(&i);
        assert_eq!(
            headlines(&col),
            [
                "Dyski: problem",
                "NAS: ostrzeżenie",
                "Kopia zapasowa: problem"
            ]
        );
        assert_eq!(col.more_cards.as_deref(), Some("+2"));

        // A grey card comes after the warnings, even from an earlier source.
        s.data.disks = area(Level::Ok, &[]);
        s.data.backups = area(Level::Ok, &[]);
        let col = build_right(&inputs(None, failing(Some(&u)), ok(&s)));
        assert_eq!(headlines(&col), ["NAS: ostrzeżenie", "UniFi: brak danych"]);
        assert_eq!(col.more_cards, None);
    }

    #[test]
    fn twydo_sync_card() {
        let mut i = inputs(None, None, None);
        i.twydo_sync = Some("Sync stalled");
        let col = build_right(&i);
        assert!(!col.calm);
        assert_eq!(headlines(&col), ["Twydo: synchronizacja"]);
        assert_eq!(details(&col), [Some("Sync stalled")]);
        assert!(!col.cards[0].grey);
    }

    #[test]
    fn weather_from_yesterday_is_not_drawn() {
        let mut w = sample_weather(now());
        w.fetched_at = at(0, 0) - chrono::Duration::minutes(20);
        let col = build_right(&inputs(Some(&w), None, None));
        assert!(col.weather.is_none());
        assert!(build_right(&inputs(None, None, None)).weather.is_none());
    }

    /// Produced at 23:45, received at 00:02: yesterday's conditions are not
    /// shown next to today's high/low.
    #[test]
    fn weather_produced_before_midnight_and_received_after_is_not_drawn() {
        let mut w = sample_weather(now());
        let today = now().date_naive();
        w.fetched_at = at(0, 2);
        w.data.current_at = Some(today.pred_opt().unwrap().and_hms_opt(23, 45, 0).unwrap());
        assert!(build_right(&inputs(Some(&w), None, None)).weather.is_none());

        w.data.current_at = Some(today.and_hms_opt(0, 0, 0).unwrap());
        assert!(build_right(&inputs(Some(&w), None, None)).weather.is_some());
    }

    #[test]
    fn forecast_covers_three_days_after_today() {
        let mut w = sample_weather(now());
        w.data.later.pop();
        let col = build_right(&inputs(Some(&w), None, None));
        let labels: Vec<String> = col
            .weather
            .unwrap()
            .forecast
            .into_iter()
            .map(|d| d.label)
            .collect();
        assert_eq!(labels, ["pn", "wt"]);

        // A fourth day after today is never shown.
        let mut w = sample_weather(now());
        let mut extra = w.data.later[1].clone();
        extra.date = extra.date.succ_opt().unwrap();
        w.data.later.push(extra);
        let col = build_right(&inputs(Some(&w), None, None));
        assert_eq!(col.weather.unwrap().forecast.len(), 3);
    }

    #[test]
    fn stale_weather_note() {
        let mut w = sample_weather(now());
        w.fetched_at = at(13, 29);
        let col = build_right(&inputs(Some(&w), None, None));
        assert_eq!(col.weather.unwrap().note.as_deref(), Some("stan na 13:29"));
        w.fetched_at = at(13, 31);
        let col = build_right(&inputs(Some(&w), None, None));
        assert_eq!(col.weather.unwrap().note, None);
    }

    #[test]
    fn precip_after_the_last_likely_hour_is_absent() {
        let w = sample_weather(now());
        let mut i = inputs(Some(&w), None, None);
        i.now = Warsaw.with_ymd_and_hms(2026, 11, 29, 17, 0, 0).unwrap();
        assert_eq!(build_right(&i).weather.unwrap().precip, None);
    }

    #[test]
    fn plurals() {
        assert_eq!(text::devices_offline(1), "1 urządzenie offline");
        assert_eq!(text::devices_offline(2), "2 urządzenia offline");
        assert_eq!(text::devices_offline(5), "5 urządzeń offline");
        assert_eq!(text::devices_offline(12), "12 urządzeń offline");
        assert_eq!(text::devices_offline(22), "22 urządzenia offline");
        assert_eq!(text::przerwy(1), "przerwa");
        assert_eq!(text::przerwy(3), "przerwy");
        assert_eq!(text::przerwy(5), "przerw");
        assert_eq!(text::clients(1), "1 klient");
        assert_eq!(text::clients(21), "21 klientów");
    }

    #[test]
    fn temperatures_use_a_minus_sign_and_never_minus_zero() {
        assert_eq!(text::temp(-2.0), "−2°");
        assert_eq!(text::temp(-0.4), "0°");
        assert_eq!(text::temp(4.6), "5°");
    }

    #[test]
    fn unconfigured_sources_have_no_rows() {
        let col = build_right(&inputs(None, None, None));
        assert!(col.calm);
        assert!(col.rows.is_empty());
    }
}

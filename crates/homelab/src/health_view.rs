//! The right column of the homelab dashboard: weather and homelab health.

use chrono::{DateTime, Days, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::{Stamped, is_stale};
use tablica_weather::{Condition, PRECIP_THRESHOLD, Weather};

use crate::synology::{AreaState, SynologySnapshot};
use crate::text;
use crate::unifi::{Level, UPGRADING, UnifiSnapshot, WanState};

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
    pub chips: Vec<Chip>,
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
    /// The glyph before the label: `✓`, `⚠` for an area at info, or `↑`/`⚠`
    /// on the grey count rows.
    pub mark: &'static str,
    pub label: String,
    /// Empty when a bare `✓` would stand before the note.
    pub value: String,
    /// After the value, for an area at info; the template cuts it to fit.
    pub note: Option<String>,
    pub quiet: bool,
    pub bar_pct: Option<u8>,
}

/// A healthy area in the problem state: `✓ Dysk 73%`, or `⚠ Internet 13 ms`
/// with a note.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Chip {
    pub text: String,
    pub note: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Card {
    pub headline: String,
    pub detail: Option<String>,
    pub kind: CardKind,
}

/// A card's style, and its order: errors, then warnings, then sources
/// without data.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum CardKind {
    Error,
    Warn,
    NoData,
}

fn severity(level: Level) -> Option<CardKind> {
    match level {
        Level::Error => Some(CardKind::Error),
        Level::Warn => Some(CardKind::Warn),
        Level::Ok | Level::Info | Level::Unknown => None,
    }
}

/// Cards in source order.
#[derive(Default)]
struct Cards(Vec<Card>);

impl Cards {
    fn push(&mut self, kind: CardKind, headline: impl Into<String>, detail: Option<String>) {
        self.0.push(Card {
            headline: headline.into(),
            detail: detail
                .filter(|d| !d.is_empty())
                .map(|d| text::truncate(&d, DETAIL_MAX_CHARS)),
            kind,
        });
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
        cards.push(CardKind::Warn, text::TWYDO_SYNC, Some(headline.to_string()));
    }
    let mut cards = cards.0;
    // Stable: source order is kept within a kind.
    cards.sort_by_key(|c| c.kind);
    let more_cards = (cards.len() > MAX_CARDS).then(|| text::more_cards(cards.len() - MAX_CARDS));
    cards.truncate(MAX_CARDS);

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
            cards.push(CardKind::NoData, no_data, as_of);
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
    let d = &u.devices;
    if let Some(sev) = severity(d.level) {
        // Offline first; devices in progress settle on their own.
        let (headline, names) = if !d.offline.is_empty() {
            (text::devices_offline(d.offline.len()), d.offline.clone())
        } else if !d.pending.is_empty() {
            (text::devices_pending(d.pending.len()), d.pending.clone())
        } else {
            (text::DEVICES_PROBLEM.to_string(), Vec::new())
        };
        cards.push(sev, headline, join(names, ", "));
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

fn problem(area: &Option<AreaState>) -> Option<(CardKind, &AreaState)> {
    let a = area.as_ref()?;
    Some((severity(a.level)?, a))
}

fn is_unknown(area: &Option<AreaState>) -> bool {
    area.as_ref().is_some_and(|a| a.level == Level::Unknown)
}

fn is_info(area: &Option<AreaState>) -> bool {
    area.as_ref().is_some_and(|a| a.level == Level::Info)
}

fn row(label: &str, value: impl Into<String>) -> StatusRow {
    StatusRow {
        mark: text::OK,
        label: label.to_string(),
        value: value.into(),
        note: None,
        quiet: false,
        bar_pct: None,
    }
}

/// Whether a row or chip's areas are at info, and its note.
#[derive(Default)]
struct Info {
    on: bool,
    note: Option<String>,
}

impl Info {
    fn new(on: bool, notes: Vec<String>) -> Self {
        Info {
            on,
            note: on.then(|| join(notes, text::NOTE_SEP)).flatten(),
        }
    }

    fn mark(&self) -> &'static str {
        if self.on { text::INFO_MARK } else { text::OK }
    }
}

/// A row with `value`, or `?` (no mark change, no note) when unknown.
fn status_row(label: &str, value: Option<String>, info: Info) -> StatusRow {
    let Some(value) = value else {
        return row(label, text::UNKNOWN);
    };
    let value = if info.note.is_some() && value == text::OK {
        String::new()
    } else {
        value
    };
    StatusRow {
        mark: info.mark(),
        note: info.note,
        ..row(label, value)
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

/// The WAN whose latency is the Internet value: the first connected one.
fn value_wan(u: &UnifiSnapshot) -> Option<usize> {
    u.wans.iter().position(|w| w.connected)
}

/// The Internet value: the first connected WAN's latency, `✓` without one;
/// `None` when unknown (no WAN rows, or a non-idle WAN unknown).
fn internet_value(u: &UnifiSnapshot) -> Option<String> {
    if u.wans.is_empty() || u.wans.iter().any(|w| !w.idle && w.level == Level::Unknown) {
        return None;
    }
    let latency = value_wan(u).and_then(|i| u.wans[i].latency_ms);
    Some(latency.map_or_else(|| text::OK.to_string(), text::ms))
}

/// Why a WAN is at info: past outages, else its availability when unifictl
/// grades it below good, else a latency unifictl grades below good. The
/// value's own WAN leaves its latency to the value.
fn wan_note(w: &WanState, own: bool) -> Option<String> {
    use unifictl::health::{self, Health};
    if w.outages_24h > 0 {
        return Some(text::outages_note(w.outages_24h));
    }
    let availability = w
        .availability
        .filter(|a| health::availability(*a) != Health::Good)
        .map(text::availability_note);
    availability.or_else(|| {
        w.latency_ms
            .filter(|ms| !own && health::latency(*ms) != Health::Good)
            .map(text::ms)
    })
}

/// Non-idle WANs at info. Notes start with the value's WAN; the others are
/// named, unless only one WAN is active.
fn internet_info(u: &UnifiSnapshot) -> Info {
    let active = u.wans.iter().filter(|w| !w.idle).count();
    let value = value_wan(u);
    let mut notes: Vec<(bool, String)> = u
        .wans
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.idle && w.level == Level::Info)
        .filter_map(|(i, w)| {
            let own = Some(i) == value;
            let note = wan_note(w, own)?;
            Some(if own || active == 1 {
                (own, note)
            } else {
                (own, text::named(&w.name, &note))
            })
        })
        .collect();
    // Stable: controller order among the others.
    notes.sort_by_key(|(own, _)| !own);
    let on = u.wans.iter().any(|w| !w.idle && w.level == Level::Info);
    Info::new(on, notes.into_iter().map(|(_, n)| n).collect())
}

fn network_levels(u: &UnifiSnapshot) -> [Level; 3] {
    [u.devices.level, u.wifi.level, u.wired.level]
}

/// Devices in progress, one count per kind, and poor Wi-Fi clients.
fn network_info(u: &UnifiSnapshot) -> Info {
    let mut notes = Vec::new();
    if u.devices.level == Level::Info {
        let all = &u.devices.in_progress;
        let upgrading = all.iter().filter(|d| d.state == UPGRADING).count();
        if upgrading > 0 {
            notes.push(text::upgrading(upgrading));
        }
        if all.len() > upgrading {
            notes.push(text::configuring(all.len() - upgrading));
        }
    }
    let poor = u.wifi.poor_clients.len();
    if u.wifi.level == Level::Info && poor > 0 {
        notes.push(text::poor_wifi(poor));
    }
    Info::new(network_levels(u).contains(&Level::Info), notes)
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
        status_row(text::ROW_INTERNET, internet_value(u), internet_info(u)),
        status_row(
            text::ROW_NETWORK,
            network_clients(u).map(text::clients),
            network_info(u),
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

/// No NAS area has a note: backups' info is filtered out before this.
fn nas_info(s: &SynologySnapshot) -> Info {
    Info::new(nas_areas(s).into_iter().any(is_info), Vec::new())
}

/// A volume at info is being repaired.
fn disk_info(s: &SynologySnapshot) -> Info {
    let on = is_info(&s.volumes);
    Info::new(on, vec![text::REPAIRING.to_string()])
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

/// A repair the status reported, while the volume list gave no usage: the
/// verdict is known, only the number is not.
fn repair_without_usage(s: &SynologySnapshot) -> bool {
    is_info(&s.volumes) && s.volume_used_pct.is_none()
}

fn synology_rows(s: &SynologySnapshot) -> Vec<StatusRow> {
    let pct = disk_pct(s);
    let value = match pct {
        Some(p) => Some(text::percent(p)),
        None if repair_without_usage(s) => Some(text::UNKNOWN.to_string()),
        None => None,
    };
    let disk = StatusRow {
        bar_pct: pct.map(|p| p.round().clamp(0.0, 100.0) as u8),
        ..status_row(text::ROW_DISK, value, disk_info(s))
    };
    let nas = nas_value(s);
    let nas = (nas != text::UNKNOWN).then_some(nas);
    vec![status_row(text::ROW_NAS, nas, nas_info(s)), disk]
}

/// A chip: left out when an area has a card, `? label` when one is unknown,
/// otherwise `✓ label` (`⚠` at info) with its value and note.
fn chip(has_card: bool, value: Option<String>, label: &str, info: Info) -> Option<Chip> {
    if has_card {
        return None;
    }
    let Some(v) = value else {
        return Some(Chip {
            text: format!("{} {label}", text::UNKNOWN),
            note: None,
        });
    };
    let mark = info.mark();
    let text = if v.is_empty() || v == text::OK {
        format!("{mark} {label}")
    } else {
        format!("{mark} {label} {v}")
    };
    Some(Chip {
        text,
        note: info.note,
    })
}

fn has_problem(levels: impl IntoIterator<Item = Level>) -> bool {
    levels.into_iter().any(|l| severity(l).is_some())
}

fn unifi_chips(u: &UnifiSnapshot) -> Vec<Chip> {
    let wan_card = has_problem(u.wans.iter().filter(|w| !w.idle).map(|w| w.level));
    let levels = network_levels(u);
    let network_value = (!levels.contains(&Level::Unknown)).then(String::new);
    [
        chip(
            wan_card,
            internet_value(u),
            text::ROW_INTERNET,
            internet_info(u),
        ),
        chip(
            has_problem(levels),
            network_value,
            text::ROW_NETWORK,
            network_info(u),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn synology_chips(s: &SynologySnapshot) -> Vec<Chip> {
    let areas = nas_areas(s);
    let nas_card = has_problem(areas.into_iter().flatten().map(|a| a.level));
    let nas_value = (!areas.into_iter().any(is_unknown)).then(String::new);
    let disk_card = has_problem(s.volumes.iter().map(|a| a.level));
    [
        chip(nas_card, nas_value, text::ROW_NAS, nas_info(s)),
        chip(
            disk_card,
            disk_pct(s)
                .map(text::percent)
                .or_else(|| repair_without_usage(s).then(String::new)),
            text::ROW_DISK,
            disk_info(s),
        ),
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
    use crate::unifi::{DevicesState, InProgress};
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

    fn kinds(col: &RightColumn) -> Vec<CardKind> {
        col.cards.iter().map(|c| c.kind).collect()
    }

    /// Each chip as one line: "⚠ Internet 13 ms · 2 przerwy".
    fn chips(col: &RightColumn) -> Vec<String> {
        col.chips
            .iter()
            .map(|c| match &c.note {
                Some(n) => format!("{} · {n}", c.text),
                None => c.text.clone(),
            })
            .collect()
    }

    /// (mark, label, value, note) of each row.
    fn marked(col: &RightColumn) -> Vec<(&str, &str, &str, Option<&str>)> {
        col.rows
            .iter()
            .map(|r| {
                (
                    r.mark,
                    r.label.as_str(),
                    r.value.as_str(),
                    r.note.as_deref(),
                )
            })
            .collect()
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
        assert_eq!(kinds(&col), [CardKind::Error, CardKind::Warn]);
        assert_eq!(chips(&col), ["✓ Sieć", "✓ Dysk 73%"]);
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
        assert_eq!(chips(&col), ["✓ Sieć"]);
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
        assert_eq!(kinds(&col), [CardKind::NoData]);
        assert_eq!(chips(&col), ["✓ Internet 13 ms", "✓ Sieć"]);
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
        assert_eq!(kinds(&col), [CardKind::NoData]);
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
            offline: vec!["SW-Garage".into()],
            ..DevicesState::new(Level::Error)
        };
        let col = build_right(&inputs(None, ok(&u), ok(&s)));
        assert_eq!(headlines(&col), ["1 urządzenie offline"]);
        assert_eq!(details(&col), [Some("SW-Garage")]);
        assert_eq!(chips(&col), ["✓ Internet 13 ms", "? NAS", "✓ Dysk 73%"]);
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
        assert_eq!(chips(&col), ["? Internet", "? Sieć", "✓ Dysk 73%"]);
    }

    #[test]
    fn connected_wan_without_latency_is_a_tick() {
        let mut u = calm_unifi(now());
        u.data.wans[0].latency_ms = None;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(col.rows[0].value, "✓");
        assert_eq!(chips(&problem_with_unifi(&u))[0], "✓ Internet");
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
        assert_eq!(kinds(&col), [CardKind::Warn]);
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
        assert_eq!(chips(&col), ["✓ Internet 13 ms"]);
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
        assert_eq!(kinds(&col), [CardKind::Warn]);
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
    fn offline_card_counts_offline_devices_only() {
        let mut u = calm_unifi(now());
        u.data.devices = DevicesState {
            offline: vec!["SW-Garage".into()],
            pending: vec!["AP-Nowy".into()],
            in_progress: vec![in_progress("AP-Salon", "upgrading")],
            ..DevicesState::new(Level::Error)
        };
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(headlines(&col), ["1 urządzenie offline"]);
        assert_eq!(details(&col), [Some("SW-Garage")]);
        assert_eq!(kinds(&col), [CardKind::Error]);
    }

    #[test]
    fn pending_devices_get_a_warn_card() {
        let mut u = calm_unifi(now());
        u.data.devices = DevicesState {
            pending: vec!["AP-Nowy".into(), "SW-Biuro".into()],
            in_progress: vec![in_progress("AP-Salon", "upgrading")],
            ..DevicesState::new(Level::Warn)
        };
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(headlines(&col), ["2 do adopcji"]);
        assert_eq!(details(&col), [Some("AP-Nowy, SW-Biuro")]);
        assert_eq!(kinds(&col), [CardKind::Warn]);
        assert_eq!(chips(&col), ["✓ Internet 13 ms"]);
    }

    fn in_progress(name: &str, state: &str) -> InProgress {
        InProgress {
            name: name.into(),
            state: state.into(),
        }
    }

    #[test]
    fn devices_in_progress_and_poor_wifi_mark_the_network_row() {
        let mut u = calm_unifi(now());
        u.data.devices = DevicesState {
            in_progress: vec![
                in_progress("AP-Salon", "upgrading"),
                in_progress("AP-Garaż", "provisioning"),
                in_progress("AP-Strych", "adopting"),
            ],
            ..DevicesState::new(Level::Info)
        };
        u.data.wifi.level = Level::Info;
        u.data.wifi.poor_clients = vec!["Kindle".into(), "TV".into()];
        let col = build_right(&inputs(None, ok(&u), None));
        assert!(col.calm);
        assert_eq!(
            marked(&col)[1],
            (
                "⚠",
                "Sieć",
                "21 klientów",
                Some("1 aktualizuje · 2 w konfiguracji · 2 słabe Wi-Fi")
            )
        );
        assert_eq!(marked(&col)[0], ("✓", "Internet", "13 ms", None));

        let col = problem_with_unifi(&u);
        assert_eq!(
            chips(&col)[1],
            "⚠ Sieć · 1 aktualizuje · 2 w konfiguracji · 2 słabe Wi-Fi"
        );
    }

    #[test]
    fn network_info_without_a_known_cause_is_a_bare_mark() {
        let mut u = calm_unifi(now());
        u.data.wired.level = Level::Info;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[1], ("⚠", "Sieć", "21 klientów", None));
        assert_eq!(chips(&problem_with_unifi(&u))[1], "⚠ Sieć");
    }

    #[test]
    fn past_outages_mark_the_internet_row_without_a_card() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].outages_24h = 2;
        u.data.wans[0].availability = Some(99.2);
        let col = build_right(&inputs(None, ok(&u), None));
        assert!(col.calm, "{:?}", col.cards);
        assert_eq!(
            marked(&col)[0],
            ("⚠", "Internet", "13 ms", Some("2 przerwy"))
        );
        assert_eq!(
            chips(&problem_with_unifi(&u))[0],
            "⚠ Internet 13 ms · 2 przerwy"
        );
    }

    #[test]
    fn availability_note_has_one_decimal_and_never_reads_100() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].availability = Some(99.85);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0].3, Some("99,8%"));
        u.data.wans[0].availability = Some(99.89);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0].3, Some("99,8%"));
        assert_eq!(text::availability_note(99.96), "99,9%");
        assert_eq!(text::availability_note(97.0), "97,0%");
    }

    #[test]
    fn fair_latency_is_the_value_with_no_note() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].latency_ms = Some(62);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0], ("⚠", "Internet", "62 ms", None));
    }

    /// The first WAN's latency stays the value; a slow second WAN is named
    /// with its own latency, the only thing that explains its info.
    #[test]
    fn fair_latency_on_another_wan_is_a_named_note() {
        let mut u = calm_unifi(now());
        let w2 = &mut u.data.wans[1];
        w2.idle = false;
        w2.connected = true;
        w2.level = Level::Info;
        w2.latency_ms = Some(62);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(
            marked(&col)[0],
            ("⚠", "Internet", "13 ms", Some("Internet 2: 62 ms"))
        );
        assert_eq!(
            chips(&problem_with_unifi(&u))[0],
            "⚠ Internet 13 ms · Internet 2: 62 ms"
        );

        // Outages explain it better than the latency.
        u.data.wans[1].outages_24h = 1;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0].3, Some("Internet 2: 1 przerwa"));
    }

    #[test]
    fn a_note_about_another_wan_names_it() {
        let mut u = calm_unifi(now());
        let w2 = &mut u.data.wans[1];
        w2.idle = false;
        w2.connected = true;
        w2.level = Level::Info;
        w2.outages_24h = 1;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(
            marked(&col)[0],
            ("⚠", "Internet", "13 ms", Some("Internet 2: 1 przerwa"))
        );

        // Both WANs with notes: the value's own WAN goes first, unnamed.
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].outages_24h = 3;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0].3, Some("3 przerwy · Internet 2: 1 przerwa"));
    }

    #[test]
    fn the_only_active_wan_is_never_named() {
        let mut u = calm_unifi(now());
        u.data.wans.swap(0, 1);
        u.data.wans[1].level = Level::Info;
        u.data.wans[1].outages_24h = 5;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0].3, Some("5 przerw"));
    }

    #[test]
    fn info_wan_without_a_field_to_explain_it_is_a_bare_mark() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].latency_ms = None;
        u.data.wans[0].availability = None;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0], ("⚠", "Internet", "✓", None));
    }

    #[test]
    fn a_tick_value_gives_way_to_the_note() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].latency_ms = None;
        u.data.wans[0].outages_24h = 2;
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0], ("⚠", "Internet", "", Some("2 przerwy")));
        assert_eq!(chips(&problem_with_unifi(&u))[0], "⚠ Internet · 2 przerwy");
    }

    #[test]
    fn unknown_area_keeps_its_question_mark_and_no_note() {
        let mut u = calm_unifi(now());
        u.data.wans[0].level = Level::Info;
        u.data.wans[0].outages_24h = 2;
        let mut third = u.data.wans[0].clone();
        third.name = "Internet 3".into();
        third.level = Level::Unknown;
        u.data.wans.push(third);
        let col = build_right(&inputs(None, ok(&u), None));
        assert_eq!(marked(&col)[0], ("✓", "Internet", "?", None));
        assert_eq!(chips(&problem_with_unifi(&u))[0], "? Internet");
    }

    #[test]
    fn a_repair_marks_the_disk_row() {
        let mut s = calm_synology(now());
        s.data.volumes = area(Level::Info, &["volume_1 repairing"]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert!(col.calm);
        assert_eq!(
            marked(&col),
            [
                ("✓", "NAS", "21/21", None),
                ("⚠", "Dysk", "73%", Some("odbudowa"))
            ]
        );
        assert_eq!(col.rows[1].bar_pct, Some(73));

        s.data.containers = area(Level::Warn, &["stopped: grafana"]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(chips(&col), ["⚠ Dysk 73% · odbudowa"]);
    }

    /// The status rated a repair, but the volume list failed: the repair is
    /// still known, only the usage is not.
    #[test]
    fn a_repair_without_usage_keeps_its_mark_and_note() {
        let mut s = calm_synology(now());
        s.data.volumes = area(Level::Info, &["volume_1 repairing"]);
        s.data.volume_used_pct = None;
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(marked(&col)[1], ("⚠", "Dysk", "?", Some("odbudowa")));
        assert_eq!(col.rows[1].bar_pct, None);

        s.data.containers = area(Level::Warn, &["stopped: grafana"]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(chips(&col), ["⚠ Dysk · odbudowa"]);
    }

    #[test]
    fn missing_usage_or_an_unknown_verdict_is_a_question_mark() {
        let mut s = calm_synology(now());
        s.data.volume_used_pct = None;
        s.data.containers = area(Level::Warn, &["stopped: grafana"]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(chips(&col), ["? Dysk"]);
        s.data.containers = area(Level::Ok, &[]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(marked(&col)[1], ("✓", "Dysk", "?", None));

        s.data.volume_used_pct = Some(73.0);
        s.data.volumes = area(Level::Unknown, &[]);
        let col = build_right(&inputs(None, None, ok(&s)));
        assert_eq!(marked(&col)[1], ("✓", "Dysk", "?", None));
    }

    #[test]
    fn card_kinds_serialize_for_the_template() {
        let k = |kind| serde_json::to_value(kind).unwrap();
        assert_eq!(k(CardKind::Error), "error");
        assert_eq!(k(CardKind::Warn), "warn");
        assert_eq!(k(CardKind::NoData), "nodata");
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
        assert_eq!(text::devices_pending(1), "1 do adopcji");
        assert_eq!(text::devices_pending(12), "12 do adopcji");
        assert_eq!(text::upgrading(1), "1 aktualizuje");
        assert_eq!(text::upgrading(3), "3 aktualizują");
        assert_eq!(text::upgrading(5), "5 aktualizuje");
        assert_eq!(text::configuring(2), "2 w konfiguracji");
        assert_eq!(text::poor_wifi(2), "2 słabe Wi-Fi");
        assert_eq!(text::outages_note(1), "1 przerwa");
        assert_eq!(
            text::named("Internet 2", "1 przerwa"),
            "Internet 2: 1 przerwa"
        );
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

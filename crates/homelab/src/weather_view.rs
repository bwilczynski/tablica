//! Weather for the homelab screen: the shared header's current conditions and
//! note, and the forecast tiles of the calm right column.

use chrono::{DateTime, Days, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::{Stamped, is_stale};
use tablica_core::header::HeaderWeather;
use tablica_weather::{PRECIP_THRESHOLD, Weather};

use crate::text;

const FORECAST_DAYS: u64 = 3;

/// Older than this (two 30-minute polls), the weather carries a "stan na" note.
pub const WEATHER_STALE_AFTER: chrono::Duration = chrono::Duration::minutes(60);

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ForecastDay {
    pub label: String,
    /// One of `clear|partly-cloudy|cloudy|fog|rain|snow|storm`.
    pub icon: &'static str,
    pub high: String,
    pub low: String,
}

/// What the weather source gives the screen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeatherParts {
    pub header: Option<HeaderWeather>,
    /// The header's note: stale, from an earlier day, or no data.
    pub note: Option<String>,
    pub forecast: Vec<ForecastDay>,
}

/// `configured`: whether `[homelab.weather]` is set; nothing shows without it.
/// Weather fetched on an earlier day, or whose current conditions are for one,
/// is not drawn: only its "stan na" note is.
pub fn weather_parts(
    configured: bool,
    stamped: Option<&Stamped<Weather>>,
    now: DateTime<Tz>,
) -> WeatherParts {
    if !configured {
        return WeatherParts::default();
    }
    let Some(stamped) = stamped else {
        return WeatherParts {
            note: Some(text::WEATHER_NO_DATA.to_string()),
            ..WeatherParts::default()
        };
    };
    let today = now.date_naive();
    let fetched = stamped.fetched_at.with_timezone(&now.timezone());
    let w = &stamped.data;
    let current_day = w.current_at.map(|t| t.date());
    if fetched.date_naive() != today || current_day.is_some_and(|d| d != today) {
        return WeatherParts {
            note: Some(text::as_of(fetched, today)),
            ..WeatherParts::default()
        };
    }
    let forecast = (1..=FORECAST_DAYS)
        .filter_map(|n| today.checked_add_days(Days::new(n)))
        .filter_map(|date| {
            w.day(date).map(|d| ForecastDay {
                label: text::weekday_short2(date).to_string(),
                icon: d.condition.icon(),
                high: text::temp(d.max_c),
                low: text::temp(d.min_c),
            })
        })
        .collect();
    let detail: Vec<String> = [
        w.day(today).map(|d| text::high_low(d.max_c, d.min_c)),
        w.first_precip(today, now.hour(), PRECIP_THRESHOLD)
            .map(|h| text::precip(h.kind, h.at.time())),
    ]
    .into_iter()
    .flatten()
    .collect();
    WeatherParts {
        header: Some(HeaderWeather {
            icon: w.current.icon(),
            temp: text::temp(w.current_temp_c),
            condition: text::condition(w.current).to_string(),
            detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        }),
        note: is_stale(
            stamped.fetched_at,
            now.with_timezone(&Utc),
            WEATHER_STALE_AFTER,
        )
        .then(|| text::as_of(fetched, today)),
        forecast,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::sample_weather;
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

    fn parts(w: &Stamped<Weather>) -> WeatherParts {
        weather_parts(true, Some(w), now())
    }

    #[test]
    fn header_carries_the_current_weather() {
        let p = parts(&sample_weather(now()));
        let h = p.header.unwrap();
        assert_eq!(h.icon, "cloudy");
        assert_eq!(h.temp, "4°");
        assert_eq!(h.condition, "Pochmurno");
        assert_eq!(h.detail.as_deref(), Some("↑6° ↓1° · deszcz od 15:00"));
        assert_eq!(p.note, None);
    }

    #[test]
    fn forecast_moves_to_the_right_column_with_icons() {
        let p = parts(&sample_weather(now()));
        let fc: Vec<_> = p
            .forecast
            .iter()
            .map(|d| (d.label.as_str(), d.icon, d.high.as_str(), d.low.as_str()))
            .collect();
        assert_eq!(
            fc,
            [
                ("pn", "rain", "5°", "2°"),
                ("wt", "clear", "7°", "0°"),
                ("śr", "snow", "3°", "−2°"),
            ]
        );
    }

    #[test]
    fn stale_weather_moves_to_the_header_note() {
        let mut w = sample_weather(now());
        w.fetched_at = at(13, 29);
        let p = parts(&w);
        assert!(p.header.is_some());
        assert_eq!(p.note.as_deref(), Some("stan na 13:29"));
        w.fetched_at = at(13, 31);
        assert_eq!(parts(&w).note, None);
    }

    #[test]
    fn yesterdays_weather_leaves_only_a_note() {
        let mut w = sample_weather(now());
        w.fetched_at = at(0, 0) - chrono::Duration::minutes(20);
        let p = parts(&w);
        assert_eq!(p.header, None);
        assert_eq!(p.note.as_deref(), Some("stan na 28.11 23:40"));
        assert!(p.forecast.is_empty());

        // Produced at 23:45, received at 00:02: yesterday's conditions are
        // not shown next to today's high/low.
        let today = now().date_naive();
        w.fetched_at = at(0, 2);
        w.data.current_at = Some(today.pred_opt().unwrap().and_hms_opt(23, 45, 0).unwrap());
        let p = parts(&w);
        assert_eq!(p.header, None);
        assert_eq!(p.note.as_deref(), Some("stan na 00:02"));
        assert!(p.forecast.is_empty());

        w.data.current_at = Some(today.and_hms_opt(0, 0, 0).unwrap());
        assert!(parts(&w).header.is_some());
    }

    #[test]
    fn configured_weather_without_data_says_so() {
        let p = weather_parts(true, None, now());
        assert_eq!(p.header, None);
        assert_eq!(p.note.as_deref(), Some(text::WEATHER_NO_DATA));
        let w = sample_weather(now());
        assert_eq!(
            weather_parts(false, Some(&w), now()),
            WeatherParts::default()
        );
    }

    #[test]
    fn forecast_covers_three_days_after_today() {
        let mut w = sample_weather(now());
        w.data.later.pop();
        let labels: Vec<String> = parts(&w).forecast.into_iter().map(|d| d.label).collect();
        assert_eq!(labels, ["pn", "wt"]);

        // A fourth day after today is never shown.
        let mut w = sample_weather(now());
        let mut extra = w.data.later[1].clone();
        extra.date = extra.date.succ_opt().unwrap();
        w.data.later.push(extra);
        assert_eq!(parts(&w).forecast.len(), 3);
    }

    #[test]
    fn precip_after_the_last_likely_hour_is_absent() {
        let w = sample_weather(now());
        let later = Warsaw.with_ymd_and_hms(2026, 11, 29, 17, 0, 0).unwrap();
        let p = weather_parts(true, Some(&w), later);
        assert_eq!(p.header.unwrap().detail.as_deref(), Some("↑6° ↓1°"));
    }
}

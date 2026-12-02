//! Open-Meteo forecast source, shared by the dashboards that show weather.

use chrono::{NaiveDate, NaiveDateTime, Timelike};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use tracing::debug;

/// Minimum precipitation probability (percent) worth mentioning.
pub const PRECIP_THRESHOLD: u8 = 30;

/// Failure of a forecast fetch.
#[derive(Debug, thiserror::Error)]
pub enum WeatherError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("unexpected http status {0}")]
    Status(u16),
    /// A fixed message: parse errors never carry text from the response.
    #[error("cannot parse response: {0}")]
    Parse(&'static str),
}

/// Where to forecast.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct WeatherConfig {
    pub latitude: f64,
    pub longitude: f64,
}

/// Weather condition, shared by sources and views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Condition {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

impl Condition {
    /// The shared weather icon's name: `shared/icons/<name>.svg` in core's templates.
    pub fn icon(self) -> &'static str {
        match self {
            Condition::Clear => "clear",
            Condition::PartlyCloudy => "partly-cloudy",
            Condition::Cloudy => "cloudy",
            Condition::Fog => "fog",
            Condition::Rain => "rain",
            Condition::Snow => "snow",
            Condition::Storm => "storm",
        }
    }
}

/// Kind of expected precipitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrecipKind {
    Rain,
    Snow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    pub current_temp_c: f32,
    pub current: Condition,
    /// Local wall-clock time the current conditions are for (Open-Meteo
    /// `current.time`). `None` in caches written before this field existed.
    #[serde(default)]
    pub current_at: Option<NaiveDateTime>,
    pub today: Daily,
    pub tomorrow: Daily,
    /// The days after tomorrow, when more than two were requested.
    #[serde(default)]
    pub later: Vec<Daily>,
    pub hourly: Vec<HourlyPrecip>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Daily {
    /// Local calendar day this entry forecasts. Caches written before this field
    /// existed load with the epoch date, which never matches a real day, so the
    /// view omits them until the next refresh (at most 30 minutes).
    #[serde(default = "epoch")]
    pub date: NaiveDate,
    pub max_c: f32,
    pub min_c: f32,
    pub condition: Condition,
}

fn epoch() -> NaiveDate {
    NaiveDate::default()
}

impl Weather {
    /// The daily entry for `date`, if the forecast covers it.
    pub fn day(&self, date: NaiveDate) -> Option<&Daily> {
        [&self.today, &self.tomorrow]
            .into_iter()
            .chain(&self.later)
            .find(|d| d.date == date)
    }

    /// The first hour of `day` at or after `from_hour` whose precipitation
    /// probability reaches `threshold`.
    pub fn first_precip(
        &self,
        day: NaiveDate,
        from_hour: u32,
        threshold: u8,
    ) -> Option<&HourlyPrecip> {
        self.hourly
            .iter()
            .find(|h| h.at.date() == day && h.at.hour() >= from_hour && h.probability >= threshold)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HourlyPrecip {
    /// Local wall-clock time.
    pub at: NaiveDateTime,
    pub probability: u8,
    pub kind: PrecipKind,
}

/// Maps a WMO weather code to a condition; unknown codes count as cloudy.
pub fn condition_from_wmo(code: u16) -> Condition {
    match code {
        0 => Condition::Clear,
        1 | 2 => Condition::PartlyCloudy,
        3 => Condition::Cloudy,
        45 | 48 => Condition::Fog,
        51..=67 | 80..=82 => Condition::Rain,
        71..=77 | 85 | 86 => Condition::Snow,
        95..=99 => Condition::Storm,
        _ => Condition::Cloudy,
    }
}

fn precip_kind_from_wmo(code: u16) -> PrecipKind {
    match code {
        71..=77 | 85 | 86 => PrecipKind::Snow,
        _ => PrecipKind::Rain,
    }
}

#[derive(Deserialize)]
struct Raw {
    current: RawCurrent,
    daily: RawDaily,
    hourly: RawHourly,
}

#[derive(Deserialize)]
struct RawCurrent {
    #[serde(default)]
    time: Option<String>,
    temperature_2m: f32,
    weather_code: u16,
}

#[derive(Deserialize)]
struct RawDaily {
    time: Vec<String>,
    weather_code: Vec<u16>,
    temperature_2m_max: Vec<f32>,
    temperature_2m_min: Vec<f32>,
}

#[derive(Deserialize)]
struct RawHourly {
    time: Vec<String>,
    precipitation_probability: Vec<Option<f32>>,
    weather_code: Vec<u16>,
}

/// Parses an Open-Meteo forecast response.
pub fn parse(json: &str) -> Result<Weather, WeatherError> {
    let raw: Raw = serde_json::from_str(json).map_err(|e| {
        debug!(
            source = "weather",
            line = e.line(),
            column = e.column(),
            "parse failed"
        );
        WeatherError::Parse("forecast JSON does not match the expected shape")
    })?;
    let d = &raw.daily;
    let day = |i: usize| -> Result<Daily, WeatherError> {
        match (
            d.time.get(i),
            d.weather_code.get(i),
            d.temperature_2m_max.get(i),
            d.temperature_2m_min.get(i),
        ) {
            (Some(time), Some(&code), Some(&max_c), Some(&min_c)) => Ok(Daily {
                date: NaiveDate::parse_from_str(time, "%Y-%m-%d")
                    .map_err(|_| WeatherError::Parse("bad daily date"))?,
                max_c,
                min_c,
                condition: condition_from_wmo(code),
            }),
            _ => Err(WeatherError::Parse("missing daily entry")),
        }
    };
    let h = &raw.hourly;
    if h.precipitation_probability.len() != h.time.len() || h.weather_code.len() != h.time.len() {
        return Err(WeatherError::Parse("hourly arrays differ in length"));
    }
    let mut hourly = Vec::with_capacity(h.time.len());
    for ((time, prob), &code) in h
        .time
        .iter()
        .zip(&h.precipitation_probability)
        .zip(&h.weather_code)
    {
        // Open-Meteo local times carry no seconds or offset.
        let at = NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M")
            .map_err(|_| WeatherError::Parse("bad hourly time"))?;
        hourly.push(HourlyPrecip {
            at,
            probability: prob.unwrap_or(0.0).clamp(0.0, 100.0).round() as u8,
            kind: precip_kind_from_wmo(code),
        });
    }
    let current_at = raw
        .current
        .time
        .as_deref()
        .map(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M"))
        .transpose()
        .map_err(|_| WeatherError::Parse("bad current time"))?;
    Ok(Weather {
        current_temp_c: raw.current.temperature_2m,
        current: condition_from_wmo(raw.current.weather_code),
        current_at,
        today: day(0)?,
        tomorrow: day(1)?,
        later: (2..d.time.len()).map(day).collect::<Result<_, _>>()?,
        hourly,
    })
}

/// Fetches and parses a forecast covering `forecast_days` days.
pub async fn fetch(
    client: &reqwest::Client,
    base_url: &str,
    cfg: &WeatherConfig,
    tz: Tz,
    forecast_days: u8,
) -> Result<Weather, WeatherError> {
    let url = format!("{}/v1/forecast", base_url.trim_end_matches('/'));
    let resp = client
        .get(url)
        .query(&[
            ("latitude", cfg.latitude.to_string()),
            ("longitude", cfg.longitude.to_string()),
            ("current", "temperature_2m,weather_code".to_string()),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min".to_string(),
            ),
            (
                "hourly",
                "precipitation_probability,weather_code".to_string(),
            ),
            ("timezone", tz.name().to_string()),
            ("forecast_days", forecast_days.to_string()),
        ])
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(WeatherError::Status(status.as_u16()));
    }
    parse(&resp.text().await?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn condition_icons_name_the_shared_svgs() {
        use Condition::*;
        let all = [Clear, PartlyCloudy, Cloudy, Fog, Rain, Snow, Storm];
        let names: Vec<_> = all.iter().map(|c| c.icon()).collect();
        assert_eq!(
            names,
            [
                "clear",
                "partly-cloudy",
                "cloudy",
                "fog",
                "rain",
                "snow",
                "storm"
            ]
        );
        let icons =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/templates/shared/icons");
        for n in names {
            assert!(icons.join(format!("{n}.svg")).is_file(), "{n}.svg");
        }
    }

    use super::*;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const FIXTURE: &str = include_str!("../tests/fixtures/forecast.json");

    #[test]
    fn wmo_mapping() {
        assert_eq!(condition_from_wmo(0), Condition::Clear);
        assert_eq!(condition_from_wmo(1), Condition::PartlyCloudy);
        assert_eq!(condition_from_wmo(2), Condition::PartlyCloudy);
        assert_eq!(condition_from_wmo(3), Condition::Cloudy);
        assert_eq!(condition_from_wmo(45), Condition::Fog);
        assert_eq!(condition_from_wmo(48), Condition::Fog);
        for c in (51..=67).chain(80..=82) {
            assert_eq!(condition_from_wmo(c), Condition::Rain, "{c}");
        }
        for c in (71..=77).chain([85, 86]) {
            assert_eq!(condition_from_wmo(c), Condition::Snow, "{c}");
        }
        for c in 95..=99 {
            assert_eq!(condition_from_wmo(c), Condition::Storm, "{c}");
        }
        assert_eq!(condition_from_wmo(1234), Condition::Cloudy);
    }

    #[test]
    fn parses_fixture() {
        let w = parse(FIXTURE).unwrap();
        let v: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
        let expected = v["current"]["temperature_2m"].as_f64().unwrap() as f32;
        assert_eq!(w.current_temp_c, expected);
        assert_eq!(w.hourly.len(), 48);
        assert!(w.today.max_c >= w.today.min_c);
        assert_eq!(w.today.date, NaiveDate::from_ymd_opt(2026, 11, 25).unwrap());
        assert_eq!(
            w.tomorrow.date,
            NaiveDate::from_ymd_opt(2026, 11, 26).unwrap()
        );
        assert_eq!(w.day(w.tomorrow.date), Some(&w.tomorrow));
        assert_eq!(w.day(NaiveDate::from_ymd_opt(2026, 11, 27).unwrap()), None);
    }

    #[test]
    fn old_cache_without_dates_still_loads_but_matches_no_day() {
        let w = parse(FIXTURE).unwrap();
        let mut v = serde_json::to_value(&w).unwrap();
        v["today"].as_object_mut().unwrap().remove("date");
        v["tomorrow"].as_object_mut().unwrap().remove("date");
        let old: Weather = serde_json::from_value(v).unwrap();
        assert_eq!(old.day(w.today.date), None);
        assert_eq!(old.day(w.tomorrow.date), None);
    }

    #[test]
    fn current_time_is_kept_and_old_caches_load_without_it() {
        let w = parse(FIXTURE).unwrap();
        assert_eq!(
            w.current_at,
            Some(d(2026, 11, 25).and_hms_opt(22, 0, 0).unwrap())
        );
        let mut v = serde_json::to_value(&w).unwrap();
        v.as_object_mut().unwrap().remove("current_at");
        let old: Weather = serde_json::from_value(v).unwrap();
        assert_eq!(old.current_at, None);
    }

    #[test]
    fn precip_kind_from_hourly_code() {
        let json = r#"{
            "current": {"temperature_2m": -1.0, "weather_code": 73},
            "daily": {"time": ["2026-01-05", "2026-01-06"], "weather_code": [73, 3], "temperature_2m_max": [0.0, 2.0], "temperature_2m_min": [-3.0, -1.0]},
            "hourly": {"time": ["2026-01-05T08:00", "2026-01-05T09:00"],
                       "precipitation_probability": [80, null],
                       "weather_code": [73, 61]}
        }"#;
        let w = parse(json).unwrap();
        assert_eq!(w.hourly[0].kind, PrecipKind::Snow);
        assert_eq!(w.hourly[0].probability, 80);
        assert_eq!(w.hourly[1].kind, PrecipKind::Rain);
        assert_eq!(w.hourly[1].probability, 0);
        assert_eq!(w.current, Condition::Snow);
    }

    #[test]
    fn parse_rejects_garbage() {
        assert!(matches!(parse("{}"), Err(WeatherError::Parse(_))));
    }

    #[tokio::test]
    async fn fetch_hits_expected_query() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/forecast"))
            .and(query_param("latitude", "52.23"))
            .and(query_param("longitude", "21.01"))
            .and(query_param("current", "temperature_2m,weather_code"))
            .and(query_param(
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min",
            ))
            .and(query_param(
                "hourly",
                "precipitation_probability,weather_code",
            ))
            .and(query_param("timezone", "Europe/Warsaw"))
            .and(query_param("forecast_days", "2"))
            .respond_with(ResponseTemplate::new(200).set_body_string(FIXTURE))
            .expect(1)
            .mount(&server)
            .await;
        let cfg = WeatherConfig {
            latitude: 52.23,
            longitude: 21.01,
        };
        let w = fetch(
            &reqwest::Client::new(),
            &server.uri(),
            &cfg,
            Tz::Europe__Warsaw,
            2,
        )
        .await
        .unwrap();
        assert_eq!(w.hourly.len(), 48);
    }

    #[tokio::test]
    async fn fetch_reports_status() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let cfg = WeatherConfig {
            latitude: 1.0,
            longitude: 2.0,
        };
        let err = fetch(&reqwest::Client::new(), &server.uri(), &cfg, Tz::UTC, 2)
            .await
            .unwrap_err();
        assert!(matches!(err, WeatherError::Status(503)));
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn four_day_json() -> String {
        r#"{
            "current": {"temperature_2m": 1.0, "weather_code": 3},
            "daily": {"time": ["2026-11-29", "2026-11-30", "2026-12-01", "2026-12-02"],
                      "weather_code": [3, 61, 71, 0],
                      "temperature_2m_max": [5.0, 6.0, 1.0, 2.0],
                      "temperature_2m_min": [1.0, 2.0, -3.0, -2.0]},
            "hourly": {"time": [], "precipitation_probability": [], "weather_code": []}
        }"#
        .to_string()
    }

    const TWO_DAY_CACHE_JSON: &str = r#"{
        "current_temp_c": 4.4, "current": "Cloudy",
        "today": {"date": "2026-11-25", "max_c": 6.0, "min_c": 1.0, "condition": "Rain"},
        "tomorrow": {"date": "2026-11-26", "max_c": 3.0, "min_c": -1.0, "condition": "Snow"},
        "hourly": []
    }"#;

    #[test]
    fn parse_keeps_days_after_tomorrow_in_later() {
        let w = parse(&four_day_json()).unwrap();
        assert_eq!(w.today.date, d(2026, 11, 29));
        assert_eq!(w.tomorrow.date, d(2026, 11, 30));
        assert_eq!(
            w.later.iter().map(|x| x.date).collect::<Vec<_>>(),
            [d(2026, 12, 1), d(2026, 12, 2)]
        );
        assert_eq!(w.day(d(2026, 12, 2)).unwrap().date, d(2026, 12, 2));
    }

    #[test]
    fn cache_without_later_loads() {
        let w: Weather = serde_json::from_str(TWO_DAY_CACHE_JSON).unwrap();
        assert!(w.later.is_empty());
    }

    #[tokio::test]
    async fn fetch_sends_forecast_days() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(query_param("forecast_days", "4"))
            .respond_with(ResponseTemplate::new(200).set_body_string(four_day_json()))
            .expect(1)
            .mount(&server)
            .await;
        let cfg = WeatherConfig {
            latitude: 1.0,
            longitude: 2.0,
        };
        let w = fetch(&reqwest::Client::new(), &server.uri(), &cfg, Tz::UTC, 4)
            .await
            .unwrap();
        assert_eq!(w.later.len(), 2);
    }

    #[test]
    fn first_precip_skips_earlier_hours_and_low_probability() {
        let day = d(2026, 11, 25);
        let hp = |h, probability| HourlyPrecip {
            at: day.and_hms_opt(h, 0, 0).unwrap(),
            probability,
            kind: PrecipKind::Rain,
        };
        let mut w: Weather = serde_json::from_str(TWO_DAY_CACHE_JSON).unwrap();
        w.hourly = vec![hp(14, 80), hp(15, 20), hp(16, 40)];
        let got = w.first_precip(day, 15, PRECIP_THRESHOLD).unwrap();
        assert_eq!(got.at.time(), day.and_hms_opt(16, 0, 0).unwrap().time());
        assert!(
            w.first_precip(d(2026, 11, 26), 0, PRECIP_THRESHOLD)
                .is_none()
        );
    }
}

//! The header both dashboards share: the date, and the current weather.

use serde::Serialize;

/// The header's full height in px, its 3px rule included (`.hd` in
/// `templates/shared/styles.css.html`). Dashboards lay out below it.
pub const HEADER_PX: u32 = 69;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Header {
    /// The weekday with its comma, drawn black: "Środa,".
    pub weekday: String,
    /// The rest of the date, drawn grey: "25 listopada".
    pub rest: String,
    pub weather: Option<HeaderWeather>,
    /// A stale or unavailable note. With weather it replaces the detail line;
    /// without, it stands alone on the right.
    pub note: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct HeaderWeather {
    /// One of `clear|partly-cloudy|cloudy|fog|rain|snow|storm`.
    pub icon: &'static str,
    pub temp: String,
    pub condition: String,
    pub detail: Option<String>,
}

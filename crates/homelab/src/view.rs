//! The whole homelab screen as a view model.

use chrono::DateTime;
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;
use tablica_core::header::Header;
use tablica_weather::Weather;

use crate::board_view::calm::{self, Board};
use crate::board_view::{HealthInputs, SourceInput};
use crate::config::HomelabConfig;
use crate::pihole::PiholeSnapshot;
use crate::synology::SynologySnapshot;
use crate::tasks_view::{TaskColumn, build_tasks};
use crate::text;
use crate::twydo::TwydoSnapshot;
use crate::unifi::UnifiSnapshot;
use crate::weather_view::weather_parts;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct HomelabView {
    /// Set, and nothing else, when there is no `[homelab]` section.
    pub placeholder: Option<String>,
    /// The shared header; `None` only with the placeholder.
    pub header: Option<Header>,
    /// `None` when Twydo is not configured.
    pub tasks: Option<TaskColumn>,
    /// The status board. `None` when no health source is
    /// configured and Twydo needs no attention.
    pub right: Option<Board>,
}

/// What the caches hold. A source that is not configured is ignored, whatever
/// is passed for it, so the dashboard can pass every cache as is.
///
/// Twydo and weather freshness come from their age alone; UniFi and Synology
/// also need whether the latest poll failed, which turns them into "brak danych".
/// Pi-hole needs it too: a failing Pi-hole is an error row.
pub struct ViewInputs<'a> {
    pub twydo: Option<&'a Stamped<TwydoSnapshot>>,
    pub weather: Option<&'a Stamped<Weather>>,
    pub unifi: SourceInput<'a, UnifiSnapshot>,
    pub synology: SourceInput<'a, SynologySnapshot>,
    pub pihole: SourceInput<'a, PiholeSnapshot>,
}

pub fn build(
    now: DateTime<Tz>,
    cfg: Option<&HomelabConfig>,
    inputs: ViewInputs<'_>,
) -> HomelabView {
    let Some(cfg) = cfg else {
        return HomelabView {
            placeholder: Some(text::HOMELAB_PLACEHOLDER.to_string()),
            header: None,
            tasks: None,
            right: None,
        };
    };
    let twydo = cfg.twydo.as_ref().map(|_| inputs.twydo);
    let twydo_sync = twydo
        .flatten()
        .and_then(|s| s.data.sync_attention.as_deref());
    let weather = weather_parts(cfg.weather.is_some(), inputs.weather, now);
    let (weekday, rest) = text::date_parts(now.date_naive());
    let health = HealthInputs {
        now,
        unifi: cfg.unifi.as_ref().map(|_| inputs.unifi),
        synology: cfg.synology.as_ref().map(|_| inputs.synology),
        pihole: cfg.pihole.as_ref().map(|_| inputs.pihole),
        pihole_home: cfg.pihole.as_ref().and_then(|p| p.home_name.as_deref()),
        twydo_sync,
    };
    // Weather lives in the header: it never earns the right column.
    let any_right = cfg.unifi.is_some()
        || cfg.synology.is_some()
        || cfg.pihole.is_some()
        || twydo_sync.is_some();
    HomelabView {
        placeholder: None,
        header: Some(Header {
            weekday,
            rest,
            weather: weather.header,
            note: weather.note,
        }),
        // Without a right column, the tasks take the full width.
        tasks: twydo.map(|t| build_tasks(t, now, !any_right)),
        // Without a task column, the board takes the full width.
        right: any_right.then(|| calm::build(&health, twydo.is_none())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        calm_pihole, calm_synology, calm_unifi, sample_config, sample_twydo, sample_weather,
    };
    use chrono::TimeZone;
    use chrono_tz::Europe::Warsaw;

    fn now() -> DateTime<Tz> {
        Warsaw.with_ymd_and_hms(2026, 11, 29, 14, 30, 0).unwrap()
    }

    fn empty_config() -> HomelabConfig {
        HomelabConfig {
            twydo: None,
            unifi: None,
            synology: None,
            pihole: None,
            weather: None,
        }
    }

    struct Caches {
        twydo: Stamped<TwydoSnapshot>,
        weather: Stamped<Weather>,
        unifi: Stamped<UnifiSnapshot>,
        synology: Stamped<SynologySnapshot>,
        pihole: Stamped<PiholeSnapshot>,
    }

    impl Caches {
        fn new() -> Self {
            Caches {
                twydo: sample_twydo(now()),
                weather: sample_weather(now()),
                unifi: calm_unifi(now()),
                synology: calm_synology(now()),
                pihole: calm_pihole(now()),
            }
        }

        fn inputs(&self) -> ViewInputs<'_> {
            ViewInputs {
                twydo: Some(&self.twydo),
                weather: Some(&self.weather),
                unifi: SourceInput {
                    data: Some(&self.unifi),
                    failing: false,
                },
                synology: SourceInput {
                    data: Some(&self.synology),
                    failing: false,
                },
                pihole: SourceInput {
                    data: Some(&self.pihole),
                    failing: false,
                },
            }
        }
    }

    #[test]
    fn no_config_is_the_placeholder_only() {
        let c = Caches::new();
        let v = build(now(), None, c.inputs());
        assert_eq!(
            v,
            HomelabView {
                placeholder: Some("Homelab: wkrótce".into()),
                header: None,
                tasks: None,
                right: None,
            }
        );
    }

    #[test]
    fn fully_configured_has_both_columns() {
        let c = Caches::new();
        let v = build(now(), Some(&sample_config()), c.inputs());
        assert_eq!(v.placeholder, None);
        assert_eq!(v.tasks, Some(build_tasks(Some(&c.twydo), now(), false)));
        let right = v.right.unwrap();
        assert_eq!(right.figures.len(), 3);
        assert_eq!(right.nas.unwrap().label, "NAS");
        assert_eq!(right.check, None);
    }

    #[test]
    fn unconfigured_sources_are_ignored() {
        let c = Caches::new();
        let v = build(now(), Some(&empty_config()), c.inputs());
        assert_eq!(v.placeholder, None);
        assert_eq!(v.tasks, None);
        assert_eq!(v.right, None);

        let cfg = HomelabConfig {
            synology: sample_config().synology,
            ..empty_config()
        };
        let right = build(now(), Some(&cfg), c.inputs()).right.unwrap();
        assert!(right.figures.is_empty());
        assert!(right.nas.is_some());
        assert_eq!(
            right.footer,
            calm::Footer::AllOk {
                title: "Wszystko działa",
                checked: "dyski · kontenery · kopie".into(),
            }
        );
        // The sample's updates are at info: a note under the ✓.
        let notes: Vec<_> = right.notes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(notes, ["Aktualizacje"]);
    }

    #[test]
    fn twydo_only_without_attention_has_no_right_column() {
        let c = Caches::new();
        let cfg = HomelabConfig {
            twydo: sample_config().twydo,
            ..empty_config()
        };
        let v = build(now(), Some(&cfg), c.inputs());
        assert_eq!(v.tasks, Some(build_tasks(Some(&c.twydo), now(), true)));
        assert_eq!(v.right, None);
    }

    #[test]
    fn twydo_sync_attention_opens_the_right_column() {
        let mut c = Caches::new();
        c.twydo.data.sync_attention = Some("Sync stalled".into());
        let cfg = HomelabConfig {
            twydo: sample_config().twydo,
            ..empty_config()
        };
        let v = build(now(), Some(&cfg), c.inputs());
        assert_eq!(v.tasks, Some(build_tasks(Some(&c.twydo), now(), false)));
        let right = v.right.unwrap();
        assert!(right.figures.is_empty() && right.nas.is_none());
        let items = right.check.unwrap().items;
        assert_eq!(items.len(), 1);
        assert_eq!(
            (items[0].label.as_str(), items[0].value.as_str()),
            ("Synchr. Twydo", "Synchronizacja wstrzymana")
        );
        assert_eq!(right.footer, calm::Footer::Empty);
    }

    #[test]
    fn cold_start_twydo_shows_no_data_column() {
        let c = Caches::new();
        let mut inputs = c.inputs();
        inputs.twydo = None;
        let v = build(now(), Some(&sample_config()), inputs);
        assert_eq!(
            v.tasks.unwrap().note.as_deref(),
            Some("Zadania: brak danych")
        );
    }

    #[test]
    fn serializes_for_the_template() {
        let c = Caches::new();
        let v = build(now(), Some(&sample_config()), c.inputs());
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!(j["right"]["figures"][0]["unit"], "ms");
        assert_eq!(j["right"]["figures"][0]["look"], "ok");
        assert_eq!(j["header"]["weather"]["icon"], "cloudy");
        assert_eq!(j["right"]["nas"]["label"], "NAS");
        assert_eq!(j["right"]["nas"]["bar_pct"], 73);
        assert_eq!(j["right"]["footer"]["kind"], "all_ok");
        assert!(j["right"].get("ok_areas").is_none());
        assert_eq!(j["tasks"]["sections"][0]["overdue"], true);
        assert_eq!(j["tasks"]["sections"][0]["count"], "1");
        assert_eq!(j["header"]["weekday"], "Niedziela,");
    }
    #[test]
    fn header_carries_the_date_and_current_weather() {
        let c = Caches::new();
        let h = build(now(), Some(&sample_config()), c.inputs())
            .header
            .unwrap();
        assert_eq!(
            (h.weekday.as_str(), h.rest.as_str()),
            ("Niedziela,", "29 listopada")
        );
        let w = h.weather.unwrap();
        assert_eq!((w.temp.as_str(), w.condition.as_str()), ("4°", "Pochmurno"));
        assert_eq!(w.detail.as_deref(), Some("↑6° ↓1° · deszcz od 15:00"));
        assert_eq!(h.note, None);
    }

    #[test]
    fn full_width_tasks_keep_the_header() {
        let c = Caches::new();
        let cfg = HomelabConfig {
            twydo: sample_config().twydo,
            ..empty_config()
        };
        let v = build(now(), Some(&cfg), c.inputs());
        assert!(v.right.is_none());
        let h = v.header.unwrap();
        assert_eq!(h.rest, "29 listopada");
        assert_eq!((h.weather, h.note), (None, None));
    }

    #[test]
    fn health_only_view_has_a_header() {
        let c = Caches::new();
        let cfg = HomelabConfig {
            twydo: None,
            ..sample_config()
        };
        let v = build(now(), Some(&cfg), c.inputs());
        assert!(v.tasks.is_none());
        assert!(v.header.unwrap().weather.is_some());
    }

    #[test]
    fn weather_alone_has_no_right_column() {
        let c = Caches::new();
        let cfg = HomelabConfig {
            twydo: sample_config().twydo,
            weather: sample_config().weather,
            ..empty_config()
        };
        let v = build(now(), Some(&cfg), c.inputs());
        assert_eq!(v.right, None);
        assert_eq!(v.tasks, Some(build_tasks(Some(&c.twydo), now(), true)));
        assert!(v.header.unwrap().weather.is_some());
    }

    #[test]
    fn unavailable_weather_alone_leaves_no_right_column() {
        let c = Caches::new();
        let cfg = HomelabConfig {
            twydo: sample_config().twydo,
            weather: sample_config().weather,
            ..empty_config()
        };
        let mut inputs = c.inputs();
        inputs.weather = None;
        let v = build(now(), Some(&cfg), inputs);
        assert_eq!(v.right, None);
        assert_eq!(v.tasks, Some(build_tasks(Some(&c.twydo), now(), true)));
        assert_eq!(
            v.header.unwrap().note.as_deref(),
            Some(text::WEATHER_NO_DATA)
        );
    }
}

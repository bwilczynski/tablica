//! The whole homelab screen as a view model.

use chrono::DateTime;
use chrono_tz::Tz;
use serde::Serialize;
use tablica_core::cache::Stamped;
use tablica_weather::Weather;

use crate::config::HomelabConfig;
use crate::health_view::{HealthInputs, RightColumn, SourceInput, build_right};
use crate::synology::SynologySnapshot;
use crate::tasks_view::{TaskColumn, build_tasks};
use crate::text;
use crate::twydo::TwydoSnapshot;
use crate::unifi::UnifiSnapshot;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct HomelabView {
    /// Set, and nothing else, when there is no `[homelab]` section.
    pub placeholder: Option<String>,
    /// `None` when Twydo is not configured.
    pub tasks: Option<TaskColumn>,
    /// `None` when no health source or weather is configured and Twydo needs
    /// no attention.
    pub right: Option<RightColumn>,
}

/// What the caches hold. A source that is not configured is ignored, whatever
/// is passed for it, so the dashboard can pass every cache as is.
///
/// Twydo and weather freshness come from their age alone; UniFi and Synology
/// also need whether the latest poll failed, which turns them into "brak danych".
pub struct ViewInputs<'a> {
    pub twydo: Option<&'a Stamped<TwydoSnapshot>>,
    pub weather: Option<&'a Stamped<Weather>>,
    pub unifi: SourceInput<'a, UnifiSnapshot>,
    pub synology: SourceInput<'a, SynologySnapshot>,
}

pub fn build(
    now: DateTime<Tz>,
    cfg: Option<&HomelabConfig>,
    inputs: ViewInputs<'_>,
) -> HomelabView {
    let Some(cfg) = cfg else {
        return HomelabView {
            placeholder: Some(text::HOMELAB_PLACEHOLDER.to_string()),
            tasks: None,
            right: None,
        };
    };
    let twydo = cfg.twydo.as_ref().map(|_| inputs.twydo);
    let twydo_sync = twydo
        .flatten()
        .and_then(|s| s.data.sync_attention.as_deref());
    let health = HealthInputs {
        now,
        weather: cfg.weather.and(inputs.weather),
        unifi: cfg.unifi.as_ref().map(|_| inputs.unifi),
        synology: cfg.synology.as_ref().map(|_| inputs.synology),
        twydo_sync,
    };
    let any_right = cfg.unifi.is_some()
        || cfg.synology.is_some()
        || cfg.weather.is_some()
        || twydo_sync.is_some();
    HomelabView {
        placeholder: None,
        tasks: twydo.map(|t| build_tasks(t, now)),
        right: any_right.then(|| build_right(&health)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{SynologyConfig, TwydoConfig, UnifiAuth, UnifiConfig};
    use crate::test_support::{calm_synology, calm_unifi, sample_twydo, sample_weather};
    use chrono::TimeZone;
    use chrono_tz::Europe::Warsaw;
    use tablica_weather::WeatherConfig;

    fn now() -> DateTime<Tz> {
        Warsaw.with_ymd_and_hms(2026, 11, 29, 14, 30, 0).unwrap()
    }

    fn full_config() -> HomelabConfig {
        HomelabConfig {
            twydo: Some(TwydoConfig {
                url: "ws://twydo".into(),
                key: "k".into(),
            }),
            unifi: Some(UnifiConfig {
                host: "unifi".into(),
                auth: UnifiAuth::ApiKey("k".into()),
                site: "default".into(),
                insecure_tls: false,
            }),
            synology: Some(SynologyConfig {
                host: "nas".into(),
                username: "u".into(),
                password: "p".into(),
                insecure_tls: false,
                auth_version: 6,
            }),
            weather: Some(WeatherConfig {
                latitude: 52.2,
                longitude: 21.0,
            }),
        }
    }

    fn empty_config() -> HomelabConfig {
        HomelabConfig {
            twydo: None,
            unifi: None,
            synology: None,
            weather: None,
        }
    }

    struct Caches {
        twydo: Stamped<TwydoSnapshot>,
        weather: Stamped<Weather>,
        unifi: Stamped<UnifiSnapshot>,
        synology: Stamped<SynologySnapshot>,
    }

    impl Caches {
        fn new() -> Self {
            Caches {
                twydo: sample_twydo(now()),
                weather: sample_weather(now()),
                unifi: calm_unifi(now()),
                synology: calm_synology(now()),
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
                tasks: None,
                right: None,
            }
        );
    }

    #[test]
    fn fully_configured_has_both_columns() {
        let c = Caches::new();
        let v = build(now(), Some(&full_config()), c.inputs());
        assert_eq!(v.placeholder, None);
        assert_eq!(v.tasks, Some(build_tasks(Some(&c.twydo), now())));
        let right = v.right.unwrap();
        assert!(right.calm);
        assert!(right.weather.is_some());
        assert_eq!(right.rows.len(), 5);
    }

    #[test]
    fn unconfigured_sources_are_ignored() {
        let c = Caches::new();
        let v = build(now(), Some(&empty_config()), c.inputs());
        assert_eq!(v.placeholder, None);
        assert_eq!(v.tasks, None);
        assert_eq!(v.right, None);

        let cfg = HomelabConfig {
            synology: full_config().synology,
            ..empty_config()
        };
        let right = build(now(), Some(&cfg), c.inputs()).right.unwrap();
        assert!(right.weather.is_none());
        let labels: Vec<&str> = right.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["NAS", "Dysk"]);
    }

    #[test]
    fn twydo_only_without_attention_has_no_right_column() {
        let c = Caches::new();
        let cfg = HomelabConfig {
            twydo: full_config().twydo,
            ..empty_config()
        };
        let v = build(now(), Some(&cfg), c.inputs());
        assert!(v.tasks.is_some());
        assert_eq!(v.right, None);
    }

    #[test]
    fn twydo_sync_attention_opens_the_right_column() {
        let mut c = Caches::new();
        c.twydo.data.sync_attention = Some("Sync stalled".into());
        let cfg = HomelabConfig {
            twydo: full_config().twydo,
            ..empty_config()
        };
        let right = build(now(), Some(&cfg), c.inputs()).right.unwrap();
        assert!(!right.calm);
        assert_eq!(right.cards[0].headline, "Twydo: synchronizacja");
    }

    #[test]
    fn cold_start_twydo_shows_no_data_column() {
        let c = Caches::new();
        let mut inputs = c.inputs();
        inputs.twydo = None;
        let v = build(now(), Some(&full_config()), inputs);
        assert_eq!(
            v.tasks.unwrap().note.as_deref(),
            Some("Zadania: brak danych")
        );
    }

    #[test]
    fn serializes_for_the_template() {
        let c = Caches::new();
        let v = build(now(), Some(&full_config()), c.inputs());
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!(j["right"]["rows"][0]["value"], "13 ms");
        assert_eq!(j["right"]["weather"]["icon"], "cloudy");
        assert_eq!(j["tasks"]["date"], "Niedziela, 29 listopada");
    }
}

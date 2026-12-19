//! Homelab dashboard: Twydo tasks, weather and homelab health.

pub mod config;
pub mod dashboard;
mod dns;
pub mod health_view;
mod measure;
pub mod pihole;
#[cfg(test)]
mod render_tests;
pub mod synology;
pub mod tasks_view;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod text;
pub mod twydo;
pub mod unifi;
pub mod view;
pub mod weather_view;

pub use dashboard::{HomelabCaches, HomelabDashboard};
pub use twydo::client::pair as twydo_pair;
pub use twydo::client::pair_url as twydo_pair_url;

use std::sync::Arc;

use tablica_core::config::Secrets;
use tablica_core::dashboard::{
    Dashboard, DashboardEntry, ParseResult, ParsedDashboard, PrepareContext,
};

/// The parsed `[homelab]` section; `None` keeps the placeholder.
pub struct ParsedHomelab {
    config: Option<config::HomelabConfig>,
}

impl ParsedDashboard for ParsedHomelab {
    /// Builds the in-memory caches and the http client. No network traffic.
    fn prepare(self: Box<Self>, ctx: &PrepareContext) -> anyhow::Result<Arc<dyn Dashboard>> {
        Ok(Arc::new(HomelabDashboard::new(
            self.config,
            ctx.timezone,
            ctx.data_dir,
        )?))
    }
}

/// Always active.
pub fn entry() -> DashboardEntry {
    DashboardEntry {
        name: dashboard::NAME,
        parse,
    }
}

fn parse(section: Option<&toml::Value>, secrets: &Secrets) -> ParseResult {
    let config = config::parse_config(section, secrets)?;
    Ok(Some(Box::new(ParsedHomelab { config })))
}

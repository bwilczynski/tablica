//! Pi-hole health, from DNS lookups sent straight to it: does it answer, does it
//! block, does it resolve the home zone.

use std::net::Ipv4Addr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::PiholeConfig;
use crate::dns::{self, LookupError, Retry};

/// Asked first: no address for it means Pi-hole is not doing its job.
pub const CANARY: &str = "example.com";
pub const RETRY: Retry = Retry {
    tries: 3,
    timeout: Duration::from_secs(2),
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PiholeSnapshot {
    /// `blocked_name` resolved to 0.0.0.0.
    pub blocking: bool,
    /// Whether `home_name` resolved; `None` when it isn't configured.
    pub home_zone: Option<bool>,
}

impl PiholeSnapshot {
    /// Whether the snapshot puts a card on the screen.
    pub fn has_problem(&self) -> bool {
        !self.blocking || self.home_zone == Some(false)
    }
}

/// Runs the canary, then the blocking and home-zone lookups together. Fails
/// when the canary gets no address; the error names only the server and the
/// canary.
pub async fn fetch(cfg: &PiholeConfig, retry: Retry) -> Result<PiholeSnapshot, String> {
    let server = cfg.server;
    match dns::lookup_a(server, CANARY, retry).await {
        Ok(addrs) if !addrs.is_empty() => {}
        Ok(_) => return Err(format!("{CANARY}: no address from {server}")),
        Err(LookupError::Timeout) => return Err(format!("{CANARY}: no answer from {server}")),
        Err(e) => return Err(format!("{CANARY}: {e} from {server}")),
    }
    let home = async {
        match &cfg.home_name {
            Some(name) => Some(matches!(
                dns::lookup_a(server, name, retry).await,
                Ok(addrs) if !addrs.is_empty()
            )),
            None => None,
        }
    };
    let (blocked, home_zone) = tokio::join!(dns::lookup_a(server, &cfg.blocked_name, retry), home);
    Ok(PiholeSnapshot {
        blocking: matches!(blocked, Ok(addrs) if addrs.contains(&Ipv4Addr::UNSPECIFIED)),
        home_zone,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::dns::fake::{self, Action};

    const HOME: &str = "nas.home.example";
    const BLOCKED: &str = "doubleclick.net";

    fn ip(last: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 0, 2, last)
    }

    fn fast() -> Retry {
        Retry {
            tries: 2,
            timeout: Duration::from_millis(100),
        }
    }

    fn healthy() -> HashMap<&'static str, Vec<Action>> {
        HashMap::from([
            (CANARY, vec![Action::Addrs(vec![ip(10)])]),
            (BLOCKED, vec![Action::Addrs(vec![Ipv4Addr::UNSPECIFIED])]),
            (HOME, vec![Action::Addrs(vec![ip(5)])]),
        ])
    }

    async fn run(
        script: HashMap<&'static str, Vec<Action>>,
        home: Option<&str>,
    ) -> (Result<PiholeSnapshot, String>, fake::Counts, String) {
        let (server, counts) = fake::serve(script).await;
        let cfg = PiholeConfig {
            server,
            blocked_name: BLOCKED.into(),
            home_name: home.map(String::from),
        };
        (fetch(&cfg, fast()).await, counts, server.to_string())
    }

    #[tokio::test]
    async fn healthy_pihole() {
        let (r, _, _) = run(healthy(), Some(HOME)).await;
        assert_eq!(
            r,
            Ok(PiholeSnapshot {
                blocking: true,
                home_zone: Some(true)
            })
        );
        assert!(!r.unwrap().has_problem());
    }

    #[tokio::test]
    async fn blocking_off() {
        let mut s = healthy();
        s.insert(
            BLOCKED,
            vec![Action::Addrs(vec![Ipv4Addr::new(198, 51, 100, 7)])],
        );
        let r = run(s, Some(HOME)).await.0.unwrap();
        assert!(!r.blocking && r.has_problem());
    }

    #[tokio::test]
    async fn blocked_lookup_failing_counts_as_off() {
        let mut s = healthy();
        s.insert(BLOCKED, vec![Action::Silent]);
        assert!(!run(s, Some(HOME)).await.0.unwrap().blocking);
    }

    #[tokio::test]
    async fn home_zone_missing() {
        let mut s = healthy();
        s.insert(HOME, vec![Action::Rcode(3)]);
        let r = run(s, Some(HOME)).await.0.unwrap();
        assert_eq!(r.home_zone, Some(false));
        assert!(r.blocking && r.has_problem());
    }

    #[tokio::test]
    async fn no_home_name_no_lookup() {
        let (r, counts, _) = run(healthy(), None).await;
        assert_eq!(r.unwrap().home_zone, None);
        assert_eq!(fake::count(&counts, HOME), 0);
    }

    #[tokio::test]
    async fn canary_failures_are_errors_and_skip_other_lookups() {
        for (action, want) in [
            (Action::Silent, "example.com: no answer from"),
            (Action::Rcode(3), "example.com: no address from"),
            (Action::NoData, "example.com: no address from"),
            (Action::Rcode(2), "example.com: rcode 2 (SERVFAIL) from"),
        ] {
            let mut s = healthy();
            s.insert(CANARY, vec![action.clone()]);
            let (r, counts, server) = run(s, Some(HOME)).await;
            let err = r.unwrap_err();
            assert_eq!(err, format!("{want} {server}"), "{action:?}");
            assert!(!err.contains(HOME));
            assert_eq!(fake::count(&counts, BLOCKED), 0, "{action:?}");
            assert_eq!(fake::count(&counts, HOME), 0, "{action:?}");
        }
    }
}

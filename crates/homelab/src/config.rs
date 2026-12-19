//! The `[homelab]` config section.

use std::net::{IpAddr, SocketAddr};

use serde::Deserialize;

use tablica_core::config::{ConfigError, REDACTED, Secrets};
use tablica_weather::WeatherConfig;

const SECTION: &str = "homelab";
const DNS_PORT: u16 = 53;
const DEFAULT_BLOCKED_NAME: &str = "doubleclick.net";

#[derive(Clone, Debug)]
pub struct HomelabConfig {
    pub twydo: Option<TwydoConfig>,
    pub unifi: Option<UnifiConfig>,
    pub synology: Option<SynologyConfig>,
    pub pihole: Option<PiholeConfig>,
    pub weather: Option<WeatherConfig>,
}

#[derive(Clone)]
pub struct TwydoConfig {
    pub url: String,
    pub key: String,
}

#[derive(Clone)]
pub struct UnifiConfig {
    pub host: String,
    pub auth: UnifiAuth,
    pub site: String,
    pub insecure_tls: bool,
}

#[derive(Clone)]
pub enum UnifiAuth {
    ApiKey(String),
    Session { username: String, password: String },
}

#[derive(Clone)]
pub struct SynologyConfig {
    pub host: String,
    pub username: String,
    pub password: String,
    pub insecure_tls: bool,
    pub auth_version: u32,
    /// Lifts GitHub's release-lookup rate limit; `None` looks up anonymously.
    pub github_token: Option<String>,
}

/// The Pi-hole checked with DNS lookups; no secret.
#[derive(Clone, Debug, PartialEq)]
pub struct PiholeConfig {
    pub server: SocketAddr,
    /// Must come back as 0.0.0.0 while blocking is on.
    pub blocked_name: String,
    /// A local name Pi-hole should resolve; `None` skips that check.
    pub home_name: Option<String>,
}

impl std::fmt::Debug for TwydoConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TwydoConfig")
            .field("url", &self.url)
            .field("key", &REDACTED)
            .finish()
    }
}

impl std::fmt::Debug for UnifiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnifiConfig")
            .field("host", &self.host)
            .field("auth", &self.auth)
            .field("site", &self.site)
            .field("insecure_tls", &self.insecure_tls)
            .finish()
    }
}

impl std::fmt::Debug for UnifiAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ApiKey(_) => f.debug_tuple("ApiKey").field(&REDACTED).finish(),
            Self::Session { .. } => f
                .debug_struct("Session")
                .field("username", &REDACTED)
                .field("password", &REDACTED)
                .finish(),
        }
    }
}

impl std::fmt::Debug for SynologyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SynologyConfig")
            .field("host", &self.host)
            .field("username", &REDACTED)
            .field("password", &REDACTED)
            .field("insecure_tls", &self.insecure_tls)
            .field("auth_version", &self.auth_version)
            .field(
                "github_token",
                &self.github_token.as_ref().map(|_| REDACTED),
            )
            .finish()
    }
}

// ---- raw (serde) shapes mirroring the TOML ----

#[derive(Deserialize)]
struct RawHomelab {
    twydo: Option<RawTwydo>,
    unifi: Option<RawUnifi>,
    synology: Option<RawSynology>,
    pihole: Option<RawPihole>,
    weather: Option<WeatherConfig>,
}

#[derive(Deserialize)]
struct RawTwydo {
    url: String,
    key_secret: Option<String>,
    key_env: Option<String>,
}

#[derive(Deserialize)]
struct RawUnifi {
    host: String,
    api_key_secret: Option<String>,
    api_key_env: Option<String>,
    username_secret: Option<String>,
    username_env: Option<String>,
    password_secret: Option<String>,
    password_env: Option<String>,
    #[serde(default = "default_site")]
    site: String,
    #[serde(default)]
    insecure_tls: bool,
}

#[derive(Deserialize)]
struct RawSynology {
    host: String,
    username_secret: Option<String>,
    username_env: Option<String>,
    password_secret: Option<String>,
    password_env: Option<String>,
    #[serde(default, deserialize_with = "name_only")]
    github_token_secret: Option<String>,
    #[serde(default, deserialize_with = "name_only")]
    github_token_env: Option<String>,
    /// Never read: only here so a literal token is refused, not ignored.
    #[serde(default, rename = "github_token", deserialize_with = "refuse")]
    _github_token: Option<()>,
    #[serde(default)]
    insecure_tls: bool,
    #[serde(default = "default_auth_version")]
    auth_version: u32,
}

/// Prefixes GitHub puts on its tokens.
const GITHUB_TOKEN_PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];

/// A secret's file or variable name. Anything else fails without echoing the
/// value, which may be the secret itself: a later "not found" error would
/// print the name.
fn name_only<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    match toml::Value::deserialize(d)? {
        toml::Value::String(s) if GITHUB_TOKEN_PREFIXES.iter().any(|p| s.starts_with(p)) => {
            Err(serde::de::Error::custom(
                "looks like a token: put the token in a secret file and give its name",
            ))
        }
        toml::Value::String(s) => Ok(Some(s)),
        _ => Err(serde::de::Error::custom(
            "must be the name of a secret, a string",
        )),
    }
}

/// A literal secret in the config file: refused without echoing it.
fn refuse<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<()>, D::Error> {
    toml::Value::deserialize(d)?;
    Err(serde::de::Error::custom(
        "put the token in a secret file: use github_token_secret or github_token_env",
    ))
}

#[derive(Deserialize)]
struct RawPihole {
    host: String,
    blocked_name: Option<String>,
    home_name: Option<String>,
}

fn default_site() -> String {
    "default".to_owned()
}

fn default_auth_version() -> u32 {
    6
}

fn invalid(message: impl Into<String>) -> ConfigError {
    ConfigError::Dashboard {
        section: SECTION.to_owned(),
        message: message.into(),
    }
}

fn parse_unifi(raw: RawUnifi, secrets: &Secrets) -> Result<UnifiConfig, ConfigError> {
    let has_key = raw.api_key_secret.is_some() || raw.api_key_env.is_some();
    let has_session = raw.username_secret.is_some()
        || raw.username_env.is_some()
        || raw.password_secret.is_some()
        || raw.password_env.is_some();
    let auth = match (has_key, has_session) {
        (true, false) => UnifiAuth::ApiKey(secrets.resolve(
            "homelab.unifi",
            "api_key",
            raw.api_key_secret.as_deref(),
            raw.api_key_env.as_deref(),
        )?),
        (false, true) => UnifiAuth::Session {
            username: secrets.resolve(
                "homelab.unifi",
                "username",
                raw.username_secret.as_deref(),
                raw.username_env.as_deref(),
            )?,
            password: secrets.resolve(
                "homelab.unifi",
                "password",
                raw.password_secret.as_deref(),
                raw.password_env.as_deref(),
            )?,
        },
        _ => {
            return Err(invalid(
                "[homelab.unifi] needs api_key_* or username_*/password_*",
            ));
        }
    };
    Ok(UnifiConfig {
        host: raw.host,
        auth,
        site: raw.site,
        insecure_tls: raw.insecure_tls,
    })
}

fn parse_pihole(raw: RawPihole) -> Result<PiholeConfig, ConfigError> {
    let server = raw
        .host
        .parse::<SocketAddr>()
        .or_else(|_| {
            raw.host
                .parse::<IpAddr>()
                .map(|ip| SocketAddr::new(ip, DNS_PORT))
        })
        .map_err(|_| {
            invalid("[homelab.pihole] host must be an IP address, optionally with a port")
        })?;
    let name = |key: &str, value: String| {
        crate::dns::encode_name(&value)
            .map(|_| value)
            .map_err(|e| invalid(format!("[homelab.pihole] {key}: {e}")))
    };
    Ok(PiholeConfig {
        server,
        blocked_name: name(
            "blocked_name",
            raw.blocked_name
                .unwrap_or_else(|| DEFAULT_BLOCKED_NAME.to_owned()),
        )?,
        home_name: raw.home_name.map(|n| name("home_name", n)).transpose()?,
    })
}

/// Parses the optional `[homelab]` section and resolves its secrets. `None` means
/// nothing is configured and the placeholder stays.
pub fn parse_config(
    section: Option<&toml::Value>,
    secrets: &Secrets,
) -> Result<Option<HomelabConfig>, ConfigError> {
    let Some(section) = section else {
        return Ok(None);
    };
    let raw: RawHomelab = section
        .clone()
        .try_into()
        .map_err(|e: toml::de::Error| invalid(e.to_string().trim().replace('\n', " ")))?;

    let twydo = raw
        .twydo
        .map(|t| {
            Ok::<_, ConfigError>(TwydoConfig {
                key: secrets.resolve(
                    "homelab.twydo",
                    "key",
                    t.key_secret.as_deref(),
                    t.key_env.as_deref(),
                )?,
                url: t.url,
            })
        })
        .transpose()?;
    let unifi = raw.unifi.map(|u| parse_unifi(u, secrets)).transpose()?;
    let synology = raw
        .synology
        .map(|s| {
            Ok::<_, ConfigError>(SynologyConfig {
                username: secrets.resolve(
                    "homelab.synology",
                    "username",
                    s.username_secret.as_deref(),
                    s.username_env.as_deref(),
                )?,
                password: secrets.resolve(
                    "homelab.synology",
                    "password",
                    s.password_secret.as_deref(),
                    s.password_env.as_deref(),
                )?,
                github_token: (s.github_token_secret.is_some() || s.github_token_env.is_some())
                    .then(|| {
                        secrets.resolve(
                            "homelab.synology",
                            "github_token",
                            s.github_token_secret.as_deref(),
                            s.github_token_env.as_deref(),
                        )
                    })
                    .transpose()?
                    .filter(|t| !t.is_empty()),
                host: s.host,
                insecure_tls: s.insecure_tls,
                auth_version: s.auth_version,
            })
        })
        .transpose()?;

    let pihole = raw.pihole.map(parse_pihole).transpose()?;

    if twydo.is_none()
        && unifi.is_none()
        && synology.is_none()
        && pihole.is_none()
        && raw.weather.is_none()
    {
        return Ok(None);
    }
    Ok(Some(HomelabConfig {
        twydo,
        unifi,
        synology,
        pihole,
        weather: raw.weather,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn parse_str(toml: &str, dir: &Path) -> Result<Option<HomelabConfig>, ConfigError> {
        let table: toml::Table = toml::from_str(toml).unwrap();
        parse_config(table.get("homelab"), &Secrets::new(dir.to_owned()))
    }

    fn secrets_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, value) in [
            ("twydo_key", "SECRETTWYDO\n"),
            ("unifi_key", "SECRETUNIFI\n"),
            ("unifi_user", "SECRETUSER\n"),
            ("unifi_pass", "SECRETPASS\n"),
            ("nas_user", "SECRETNASUSER\n"),
            ("nas_pass", "SECRETNASPASS\n"),
            ("gh_token", "SECRETGHTOKEN\n"),
        ] {
            fs::write(dir.path().join(name), value).unwrap();
        }
        dir
    }

    const FULL: &str = r#"
[homelab.twydo]
url = "https://twydo.example.com"
key_secret = "twydo_key"

[homelab.unifi]
host = "https://unifi.example.com"
api_key_secret = "unifi_key"

[homelab.synology]
host = "https://nas.example.com:5001"
username_secret = "nas_user"
password_secret = "nas_pass"

[homelab.pihole]
host = "192.0.2.53"
home_name = "nas.home.example"

[homelab.weather]
latitude = 52.0
longitude = 21.0
"#;

    #[test]
    fn missing_section_is_none() {
        let s = secrets_dir();
        assert!(parse_str("", s.path()).unwrap().is_none());
    }

    #[test]
    fn empty_section_is_none() {
        let s = secrets_dir();
        assert!(parse_str("[homelab]\n", s.path()).unwrap().is_none());
        assert!(
            parse_str("[homelab]\ntoken = \"x\"\n", s.path())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn full_section_parses() {
        let s = secrets_dir();
        let c = parse_str(FULL, s.path()).unwrap().unwrap();
        let twydo = c.twydo.unwrap();
        assert_eq!(twydo.url, "https://twydo.example.com");
        assert_eq!(twydo.key, "SECRETTWYDO");
        let unifi = c.unifi.unwrap();
        assert_eq!(unifi.host, "https://unifi.example.com");
        assert!(matches!(&unifi.auth, UnifiAuth::ApiKey(k) if k == "SECRETUNIFI"));
        assert_eq!(unifi.site, "default");
        assert!(!unifi.insecure_tls);
        let nas = c.synology.unwrap();
        assert_eq!(nas.username, "SECRETNASUSER");
        assert_eq!(nas.password, "SECRETNASPASS");
        assert!(!nas.insecure_tls);
        assert_eq!(nas.auth_version, 6);
        assert_eq!(
            c.pihole.unwrap(),
            PiholeConfig {
                server: "192.0.2.53:53".parse().unwrap(),
                blocked_name: "doubleclick.net".into(),
                home_name: Some("nas.home.example".into()),
            }
        );
        assert_eq!(
            c.weather.unwrap(),
            WeatherConfig {
                latitude: 52.0,
                longitude: 21.0
            }
        );
    }

    #[test]
    fn unifi_session_auth_and_overrides() {
        let s = secrets_dir();
        let toml = r#"
[homelab.unifi]
host = "h"
username_secret = "unifi_user"
password_secret = "unifi_pass"
site = "home"
insecure_tls = true

[homelab.synology]
host = "n"
username_secret = "nas_user"
password_secret = "nas_pass"
auth_version = 7
"#;
        let c = parse_str(toml, s.path()).unwrap().unwrap();
        let unifi = c.unifi.unwrap();
        assert!(matches!(&unifi.auth,
            UnifiAuth::Session { username, password }
                if username == "SECRETUSER" && password == "SECRETPASS"));
        assert_eq!(unifi.site, "home");
        assert!(unifi.insecure_tls);
        assert_eq!(c.synology.unwrap().auth_version, 7);
    }

    #[test]
    fn unifi_needs_exactly_one_auth() {
        let s = secrets_dir();
        for body in [
            "host = \"h\"\n",
            "host = \"h\"\napi_key_secret = \"unifi_key\"\nusername_secret = \"unifi_user\"\npassword_secret = \"unifi_pass\"\n",
        ] {
            let err = parse_str(&format!("[homelab.unifi]\n{body}"), s.path()).unwrap_err();
            assert!(
                matches!(&err, ConfigError::Dashboard { section, message }
                    if section == "homelab"
                        && message == "[homelab.unifi] needs api_key_* or username_*/password_*"),
                "{err}"
            );
        }
    }

    fn pihole(body: &str) -> Result<PiholeConfig, ConfigError> {
        let s = secrets_dir();
        parse_str(&format!("[homelab.pihole]\n{body}"), s.path())
            .map(|c| c.unwrap().pihole.unwrap())
    }

    fn message(err: ConfigError) -> String {
        match err {
            ConfigError::Dashboard { message, .. } => message,
            other => panic!("{other}"),
        }
    }

    #[test]
    fn pihole_parses_with_defaults() {
        let p = pihole("host = \"192.0.2.53\"\n").unwrap();
        assert_eq!(p.server, "192.0.2.53:53".parse().unwrap());
        assert_eq!(p.blocked_name, "doubleclick.net");
        assert_eq!(p.home_name, None);
    }

    #[test]
    fn pihole_alone_is_configured() {
        let c = parse_str(
            "[homelab.pihole]\nhost = \"192.0.2.53\"\n",
            secrets_dir().path(),
        )
        .unwrap()
        .unwrap();
        assert!(c.pihole.is_some() && c.unifi.is_none() && c.weather.is_none());
    }

    #[test]
    fn pihole_host_with_port_and_ipv6() {
        for (host, want) in [
            ("192.0.2.53:5353", "192.0.2.53:5353"),
            ("[2001:db8::53]:53", "[2001:db8::53]:53"),
            ("2001:db8::53", "[2001:db8::53]:53"),
        ] {
            let p = pihole(&format!("host = \"{host}\"\n")).unwrap();
            assert_eq!(p.server, want.parse().unwrap(), "{host}");
        }
    }

    #[test]
    fn pihole_hostname_is_an_error() {
        let err = pihole("host = \"pihole.example\"\n").unwrap_err();
        assert_eq!(
            message(err),
            "[homelab.pihole] host must be an IP address, optionally with a port"
        );
    }

    #[test]
    fn pihole_bad_name_is_an_error() {
        let err = pihole("host = \"192.0.2.53\"\nhome_name = \"a..b\"\n").unwrap_err();
        assert_eq!(message(err), "[homelab.pihole] home_name: empty label");
        let err = pihole("host = \"192.0.2.53\"\nblocked_name = \"\"\n").unwrap_err();
        assert_eq!(message(err), "[homelab.pihole] blocked_name: empty name");
    }

    #[test]
    fn missing_secret_is_an_error_naming_it() {
        let s = secrets_dir();
        fs::remove_file(s.path().join("twydo_key")).unwrap();
        let err = parse_str(FULL, s.path()).unwrap_err();
        assert!(err.to_string().contains("twydo_key"), "{err}");
    }

    #[test]
    fn debug_redacts_secrets() {
        let s = secrets_dir();
        let session = r#"
[homelab.unifi]
host = "h"
username_secret = "unifi_user"
password_secret = "unifi_pass"
"#;
        for toml in [FULL, session] {
            let c = parse_str(toml, s.path()).unwrap().unwrap();
            for dump in [format!("{c:?}"), format!("{c:#?}")] {
                for marker in [
                    "SECRETTWYDO",
                    "SECRETUNIFI",
                    "SECRETUSER",
                    "SECRETPASS",
                    "SECRETNASUSER",
                    "SECRETNASPASS",
                ] {
                    assert!(!dump.contains(marker), "{marker} leaked in {dump}");
                }
                assert!(dump.contains("<redacted>"));
            }
        }
    }

    const NAS: &str = "[homelab.synology]\nhost = \"h\"\nusername_secret = \"nas_user\"\npassword_secret = \"nas_pass\"\n";

    fn nas(extra: &str) -> Result<SynologyConfig, ConfigError> {
        let s = secrets_dir();
        parse_str(&format!("{NAS}{extra}"), s.path()).map(|c| c.unwrap().synology.unwrap())
    }

    #[test]
    fn github_token_absent() {
        assert_eq!(nas("").unwrap().github_token, None);
    }

    #[test]
    fn github_token_present() {
        let c = nas("github_token_secret = \"gh_token\"\n").unwrap();
        assert_eq!(c.github_token.as_deref(), Some("SECRETGHTOKEN"));
    }

    #[test]
    fn github_token_from_env() {
        // SAFETY: a variable no other test reads.
        unsafe { std::env::set_var("TABLICA_TEST_GH_TOKEN", " ENVTOKEN \n") };
        let c = nas("github_token_env = \"TABLICA_TEST_GH_TOKEN\"\n").unwrap();
        assert_eq!(c.github_token.as_deref(), Some("ENVTOKEN"));
    }

    #[test]
    fn empty_github_token_is_no_token() {
        let s = secrets_dir();
        fs::write(s.path().join("gh_empty"), "  \n").unwrap();
        let toml = format!("{NAS}github_token_secret = \"gh_empty\"\n");
        let c = parse_str(&toml, s.path())
            .unwrap()
            .unwrap()
            .synology
            .unwrap();
        assert_eq!(c.github_token, None);
    }

    #[test]
    fn github_token_redacted_in_debug() {
        let c = nas("github_token_secret = \"gh_token\"\n").unwrap();
        for dump in [format!("{c:?}"), format!("{c:#?}")] {
            assert!(!dump.contains("SECRETGHTOKEN"), "{dump}");
            assert!(dump.contains("github_token"), "{dump}");
        }
    }

    #[test]
    fn github_token_bad_type_error_hides_value() {
        for extra in [
            "github_token = 424242\n",
            "github_token = \"ghp_literal\"\n",
            "github_token_secret = 424242\n",
            "github_token_env = [\"424242\"]\n",
            "github_token_secret = \"ghp_literal\"\n",
            "github_token_env = \"github_pat_literal\"\n",
        ] {
            let err = nas(extra).unwrap_err().to_string();
            assert!(err.contains("github_token"), "{extra}: {err}");
            assert!(
                !err.contains("424242") && !err.contains("_literal"),
                "{err}"
            );
        }
    }
}

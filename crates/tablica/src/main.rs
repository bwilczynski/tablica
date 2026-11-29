use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tablica_core::config::Loaded;
use tablica_core::dashboard::DashboardEntry;
use tablica_core::render::TemplateSource;
use tablica_core::server::ServeOptions;
use tablica_family::family_kids;
use tokio::signal::unix::{SignalKind, signal};
use tracing::info;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::{FilterExt, LevelFilter, Targets};
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

/// How long shutdown waits for the fetch loops to stop.
const FETCHER_STOP_TIMEOUT: Duration = Duration::from_secs(1);
/// How long, once serving has stopped, the runtime waits for blocking work still
/// running, then exits regardless. A UniFi or Synology poll stuck in its library
/// call may still be running (it can issue several requests, each bounded only by
/// the per-request timeout); it is not guaranteed to finish before the process exits.
const RUNTIME_STOP_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Parser)]
#[command(name = "tablica", version, about = "TRMNL e-ink backend")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server.
    Serve {
        /// Path to the TOML config file.
        #[arg(long)]
        config: PathBuf,
        /// Directory holding secret files.
        #[arg(long, default_value = "/run/secrets")]
        secrets_dir: PathBuf,
        /// Directory holding templates (overrides the built-in ones).
        #[arg(long)]
        templates: Option<PathBuf>,
    },
    /// Redeem a Twydo pairing code and print the device key to stdout.
    TwydoPair {
        /// Base URL of the Twydo gateway.
        #[arg(long)]
        url: String,
        /// One-time pairing code.
        #[arg(long)]
        code: String,
    },
    /// Record raw responses from an external source as test fixtures.
    Capture {
        #[command(subcommand)]
        source: CaptureSource,
    },
}

#[derive(Subcommand)]
enum CaptureSource {
    /// Log in to Librus once per kid and save the login chain and two timetable weeks.
    Librus {
        /// Path to the TOML config file.
        #[arg(long)]
        config: PathBuf,
        /// Directory holding secret files.
        #[arg(long, default_value = "/run/secrets")]
        secrets_dir: PathBuf,
        /// Output directory (one `kid{N}` subdirectory per kid).
        #[arg(long)]
        out: PathBuf,
    },
}

/// Dependencies whose verbose logs carry secrets or task titles: the WebSocket
/// handshake (the Twydo bearer), decoded frames (task titles), HTTP and TLS
/// internals, session cookies. Never logged below `info`, whatever `RUST_LOG` says.
const SENSITIVE_TARGETS: [&str; 9] = [
    "tungstenite",
    "tokio_tungstenite",
    "hyper",
    "hyper_util",
    "h2",
    "http",
    "reqwest",
    "rustls",
    "cookie_store",
];

/// The cap on [`SENSITIVE_TARGETS`]. A separate filter, so no `RUST_LOG`
/// directive (a more specific target, a span or a field filter) can lift it.
fn sensitive_cap() -> Targets {
    SENSITIVE_TARGETS.iter().fold(
        Targets::new().with_default(LevelFilter::TRACE),
        |t, target| t.with_target(*target, LevelFilter::INFO),
    )
}

/// Logs to stderr at `info`, or as `RUST_LOG` says, never below `info` for
/// [`SENSITIVE_TARGETS`]. Stderr keeps stdout for `twydo-pair`'s key alone.
fn init_logging() {
    let env = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_filter(env.and(sensitive_cap())),
        )
        .init();
}

fn entries() -> Vec<DashboardEntry> {
    vec![tablica_family::entry(), tablica_homelab::entry()]
}

fn load(config: &Path, secrets_dir: &Path) -> anyhow::Result<Loaded> {
    tablica_core::config::load(config, secrets_dir, &entries())
        .with_context(|| format!("loading {}", config.display()))
}

/// Installs SIGTERM and SIGINT handlers; the returned future resolves on the first.
fn shutdown_signal() -> anyhow::Result<impl Future<Output = ()>> {
    let mut term = signal(SignalKind::terminate()).context("installing SIGTERM handler")?;
    let mut int = signal(SignalKind::interrupt()).context("installing SIGINT handler")?;
    Ok(async move {
        tokio::select! {
            _ = term.recv() => info!("SIGTERM received, shutting down"),
            _ = int.recv() => info!("SIGINT received, shutting down"),
        }
    })
}

/// Pairs with the gateway and writes the key, and nothing else, to `out`.
async fn run_pair(url: &str, code: &str, out: &mut impl std::io::Write) -> anyhow::Result<()> {
    let key = tablica_homelab::twydo_pair_url(url, code).await?;
    writeln!(out, "{key}").context("writing the key")?;
    Ok(())
}

fn main() -> anyhow::Result<()> {
    init_logging();
    let command = Cli::parse().command;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("building the runtime")?;
    let result = runtime.block_on(run(command));
    // Dropping the runtime would wait for every blocking thread to finish.
    runtime.shutdown_timeout(RUNTIME_STOP_TIMEOUT);
    result
}

async fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Serve {
            config,
            secrets_dir,
            templates,
        } => {
            let loaded = load(&config, &secrets_dir)?;
            let templates = match templates {
                Some(dir) => TemplateSource::Dir(dir),
                None => TemplateSource::Embedded,
            };
            let opts = ServeOptions {
                templates,
                stop_timeout: FETCHER_STOP_TIMEOUT,
            };
            tablica_core::server::run(loaded, opts, shutdown_signal).await?;
        }
        Command::TwydoPair { url, code } => {
            if let Err(e) = run_pair(&url, &code, &mut std::io::stdout()).await {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
        }
        Command::Capture {
            source:
                CaptureSource::Librus {
                    config,
                    secrets_dir,
                    out,
                },
        } => {
            let kids = family_kids(load(&config, &secrets_dir)?)?;
            tablica_family::capture(&kids, &out).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::run_pair;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn prints_only_the_key() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/pair"))
            .and(body_json(serde_json::json!({ "code": "abc123" })))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "device": "tablica", "key": "k123" })),
            )
            .mount(&server)
            .await;
        let mut out = Vec::new();
        run_pair(&server.uri(), "abc123", &mut out).await.unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "k123\n");
    }

    #[tokio::test]
    async fn a_refused_code_is_an_error_without_the_code() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/pair"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        let mut out = Vec::new();
        let err = run_pair(&server.uri(), "secret-code", &mut out)
            .await
            .unwrap_err();
        assert!(out.is_empty());
        assert!(!format!("{err:#}").contains("secret-code"));
    }
}

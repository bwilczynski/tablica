//! The real `tablica serve` binary as a process: what it logs and how fast it stops.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::json;
use tablica_homelab::twydo::client::fake_gateway::{self as fake, Conn, Script};

const BEARER: &str = "dummy-bearer-7f3a9c";
const TITLE: &str = "dummy-task-title-51e2";

/// Writes secrets and a config whose family sources fail fast locally, plus `homelab`.
fn write_config(root: &Path, homelab: &str) -> (PathBuf, PathBuf) {
    let secrets = root.join("secrets");
    fs::create_dir(&secrets).unwrap();
    for (name, value) in [
        ("ics", "webcal://127.0.0.1:9/c.ics\n"),
        ("twydo_key", &format!("{BEARER}\n")),
        ("unifi_key", "unifi-key\n"),
        ("dsm_user", "user\n"),
        ("dsm_password", "password\n"),
    ] {
        fs::write(secrets.join(name), value).unwrap();
    }
    let text = format!(
        r#"
timezone = "Europe/Warsaw"
base_url = "http://x"
listen = "127.0.0.1:0"
data_dir = {data:?}

[family]
switch_at = "16:00"
calendar_days = 7

[family.calendar]
ics_url_secret = "ics"

[family.weather]
latitude = 1.0
longitude = 2.0

{homelab}
"#,
        data = root.join("data").display().to_string(),
    );
    let config = root.join("config.toml");
    fs::write(&config, text).unwrap();
    (config, secrets)
}

/// A spawned `tablica serve`. Dropping it kills and reaps the child, so a failed
/// assertion never leaves the process running. Output is drained on threads so a
/// chatty child can't block on a full pipe while we wait for it.
struct Serve {
    child: Child,
    stdout: Option<JoinHandle<Vec<u8>>>,
    stderr: Option<JoinHandle<Vec<u8>>>,
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        buf
    })
}

impl Serve {
    fn sigterm(&self) {
        let status = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// Waits up to `limit` for the child to exit; `None` if it is still running.
    async fn wait_exit(&mut self, limit: Duration) -> Option<ExitStatus> {
        let mut status = None;
        wait_for(limit, || {
            status = self.child.try_wait().unwrap();
            status.is_some()
        })
        .await;
        status
    }

    /// Stops the child (killing it if still running) and returns what it wrote.
    fn finish(mut self) -> Output {
        let _ = self.child.kill();
        let status = self.child.wait().unwrap();
        let join =
            |h: Option<JoinHandle<Vec<u8>>>| h.map(|h| h.join().unwrap()).unwrap_or_default();
        Output {
            status,
            stdout: join(self.stdout.take()),
            stderr: join(self.stderr.take()),
        }
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts `tablica serve`; outbound HTTPS to the internet goes to a closed local proxy.
fn spawn(config: &Path, secrets: &Path, rust_log: &str) -> Serve {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tablica"))
        .args(["serve", "--config"])
        .arg(config)
        .arg("--secrets-dir")
        .arg(secrets)
        .env("RUST_LOG", rust_log)
        .env("NO_COLOR", "1")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("NO_PROXY", "127.0.0.1,localhost")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = Some(drain(child.stdout.take().unwrap()));
    let stderr = Some(drain(child.stderr.take().unwrap()));
    Serve {
        child,
        stdout,
        stderr,
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// Polls `done` every 20 ms until it holds or `limit` passes.
async fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    done()
}

#[tokio::test(flavor = "multi_thread")]
async fn trace_logging_never_shows_the_bearer_or_task_titles() {
    let row = json!({
        "uid": "t1", "title": TITLE, "depth": 0,
        "kind": "Task", "due": null, "completed": false,
    });
    let today = "2026-11-29";
    let views = Conn::Views(HashMap::from([
        (
            "next_3_days",
            fake::view(1, today, json!([{ "group": "today", "rows": [row] }])),
        ),
        (
            "today",
            fake::view(1, today, json!([{ "group": "today", "rows": [row] }])),
        ),
        ("done", fake::view(1, today, json!([]))),
    ]));
    let (url, rec) = fake::start(Script(vec![views])).await;

    let dir = tempfile::tempdir().unwrap();
    let homelab = format!("[homelab.twydo]\nurl = {url:?}\nkey_secret = \"twydo_key\"\n");
    let (config, secrets) = write_config(dir.path(), &homelab);
    // Directives naming the capped targets, even more specifically, change nothing.
    let mut child = spawn(
        &config,
        &secrets,
        "trace,tungstenite=trace,tungstenite::protocol=trace,tokio_tungstenite=trace",
    );

    let polled = wait_for(Duration::from_secs(20), || {
        rec.lock().unwrap().requests.len() >= 3
    })
    .await;
    // Let the replies arrive and the snapshot be stored and logged.
    tokio::time::sleep(Duration::from_millis(500)).await;
    child.sigterm();
    let exited = child.wait_exit(Duration::from_secs(10)).await;
    let out = child.finish();
    let log = text(&out);

    assert!(polled, "the gateway was never asked:\n{log}");
    assert!(exited.is_some(), "still running 10 s after SIGTERM:\n{log}");
    assert_eq!(
        rec.lock().unwrap().headers[0]["authorization"],
        format!("Bearer {BEARER}")
    );
    assert!(log.contains("twydo refreshed"), "{log}");
    assert!(log.contains("TRACE"), "trace logging is on:\n{log}");
    assert!(!log.contains(BEARER), "the bearer leaked:\n{log}");
    assert!(!log.contains(TITLE), "a task title leaked:\n{log}");
}

/// A UniFi console and a NAS that accept TCP and never answer: their blocking
/// polls sit in the TLS handshake until the per-request timeout (a minute).
#[tokio::test(flavor = "multi_thread")]
async fn sigterm_stops_within_the_budget_while_a_blocking_poll_stalls() {
    let stalled = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = stalled.local_addr().unwrap();
    stalled.set_nonblocking(true).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let homelab = format!(
        "[homelab.unifi]\nhost = \"{addr}\"\napi_key_secret = \"unifi_key\"\ninsecure_tls = true\n\n\
         [homelab.synology]\nhost = \"{addr}\"\nusername_secret = \"dsm_user\"\n\
         password_secret = \"dsm_password\"\ninsecure_tls = true\n"
    );
    let (config, secrets) = write_config(dir.path(), &homelab);
    let mut child = spawn(&config, &secrets, "info");

    // Hold every accepted connection open, silent.
    let mut held = Vec::new();
    let polled = wait_for(Duration::from_secs(20), || {
        while let Ok((conn, _)) = stalled.accept() {
            held.push(conn);
        }
        held.len() >= 2
    })
    .await;
    assert!(polled, "the stalled peer was never reached");
    // Let the polls get into the handshake.
    tokio::time::sleep(Duration::from_millis(300)).await;

    child.sigterm();
    let stopping = Instant::now();
    let exited = child.wait_exit(Duration::from_secs(5)).await;
    let took = stopping.elapsed();
    let out = child.finish();
    assert!(
        exited.is_some(),
        "still running 5 s after SIGTERM:\n{}",
        text(&out)
    );
    assert!(
        took < Duration::from_millis(2500),
        "took {took:?} to stop:\n{}",
        text(&out)
    );
    assert!(out.status.success(), "{:?}:\n{}", out.status, text(&out));
}

/// Verbose logs go to stderr, so stdout carries the key and nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn twydo_pair_prints_only_the_key_on_stdout_even_with_verbose_logs() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/pair"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "device": "tablica", "key": "k-42" })),
        )
        .mount(&server)
        .await;
    let out = Command::new(env!("CARGO_BIN_EXE_tablica"))
        .args(["twydo-pair", "--url", &server.uri(), "--code", "123456"])
        .env("RUST_LOG", "trace")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "k-42\n");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("TRACE"),
        "{}",
        text(&out)
    );
}

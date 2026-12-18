//! Reading the Twydo gateway: pairing over HTTP, views over `/ws` JSON-RPC.
//!
//! Never log the bearer key or task titles.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;

use super::{TwydoError, TwydoSnapshot, ViewsGetResult, assemble};

/// The one view fetched, as request id 1: Twydo's Next 7 Days, as its sidebar
/// shows it. Added after Twydo 0.8.0, within protocol 6.
const VIEW: &str = "next_days";
const DAYS: u32 = 7;

/// The Twydo protocol generation this client speaks (Twydo 0.8). The gateway closes a
/// socket opened for another generation with code 4006 before forwarding anything.
const GENERATION: u32 = 6;
/// Close code of a gateway whose generation differs from the requested one.
const RELOAD: u16 = 4006;

const MISMATCH: &str = "twydo protocol mismatch: tablica speaks protocol 6 (Twydo 0.8)";
const TOO_OLD: &str =
    "twydo too old: needs protocol 6 with the next_days view (Twydo newer than 0.8.0)";

/// `http(s)://host[:port][/base]` to `ws(s)://host[:port][/base]/ws?generation=N`.
fn ws_url(url: &str) -> Result<String, TwydoError> {
    let url = url.trim_end_matches('/');
    let rest = if let Some(r) = url.strip_prefix("https://") {
        format!("wss://{r}")
    } else if let Some(r) = url.strip_prefix("http://") {
        format!("ws://{r}")
    } else {
        return Err(TwydoError::Connect("unsupported url scheme".into()));
    };
    Ok(format!("{rest}/ws?generation={GENERATION}"))
}

/// Read the Next 7 Days view. The whole call is bounded by `timeout`.
pub async fn fetch_snapshot(
    url: &str,
    key: &str,
    timeout: Duration,
) -> Result<TwydoSnapshot, TwydoError> {
    let ws = ws_url(url)?;
    tokio::time::timeout(timeout, fetch_once(&ws, key))
        .await
        .unwrap_or_else(|_| Err(TwydoError::Connect("timed out".into())))
}

async fn fetch_once(ws_url: &str, key: &str) -> Result<TwydoSnapshot, TwydoError> {
    let mut request = ws_url
        .into_client_request()
        .map_err(|e| TwydoError::Connect(e.to_string()))?;
    let mut auth = HeaderValue::from_str(&format!("Bearer {key}"))
        .map_err(|_| TwydoError::Connect("invalid key".into()))?;
    auth.set_sensitive(true);
    request.headers_mut().insert("Authorization", auth);

    let (mut socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|e| TwydoError::Connect(e.to_string()))?;

    let frame = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "views.get",
        "params": { "view": VIEW, "days": DAYS },
    });
    if let Err(e) = socket.send(Message::text(frame.to_string())).await {
        // A gateway of another generation closes without reading: report its close frame.
        while let Some(Ok(msg)) = socket.next().await {
            if let Message::Close(frame) = msg {
                return Err(closed(frame.as_ref()));
            }
        }
        return Err(TwydoError::Connect(e.to_string()));
    }

    let reply = loop {
        let msg = socket
            .next()
            .await
            .ok_or(TwydoError::Protocol("connection closed early"))?
            .map_err(|e| TwydoError::Connect(e.to_string()))?;
        match msg {
            Message::Text(text) => {
                let frame: Value = serde_json::from_str(text.as_str())
                    .map_err(|_| TwydoError::Protocol("invalid json frame"))?;
                // Notifications carry no id; other ids are not ours.
                if frame.get("id").and_then(Value::as_u64) != Some(1) {
                    continue;
                }
                if let Some(error) = frame.get("error") {
                    return Err(refusal(error));
                }
                let result = frame
                    .get("result")
                    .cloned()
                    .ok_or(TwydoError::Protocol("reply without result"))?;
                break serde_json::from_value::<ViewsGetResult>(result)
                    .map_err(|_| TwydoError::Protocol("malformed views.get result"))?;
            }
            Message::Ping(payload) => {
                socket
                    .send(Message::Pong(payload))
                    .await
                    .map_err(|e| TwydoError::Connect(e.to_string()))?;
            }
            Message::Close(frame) => return Err(closed(frame.as_ref())),
            _ => {}
        }
    };
    // Best effort: the snapshot is already complete.
    let _ = socket.close(None).await;
    if reply.is_protocol_5() {
        return Err(TwydoError::Protocol(TOO_OLD));
    }

    Ok(assemble(reply))
}

/// A close before the reply: 4006 means the gateway speaks another protocol generation.
fn closed(frame: Option<&CloseFrame>) -> TwydoError {
    match frame {
        Some(f) if u16::from(f.code) == RELOAD => TwydoError::Protocol(MISMATCH),
        _ => TwydoError::Protocol("connection closed early"),
    }
}

/// A JSON-RPC `error` object as an error: its code and `data.kind`, never its
/// message, which may quote the request. A kind that is not a short token is dropped.
fn refusal(error: &Value) -> TwydoError {
    let kind = error
        .pointer("/data/kind")
        .and_then(Value::as_str)
        .filter(|k| {
            (1..=32).contains(&k.len())
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .map(str::to_owned);
    // A stack from before the next_days view refuses it with kind "invalid" (an old
    // daemon: "unknown view"; an old gateway: "invalid views.get params"). A mixed
    // stack may instead surface as a closed connection; generic closes are not
    // mapped to this version error.
    if kind.as_deref() == Some("invalid") {
        return TwydoError::Protocol(TOO_OLD);
    }
    TwydoError::Rpc {
        code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
        kind,
    }
}

/// Redeem a pairing code at `POST {url}/pair`, returning the device key.
pub async fn pair(http: &reqwest::Client, url: &str, code: &str) -> Result<String, TwydoError> {
    let response = http
        .post(format!("{}/pair", url.trim_end_matches('/')))
        .json(&json!({ "code": code }))
        .send()
        .await
        .map_err(|e| TwydoError::Connect(e.without_url().to_string()))?;
    match response.status().as_u16() {
        200 => {
            let body: Value = response
                .json()
                .await
                .map_err(|_| TwydoError::Protocol("malformed pair reply"))?;
            body.get("key")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or(TwydoError::Protocol("pair reply without key"))
        }
        401 => Err(TwydoError::PairRefused {
            status: 401,
            reason: "invalid or expired pairing code",
        }),
        status => Err(TwydoError::PairRefused {
            status,
            reason: "pairing failed",
        }),
    }
}

const PAIR_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PAIR_TIMEOUT: Duration = Duration::from_secs(30);

/// [`pair`] with an http client that has connect and request timeouts.
/// Errors never contain the code or the key.
pub async fn pair_url(url: &str, code: &str) -> anyhow::Result<String> {
    let http = reqwest::Client::builder()
        .connect_timeout(PAIR_CONNECT_TIMEOUT)
        .timeout(PAIR_TIMEOUT)
        .build()
        .map_err(|e| anyhow::anyhow!("building the http client: {}", e.without_url()))?;
    Ok(pair(&http, url, code).await?)
}

/// A scriptable in-process gateway, shared with the dashboard and process tests.
#[cfg(any(test, feature = "test-support"))]
pub mod fake_gateway {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    /// How one connection is answered.
    #[derive(Clone)]
    pub enum Conn {
        /// Answer each `views.get` with `result` of its view name (`next_days`).
        Views(HashMap<&'static str, Value>),
        /// Answer request id 1 with this JSON-RPC `error` object and nothing else.
        Refuse(Value),
        /// Accept the connection, read requests, never answer.
        Silent,
        /// Close at once with 4006, as a gateway of another protocol generation does.
        Reload,
    }

    /// Scripts per accepted connection, in order; the last one repeats.
    pub struct Script(pub Vec<Conn>);

    /// What the gateway saw.
    #[derive(Default)]
    pub struct Recorded {
        /// Handshake headers of each connection, names lowercased.
        pub headers: Vec<HashMap<String, String>>,
        /// Handshake query string of each connection (`generation=6`).
        pub queries: Vec<String>,
        /// Every request frame received, across connections.
        pub requests: Vec<Value>,
    }

    pub type Handle = Arc<Mutex<Recorded>>;

    /// Start on `127.0.0.1:0`; returns the `http://` base url and the recorder.
    pub async fn start(script: Script) -> (String, Handle) {
        assert!(!script.0.is_empty());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let recorded = Handle::default();
        let shared = recorded.clone();
        tokio::spawn(async move {
            for n in 0.. {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let conn = script.0[n.min(script.0.len() - 1)].clone();
                tokio::spawn(serve(stream, conn, shared.clone()));
            }
        });
        (url, recorded)
    }

    async fn serve(stream: tokio::net::TcpStream, conn: Conn, recorded: Handle) {
        let rec = recorded.clone();
        // The Err type is fixed by tungstenite's Callback trait.
        #[allow(clippy::result_large_err)]
        let callback = move |req: &Request, resp: Response| {
            let headers = req
                .headers()
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_lowercase(),
                        v.to_str().unwrap_or("").to_owned(),
                    )
                })
                .collect();
            let mut rec = rec.lock().unwrap();
            rec.headers.push(headers);
            rec.queries
                .push(req.uri().query().unwrap_or_default().to_owned());
            Ok(resp)
        };
        let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else {
            return;
        };
        // Like the real gateway: another or no generation is closed before any request.
        let query = recorded.lock().unwrap().queries.last().cloned();
        let generation = format!("generation={}", super::GENERATION);
        let matched = query.is_some_and(|q| q.split('&').any(|kv| kv == generation));
        if matches!(conn, Conn::Reload) || !matched {
            let _ = ws
                .close(Some(CloseFrame {
                    code: CloseCode::Library(4006),
                    reason: "reload: Twydo was updated".into(),
                }))
                .await;
            while let Some(Ok(_)) = ws.next().await {}
            return;
        }
        while let Some(Ok(msg)) = ws.next().await {
            let Message::Text(text) = msg else { continue };
            let Ok(req) = serde_json::from_str::<Value>(text.as_str()) else {
                continue;
            };
            recorded.lock().unwrap().requests.push(req.clone());
            let id = req["id"].clone();
            let reply = match &conn {
                Conn::Silent | Conn::Reload => continue,
                Conn::Refuse(error) => {
                    if id != json!(1) {
                        continue;
                    }
                    json!({ "jsonrpc": "2.0", "id": id, "error": error })
                }
                Conn::Views(views) => {
                    let view = req["params"]["view"].as_str().unwrap_or_default();
                    match views.get(view) {
                        Some(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                        None => continue,
                    }
                }
            };
            if ws.send(Message::text(reply.to_string())).await.is_err() {
                return;
            }
        }
    }

    /// A `views.get` result body.
    pub fn view(revision: u64, today: &str, sections: Value) -> Value {
        json!({
            "epoch": "e1",
            "revision": revision,
            "today": today,
            "now": format!("{today}T08:00:00+01:00"),
            "sections": sections,
        })
    }

    /// A Next 7 Days view at `revision` with a single task `t1` due today.
    pub fn coherent(revision: u64) -> Conn {
        let row = json!({
            "uid": "t1", "title": "Buy milk", "depth": 0,
            "due": null, "completed": false,
        });
        Conn::Views(HashMap::from([(
            "next_days",
            view(
                revision,
                "2026-11-29",
                json!([{ "group": "today", "rows": [row] }]),
            ),
        )]))
    }
}

#[cfg(test)]
mod tests {
    use super::fake_gateway::{self as fake, Conn, Script};
    use super::*;
    use crate::twydo::TaskKind;
    use serde_json::json;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const LONG: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn sends_one_next_7_days_request() {
        let (url, rec) = fake::start(Script(vec![fake::coherent(7)])).await;
        let snap = fetch_snapshot(&url, "sekret", LONG).await.unwrap();
        assert_eq!(snap.days[0].len(), 1);
        assert_eq!(snap.days[0][0].uid, "t1");

        let rec = rec.lock().unwrap();
        assert_eq!(rec.headers[0]["authorization"], "Bearer sekret");
        assert_eq!(rec.queries, ["generation=6"]);
        let views: Vec<_> = rec
            .requests
            .iter()
            .map(|r| {
                assert_eq!(r["jsonrpc"], "2.0");
                assert_eq!(r["method"], "views.get");
                (
                    r["id"].as_u64().unwrap(),
                    r["params"]["view"].as_str().unwrap(),
                    r["params"]["days"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(views, [(1, "next_days", 7)]);
    }

    #[tokio::test]
    async fn upcoming_rows_keep_their_due_date_over_the_wire() {
        let row = json!({
            "uid": "t2", "title": "Pay rent", "depth": 0,
            "due": null, "completed": false,
            "due_date": "2026-12-03",
        });
        let conn = Conn::Views(std::collections::HashMap::from([(
            "next_days",
            fake::view(
                7,
                "2026-11-29",
                json!([{ "group": "next7_days", "rows": [row] }]),
            ),
        )]));
        let (url, _) = fake::start(Script(vec![conn])).await;
        let snap = fetch_snapshot(&url, "k", LONG).await.unwrap();
        assert_eq!(snap.upcoming.len(), 1);
        assert_eq!(snap.upcoming[0].uid, "t2");
        assert_eq!(
            snap.upcoming[0].due_date,
            chrono::NaiveDate::from_ymd_opt(2026, 12, 3)
        );
    }

    /// Protocol 6 rows carry no `kind`; a task with subtasks is drawn like a project.
    #[tokio::test]
    async fn task_with_subtasks_is_a_project() {
        let rows = json!([
            { "uid": "p", "title": "Trip", "depth": 0, "due": null, "completed": false,
              "subtasks": { "done": 1, "total": 3 } },
            { "uid": "t", "title": "Milk", "depth": 0, "due": null, "completed": false,
              "subtasks": null },
        ]);
        let conn = Conn::Views(std::collections::HashMap::from([(
            "next_days",
            fake::view(7, "2026-11-29", json!([{ "group": "today", "rows": rows }])),
        )]));
        let (url, _) = fake::start(Script(vec![conn])).await;
        let snap = fetch_snapshot(&url, "k", LONG).await.unwrap();
        let kinds: Vec<_> = snap.days[0].iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [TaskKind::Project, TaskKind::Task]);
    }

    /// A defensive check: rows that carry `kind` are protocol 5, refused rather than
    /// drawn without their kinds. A real 0.7 gateway refuses `next_days` before
    /// sending rows; that path is `old_gateway_is_reported_as_too_old`.
    #[tokio::test]
    async fn protocol_5_reply_is_reported_as_too_old() {
        let row = json!({
            "uid": "c", "title": "Packing", "depth": 0,
            "kind": "Checklist", "due": null, "completed": false,
        });
        let conn = Conn::Views(std::collections::HashMap::from([(
            "next_days",
            fake::view(
                7,
                "2026-11-29",
                json!([{ "group": "today", "rows": [row] }]),
            ),
        )]));
        let (url, _) = fake::start(Script(vec![conn])).await;
        let err = fetch_snapshot(&url, "k", LONG).await.unwrap_err();
        assert_eq!(err, TwydoError::Protocol(TOO_OLD));
    }

    #[tokio::test]
    async fn other_generation_is_reported_as_mismatch() {
        let (url, _) = fake::start(Script(vec![Conn::Reload])).await;
        let err = fetch_snapshot(&url, "k", LONG).await.unwrap_err();
        assert_eq!(err, TwydoError::Protocol(MISMATCH));
        assert!(err.to_string().contains("protocol 6"), "{err}");
    }

    #[tokio::test]
    async fn old_gateway_is_reported_as_too_old() {
        let refusal = json!({
            "code": -32000,
            "message": "invalid views.get params",
            "data": { "kind": "invalid" },
        });
        let (url, _) = fake::start(Script(vec![Conn::Refuse(refusal)])).await;
        let err = fetch_snapshot(&url, "k", LONG).await.unwrap_err();
        assert_eq!(err, TwydoError::Protocol(TOO_OLD));
        let text = err.to_string();
        assert!(text.contains("protocol 6"), "{text}");
        assert!(!text.contains("invalid views.get"), "{text}");
    }

    #[tokio::test]
    async fn rpc_error_is_reported() {
        let refusal = json!({
            "code": -32000,
            "message": "not allowed for this device",
            "data": { "kind": "forbidden" },
        });
        let (url, _) = fake::start(Script(vec![Conn::Refuse(refusal)])).await;
        let err = fetch_snapshot(&url, "k", LONG).await.unwrap_err();
        assert_eq!(
            err,
            TwydoError::Rpc {
                code: -32000,
                kind: Some("forbidden".into())
            }
        );
        assert_eq!(err.to_string(), "twydo refused (-32000, forbidden)");
    }

    /// The message (which may quote the request) and a kind that is not a token are dropped.
    #[tokio::test]
    async fn rpc_error_text_is_never_kept() {
        let refusal = json!({
            "code": -32602,
            "message": "unknown view 'Buy milk'",
            "data": { "kind": "bad view: Buy milk" },
        });
        let (url, _) = fake::start(Script(vec![Conn::Refuse(refusal)])).await;
        let err = fetch_snapshot(&url, "k", LONG).await.unwrap_err();
        assert_eq!(
            err,
            TwydoError::Rpc {
                code: -32602,
                kind: None
            }
        );
        assert_eq!(err.to_string(), "twydo refused (-32602)");
    }

    #[tokio::test]
    async fn times_out() {
        let (url, _) = fake::start(Script(vec![Conn::Silent])).await;
        let started = std::time::Instant::now();
        let r = fetch_snapshot(&url, "k", Duration::from_millis(200)).await;
        assert!(matches!(r, Err(TwydoError::Connect(_))), "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn ws_url_maps_schemes() {
        assert_eq!(ws_url("http://h:1/").unwrap(), "ws://h:1/ws?generation=6");
        assert_eq!(
            ws_url("https://h/base").unwrap(),
            "wss://h/base/ws?generation=6"
        );
        assert!(ws_url("ftp://h").is_err());
    }

    #[tokio::test]
    async fn pair_returns_key() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/pair"))
            .and(body_json(json!({ "code": "123456" })))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "device": "tablica", "key": "k-1" })),
            )
            .mount(&server)
            .await;
        let key = pair(&reqwest::Client::new(), &server.uri(), "123456")
            .await
            .unwrap();
        assert_eq!(key, "k-1");
    }

    #[tokio::test]
    async fn pair_bad_code_is_401() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/pair"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({ "error": "no" })))
            .mount(&server)
            .await;
        let err = pair(&reqwest::Client::new(), &server.uri(), "000000")
            .await
            .unwrap_err();
        assert_eq!(
            err,
            TwydoError::PairRefused {
                status: 401,
                reason: "invalid or expired pairing code"
            }
        );
    }
}

//! Robustness / protocol-hardening suite (X-COA-SERVER).
//!
//! Tests the classes the happy-path suite (document.rs, model_op.rs,
//! cursor.rs, replay.rs, main.rs, integration.rs) does NOT cover:
//!
//! 1. unknown/malformed envelopes — frames that are not valid JSON, valid
//!    JSON of an unknown `type`, valid envelopes with a missing/bad field,
//!    and empty payloads. The service must not panic and must not poison
//!    the broadcast loop: later valid ops still flow.
//! 2. oversized/flood frames — FIXED (X-COA-HYGIENE, #coa-oversize-no-limit): a frame
//!    larger than `ServiceConfig::max_frame_bytes` (default 256 KiB, env
//!    `COAUTHORING_MAX_FRAME_BYTES`, injected here) is refused BEFORE it is
//!    parsed — the sender gets a `frame too large` error frame, nothing is
//!    applied or broadcast, the socket and the session survive, other
//!    participants see nothing. Asserted with the finding's 1 MiB frame and at
//!    the exact byte boundary (== cap applied, cap+1 refused). The 200-frame
//!    burst is still applied and broadcast in order.
//! 3. identity spoofing / self-echo — FIXED (X-COA-TRUST): ops claimed by a
//!    never-enrolled author are refused (error frame to the sender, nothing
//!    applied/broadcast), duplicate `user_id` sockets get distinct
//!    server-issued `conn_id`s on every outbound frame (per-connection
//!    self-echo filtering), and the self-echo content (user_id still on the
//!    wire) is pinned for client-side filters.
//! 4. session lifecycle/GC/disconnect — WS connects now persist the roster
//!    entry and the last disconnect removes it (drop = leave); a socket that
//!    drops without a leave frame, double join with the same `user_id` via
//!    POST /join, join after the last participant left, and — FIXED
//!    (X-COA-HYGIENE, #coa-no-gc) — the idle reaper: `sweep_idle_sessions`
//!    removes a session with NO live connections once its `last_activity` is
//!    older than the TTL (default 24h, env `COAUTHORING_SESSION_IDLE_TTL_SECS`,
//!    injected here with a backdated `last_activity` instead of sleeping):
//!    row, CRDT, channels, tracker and op-log all go; a session with an open
//!    socket is never reaped; a reaped session's late join fails cleanly
//!    (404 / error frame) exactly like an unknown session.
//! 5. catch-up `since` edges — `Document::ops_since(rev)` at since=0, since
//!    = current head, since > head, and since between persisted revisions,
//!    each asserted with the exact returned envelope shape (measured
//!    semantics: strictly `revision > rev`, revisions PER-USER — since=0
//!    skips every user's revision-0 op, documented as a finding). The HTTP surface
//!    `GET /sessions/{id}/ops?since=` is FIXED (X-COA-HYGIENE,
//!    #coa-ops-http-route-missing): it serves the session's `document_op` log
//!    over the real router — since=0 → the whole log, since>=1 → the strict
//!    suffix `revision > since` — in the broadcast's flattened envelope shape.
//!
//! Tests are plain sync `#[test]` fns driving their async bodies through a
//! current-thread tokio runtime (`block_on` helper).
//! The identity/roster class is FIXED (X-COA-TRUST) and its tests assert the
//! FIXED behavior: the WS upgrade enrolls the connection into the persisted
//! roster (drop = leave), ops from a never-enrolled author are refused
//! (error frame to the sender, nothing applied/broadcast), and every outbound
//! frame carries a server-issued per-connection `conn_id` so two sockets
//! sharing one user_id are distinguishable. Findings that remain documented
//! only (`FINDING:` comments) are summarized in wo-test-harness
//! knowledge/GATES.md. `handle_ws`'s loop body is extracted verbatim into
//! `handle_ws_text` so the real dispatch path is reachable without a socket;
//! the WS-level tests additionally drive the real `app()` router
//! over loopback TCP with a minimal hand-rolled RFC6455 client (no
//! extensions offered, so frames stay plain — no new dependencies).

use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

// ---------------------------------------------------------------------------
// Harness — in-memory AppState + real router + minimal RFC6455 client
// ---------------------------------------------------------------------------

/// Fresh in-memory AppState with the default caps (256 KiB frames, 24h TTL).
fn test_state() -> Arc<AppState> {
    test_state_with(ServiceConfig::default())
}

/// Fresh in-memory AppState with injected caps: SQLite `:memory:` repo + empty
/// channel maps, exactly what `main()` builds for a file DB.
fn test_state_with(config: ServiceConfig) -> Arc<AppState> {
    let repo = SessionRepository::new_in_memory().expect("in-memory db");
    Arc::new(AppState {
        config,
        sessions: Arc::new(Mutex::new(repo)),
        edit_channels: Arc::new(Mutex::new(HashMap::new())),
        presence_channels: Arc::new(Mutex::new(HashMap::new())),
        documents: Arc::new(Mutex::new(HashMap::new())),
        presentation_state: Arc::new(Mutex::new(HashMap::new())),
        presentation_channels: Arc::new(Mutex::new(HashMap::new())),
        spreadsheet_channels: Arc::new(Mutex::new(HashMap::new())),
        pdf_annotation_channels: Arc::new(Mutex::new(HashMap::new())),
        visio_diagram_channels: Arc::new(Mutex::new(HashMap::new())),
        document_op_channels: Arc::new(Mutex::new(HashMap::new())),
        cursor_trackers: Arc::new(Mutex::new(HashMap::new())),
        cursor_channels: Arc::new(Mutex::new(HashMap::new())),
        ws_enrollments: Arc::new(Mutex::new(HashMap::new())),
        document_op_logs: Arc::new(Mutex::new(HashMap::new())),
    })
}

/// Bind the real router on an ephemeral loopback port. Returns the HTTP base
/// URL and the shared state (for direct channel/repo inspection).
async fn spawn_app() -> (String, Arc<AppState>) {
    spawn_app_with(ServiceConfig::default()).await
}

/// `spawn_app` with injected caps (short TTL / small frame cap in tests).
async fn spawn_app_with(config: ServiceConfig) -> (String, Arc<AppState>) {
    let state = test_state_with(config);
    let app = app(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    (format!("http://{addr}"), state)
}

/// Handler results carry a non-Debug error tuple — unwrap with a real message.
fn handler_ok<T>(res: Result<T, (StatusCode, Json<ErrorResponse>)>, what: &str) -> T {
    match res {
        Ok(v) => v,
        Err((code, body)) => panic!("{what} failed: {code} {}", body.0.error),
    }
}

/// POST /sessions via the real handler (no network).
async fn make_session(state: &Arc<AppState>, document_id: &str) -> String {
    let res = handler_ok(
        create_session(
            State(state.clone()),
            Json(CreateSessionRequest {
                document_id: document_id.to_string(),
            }),
        )
        .await,
        "create_session",
    );
    res.0.session_id
}

/// Run an async body on a current-thread runtime. Keeps every robustness
/// test a plain `#[test] fn` (greppable, runtime-explicit, identical bodies).
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
        .block_on(fut)
}

enum Frame {
    Text(String),
    Closed,
}

/// Minimal RFC6455 client: handshake + masked text frames + unmasked reads.
/// Offers no `Sec-WebSocket-Extensions`, so the service cannot negotiate
/// permessage-deflate and every frame stays plain text (tappable/assertable).
struct WsConn {
    stream: tokio::net::TcpStream,
    rbuf: Vec<u8>,
}

impl WsConn {
    async fn connect(base: &str, path: &str) -> Self {
        let addr = base.trim_start_matches("http://").to_string();
        let mut stream = tokio::net::TcpStream::connect(&addr)
            .await
            .expect("tcp connect");
        let key = base64::engine::general_purpose::STANDARD.encode([7u8; 16]);
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .await
            .expect("handshake write");
        let mut conn = Self {
            stream,
            rbuf: Vec::new(),
        };
        let head = conn.read_until_header_end().await;
        assert!(
            head.starts_with("HTTP/1.1 101"),
            "expected 101 switching protocols, got: {}",
            head.lines().next().unwrap_or("<empty>")
        );
        conn
    }

    async fn read_until_header_end(&mut self) -> String {
        loop {
            if let Some(pos) = find_subslice(&self.rbuf, b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&self.rbuf[..pos]).to_string();
                self.rbuf.drain(..pos + 4);
                return head;
            }
            let mut chunk = [0u8; 1024];
            let n = self.stream.read(&mut chunk).await.expect("handshake read");
            assert!(n > 0, "connection closed during handshake");
            self.rbuf.extend_from_slice(&chunk[..n]);
        }
    }

    async fn read_exact_n(&mut self, n: usize) -> Vec<u8> {
        while self.rbuf.len() < n {
            let mut chunk = [0u8; 8192];
            let got = self.stream.read(&mut chunk).await.expect("socket read");
            assert!(got > 0, "socket closed while expecting a frame");
            self.rbuf.extend_from_slice(&chunk[..got]);
        }
        self.rbuf.drain(..n).collect()
    }

    async fn next_frame(&mut self) -> Frame {
        loop {
            let head = self.read_exact_n(2).await;
            let opcode = head[0] & 0x0f;
            assert!(
                head[1] & 0x80 == 0,
                "server frames must be unmasked (RFC6455)"
            );
            let len = match (head[1] & 0x7f) as u64 {
                126 => u16::from_be_bytes(self.read_exact_n(2).await.try_into().expect("2 bytes"))
                    as u64,
                127 => u64::from_be_bytes(self.read_exact_n(8).await.try_into().expect("8 bytes")),
                n => n,
            };
            let payload = self.read_exact_n(len as usize).await;
            match opcode {
                0x1 => {
                    return Frame::Text(String::from_utf8(payload).expect("utf8 text frame"));
                }
                0x8 => return Frame::Closed,
                0x9 => self.send_frame(&payload, 0xA).await, // ping → pong
                _ => continue,                               // binary/pong/fragment: skip
            }
        }
    }

    async fn send_frame(&mut self, payload: &[u8], opcode: u8) {
        const MASK: [u8; 4] = [0x37, 0x13, 0x91, 0xA5];
        let mut header = vec![0x80 | opcode];
        let len = payload.len();
        if len < 126 {
            header.push(0x80 | len as u8);
        } else if len <= u16::MAX as usize {
            header.push(0x80 | 126);
            header.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            header.push(0x80 | 127);
            header.extend_from_slice(&(len as u64).to_be_bytes());
        }
        header.extend_from_slice(&MASK);
        let masked: Vec<u8> = payload
            .iter()
            .zip(MASK.iter().cycle())
            .map(|(b, m)| b ^ m)
            .collect();
        self.stream
            .write_all(&header)
            .await
            .expect("frame header write");
        self.stream
            .write_all(&masked)
            .await
            .expect("frame body write");
        self.stream.flush().await.expect("flush");
    }

    async fn send_text(&mut self, text: &str) {
        self.send_frame(text.as_bytes(), 0x1).await;
    }
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

async fn connect_ws(base: &str, session_id: &str, user_id: &str) -> WsConn {
    WsConn::connect(
        base,
        &format!("/ws/{session_id}?user_id={user_id}&username={user_id}"),
    )
    .await
}

/// Connect and drain the deterministic connection burst:
/// frame 1 = `initial_state_msg`, frame 2 = own `participant_update` joined.
async fn connect_ws_ready(base: &str, session_id: &str, user_id: &str) -> WsConn {
    let mut ws = connect_ws(base, session_id, user_id).await;
    let initial = next_text(&mut ws).await;
    assert!(
        initial.contains("\"initial_state_msg\""),
        "first frame should be initial_state_msg, got: {initial}"
    );
    let joined = next_text(&mut ws).await;
    assert!(
        joined.contains(&format!("\"user_id\":\"{user_id}\"")),
        "second frame should be own joined update, got: {joined}"
    );
    ws
}

async fn next_text(ws: &mut WsConn) -> String {
    match tokio::time::timeout(Duration::from_secs(5), ws.next_frame()).await {
        Ok(Frame::Text(t)) => t,
        Ok(Frame::Closed) => panic!("ws closed while waiting for a text frame"),
        Err(_) => panic!("timed out waiting for ws frame"),
    }
}

/// Assert NOTHING arrives on the socket within `ms` (deterministic silence
/// check for malformed frames). Fails loudly if any frame does arrive.
async fn expect_ws_silence(ws: &mut WsConn, ms: u64) {
    match tokio::time::timeout(Duration::from_millis(ms), ws.next_frame()).await {
        Err(_) => {} // silence — good
        Ok(Frame::Text(t)) => panic!("unexpected frame while expecting silence: {t}"),
        Ok(Frame::Closed) => panic!("ws closed while expecting silence"),
    }
}

/// A valid legacy `Edit` frame (`{"type":"edit","operation":{...}}`) —
/// the only frame type that mutates server-side CRDT state.
fn edit_frame(user_id: &str, revision: u64, position: u64, content: &str) -> String {
    let op = EditOperation {
        // The handler keys everything off the PATH session; the embedded
        // session_id is ignored by the server.
        session_id: "ignored-by-server".to_string(),
        user_id: user_id.to_string(),
        revision,
        op_type: "insert".to_string(),
        position,
        length: content.chars().count() as u64,
        content: Some(content.to_string()),
        timestamp: "2026-12-15T00:00:00+00:00".to_string(),
    };
    serde_json::to_string(&WsMessage::Edit { operation: op }).unwrap()
}

async fn subscribe_edit(state: &Arc<AppState>, session_id: &str) -> broadcast::Receiver<String> {
    state
        .edit_channels
        .lock()
        .await
        .get(session_id)
        .expect("session edit channel")
        .subscribe()
}

async fn expect_rx_silence(rx: &mut broadcast::Receiver<String>, ms: u64) {
    let got = tokio::time::timeout(Duration::from_millis(ms), rx.recv()).await;
    assert!(got.is_err(), "unexpected broadcast within {ms}ms: {got:?}");
}

async fn doc_text(state: &Arc<AppState>, session_id: &str) -> String {
    let docs = state.documents.lock().await;
    docs.get(session_id).expect("document exists").text()
}

/// Minimal HTTP/1.1 request over loopback (`Connection: close`): returns the
/// status and the body. No client dependency — same stance as the WS client.
async fn http(base: &str, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let addr = base.trim_start_matches("http://");
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    let body = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .await
        .expect("write request");
    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buf))
        .await
        .expect("http response within 5s")
        .expect("read response");
    let resp = String::from_utf8_lossy(&buf).to_string();
    let status = resp
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no status line in: {resp}"));
    let body = resp
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

/// Move a session's persisted `last_activity` into the past by `by` — the
/// deterministic way to make a session "idle" without sleeping out a TTL.
async fn backdate_last_activity(state: &Arc<AppState>, session_id: &str, by: chrono::Duration) {
    let repo = state.sessions.lock().await;
    let mut session = repo.get(session_id).expect("db").expect("session row");
    let last = chrono::DateTime::parse_from_rfc3339(&session.last_activity).expect("rfc3339");
    session.last_activity = (last - by).with_timezone(&Utc).to_rfc3339();
    repo.update(&session).expect("backdate last_activity");
}

/// Poll until the server released `user`'s enrollment (`None` = every
/// enrollment) for the session after a socket drop — the reaper's liveness
/// signal must be settled before a sweep is asserted on.
async fn wait_for_release(state: &Arc<AppState>, session_id: &str, user: Option<&str>) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let gone = {
                let live = state.ws_enrollments.lock().await;
                match (live.get(session_id), user) {
                    (None, _) => true,
                    (Some(per_user), Some(u)) => !per_user.contains_key(u),
                    (Some(_), None) => false,
                }
            };
            if gone {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!("enrollment {session_id}/{user:?} not released within 3s of the drop")
    });
}

/// An Edit frame (`edit_frame`) whose TOTAL byte length is exactly `target`
/// (content padded with 'x') — for asserting the frame cap at the boundary.
fn edit_frame_with_len(target: usize) -> String {
    let mut fill = target.saturating_sub(160);
    for _ in 0..8 {
        let frame = edit_frame("alice", 0, 0, &"x".repeat(fill));
        match frame.len().cmp(&target) {
            std::cmp::Ordering::Equal => return frame,
            std::cmp::Ordering::Less => fill += target - frame.len(),
            std::cmp::Ordering::Greater => fill = fill.saturating_sub(frame.len() - target),
        }
    }
    panic!("could not build a {target}-byte frame");
}

/// The service's `document_op` wire frame for a text insert envelope.
fn doc_op_frame(session_id: &str, user_id: &str, revision: u64, content: &str) -> String {
    use wo_common::{ModelOp, Path};
    let op = ModelOp::Insert {
        at: Path::Text {
            para: 0,
            run: 0,
            char: 0,
        },
        content: content.to_string(),
    };
    let envelope = ModelOpEnvelope::new(session_id.to_string(), user_id.to_string(), revision, op);
    serde_json::to_string(&WsMessage::DocumentOp { envelope }).unwrap()
}

async fn ws_send_doc_op(
    ws: &mut WsConn,
    session_id: &str,
    user: &str,
    revision: u64,
    content: &str,
) {
    ws.send_text(&doc_op_frame(session_id, user, revision, content))
        .await;
}

/// `(user_id, revision, content)` of every envelope in an ops-route body.
fn summarize_ops(body: &str) -> Vec<(String, u64, String)> {
    let v: Vec<serde_json::Value> =
        serde_json::from_str(body).expect("bare Json array of envelopes");
    v.into_iter()
        .map(|e| {
            (
                e["user_id"].as_str().unwrap().to_string(),
                e["revision"].as_u64().unwrap(),
                e["content"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Class 1 — unknown / malformed envelopes
// ---------------------------------------------------------------------------

#[test]
fn malformed_non_json_frame_ignored_and_valid_ops_still_flow() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-malformed").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // Not JSON at all — must be ignored, not panic, not broadcast.
        ws.send_text("this is not json {{{").await;
        // Truncated JSON — parse error too.
        ws.send_text("{\"type\":\"edit\",\"operation\":{").await;
        expect_rx_silence(&mut rx, 150).await;
        expect_ws_silence(&mut ws, 150).await;

        // The dispatch loop is intact — a later VALID op flows.
        ws.send_text(&edit_frame("alice", 0, 0, "still alive"))
            .await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("broadcast loop survived malformed frames")
            .expect("channel open");
        assert!(frame.contains("\"type\":\"edit\""));
        assert!(frame.contains("\"user_id\":\"alice\""));
        assert_eq!(doc_text(&state, &sid).await, "still alive");
    });
}

#[test]
fn unknown_type_json_frame_ignored_and_session_survives() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-unknown-type").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // Valid JSON, but `type` matches no WsMessage variant.
        ws.send_text(r#"{"type":"teleport_user","user_id":"alice"}"#)
            .await;
        ws.send_text(r#"{"type":"nitpick","stuff":[1,2,3]}"#).await;
        expect_rx_silence(&mut rx, 150).await;
        expect_ws_silence(&mut ws, 150).await;

        // Session untouched and still functional.
        ws.send_text(&edit_frame("alice", 0, 0, "after unknown"))
            .await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("valid op still broadcast after unknown-type frames")
            .expect("channel open");
        assert!(frame.contains("after unknown"));
    });
}

#[test]
fn bad_json_missing_required_field_frame_ignored() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-bad-field").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // Envelope shape is right but the inner operation misses required fields
        // (session_id / timestamp / revision) — serde must reject, not apply.
        ws.send_text(
        r#"{"type":"edit","operation":{"user_id":"alice","op_type":"insert","position":0,"length":1}}"#,
    )
    .await;
        // Legacy bare-EditOperation fallback shape with a missing `revision`.
        ws.send_text(
        r#"{"session_id":"x","user_id":"alice","op_type":"insert","position":0,"length":1,"timestamp":"t"}"#,
    )
    .await;
        // Wrong-typed field (revision as string).
        ws.send_text(
        r#"{"type":"edit","operation":{"session_id":"x","user_id":"alice","revision":"NaN","op_type":"insert","position":0,"length":1,"content":"bad","timestamp":"t"}}"#,
    )
    .await;
        expect_rx_silence(&mut rx, 150).await;
        expect_ws_silence(&mut ws, 150).await;
        assert_eq!(
            doc_text(&state, &sid).await,
            "",
            "no partially-parsed op applied"
        );
    });
}

#[test]
fn garbage_empty_payload_frame_no_panic_no_broadcast() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-empty").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // Empty text frame and empty JSON object both fail to parse.
        ws.send_text("").await;
        ws.send_text("{}").await;
        ws.send_text("   ").await;
        expect_rx_silence(&mut rx, 150).await;
        expect_ws_silence(&mut ws, 150).await;

        ws.send_text(&edit_frame("alice", 0, 0, "post-empty")).await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("loop alive after empty frames")
            .expect("channel open");
        assert!(frame.contains("post-empty"));
        assert_eq!(doc_text(&state, &sid).await, "post-empty");
    });
}

// ---------------------------------------------------------------------------
// Class 2 — oversized / flood frames
// ---------------------------------------------------------------------------

#[test]
fn oversize_frame_refused_by_cap_not_applied_not_broadcast_connection_survives() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-huge").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let cap = state.config.max_frame_bytes;
        assert_eq!(cap, 256 * 1024, "default cap is 256 KiB");

        let mut ws = connect_ws_ready(&base, &sid, "alice").await;
        // A second participant: must see nothing of the refused frame.
        let mut bob = connect_ws_ready(&base, &sid, "bob").await;
        let bob_joined = next_text(&mut ws).await; // alice's socket: bob joined (drain)
        assert!(bob_joined.contains("\"user_id\":\"bob\""));

        // The finding's 1 MiB single-frame insert — 4x over the cap.
        let content = "x".repeat(1024 * 1024);
        let huge = edit_frame("alice", 0, 0, &content);
        assert!(huge.len() > cap);
        ws.send_text(&huge).await;

        // The SENDER gets an error frame naming the cap and the measured size…
        let err = next_text(&mut ws).await;
        assert!(
            err.contains("\"error\":\"frame too large\""),
            "error frame: {err}"
        );
        let v: serde_json::Value = serde_json::from_str(&err).unwrap();
        assert!(v["size_bytes"].as_u64().unwrap() > cap as u64, "{err}");
        assert_eq!(v["max_frame_bytes"].as_u64().unwrap(), cap as u64);
        assert_eq!(v["session_id"].as_str().unwrap(), sid);

        // …nothing applied, nothing broadcast, the other participant unaffected.
        expect_rx_silence(&mut rx, 150).await;
        expect_ws_silence(&mut bob, 150).await;
        assert_eq!(
            doc_text(&state, &sid).await,
            "",
            "oversize op NOT applied to the CRDT"
        );

        // Connection and session survive: the same socket's next op applies and
        // reaches both participants.
        ws_send_edit(&mut ws, "alice", 1, 0, "tiny").await;
        let echo = next_text(&mut ws).await;
        let at_bob = next_text(&mut bob).await;
        assert!(echo.contains("\"tiny\"") && at_bob.contains("\"tiny\""));
        assert_eq!(doc_text(&state, &sid).await, "tiny");
    });
}

#[test]
fn frame_size_cap_boundary_exact_cap_applied_one_byte_over_refused() {
    block_on(async {
        let cap = 1024usize;
        let (base, state) = spawn_app_with(ServiceConfig {
            max_frame_bytes: cap,
            ..ServiceConfig::default()
        })
        .await;
        let sid = make_session(&state, "doc-cap-edge").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // Exactly at the cap: parsed, applied and broadcast.
        let at_cap = edit_frame_with_len(cap);
        assert_eq!(at_cap.len(), cap);
        ws.send_text(&at_cap).await;
        let echo = next_text(&mut ws).await;
        assert!(
            echo.contains("\"type\":\"edit\""),
            "at-cap frame is applied: {echo}"
        );
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("at-cap broadcast")
            .expect("channel open");
        assert!(frame.contains("\"type\":\"edit\""));
        let applied_len = doc_text(&state, &sid).await.len();
        assert!(applied_len > 0);

        // One byte over: refused before parsing, nothing changes.
        let over = edit_frame_with_len(cap + 1);
        assert_eq!(over.len(), cap + 1);
        ws.send_text(&over).await;
        let err = next_text(&mut ws).await;
        assert!(err.contains("\"error\":\"frame too large\""), "{err}");
        expect_rx_silence(&mut rx, 150).await;
        assert_eq!(
            doc_text(&state, &sid).await.len(),
            applied_len,
            "over-cap op NOT applied"
        );
    });
}

#[test]
fn flood_rapid_burst_200_frames_all_applied_and_broadcast_in_order() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-flood").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // 200 frames fired back-to-back from one task (no pacing).
        for i in 0..200u64 {
            ws.send_text(&edit_frame("alice", i, i, "a")).await;
        }

        // Every frame is applied (CRDT text = 200 chars) and broadcast, in order.
        let mut revisions = Vec::new();
        for _ in 0..200 {
            let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .expect("flood frame within timeout")
                .expect("channel open");
            let v: serde_json::Value = serde_json::from_str(&frame).unwrap();
            revisions.push(v["operation"]["revision"].as_u64().unwrap());
        }
        let mut sorted = revisions.clone();
        sorted.sort_unstable();
        assert_eq!(revisions, sorted, "broadcast preserves frame order");
        assert_eq!(doc_text(&state, &sid).await, "a".repeat(200));

        // No poisoning: the loop still accepts new frames after the burst.
        ws.send_text(&edit_frame("alice", 999, 200, "z")).await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("post-flood frame flows")
            .expect("channel open");
        assert!(frame.contains("\"z\""));
    });
}

// ---------------------------------------------------------------------------
// Class 3 — identity spoofing / self-echo
// ---------------------------------------------------------------------------

#[test]
fn self_echo_service_rebroadcasts_sender_frame_with_user_id() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-echo").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        ws.send_text(&edit_frame("alice", 0, 0, "from alice")).await;

        // The sender's own socket receives its own frame back (self-echo IS on
        // the wire) — this is what client-side filtering must handle.
        let echoed = next_text(&mut ws).await;
        assert!(echoed.contains("\"user_id\":\"alice\""));
        assert!(echoed.contains("from alice"));

        // Same for any other subscriber: the frame ALWAYS carries the originator
        // user_id, so a client filter keyed on user_id can provably drop
        // self-echo.
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("broadcast seen")
            .expect("channel open");
        assert!(frame.contains("\"user_id\":\"alice\""));
    });
}

#[test]
fn same_user_id_two_sockets_get_distinct_conn_ids_per_connection_echo_filter() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-twin").await;

        // Two connections claim the SAME user_id — allowed: user_id is the
        // roster identity (both are enrolled idempotently), not a connection id.
        let mut a = connect_ws_ready(&base, &sid, "twin").await;
        let mut b = connect_ws_ready(&base, &sid, "twin").await;
        // A receives B's presence joined (drain it).
        let b_join = next_text(&mut a).await;
        assert!(b_join.contains("\"user_id\":\"twin\""));

        // B edits — A and B each receive the op.
        ws_send_edit(&mut b, "twin", 0, 0, "from b").await;
        let at_a = next_text(&mut a).await;
        let at_b = next_text(&mut b).await;
        assert!(at_a.contains("\"user_id\":\"twin\"") && at_a.contains("from b"));
        assert!(at_b.contains("\"user_id\":\"twin\"") && at_b.contains("from b"));

        // FIXED(spoof-same-user-id): the two copies are NO LONGER
        // byte-identical — every outbound frame carries the server-issued
        // `conn_id` of the RECEIVING connection, so a client filtering self-echo
        // per connection keeps its twin's legit ops instead of swallowing them.
        let id_a = conn_of(&at_a);
        let id_b = conn_of(&at_b);
        assert!(
            !id_a.is_empty() && !id_b.is_empty(),
            "conn_id stamped: {at_a}"
        );
        assert_ne!(id_a, id_b, "frames distinguish the two connections");

        // A edits back — the echo on A's own socket carries A's conn_id, the
        // copy on B's socket carries B's: per-connection self-echo filtering is
        // exact (drop frames whose conn_id == mine, keep everything else).
        ws_send_edit(&mut a, "twin", 1, 6, " from a").await;
        let echo_at_a = next_text(&mut a).await;
        let at_b2 = next_text(&mut b).await;
        assert_eq!(conn_of(&echo_at_a), id_a, "own echo carries own conn_id");
        assert_eq!(conn_of(&at_b2), id_b, "twin's copy carries twin conn_id");
        assert!(at_b2.contains(" from a"));
        assert!(at_a.contains("from b"), "user_id stays the roster identity");
    });
}

/// The server-issued per-connection id of an outbound frame ("" if absent).
fn conn_of(frame: &str) -> String {
    serde_json::from_str::<serde_json::Value>(frame)
        .ok()
        .and_then(|v| v.get("conn_id").and_then(|c| c.as_str().map(String::from)))
        .unwrap_or_default()
}

async fn ws_send_edit(ws: &mut WsConn, user: &str, rev: u64, pos: u64, content: &str) {
    ws.send_text(&edit_frame(user, rev, pos, content)).await;
}

#[test]
fn wrong_user_op_from_unenrolled_author_is_refused_not_applied_not_broadcast() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-wrong-user").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        let mut ws = connect_ws_ready(&base, &sid, "alice").await;

        // "mallory" never connected/joined; alice forwards a frame CLAIMING
        // mallory's authorship. FIXED(spoof-unjoined-author): the op is
        // refused — an error frame naming the reason goes to the SENDER, the op
        // is NOT applied and NOT broadcast.
        ws.send_text(&edit_frame("mallory", 0, 0, "intruder text"))
            .await;

        let err = next_text(&mut ws).await;
        assert!(
            err.contains("unenrolled"),
            "error frame names the reason: {err}"
        );
        assert!(
            err.contains("mallory"),
            "error frame names the author: {err}"
        );
        expect_rx_silence(&mut rx, 150).await;
        assert_eq!(
            doc_text(&state, &sid).await,
            "",
            "op NOT applied under the spoofed identity"
        );

        // The legacy bare-EditOperation fallback gets the same gate.
        let legacy = EditOperation {
            session_id: "ignored-by-server".to_string(),
            user_id: "mallory".to_string(),
            revision: 1,
            op_type: "insert".to_string(),
            position: 0,
            length: 5,
            content: Some("again".to_string()),
            timestamp: "2026-12-15T00:00:00+00:00".to_string(),
        };
        ws.send_text(&serde_json::to_string(&legacy).unwrap()).await;
        let err = next_text(&mut ws).await;
        assert!(
            err.contains("unenrolled") && err.contains("mallory"),
            "{err}"
        );
        expect_rx_silence(&mut rx, 150).await;
        assert_eq!(
            doc_text(&state, &sid).await,
            "",
            "legacy fallback refused too"
        );

        // Enrolled authors are unaffected: alice's own op still applies and
        // broadcasts, and the session is healthy.
        ws.send_text(&edit_frame("alice", 0, 0, "alice text")).await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("enrolled author op broadcast")
            .expect("channel open");
        assert!(frame.contains("\"user_id\":\"alice\""));
        assert!(frame.contains("alice text"));
        assert_eq!(doc_text(&state, &sid).await, "alice text");
    });
}

// ---------------------------------------------------------------------------
// Class 4 — session lifecycle / GC / disconnect
// ---------------------------------------------------------------------------

#[test]
fn disconnect_drop_socket_without_leave_frame_session_survives_fresh_join_catches_up() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-drop").await;

        let mut pres_rx = state
            .presence_channels
            .lock()
            .await
            .get(&sid)
            .expect("presence channel")
            .subscribe();

        let mut alice = connect_ws_ready(&base, &sid, "alice").await;
        ws_send_edit(&mut alice, "alice", 0, 0, "hello ").await;
        let e1 = next_text(&mut alice).await; // drain own echo ⇒ server applied op 1
        ws_send_edit(&mut alice, "alice", 1, 6, "world").await;
        let e2 = next_text(&mut alice).await; // drain own echo ⇒ server applied op 2
        assert!(e1.contains("hello ") && e2.contains("world"));
        assert_eq!(doc_text(&state, &sid).await, "hello world");

        // Hard drop: no Close frame, just drop the socket (TCP FIN).
        drop(alice);

        // The disconnect signal is the presence `Left` broadcast; the WS path
        // also releases the roster entry (X-COA-TRUST) and the idle reaper
        // (X-COA-HYGIENE, see `stale_session_without_live_connections_is_reaped_by_idle_sweep`)
        // only removes the session once its TTL passes with no socket — so a
        // reconnect inside the window finds everything. Wire shape note:
        // ParticipantUpdate serializes its event field as `type`
        // (`{"type":"participant_update","update":{"type":"left",...}}`).
        let left = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let msg = pres_rx.recv().await.expect("presence channel alive");
                if msg.contains("\"type\":\"left\"") {
                    break msg;
                }
            }
        })
        .await
        .expect("Left presence broadcast within 3s of the drop");
        assert!(
            left.contains("\"user_id\":\"alice\""),
            "Left names the dropped participant: {left}"
        );

        // Session survives; a fresh joiner's edit flows immediately...
        let mut bob = connect_ws_ready(&base, &sid, "bob").await;
        let mut rx = subscribe_edit(&state, &sid).await;
        ws_send_edit(&mut bob, "bob", 0, 11, "!").await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("fresh joiner op flows after old client dropped")
            .expect("channel open");
        assert!(frame.contains("\"user_id\":\"bob\""));
        assert_eq!(doc_text(&state, &sid).await, "hello world!");

        // ...and a third client's initial_state (catch-up payload) carries the
        // CRDT history produced BEFORE alice's drop: decode it exactly.
        let mut carol = connect_ws(&base, &sid, "carol").await;
        let raw = next_text(&mut carol).await;
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let bytes = v["state"]["crdt_bytes"]
            .as_array()
            .expect("crdt_bytes present")
            .iter()
            .map(|b| b.as_u64().unwrap() as u8)
            .collect::<Vec<u8>>();
        assert!(!bytes.is_empty(), "crdt history present for late joiner");
        let mut crdt = diamond_types::list::ListCRDT::new();
        crdt.oplog.decode_and_add(&bytes).expect("decode oplog");
        let version = crdt.oplog.local_version_ref().to_vec();
        crdt.branch.merge(&crdt.oplog, &version);
        assert_eq!(
            crdt.branch.content().to_string(),
            "hello world!",
            "late joiner catches up on everything, including pre-drop ops"
        );
    });
}

#[test]
fn stale_session_without_live_connections_is_reaped_by_idle_sweep() {
    block_on(async {
        let config = ServiceConfig {
            session_idle_ttl: Duration::from_secs(60),
            ..ServiceConfig::default()
        };
        let (base, state) = spawn_app_with(config).await;
        let sid = make_session(&state, "doc-gc").await;
        {
            let mut ws = connect_ws_ready(&base, &sid, "ghost").await;
            ws_send_edit(&mut ws, "ghost", 0, 0, "left behind").await;
        } // ghost disconnects (socket dropped)
        wait_for_release(&state, &sid, None).await;

        // 48h idle on paper against a 60s TTL — no sleeping.
        backdate_last_activity(&state, &sid, chrono::Duration::hours(48)).await;
        // A fresh session nobody connected to yet is NOT a candidate.
        let fresh = make_session(&state, "doc-fresh").await;

        let reaped = sweep_idle_sessions(&state).await;
        assert_eq!(reaped, 1, "exactly the stale session is reaped");

        // Row, CRDT, every channel, the cursor tracker and the op-log are gone.
        assert!(
            state.sessions.lock().await.get(&sid).expect("db").is_none(),
            "SQLite row deleted"
        );
        assert!(
            state.edit_channels.lock().await.get(&sid).is_none(),
            "edit channel freed"
        );
        assert!(state.presence_channels.lock().await.get(&sid).is_none());
        assert!(
            state.documents.lock().await.get(&sid).is_none(),
            "CRDT freed"
        );
        assert!(state.presentation_state.lock().await.get(&sid).is_none());
        assert!(state.presentation_channels.lock().await.get(&sid).is_none());
        assert!(state.spreadsheet_channels.lock().await.get(&sid).is_none());
        assert!(
            state
                .pdf_annotation_channels
                .lock()
                .await
                .get(&sid)
                .is_none()
        );
        assert!(
            state
                .visio_diagram_channels
                .lock()
                .await
                .get(&sid)
                .is_none()
        );
        assert!(state.document_op_channels.lock().await.get(&sid).is_none());
        assert!(state.document_op_logs.lock().await.get(&sid).is_none());
        assert!(state.cursor_trackers.lock().await.get(&sid).is_none());
        assert!(state.cursor_channels.lock().await.get(&sid).is_none());
        assert!(!state.ws_enrollments.lock().await.contains_key(&sid));

        // The fresh session is untouched (row, channel, CRDT).
        assert!(
            state
                .sessions
                .lock()
                .await
                .get(&fresh)
                .expect("db")
                .is_some()
        );
        assert!(state.edit_channels.lock().await.contains_key(&fresh));
        assert!(state.documents.lock().await.contains_key(&fresh));

        // Idempotent: nothing left to reap.
        assert_eq!(sweep_idle_sessions(&state).await, 0);

        // A late join fails cleanly, exactly like an unknown session: GET 404,
        // POST /join 404, WS upgrade → "not found" error frame, ops route 404.
        let (status, body) = http(&base, "GET", &format!("/sessions/{sid}"), None).await;
        assert_eq!(status, 404);
        assert!(body.contains("not found"), "{body}");
        let (status, body) = http(
            &base,
            "POST",
            &format!("/sessions/{sid}/join"),
            Some(r#"{"user_id":"late","username":"late"}"#),
        )
        .await;
        assert_eq!(status, 404);
        assert!(body.contains("not found"), "{body}");
        let mut late = connect_ws(&base, &sid, "late").await;
        let err = next_text(&mut late).await;
        assert!(
            err.contains("not found"),
            "ws late join to a reaped session: {err}"
        );
        let (status, _) = http(&base, "GET", &format!("/sessions/{sid}/ops?since=0"), None).await;
        assert_eq!(status, 404);

        // The document's next editor gets a FRESH session (list → no match → create).
        let (status, body) = http(&base, "GET", "/sessions", None).await;
        assert_eq!(status, 200);
        assert!(!body.contains(&sid), "reaped session is not listed: {body}");
        let (status, body) = http(
            &base,
            "POST",
            "/sessions",
            Some(r#"{"document_id":"doc-gc"}"#),
        )
        .await;
        assert_eq!(status, 200);
        assert!(body.contains("session_id"), "{body}");
    });
}

#[test]
fn idle_sweep_never_reaps_a_session_with_live_connections() {
    block_on(async {
        let config = ServiceConfig {
            session_idle_ttl: Duration::from_secs(60),
            ..ServiceConfig::default()
        };
        let (base, state) = spawn_app_with(config).await;
        let sid = make_session(&state, "doc-gc-live").await;

        let mut alice = connect_ws_ready(&base, &sid, "alice").await;
        // A twin connects and drops: the session still has alice's open socket.
        {
            let _bob = connect_ws_ready(&base, &sid, "bob").await;
            let bob_joined = next_text(&mut alice).await; // drain bob's presence
            assert!(bob_joined.contains("\"user_id\":\"bob\""));
        }
        wait_for_release(&state, &sid, Some("bob")).await;

        // Far past the TTL on paper — still live, so kept whole.
        backdate_last_activity(&state, &sid, chrono::Duration::hours(48)).await;
        assert_eq!(
            sweep_idle_sessions(&state).await,
            0,
            "a session with an open socket is never reaped"
        );
        assert!(state.sessions.lock().await.get(&sid).expect("db").is_some());
        assert!(state.edit_channels.lock().await.contains_key(&sid));
        assert!(state.documents.lock().await.contains_key(&sid));

        // And the live socket keeps working.
        let mut rx = subscribe_edit(&state, &sid).await;
        ws_send_edit(&mut alice, "alice", 0, 0, "still live").await;
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("live op flows")
            .expect("channel open");
        assert!(frame.contains("still live"));
        assert_eq!(doc_text(&state, &sid).await, "still live");

        // Only once the LAST socket is gone does the (re-backdated) session go:
        // the release touches `last_activity`, so the idle clock restarts at the
        // last disconnect.
        drop(alice);
        wait_for_release(&state, &sid, None).await;
        backdate_last_activity(&state, &sid, chrono::Duration::hours(48)).await;
        assert_eq!(sweep_idle_sessions(&state).await, 1);
        assert!(state.sessions.lock().await.get(&sid).expect("db").is_none());
    });
}

#[test]
fn double_join_same_user_id_duplicates_roster_entry() {
    block_on(async {
        let state = test_state();
        let sid = make_session(&state, "doc-double-join").await;

        // Same user joins twice via POST /sessions/{id}/join (e.g. two tabs).
        let j1 = handler_ok(
            join_session(
                State(state.clone()),
                Path(sid.clone()),
                Json(JoinSessionRequest {
                    user_id: "dupe".to_string(),
                    username: "tab one".to_string(),
                }),
            )
            .await,
            "first join",
        );
        let j2 = handler_ok(
            join_session(
                State(state.clone()),
                Path(sid.clone()),
                Json(JoinSessionRequest {
                    user_id: "dupe".to_string(),
                    username: "tab two".to_string(),
                }),
            )
            .await,
            "second join",
        );

        // FINDING(double-join-no-dedupe): the roster records the same user_id
        // twice (different colors), and initial_state participant lists inherit
        // the duplicates. No dedupe, no single-session enforcement.
        assert_eq!(j1.participants.len(), 1);
        assert_eq!(j2.participants.len(), 2);
        assert_eq!(j2.participants[0].user_id, "dupe");
        assert_eq!(j2.participants[1].user_id, "dupe");
        assert_ne!(j2.participants[0].color, j2.participants[1].color);

        let repo = state.sessions.lock().await;
        let persisted = repo.get(&sid).expect("db").expect("session");
        assert_eq!(persisted.participants.len(), 2);
    });
}

#[test]
fn join_after_last_participant_left_session_survives_and_rejoins() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-rejoin").await;

        // Roster-side join (POST), then a WS participant that drops.
        let _ = handler_ok(
            join_session(
                State(state.clone()),
                Path(sid.clone()),
                Json(JoinSessionRequest {
                    user_id: "alice".to_string(),
                    username: "alice".to_string(),
                }),
            )
            .await,
            "alice join",
        );
        let ws = connect_ws_ready(&base, &sid, "alice").await;
        drop(ws);
        tokio::time::sleep(Duration::from_millis(300)).await;

        // The WS drop acted as alice's leave: her roster entry is removed again
        // (WS-enroll lifecycle, X-COA-TRUST) — the roster is empty...
        let repo = state.sessions.lock().await;
        let sess = repo.get(&sid).expect("db").expect("session");
        assert!(
            sess.participants.is_empty(),
            "last WS disconnect cleaned the roster: {:?}",
            sess.participants
        );
        drop(repo);

        // ...while the SESSION row survives indefinitely, and a fresh join
        // against the SAME session succeeds.
        let rejoin = handler_ok(
            join_session(
                State(state.clone()),
                Path(sid.clone()),
                Json(JoinSessionRequest {
                    user_id: "bob".to_string(),
                    username: "bob".to_string(),
                }),
            )
            .await,
            "rejoin after all left",
        );
        assert_eq!(rejoin.participants.len(), 1);
        assert_eq!(rejoin.participants[0].user_id, "bob");
    });
}

#[test]
fn ws_connect_persists_roster_entry_and_last_disconnect_cleans_up() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-ws-roster").await;

        let mut ws = connect_ws_ready(&base, &sid, "alice").await;
        // Alice is live on the socket and gets presence broadcasts...
        ws_send_edit(&mut ws, "alice", 0, 0, "here").await;
        let echo = next_text(&mut ws).await; // drain own echo ⇒ server applied the op
        assert!(echo.contains("\"here\""));
        assert_eq!(doc_text(&state, &sid).await, "here");

        // FIXED(ws-join-not-persisted): the WS upgrade enrolled alice — the
        // PERSISTED roster names her, so HTTP-side observers (GET /sessions/{id})
        // see a populated roster for the live session, exactly like POST /join
        // persists its joins.
        {
            let repo = state.sessions.lock().await;
            let sess = repo.get(&sid).expect("db").expect("session");
            assert_eq!(
                sess.participants.len(),
                1,
                "roster persisted (nonempty) after WS connect: {:?}",
                sess.participants
            );
            assert_eq!(sess.participants[0].user_id, "alice");
            assert_eq!(sess.participants[0].username, "alice");
        }

        // ...and the LAST disconnect for the user removes the entry again
        // (drop acts as the leave; the session row itself survives).
        drop(ws);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let repo = state.sessions.lock().await;
        let sess = repo.get(&sid).expect("db").expect("session");
        assert!(
            sess.participants.is_empty(),
            "roster cleaned up after the last disconnect: {:?}",
            sess.participants
        );
    });
}

// ---------------------------------------------------------------------------
// Class 5 — catch-up `since` edges (ops side)
// ---------------------------------------------------------------------------

/// Mixed-user op-log: alice rev 0/1/2, bob rev 0/1 — 5 envelopes total.
fn since_fixture() -> coauthoring_service::document::Document {
    use coauthoring_service::document::Document;
    use wo_common::{ModelOp, Path};

    let mut doc = Document::new();
    let op = |content: &str| ModelOp::Insert {
        at: Path::Text {
            para: 0,
            run: 0,
            char: 0,
        },
        content: content.to_string(),
    };
    doc.apply_model_op(op("a0"), "alice", "s-since");
    doc.apply_model_op(op("a1"), "alice", "s-since");
    doc.apply_model_op(op("b0"), "bob", "s-since");
    doc.apply_model_op(op("a2"), "alice", "s-since");
    doc.apply_model_op(op("b1"), "bob", "s-since");
    doc
}

#[test]
fn since_zero_excludes_every_users_revision_zero_ops_finding() {
    let doc = since_fixture();
    // MEASURED SEMANTICS: `ops_since(rev)` keeps ops with `revision > rev`
    // and revisions are PER-USER (alice 0/1/2, bob 0/1). So since=0 does NOT
    // replay the whole log — it silently drops alice@0 and bob@0.
    // FINDING(since-zero-skips-rev-0): a catch-up endpoint built directly on
    // `ops_since(0)` would produce a corrupt replay for any user whose first
    // op is revision 0 (i.e. every fresh user). The correct full-catch-up
    // path is `ReplayRequest::from_revision(0)` (empty user_revisions map ⇒
    // every op is "missing"), asserted below for contrast.
    let since0 = doc.ops_since(0);
    let got: Vec<(String, u64)> = since0
        .iter()
        .map(|e| (e.user_id.clone(), e.revision))
        .collect();
    assert_eq!(
        got,
        vec![
            ("alice".to_string(), 1),
            ("alice".to_string(), 2),
            ("bob".to_string(), 1)
        ],
        "since=0 strictly excludes revision 0 ops of ALL users"
    );
    for e in &since0 {
        assert_eq!(
            e.version,
            coauthoring_service::model_op::WIRE_SCHEMA_VERSION,
            "every envelope carries the wire version"
        );
        assert_eq!(e.session_id, "s-since");
        assert!(!e.timestamp.is_empty());
    }

    // Contrast: the replay manager's from_revision(0) path returns ALL ops.
    let mut rm = coauthoring_service::replay::ReplayManager::new("s-since".to_string());
    let resp = rm
        .replay(
            &coauthoring_service::replay::ReplayRequest::from_revision(0),
            &doc,
            "late-joiner",
        )
        .expect("full replay");
    assert_eq!(resp.ops.len(), 5, "full catch-up includes revision-0 ops");
    assert_eq!(resp.total_ops, 5);
    assert_eq!(resp.replayed_ops, 5);
}

#[test]
fn since_between_persisted_revs_returns_exact_strict_suffix() {
    let doc = since_fixture();
    // Everything strictly above alice rev 1 (`>` semantics: a client passing
    // since=r already HAS r). Persisted revisions are alice 0/1/2, bob 0/1,
    // so since=1 yields exactly ONE op — alice@2 (bob@1 is excluded: 1 > 1
    // is false).
    let tail = doc.ops_since(1);
    assert_eq!(tail.len(), 1, "rev == since is excluded");
    assert_eq!(tail[0].user_id, "alice");
    assert_eq!(tail[0].revision, 2);
    assert!(matches!(&tail[0].op,
        wo_common::ModelOp::Insert { content, .. } if content == "a2"));

    // Serialized response shape: the log's own JSON writer round-trips.
    let json = doc.serialize_ops().expect("serialize");
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.len(), 5);
    assert_eq!(parsed[3]["revision"], 2u64);
    assert_eq!(parsed[3]["user_id"], "alice");
}

#[test]
fn since_current_head_returns_empty_exact() {
    let doc = since_fixture();
    // Global head = max persisted revision (alice's third op, rev 2 —
    // revisions are per-user, so the head is the max over users' maxima).
    let head = doc.ops().iter().map(|e| e.revision).max().unwrap();
    assert_eq!(head, 2);
    assert!(
        doc.ops_since(head).is_empty(),
        "since=current returns nothing to replay"
    );
    assert_eq!(doc.op_count(), 5, "log itself untouched");
}

#[test]
fn since_future_rev_above_head_returns_empty() {
    let doc = since_fixture();
    let ahead = doc.ops_since(999);
    assert!(
        ahead.is_empty(),
        "since > head yields an empty catch-up response"
    );
    // And the response is a plain empty Vec — serializes as `[]`.
    assert_eq!(serde_json::to_string(&ahead).unwrap(), "[]");
}

#[test]
fn ops_http_route_returns_strict_suffix_of_document_op_log() {
    block_on(async {
        let (base, state) = spawn_app().await;
        let sid = make_session(&state, "doc-since-http").await;
        let mut alice = connect_ws_ready(&base, &sid, "alice").await;
        let _bob = connect_ws_ready(&base, &sid, "bob").await;
        let bob_joined = next_text(&mut alice).await; // drain bob's presence
        assert!(bob_joined.contains("\"user_id\":\"bob\""));

        // The log in arrival order — alice@1, alice@2, bob@1 — through the real
        // WS dispatch (the sender's own echo is the "server applied it" sync point).
        ws_send_doc_op(&mut alice, &sid, "alice", 1, "a1").await;
        assert!(next_text(&mut alice).await.contains("\"document_op\""));
        ws_send_doc_op(&mut alice, &sid, "alice", 2, "a2").await;
        assert!(next_text(&mut alice).await.contains("\"a2\""));
        // A repeated (user_id, revision) is still broadcast…
        ws_send_doc_op(&mut alice, &sid, "alice", 2, "a2-dup").await;
        assert!(next_text(&mut alice).await.contains("a2-dup"));
        ws_send_doc_op(&mut alice, &sid, "bob", 1, "b1").await;
        assert!(next_text(&mut alice).await.contains("\"b1\""));

        // since=0 → the WHOLE log (3 ops: the duplicate was not logged twice),
        // arrival order preserved.
        let (status, body) =
            http(&base, "GET", &format!("/sessions/{sid}/ops?since=0"), None).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            summarize_ops(&body),
            vec![
                ("alice".to_string(), 1, "a1".to_string()),
                ("alice".to_string(), 2, "a2".to_string()),
                ("bob".to_string(), 1, "b1".to_string()),
            ],
            "since=0 returns the whole log in arrival order"
        );

        // Wire shape: the flattened envelope — exactly the `document_op` payload
        // the broadcasts carry (the shell's ModelOpEnvelope mirrors it field for
        // field; the service's own type round-trips it).
        let v: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
        assert_eq!(v[0]["version"], 1u64);
        assert_eq!(v[0]["session_id"], sid.as_str());
        assert_eq!(v[0]["op"], "insert");
        assert!(v[0]["at"].is_object());
        assert!(!v[0]["timestamp"].as_str().unwrap().is_empty());
        let parsed: Vec<ModelOpEnvelope> = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed.len(), 3);

        // since=1 → the strict suffix `revision > 1`: alice@2 only (bob@1 excluded).
        let (status, body) =
            http(&base, "GET", &format!("/sessions/{sid}/ops?since=1"), None).await;
        assert_eq!(status, 200);
        assert_eq!(
            summarize_ops(&body),
            vec![("alice".to_string(), 2, "a2".to_string())]
        );

        // since = current head → `[]`; since > head → `[]`.
        let (status, body) =
            http(&base, "GET", &format!("/sessions/{sid}/ops?since=2"), None).await;
        assert_eq!((status, body.as_str()), (200, "[]"));
        let (status, body) = http(
            &base,
            "GET",
            &format!("/sessions/{sid}/ops?since=999"),
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (200, "[]"));

        // Contract errors: missing / malformed `since` → 400 Json; unknown
        // session → the same 404 body as get_session.
        let (status, body) = http(&base, "GET", &format!("/sessions/{sid}/ops"), None).await;
        assert_eq!(status, 400);
        assert!(body.contains("since is required"), "{body}");
        let (status, body) = http(
            &base,
            "GET",
            &format!("/sessions/{sid}/ops?since=abc"),
            None,
        )
        .await;
        assert_eq!(status, 400);
        assert!(body.contains("revision number"), "{body}");
        let (status, body) = http(&base, "GET", "/sessions/nope/ops?since=0", None).await;
        assert_eq!(status, 404);
        assert!(body.contains("not found"), "{body}");
    });
}

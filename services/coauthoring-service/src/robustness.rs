//! Robustness / protocol-hardening suite (X-COA-SERVER).
//!
//! Tests the classes the happy-path suite (document.rs, model_op.rs,
//! cursor.rs, replay.rs, main.rs, integration.rs) does NOT cover:
//!
//! 1. unknown/malformed envelopes — frames that are not valid JSON, valid
//!    JSON of an unknown `type`, valid envelopes with a missing/bad field,
//!    and empty payloads. The service must not panic and must not poison
//!    the broadcast loop: later valid ops still flow.
//! 2. oversized/flood frames — a 1 MiB envelope and a 200-frame rapid burst.
//! 3. identity spoofing / self-echo — FIXED (X-COA-TRUST): ops claimed by a
//!    never-enrolled author are refused (error frame to the sender, nothing
//!    applied/broadcast), duplicate `user_id` sockets get distinct
//!    server-issued `conn_id`s on every outbound frame (per-connection
//!    self-echo filtering), and the self-echo content (user_id still on the
//!    wire) is pinned for client-side filters.
//! 4. session lifecycle/GC/disconnect — WS connects now persist the roster
//!    entry and the last disconnect removes it (drop = leave); a socket that
//!    drops without a leave frame, double join with the same `user_id` via
//!    POST /join, join after the last participant left, and the (documented)
//!    absence of any session GC.
//! 5. catch-up `since` edges — `Document::ops_since(rev)` at since=0, since
//!    = current head, since > head, and since between persisted revisions,
//!    each asserted with the exact returned envelope shape (measured
//!    semantics: strictly `revision > rev`, revisions PER-USER — since=0
//!    skips every user's revision-0 op, documented as a finding). The HTTP surface
//!    (`GET /sessions/{id}/ops?since=`) does NOT exist — see
//!    `since_ops_http_route_absent_404_documented`.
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

/// Fresh in-memory AppState: SQLite `:memory:` repo + empty channel maps,
/// exactly what `main()` builds for a file DB.
fn test_state() -> Arc<AppState> {
    let repo = SessionRepository::new_in_memory().expect("in-memory db");
    Arc::new(AppState {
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
    })
}

/// Bind the real router on an ephemeral loopback port. Returns the HTTP base
/// URL and the shared state (for direct channel/repo inspection).
async fn spawn_app() -> (String, Arc<AppState>) {
    let state = test_state();
    let app = app(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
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
        let mut stream = tokio::net::TcpStream::connect(&addr).await.expect("tcp connect");
        let key = base64::engine::general_purpose::STANDARD.encode([7u8; 16]);
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.expect("handshake write");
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
                126 => u16::from_be_bytes(
                    self.read_exact_n(2).await.try_into().expect("2 bytes"),
                ) as u64,
                127 => u64::from_be_bytes(
                    self.read_exact_n(8).await.try_into().expect("8 bytes"),
                ),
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
        self.stream.write_all(&header).await.expect("frame header write");
        self.stream.write_all(&masked).await.expect("frame body write");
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
    WsConn::connect(base, &format!("/ws/{session_id}?user_id={user_id}&username={user_id}"))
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
    ws.send_text(&edit_frame("alice", 0, 0, "still alive")).await;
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
    ws.send_text(r#"{"type":"teleport_user","user_id":"alice"}"#).await;
    ws.send_text(r#"{"type":"nitpick","stuff":[1,2,3]}"#).await;
    expect_rx_silence(&mut rx, 150).await;
    expect_ws_silence(&mut ws, 150).await;

    // Session untouched and still functional.
    ws.send_text(&edit_frame("alice", 0, 0, "after unknown")).await;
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
    assert_eq!(doc_text(&state, &sid).await, "", "no partially-parsed op applied");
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
fn oversize_huge_insert_frame_applied_without_any_size_limit() {
    block_on(async {
    let (base, state) = spawn_app().await;
    let sid = make_session(&state, "doc-huge").await;
    let mut rx = subscribe_edit(&state, &sid).await;
    let mut ws = connect_ws_ready(&base, &sid, "alice").await;

    // 1 MiB single-frame insert. FINDING(oversize-no-limit): the service has
    // NO size guard on inbound WS frames — the whole payload is applied to
    // the CRDT and rebroadcast verbatim to every subscriber. This test pins
    // that measured behavior instead of inventing a limit.
    let content = "x".repeat(1024 * 1024);
    ws.send_text(&edit_frame("alice", 0, 0, &content)).await;

    let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("huge frame broadcast")
        .expect("channel open");
    assert!(frame.len() > 1024 * 1024, "broadcast carries the full payload");
    assert_eq!(doc_text(&state, &sid).await.len(), 1024 * 1024);

    // Channel still healthy afterwards.
    ws.send_text(&edit_frame("alice", 1, 0, "tiny")).await;
    let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("channel usable after huge frame")
        .expect("channel open");
    assert!(frame.contains("\"tiny\""));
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
    assert!(!id_a.is_empty() && !id_b.is_empty(), "conn_id stamped: {at_a}");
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
    ws.send_text(&edit_frame("mallory", 0, 0, "intruder text")).await;

    let err = next_text(&mut ws).await;
    assert!(err.contains("unenrolled"), "error frame names the reason: {err}");
    assert!(err.contains("mallory"), "error frame names the author: {err}");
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
    assert!(err.contains("unenrolled") && err.contains("mallory"), "{err}");
    expect_rx_silence(&mut rx, 150).await;
    assert_eq!(doc_text(&state, &sid).await, "", "legacy fallback refused too");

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

    // The ONLY disconnect signal is the presence `Left` broadcast.
    // FINDING(disconnect-no-gc): no roster cleanup runs on drop — the
    // participant set in SQLite is never touched by the WS path at all, and
    // the ephemeral channels/session keep living. Wire shape note:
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
fn stale_session_has_no_gc_and_lives_forever_documented() {
    block_on(async {
    let (base, state) = spawn_app().await;
    let sid = make_session(&state, "doc-gc").await;
    {
        let mut ws = connect_ws_ready(&base, &sid, "ghost").await;
        ws_send_edit(&mut ws, "ghost", 0, 0, "left behind").await;
    } // ghost disconnects (socket dropped)

    // Wait past any conceivable cleanup tick (there is none in the code).
    tokio::time::sleep(Duration::from_millis(250)).await;

    // FINDING(no-gc): the session, its CRDT document, every broadcast
    // channel and the SQLite row all persist with no TTL/expiry mechanism —
    // `main()` allocates nothing that ever removes them.
    let repo = state.sessions.lock().await;
    let sess = repo.get(&sid).expect("db read").expect("session still persisted");
    assert_eq!(sess.session_id, sid);
    drop(repo);
    assert_eq!(doc_text(&state, &sid).await, "left behind");
    let channels = state.edit_channels.lock().await;
    assert!(channels.contains_key(&sid), "edit channel still allocated");
    let docs = state.documents.lock().await;
    assert!(docs.contains_key(&sid), "CRDT still allocated");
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
    let got: Vec<(String, u64)> = since0.iter().map(|e| (e.user_id.clone(), e.revision)).collect();
    assert_eq!(
        got,
        vec![("alice".to_string(), 1), ("alice".to_string(), 2), ("bob".to_string(), 1)],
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
    assert!(doc.ops_since(head).is_empty(), "since=current returns nothing to replay");
    assert_eq!(doc.op_count(), 5, "log itself untouched");
}

#[test]
fn since_future_rev_above_head_returns_empty() {
    let doc = since_fixture();
    let ahead = doc.ops_since(999);
    assert!(ahead.is_empty(), "since > head yields an empty catch-up response");
    // And the response is a plain empty Vec — serializes as `[]`.
    assert_eq!(serde_json::to_string(&ahead).unwrap(), "[]");
}

#[test]
fn since_ops_http_route_absent_404_documented() {
    block_on(async {
    let (base, state) = spawn_app().await;
    let sid = make_session(&state, "doc-since-http").await;

    // FINDING(ops-http-route-missing): the acceptance brief describes
    // `GET /sessions/{id}/ops?since=` as existing in main.rs — it does NOT.
    // The router exposes /health, /metrics, /sessions, /sessions/{id},
    // /sessions/{id}/join and /ws/{session_id} only, so the catch-up surface
    // is the in-process `Document::ops_since` (tests above), not HTTP.
    let mut stream = tokio::net::TcpStream::connect(base.trim_start_matches("http://"))
        .await
        .expect("connect");
    stream
        .write_all(
            format!("GET /sessions/{sid}/ops?since=0 HTTP/1.1\r\nHost: {base}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .expect("write request");
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.expect("read response");
    let response = String::from_utf8_lossy(&buf).to_string();
    assert!(
        response.starts_with("HTTP/1.1 404"),
        "expected 404 for the nonexistent ops route, got: {}",
        response.lines().next().unwrap_or("<empty>")
    );
    });
}

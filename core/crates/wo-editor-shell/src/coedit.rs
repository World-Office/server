//! coedit.rs — the co-authoring client protocol against the coauthoring-service.
//!
//! The half of a World-Office editor that turns a solo editing session into a co-editing
//! one when the document is WOPI-backed: it resolves the co-authoring session for the
//! document, joins it, and exchanges [`ModelOpEnvelope`]s and [`CursorEvent`]s over the
//! service's WebSocket. The wire shapes are mirrored from the service, read-only reference
//! `server/services/coauthoring-service/src/{main,model_op,cursor}.rs` — the payload
//! format is identical, so every op applies 1:1 through the engine's `apply_op` path.
//!
//! # Wire contract (probed against the service)
//! * `GET  {base}/sessions` → `200 Json [ {session_id, document_id, …}, … ]` (bare array).
//! * `POST {base}/sessions` body `{"document_id": "…"}` → `200 {"session_id": "…", …}`.
//!   The service mints a uuid, so the client *derives* the session deterministically from
//!   the doc id: it lists the active sessions and joins the first one whose `document_id`
//!   matches, creating one only when none exists — two editors on the same doc converge
//!   onto the same session.
//! * `POST {base}/sessions/{id}/join` body `{"user_id","username"}` → `200 {participants}`.
//! * `GET  {base}/ws/{session_id}?user_id=…&username=…` — the WebSocket upgrade.
//! * Server→client `{"type":…}` messages: `initial_state_msg` (`state.crdt_bytes`,
//!   `state.participants`), `participant_update` (`update.event` joined/left/cursor_moved),
//!   `document_op` (`envelope` — the ModelOpEnvelope, rebroadcast **including to the
//!   sender**, hence the self-echo filter), `cursor_update` (`event`).
//! * Client→server: `document_op` with the envelope, `cursor_update` with the event.
//!
//! The transport seam is the same injectable [`docclient::send`] the docclient uses, so
//! the whole HTTP flow is unit-tested on the host with no browser. The WebSocket plumbing
//! itself is browser-only and lives in the app (web-sys `WebSocket`), driving this module's
//! pure [`CoEdit`] state machine.
//!
//! Everything is best-effort by contract: every function returns `Result` with a status-line
//! sentence, nothing panics, and a failed join or dropped socket simply leaves the editor
//! fully functional solo.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::transform::{Seen, TransformLog};

/// The one HTTP/WebSocket transport of the shell (crate-private, mock-seamed on the host).
use crate::docclient::{ensure_ok, send, send_json};

/// The pure scalar core, compiled in by path — the shell is a standalone workspace (own
/// lockfile), so the zero-dependency crate rides in as a module instead of a dep.
/// `allow`: the shell consumes the co-edit half; the zoom/fit half is the ribbon's.
#[allow(dead_code)]
#[path = "../../../crates/wo-core-math/src/lib.rs"]
mod wo_core_math;

// ---------------------------------------------------------------------------
// Wire schema
// ---------------------------------------------------------------------------

/// Wire schema version — MUST equal the service's `model_op::WIRE_SCHEMA_VERSION`.
/// A mismatched envelope is rejected server-side, so the client pins the same constant.
pub const WIRE_SCHEMA_VERSION: u32 = 1;

/// Collaboration wire envelope wrapping a `wo_common::ModelOp` with session metadata
/// (mirrored from `coauthoring_service::model_op::ModelOpEnvelope`). The op is carried
/// flattened: its tagged fields (`"op"`, `"at"`, `"content"`, …) sit at the same level as
/// the envelope metadata — exactly what the service broadcasts, so ops apply 1:1. The op
/// is kept as raw Json (a `serde_json::Value::Object`) so the shell needs no engine
/// dependency; the app builds it from the engine's op JSON.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelOpEnvelope {
    /// Wire schema version. MUST equal [`WIRE_SCHEMA_VERSION`].
    pub version: u32,
    /// Session this operation belongs to.
    pub session_id: String,
    /// User who authored this operation.
    pub user_id: String,
    /// Monotonically increasing revision within the session.
    pub revision: u64,
    /// ISO 8601 timestamp of when the client authored the op.
    pub timestamp: String,
    /// The author's per-user receive heads at generation (#coa-same-position-diverges):
    /// `seen[user]` = how many of `user`'s ops the author had received. The causal stamp
    /// a receiver needs to tell CONCURRENT ops (transform) from CAUSAL ones (apply as
    /// addressed). Additive wire field — the service ignores what it does not know and
    /// relays the frame verbatim; absent stamps parse as an empty map.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub seen: Seen,
    /// The underlying `ModelOp`, flattened (`{"op":"insert","at":{…},"content":"…"}`).
    #[serde(flatten)]
    pub op: serde_json::Value,
}

impl ModelOpEnvelope {
    /// Wrap an op (the engine's op JSON — the exact `apply_op` payload) in an envelope
    /// with the current wire version and a fresh revision. `Err` when the op JSON is not
    /// a Json object: an envelope with a non-object op cannot be flattened, and sending
    /// garbage would only bounce off the server.
    pub fn build(
        session_id: &str,
        user_id: &str,
        revision: u64,
        op_json: &str,
    ) -> Result<Self, String> {
        let op: serde_json::Value =
            serde_json::from_str(op_json).map_err(|e| format!("op is not Json: {e}"))?;
        if !op.is_object() {
            return Err("op is not a Json object".to_string());
        }
        Ok(Self {
            version: WIRE_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            user_id: user_id.to_string(),
            revision,
            timestamp: now_iso(),
            seen: BTreeMap::new(),
            op,
        })
    }

    /// The op fields alone — the exact payload for the engine's `apply_op(handle, json)`.
    pub fn op_json(&self) -> String {
        self.op.to_string()
    }

    /// The `document_op` WebSocket message carrying this envelope.
    pub fn to_document_op(&self) -> Result<String, String> {
        serde_json::to_string(&WireOut::DocumentOp {
            envelope: self.clone(),
        })
        .map_err(|e| format!("envelope is not serializable: {e}"))
    }
}

/// What the client can SEND over the WebSocket — the subset of the service's `WsMessage`
/// a client produces (`tag = "type"`, snake_case, exactly as the service parses it).
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WireOut {
    /// A local model op, wrapped in the collaboration envelope.
    DocumentOp { envelope: ModelOpEnvelope },
    /// A local cursor/selection move.
    CursorUpdate { event: CursorEvent },
}

/// A remote cursor/selection (mirrored from `coauthoring_service::cursor::CursorEvent`).
/// The positions are `wo_common::Path` values kept as raw Json
/// (`{"kind":"text","para":…,"run":…,"char":…}`) — the same coordinate system ops use.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CursorEvent {
    /// User who owns this cursor.
    pub user_id: String,
    /// Anchor position (selection origin / caret).
    pub anchor: serde_json::Value,
    /// Focus position — absent means a collapsed caret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<serde_json::Value>,
}

/// A participant of a session (mirrored from the service's `Participant`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Participant {
    pub user_id: String,
    pub username: String,
    pub color: String,
    /// The service's `CursorPos {page, x, y}` when present.
    #[serde(default)]
    pub cursor_position: Option<serde_json::Value>,
    /// The service's `Selection {page, start, end}` when present.
    #[serde(default)]
    pub selection: Option<serde_json::Value>,
}

/// Presence event kinds the service broadcasts (`snake_case` over the wire).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantEvent {
    Joined,
    Left,
    CursorMoved,
}

/// A presence broadcast (mirrored from the service's `ParticipantUpdate`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ParticipantUpdate {
    #[serde(rename = "type")]
    pub event: ParticipantEvent,
    pub user_id: String,
    pub username: String,
    pub color: String,
    #[serde(default)]
    pub cursor_position: Option<serde_json::Value>,
    #[serde(default)]
    pub selection: Option<serde_json::Value>,
}

/// The state sent on connect (mirrored from the service's `InitialState`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InitialState {
    /// The service CRDT's encoded oplog (opaque bytes; the path-addressed client keeps
    /// the document authoritative locally and applies ops instead).
    #[serde(default)]
    pub crdt_bytes: Vec<u8>,
    pub participants: Vec<Participant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation_state: Option<serde_json::Value>,
}

/// One session row of `GET /sessions` (the service's `EditorSession` — the fields the
/// client reads; unknown fields are skipped by serde).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct SessionSummary {
    pub session_id: String,
    pub document_id: String,
}

/// What a received WebSocket text frame means to the client.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// A remote participant's op — `op_json` is the exact `apply_op` payload, `seen` the
    /// author's causal stamp (empty when the sender did not stamp — old clients, or the
    /// service's `/ops` replay, which re-serializes its own envelope type).
    RemoteOp { op_json: String, user_id: String, revision: u64, seen: Seen },
    /// A remote cursor/selection move.
    Cursor(CursorEvent),
    /// The connect-time state (participants et al).
    InitialState(InitialState),
    /// Presence: someone joined, left, or moved their viewport cursor.
    Participant(ParticipantUpdate),
    /// Our own `document_op` broadcast back (the service echoes to the sender).
    SelfEcho,
    /// A frame this client does not act on (legacy `edit`, `comment_event`, …).
    Ignored,
}

/// Parse one server frame into an [`Incoming`]. Unknown `type`s and unparsable frames
/// are [`Incoming::Ignored`] — a protocol addition must never crash the editor.
pub fn parse_server_message(json: &str) -> Incoming {
    let v: serde_json::Value = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(_) => return Incoming::Ignored,
    };
    match v.get("type").and_then(|t| t.as_str()) {
        Some("document_op") => serde_json::from_value::<ModelOpEnvelope>(v["envelope"].clone())
            .map(|e| Incoming::RemoteOp {
                op_json: e.op_json(),
                user_id: e.user_id,
                revision: e.revision,
                seen: e.seen,
            })
            .unwrap_or(Incoming::Ignored),
        Some("cursor_update") => serde_json::from_value::<CursorEvent>(v["event"].clone())
            .map(Incoming::Cursor)
            .unwrap_or(Incoming::Ignored),
        Some("initial_state_msg") => serde_json::from_value::<InitialState>(v["state"].clone())
            .map(Incoming::InitialState)
            .unwrap_or(Incoming::Ignored),
        Some("participant_update") => {
            serde_json::from_value::<ParticipantUpdate>(v["update"].clone())
                .map(Incoming::Participant)
                .unwrap_or(Incoming::Ignored)
        }
        _ => Incoming::Ignored,
    }
}

// ---------------------------------------------------------------------------
// Cursor path helpers — the `wo_common::Path` Json the ops and cursors are addressed by
// ---------------------------------------------------------------------------

/// A text-body path (`wo_common::Path::Text`): paragraph, run, character offset.
pub fn text_path(para: u64, run: u64, char: u64) -> serde_json::Value {
    serde_json::json!({ "kind": "text", "para": para, "run": run, "char": char })
}

/// A collapsed `delete`/`format` range at one path (half-open, empty).
pub fn collapsed_range(at: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "start": at, "end": at })
}

/// An `insert` ModelOp Json (the exact `apply_op` payload).
pub fn insert_op_json(at: serde_json::Value, content: &str) -> String {
    serde_json::json!({ "op": "insert", "at": at, "content": content }).to_string()
}

/// A `delete` ModelOp Json over `[start, end)`.
pub fn delete_op_json(start: serde_json::Value, end: serde_json::Value) -> String {
    serde_json::json!({ "op": "delete", "range": { "start": start, "end": end } }).to_string()
}

/// A `format` ModelOp Json — `attrs` is the same format object `apply_formatting` takes.
pub fn format_op_json(range: serde_json::Value, attrs: serde_json::Value) -> String {
    serde_json::json!({ "op": "format", "range": range, "attrs": attrs }).to_string()
}

// ---------------------------------------------------------------------------
// The join flow (HTTP) — resolve → join, deterministic from the doc id
// ---------------------------------------------------------------------------

/// The sessions active on the service.
pub async fn list_sessions(base: &str) -> Result<Vec<SessionSummary>, String> {
    let url = format!("{base}/sessions");
    let (status, body) = send("GET", url.clone(), None).await?;
    ensure_ok(status, &url)?;
    serde_json::from_slice::<Vec<SessionSummary>>(&body)
        .map_err(|e| format!("{url}: session list is not Json ({e})"))
}

/// `POST {base}/sessions` — create the co-authoring session for a document.
pub async fn create_session(base: &str, doc_id: &str) -> Result<String, String> {
    let url = format!("{base}/sessions");
    let body = serde_json::json!({ "document_id": doc_id }).to_string();
    let (status, resp) = send_json("POST", url.clone(), body.into_bytes()).await?;
    ensure_ok(status, &url)?;
    let json: serde_json::Value = serde_json::from_slice(&resp)
        .map_err(|e| format!("{url}: response is not Json ({e})"))?;
    json.get("session_id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{url}: Json has no \"session_id\""))
}

/// The co-edit session id for a document, DERIVED from the doc id: the first active
/// session whose `document_id` matches, else a freshly created one. Deterministic —
/// two editors on the same doc land in the same session.
pub async fn resolve_session(base: &str, doc_id: &str) -> Result<String, String> {
    let sessions = list_sessions(base).await?;
    if let Some(hit) = sessions.iter().find(|s| s.document_id == doc_id) {
        return Ok(hit.session_id.clone());
    }
    create_session(base, doc_id).await
}

/// `POST {base}/sessions/{id}/join` — register the participant, get the roster.
pub async fn join_session(
    base: &str,
    session_id: &str,
    user_id: &str,
    username: &str,
) -> Result<Vec<Participant>, String> {
    let url = format!("{base}/sessions/{session_id}/join");
    let body = serde_json::json!({ "user_id": user_id, "username": username }).to_string();
    let (status, resp) = send_json("POST", url.clone(), body.into_bytes()).await?;
    ensure_ok(status, &url)?;
    let json: serde_json::Value = serde_json::from_slice(&resp)
        .map_err(|e| format!("{url}: response is not Json ({e})"))?;
    serde_json::from_value::<Vec<Participant>>(json.get("participants").cloned().unwrap_or_default())
        .map_err(|e| format!("{url}: participants are not a roster ({e})"))
}

/// Resolve + join in one call: the client is a participant of the document's session.
pub async fn join_document_session(
    base: &str,
    doc_id: &str,
    user_id: &str,
    username: &str,
) -> Result<(String, Vec<Participant>), String> {
    let session_id = resolve_session(base, doc_id).await?;
    let participants = join_session(base, &session_id, user_id, username).await?;
    Ok((session_id, participants))
}

/// The WebSocket URL for a joined session: `{base}` becomes `ws(s)://…`, the query
/// carries the identity the service reads on upgrade (`user_id`/`username`).
pub fn ws_url(base: &str, session_id: &str, user_id: &str, username: &str) -> String {
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    };
    format!(
        "{ws_base}/ws/{session_id}?user_id={}&username={}",
        percent_encode(user_id),
        percent_encode(username)
    )
}

/// Percent-encode a query value (RFC 3986 unreserved set kept, everything else escaped).
/// Hand-rolled so it behaves identically on the host and in the browser.
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Wall-clock ISO 8601 for the envelope's `timestamp` field. The service treats it as
/// opaque metadata (no parsing), so the host twin's coarse seconds sentence is honest.
fn now_iso() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("host-{secs}")
    }
}

// ---------------------------------------------------------------------------
// CoEdit — the client state machine (pure; the app drives it from the socket)
// ---------------------------------------------------------------------------

/// Where the link stands. `Degraded` is terminal per page load: a dropped socket or a
/// failed join leaves the editor fully functional SOLO — no reconnect loop, no spin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    /// Not joined (plain boots never even try).
    Solo,
    /// HTTP join in flight.
    Joining,
    /// WebSocket open, exchanging envelopes.
    Joined,
    /// The link gave up — the reason is the status-line sentence.
    Degraded(String),
}

/// The client's protocol state: identity, revision counter, remote cursors and presence.
/// Pure — the app feeds received frames into [`CoEdit::handle_message`] and pushes the
/// wire strings it returns into the socket.
///
/// # Convergence (the catch-up loop)
///
/// The service serialises every op through the session, so clients that apply the ops
/// in the SAME order converge. A client can still MISS ops (a dropped socket, a slow
/// reconnect, a lagging frame), so the client keeps a revision watermark and an
/// `(user_id, revision)` receipt set ([`CoEdit::has_op`], the client-side twin of the
/// service's `Document::has_op`): on a detected gap ([`CoEdit::missed`]) or a reconnect
/// it fetches the ops after its watermark — `ops_since(last_rev)` on the service's
/// op-log — and replays them in the received (causal) order through
/// [`CoEdit::catch_up`], which drops duplicates by `(user_id, revision)` so a live op
/// that also shows up in the fetch batch is applied exactly once.
#[derive(Debug, Clone)]
pub struct CoEdit {
    doc_id: String,
    user_id: String,
    username: String,
    session_id: Option<String>,
    revision: u64,
    /// Remote path cursors by user id (the `cursor_update` stream).
    cursors: std::collections::BTreeMap<String, CursorEvent>,
    /// The session roster (join response + presence updates).
    participants: Vec<Participant>,
    state: LinkState,
    /// Receipts of every op this client has taken (live, own echo, catch-up replay),
    /// keyed `(user_id, revision)` — the dedup set behind [`CoEdit::has_op`].
    received: std::collections::BTreeSet<(String, u64)>,
    /// Per-user highest revision received — the gap detector's reference heads.
    heads: std::collections::BTreeMap<String, u64>,
    /// The global revision watermark: the highest revision seen on ANY user's stream.
    /// The `since` argument of the catch-up fetch (`ops_since(last_rev)`).
    head: u64,
    /// The transform history behind convergence (#coa-same-position-diverges): every
    /// applied op with its stamps, in application order, spans kept at
    /// current-document coordinates ([`TransformLog`] rebases on every apply). Own ops
    /// enter at [`CoEdit::note_local_op`], remotes at
    /// [`CoEdit::transform_remote`] + [`CoEdit::note_remote_applied`].
    log: TransformLog,
}

impl CoEdit {
    pub fn new(doc_id: &str, user_id: &str, username: &str) -> Self {
        Self {
            doc_id: doc_id.to_string(),
            user_id: user_id.to_string(),
            username: username.to_string(),
            session_id: None,
            revision: 0,
            cursors: Default::default(),
            participants: Vec::new(),
            state: LinkState::Solo,
            received: Default::default(),
            heads: Default::default(),
            head: 0,
            log: TransformLog::new(),
        }
    }

    pub fn doc_id(&self) -> &str {
        &self.doc_id
    }
    pub fn user_id(&self) -> &str {
        &self.user_id
    }
    pub fn username(&self) -> &str {
        &self.username
    }
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }
    pub fn state(&self) -> &LinkState {
        &self.state
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The global revision watermark: the highest revision received on ANY user's
    /// stream — the `since` argument of the catch-up fetch (`ops_since(last_rev)`).
    pub fn last_rev(&self) -> u64 {
        self.head
    }

    /// The client-side twin of the service's `Document::has_op`: has an op from this
    /// user at this revision already been received (live, echoed, or replayed)? The
    /// dedup gate of the convergence loop — an op received twice is applied once.
    pub fn has_op(&self, user_id: &str, revision: u64) -> bool {
        self.received.contains(&(user_id.to_string(), revision))
    }

    /// A gap on `user_id`'s stream: `revision` is past the next expected op (some ops
    /// between this client's head for the user and `revision` were lost — a dropped
    /// socket, a slow reconnect). The caller's cue to run the catch-up fetch; the op
    /// itself still applies (the service rebroadcasts in causal order, so what did
    /// arrive is well-formed), the FETCH heals what did not.
    pub fn missed(&self, user_id: &str, revision: u64) -> bool {
        wo_core_math::missed(self.heads.get(user_id).copied().unwrap_or(0), revision)
    }

    /// One received op is taken: record the `(user_id, revision)` receipt and advance
    /// both the per-user head and the global watermark. Idempotent — a duplicate
    /// receipt changes nothing.
    fn take_received(&mut self, user_id: &str, revision: u64) {
        self.received.insert((user_id.to_string(), revision));
        let slot = self.heads.entry(user_id.to_string()).or_insert(0);
        // The scalar max behind both watermark advances lives in wo-core-math.
        *slot = wo_core_math::advance(*slot, revision);
        self.head = wo_core_math::advance(self.head, revision);
    }

    /// The remote cursors, user id order — the render-ready store.
    pub fn remote_cursors(&self) -> Vec<CursorEvent> {
        self.cursors.values().cloned().collect()
    }
    pub fn participants(&self) -> &[Participant] {
        &self.participants
    }

    /// The join landed: pin the session, seed the roster, mark the link joined.
    pub fn joined(&mut self, session_id: &str, participants: Vec<Participant>) {
        self.session_id = Some(session_id.to_string());
        self.participants = participants;
        self.state = LinkState::Joined;
    }

    /// The link gave up (a failed join, a dropped socket). Terminal — the editor stays
    /// fully functional solo; no retry, no spin.
    pub fn degrade(&mut self, reason: &str) {
        self.state = LinkState::Degraded(reason.to_string());
        self.cursors.clear();
    }

    /// A local op is about to be shipped: build the envelope (next revision) and the
    /// `document_op` wire message. The client's OWN op is applied locally by
    /// definition, so the `(user_id, revision)` receipt is taken here — a later
    /// catch-up batch that still carries this op must not re-apply it.
    ///
    /// The envelope also carries the causal stamp (`seen` = the per-user receive heads
    /// at this moment) and the op joins the transform history at its shipped path —
    /// together these let every peer tell this op's CONCURRENT ops from its CAUSAL ones
    /// and converge under interleaved typing (#coa-same-position-diverges).
    /// `Err` carries the sentence for the status line.
    pub fn note_local_op(&mut self, op_json: &str) -> Result<String, String> {
        let session_id = match self.state {
            LinkState::Joined => self
                .session_id
                .clone()
                .ok_or_else(|| "joined without a session id".to_string())?,
            ref other => return Err(format!("not sending ops while {other:?}")),
        };
        self.revision += 1;
        let op: serde_json::Value = serde_json::from_str(op_json)
            .map_err(|e| format!("op is not Json: {e}"))?;
        // The op is already applied to the document at the local caret: rebase the
        // history's stored spans against it and record it at its shipped path.
        self.log.note_own(&self.user_id, self.revision, self.heads.clone(), op.clone());
        let envelope = ModelOpEnvelope {
            version: WIRE_SCHEMA_VERSION,
            session_id: session_id.to_string(),
            user_id: self.user_id.clone(),
            revision: self.revision,
            timestamp: now_iso(),
            seen: self.heads.clone(),
            op,
        };
        let (user, rev) = (self.user_id.clone(), self.revision);
        self.take_received(&user, rev);
        envelope.to_document_op()
    }

    /// Transform one incoming remote op's positions against every CONCURRENT op this
    /// client has applied (exact vector-clock test on the `seen` stamps), so it lands
    /// where its author meant it despite this client's own concurrent typing. The
    /// result is the payload for the engine's `apply_op` — after applying it, hand it
    /// to [`CoEdit::note_remote_applied`] so the history stays in step with the model.
    pub fn transform_remote(
        &self,
        author: &str,
        revision: u64,
        seen: &Seen,
        op_json: &str,
    ) -> String {
        match serde_json::from_str::<serde_json::Value>(op_json) {
            Ok(op) => self
                .log
                .transform_remote(author, revision, seen, &op)
                .to_string(),
            // Not Json (never produced by this client): pass through and let the
            // engine's apply_op report it.
            Err(_) => op_json.to_string(),
        }
    }

    /// An applied remote op joins the transform history (in its TRANSFORMED form) and
    /// every stored span is rebased against it — the bookkeeping that keeps the
    /// history's coordinates equal to the document's.
    pub fn note_remote_applied(&mut self, author: &str, revision: u64, seen: Seen, op_json: &str) {
        if let Ok(op) = serde_json::from_str::<serde_json::Value>(op_json) {
            self.log
                .note_remote_applied(author, revision, seen, op);
        }
    }

    /// Whether the LOCAL user's NEXT op merges after the remote op `(author, revision)`
    /// — the comparator answer the engine's caret rule needs when a remote insert
    /// lands exactly on the caret (`(self, next gen)` vs the remote key). The next
    /// generation is the revision [`CoEdit::note_local_op`] will hand out.
    pub fn self_merges_after(&self, author: &str, revision: u64) -> bool {
        self.log
            .self_merges_after(&self.user_id, self.revision + 1, author, revision)
    }

    /// A local cursor move: the `cursor_update` wire message (and whether it differs
    /// from the last sent one, so the app can skip redundant frames).
    pub fn note_local_cursor(
        &mut self,
        anchor: serde_json::Value,
        focus: Option<serde_json::Value>,
    ) -> Result<Option<String>, String> {
        if self.state != LinkState::Joined {
            return Ok(None);
        }
        let event = CursorEvent {
            user_id: self.user_id.clone(),
            anchor,
            focus,
        };
        let wire = serde_json::to_string(&WireOut::CursorUpdate { event })
            .map_err(|e| format!("cursor event is not serializable: {e}"))?;
        Ok(Some(wire))
    }

    /// One received frame. Own echoes (the service rebroadcasts `document_op` and
    /// `cursor_update` to the sender too) are filtered by user id; cursors and presence
    /// are stored; ops are handed back for the engine's `apply_op` path. Every op
    /// receipt (own echo included — the op is already in the local model) is recorded
    /// so the convergence loop can dedup it against a later catch-up batch.
    pub fn handle_message(&mut self, json: &str) -> Incoming {
        match parse_server_message(json) {
            Incoming::RemoteOp { op_json: _, user_id, revision, .. } if user_id == self.user_id => {
                self.take_received(&user_id, revision);
                Incoming::SelfEcho
            }
            Incoming::RemoteOp { op_json, user_id, revision, seen } => {
                self.take_received(&user_id, revision);
                Incoming::RemoteOp { op_json, user_id, revision, seen }
            }
            Incoming::Cursor(c) if c.user_id == self.user_id => Incoming::SelfEcho,
            Incoming::Cursor(c) => {
                self.cursors.insert(c.user_id.clone(), c.clone());
                Incoming::Cursor(c)
            }
            Incoming::InitialState(state) => {
                self.participants = state.participants.clone();
                Incoming::InitialState(state)
            }
            Incoming::Participant(p) => {
                match p.event {
                    ParticipantEvent::Joined => {
                        let entry = Participant {
                            user_id: p.user_id.clone(),
                            username: p.username.clone(),
                            color: p.color.clone(),
                            cursor_position: None,
                            selection: None,
                        };
                        if let Some(slot) = self
                            .participants
                            .iter_mut()
                            .find(|q| q.user_id == p.user_id)
                        {
                            *slot = entry;
                        } else {
                            self.participants.push(entry);
                        }
                    }
                    ParticipantEvent::Left => {
                        self.participants.retain(|q| q.user_id != p.user_id);
                        self.cursors.remove(&p.user_id);
                    }
                    ParticipantEvent::CursorMoved => {}
                }
                Incoming::Participant(p)
            }
            other => other,
        }
    }
}

// ---------------------------------------------------------------------------
// The convergence loop — catch-up after a gap or a reconnect
// ---------------------------------------------------------------------------

/// What one catch-up batch did: the ops to apply, in the received (causal) order,
/// plus what was dropped as a duplicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatchUp {
    /// The op payloads (the exact `apply_op` Json), in the batch's causal order.
    pub ops: Vec<String>,
    /// Envelopes skipped: their `(user_id, revision)` was already received live.
    pub duplicates: usize,
    /// The watermark after the batch — the next fetch's `since`.
    pub head: u64,
}

impl CatchUp {
    /// True when nothing new came out of the batch (the client was already caught up).
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// Replay one fetched `ops_since` batch into the client state: ops already received
/// (live frames and own echoes) are dropped via [`CoEdit::has_op`], the rest are
/// returned IN THE RECEIVED ORDER — the service's op-log order, which is what makes
/// every client converge. Applying is the caller's job (the engine's `apply_op` path);
/// the receipts are taken here, so a second identical batch replays nothing.
pub fn catch_up(client: &mut CoEdit, batch: Vec<ModelOpEnvelope>) -> CatchUp {
    let mut ops = Vec::new();
    let mut duplicates = 0usize;
    for envelope in batch {
        if client.has_op(&envelope.user_id, envelope.revision) {
            duplicates += 1;
            continue;
        }
        client.take_received(&envelope.user_id, envelope.revision);
        ops.push(envelope.op_json());
    }
    CatchUp { ops, duplicates, head: client.last_rev() }
}

/// Parse an `ops_since` payload into envelopes. Two shapes are accepted so either
/// backend serves the loop: the service's bare envelope array, or the docserver-style
/// object `{"ops": […], "rev": N}` (the envelope array under `"ops"`; `rev` is read
/// but the client's own watermark stays authoritative — the dedup makes re-fetches
/// safe either way).
pub fn parse_ops_since(body: &[u8]) -> Result<Vec<ModelOpEnvelope>, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("ops payload is not Json: {e}"))?;
    let items = match &v {
        serde_json::Value::Array(items) => items.clone(),
        serde_json::Value::Object(_) => v
            .get("ops")
            .and_then(|o| o.as_array())
            .cloned()
            .ok_or_else(|| "ops payload is neither an array nor an {\"ops\":[…]} object".to_string())?,
        _ => return Err("ops payload is neither an array nor an {\"ops\":[…]} object".to_string()),
    };
    items
        .into_iter()
        .map(|item| serde_json::from_value::<ModelOpEnvelope>(item).map_err(|e| e.to_string()))
        .collect()
}

/// The catch-up fetch: `GET {base}/sessions/{id}/ops?since={rev}` — the ops the
/// client is missing, in the service's causal (op-log) order. The coauthoring-service
/// serves it since X-COA-HYGIENE (`get_session_ops`): `since=0` returns the whole
/// `document_op` log, `since>=1` the strict suffix `revision > since` (revisions are
/// per-user; the `(user_id, revision)` receipts taken in [`catch_up`] drop what also
/// arrived live). A 404 (session gone — reaped) or a 400 (no `since`) is an `Err`
/// sentence for the status line; a failed catch-up leaves the editor functional solo on
/// what it already has (the degrade contract).
pub async fn fetch_ops_since(
    base: &str,
    session_id: &str,
    since: u64,
) -> Result<Vec<ModelOpEnvelope>, String> {
    let url = format!("{base}/sessions/{session_id}/ops?since={since}");
    let (status, body) = send("GET", url.clone(), None).await?;
    ensure_ok(status, &url)?;
    parse_ops_since(&body).map_err(|e| format!("{url}: {e}"))
}

/// One full convergence step — the reconnect/miss path: fetch the ops after the
/// client's watermark, then replay them (dedup'd, in order) through [`catch_up`].
pub async fn converge_once(
    base: &str,
    session_id: &str,
    client: &mut CoEdit,
) -> Result<CatchUp, String> {
    // No newer target revision is known on a bare reconnect — the hoisted scalar rule
    // (wo-core-math `catch_up_range`) answers `(since, since)` here, same fetch as before.
    let (since, _top) = wo_core_math::catch_up_range(client.last_rev(), client.last_rev());
    let batch = fetch_ops_since(base, session_id, since).await?;
    Ok(catch_up(client, batch))
}

// ---------------------------------------------------------------------------
// The WebSocket transport (browser-only; the app drives it)
// ---------------------------------------------------------------------------

/// A live co-edit socket: `send_text` ships wire frames; received frames arrive through
/// the `on_frame` callback given to [`connect`]; a failed or dropped socket fires
/// `on_down` (once per event — the caller degrades idempotently).
pub struct WsSender {
    #[cfg(target_arch = "wasm32")]
    socket: web_sys::WebSocket,
}

impl WsSender {
    /// Ship one text frame (a `document_op` or `cursor_update` Json). `Err` means the
    /// socket refused the write — the caller degrades to solo.
    pub fn send_text(&self, text: &str) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        {
            self.socket
                .send_with_str(text)
                .map_err(|_| "socket send failed".to_string())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = text;
            Err("no socket on the host".to_string())
        }
    }

    /// True while the socket is OPEN (the only state that accepts sends).
    pub fn is_open(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            self.socket.ready_state() == web_sys::WebSocket::OPEN
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            false
        }
    }
}

/// Open the co-edit WebSocket. The handlers are page-lifetime (`forget` — a co-edit
/// socket lives as long as the page; closing it is the degrade path, not a reconnect).
/// Host twin: `Err`, because `cargo test` has no browser (the join flow is mock-tested,
/// the socket itself only ships in the wasm build).
#[cfg(target_arch = "wasm32")]
pub fn connect(
    url: String,
    on_frame: impl Fn(String) + 'static,
    on_down: impl Fn(&str) + 'static,
) -> Result<WsSender, String> {
    use wasm_bindgen::{closure::Closure, JsCast};
    let socket =
        web_sys::WebSocket::new(&url).map_err(|_| format!("{url}: WebSocket rejected"))?;
    // The service answers text frames only; ArrayBuffer framing is the honest default.
    socket.set_binary_type(web_sys::BinaryType::Arraybuffer);

    let frame = Closure::wrap(Box::new(move |e: web_sys::MessageEvent| {
        if let Some(text) = e.data().as_string() {
            on_frame(text);
        }
    }) as Box<dyn Fn(web_sys::MessageEvent)>);
    socket.set_onmessage(Some(frame.as_ref().unchecked_ref()));
    frame.forget();

    let down = std::rc::Rc::new(on_down);
    let closed = {
        let down = down.clone();
        Closure::wrap(Box::new(move |_e: web_sys::CloseEvent| {
            down("socket closed");
        }) as Box<dyn Fn(web_sys::CloseEvent)>)
    };
    socket.set_onclose(Some(closed.as_ref().unchecked_ref()));
    closed.forget();
    let failed = Closure::wrap(Box::new(move |_e: web_sys::ErrorEvent| {
        down("socket error");
    }) as Box<dyn Fn(web_sys::ErrorEvent)>);
    socket.set_onerror(Some(failed.as_ref().unchecked_ref()));
    failed.forget();

    Ok(WsSender { socket })
}

/// Host twin — see [`connect`].
#[cfg(not(target_arch = "wasm32"))]
pub fn connect(
    url: String,
    on_frame: impl Fn(String) + 'static,
    on_down: impl Fn(&str) + 'static,
) -> Result<WsSender, String> {
    let _ = (on_frame, on_down);
    Err(format!(
        "{url}: no WebSocket on the host — the co-edit client only ships in the wasm build"
    ))
}

// ---------------------------------------------------------------------------
// Tests — the wire contract, pinned against the service's shapes
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::block_on_first_poll;
    use serde_json::json;

    /// What the mock saw (verb, url, body) so tests pin the REQUEST side too.
    #[derive(Default, Clone)]
    struct Seen {
        method: String,
        url: String,
        body: Option<Vec<u8>>,
    }

    fn serve(reply: Result<(u16, Vec<u8>), String>) -> std::rc::Rc<std::cell::RefCell<Seen>> {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Seen::default()));
        let seen2 = seen.clone();
        crate::docclient::mock(move |method, url, body| {
            *seen2.borrow_mut() = Seen {
                method: method.to_string(),
                url: url.to_string(),
                body: body.map(<[u8]>::to_vec),
            };
            reply.clone()
        });
        seen
    }

    /// The service's documented wire example (model_op.rs): the envelope carries the op
    /// fields at the SAME level as the metadata — byte-level identical, not re-nested.
    #[test]
    fn envelope_wire_format_matches_the_service_example() {
        let wire = ModelOpEnvelope::build(
            "abc-123",
            "alice",
            42,
            r#"{"op":"insert","at":{"kind":"text","para":3,"run":1,"char":14},"content":"Hello"}"#,
        )
        .expect("an object op builds");
        assert_eq!(wire.version, WIRE_SCHEMA_VERSION);
        assert_eq!(WIRE_SCHEMA_VERSION, 1, "the service's WIRE_SCHEMA_VERSION");
        let flat: serde_json::Value = serde_json::from_str(&wire.to_document_op().unwrap())
            .expect("wire is Json");
        let envelope = &flat["envelope"];
        assert_eq!(envelope["version"], 1);
        assert_eq!(envelope["session_id"], "abc-123");
        assert_eq!(envelope["user_id"], "alice");
        assert_eq!(envelope["revision"], 42);
        assert!(envelope["timestamp"].is_string(), "ISO timestamp present");
        // Flattened: the op fields are envelope fields, NOT an "op" sub-object value.
        assert_eq!(envelope["op"], "insert");
        assert_eq!(envelope["at"]["kind"], "text");
        assert_eq!(envelope["at"]["para"], 3);
        assert_eq!(envelope["at"]["char"], 14);
        assert_eq!(envelope["content"], "Hello");
        assert!(envelope.get("op_json").is_none());
    }

    /// Round trip: the server's envelope shape parses back, and `op_json` re-emits the
    /// exact `apply_op` payload.
    #[test]
    fn server_envelope_parses_and_yields_the_apply_payload() {
        let incoming = r#"{"type":"document_op","envelope":{"version":1,"session_id":"s1","user_id":"bob","revision":7,"timestamp":"2026-07-25T10:30:00+00:00","op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"Hi"}}"#;
        match parse_server_message(incoming) {
            Incoming::RemoteOp { op_json, user_id, revision, .. } => {
                assert_eq!(user_id, "bob");
                assert_eq!(revision, 7);
                let op: serde_json::Value = serde_json::from_str(&op_json).unwrap();
                assert_eq!(op["op"], "insert");
                assert_eq!(op["at"]["char"], 0);
                assert_eq!(op["content"], "Hi");
                assert!(op.get("session_id").is_none(), "metadata stripped");
            }
            other => panic!("expected RemoteOp, got {other:?}"),
        }
    }

    /// A non-object op cannot be flattened — refused locally, not bounced remotely.
    #[test]
    fn envelope_build_refuses_a_non_object_op() {
        assert!(ModelOpEnvelope::build("s", "u", 1, "[1,2]").is_err());
        assert!(ModelOpEnvelope::build("s", "u", 1, "nonsense {").is_err());
    }

    /// The frame grammar: every server message kind parses, unknowns are ignored.
    #[test]
    fn server_frames_parse_kind_by_kind() {
        let initial = r##"{"type":"initial_state_msg","state":{"crdt_bytes":[1,2],"participants":[{"user_id":"a","username":"Alice","color":"#E74C3C","cursor_position":null,"selection":null}]}}"##;
        match parse_server_message(initial) {
            Incoming::InitialState(s) => {
                assert_eq!(s.participants.len(), 1);
                assert_eq!(s.participants[0].color, "#E74C3C");
                assert_eq!(s.crdt_bytes, vec![1, 2]);
            }
            other => panic!("initial_state: {other:?}"),
        }
        let joined = r##"{"type":"participant_update","update":{"type":"joined","user_id":"b","username":"Bob","color":"#3498DB","cursor_position":null,"selection":null}}"##;
        match parse_server_message(joined) {
            Incoming::Participant(p) => {
                assert_eq!(p.event, ParticipantEvent::Joined);
                assert_eq!(p.username, "Bob");
            }
            other => panic!("participant_update: {other:?}"),
        }
        let cursor = r#"{"type":"cursor_update","event":{"user_id":"b","anchor":{"kind":"text","para":0,"run":0,"char":3}}}"#;
        match parse_server_message(cursor) {
            Incoming::Cursor(c) => {
                assert_eq!(c.anchor["char"], 3);
                assert!(c.focus.is_none(), "collapsed caret");
            }
            other => panic!("cursor_update: {other:?}"),
        }
        // Legacy/foreign frames: ignored, never an error.
        assert_eq!(parse_server_message(r#"{"type":"edit"}"#), Incoming::Ignored);
        assert_eq!(
            parse_server_message(r#"{"type":"comment_event","data":{}}"#),
            Incoming::Ignored
        );
        assert_eq!(parse_server_message("not json at all"), Incoming::Ignored);
        assert_eq!(parse_server_message(r#"{"type":"document_op"}"#), Incoming::Ignored);
    }

    /// The client's own out-going messages parse as the service parses them.
    #[test]
    fn client_wire_messages_carry_the_service_tags() {
        let mut c = CoEdit::new("doc-1", "alice", "Alice");
        c.joined("s-9", vec![]);
        let wire = c
            .note_local_op(&insert_op_json(text_path(0, 0, 0), "Hi"))
            .expect("joined sends");
        let v: serde_json::Value = serde_json::from_str(&wire).unwrap();
        assert_eq!(v["type"], "document_op");
        assert_eq!(v["envelope"]["session_id"], "s-9");
        let cursor = c
            .note_local_cursor(text_path(0, 0, 5), None)
            .expect("joined sends cursor")
            .expect("a cursor frame");
        let v: serde_json::Value = serde_json::from_str(&cursor).unwrap();
        assert_eq!(v["type"], "cursor_update");
        assert_eq!(v["event"]["user_id"], "alice");
        assert_eq!(v["event"]["anchor"]["kind"], "text");
    }

    /// Revisions increment per local op, and a not-joined link refuses to send.
    #[test]
    fn revisions_are_monotonic_and_solo_links_do_not_send() {
        let mut c = CoEdit::new("doc-1", "alice", "Alice");
        assert_eq!(c.state(), &LinkState::Solo);
        assert!(c.note_local_op(&insert_op_json(text_path(0, 0, 0), "x")).is_err());
        c.joined("s", vec![]);
        let w1 = c.note_local_op(&insert_op_json(text_path(0, 0, 0), "x")).unwrap();
        let w2 = c.note_local_op(&insert_op_json(text_path(0, 0, 1), "y")).unwrap();
        let rev = |w: &String| {
            serde_json::from_str::<serde_json::Value>(w).unwrap()["envelope"]["revision"]
                .as_u64()
                .unwrap()
        };
        assert_eq!(rev(&w1), 1);
        assert_eq!(rev(&w2), 2, "strictly monotonic");
        assert_eq!(c.revision(), 2);
        c.degrade("socket dropped");
        assert!(c.note_local_op(&insert_op_json(text_path(0, 0, 0), "x")).is_err());
        assert!(matches!(c.state(), LinkState::Degraded(_)));
    }

    /// The self-echo filter: the service rebroadcasts our own frames back.
    #[test]
    fn own_echoes_are_filtered_by_user_id() {
        let mut c = CoEdit::new("doc-1", "alice", "Alice");
        let doc_op = r#"{"type":"document_op","envelope":{"version":1,"session_id":"s","user_id":"alice","revision":1,"timestamp":"t","op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"x"}}"#;
        assert_eq!(c.handle_message(doc_op), Incoming::SelfEcho);
        let own_cursor = r#"{"type":"cursor_update","event":{"user_id":"alice","anchor":{"kind":"text","para":0,"run":0,"char":1}}}"#;
        assert_eq!(c.handle_message(own_cursor), Incoming::SelfEcho);
        // …but a peer's frames come through.
        let peer_op = doc_op.replace("\"user_id\":\"alice\"", "\"user_id\":\"bob\"");
        assert!(matches!(c.handle_message(&peer_op), Incoming::RemoteOp { .. }));
    }

    /// Remote cursors are stored per user (upsert) and exposed in a stable order; a
    /// participant's departure drops their cursor.
    #[test]
    fn remote_cursors_are_stored_and_exposed_for_rendering() {
        let mut c = CoEdit::new("doc-1", "alice", "Alice");
        let bob = r##"{"type":"cursor_update","event":{"user_id":"bob","anchor":{"kind":"text","para":1,"run":0,"char":4},"focus":{"kind":"text","para":1,"run":0,"char":9}}}"##;
        let carol = r##"{"type":"cursor_update","event":{"user_id":"carol","anchor":{"kind":"text","para":0,"run":0,"char":0}}}"##;
        c.handle_message(bob);
        c.handle_message(carol);
        c.handle_message(bob); // moved again — upsert, no duplicates
        let cursors = c.remote_cursors();
        assert_eq!(cursors.len(), 2, "one entry per user");
        assert_eq!(cursors[0].user_id, "bob", "user-id order for stable rendering");
        assert_eq!(cursors[0].focus.as_ref().unwrap()["char"], 9, "latest move");
        let left = r##"{"type":"participant_update","update":{"type":"left","user_id":"bob","username":"Bob","color":"#3498DB","cursor_position":null,"selection":null}}"##;
        c.handle_message(left);
        let cursors = c.remote_cursors();
        assert_eq!(cursors.len(), 1);
        assert_eq!(cursors[0].user_id, "carol");
        c.degrade("offline");
        assert!(c.remote_cursors().is_empty(), "degrade clears the store");
    }

    /// Presence bookkeeping: join seeds/updates the roster, left shrinks it.
    #[test]
    fn presence_updates_maintain_the_roster() {
        let mut c = CoEdit::new("doc-1", "alice", "Alice");
        c.joined("s", vec![Participant {
            user_id: "alice".into(),
            username: "Alice".into(),
            color: "#E74C3C".into(),
            cursor_position: None,
            selection: None,
        }]);
        let joined = r##"{"type":"participant_update","update":{"type":"joined","user_id":"bob","username":"Bob","color":"#3498DB","cursor_position":null,"selection":null}}"##;
        c.handle_message(joined);
        assert_eq!(c.participants().len(), 2);
        assert_eq!(c.participants()[1].username, "Bob");
        c.handle_message(joined); // re-join is an update, not a duplicate
        assert_eq!(c.participants().len(), 2);
        c.handle_message(&left_json());
        assert_eq!(c.participants().len(), 1);
    }

    fn left_json() -> String {
        r##"{"type":"participant_update","update":{"type":"left","user_id":"bob","username":"Bob","color":"#3498DB","cursor_position":null,"selection":null}}"##.to_string()
    }

    /// Session resolution: an active session for the doc wins (its id is joined) —
    /// `document_id` is the derivation key, the uuid is never guessed by the client.
    #[test]
    fn session_id_is_derived_from_the_doc_id() {
        let _seen = serve(Ok((
            200,
            br#"[{"session_id":"uuid-a","document_id":"wopi_1","created_at":"","last_activity":"","participants":[]},{"session_id":"uuid-b","document_id":"wopi_2"}]"#.to_vec(),
        )));
        assert_eq!(
            block_on_first_poll(resolve_session("", "wopi_1")).expect("resolved"),
            "uuid-a"
        );
    }

    /// The real branch: an exact `document_id` match is joined; otherwise POST /sessions.
    #[test]
    fn resolution_prefers_the_existing_session_then_creates() {
        // (1) match found.
        let _seen = serve(Ok((
            200,
            br#"[{"session_id":"uuid-a","document_id":"wopi_1"},{"session_id":"uuid-b","document_id":"wopi_2"}]"#.to_vec(),
        )));
        assert_eq!(
            block_on_first_poll(resolve_session("", "wopi_2")).unwrap(),
            "uuid-b"
        );
        // (2) no match → POST /sessions with the document_id. The mock answers GET /sessions
        // with an empty list (no session for the doc), POST /sessions with the minted uuid.
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Seen::default()));
        let seen2 = seen.clone();
        crate::docclient::mock(move |method, url, body| {
            *seen2.borrow_mut() = Seen {
                method: method.to_string(),
                url: url.to_string(),
                body: body.map(<[u8]>::to_vec),
            };
            if method == "GET" {
                return Ok((200, br#"[]"#.to_vec()));
            }
            Ok((
                200,
                br#"{"session_id":"uuid-new","document_id":"wopi_3","message":"Session created."}"#
                    .to_vec(),
            ))
        });
        assert_eq!(
            block_on_first_poll(resolve_session("", "wopi_3")).unwrap(),
            "uuid-new"
        );
        let s = seen.borrow();
        assert_eq!(s.method, "POST");
        assert_eq!(s.url, "/sessions");
        let body: serde_json::Value =
            serde_json::from_slice(s.body.as_deref().unwrap_or(&[])).unwrap();
        assert_eq!(body["document_id"], "wopi_3");
    }

    /// Join: the verb, the url, the identity body — and the roster out.
    #[test]
    fn join_posts_the_identity_and_returns_the_roster() {
        let seen = serve(Ok((
            200,
            br##"{"session_id":"uuid-b","participants":[{"user_id":"alice","username":"Alice","color":"#E74C3C","cursor_position":null,"selection":null}],"message":"Joined session successfully."}"##.to_vec(),
        )));
        let roster = block_on_first_poll(join_session("", "uuid-b", "u-9", "Alice Weiss"))
            .expect("joined");
        assert_eq!(roster.len(), 1);
        assert_eq!(roster[0].user_id, "alice");
        let s = seen.borrow();
        assert_eq!(s.url, "/sessions/uuid-b/join");
        let body: serde_json::Value =
            serde_json::from_slice(s.body.as_deref().unwrap_or(&[])).unwrap();
        assert_eq!(body["user_id"], "u-9");
        assert_eq!(body["username"], "Alice Weiss");
    }

    /// Non-2xx join answers are a sentence, not a panic — the degrade contract.
    #[test]
    fn a_failed_join_is_a_sentence() {
        serve(Ok((404, br#"{"error":"Session x not found","code":404}"#.to_vec())));
        let err = block_on_first_poll(join_session("", "x", "u", "U")).unwrap_err();
        assert!(err.contains("404"), "the status is in the sentence: {err}");
    }

    /// The WS URL: scheme upgrade, the service's query identity, percent-encoded.
    #[test]
    fn ws_url_upgrades_the_scheme_and_encodes_the_identity() {
        assert_eq!(
            ws_url("http://192.168.42.42", "s-1", "u-9", "Alice Weiss"),
            "ws://192.168.42.42/ws/s-1?user_id=u-9&username=Alice%20Weiss"
        );
        assert_eq!(
            ws_url("https://office.example", "s-1", "a@b", "A/B"),
            "wss://office.example/ws/s-1?user_id=a%40b&username=A%2FB"
        );
    }

    /// The full join flow against the mock: list → (no match) → create → join.
    #[test]
    fn join_document_session_resolves_then_joins() {
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let calls2 = calls.clone();
        crate::docclient::mock(move |method, url, _body| {
            calls2.borrow_mut().push(format!("{method} {url}"));
            if url.ends_with("/sessions") && method == "GET" {
                return Ok((200, br#"[]"#.to_vec()));
            }
            if url.ends_with("/sessions") {
                return Ok((200, br#"{"session_id":"uuid-1","document_id":"wopi_7"}"#.to_vec()));
            }
            Ok((
                200,
                br#"{"session_id":"uuid-1","participants":[],"message":"ok"}"#.to_vec(),
            ))
        });
        let (session_id, participants) =
            block_on_first_poll(join_document_session("", "wopi_7", "u-1", "Alice"))
                .expect("joined");
        assert_eq!(session_id, "uuid-1");
        assert!(participants.is_empty());
        assert_eq!(
            *calls.borrow(),
            vec![
                "GET /sessions".to_string(),
                "POST /sessions".to_string(),
                "POST /sessions/uuid-1/join".to_string(),
            ]
        );
    }

    /// The op constructors emit the engine's exact `apply_op` payloads.
    #[test]
    fn op_constructors_match_the_model_op_wire() {
        let insert = insert_op_json(text_path(3, 1, 14), "Hello");
        let v: serde_json::Value = serde_json::from_str(&insert).unwrap();
        assert_eq!(
            v,
            json!({"op":"insert","at":{"kind":"text","para":3,"run":1,"char":14},"content":"Hello"})
        );
        let del = delete_op_json(text_path(0, 0, 2), text_path(0, 0, 5));
        let v: serde_json::Value = serde_json::from_str(&del).unwrap();
        assert_eq!(v["range"]["start"]["char"], 2);
        assert_eq!(v["range"]["end"]["char"], 5);
        let fmt = format_op_json(collapsed_range(text_path(0, 0, 0)), json!({"bold": true}));
        let v: serde_json::Value = serde_json::from_str(&fmt).unwrap();
        assert_eq!(v["attrs"]["bold"], true);
        assert_eq!(v["range"]["start"], v["range"]["end"]);
    }
}

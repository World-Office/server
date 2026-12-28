//! coauthoring-service — World-Office real-time collaboration microservice
//!
//! Manages WebSocket connections, operational transforms, and
//! document lock/sync for multi-user editing sessions.
//!
//! Session metadata is persisted to SQLite via `SessionRepository`.
//! Broadcast channels (tokio::sync::broadcast) are ephemeral and
//! reconstructed at runtime — they are not persisted.

use axum::{
    Json, Router,
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    routing::{get, post},
};
use chrono::Utc;
use diamond_types::list::{ListCRDT, encoding::EncodeOptions};
use futures_util::{SinkExt, StreamExt};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

static METRICS: LazyLock<PrometheusHandle> = LazyLock::new(|| {
    PrometheusBuilder::new()
        .install_recorder()
        .expect("failed to install prometheus recorder")
});

fn describe_metrics() {
    metrics::describe_counter!(
        "connection_refused_total",
        "Total number of WebSocket connection attempts refused (session not found)"
    );
    metrics::describe_counter!(
        "unenrolled_author_ops_total",
        "Total number of ops refused because the claimed author has no enrollment in the session"
    );
    metrics::describe_gauge!(
        "sessions_active",
        "Current number of active collaboration sessions"
    );
    metrics::describe_counter!(
        "oversize_frames_total",
        "Total number of inbound WebSocket frames refused for exceeding the maximum frame size"
    );
    metrics::describe_counter!(
        "sessions_reaped_total",
        "Total number of idle collaboration sessions removed by the idle reaper"
    );
}

async fn metrics_handler() -> String {
    METRICS.render()
}

use tokio::sync::{Mutex, broadcast};

use coauthoring_service::cursor::CursorEvent;
use coauthoring_service::model_op::ModelOpEnvelope;

/// A connected editor session.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct EditorSession {
    session_id: String,
    document_id: String,
    created_at: String,
    last_activity: String,
    participants: Vec<Participant>,
}

/// A participant in a co-authoring session.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Participant {
    user_id: String,
    username: String,
    color: String,
    cursor_position: Option<CursorPos>,
    selection: Option<Selection>,
}

/// Cursor position for visual feedback.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CursorPos {
    page: u32,
    x: f64,
    y: f64,
}

/// Text selection for visual feedback.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Selection {
    page: u32,
    start: u64,
    end: u64,
}

/// An operational transform edit.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct EditOperation {
    session_id: String,
    user_id: String,
    revision: u64,
    #[serde(rename = "type")]
    op_type: String, // "insert", "delete", "format"
    position: u64,
    length: u64,
    content: Option<String>,
    timestamp: String,
}

/// A participant update event sent over WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ParticipantUpdate {
    #[serde(rename = "type")]
    event: ParticipantEvent,
    user_id: String,
    username: String,
    color: String,
    cursor_position: Option<CursorPos>,
    selection: Option<Selection>,
}

/// The event type for a participant update.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ParticipantEvent {
    Joined,
    Left,
    CursorMoved,
}

/// Initial state sent to a new WebSocket client upon connect.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct InitialState {
    crdt_bytes: Vec<u8>,
    participants: Vec<Participant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    presentation_state: Option<PresentationState>,
}

/// A comment event broadcast over WebSocket (added/updated/deleted/resolved).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommentEventData {
    #[serde(rename = "type")]
    pub event_type: String, // "added", "deleted", "resolved"
    pub comment_id: String,
    pub document_id: String,
    pub parent_id: Option<String>,
    pub author_id: String,
    pub author_name: String,
    pub text: String,
    pub resolved: bool,
    pub mentions: String,
    pub created_at: String,
}

/// A spreadsheet-level operation for real-time coauthoring.
/// Operations are broadcast to all session participants and applied
/// last-writer-wins (no CRDT — cell edits are applied optimistically).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SpreadsheetOp {
    SetCellValue {
        payload: CellValuePayload,
    },
    SetCellStyle {
        payload: CellStylePayload,
    },
    SetCellFormula {
        payload: CellValuePayload,
    },
    SheetAction {
        payload: SheetActionPayload,
    },
    InsertRow {
        sheet_name: String,
        row: u32,
        count: u32,
    },
    DeleteRow {
        sheet_name: String,
        row: u32,
        count: u32,
    },
    InsertColumn {
        sheet_name: String,
        col: u32,
        count: u32,
    },
    DeleteColumn {
        sheet_name: String,
        col: u32,
        count: u32,
    },
    MergeCells {
        sheet_name: String,
        range: String,
    },
    UnmergeCells {
        sheet_name: String,
        range: String,
    },
}

/// PDF annotation collaboration operation (relayed as-is, no server-side state).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PdfAnnotationOp {
    AddAnnotation {
        payload: PdfAnnotationPayload,
    },
    RemoveAnnotation {
        annotation_id: String,
    },
    ModifyAnnotation {
        annotation_id: String,
        changes: serde_json::Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfAnnotationPayload {
    pub id: String,
    pub page: u32,
    #[serde(rename = "type")]
    pub annotation_type: String,
    pub x: f64,
    pub y: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Visio diagram collaboration operation (relayed as-is, no server-side state).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum VisioDiagramOp {
    ShapeAdd {
        shape_id: String,
        shape_data: String,
    },
    ShapeDelete {
        shape_id: String,
    },
    ShapeModify {
        shape_id: String,
        changes: serde_json::Value,
    },
    ShapeMove {
        shape_id: String,
        x: f64,
        y: f64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellValuePayload {
    pub sheet_name: String,
    pub cell: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CellStylePayload {
    pub sheet_name: String,
    pub cell: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetActionPayload {
    pub action: String,
    pub sheet_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
}

/// A presentation-level shape operation for real-time coauthoring.
/// Operations are broadcast to all session participants and applied
/// last-writer-wins (no CRDT merge — shapes are ID-based).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PresentationOp {
    ShapeAdd {
        slide_index: u32,
        shape: ShapePayload,
    },
    ShapeDelete {
        slide_index: u32,
        shape_id: String,
    },
    ShapeModify {
        slide_index: u32,
        shape_id: String,
        properties: serde_json::Value,
    },
    ShapeMove {
        slide_index: u32,
        shape_id: String,
        x: f64,
        y: f64,
    },
    SlideAdd {
        after_index: u32,
    },
    SlideDelete {
        slide_index: u32,
    },
    SlideReorder {
        from_index: u32,
        to_index: u32,
    },
}

/// Payload for a shape being added or updated in a presentation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShapePayload {
    pub id: String,
    #[serde(rename = "type")]
    pub shape_type: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    pub z_index: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_src: Option<String>,
}

/// The top-level WebSocket message enum.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WsMessage {
    Edit {
        operation: EditOperation,
    },
    ParticipantUpdate {
        update: ParticipantUpdate,
    },
    InitialStateMsg {
        state: InitialState,
    },
    CommentEvent {
        data: CommentEventData,
    },
    PresentationOp {
        session_id: String,
        user_id: String,
        operation: PresentationOp,
    },
    SpreadsheetOp {
        session_id: String,
        user_id: String,
        operation: SpreadsheetOp,
    },
    PdfAnnotationOp {
        session_id: String,
        user_id: String,
        operation: PdfAnnotationOp,
    },
    VisioDiagramOp {
        session_id: String,
        user_id: String,
        operation: VisioDiagramOp,
    },
    /// Document operations using ModelOp format (new path-addressed mutation engine).
    /// Used by CanvasEditor — wraps a ModelOpEnvelope with session/user metadata.
    DocumentOp {
        envelope: ModelOpEnvelope,
    },
    /// Cursor/selection update from a user. The server re-broadcasts to all
    /// other participants so they can render remote cursors.
    CursorUpdate {
        event: CursorEvent,
    },
}

/// A collaborative document backed by diamond-types CRDT.
///
/// Each session has one `Document`. Multiple clients (agents) can insert
/// and delete text concurrently; diamond-types resolves conflicts
/// automatically so all replicas converge to the same content.
struct Document {
    crdt: ListCRDT,
    /// Tracks the next agent ID index for new participants.
    agent_counter: u32,
    /// Maps user_id -> diamond-types AgentId.
    agent_map: HashMap<String, u32>,
}

#[allow(dead_code)]
impl Document {
    /// Create a new empty collaborative document.
    fn new() -> Self {
        Self {
            crdt: ListCRDT::new(),
            agent_counter: 0,
            agent_map: HashMap::new(),
        }
    }

    /// Register a user as an agent in this document.
    /// Returns the diamond-types `AgentId` assigned to this user.
    fn register_agent(&mut self, user_id: &str) -> u32 {
        if let Some(&id) = self.agent_map.get(user_id) {
            return id;
        }
        let id = self.crdt.get_or_create_agent_id(user_id);
        self.agent_map.insert(user_id.to_string(), id);
        self.agent_counter = self.agent_counter.max(id + 1);
        id
    }

    /// Apply an `EditOperation` to this document.
    ///
    /// - `"insert"`: inserts `content` at `position`
    /// - `"delete"`: deletes `length` characters starting at `position`
    /// - `"format"`: ignored in plain-text v1 (no-op)
    ///
    /// Returns `Ok(())` on success, or an error description on failure.
    fn apply_edit(&mut self, op: &EditOperation) -> Result<(), String> {
        let agent = self.register_agent(&op.user_id);

        match op.op_type.as_str() {
            "insert" => {
                let content = op.content.as_deref().unwrap_or("");
                let pos = op.position as usize;
                self.crdt.insert(agent, pos, content);
                Ok(())
            }
            "delete" => {
                let start = op.position as usize;
                let end = start + op.length as usize;
                self.crdt.delete(agent, start..end);
                Ok(())
            }
            "format" => {
                // Plain text v1 — formatting ops are no-ops
                Ok(())
            }
            other => Err(format!("unknown op_type: {other}")),
        }
    }

    /// Get the current text content of the document.
    fn text(&self) -> String {
        self.crdt.branch.content().to_string()
    }

    /// Merge another document's history into this one (replication).
    ///
    /// Uses binary encoding to properly transfer operations between
    /// independent CRDT replicas with different local time spaces.
    fn merge_from(&mut self, other: &Document) {
        let encoded = other.crdt.oplog.encode(EncodeOptions::default());
        self.crdt.oplog.decode_and_add(&encoded).unwrap();
        // Update the branch to include the newly merged operations
        let version = self.crdt.oplog.local_version_ref().to_vec();
        self.crdt.branch.merge(&self.crdt.oplog, &version);
    }
}

/// In-memory presentation state for shape-level coauthoring.
/// Used for late-joining participants to receive current state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PresentationState {
    pub slides: Vec<SlideState>,
}

/// A single slide in a presentation's collaborative state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SlideState {
    /// Shape map: shape_id -> JSON value with all properties.
    pub shapes: HashMap<String, serde_json::Value>,
    /// Ordered shape IDs for z-order rendering.
    pub shape_order: Vec<String>,
}

/// SQLite-backed session repository for co-authoring sessions.
struct SessionRepository {
    conn: Connection,
}

#[allow(dead_code)]
impl SessionRepository {
    /// Create a new repository backed by an in-memory database.
    fn new_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        let repo = Self { conn };
        repo.init_table()?;
        Ok(repo)
    }

    /// Create a new repository backed by a file database.
    fn new_file(path: &str) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(path)?;
        let repo = Self { conn };
        repo.init_table()?;
        Ok(repo)
    }

    /// Create the editor_sessions table if it does not exist.
    fn init_table(&self) -> Result<(), rusqlite::Error> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS editor_sessions (
                id              TEXT PRIMARY KEY,
                document_id     TEXT NOT NULL,
                created_at      TEXT NOT NULL,
                last_activity   TEXT NOT NULL,
                participants    TEXT NOT NULL DEFAULT '[]'
            );",
        )?;
        Ok(())
    }

    /// Insert a new session into the database.
    fn insert(&self, session: &EditorSession) -> Result<(), rusqlite::Error> {
        let participants_json =
            serde_json::to_string(&session.participants).unwrap_or_else(|_| "[]".to_string());
        self.conn.execute(
            "INSERT INTO editor_sessions (id, document_id, created_at, last_activity, participants)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                session.session_id,
                session.document_id,
                session.created_at,
                session.last_activity,
                participants_json,
            ],
        )?;
        Ok(())
    }

    /// Get a session by ID.
    fn get(&self, id: &str) -> Result<Option<EditorSession>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, document_id, created_at, last_activity, participants
             FROM editor_sessions WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(row) => Ok(Some(Self::row_to_session(row)?)),
            None => Ok(None),
        }
    }

    /// List all sessions.
    fn get_all(&self) -> Result<Vec<EditorSession>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, document_id, created_at, last_activity, participants
             FROM editor_sessions",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Self::row_to_session(row).expect("failed to read session row"))
        })?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    /// Update a session (e.g., after a participant joins).
    fn update(&self, session: &EditorSession) -> Result<bool, rusqlite::Error> {
        let participants_json =
            serde_json::to_string(&session.participants).unwrap_or_else(|_| "[]".to_string());
        let count = self.conn.execute(
            "UPDATE editor_sessions SET last_activity = ?1, participants = ?2 WHERE id = ?3",
            params![session.last_activity, participants_json, session.session_id],
        )?;
        Ok(count > 0)
    }

    /// Delete a session by ID.
    fn delete(&self, id: &str) -> Result<bool, rusqlite::Error> {
        let count = self
            .conn
            .execute("DELETE FROM editor_sessions WHERE id = ?1", params![id])?;
        Ok(count > 0)
    }

    fn row_to_session(row: &rusqlite::Row<'_>) -> Result<EditorSession, rusqlite::Error> {
        let participants_str: String = row.get(4)?;
        let participants: Vec<Participant> =
            serde_json::from_str(&participants_str).unwrap_or_default();
        Ok(EditorSession {
            session_id: row.get(0)?,
            document_id: row.get(1)?,
            created_at: row.get(2)?,
            last_activity: row.get(3)?,
            participants,
        })
    }
}

/// Application state.
#[derive(Clone)]
struct AppState {
    sessions: Arc<Mutex<SessionRepository>>,
    /// Broadcast channels per session for real-time edits (ephemeral, not persisted).
    edit_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Broadcast channels per session for presence updates (joined/left/cursor).
    presence_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Collaborative documents per session, backed by diamond-types CRDT.
    documents: Arc<Mutex<HashMap<String, Document>>>,
    /// In-memory presentation state per session for shape-level coauthoring.
    presentation_state: Arc<Mutex<HashMap<String, PresentationState>>>,
    /// Broadcast channels per session for presentation operations (shape add/delete/modify).
    presentation_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Broadcast channels per session for spreadsheet operations.
    spreadsheet_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Broadcast channels per session for PDF annotation operations.
    pdf_annotation_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Broadcast channels per session for Visio diagram operations.
    visio_diagram_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Broadcast channels per session for DocumentOp (ModelOp) operations.
    document_op_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Per-session cursor trackers for remote cursor/selection sharing.
    cursor_trackers: Arc<Mutex<HashMap<String, coauthoring_service::cursor::CursorTracker>>>,
    /// Broadcast channels per session for cursor updates.
    cursor_channels: Arc<Mutex<HashMap<String, broadcast::Sender<String>>>>,
    /// Live WS enrollments per session: session_id -> user_id -> open
    /// connection count. Backs roster persistence on WS connect
    /// (#coa-ws-join-not-persisted): the roster entry lives while at least
    /// one connection for the user is open and is removed on the last
    /// disconnect, and backs unenrolled-author enforcement
    /// (#coa-spoof-unjoined-author) via the persisted roster.
    ws_enrollments: Arc<Mutex<HashMap<String, HashMap<String, usize>>>>,
    /// Per-session op-log of every `document_op` envelope the session has
    /// broadcast, in arrival (causal) order — the store behind
    /// `GET /sessions/{id}/ops?since=` (#coa-ops-http-route-missing). Ephemeral
    /// like the channels; reaped with the session.
    document_op_logs: Arc<Mutex<HashMap<String, coauthoring_service::document::Document>>>,
    /// Resource caps and lifecycle settings (#coa-oversize-no-limit,
    /// #coa-no-gc). Env-configurable in `main()`, injectable in tests.
    config: ServiceConfig,
}

/// Default maximum inbound WS text frame size: 256 KiB (#coa-oversize-no-limit).
/// Editor ops are tiny (hundreds of bytes); this leaves generous room for
/// pasted paragraphs without letting a single frame balloon the CRDT or the
/// broadcast fan-out.
const DEFAULT_MAX_FRAME_BYTES: usize = 256 * 1024;
/// Default idle TTL before a session with NO live connections is reaped
/// (#coa-no-gc): 24 hours.
const DEFAULT_SESSION_IDLE_TTL_SECS: u64 = 24 * 60 * 60;
/// Env var overriding [`DEFAULT_MAX_FRAME_BYTES`] (bytes).
const MAX_FRAME_BYTES_ENV: &str = "COAUTHORING_MAX_FRAME_BYTES";
/// Env var overriding [`DEFAULT_SESSION_IDLE_TTL_SECS`] (seconds).
const SESSION_IDLE_TTL_ENV: &str = "COAUTHORING_SESSION_IDLE_TTL_SECS";

/// Resource caps and lifecycle settings, read once at startup.
#[derive(Clone, Copy, Debug)]
struct ServiceConfig {
    /// Maximum accepted inbound WS text frame size in bytes. A larger frame
    /// gets an error frame back and is neither applied nor broadcast; the
    /// connection and the session survive.
    max_frame_bytes: usize,
    /// A session with no live WebSocket connection whose last activity is
    /// older than this is removed (row, CRDT, channels, op-log) by the sweep.
    session_idle_ttl: Duration,
}

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            session_idle_ttl: Duration::from_secs(DEFAULT_SESSION_IDLE_TTL_SECS),
        }
    }
}

impl ServiceConfig {
    /// Read the overrides from the environment, exactly like the other
    /// settings (`SERVICE_HOST`, `SERVICE_PORT`, `DATABASE_PATH`): a missing
    /// or unparsable value falls back to the default; the fallback is logged.
    fn from_env() -> Self {
        let max_frame_bytes = match std::env::var(MAX_FRAME_BYTES_ENV) {
            Ok(raw) => match raw.trim().parse::<usize>() {
                Ok(n) if n > 0 => n,
                other => {
                    tracing::warn!(
                        env = MAX_FRAME_BYTES_ENV,
                        value = %raw,
                        parsed = ?other,
                        "ignoring invalid value, using default"
                    );
                    DEFAULT_MAX_FRAME_BYTES
                }
            },
            Err(_) => DEFAULT_MAX_FRAME_BYTES,
        };
        let session_idle_ttl = match std::env::var(SESSION_IDLE_TTL_ENV) {
            Ok(raw) => match raw.trim().parse::<u64>() {
                Ok(secs) => Duration::from_secs(secs),
                Err(e) => {
                    tracing::warn!(
                        env = SESSION_IDLE_TTL_ENV,
                        value = %raw,
                        error = %e,
                        "ignoring invalid value, using default"
                    );
                    Duration::from_secs(DEFAULT_SESSION_IDLE_TTL_SECS)
                }
            },
            Err(_) => Duration::from_secs(DEFAULT_SESSION_IDLE_TTL_SECS),
        };
        Self {
            max_frame_bytes,
            session_idle_ttl,
        }
    }

    /// How often the idle sweep runs: four sweeps per TTL, at least once a
    /// second, so a reaped session is at most ~1.25 TTL idle.
    fn sweep_interval(&self) -> Duration {
        (self.session_idle_ttl / 4).max(Duration::from_secs(1))
    }
}

/// Health check response.
#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
}

/// Create session request.
#[derive(Deserialize)]
struct CreateSessionRequest {
    document_id: String,
}

/// Create session response.
#[derive(Serialize)]
struct CreateSessionResponse {
    session_id: String,
    document_id: String,
    message: String,
}

/// Join session request.
#[derive(Deserialize)]
struct JoinSessionRequest {
    user_id: String,
    username: String,
}

/// Join session response.
#[derive(Serialize)]
struct JoinSessionResponse {
    session_id: String,
    participants: Vec<Participant>,
    message: String,
}

/// Error response.
#[derive(Serialize)]
struct ErrorResponse {
    error: String,
    code: u16,
}

/// Preset editor colors for participant differentiation.
const EDITOR_COLORS: &[&str] = &[
    "#E74C3C", "#3498DB", "#2ECC71", "#F39C12", "#9B59B6", "#1ABC9C", "#E67E22", "#34495E",
];

/// POST /sessions — create a new co-authoring session.
async fn create_session(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CreateSessionRequest>,
) -> Result<Json<CreateSessionResponse>, (StatusCode, Json<ErrorResponse>)> {
    if payload.document_id.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "document_id is required".into(),
                code: 400,
            }),
        ));
    }

    let session_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let session = EditorSession {
        session_id: session_id.clone(),
        document_id: payload.document_id.clone(),
        created_at: now.clone(),
        last_activity: now.clone(),
        participants: Vec::new(),
    };

    // Persist session to SQLite
    {
        let repo = state.sessions.lock().await;
        repo.insert(&session).map_err(|e| {
            tracing::error!(error = %e, "failed to insert session");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "Failed to create session".into(),
                    code: 500,
                }),
            )
        })?;
    }

    // Create ephemeral broadcast channel for this session
    let (tx, _) = broadcast::channel::<String>(256);
    {
        let mut channels = state.edit_channels.lock().await;
        channels.insert(session_id.clone(), tx);
    }

    // Create ephemeral presence broadcast channel for this session
    let (presence_tx, _) = broadcast::channel::<String>(256);
    {
        let mut presence = state.presence_channels.lock().await;
        presence.insert(session_id.clone(), presence_tx);
    }

    // Create collaborative document for this session
    {
        let mut docs = state.documents.lock().await;
        docs.insert(session_id.clone(), Document::new());
    }

    // Create ephemeral presentation broadcast channel for this session
    let (presentation_tx, _) = broadcast::channel::<String>(256);
    {
        let mut pchannels = state.presentation_channels.lock().await;
        pchannels.insert(session_id.clone(), presentation_tx);
    }

    // Create ephemeral spreadsheet broadcast channel for this session
    let (spreadsheet_tx, _) = broadcast::channel::<String>(256);
    {
        let mut schannels = state.spreadsheet_channels.lock().await;
        schannels.insert(session_id.clone(), spreadsheet_tx);
    }

    // Create ephemeral PDF annotation broadcast channel for this session
    let (pdf_annotation_tx, _) = broadcast::channel::<String>(256);
    {
        let mut pachannels = state.pdf_annotation_channels.lock().await;
        pachannels.insert(session_id.clone(), pdf_annotation_tx);
    }

    // Create ephemeral Visio diagram broadcast channel for this session
    let (visio_diagram_tx, _) = broadcast::channel::<String>(256);
    {
        let mut vdchannels = state.visio_diagram_channels.lock().await;
        vdchannels.insert(session_id.clone(), visio_diagram_tx);
    }

    // Create ephemeral DocumentOp broadcast channel for this session
    let (document_op_tx, _) = broadcast::channel::<String>(256);
    {
        let mut dochannels = state.document_op_channels.lock().await;
        dochannels.insert(session_id.clone(), document_op_tx);
    }

    // Op-log for the catch-up route (#coa-ops-http-route-missing): every
    // `document_op` this session broadcasts is appended here, in order.
    {
        let mut logs = state.document_op_logs.lock().await;
        logs.insert(
            session_id.clone(),
            coauthoring_service::document::Document::new(),
        );
    }

    metrics::gauge!("sessions_active").set(1.0);

    // Initialize cursor tracker for this session
    {
        let mut trackers = state.cursor_trackers.lock().await;
        trackers.insert(
            session_id.clone(),
            coauthoring_service::cursor::CursorTracker::new(),
        );
    }

    // Create ephemeral cursor broadcast channel for this session
    let (cursor_tx, _) = broadcast::channel::<String>(256);
    {
        let mut cchannels = state.cursor_channels.lock().await;
        cchannels.insert(session_id.clone(), cursor_tx);
    }

    // Initialize presentation state (will be populated as operations arrive)
    {
        let mut pstate = state.presentation_state.lock().await;
        pstate.insert(session_id.clone(), PresentationState::default());
    }

    tracing::info!(
        session_id = %session_id,
        document_id = %payload.document_id,
        "co-authoring session created"
    );

    Ok(Json(CreateSessionResponse {
        session_id,
        document_id: payload.document_id,
        message: "Session created. Connect via WebSocket at /ws/{session_id}.".into(),
    }))
}

/// POST /sessions/{id}/join — join an existing session.
async fn join_session(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    Json(payload): Json<JoinSessionRequest>,
) -> Result<Json<JoinSessionResponse>, (StatusCode, Json<ErrorResponse>)> {
    let mut session = {
        let repo = state.sessions.lock().await;
        repo.get(&session_id)
            .map_err(|e| {
                tracing::error!(error = %e, "database error getting session");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: "Internal server error".into(),
                        code: 500,
                    }),
                )
            })?
            .ok_or_else(|| {
                (
                    StatusCode::NOT_FOUND,
                    Json(ErrorResponse {
                        error: format!("Session {} not found", session_id),
                        code: 404,
                    }),
                )
            })?
    };

    let color_index = session.participants.len() % EDITOR_COLORS.len();
    let username = payload.username.clone();
    let participant = Participant {
        user_id: payload.user_id,
        username: payload.username,
        color: EDITOR_COLORS[color_index].to_string(),
        cursor_position: None,
        selection: None,
    };

    session.participants.push(participant.clone());
    session.last_activity = Utc::now().to_rfc3339();
    let participants = session.participants.clone();

    // Persist updated session
    {
        let repo = state.sessions.lock().await;
        repo.update(&session).map_err(|e| {
            tracing::error!(error = %e, "failed to update session");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "Failed to update session".into(),
                    code: 500,
                }),
            )
        })?;
    }

    tracing::info!(
        session_id = %session_id,
        username = %username,
        "participant joined session"
    );

    Ok(Json(JoinSessionResponse {
        session_id,
        participants,
        message: "Joined session successfully.".into(),
    }))
}

/// GET /sessions/{id} — get session info.
async fn get_session(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Result<Json<EditorSession>, (StatusCode, Json<ErrorResponse>)> {
    let repo = state.sessions.lock().await;

    match repo.get(&session_id) {
        Ok(Some(session)) => Ok(Json(session)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: format!("Session {} not found", session_id),
                code: 404,
            }),
        )),
        Err(e) => {
            tracing::error!(error = %e, "database error getting session");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "Internal server error".into(),
                    code: 500,
                }),
            ))
        }
    }
}

/// GET /sessions/{id}/ops?since={rev} — the catch-up fetch.
///
/// FIX(#coa-ops-http-route-missing): the shell client's `fetch_ops_since` /
/// `converge_once` (core/crates/wo-editor-shell/src/coedit.rs) build exactly
/// this URL, but the service never routed it (404). It now serves the
/// session's `document_op` log — the ops the client is missing, in the
/// service's arrival (causal) order:
///
/// * `since=0` → the whole log (a watermark of 0 means "nothing seen yet";
///   same contract as `ReplayRequest::from_revision(0)` — NOT the lossy
///   `Document::ops_since(0)`, see #coa-since-zero-skips-rev-0).
/// * `since≥1` → the strict suffix: every envelope with `revision > since`
///   from ANY user (`Document::ops_since`; a client passing `since=r` already
///   has `r`). Revisions are per-user, so the client's `(user_id, revision)`
///   receipts dedup what it also received live.
///
/// Body: a bare Json array of envelopes (flattened op fields at the top
/// level, exactly the `document_op` wire shape the broadcasts carry), `[]`
/// when nothing is missing. 404 when the session does not exist (never
/// created, or reaped by the idle sweep); 400 when `since` is missing or not
/// a revision number.
async fn get_session_ops(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    axum::extract::Query(params): axum::extract::Query<HashMap<String, String>>,
) -> Result<Json<Vec<ModelOpEnvelope>>, (StatusCode, Json<ErrorResponse>)> {
    let since = match params.get("since").map(|s| s.trim()) {
        Some(raw) => match raw.parse::<u64>() {
            Ok(rev) => rev,
            Err(e) => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(ErrorResponse {
                        error: format!("since must be a revision number, got \"{raw}\": {e}"),
                        code: 400,
                    }),
                ));
            }
        },
        None => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "since is required (?since=<revision>; ops with revision > since are returned, since=0 returns the whole log)".into(),
                    code: 400,
                }),
            ));
        }
    };

    // Same not-found semantics as get_session / join_session.
    {
        let repo = state.sessions.lock().await;
        match repo.get(&session_id) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Err((
                    StatusCode::NOT_FOUND,
                    Json(ErrorResponse {
                        error: format!("Session {session_id} not found"),
                        code: 404,
                    }),
                ));
            }
            Err(e) => {
                tracing::error!(error = %e, "database error getting session");
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: "Internal server error".into(),
                        code: 500,
                    }),
                ));
            }
        }
    }

    let logs = state.document_op_logs.lock().await;
    let ops: Vec<ModelOpEnvelope> = match logs.get(&session_id) {
        Some(log) if since == 0 => log.ops().to_vec(),
        Some(log) => log.ops_since(since).into_iter().cloned().collect(),
        None => Vec::new(),
    };
    Ok(Json(ops))
}

/// GET /sessions — list all active sessions.
async fn list_sessions(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<EditorSession>>, (StatusCode, Json<ErrorResponse>)> {
    let repo = state.sessions.lock().await;

    match repo.get_all() {
        Ok(all) => Ok(Json(all)),
        Err(e) => {
            tracing::error!(error = %e, "database error listing sessions");
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: "Internal server error".into(),
                    code: 500,
                }),
            ))
        }
    }
}

/// FIX(#coa-no-gc): one idle-sweep pass. Removes every session that has NO
/// live WebSocket connection AND whose last activity is older than
/// `config.session_idle_ttl`. Returns the number of sessions reaped.
///
/// Liveness is `ws_enrollments` — the per-(session, user) connection refcount
/// `enroll_ws_participant`/`release_ws_participant` maintain — so a session
/// with any open socket is never a candidate, whatever its `last_activity`
/// says. Idleness is the persisted `last_activity` (touched by create, join,
/// enroll and the last disconnect). `main()` runs this every
/// [`ServiceConfig::sweep_interval`]; tests call it directly with an
/// injected TTL and a backdated `last_activity`.
async fn sweep_idle_sessions(state: &Arc<AppState>) -> usize {
    let ttl = state.config.session_idle_ttl;
    let now = Utc::now();

    // Snapshot the live set first (ws_enrollments is always locked before
    // `sessions`, never the other way round).
    let live: std::collections::HashSet<String> =
        state.ws_enrollments.lock().await.keys().cloned().collect();

    let stale: Vec<String> = {
        let repo = state.sessions.lock().await;
        match repo.get_all() {
            Ok(all) => all
                .into_iter()
                .filter(|s| !live.contains(&s.session_id) && session_is_idle(s, now, ttl))
                .map(|s| s.session_id)
                .collect(),
            Err(e) => {
                tracing::error!(error = %e, "idle sweep: cannot list sessions");
                Vec::new()
            }
        }
    };

    let mut reaped = 0usize;
    for session_id in &stale {
        if reap_session(state, session_id).await {
            metrics::counter!("sessions_reaped_total").increment(1);
            reaped += 1;
        }
    }
    if reaped > 0 {
        let remaining = state
            .sessions
            .lock()
            .await
            .get_all()
            .map(|all| all.len())
            .unwrap_or(0);
        metrics::gauge!("sessions_active").set(remaining as f64);
    }
    reaped
}

/// Idle = `last_activity` older than `ttl`. An unreadable timestamp is never
/// idle (fail safe: no state is destroyed on a parse hiccup).
fn session_is_idle(session: &EditorSession, now: chrono::DateTime<Utc>, ttl: Duration) -> bool {
    match chrono::DateTime::parse_from_rfc3339(&session.last_activity) {
        Ok(last) => {
            let idle_for = now.signed_duration_since(last.with_timezone(&Utc));
            idle_for > chrono::Duration::from_std(ttl).unwrap_or(chrono::Duration::MAX)
        }
        Err(_) => false,
    }
}

/// Remove one session: the SQLite row and every in-memory structure
/// `create_session` allocated. Serialized against enrollment by holding the
/// `ws_enrollments` lock: a connection arriving mid-reap waits here, then
/// finds no row in `enroll_ws_participant` and gets the same clean "Session
/// not found" error frame as any unknown session. Returns false (and leaves
/// everything in place) if the session is live or the row cannot be deleted.
async fn reap_session(state: &Arc<AppState>, session_id: &str) -> bool {
    let live = state.ws_enrollments.lock().await;
    if live.contains_key(session_id) {
        tracing::info!(session_id = %session_id, "idle sweep: session went live, keeping it");
        return false;
    }

    {
        let repo = state.sessions.lock().await;
        match repo.delete(session_id) {
            Ok(_) => {}
            Err(e) => {
                tracing::error!(session_id = %session_id, error = %e, "idle sweep: delete failed, keeping session");
                return false;
            }
        }
    }

    state.edit_channels.lock().await.remove(session_id);
    state.presence_channels.lock().await.remove(session_id);
    state.documents.lock().await.remove(session_id);
    state.presentation_state.lock().await.remove(session_id);
    state.presentation_channels.lock().await.remove(session_id);
    state.spreadsheet_channels.lock().await.remove(session_id);
    state
        .pdf_annotation_channels
        .lock()
        .await
        .remove(session_id);
    state.visio_diagram_channels.lock().await.remove(session_id);
    state.document_op_channels.lock().await.remove(session_id);
    state.document_op_logs.lock().await.remove(session_id);
    state.cursor_trackers.lock().await.remove(session_id);
    state.cursor_channels.lock().await.remove(session_id);

    tracing::info!(session_id = %session_id, "idle session reaped");
    true
}

/// GET /ws/{session_id} — WebSocket upgrade for real-time editing.
async fn ws_upgrade(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> impl axum::response::IntoResponse {
    let user_id = params
        .get("user_id")
        .cloned()
        .unwrap_or_else(|| "anonymous".to_string());
    let username = params
        .get("username")
        .cloned()
        .unwrap_or_else(|| "Anonymous".to_string());
    ws.on_upgrade(move |socket| handle_ws(socket, state, session_id, user_id, username))
}

/// Monotonic server-side counter for per-connection identities
/// (#coa-spoof-same-user-id). Unique within the process lifetime, which is
/// all a self-echo filter needs.
static WS_CONN_SEQ: AtomicU64 = AtomicU64::new(0);

/// ADDITIVE WIRE FIELD (#coa-spoof-same-user-id): stamp every outbound frame
/// with the receiving connection's server-issued `conn_id`.
///
/// `user_id` remains the roster identity and no existing field is removed or
/// renamed — old clients keep parsing every frame unchanged. What the stamp
/// buys: two sockets claiming the SAME user_id no longer receive
/// byte-identical frames, so a client can filter self-echo PER CONNECTION
/// (drop frames whose `conn_id` equals its own) without swallowing its twin's
/// legitimate ops.
fn stamp_conn_id(frame: &str, conn_id: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(frame) {
        Ok(mut v) => match v.as_object_mut() {
            Some(obj) => {
                obj.insert(
                    "conn_id".to_string(),
                    serde_json::Value::String(conn_id.to_string()),
                );
                v.to_string()
            }
            // Non-object JSON (never produced by this service): pass through.
            None => frame.to_string(),
        },
        Err(_) => frame.to_string(),
    }
}

/// Error frame sent to the SENDER of an op whose claimed author has no
/// enrollment in the session (#coa-spoof-unjoined-author). Never broadcast.
#[derive(Serialize)]
struct UnenrolledAuthorFrame<'a> {
    error: &'static str,
    reason: String,
    session_id: &'a str,
    user_id: &'a str,
}

/// FIX(#coa-spoof-unjoined-author): refuse a frame whose claimed author is
/// not enrolled in the session. Replies to the sending connection with an
/// error frame naming the reason; the op is NOT applied and NOT broadcast,
/// nothing panics, other participants are unaffected.
fn refuse_unenrolled_author(
    reply_tx: Option<&tokio::sync::mpsc::Sender<String>>,
    session_id: &str,
    author: &str,
) {
    metrics::counter!("unenrolled_author_ops_total").increment(1);
    tracing::warn!(
        session_id = %session_id,
        user_id = %author,
        "refusing op from unenrolled author"
    );
    let frame = UnenrolledAuthorFrame {
        error: "unenrolled author",
        reason: format!(
            "op refused: author \"{author}\" has no enrollment in session {session_id}; not applied, not broadcast"
        ),
        session_id,
        user_id: author,
    };
    if let Some(reply) = reply_tx
        && let Ok(json) = serde_json::to_string(&frame)
    {
        // try_send: the dispatch loop must never block on a slow sender.
        let _ = reply.try_send(json);
    }
}

/// Error frame sent to the SENDER of a frame larger than
/// `config.max_frame_bytes` (#coa-oversize-no-limit). Never applied, never
/// broadcast; the connection stays open.
#[derive(Serialize)]
struct OversizeFrame<'a> {
    error: &'static str,
    reason: String,
    session_id: &'a str,
    size_bytes: usize,
    max_frame_bytes: usize,
}

/// FIX(#coa-oversize-no-limit): refuse an oversized frame. Replies to the
/// sending connection with an error frame naming the cap; the frame is not
/// parsed, not applied and not broadcast — the CRDT, every other
/// participant and the session are untouched, and later (smaller) frames
/// from the same socket still flow.
fn refuse_oversize_frame(
    reply_tx: Option<&tokio::sync::mpsc::Sender<String>>,
    session_id: &str,
    size_bytes: usize,
    max_frame_bytes: usize,
) {
    metrics::counter!("oversize_frames_total").increment(1);
    tracing::warn!(
        session_id = %session_id,
        size_bytes,
        max_frame_bytes,
        "refusing oversized frame"
    );
    let frame = OversizeFrame {
        error: "frame too large",
        reason: format!(
            "frame refused: {size_bytes} bytes exceeds the maximum frame size of {max_frame_bytes} bytes; not applied, not broadcast"
        ),
        session_id,
        size_bytes,
        max_frame_bytes,
    };
    if let Some(reply) = reply_tx
        && let Ok(json) = serde_json::to_string(&frame)
    {
        // try_send: the dispatch loop must never block on a slow sender.
        let _ = reply.try_send(json);
    }
}

/// The identity a frame CLAIMS for its author, if it carries one. Used for
/// roster enforcement (#coa-spoof-unjoined-author): the claimed author must
/// have an enrollment in the session, no matter which socket forwards the
/// frame. `InitialStateMsg` carries no author and is never sent by clients.
fn frame_author(msg: &WsMessage) -> Option<&str> {
    match msg {
        WsMessage::Edit { operation } => Some(&operation.user_id),
        WsMessage::ParticipantUpdate { update } => Some(&update.user_id),
        WsMessage::CommentEvent { data } => Some(&data.author_id),
        WsMessage::PresentationOp { user_id, .. }
        | WsMessage::SpreadsheetOp { user_id, .. }
        | WsMessage::PdfAnnotationOp { user_id, .. }
        | WsMessage::VisioDiagramOp { user_id, .. } => Some(user_id),
        WsMessage::DocumentOp { envelope } => Some(&envelope.user_id),
        WsMessage::CursorUpdate { event } => Some(&event.user_id),
        WsMessage::InitialStateMsg { .. } => None,
    }
}

/// True when `user_id` has an enrollment in the session's PERSISTED roster.
/// WS connects enroll (see `enroll_ws_participant`), POST /join does too, so
/// every legitimate author passes; a never-joined identity does not.
async fn author_enrolled(state: &Arc<AppState>, session_id: &str, user_id: &str) -> bool {
    let repo = state.sessions.lock().await;
    matches!(
        repo.get(session_id),
        Ok(Some(session)) if session.participants.iter().any(|p| p.user_id == user_id)
    )
}

/// FIX(#coa-ws-join-not-persisted): enroll a WS connection into the PERSISTED
/// roster — user_id/username from the WS query are written exactly like
/// POST /sessions/{id}/join writes them (same Participant shape, same
/// EDITOR_COLORS rotation, same last_activity touch, same `repo.update`).
///
/// Idempotent per user_id: a repeat connect (second tab, reconnect after a
/// drop) keeps the existing entry and color instead of duplicating it, and
/// bumps the live-connection count backing `release_ws_participant`. Returns
/// the participant color for presence frames.
///
/// The live-connection count is bumped FIRST — it is the idle reaper's
/// liveness signal (`sweep_idle_sessions`), so a session mid-enrollment is
/// already "live" — and undone through `release_ws_participant` when the
/// roster write fails, so a refused enrollment leaves no phantom live session.
async fn enroll_ws_participant(
    state: &Arc<AppState>,
    session_id: &str,
    user_id: &str,
    username: &str,
) -> Result<String, String> {
    {
        let mut live = state.ws_enrollments.lock().await;
        let per_user = live.entry(session_id.to_string()).or_default();
        *per_user.entry(user_id.to_string()).or_insert(0) += 1;
    }

    let repo = state.sessions.lock().await;
    let found = repo
        .get(session_id)
        .map_err(|e| format!("database error: {e}"))
        .and_then(|s| s.ok_or_else(|| format!("session {session_id} not found")));
    let mut session = match found {
        Ok(s) => s,
        Err(e) => {
            drop(repo);
            release_ws_participant(state, session_id, user_id).await;
            return Err(e);
        }
    };

    let color = match session
        .participants
        .iter_mut()
        .find(|p| p.user_id == user_id)
    {
        Some(p) => p.color.clone(),
        None => {
            let color_index = session.participants.len() % EDITOR_COLORS.len();
            let color = EDITOR_COLORS[color_index].to_string();
            session.participants.push(Participant {
                user_id: user_id.to_string(),
                username: username.to_string(),
                color: color.clone(),
                cursor_position: None,
                selection: None,
            });
            session.last_activity = Utc::now().to_rfc3339();
            color
        }
    };

    if let Err(e) = repo.update(&session) {
        drop(repo);
        release_ws_participant(state, session_id, user_id).await;
        return Err(format!("database error: {e}"));
    }

    tracing::info!(session_id = %session_id, user_id = %user_id, "participant enrolled from ws upgrade");
    Ok(color)
}

/// Mirror of `enroll_ws_participant`: when the LAST live connection for a
/// (session, user_id) pair drops, remove that user's entry from the persisted
/// roster (the disconnect is the leave). Extra live connections keep the
/// entry — a twin dropping must not unenroll the survivor.
async fn release_ws_participant(state: &Arc<AppState>, session_id: &str, user_id: &str) {
    let last = {
        let mut live = state.ws_enrollments.lock().await;
        let mut last = false;
        if let Some(per_user) = live.get_mut(session_id) {
            if let Some(count) = per_user.get_mut(user_id) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    per_user.remove(user_id);
                    last = true;
                }
            }
            if per_user.is_empty() {
                live.remove(session_id);
            }
        }
        last
    };
    if !last {
        return;
    }

    let repo = state.sessions.lock().await;
    if let Ok(Some(mut session)) = repo.get(session_id) {
        let before = session.participants.len();
        session.participants.retain(|p| p.user_id != user_id);
        if session.participants.len() != before {
            session.last_activity = Utc::now().to_rfc3339();
            if let Err(e) = repo.update(&session) {
                tracing::error!(session_id = %session_id, user_id = %user_id, error = %e, "ws roster cleanup failed");
            } else {
                tracing::info!(session_id = %session_id, user_id = %user_id, "participant roster entry released on ws disconnect");
            }
        }
    }
}

/// Handle an individual WebSocket connection.
async fn handle_ws(
    mut socket: WebSocket,
    state: Arc<AppState>,
    session_id: String,
    user_id: String,
    username: String,
) {
    let presence_rx = {
        let channels = state.presence_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let presence_rx = match presence_rx {
        Some(rx) => rx,
        None => {
            metrics::counter!("connection_refused_total").increment(1);
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let edit_rx = {
        let channels = state.edit_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let edit_rx = match edit_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let presentation_rx = {
        let channels = state.presentation_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let presentation_rx = match presentation_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let spreadsheet_rx = {
        let channels = state.spreadsheet_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let spreadsheet_rx = match spreadsheet_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let pdf_annotation_rx = {
        let channels = state.pdf_annotation_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let pdf_annotation_rx = match pdf_annotation_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let visio_diagram_rx = {
        let channels = state.visio_diagram_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let visio_diagram_rx = match visio_diagram_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let document_op_rx = {
        let channels = state.document_op_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let document_op_rx = match document_op_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    let cursor_rx = {
        let channels = state.cursor_channels.lock().await;
        channels.get(&session_id).map(|tx| tx.subscribe())
    };

    let cursor_rx = match cursor_rx {
        Some(rx) => rx,
        None => {
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    tracing::info!(session_id = %session_id, user_id = %user_id, "WebSocket connected");

    // FIX(#coa-ws-join-not-persisted): the WS upgrade IS a join — persist the
    // connection's identity into the session roster exactly like
    // POST /sessions/{id}/join does, before anything is sent. Failure here
    // means the session row is gone/unreadable: refuse like the not-found
    // paths above.
    let session_color = match enroll_ws_participant(&state, &session_id, &user_id, &username).await
    {
        Ok(color) => color,
        Err(e) => {
            metrics::counter!("connection_refused_total").increment(1);
            tracing::error!(session_id = %session_id, user_id = %user_id, error = %e, "ws enroll failed");
            let _ = socket
                .send(Message::Text(
                    format!(r#"{{"error":"Session {} not found"}}"#, session_id).into(),
                ))
                .await;
            return;
        }
    };

    // Per-connection identity (#coa-spoof-same-user-id): user_id stays the
    // roster identity, but every outbound frame of THIS socket is stamped
    // with a server-issued conn_id, so two sockets sharing one user_id no
    // longer receive byte-identical frames.
    let conn_id = format!("conn-{}", WS_CONN_SEQ.fetch_add(1, Ordering::Relaxed));

    let (mut ws_sender, mut ws_receiver) = socket.split();

    // Single mpsc channel for all outgoing WS messages
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<String>(256);

    let presence_tx = {
        let channels = state.presence_channels.lock().await;
        channels.get(&session_id).cloned()
    };

    let initial_state = {
        let doc_bytes = {
            let docs = state.documents.lock().await;
            docs.get(&session_id)
                .map(|doc| doc.crdt.oplog.encode(EncodeOptions::default()))
        };
        let repo = state.sessions.lock().await;
        let participants = repo
            .get(&session_id)
            .ok()
            .flatten()
            .map(|s| s.participants.clone())
            .unwrap_or_default();
        let pres_state = {
            let pstate = state.presentation_state.lock().await;
            pstate.get(&session_id).cloned()
        };
        WsMessage::InitialStateMsg {
            state: InitialState {
                crdt_bytes: doc_bytes.unwrap_or_default(),
                participants,
                presentation_state: pres_state,
            },
        }
    };
    if let Ok(json) = serde_json::to_string(&initial_state) {
        let _ = out_tx.try_send(json);
    }

    let joined = ParticipantUpdate {
        event: ParticipantEvent::Joined,
        user_id: user_id.clone(),
        username: username.clone(),
        color: session_color.clone(),
        cursor_position: None,
        selection: None,
    };
    if let Some(ref tx) = presence_tx
        && let Ok(json) = serde_json::to_string(&WsMessage::ParticipantUpdate { update: joined })
    {
        let _ = tx.send(json);
    }

    // Forward all outgoing messages to the WebSocket. Every frame is stamped
    // with this connection's conn_id (additive wire field, see stamp_conn_id).
    let send_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            let stamped = stamp_conn_id(&msg, &conn_id);
            if ws_sender.send(Message::Text(stamped.into())).await.is_err() {
                break;
            }
        }
    });
    drop(send_task);

    // Forward presence updates to the shared outgoing channel
    let out_tx_presence = out_tx.clone();
    let recv_presence = tokio::spawn(async move {
        let mut presence_rx = presence_rx;
        while let Ok(presence) = presence_rx.recv().await {
            let _ = out_tx_presence.send(presence).await;
        }
    });

    // Forward edit broadcasts to the shared outgoing channel
    let out_tx_edit = out_tx.clone();
    let recv_edit = tokio::spawn(async move {
        let mut edit_rx = edit_rx;
        while let Ok(text) = edit_rx.recv().await {
            let _ = out_tx_edit.send(text).await;
        }
    });

    // Forward presentation op broadcasts to the shared outgoing channel
    let out_tx_presentation = out_tx.clone();
    let recv_presentation = tokio::spawn(async move {
        let mut presentation_rx = presentation_rx;
        while let Ok(text) = presentation_rx.recv().await {
            let _ = out_tx_presentation.send(text).await;
        }
    });

    // Forward spreadsheet op broadcasts to the shared outgoing channel
    let out_tx_spreadsheet = out_tx.clone();
    let recv_spreadsheet = tokio::spawn(async move {
        let mut spreadsheet_rx = spreadsheet_rx;
        while let Ok(text) = spreadsheet_rx.recv().await {
            let _ = out_tx_spreadsheet.send(text).await;
        }
    });

    // Forward PDF annotation op broadcasts to the shared outgoing channel
    let out_tx_pdf_annotation = out_tx.clone();
    let recv_pdf_annotation = tokio::spawn(async move {
        let mut rx = pdf_annotation_rx;
        while let Ok(text) = rx.recv().await {
            let _ = out_tx_pdf_annotation.send(text).await;
        }
    });

    // Forward Visio diagram op broadcasts to the shared outgoing channel
    let out_tx_visio_diagram = out_tx.clone();
    let recv_visio_diagram = tokio::spawn(async move {
        let mut rx = visio_diagram_rx;
        while let Ok(text) = rx.recv().await {
            let _ = out_tx_visio_diagram.send(text).await;
        }
    });

    // Forward DocumentOp broadcasts to the shared outgoing channel
    let out_tx_document_op = out_tx.clone();
    let recv_document_op = tokio::spawn(async move {
        let mut rx = document_op_rx;
        while let Ok(text) = rx.recv().await {
            let _ = out_tx_document_op.send(text).await;
        }
    });

    // Forward cursor update broadcasts to the shared outgoing channel
    let out_tx_cursor = out_tx.clone();
    let recv_cursor = tokio::spawn(async move {
        let mut rx = cursor_rx;
        while let Ok(text) = rx.recv().await {
            let _ = out_tx_cursor.send(text).await;
        }
    });

    while let Some(Ok(msg)) = ws_receiver.next().await {
        if let Message::Text(text) = msg {
            handle_ws_text(
                &state,
                &session_id,
                presence_tx.as_ref(),
                Some(&out_tx),
                &text,
            )
            .await;
        }
    }

    let left = ParticipantUpdate {
        event: ParticipantEvent::Left,
        user_id: user_id.clone(),
        username: username.clone(),
        color: session_color.clone(),
        cursor_position: None,
        selection: None,
    };
    if let Some(ref tx) = presence_tx
        && let Ok(json) = serde_json::to_string(&WsMessage::ParticipantUpdate { update: left })
    {
        let _ = tx.send(json);
    }

    // FIX(#coa-ws-join-not-persisted) cleanup: the last disconnect for this
    // user removes the roster entry the WS enroll added (like a leave).
    release_ws_participant(&state, &session_id, &user_id).await;

    recv_presence.abort();
    recv_edit.abort();
    recv_presentation.abort();
    recv_spreadsheet.abort();
    recv_pdf_annotation.abort();
    recv_visio_diagram.abort();
    recv_document_op.abort();
    recv_cursor.abort();

    tracing::info!(session_id = %session_id, user_id = %user_id, "WebSocket disconnected");
}

/// Process a single inbound WebSocket text frame.
///
/// Extracted verbatim from `handle_ws`'s receive loop so the exact dispatch
/// path is unit-testable without a live socket (`robustness.rs` drives it
/// with malformed, oversized, spoofed and flood frames). Frames that fail to
/// parse as `WsMessage` (or the legacy bare-`EditOperation` fallback) are
/// silently ignored — session state and the broadcast loops are untouched.
///
/// FIX(#coa-spoof-unjoined-author): every op-carrying frame names an author
/// (`frame_author`). If the claimed author has no enrollment in the session,
/// the frame is REFUSED: an error frame goes back to the sending connection
/// (`reply_tx`), the op is not applied and not broadcast, and other
/// participants are unaffected. Legit authors are enrolled by the WS upgrade
/// itself (`enroll_ws_participant`) or by POST /join.
///
/// FIX(#coa-oversize-no-limit): a frame larger than
/// `config.max_frame_bytes` (default 256 KiB, env
/// `COAUTHORING_MAX_FRAME_BYTES`) is refused BEFORE it is parsed —
/// `refuse_oversize_frame` sends the sender an error frame, nothing is
/// applied or broadcast, and the socket stays open for smaller frames.
async fn handle_ws_text(
    state: &Arc<AppState>,
    session_id: &str,
    presence_tx: Option<&broadcast::Sender<String>>,
    reply_tx: Option<&tokio::sync::mpsc::Sender<String>>,
    text: &str,
) {
    // Frame size cap — before any parsing, applying or broadcasting.
    let max_frame_bytes = state.config.max_frame_bytes;
    if text.len() > max_frame_bytes {
        refuse_oversize_frame(reply_tx, session_id, text.len(), max_frame_bytes);
        return;
    }

    let ws_msg = serde_json::from_str::<WsMessage>(text).ok();

    // Roster enforcement gate for every envelope that carries an author.
    if let Some(author) = ws_msg.as_ref().and_then(frame_author)
        && !author_enrolled(state, session_id, author).await
    {
        refuse_unenrolled_author(reply_tx, session_id, author);
        return;
    }

    if let Some(ws_msg) = ws_msg {
        match ws_msg {
            WsMessage::InitialStateMsg { .. } => { /* clients do not send InitialState */ }
            WsMessage::Edit { operation } => {
                let applied = {
                    let mut docs = state.documents.lock().await;
                    if let Some(doc) = docs.get_mut(session_id) {
                        doc.apply_edit(&operation).is_ok()
                    } else {
                        false
                    }
                };
                if !applied {
                    return;
                }
                let channels = state.edit_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
            WsMessage::ParticipantUpdate { update } => {
                if let Some(tx) = presence_tx
                    && let Ok(json) =
                        serde_json::to_string(&WsMessage::ParticipantUpdate { update })
                {
                    let _ = tx.send(json);
                }
            }
            WsMessage::CommentEvent { data } => {
                // Broadcast comment events to all session participants via edit channel
                let channels = state.edit_channels.lock().await;
                if let Some(tx) = channels.get(session_id)
                    && let Ok(json) = serde_json::to_string(&WsMessage::CommentEvent { data })
                {
                    let _ = tx.send(json);
                }
            }
            WsMessage::PresentationOp {
                session_id: _,
                user_id: _,
                operation,
            } => {
                // Update server-side presentation state
                {
                    let mut pstate = state.presentation_state.lock().await;
                    if let Some(ps) = pstate.get_mut(session_id) {
                        apply_presentation_op(ps, &operation);
                    }
                }
                // Broadcast to all participants via presentation channel
                let channels = state.presentation_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
            WsMessage::SpreadsheetOp {
                session_id: _,
                user_id: _,
                operation: _, // Spreadsheet ops are broadcast as-is with no server-side state
            } => {
                // Broadcast spreadsheet operations to all participants
                let channels = state.spreadsheet_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
            WsMessage::PdfAnnotationOp {
                session_id: _,
                user_id: _,
                operation: _, // PDF annotation ops are broadcast as-is
            } => {
                let channels = state.pdf_annotation_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
            WsMessage::VisioDiagramOp {
                session_id: _,
                user_id: _,
                operation: _, // Visio diagram ops are broadcast as-is
            } => {
                let channels = state.visio_diagram_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
            // DocumentOp (ModelOp) — append to the session's op-log, then
            // broadcast to all session participants as-is.
            WsMessage::DocumentOp { envelope } => {
                // FIX(#coa-ops-http-route-missing): the log backs
                // GET /sessions/{id}/ops?since=. `push_op` validates the wire
                // version and skips a repeated (user_id, revision); the
                // broadcast semantics below are unchanged (as-is, always).
                {
                    let mut logs = state.document_op_logs.lock().await;
                    let log = logs.entry(session_id.to_string()).or_default();
                    if let Err(e) = log.push_op(envelope) {
                        tracing::debug!(session_id = %session_id, error = %e, "document_op not logged");
                    }
                }
                let channels = state.document_op_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
            // CursorUpdate — update tracker and broadcast to other participants
            WsMessage::CursorUpdate { event } => {
                let mut trackers = state.cursor_trackers.lock().await;
                if let Some(tracker) = trackers.get_mut(session_id) {
                    tracker.update_cursor(&event.user_id, event.to_cursor_state());
                }
                let channels = state.cursor_channels.lock().await;
                if let Some(tx) = channels.get(session_id) {
                    let _ = tx.send(text.to_string());
                }
            }
        }
    } else if let Ok(edit_op) = serde_json::from_str::<EditOperation>(text) {
        // Legacy bare-EditOperation fallback: same roster enforcement gate.
        if !author_enrolled(state, session_id, &edit_op.user_id).await {
            refuse_unenrolled_author(reply_tx, session_id, &edit_op.user_id);
            return;
        }
        let applied = {
            let mut docs = state.documents.lock().await;
            if let Some(doc) = docs.get_mut(session_id) {
                doc.apply_edit(&edit_op).is_ok()
            } else {
                false
            }
        };
        if !applied {
            return;
        }
        let channels = state.edit_channels.lock().await;
        if let Some(tx) = channels.get(session_id) {
            let _ = tx.send(text.to_string());
        }
    }
}

/// GET /health — liveness check.
async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "coauthoring-service",
        version: env!("CARGO_PKG_VERSION"),
    })
}

fn app(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/metrics", get(metrics_handler))
        .route("/sessions", post(create_session).get(list_sessions))
        .route("/sessions/{id}", get(get_session))
        .route("/sessions/{id}/ops", get(get_session_ops))
        .route("/sessions/{id}/join", post(join_session))
        .route("/ws/{session_id}", get(ws_upgrade))
        .with_state(state)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    describe_metrics();

    let db_path =
        std::env::var("DATABASE_PATH").unwrap_or_else(|_| "coauthoring_sessions.db".into());
    let repo = SessionRepository::new_file(&db_path).expect("failed to open coauthoring database");

    let config = ServiceConfig::from_env();
    tracing::info!(
        max_frame_bytes = config.max_frame_bytes,
        session_idle_ttl_secs = config.session_idle_ttl.as_secs(),
        sweep_interval_secs = config.sweep_interval().as_secs(),
        "resource caps"
    );

    let state = Arc::new(AppState {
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
    });
    let app = app(state.clone());

    // FIX(#coa-no-gc): background idle sweep — reaps sessions with no live
    // connections once their last activity is older than the TTL.
    {
        let sweeper = state.clone();
        tokio::spawn(async move {
            let interval = sweeper.config.sweep_interval();
            loop {
                tokio::time::sleep(interval).await;
                let reaped = sweep_idle_sessions(&sweeper).await;
                if reaped > 0 {
                    tracing::info!(reaped, "idle sweep removed sessions");
                }
            }
        });
    }

    let addr = std::env::var("SERVICE_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("SERVICE_PORT")
        .unwrap_or_else(|_| "8004".into())
        .parse()
        .unwrap_or(8004);

    tracing::info!(
        "coauthoring-service v{} starting on {}:{}",
        env!("CARGO_PKG_VERSION"),
        addr,
        port
    );

    let listener = tokio::net::TcpListener::bind(format!("{}:{}", addr, port))
        .await
        .expect("failed to bind");
    axum::serve(listener, app).await.expect("server error");
}

fn apply_presentation_op(state: &mut PresentationState, op: &PresentationOp) {
    match op {
        PresentationOp::ShapeAdd { slide_index, shape } => {
            let idx = *slide_index as usize;
            while state.slides.len() <= idx {
                state.slides.push(SlideState::default());
            }
            let slide = &mut state.slides[idx];
            let id = shape.id.clone();
            if let Ok(val) = serde_json::to_value(shape) {
                slide.shapes.insert(id.clone(), val);
                if !slide.shape_order.contains(&id) {
                    slide.shape_order.push(id);
                }
            }
        }
        PresentationOp::ShapeDelete {
            slide_index,
            shape_id,
        } => {
            if let Some(slide) = state.slides.get_mut(*slide_index as usize) {
                slide.shapes.remove(shape_id);
                slide.shape_order.retain(|id| id != shape_id);
            }
        }
        PresentationOp::ShapeModify {
            slide_index,
            shape_id,
            properties,
        } => {
            if let Some(slide) = state.slides.get_mut(*slide_index as usize)
                && let Some(serde_json::Value::Object(map)) = slide.shapes.get_mut(shape_id)
                && let serde_json::Value::Object(props) = properties
            {
                for (k, v) in props.clone() {
                    map.insert(k, v);
                }
            }
        }
        PresentationOp::ShapeMove {
            slide_index,
            shape_id,
            x,
            y,
        } => {
            if let Some(slide) = state.slides.get_mut(*slide_index as usize)
                && let Some(serde_json::Value::Object(map)) = slide.shapes.get_mut(shape_id)
            {
                map.insert("x".to_string(), serde_json::json!(x));
                map.insert("y".to_string(), serde_json::json!(y));
            }
        }
        PresentationOp::SlideAdd { after_index } => {
            let idx = (*after_index as usize).min(state.slides.len());
            state.slides.insert(idx, SlideState::default());
        }
        PresentationOp::SlideDelete { slide_index } => {
            let idx = *slide_index as usize;
            if idx < state.slides.len() {
                state.slides.remove(idx);
            }
        }
        PresentationOp::SlideReorder {
            from_index,
            to_index,
        } => {
            let from = *from_index as usize;
            let to = (*to_index as usize).min(state.slides.len().saturating_sub(1));
            if from < state.slides.len() && to < state.slides.len() && from != to {
                let slide = state.slides.remove(from);
                state.slides.insert(to, slide);
            }
        }
    }
}

#[cfg(test)]
mod robustness;

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: create a fresh in-memory repository.
    fn fresh_repo() -> SessionRepository {
        SessionRepository::new_in_memory().expect("in-memory db")
    }

    /// Helper: create a sample session.
    fn sample_session(id: &str) -> EditorSession {
        EditorSession {
            session_id: id.to_string(),
            document_id: "doc-123".to_string(),
            created_at: "2026-04-17T00:00:00+00:00".to_string(),
            last_activity: "2026-04-17T00:00:00+00:00".to_string(),
            participants: vec![Participant {
                user_id: "user-1".to_string(),
                username: "alice".to_string(),
                color: "#E74C3C".to_string(),
                cursor_position: None,
                selection: None,
            }],
        }
    }

    #[test]
    fn test_insert_and_get() {
        let repo = fresh_repo();
        let session = sample_session("sess-1");

        repo.insert(&session).expect("insert");

        let fetched = repo.get("sess-1").expect("get").expect("found");
        assert_eq!(fetched.session_id, "sess-1");
        assert_eq!(fetched.document_id, "doc-123");
        assert_eq!(fetched.participants.len(), 1);
        assert_eq!(fetched.participants[0].username, "alice");
    }

    #[test]
    fn test_get_nonexistent() {
        let repo = fresh_repo();
        let result = repo.get("nope").expect("get");
        assert!(result.is_none());
    }

    #[test]
    fn test_list_sessions() {
        let repo = fresh_repo();
        repo.insert(&sample_session("s1")).unwrap();
        repo.insert(&sample_session("s2")).unwrap();

        let all = repo.get_all().unwrap();
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn test_delete_session() {
        let repo = fresh_repo();
        repo.insert(&sample_session("s1")).unwrap();

        let deleted = repo.delete("s1").unwrap();
        assert!(deleted);

        let remaining = repo.get_all().unwrap();
        assert!(remaining.is_empty());

        let deleted_again = repo.delete("s1").unwrap();
        assert!(!deleted_again);
    }

    #[test]
    fn test_update_session() {
        let repo = fresh_repo();
        // Insert first, then update
        repo.insert(&sample_session("s1")).unwrap();

        let mut session = sample_session("s1");
        session.participants.push(Participant {
            user_id: "user-2".to_string(),
            username: "bob".to_string(),
            color: "#3498DB".to_string(),
            cursor_position: None,
            selection: None,
        });
        session.last_activity = "2026-04-17T01:00:00+00:00".to_string();

        let updated = repo.update(&session).unwrap();
        assert!(updated);

        let fetched = repo.get("s1").unwrap().unwrap();
        assert_eq!(fetched.participants.len(), 2);
        assert_eq!(fetched.participants[1].username, "bob");
        assert_eq!(fetched.last_activity, "2026-04-17T01:00:00+00:00");
    }

    #[test]
    fn test_persistence_across_restarts() {
        // Insert data
        let repo = fresh_repo();
        repo.insert(&sample_session("persist-1")).unwrap();

        // Simulate restart: re-init table is idempotent
        repo.init_table().expect("re-init should be idempotent");

        // Verify data still there
        let fetched = repo.get("persist-1").unwrap().expect("should still exist");
        assert_eq!(fetched.document_id, "doc-123");
        assert_eq!(fetched.participants.len(), 1);
    }

    #[test]
    fn test_file_persistence_across_connections() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("test_coauthoring.db");
        let path_str = db_path.to_str().unwrap();

        // First connection: insert
        {
            let repo = SessionRepository::new_file(path_str).unwrap();
            repo.insert(&sample_session("file-sess")).unwrap();
        }

        // Second connection (simulating restart): read
        {
            let repo = SessionRepository::new_file(path_str).unwrap();
            let fetched = repo.get("file-sess").unwrap().expect("found after restart");
            assert_eq!(fetched.session_id, "file-sess");
            assert_eq!(fetched.document_id, "doc-123");
            assert_eq!(fetched.participants.len(), 1);
            assert_eq!(fetched.participants[0].username, "alice");
        }
    }

    #[test]
    fn test_insert_duplicate_id_fails() {
        let repo = fresh_repo();
        let session = sample_session("dup-1");

        repo.insert(&session).unwrap();
        // Inserting same ID again should fail (PRIMARY KEY constraint)
        let result = repo.insert(&session);
        assert!(result.is_err());
    }

    #[test]
    fn test_empty_participants_serialized() {
        let repo = fresh_repo();
        let session = EditorSession {
            session_id: "empty-part".to_string(),
            document_id: "doc-x".to_string(),
            created_at: "2026-04-17T00:00:00+00:00".to_string(),
            last_activity: "2026-04-17T00:00:00+00:00".to_string(),
            participants: Vec::new(),
        };

        repo.insert(&session).unwrap();
        let fetched = repo.get("empty-part").unwrap().unwrap();
        assert!(fetched.participants.is_empty());
    }

    // --- diamond-types integration tests ---

    /// Helper: create a sample EditOperation.
    fn sample_edit(
        user_id: &str,
        op_type: &str,
        position: u64,
        length: u64,
        content: Option<&str>,
    ) -> EditOperation {
        EditOperation {
            session_id: "sess-1".to_string(),
            user_id: user_id.to_string(),
            revision: 0,
            op_type: op_type.to_string(),
            position,
            length,
            content: content.map(|s| s.to_string()),
            timestamp: "2026-04-17T00:00:00+00:00".to_string(),
        }
    }

    #[test]
    fn test_document_insert() {
        let mut doc = Document::new();
        let op = sample_edit("alice", "insert", 0, 0, Some("Hello"));
        doc.apply_edit(&op).unwrap();
        assert_eq!(doc.text(), "Hello");
    }

    #[test]
    fn test_document_multiple_inserts() {
        let mut doc = Document::new();
        doc.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("Hello")))
            .unwrap();
        doc.apply_edit(&sample_edit("alice", "insert", 5, 0, Some(" world")))
            .unwrap();
        assert_eq!(doc.text(), "Hello world");
    }

    #[test]
    fn test_document_delete() {
        let mut doc = Document::new();
        doc.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("Hello world")))
            .unwrap();
        doc.apply_edit(&sample_edit("alice", "delete", 5, 6, None))
            .unwrap();
        assert_eq!(doc.text(), "Hello");
    }

    #[test]
    fn test_document_delete_middle() {
        let mut doc = Document::new();
        doc.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("abcdef")))
            .unwrap();
        // Delete "bc" (position 1, length 2)
        doc.apply_edit(&sample_edit("alice", "delete", 1, 2, None))
            .unwrap();
        assert_eq!(doc.text(), "adef");
    }

    #[test]
    fn test_document_format_is_noop() {
        let mut doc = Document::new();
        doc.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("Hello")))
            .unwrap();
        // Format ops should be no-ops in plain text v1
        let fmt_op = EditOperation {
            op_type: "format".to_string(),
            position: 0,
            length: 5,
            content: Some("bold".to_string()),
            ..sample_edit("alice", "format", 0, 5, None)
        };
        doc.apply_edit(&fmt_op).unwrap();
        assert_eq!(doc.text(), "Hello");
    }

    #[test]
    fn test_document_unknown_op_type_fails() {
        let mut doc = Document::new();
        let bad_op = EditOperation {
            op_type: "transpose".to_string(),
            ..sample_edit("alice", "transpose", 0, 0, None)
        };
        let result = doc.apply_edit(&bad_op);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("unknown op_type"));
    }

    #[test]
    fn test_register_agent_returns_same_id() {
        let mut doc = Document::new();
        let id1 = doc.register_agent("alice");
        let id2 = doc.register_agent("alice");
        assert_eq!(id1, id2);
    }

    #[test]
    fn test_register_different_agents() {
        let mut doc = Document::new();
        let alice = doc.register_agent("alice");
        let bob = doc.register_agent("bob");
        assert_ne!(alice, bob);
    }

    /// Concurrent edit test: two simulated clients insert at the same position.
    /// Both inserts must be preserved after merge (diamond-types handles this).
    #[test]
    fn test_concurrent_inserts_both_preserved() {
        // Simulate two clients editing the same document concurrently
        let mut doc1 = Document::new();
        let mut doc2 = Document::new();

        // Both start from the same initial state
        doc1.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("S")))
            .unwrap();
        doc1.merge_from(&doc2);
        doc2.merge_from(&doc1);

        // Verify both have "S"
        assert_eq!(doc1.text(), "S");
        assert_eq!(doc2.text(), "S");

        // Concurrent edits: both insert at position 1 (after "S")
        doc1.apply_edit(&sample_edit("alice", "insert", 1, 0, Some("aaa")))
            .unwrap();
        doc2.apply_edit(&sample_edit("bob", "insert", 1, 0, Some("bbb")))
            .unwrap();

        // Before merge, each has its own content
        assert_eq!(doc1.text(), "Saaa");
        assert_eq!(doc2.text(), "Sbbb");

        // Merge: both inserts at position 1 should be preserved
        doc1.merge_from(&doc2);

        // The merged document must contain both "aaa" and "bbb"
        let merged = doc1.text();
        assert!(
            merged.contains("aaa"),
            "merged text '{merged}' must contain 'aaa'"
        );
        assert!(
            merged.contains("bbb"),
            "merged text '{merged}' must contain 'bbb'"
        );
        assert_eq!(
            merged.len(),
            7,
            "merged text should be 7 chars: S + aaa + bbb"
        );
        assert!(merged.starts_with('S'), "merged text should start with 'S'");
    }

    /// Three-way concurrent edit: three clients each insert at the same position.
    #[test]
    fn test_three_way_concurrent_inserts() {
        let mut doc1 = Document::new();
        let mut doc2 = Document::new();
        let mut doc3 = Document::new();

        // Shared initial content
        doc1.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("X")))
            .unwrap();
        doc2.merge_from(&doc1);
        doc3.merge_from(&doc1);

        assert_eq!(doc1.text(), "X");
        assert_eq!(doc2.text(), "X");
        assert_eq!(doc3.text(), "X");

        // All three insert at position 1 (after "X") concurrently
        doc1.apply_edit(&sample_edit("alice", "insert", 1, 0, Some("A")))
            .unwrap();
        doc2.apply_edit(&sample_edit("bob", "insert", 1, 0, Some("B")))
            .unwrap();
        doc3.apply_edit(&sample_edit("carol", "insert", 1, 0, Some("C")))
            .unwrap();

        // Merge all three together
        doc1.merge_from(&doc2);
        doc1.merge_from(&doc3);

        let merged = doc1.text();
        assert_eq!(
            merged.len(),
            4,
            "merged text should be 4 chars: X + A + B + C"
        );
        assert!(merged.contains('X'));
        assert!(merged.contains('A'));
        assert!(merged.contains('B'));
        assert!(merged.contains('C'));
    }

    /// Concurrent insert and delete: one client inserts while another deletes.
    #[test]
    fn test_concurrent_insert_and_delete() {
        let mut doc1 = Document::new();
        let mut doc2 = Document::new();

        // Shared initial: "abcde"
        doc1.apply_edit(&sample_edit("alice", "insert", 0, 0, Some("abcde")))
            .unwrap();
        doc2.merge_from(&doc1);

        assert_eq!(doc1.text(), "abcde");
        assert_eq!(doc2.text(), "abcde");

        // Client 1 inserts "X" at position 2 -> "abXcde"
        doc1.apply_edit(&sample_edit("alice", "insert", 2, 0, Some("X")))
            .unwrap();

        // Client 2 deletes "bcd" (positions 1..4) -> "ae"
        doc2.apply_edit(&sample_edit("bob", "delete", 1, 3, None))
            .unwrap();

        // Merge
        doc1.merge_from(&doc2);

        // Both operations should be reflected: "aXe" (insert preserved, delete preserved)
        let merged = doc1.text();
        assert!(
            merged.contains('X'),
            "merged text '{merged}' must contain inserted 'X'"
        );
        assert!(
            merged.starts_with('a') && merged.ends_with('e'),
            "merged text '{merged}' should start with 'a' and end with 'e'"
        );
    }
}

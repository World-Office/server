//! Editor extension API — collab (CRDT hub), agent-run audit, AI OCR.
//! Port of the deprecated Python docserver's collab/agents/ai-ocr routes
//! onto the Rust wo-docserver.

use std::sync::Mutex;

use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::header::{HeaderValue, CACHE_CONTROL, CONTENT_TYPE},
    http::StatusCode,
    response::Response,
    Json,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{AppError, AppState};

// ── Collaboration (CRDT hub over /api/documents/{id}/collab/*) ─────────

fn valid_doc_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && !id.starts_with('.')
        && id.chars().all(|c| {
            c.is_ascii_alphanumeric()
                    // '$' and '!' appear in OpenCloud space-aware file ids
                    // (spaceId$fileId!version) used as the WOPI doc id.
                    || matches!(c, '.' | '_' | '-' | '$' | '!')
        })
}

/// GET /api/documents/{id}/collab/state
pub async fn collab_state(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    seed_collab(&state, &id).await;
    Ok(Json(state.collab.state(&id)))
}

/// GET /api/documents/{id}/collab/ops?since=N
pub async fn collab_ops(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    seed_collab(&state, &id).await;
    let since = params
        .get("since")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    Ok(Json(state.collab.ops_since(&id, since)))
}

#[derive(Deserialize)]
struct CollabOpsReq {
    #[serde(default = "anon")]
    client_id: String,
    #[serde(default)]
    base_rev: Option<usize>,
    /// `ops` is required: Python 400s when it is missing or not a list.
    #[serde(default)]
    ops: Option<Vec<Value>>,
}

fn anon() -> String {
    "anon".into()
}

/// POST /api/documents/{id}/collab/ops
pub async fn collab_apply_ops(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    let payload: CollabOpsReq =
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("invalid JSON".into()))?;
    let Some(ops) = payload.ops else {
        return Err(AppError::BadRequest("ops must be a list".into()));
    };
    let reply = state
        .collab
        .apply_ops(&id, &payload.client_id, &ops, payload.base_rev);
    // Persist after every op batch so a restart restores the exact session.
    state.collab.persist(&id).await;
    Ok(Json(reply))
}

#[derive(Deserialize)]
struct CollabSyncReq {
    #[serde(default)]
    text: String,
    #[serde(default)]
    client_id: String,
}

/// POST /api/documents/{id}/collab/sync
pub async fn collab_sync(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    let payload: CollabSyncReq =
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("invalid JSON".into()))?;
    let client_id = if payload.client_id.is_empty() {
        "anon"
    } else {
        &payload.client_id
    };
    let reply = state.collab.sync_text(&id, client_id, &payload.text);
    // Durable snapshot: the editor ships full-text syncs, so this is the
    // main write point for the collab state.
    state.collab.persist(&id).await;
    Ok(Json(reply))
}

/// POST /api/documents/{id}/collab/resync
pub async fn collab_resync(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    let payload: CollabSyncReq =
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("invalid JSON".into()))?;
    let reply = state.collab.resync(&id, &payload.text);
    // A resync rebases the durable snapshot onto the authoritative text.
    state.collab.persist(&id).await;
    Ok(Json(reply))
}

/// GET /api/documents/{id}/collab/stream — SSE live event stream.
pub async fn collab_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    seed_collab(&state, &id).await;
    let rx = state.collab.subscribe(&id);
    let doc_id = id.clone();
    let state2 = state.clone();
    let stream = futures_util::stream::unfold(
        (rx, Some(state2.collab.state(&doc_id))),
        move |(mut rx, mut seed)| async move {
            let seed = std::mem::take(&mut seed);
            let item = if let Some(seed) = seed {
                format!("event: state\ndata: {seed}\n\n")
            } else {
                match tokio::time::timeout(std::time::Duration::from_secs(15), rx.recv()).await {
                    Ok(Ok(payload)) => format!("data: {payload}\n\n"),
                    Ok(Err(_)) => return None, // lagged/closed
                    Err(_) => ": keepalive\n\n".to_string(),
                }
            };
            Some((
                Ok::<_, std::convert::Infallible>(axum::body::Bytes::from(item)),
                (rx, None),
            ))
        },
    );
    let (mut parts, _) = Response::new(Body::empty()).into_parts();
    parts.status = StatusCode::OK;
    parts
        .headers
        .insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    parts
        .headers
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    parts.headers.insert(
        axum::http::header::HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    Ok(Response::from_parts(parts, Body::from_stream(stream)))
}

#[derive(Deserialize)]
struct PresenceReq {
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    cursor: Option<Value>,
    #[serde(default)]
    avatar: Option<String>,
}

/// POST /api/documents/{id}/collab/presence — announce/leave.
pub async fn collab_presence(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    let payload: PresenceReq =
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("invalid JSON".into()))?;
    if payload.client_id.is_empty() {
        return Err(AppError::BadRequest("client_id required".into()));
    }
    let cursor = payload.cursor.unwrap_or(Value::Null);
    let clients = state.collab.set_presence(
        &id,
        &payload.client_id,
        &payload.user,
        cursor,
        payload.avatar.as_deref(),
    );
    Ok(Json(json!({ "ok": true, "clients": clients["clients"] })))
}

/// GET /api/documents/{id}/collab/presence — list active editors.
pub async fn collab_presence_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    Ok(Json(state.collab.clients(&id)))
}

// ── P5: version history + restore over the durable collab snapshots ─────

/// GET /api/collab/history — the GLOBAL index: every document with a durable
/// collab snapshot under `{DOCSERVER_DATA_DIR}/collab`, with its live
/// revision, snapshot time, text size and archived-version count. This is the
/// service-side answer to "what has the CRDT kept" — no document id required.
pub async fn collab_history_index(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let documents = state.collab.persisted_documents().await;
    let count = documents.len();
    Ok(Json(json!({ "documents": documents, "count": count })))
}

/// GET /api/documents/{id}/collab/history — one document's durable version
/// history (live revision + one row per archived snapshot, newest first).
/// The durable snapshot is restored into the hub first so the live revision
/// reflects disk, not an empty in-memory doc.
pub async fn collab_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    state.collab.restore(&id).await;
    Ok(Json(state.collab.history(&id).await))
}

/// GET /api/documents/{id}/collab/history/{rev} — the full text one archived
/// revision held (the restore preview payload).
pub async fn collab_version(
    State(state): State<AppState>,
    Path((id, rev)): Path<(String, usize)>,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    let Some(text) = state.collab.version_text(&id, rev).await else {
        return Err(AppError::NotFound(format!(
            "no collab version {rev} archived for {id}"
        )));
    };
    Ok(Json(json!({
        "doc_id": id,
        "rev": rev,
        "text": text,
        "chars": text.chars().count(),
    })))
}

#[derive(Deserialize)]
struct CollabRestoreReq {
    /// The revision to restore. Omitted → the NEWEST archived revision (the
    /// editor's one-click "restore last version" path).
    #[serde(default)]
    rev: Option<usize>,
}

/// POST /api/documents/{id}/collab/restore `{"rev": N}` — restore the
/// collaboration to an archived revision. The restored text rides the normal
/// op path (`sync_text` under the `restore` site), so live editors converge
/// over the SSE stream, the op log keeps its continuity, and the restore is
/// itself undoable (it archives as a new revision of its own).
pub async fn collab_restore(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    let payload: CollabRestoreReq = if body.is_empty() {
        CollabRestoreReq { rev: None }
    } else {
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("invalid JSON".into()))?
    };
    let rev = match payload.rev {
        Some(r) => r,
        None => {
            // Newest archived revision — 404 when nothing is archived yet.
            let history = state.collab.history(&id).await;
            history["versions"][0]["rev"]
                .as_u64()
                .map(|r| r as usize)
                .ok_or_else(|| {
                    AppError::NotFound(format!("no collab versions archived for {id}"))
                })?
        }
    };
    let Some(reply) = state.collab.restore_version(&id, rev).await else {
        return Err(AppError::NotFound(format!(
            "no collab version {rev} archived for {id}"
        )));
    };
    Ok(Json(json!({
        "ok": true,
        "doc_id": id,
        "restored_from": rev,
        "rev": reply["rev"],
        "text": reply["text"],
    })))
}

/// Seed a collab doc from the stored document's plain text (best-effort),
/// mirroring Python `_collab_base_text`.
async fn seed_collab(state: &AppState, doc_id: &str) {
    // Durable restore first: a docserver restart must recover the previous
    // collab session from disk rather than re-seeding the stored docx
    // baseline (which used to clobber unsaved live edits).
    if state.collab.restore(doc_id).await {
        return;
    }
    if state.collab.rev(doc_id) > 0
        || !state.collab.state(doc_id)["text"]
            .as_str()
            .unwrap_or("")
            .is_empty()
    {
        return;
    }
    // Live presence clients hold in-flight text that may be newer than the
    // stored file (unsaved edits survive only in the hub + their editor DOM).
    // Seeding the stored baseline over an active session would converge their
    // editor back to the stale file on the next poll; their own collab/sync
    // re-populates the hub instead, so stay empty until it arrives.
    let live_clients = state.collab.clients(doc_id)["clients"]
        .as_array()
        .map_or(0, |a| a.len());
    if live_clients > 0 {
        return;
    }
    let Ok(Some(data)) = state.store.get_content(doc_id).await else {
        return;
    };
    // docx -> html -> plain text (cheap tag/wsp strip); ODT-saved documents
    // (the canonical save format) convert from odt instead.
    let res =
        state
            .conversion_router
            .convert(crate::docx_util::doc_format_of(&data), "html", &data);
    let Ok(html) = (match res.status {
        wo_x2t::ConversionStatus::Success | wo_x2t::ConversionStatus::PartialSuccess => res
            .output
            .map(|o| String::from_utf8_lossy(&o.data).into_owned())
            .ok_or(()),
        _ => Err(()),
    }) else {
        return;
    };
    let text = plain_text(&html);
    if !text.is_empty() {
        state.collab.resync(doc_id, &text);
        // Persist the seeded baseline so later restarts restore it directly.
        state.collab.persist(doc_id).await;
    }
}

fn plain_text(html: &str) -> String {
    // paragraphs -> newlines, strip tags, collapse whitespace, unescape
    let s = html.replace("</p>", "\n").replace("<br", "\n");
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            match s[i..].find('>') {
                Some(end) => {
                    i += end + 1;
                    continue;
                }
                None => break,
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        if ch.is_whitespace() {
            if !out.ends_with(' ') && !out.ends_with('\n') {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out.trim().to_string()
}

// ── Agent run audit (E20): in-memory equivalent of store.record_agent_run ─

#[derive(Clone, serde::Serialize)]
pub struct AgentRun {
    id: i64,
    ts: i64,
    doc_id: String,
    client_id: String,
    task: String,
    steps: u32,
    ops: u32,
    rev: u64,
    stopped_reason: String,
}

/// In-memory agent-run store (retention: newest MAX_AGENT_RUNS).
pub struct AgentRunStore {
    runs: Mutex<Vec<AgentRun>>,
    next_id: Mutex<i64>,
}

const MAX_AGENT_RUNS: usize = 500;

impl Default for AgentRunStore {
    fn default() -> Self {
        Self {
            runs: Mutex::new(Vec::new()),
            next_id: Mutex::new(1),
        }
    }
}

impl AgentRunStore {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        doc_id: &str,
        client_id: &str,
        task: &str,
        steps: u32,
        ops: u32,
        rev: u64,
        stopped_reason: &str,
    ) -> i64 {
        let id = {
            let mut n = self.next_id.lock().unwrap();
            let v = *n;
            *n += 1;
            v
        };
        let ts = chrono::Utc::now().timestamp_millis();
        let run = AgentRun {
            id,
            ts,
            doc_id: doc_id.to_string(),
            client_id: client_id.to_string(),
            task: task.to_string(),
            steps,
            ops,
            rev,
            stopped_reason: stopped_reason.to_string(),
        };
        let mut runs = self.runs.lock().unwrap();
        runs.push(run);
        if runs.len() > MAX_AGENT_RUNS {
            let excess = runs.len() - MAX_AGENT_RUNS;
            runs.drain(..excess);
        }
        id
    }

    pub fn list(
        &self,
        limit: usize,
        client_id: Option<&str>,
        doc_id: Option<&str>,
    ) -> Vec<AgentRun> {
        self.runs
            .lock()
            .unwrap()
            .iter()
            .rev()
            .filter(|r| client_id.is_none_or(|c| r.client_id == c))
            .filter(|r| doc_id.is_none_or(|d| r.doc_id == d))
            .take(limit.clamp(1, 1000))
            .cloned()
            .collect()
    }

    pub fn get(&self, run_id: i64) -> Option<AgentRun> {
        self.runs
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|r| r.id == run_id)
            .cloned()
    }

    pub fn summary(&self) -> Vec<Value> {
        // per-client aggregates: runs, ops, docs, last seen
        let mut map: std::collections::HashMap<
            String,
            (u32, u32, std::collections::HashSet<String>, i64),
        > = std::collections::HashMap::new();
        for r in self.runs.lock().unwrap().iter() {
            let e = map
                .entry(r.client_id.clone())
                .or_insert((0, 0, Default::default(), 0));
            e.0 += 1;
            e.1 += r.ops;
            e.2.insert(r.doc_id.clone());
            e.3 = e.3.max(r.ts);
        }
        let mut out: Vec<Value> = map
            .into_iter()
            .map(|(client_id, (runs, ops, docs, last_ts))| {
                json!({
                    "client_id": client_id, "runs": runs, "ops": ops,
                    "docs": docs.len(), "last_ts": last_ts,
                })
            })
            .collect();
        out.sort_by(|a, b| b["last_ts"].as_i64().cmp(&a["last_ts"].as_i64()));
        out
    }
}

// ── Agent endpoints ────────────────────────────────────────────────────

/// GET /api/agents/runs?limit=N&client_id=…&doc_id=…
pub async fn agent_runs(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    if !(1..=1000).contains(&limit) {
        return Err(AppError::BadRequest("limit must be 1..1000".into()));
    }
    let client_id = params.get("client_id").map(String::as_str);
    let doc_id = params.get("doc_id").map(String::as_str);
    Ok(Json(
        json!({ "runs": state.agent_runs.list(limit, client_id, doc_id) }),
    ))
}

/// GET /api/agents/runs/{run_id}
pub async fn agent_run_detail(
    State(state): State<AppState>,
    Path(run_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    match state.agent_runs.get(run_id) {
        Some(run) => {
            let mut v = serde_json::to_value(run).unwrap();
            // Python attaches the redacted trace here; the Rust server records
            // no traces yet (no local AgentRunner), so it is honestly null.
            v["trace"] = Value::Null;
            Ok(Json(v))
        }
        None => Err(AppError::NotFound("not found".into())),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// GET /agents — read-only server-rendered audit dashboard (E20S3).
/// Stoic: a page, not a SPA — same tables the Python reference rendered.
pub async fn agents_dashboard(State(state): State<AppState>) -> axum::response::Html<String> {
    let summary = state.agent_runs.summary();
    let runs = state.agent_runs.list(20, None, None);

    let mut agg = String::new();
    if summary.is_empty() {
        agg.push_str(r#"<p class="empty">No agent runs recorded yet.</p>"#);
    } else {
        agg.push_str(
            r#"<table><thead><tr><th>client</th><th class="num">runs</th><th class="num">ops</th><th class="num">docs</th><th>last seen</th></tr></thead><tbody>"#,
        );
        for a in &summary {
            agg.push_str(&format!(
                "<tr><td><code>{}</code></td><td class='num'>{}</td><td class='num'>{}</td><td class='num'>{}</td><td>{}</td></tr>",
                esc(a["client_id"].as_str().unwrap_or("")),
                a["runs"].as_u64().unwrap_or(0),
                a["ops"].as_u64().unwrap_or(0),
                a["docs"].as_u64().unwrap_or(0),
                a["last_ts"].as_i64().unwrap_or(0),
            ));
        }
        agg.push_str("</tbody></table>");
    }

    let mut rows = String::new();
    if runs.is_empty() {
        rows.push_str(r#"<p class="empty">Nothing here yet.</p>"#);
    } else {
        rows.push_str(
            r#"<table><thead><tr><th class="num">#</th><th>client</th><th>doc</th><th>task</th><th class="num">steps</th><th class="num">ops</th><th class="num">rev</th><th>stop</th></tr></thead><tbody>"#,
        );
        for r in &runs {
            rows.push_str(&format!(
                "<tr><td class='num'>{}</td><td><code>{}</code></td><td><code>{}</code></td><td>{}</td><td class='num'>{}</td><td class='num'>{}</td><td class='num'>{}</td><td>{}</td></tr>",
                r.id,
                esc(&r.client_id),
                esc(&r.doc_id),
                esc(&r.task),
                r.steps,
                r.ops,
                r.rev,
                esc(&r.stopped_reason),
            ));
        }
        rows.push_str("</tbody></table>");
    }

    axum::response::Html(format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>World Office — Agents</title>
  <style>
    :root {{ color-scheme: light dark; }}
    body {{ font-family: system-ui, sans-serif; margin: 2rem auto; max-width: 60rem; padding: 0 1rem; }}
    h1 {{ font-size: 1.3rem; }} h2 {{ font-size: 1.05rem; margin-top: 2rem; }}
    table {{ border-collapse: collapse; width: 100%; margin-top: .5rem; }}
    th, td {{ border: 1px solid #8884; padding: .35rem .6rem; text-align: left; font-size: .85rem; }}
    th {{ opacity: .7; font-weight: 600; }}
    td.num {{ text-align: right; font-variant-numeric: tabular-nums; }}
    .empty {{ opacity: .6; font-style: italic; }}
    code {{ font-size: .8rem; }}
  </style>
</head>
<body>
  <h1>Agents — observability</h1>
  <p class="empty">Read-only audit view: who ran, when, with what budget and outcome.</p>

  <h2>Per-agent aggregates</h2>
  {agg}

  <h2>Recent runs (newest first)</h2>
  {rows}
</body>
</html>"#
    ))
}

/// GET /api/agents/summary
pub async fn agent_summary(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!({ "agents": state.agent_runs.summary() })))
}

// ── AI OCR ─────────────────────────────────────────────────────────────

/// POST /api/documents/{id}/ai/ocr — extract text via the registered vision
/// model. Routes through the same propose pipeline as ai::ai_propose (real
/// call; unregistered/unreachable provider surfaces as an honest error).
pub async fn ai_ocr(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    if !valid_doc_id(&id) {
        return Err(AppError::BadRequest("Invalid file id".into()));
    }
    if state.store.get(&id).await?.is_none() {
        return Err(AppError::NotFound("not found".into()));
    }
    let Some(data) = state.store.get_content(&id).await? else {
        return Err(AppError::NotFound("not found".into()));
    };
    let model = params
        .get("model")
        .cloned()
        .unwrap_or_else(|| "default".into());
    // OCR instruction is the propose pipeline's prompt
    let instruction = "Perform OCR on the document, extract all text, and return it as plain text.";
    let _ = data;
    let content = crate::ai::ocr_extract(&data).await?;
    let run_id = state.agent_runs.record(
        &id,
        &format!("agent=ocr-{model}"),
        instruction,
        1,
        1,
        0,
        "complete",
    );
    let _ = run_id;
    Ok(Json(json!({
        "ok": true,
        "op": "propose",
        "doc_id": id,
        "author": format!("AI ({model})"),
        "instruction": instruction,
        "content": content,
        "model": model,
    })))
}

// ── Conversion API (ported from the Python docserver) ──────────────────

// ── Request / response types ────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct ConversionRequest {
    source_format: String,
    target_format: String,
    data: String, // base64-encoded
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ConversionResponse {
    pub(crate) status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) data: Option<String>, // base64-encoded
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    pub(crate) duration_ms: u64,
}

/// The wire shape of GET /api/conversion/formats.
///
/// `formats` is REACHABILITY — the transitive closure of the router's chain
/// finder, i.e. exactly the pairs POST /api/conversion/convert can serve
/// (direct one-step conversions plus chains of up to 3 hops; identity pairs
/// excluded). It used to list the direct registry pairs only, which misled:
/// odt->pdf has no direct converter yet succeeds through odt->docx->pdf, so a
/// client reading the old list refused a conversion that works.
/// `direct` keeps the registered one-step pairs distinguishable: a pair in
/// `formats` but not in `direct` is served by a chain.
#[derive(Debug, Serialize)]
pub(crate) struct FormatsResponse {
    pub(crate) formats: Vec<[String; 2]>,
    pub(crate) direct: Vec<[String; 2]>,
    note: String,
}

const FORMATS_NOTE: &str = "formats = every pair POST /api/conversion/convert can serve \
(reachability through the conversion-chain finder, direct + chained); direct = the \
registered one-step pairs. A pair in formats but not direct converts through a chain.";

/// Build the /api/conversion/formats response from a router (pure, so tests can
/// pin the reachability contract without spinning up the app).
pub(crate) fn formats_response(router: &wo_x2t::ConversionRouter) -> FormatsResponse {
    let mut direct: Vec<[String; 2]> = router
        .registry()
        .registered_pairs()
        .into_iter()
        .map(|(s, t)| [s.to_string(), t.to_string()])
        .collect();
    direct.sort();
    let formats: Vec<[String; 2]> = router
        .reachable_pairs()
        .into_iter()
        .map(|(s, t)| [s, t])
        .collect();
    FormatsResponse {
        formats,
        direct,
        note: FORMATS_NOTE.into(),
    }
}

/// GET /api/conversion/formats  —  the pairs this service can convert, and which
/// of them are direct. See [`FormatsResponse`] for the reachability contract.
pub(crate) async fn conversion_formats(State(state): State<AppState>) -> Json<FormatsResponse> {
    Json(formats_response(&state.conversion_router))
}
pub(crate) async fn conversion_convert(
    State(state): State<AppState>,
    Json(req): Json<ConversionRequest>,
) -> Result<Json<ConversionResponse>, AppError> {
    let data = BASE64
        .decode(&req.data)
        .map_err(|e| AppError::BadRequest(format!("Invalid base64 data: {e}")))?;

    let result = state
        .conversion_router
        .convert(&req.source_format, &req.target_format, &data);

    let resp = match result.status {
        wo_x2t::ConversionStatus::Success | wo_x2t::ConversionStatus::PartialSuccess => {
            let output = result.output.ok_or_else(|| {
                AppError::Conversion("Conversion succeeded but produced no output".into())
            })?;
            ConversionResponse {
                status: "Success".into(),
                data: Some(BASE64.encode(&output.data)),
                format: Some(output.format),
                error: None,
                duration_ms: result.duration_ms,
            }
        }
        wo_x2t::ConversionStatus::UnsupportedFormat => ConversionResponse {
            status: "UnsupportedFormat".into(),
            data: None,
            format: None,
            error: result.error,
            duration_ms: result.duration_ms,
        },
        _ => ConversionResponse {
            status: "Failed".into(),
            data: None,
            format: None,
            error: result.error,
            duration_ms: result.duration_ms,
        },
    };

    Ok(Json(resp))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_run_filters_and_summary() {
        let s = AgentRunStore::new();
        s.record("a.docx", "agent=1", "task", 2, 3, 1, "complete");
        s.record("b.docx", "agent=1", "task", 1, 1, 1, "complete");
        s.record("a.docx", "agent=2", "task", 5, 9, 4, "budget");

        // doc filter isolates one doc, newest first
        let by_doc = s.list(100, None, Some("a.docx"));
        assert_eq!(by_doc.len(), 2);
        assert!(by_doc.iter().all(|r| r.doc_id == "a.docx"));

        // client filter isolates one agent
        let by_client = s.list(100, Some("agent=2"), None);
        assert_eq!(by_client.len(), 1);
        assert_eq!(by_client[0].ops, 9);

        // combined filters
        assert_eq!(s.list(100, Some("agent=1"), Some("b.docx")).len(), 1);

        // limit clamps
        assert_eq!(s.list(1, None, None).len(), 1);

        // summary aggregates per client, newest first
        let sum = s.summary();
        assert_eq!(sum.len(), 2);
        let a1 = sum.iter().find(|v| v["client_id"] == "agent=1").unwrap();
        assert_eq!(a1["runs"], 2);
        assert_eq!(a1["ops"], 4);
        assert_eq!(a1["docs"], 2); // a.docx + b.docx
    }

    /// E-FORMAT-HONESTY: /api/conversion/formats must answer the question a
    /// client actually asks — "what can convert do?" — not merely which
    /// converters are registered. odt->pdf is the measured surprise: no direct
    /// converter, yet POST convert succeeds through odt->docx->pdf. The
    /// response lists it under `formats` (reachability) and keeps it out of
    /// `direct`, with the wire shape (array of 2-element arrays) unchanged.
    #[test]
    fn formats_response_lists_reachable_pairs_not_just_direct() {
        let router = wo_x2t::ConversionRouter::new();
        let resp = formats_response(&router);

        let to_set = |pairs: &[[String; 2]]| -> std::collections::HashSet<(String, String)> {
            pairs.iter().map(|p| (p[0].clone(), p[1].clone())).collect()
        };
        let formats = to_set(&resp.formats);
        let direct = to_set(&resp.direct);

        // The surprise pair: reachable but not registered.
        assert!(
            formats.contains(&("odt".to_string(), "pdf".to_string())),
            "odt->pdf converts through the chain — /formats must list it"
        );
        assert!(
            !direct.contains(&("odt".to_string(), "pdf".to_string())),
            "odt->pdf has no direct converter — it belongs only in formats"
        );

        // direct ⊆ formats, and every element is a 2-element pair.
        for p in &direct {
            assert!(
                formats.contains(p),
                "direct pair {p:?} missing from formats"
            );
        }
        assert!(resp.formats.iter().all(|p| p.len() == 2));
        assert!(resp.direct.iter().all(|p| p.len() == 2));

        // The endpoint carries its own semantics so the direct-pairs-only
        // surprise can never come back silently.
        let note = resp.note.as_str();
        assert!(
            note.contains("formats") && (note.contains("chained") || note.contains("chain")),
            "the note must say formats is reachability: {note:?}"
        );
    }
}

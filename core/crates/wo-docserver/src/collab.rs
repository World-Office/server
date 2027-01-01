//! Real-time collaboration hub — port of the deprecated Python docserver's
//! `editor/collab.py` CollabHub (the wire contract the WYSIWYG editor uses).
//!
//! The browser never runs a CRDT: it ships its full plain-text content via
//! `POST .../collab/sync`, and the server diffs it against the current text
//! (common prefix/suffix), producing insert/delete ops that are appended to
//! a per-document op log with a global monotonic revision. Late-joining
//! clients replay the log via `GET .../collab/ops?since=<rev>` or subscribe
//! to the Server-Sent-Events stream `GET .../collab/stream`.
//!
//! Wire shapes (identical to Python):
//!   insert: {"t":"insert","s":site,"b":base,"n":len,"chars":"...",
//!            "originSite":"","originSeq":0}
//!   delete: {"t":"delete","s":site,"ids":[["site",seq],...]}
//!   state:  {"doc_id","rev","text","ops":[...],"clients":[{...}]}
//!
//! DURABILITY: the hub is no longer purely in-memory. `sync_text` /
//! `apply_ops` / `resync` mirror every op onto a tombstone-RGA (`RgaSeq`)
//! that is persisted to `{DOCSERVER_DATA_DIR}/collab/<doc_id>.json` and
//! re-loaded on the first collab request after a docserver restart. That
//! closes the historical "restart clobbers the live session" gap (the hub
//! used to be re-seeded from the older stored docx, wiping unsaved edits):
//! the durable snapshot now wins over the stored-doc baseline. The full-text
//! wire contract is unchanged — `text` stays the projection of the live RGA.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// ── Tombstone-RGA (Replicated Growable Array) — durable CRDT substrate ──
//
// Every insert/delete op the hub applies is mirrored onto an array of
// `RgaNode`s so the op log is truly mergeable (item-granular CRDT semantics
// the Python port deliberately skipped). A delete never physically removes a
// node — it flips the node's `tombstone` flag, so a remote insert anchored
// at a deleted position still resolves deterministically. `Doc.text` is the
// projection of the live (non-tombstone) nodes and remains the wire truth.

/// One RGA element: a char run created by replica `site` at its local `seq`.
/// Deleted nodes stay in the sequence with `tombstone: true`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct RgaNode {
    /// Replica id that created this node.
    site: String,
    /// Per-replica monotonically increasing sequence number.
    seq: u64,
    /// Character run stored at this node (RGA groups siblings; this port
    /// keeps one char per node so partial deletes never need node splitting).
    chars: String,
    /// Tombstone: deleted but retained for CRDT ordering.
    tombstone: bool,
    /// Anchor (site, seq) of the predecessor node this insert attaches
    /// after; `None` = head of the array.
    after: Option<(String, u64)>,
}

/// Sequence of RGA nodes (the durable CRDT state of one document).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RgaSeq {
    /// Nodes in array order — live elements interleaved with tombstones.
    nodes: Vec<RgaNode>,
    /// This hub replica's local clock (next node seq).
    seq: u64,
}

impl RgaSeq {
    /// Local replica id used for nodes this hub creates itself.
    const SITE: &'static str = "hub";

    /// Build an RGA from authoritative full text (one node per char).
    fn from_text(text: &str) -> Self {
        let mut rga = RgaSeq::default();
        if text.is_empty() {
            return rga;
        }
        let mut after = None;
        for c in text.chars() {
            rga.seq += 1;
            let node = RgaNode {
                site: Self::SITE.to_string(),
                seq: rga.seq,
                chars: c.to_string(),
                tombstone: false,
                after,
            };
            rga.nodes.push(node);
            after = Some((Self::SITE.to_string(), rga.seq));
        }
        rga
    }

    /// Projection of the live (non-tombstone) nodes — the hub's `text`.
    fn text(&self) -> String {
        self.nodes
            .iter()
            .filter(|n| !n.tombstone)
            .map(|n| n.chars.as_str())
            .collect()
    }

    /// (array_index, node_id) of the live node at projected position `pos`,
    /// or `None` when `pos` is past the end.
    fn live_node(&self, pos: usize) -> Option<(usize, (String, u64))> {
        let mut live = 0usize;
        for (i, n) in self.nodes.iter().enumerate() {
            if n.tombstone {
                continue;
            }
            if live == pos {
                return Some((i, (n.site.clone(), n.seq)));
            }
            live += 1;
        }
        None
    }

    /// Insert `chars` at projected position `at`, chaining one node per char
    /// after the live predecessor node (or at the head when `at == 0`).
    fn insert(&mut self, site: &str, at: usize, chars: &str) {
        if chars.is_empty() {
            return;
        }
        let mut arr_pos = 0usize;
        let mut after: Option<(String, u64)> = None;
        if at > 0 {
            if let Some((ai, id)) = self.live_node(at - 1) {
                after = Some(id);
                arr_pos = ai + 1;
            }
        }
        for c in chars.chars() {
            self.seq += 1;
            let id = (site.to_string(), self.seq);
            self.nodes.insert(
                arr_pos,
                RgaNode {
                    site: site.to_string(),
                    seq: self.seq,
                    chars: c.to_string(),
                    tombstone: false,
                    after,
                },
            );
            after = Some(id);
            arr_pos += 1;
        }
    }

    /// Tombstone the live node at projected position `pos` (cannot unwrite).
    fn delete_at(&mut self, pos: usize) {
        if let Some((ai, _)) = self.live_node(pos) {
            self.nodes[ai].tombstone = true;
        }
    }

    /// Mirror one wire op onto the RGA, using the same positional semantics
    /// as `project_op` (insert at `op.b`, delete the ids' positional hints).
    fn apply_op(&mut self, site: &str, op: &Value) {
        match op["t"].as_str() {
            Some("insert") => {
                let at = op["b"].as_u64().unwrap_or(0) as usize;
                let chars: &str = op["chars"].as_str().unwrap_or("");
                if at <= self.text().len() {
                    self.insert(site, at, chars);
                }
            }
            Some("delete") => {
                if let Some(ids) = op["ids"].as_array() {
                    let mut idxs: Vec<usize> = ids
                        .iter()
                        .filter_map(|v| v.get(1)?.as_u64().map(|u| u as usize))
                        .collect();
                    // Highest-first so lower live positions never shift,
                    // exactly like `project_op`.
                    idxs.sort_unstable_by(|a, b| b.cmp(a));
                    for idx in idxs {
                        self.delete_at(idx);
                    }
                }
            }
            _ => {}
        }
    }
}

/// One in-flight collaboration document state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CollabDoc {
    rev: usize,
    text: String,
    /// Applied ops (index == revision - 1).
    log: Vec<Value>,
    /// Dedup keys of applied ops (canonical string form of op identity).
    seen: std::collections::HashSet<String>,
    presence: HashMap<String, Value>,
    /// Durable tombstone-RGA mirror of the op log (element-granular CRDT).
    rga: RgaSeq,
}

/// Snapshot written to disk under `{DOCSERVER_DATA_DIR}/collab/<doc_id>.json`
/// so a docserver restart can restore the collab session instead of
/// re-seeding from the (older) stored document.
///
/// P5 (version history): every revision that advances the op log is
/// additionally archived under
/// `{DOCSERVER_DATA_DIR}/collab/versions/<doc_id>/<rev>.json` — the durable
/// version history the `/api/collab/history` + restore surface reads.
#[derive(Debug, Serialize, Deserialize)]
struct CollabSnapshot {
    doc_id: String,
    doc: CollabDoc,
    /// Written time (informational; presence is pruned on restore).
    saved_at: f64,
}

/// How many per-revision version files one document keeps (the doc store's
/// MAX_VERSIONS discipline, applied to the collab history).
const MAX_VERSIONS: usize = 50;

fn now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Hub owning the collaboration state of every document.
#[derive(Default)]
pub struct CollabHub {
    docs: Mutex<HashMap<String, CollabDoc>>,
    /// Event fan-out: per-doc broadcast channel sender (created lazily).
    tx: Mutex<HashMap<String, tokio::sync::broadcast::Sender<String>>>,
    /// Durable snapshot dir (`{DOCSERVER_DATA_DIR}/collab`); `None` = the
    /// hub is memory-only (unit tests / no data dir configured).
    persist_dir: Option<PathBuf>,
}

impl CollabHub {
    /// Hub whose collab snapshots are persisted under
    /// `{DOCSERVER_DATA_DIR}/collab` — the same env var the docserver config
    /// reads — so a restart restores the live collab state, not the stored
    /// docx baseline.
    pub fn new() -> Self {
        let persist_dir = std::env::var("DOCSERVER_DATA_DIR")
            .ok()
            .filter(|d| !d.is_empty())
            .map(|d| PathBuf::from(d).join("collab"));
        Self::with_persist_dir(persist_dir)
    }

    /// Hub persisting under `{data_dir}/collab` — the AppState constructor's
    /// entry point: the config already resolved DOCSERVER_DATA_DIR (or its
    /// default), and taking it as a parameter keeps the hub testable without
    /// process-global env races.
    pub fn with_data_dir(data_dir: &str) -> Self {
        let persist_dir = if data_dir.is_empty() {
            None
        } else {
            Some(PathBuf::from(data_dir).join("collab"))
        };
        Self::with_persist_dir(persist_dir)
    }

    /// Shared constructor (memory-only when `persist_dir` is `None`).
    fn with_persist_dir(persist_dir: Option<PathBuf>) -> Self {
        Self {
            docs: Mutex::new(HashMap::new()),
            tx: Mutex::new(HashMap::new()),
            persist_dir,
        }
    }

    /// Path of a document's durable snapshot, or `None` when not persisted.
    fn persist_path(&self, doc_id: &str) -> Option<PathBuf> {
        self.persist_dir
            .as_ref()
            .map(|d| d.join(format!("{doc_id}.json")))
    }

    /// Write the document's durable snapshot (RGA + text + op log) to disk.
    /// Best-effort: an I/O failure must never fail the collab request.
    ///
    /// P5 (version history): every snapshot whose revision advanced past the
    /// newest archived one is ALSO rolled into the durable version history
    /// (`{collab}/versions/<doc_id>/<rev>.json`), so the history endpoint and
    /// the restore surface ride real files, not memory.
    pub async fn persist(&self, doc_id: &str) {
        let Some(path) = self.persist_path(doc_id) else {
            return;
        };
        let (rev, snapshot) = {
            let docs = self.docs.lock().unwrap();
            let Some(doc) = docs.get(doc_id) else {
                return;
            };
            let rev = doc.rev;
            let snap = CollabSnapshot {
                doc_id: doc_id.to_string(),
                doc: doc.clone(),
                saved_at: now_f64(),
            };
            match serde_json::to_string_pretty(&snap) {
                Ok(json) => (rev, json),
                Err(e) => {
                    tracing::warn!("collab persist serialize {doc_id}: {e}");
                    return;
                }
            }
        };
        if let Some(dir) = path.parent() {
            if let Err(e) = tokio::fs::create_dir_all(dir).await {
                tracing::warn!("collab persist mkdir {doc_id}: {e}");
                return;
            }
        }
        if let Err(e) = tokio::fs::write(&path, &snapshot).await {
            tracing::warn!("collab persist write {doc_id}: {e}");
        }
        self.archive_version(doc_id, rev, &snapshot).await;
    }

    /// Roll one revision into the durable version history — idempotent
    /// (same rev, same bytes) and pruned to [`MAX_VERSIONS`] files.
    async fn archive_version(&self, doc_id: &str, rev: usize, snapshot: &str) {
        if rev == 0 {
            return;
        }
        let Some(vdir) = self.versions_dir(doc_id) else {
            return;
        };
        if Self::max_archived_rev(&vdir) >= rev {
            return;
        }
        if let Err(e) = tokio::fs::create_dir_all(&vdir).await {
            tracing::warn!("collab version mkdir {doc_id}: {e}");
            return;
        }
        let file = vdir.join(format!("{rev}.json"));
        if let Err(e) = tokio::fs::write(&file, snapshot).await {
            tracing::warn!("collab version write {doc_id}@{rev}: {e}");
            return;
        }
        Self::prune_versions(&vdir, MAX_VERSIONS);
    }

    /// `{collab}/versions/<doc_id>` — the durable per-revision history of one
    /// document. `None` for ids that cannot name a directory (path-traversal
    /// guard: the hub's ids come from `valid_doc_id`, this re-checks anyway).
    fn versions_dir(&self, doc_id: &str) -> Option<PathBuf> {
        if !Self::safe_id(doc_id) {
            return None;
        }
        self.persist_dir
            .as_ref()
            .map(|d| d.join("versions").join(doc_id))
    }

    /// An id that can safely name a snapshot/versions file or directory.
    fn safe_id(doc_id: &str) -> bool {
        !doc_id.is_empty()
            && doc_id.len() <= 255
            && !doc_id.starts_with('.')
            && !doc_id.contains('/')
            && !doc_id.contains('\\')
    }

    /// Highest revision already archived under `vdir` (0 = none).
    fn max_archived_rev(vdir: &PathBuf) -> usize {
        std::fs::read_dir(vdir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .strip_suffix(".json")
                            .and_then(|s| s.parse::<usize>().ok())
                    })
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
    }

    /// Keep the newest `max` version files, drop the rest. Revisions sort
    /// NUMERICALLY (a lexicographic file-name sort would drop "10" before
    /// "9" — the oldest revision must be the one to go).
    fn prune_versions(vdir: &PathBuf, max: usize) {
        let Ok(rd) = std::fs::read_dir(vdir) else {
            return;
        };
        let mut revs: Vec<(usize, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let rev = e
                    .file_name()
                    .to_string_lossy()
                    .strip_suffix(".json")?
                    .parse::<usize>()
                    .ok()?;
                Some((rev, e.path()))
            })
            .collect();
        if revs.len() <= max {
            return;
        }
        revs.sort_by_key(|(rev, _)| *rev);
        let excess = revs.len() - max;
        for (_, p) in revs.into_iter().take(excess) {
            std::fs::remove_file(p).ok();
        }
    }

    /// Restore a document's collab state from its durable snapshot. Returns
    /// true when a valid snapshot (rev > 0 or non-empty text) was loaded.
    /// Signatures/presence are transient and dropped (clients re-announce).
    pub async fn restore(&self, doc_id: &str) -> bool {
        let Some(path) = self.persist_path(doc_id) else {
            return false;
        };
        let Ok(bytes) = tokio::fs::read(&path).await else {
            return false;
        };
        let Ok(snap) = serde_json::from_slice::<CollabSnapshot>(&bytes) else {
            return false;
        };
        if snap.doc.rev == 0 && snap.doc.text.is_empty() {
            return false;
        }
        let mut doc = snap.doc;
        doc.presence.clear(); // timestamps are stale after a restart
        let mut docs = self.docs.lock().unwrap();
        // A concurrent in-flight session (live presence) outranks the disk.
        if docs.get(doc_id).is_some_and(|d| d.rev > 0) {
            return false;
        }
        let mut restored = doc.clone();
        docs.insert(doc_id.to_string(), std::mem::take(&mut restored));
        true
    }

    // ── Version history + restore (P5) ──────────────────────────────────

    /// The durable version history of one document: the live revision plus a
    /// row per archived snapshot (`{collab}/versions/<doc_id>/<rev>.json`),
    /// newest first. Rows carry the revision, the snapshot time, the live
    /// char count and a short preview — the shape the editor's restore
    /// surface lists.
    pub async fn history(&self, doc_id: &str) -> Value {
        let live_rev = self.rev(doc_id);
        let mut versions: Vec<Value> = Vec::new();
        if let Some(vdir) = self.versions_dir(doc_id) {
            let mut rows: Vec<(usize, PathBuf)> = std::fs::read_dir(&vdir)
                .map(|rd| {
                    rd.flatten()
                        .filter_map(|e| {
                            let rev = e
                                .file_name()
                                .to_string_lossy()
                                .strip_suffix(".json")
                                .and_then(|s| s.parse::<usize>().ok())?;
                            Some((rev, e.path()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            rows.sort_by_key(|(rev, _)| std::cmp::Reverse(*rev));
            for (rev, path) in rows {
                let Ok(bytes) = tokio::fs::read(&path).await else {
                    continue;
                };
                let Ok(snap) = serde_json::from_slice::<CollabSnapshot>(&bytes) else {
                    continue;
                };
                versions.push(json!({
                    "rev": rev,
                    "ts": snap.saved_at,
                    "chars": snap.doc.text.chars().count(),
                    "preview": Self::preview(&snap.doc.text),
                }));
            }
        }
        json!({ "doc_id": doc_id, "rev": live_rev, "versions": versions })
    }

    /// The full text one archived revision held — the restore payload.
    pub async fn version_text(&self, doc_id: &str, rev: usize) -> Option<String> {
        let vdir = self.versions_dir(doc_id)?;
        let bytes = tokio::fs::read(vdir.join(format!("{rev}.json"))).await.ok()?;
        let snap = serde_json::from_slice::<CollabSnapshot>(&bytes).ok()?;
        Some(snap.doc.text)
    }

    /// Restore the collaboration to an archived revision. The restored text
    /// rides the SAME op path a client edit rides (`sync_text` under the
    /// `restore` site): live subscribers converge via the SSE stream, the op
    /// log and the tombstone-RGA keep their continuity, and the restore is
    /// itself undoable — the pre-restore head is already in the archive and
    /// the restore lands as a new archived revision of its own. Returns the
    /// post-restore snapshot (`None` = unknown revision).
    pub async fn restore_version(&self, doc_id: &str, rev: usize) -> Option<Value> {
        let text = self.version_text(doc_id, rev).await?;
        let snap = self.sync_text(doc_id, "restore", &text);
        self.persist(doc_id).await;
        Some(snap)
    }

    /// Every document with a durable collab snapshot under
    /// `{DOCSERVER_DATA_DIR}/collab` — the global history index
    /// (`GET /api/collab/history`): doc id, live revision, snapshot time,
    /// text size and how many revisions are archived.
    pub async fn persisted_documents(&self) -> Vec<Value> {
        let Some(dir) = self.persist_dir.clone() else {
            return Vec::new();
        };
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        let mut docs = Vec::new();
        for path in files {
            let Some(doc_id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            let Ok(bytes) = tokio::fs::read(&path).await else {
                continue;
            };
            let Ok(snap) = serde_json::from_slice::<CollabSnapshot>(&bytes) else {
                continue;
            };
            let versions = self
                .versions_dir(&doc_id)
                .map(|vdir| {
                    std::fs::read_dir(&vdir)
                        .map(|rd| {
                            rd.flatten()
                                .filter_map(|e| {
                                    e.file_name()
                                        .to_string_lossy()
                                        .strip_suffix(".json")
                                        .and_then(|s| s.parse::<usize>().ok())
                                })
                                .count()
                        })
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            docs.push(json!({
                "doc_id": doc_id,
                "rev": snap.doc.rev,
                "saved_at": snap.saved_at,
                "chars": snap.doc.text.chars().count(),
                "versions": versions,
            }));
        }
        docs
    }

    /// A short human preview of a version's text (the history row's glimpse).
    fn preview(text: &str) -> String {
        let mut out: String = text.chars().take(80).collect();
        if text.chars().count() > out.chars().count() {
            out.push('…');
        }
        out
    }

    fn ensure_locked<'a>(
        docs: &'a mut HashMap<String, CollabDoc>,
        doc_id: &str,
    ) -> &'a mut CollabDoc {
        docs.entry(doc_id.to_string()).or_default()
    }

    /// Current revision of a document's op log.
    pub fn rev(&self, doc_id: &str) -> usize {
        self.docs
            .lock()
            .unwrap()
            .get(doc_id)
            .map(|d| d.rev)
            .unwrap_or(0)
    }

    /// Full collaboration snapshot (indexes the current convergence text).
    pub fn state(&self, doc_id: &str) -> Value {
        let mut docs = self.docs.lock().unwrap();
        let doc = Self::ensure_locked(&mut docs, doc_id);
        Self::snapshot(doc_id, doc)
    }

    /// Ops applied after revision `since` plus the current revision.
    pub fn ops_since(&self, doc_id: &str, since: usize) -> Value {
        let mut docs = self.docs.lock().unwrap();
        let doc = Self::ensure_locked(&mut docs, doc_id);
        let ops: Vec<Value> = doc.log.iter().skip(since).cloned().collect();
        json!({ "rev": doc.rev, "ops": ops })
    }

    fn snapshot(doc_id: &str, doc: &CollabDoc) -> Value {
        let clients: Vec<Value> = doc.presence.values().cloned().collect();
        json!({
            "doc_id": doc_id,
            "rev": doc.rev,
            "text": doc.text,
            "ops": doc.log,
            "clients": clients,
        })
    }

    fn op_key(op: &Value) -> Option<String> {
        match op["t"].as_str() {
            Some("insert") => {
                let n = op["n"].as_u64().unwrap_or(0);
                Some(format!(
                    "i:{}:{}:{}",
                    op["s"].as_str()?,
                    op["b"].as_u64()?,
                    n
                ))
            }
            Some("delete") => {
                let ids: Vec<String> = op["ids"]
                    .as_array()?
                    .iter()
                    .map(|v| {
                        format!(
                            "{}:{}",
                            v[0].as_str().unwrap_or(""),
                            v[1].as_u64().unwrap_or(0)
                        )
                    })
                    .collect();
                Some(format!("d:{}:{}", op["s"].as_str()?, ids.join(",")))
            }
            _ => None,
        }
    }

    /// Apply a batch of client ops (idempotent, deduplicated).
    /// Body: `{"client_id": str, "base_rev": int, "ops": [...]}`.
    pub fn apply_ops(
        &self,
        doc_id: &str,
        client_id: &str,
        ops: &[Value],
        base_rev: Option<usize>,
    ) -> Value {
        let mut docs = self.docs.lock().unwrap();
        let doc = Self::ensure_locked(&mut docs, doc_id);
        // Ops the client has already seen since base_rev are skipped from
        // the reply (they applied them already); ops are appended in order.
        let mut applied: Vec<Value> = Vec::new();
        let mut catchup: Vec<Value> = Vec::new();
        for op in ops {
            let Some(key) = Self::op_key(op) else {
                continue;
            };
            if doc.seen.contains(&key) {
                continue;
            }
            doc.seen.insert(key);
            // best-effort text projection: apply the op to local text
            project_op(&mut doc.text, op);
            // mirror onto the durable tombstone-RGA (same positions)
            doc.rga.apply_op(client_id, op);
            doc.log.push(op.clone());
            doc.rev += 1;
            applied.push(op.clone());
        }
        // presence bump: reflect activity on the author's entry if present
        if !applied.is_empty() && !client_id.is_empty() {
            if let Some(p) = doc.presence.get_mut(client_id) {
                p["updated"] = json!(now_f64());
            }
        }
        // reply matches Python: all ops since base_rev (0 -> whole log)
        let base = base_rev.unwrap_or(0);
        if base < doc.rev {
            catchup = doc.log.iter().skip(base).cloned().collect();
        }
        let r = json!({
            "doc_id": doc_id,
            "rev": doc.rev,
            "applied": applied,
            "ops": catchup,
            "text": doc.text,
        });
        drop(docs);
        if !applied.is_empty() {
            self.emit(
                doc_id,
                json!({"type":"ops","doc_id":doc_id,"ops":applied,"text":self.text(doc_id)}),
            );
        }
        r
    }

    fn text(&self, doc_id: &str) -> String {
        self.docs
            .lock()
            .unwrap()
            .get(doc_id)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    }

    /// Merge a client's full-text snapshot into the hub (common prefix /
    /// suffix diff → local insert/delete ops), matching Python sync_text.
    pub fn sync_text(&self, doc_id: &str, _client_id: &str, text: &str) -> Value {
        let mut docs = self.docs.lock().unwrap();
        let doc = Self::ensure_locked(&mut docs, doc_id);
        let cur = doc.text.clone();
        let text = text.to_string();
        if cur == text {
            return Self::snapshot(doc_id, doc);
        }
        let max_i = cur.len().min(text.len());
        let mut i = 0;
        let cb = cur.as_bytes();
        let tb = text.as_bytes();
        while i < max_i && cb[i] == tb[i] {
            i += 1;
        }
        let mut j = 0;
        while j < (cur.len() - i)
            && j < (text.len() - i)
            && cb[cur.len() - 1 - j] == tb[text.len() - 1 - j]
        {
            j += 1;
        }
        let del_start = i;
        let del_end = cur.len() - j;
        let insert_text = &text[i..text.len() - j];

        let mut ops: Vec<Value> = Vec::new();
        if del_end > del_start {
            let ids: Vec<Value> = (del_start..del_end)
                .map(|idx| json!([format!("{del_start}-{idx}"), idx]))
                .collect();
            ops.push(json!({"t":"delete","s":_client_id,"ids":ids}));
        }
        if !insert_text.is_empty() {
            ops.push(json!({
                "t":"insert","s":_client_id,"b":del_start,"n":insert_text.chars().count(),
                "chars": insert_text, "originSite":"","originSeq":0
            }));
        }
        let mut applied: Vec<Value> = Vec::new();
        for op in ops {
            if let Some(key) = Self::op_key(&op) {
                if doc.seen.insert(key) {
                    project_op(&mut doc.text, &op);
                    doc.rga.apply_op(_client_id, &op);
                    doc.log.push(op.clone());
                    doc.rev += 1;
                    applied.push(op);
                }
            }
        }
        let snap = Self::snapshot(doc_id, doc);
        drop(docs);
        if !applied.is_empty() {
            self.emit(
                doc_id,
                json!({"type":"ops","doc_id":doc_id,"ops":applied,"text":self.text(doc_id)}),
            );
        }
        snap
    }

    /// Rebase the collaboration state onto authoritative text (after a full
    /// save) while keeping live subscribers. Python clones the doc and keeps
    /// subscribers; we parallel that with a fresh state + resync event.
    pub fn resync(&self, doc_id: &str, text: &str) -> Value {
        {
            let mut docs = self.docs.lock().unwrap();
            let doc = CollabDoc {
                rev: 0,
                text: text.to_string(),
                log: Vec::new(),
                seen: std::collections::HashSet::new(),
                presence: HashMap::new(),
                rga: RgaSeq::from_text(text),
            };
            docs.insert(doc_id.to_string(), doc);
        }
        self.emit(
            doc_id,
            json!({"type":"resync","doc_id":doc_id,"rev":0,"text":text}),
        );
        self.state(doc_id)
    }

    /// Announce a client (cursor shared) or leave (cursor `null`).
    pub fn set_presence(
        &self,
        doc_id: &str,
        client_id: &str,
        user: &str,
        cursor: Value,
        avatar: Option<&str>,
    ) -> Value {
        let mut docs = self.docs.lock().unwrap();
        let doc = Self::ensure_locked(&mut docs, doc_id);
        Self::prune_stale(&mut doc.presence);
        if cursor.is_null() || client_id.is_empty() {
            doc.presence.remove(client_id);
        } else {
            let mut presence = json!({
                "client": client_id,
                "user": if user.is_empty() { client_id } else { user },
                "cursor": cursor,
                "updated": now_f64(),
                "agent": client_id.starts_with("agent="),
            });
            if let Some(avatar_url) = avatar {
                presence["avatar"] = json!(avatar_url);
            }
            doc.presence.insert(client_id.to_string(), presence);
        }
        let clients_json: Vec<Value> = doc.presence.values().cloned().collect();
        drop(docs);
        if !client_id.is_empty() {
            self.emit(
                doc_id,
                json!({"type":"presence","doc_id":doc_id,"clients":clients_json}),
            );
        }
        json!({ "clients": clients_json })
    }

    pub fn clients(&self, doc_id: &str) -> Value {
        let mut docs = self.docs.lock().unwrap();
        let clients = match docs.get_mut(doc_id) {
            Some(d) => {
                Self::prune_stale(&mut d.presence);
                d.presence.values().cloned().collect::<Vec<Value>>()
            }
            None => Vec::new(),
        };
        json!({ "clients": clients })
    }

    /// Drop presence entries that stopped announcing. The client re-announces
    /// on a heartbeat (~30s); a hard tab close skips the leave POST (fetch on
    /// beforeunload is best-effort), so without this ghosts linger forever.
    fn prune_stale(presence: &mut HashMap<String, Value>) {
        let cutoff = now_f64() - 90.0;
        presence.retain(|_, p| p["updated"].as_f64().unwrap_or(0.0) >= cutoff);
    }

    /// Register a subscriber for a document's live events.
    pub fn subscribe(&self, doc_id: &str) -> tokio::sync::broadcast::Receiver<String> {
        let mut tx = self.tx.lock().unwrap();
        let sender = tx
            .entry(doc_id.to_string())
            .or_insert_with(|| tokio::sync::broadcast::channel::<String>(64).0)
            .clone();
        sender.subscribe()
    }

    fn emit(&self, doc_id: &str, event: Value) {
        let tx = self.tx.lock().unwrap();
        if let Some(sender) = tx.get(doc_id) {
            let _ = sender.send(event.to_string());
        }
    }
}

/// Project an op onto the hub's plain text (best-effort; converges because
/// all ops funnel through sync_text which always produces state text).
fn project_op(text: &mut String, op: &Value) {
    match op["t"].as_str() {
        Some("insert") => {
            let at = op["b"].as_u64().unwrap_or(0) as usize;
            let chars: &str = op["chars"].as_str().unwrap_or("");
            if at <= text.len() {
                text.insert_str(at, chars);
            }
        }
        Some("delete") => {
            if let Some(ids) = op["ids"].as_array() {
                // ids are positional hints ["i-j", idx] in the sync_text path.
                // Removing highest-first means lower indices never shift.
                let mut idxs: Vec<usize> = ids
                    .iter()
                    .filter_map(|v| v.get(1)?.as_u64().map(|u| u as usize))
                    .collect();
                idxs.sort_unstable_by(|a, b| b.cmp(a)); // descending
                let mut chars: Vec<char> = text.chars().collect();
                for idx in idxs {
                    if idx < chars.len() {
                        chars.remove(idx);
                    }
                }
                *text = chars.into_iter().collect();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_text_basic_insert() {
        let hub = CollabHub::new();
        let snap = hub.sync_text("doc-1", "c1", "hello world");
        assert_eq!(snap["text"], "hello world");
        assert_eq!(snap["rev"], 1);
        assert_eq!(snap["ops"].as_array().unwrap().len(), 1);
        assert_eq!(hub.rev("doc-1"), 1);
    }

    #[test]
    fn sync_text_common_prefix_suffix_diff() {
        let hub = CollabHub::new();
        hub.sync_text("doc-1", "c1", "hello brave world");
        let snap = hub.sync_text("doc-1", "c2", "hello new world");
        assert_eq!(snap["text"], "hello new world");
        // seed insert (rev 1) + delete + insert = 3
        assert_eq!(snap["rev"], 3);
    }

    #[test]
    fn state_returns_clients_and_ops() {
        let hub = CollabHub::new();
        hub.sync_text("doc-1", "c1", "abc");
        hub.set_presence("doc-1", "c1", "Alice", json!({"pos": 0}), None);
        hub.set_presence("doc-1", "agent=writer", "Writer", json!({"pos": 1}), None);
        let state = hub.state("doc-1");
        let clients = state["clients"].as_array().unwrap();
        assert_eq!(clients.len(), 2);
        let agent = clients
            .iter()
            .find(|c| c["client"] == "agent=writer")
            .unwrap();
        assert!(agent["agent"].as_bool().unwrap());
    }

    #[test]
    fn apply_ops_dedupes() {
        let hub = CollabHub::new();
        let op =
            json!({"t":"insert","s":"x","b":0,"n":3,"chars":"abc","originSite":"","originSeq":0});
        let a = hub.apply_ops("doc-1", "c1", std::slice::from_ref(&op), None);
        assert_eq!(a["applied"].as_array().unwrap().len(), 1);
        assert_eq!(hub.rev("doc-1"), 1);
        let b = hub.apply_ops("doc-1", "c1", &[op], None);
        assert_eq!(
            b["applied"].as_array().unwrap().len(),
            0,
            "duplicate must be skipped"
        );
        assert_eq!(hub.rev("doc-1"), 1);
    }

    #[test]
    fn resync_rebases() {
        let hub = CollabHub::new();
        hub.sync_text("doc-1", "c1", "old content");
        let snap = hub.resync("doc-1", "authoritative");
        assert_eq!(snap["text"], "authoritative");
        assert_eq!(hub.rev("doc-1"), 0, "resync resets the op log");
    }

    #[test]
    fn f122_set_presence_with_avatar() {
        let hub = CollabHub::new();
        hub.set_presence(
            "doc-1",
            "c1",
            "Alice",
            json!({"pos": 0}),
            Some("https://example.com/avatar.png"),
        );
        let state = hub.state("doc-1");
        let clients = state["clients"].as_array().unwrap();
        assert_eq!(clients.len(), 1);
        assert_eq!(clients[0]["user"], "Alice");
        assert_eq!(clients[0]["avatar"], "https://example.com/avatar.png");
        hub.set_presence("doc-1", "c2", "Bob", json!({"pos": 1}), None);
        let state = hub.state("doc-1");
        let clients = state["clients"].as_array().unwrap();
        assert_eq!(clients.len(), 2);
        let bob = clients.iter().find(|c| c["client"] == "c2").unwrap();
        assert!(bob.get("avatar").is_none());
    }

    #[test]
    fn rga_mirror_tracks_text_after_sync_and_delete() {
        let hub = CollabHub::new();
        hub.sync_text("doc-rga", "c1", "hello world");
        hub.sync_text("doc-rga", "c2", "hello brave new world");
        {
            let docs = hub.docs.lock().unwrap();
            let d = docs.get("doc-rga").unwrap();
            assert_eq!(d.rga.text(), d.text, "RGA projection must equal hub text");
            assert!(d.rga.nodes.iter().any(|n| !n.tombstone));
        }
        // Delete the extra words back out: nodes are tombstoned, never removed.
        hub.sync_text("doc-rga", "c1", "hello world");
        {
            let docs = hub.docs.lock().unwrap();
            let d = docs.get("doc-rga").unwrap();
            assert_eq!(d.rga.text(), d.text);
            assert!(
                d.rga.nodes.iter().any(|n| n.tombstone),
                "deletes must leave tombstones, not shrink the RGA"
            );
        }
    }

    #[test]
    fn rga_applies_external_ops_with_tombstones() {
        let hub = CollabHub::new();
        let op1 =
            json!({"t":"insert","s":"a","b":0,"n":5,"chars":"hello","originSite":"","originSeq":0});
        hub.apply_ops("doc-op", "a", std::slice::from_ref(&op1), None);
        let del = json!({"t":"delete","s":"b","ids":[["0-1",1],["0-3",3]]});
        hub.apply_ops("doc-op", "b", std::slice::from_ref(&del), None);
        {
            let docs = hub.docs.lock().unwrap();
            let d = docs.get("doc-op").unwrap();
            assert_eq!(d.text, "hlo");
            assert_eq!(d.rga.text(), d.text);
            assert_eq!(d.rga.nodes.len(), 5, "tombstones stay in the RGA");
            assert_eq!(d.rga.nodes.iter().filter(|n| n.tombstone).count(), 2);
        }
    }

    #[tokio::test]
    async fn durable_snapshot_restores_after_restart() {
        let dir = std::env::temp_dir()
            .join("wo-collab-test")
            .join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let persist_dir = dir.join("collab");

        let hub = CollabHub {
            docs: Mutex::new(HashMap::new()),
            tx: Mutex::new(HashMap::new()),
            persist_dir: Some(persist_dir.clone()),
        };
        hub.sync_text("doc-d", "c1", "durable text");
        hub.sync_text("doc-d", "c2", "durable edited text");
        assert_eq!(hub.rev("doc-d"), 2);
        hub.persist("doc-d").await;
        assert!(
            persist_dir.join("doc-d.json").exists(),
            "snapshot file must be written"
        );

        // Simulate a docserver restart: a fresh hub with the same data dir.
        let hub2 = CollabHub {
            docs: Mutex::new(HashMap::new()),
            tx: Mutex::new(HashMap::new()),
            persist_dir: Some(persist_dir.clone()),
        };
        assert!(
            hub2.restore("doc-d").await,
            "restore must load the snapshot"
        );
        assert_eq!(hub2.rev("doc-d"), 2);
        assert_eq!(hub2.state("doc-d")["text"], "durable edited text");
        // Dedup keys survive: re-applying an already-seen op is a no-op.
        let op = json!({"t":"insert","s":"c2","b":8,"n":7,"chars":"edited ","originSite":"","originSeq":0});
        let r = hub2.apply_ops("doc-d", "c2", std::slice::from_ref(&op), None);
        assert_eq!(r["applied"].as_array().unwrap().len(), 0);
        assert_eq!(hub2.rev("doc-d"), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── P5: durable version history + restore ───────────────────────────

    /// A hub with its own temp persist dir (the restart-test pattern).
    fn versioned_hub(tag: &str) -> (CollabHub, std::path::PathBuf) {
        let dir = std::env::temp_dir()
            .join("wo-collab-test")
            .join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hub = CollabHub {
            docs: Mutex::new(HashMap::new()),
            tx: Mutex::new(HashMap::new()),
            persist_dir: Some(dir.join("collab")),
        };
        (hub, dir)
    }

    /// Every synced checkpoint rolls into the durable version history: one
    /// file per archived revision, listed newest first with ts/chars/preview,
    /// and the live revision riding alongside. (The second sync lands two ops
    /// — the "first draft"→"second, expanded draft" diff is delete+insert — so
    /// revisions are op counts, not sync counts; the archive tracks whatever
    /// revision the snapshot carried.)
    #[tokio::test]
    async fn version_archive_tracks_sync_checkpoints() {
        let (hub, dir) = versioned_hub("vh");
        hub.sync_text("doc-v", "c1", "first draft");
        hub.persist("doc-v").await;
        hub.sync_text("doc-v", "c2", "second, expanded draft");
        hub.persist("doc-v").await;
        let vdir = dir.join("collab").join("versions").join("doc-v");
        let mut files: Vec<usize> = std::fs::read_dir(&vdir)
            .unwrap()
            .flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_string_lossy()
                    .strip_suffix(".json")
                    .and_then(|s| s.parse::<usize>().ok())
            })
            .collect();
        files.sort_unstable();
        assert_eq!(files, vec![1, 3], "each archived revision keeps its file");
        let h = hub.history("doc-v").await;
        assert_eq!(h["doc_id"], "doc-v");
        let live = hub.rev("doc-v");
        assert_eq!(h["rev"], live, "the live revision rides the history");
        let versions = h["versions"].as_array().unwrap();
        assert_eq!(versions.len(), 2, "two archived revisions");
        assert_eq!(versions[0]["rev"], live, "newest first");
        let second = "second, expanded draft";
        assert_eq!(versions[0]["chars"], second.chars().count());
        assert_eq!(versions[1]["rev"], 1);
        assert_eq!(versions[1]["preview"], "first draft");
        assert_eq!(
            hub.version_text("doc-v", 1).await.as_deref(),
            Some("first draft"),
            "the archived text is recoverable"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A document with no archived revisions lists an EMPTY history (an
    /// honest empty, not an error) and `version_text` answers None.
    #[tokio::test]
    async fn history_is_honestly_empty_without_archives() {
        let (hub, dir) = versioned_hub("ve");
        hub.sync_text("doc-e", "c1", "never persisted");
        let h = hub.history("doc-e").await;
        assert_eq!(h["versions"].as_array().unwrap().len(), 0);
        assert_eq!(h["rev"], 1);
        assert!(hub.version_text("doc-e", 1).await.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Restore rides the normal op path: the text goes back, the log keeps
    /// its continuity (rev grows — deletes and re-inserts, tombstones stay),
    /// live subscribers get the ops event, and the restore itself archives
    /// as a new revision.
    #[tokio::test]
    async fn restore_version_converges_live_state_and_stays_undoable() {
        let (hub, dir) = versioned_hub("vr");
        hub.sync_text("doc-r", "c1", "the original text");
        hub.persist("doc-r").await;
        hub.sync_text("doc-r", "c2", "the original text, heavily edited");
        hub.persist("doc-r").await;
        let mut rx = hub.subscribe("doc-r");

        let snap = hub.restore_version("doc-r", 1).await.expect("rev 1 archived");
        assert_eq!(snap["text"], "the original text", "the version text is back");
        assert_eq!(
            hub.state("doc-r")["text"],
            "the original text",
            "the live state must converge to the restored text"
        );
        // The restore is an EDIT: rev grew past 2 (delete + re-insert ops).
        let new_rev = hub.rev("doc-r");
        assert!(new_rev > 2, "restore must land as new ops, got {new_rev}");
        // And a subscriber saw it.
        let evt = tokio::time::timeout(std::time::Duration::from_millis(200), rx.recv())
            .await
            .expect("an event")
            .expect("a payload");
        assert!(evt.contains("\"ops\""), "live editors get the ops: {evt}");
        // The restore itself is archived (undoable), pruning the head if at cap.
        hub.persist("doc-r").await;
        let vdir = dir.join("collab").join("versions").join("doc-r");
        assert!(
            vdir.join(format!("{new_rev}.json")).exists(),
            "the restore lands in the archive too"
        );
        // Unknown revision → honest None.
        assert!(hub.restore_version("doc-r", 99).await.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The archive prunes to MAX_VERSIONS files, oldest revisions dropped
    /// first (the store's version discipline).
    #[tokio::test]
    async fn version_archive_prunes_to_the_cap() {
        let (hub, dir) = versioned_hub("vp");
        for i in 0..8 {
            // A growing prefix: every sync is a fresh insert at a fresh
            // offset, so each checkpoint advances the revision exactly once
            // (no dedup collapse) and archives its own version file.
            hub.sync_text("doc-p", "c1", &"a".repeat(i + 1));
            hub.persist("doc-p").await;
        }
        let vdir = dir.join("collab").join("versions").join("doc-p");
        CollabHub::prune_versions(&vdir, 3);
        let mut left: Vec<usize> = std::fs::read_dir(&vdir)
            .unwrap()
            .flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_string_lossy()
                    .strip_suffix(".json")
                    .and_then(|s| s.parse::<usize>().ok())
            })
            .collect();
        left.sort_unstable();
        assert_eq!(left, vec![6, 7, 8], "the newest revisions survive");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The global index lists every persisted document snapshot with its
    /// live revision, size and archived-version count — the shape
    /// `/api/collab/history` serves.
    #[tokio::test]
    async fn persisted_documents_lists_every_snapshot() {
        let (hub, dir) = versioned_hub("vi");
        hub.sync_text("doc-a", "c1", "alpha document text");
        hub.persist("doc-a").await;
        hub.sync_text("doc-b", "c1", "bravo");
        hub.persist("doc-b").await;
        let docs = hub.persisted_documents().await;
        let ids: Vec<&str> = docs
            .iter()
            .filter_map(|d| d["doc_id"].as_str())
            .collect();
        assert!(ids.contains(&"doc-a") && ids.contains(&"doc-b"), "{ids:?}");
        let a = docs.iter().find(|d| d["doc_id"] == "doc-a").unwrap();
        assert_eq!(a["rev"], 1);
        assert_eq!(a["chars"], "alpha document text".chars().count());
        assert_eq!(a["versions"], 1, "one archived revision so far");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Path-traversal guard: an id that cannot name a file gets no versions
    /// dir (the API layer's valid_doc_id re-checked at the file seam).
    #[test]
    fn unsafe_doc_ids_get_no_versions_dir() {
        let (hub, dir) = versioned_hub("vs");
        for evil in ["../evil", "a/b", "a\\b", ".hidden", ""] {
            assert!(
                hub.versions_dir(evil).is_none(),
                "{evil:?} must not name a directory"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Session & document-lifecycle exports for the OO→WO wasm boundary
//! (PORT-PLAN R2 / ORM-01 `collab` + `document` core rows).
//!
//! OO keeps connection state on the `asc_docs_api` JS instance (docId,
//! token, server version, changes URL) and the user identity in an
//! `asc_CUserInfo`. WO keeps it here, in one process-global session store —
//! one wasm module == one editor instance, exactly like one OO api object —
//! and serves it through OO-named exports (`#[wasm_bindgen(js_name)]`
//! aliases only, per D4; Rust stays snake_case):
//!
//! | OO row (ORM-01)                  | export                                  |
//! |----------------------------------|-----------------------------------------|
//! | `asc_setDocId` / `asc_setToken` / `asc_setServerVersion` / `asc_setUrlChanges` | `set_doc_id` / `set_token` / `set_server_version` / `set_url_changes` (+ `asc_get*` pull getters) |
//! | `asc_SetUserId` / `asc_putUserId`, `asc_SetUserName` / `asc_putUserName`, `asc_SetUserColor` | `set_user_id` / `set_user_name` / `set_user_color` |
//! | `asc_getUserId` / `asc_getUserName` | `get_user_id` / `get_user_name`      |
//! | `asc_CUserInfo` (data-class ctor) | `WasmUserInfo` blob via `set_user_info` / `get_user_info` |
//! | `asc_isSupportFeature`           | `is_support_feature` (static capability table) |
//! | `asc_getTitle` / `asc_getCreator` / `asc_getSubject` / … | `WasmDocInfo` blob via `get_doc_info` + the per-field getters, read from the parsed model's `CoreProperties` |
//! | `asc_coAuthoringDisconnect`      | `asc_co_authoring_disconnect` — flips the session to disconnected *and* pushes the `WsEvent::CoAuthoringDisconnect` frame (ORM-01 row 12) |
//!
//! The event-only `coAuthoringDisconnect` export lives in [`crate::events`];
//! the OO-named session one here is the lifecycle-aware entry point the UI
//! should call (D4 alias over the same push channel).
//!
//! Session state is per editor instance, not per document handle, so
//! `release_document` does not touch it; `reset_session` restores the
//! pristine state (OO `asc_docs_api` re-construction, editor re-init).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::events::{push, WsEvent};

// ── Wire types (D2: serde blobs, camelCase = OO wire schema) ─────────

/// OO `asc_CUserInfo` — the editor's user identity blob (ORM-03 collab row).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmUserInfo {
    /// User id as announced by the collaboration server ("" when local-only).
    pub id: String,
    /// Display name ("" when unset).
    pub username: String,
    pub firstname: Option<String>,
    pub lastname: Option<String>,
    /// Presence color, `"rrggbb"` hex or `"#rrggbb"` (OO ships an
    /// `{r,g,b,a}` object; WO serves the hex form the UI already uses).
    pub color: Option<String>,
}

/// Document-info blob: the parsed model's `docProps/core.xml` properties
/// (OO serves these as ~20 individual `asc_get*` engine-query rows; D2
/// consolidates them into one blob plus per-field getters for the named
/// rows).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmDocInfo {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub keywords: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub last_modified_by: Option<String>,
    pub created: Option<String>,
    pub modified: Option<String>,
    pub category: Option<String>,
    pub revision: Option<String>,
}

impl WasmDocInfo {
    fn from_core(props: &wo_ooxml::model::CoreProperties) -> Self {
        WasmDocInfo {
            title: props.title.clone(),
            subject: props.subject.clone(),
            creator: props.creator.clone(),
            keywords: props.keywords.clone(),
            description: props.description.clone(),
            language: props.language.clone(),
            last_modified_by: props.last_modified_by.clone(),
            created: props.created.clone(),
            modified: props.modified.clone(),
            category: props.category.clone(),
            revision: props.revision.clone(),
        }
    }
}

// ── Session store (one wasm module == one editor instance) ───────────

#[derive(Debug, Clone)]
struct SessionState {
    doc_id: Option<String>,
    token: Option<String>,
    server_version: Option<String>,
    url_changes: Option<String>,
    user: WasmUserInfo,
    /// `false` after `asc_coAuthoringDisconnect` until `reset_session`.
    connected: bool,
}

impl Default for SessionState {
    fn default() -> Self {
        SessionState {
            doc_id: None,
            token: None,
            server_version: None,
            url_changes: None,
            user: WasmUserInfo::default(),
            connected: true,
        }
    }
}

static SESSION: OnceLock<Mutex<SessionState>> = OnceLock::new();

fn session() -> &'static Mutex<SessionState> {
    SESSION.get_or_init(|| Mutex::new(SessionState::default()))
}

/// Native-`cargo test`-only serialization: session tests mutate one global
/// store, so they hold this while running (tests run in parallel threads).
#[cfg(test)]
static SESSION_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn session_test_lock() -> std::sync::MutexGuard<'static, ()> {
    match SESSION_TEST_LOCK.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// ── Session/connection fields (collab engine-mutation rows) ──────────

/// OO `asc_setDocId` — the collaboration server's document id.
#[wasm_bindgen(js_name = asc_setDocId)]
pub fn set_doc_id(doc_id: &str) {
    session().lock().unwrap().doc_id = Some(doc_id.to_string());
}

/// Pull getter for the session doc id (`None`/`null` until set).
#[wasm_bindgen(js_name = getDocId)]
pub fn get_doc_id() -> Option<String> {
    session().lock().unwrap().doc_id.clone()
}

/// OO `asc_setToken` — the collaboration JWT.
#[wasm_bindgen(js_name = asc_setToken)]
pub fn set_token(token: &str) {
    session().lock().unwrap().token = Some(token.to_string());
}

/// Pull getter for the session token.
#[wasm_bindgen(js_name = getToken)]
pub fn get_token() -> Option<String> {
    session().lock().unwrap().token.clone()
}

/// OO `asc_setServerVersion` — the collaboration server's build/version.
#[wasm_bindgen(js_name = asc_setServerVersion)]
pub fn set_server_version(version: &str) {
    session().lock().unwrap().server_version = Some(version.to_string());
}

/// Pull getter for the server version.
#[wasm_bindgen(js_name = getServerVersion)]
pub fn get_server_version() -> Option<String> {
    session().lock().unwrap().server_version.clone()
}

/// OO `asc_setUrlChanges` — the changes-stream URL for co-editing.
#[wasm_bindgen(js_name = asc_setUrlChanges)]
pub fn set_url_changes(url: &str) {
    session().lock().unwrap().url_changes = Some(url.to_string());
}

/// Pull getter for the changes URL.
#[wasm_bindgen(js_name = getUrlChanges)]
pub fn get_url_changes() -> Option<String> {
    session().lock().unwrap().url_changes.clone()
}

// ── User identity (asc_CUserInfo blob + asc_getUserName/getUserId) ───

/// OO `asc_SetUserId` / `asc_putUserId` (two SDK spellings of the same
/// setter — both aliases land here).
#[wasm_bindgen(js_name = asc_SetUserId)]
pub fn set_user_id(user_id: &str) {
    session().lock().unwrap().user.id = user_id.to_string();
}

/// OO `asc_putUserId` — UI-facing alias of `asc_SetUserId`.
#[wasm_bindgen(js_name = asc_putUserId)]
pub fn put_user_id(user_id: &str) {
    set_user_id(user_id);
}

/// OO `asc_SetUserName` / `asc_putUserName`.
#[wasm_bindgen(js_name = asc_SetUserName)]
pub fn set_user_name(user_name: &str) {
    session().lock().unwrap().user.username = user_name.to_string();
}

/// OO `asc_putUserName` — UI-facing alias of `asc_SetUserName`.
#[wasm_bindgen(js_name = asc_putUserName)]
pub fn put_user_name(user_name: &str) {
    set_user_name(user_name);
}

/// OO `asc_SetUserColor` — presence color for foreign carets/chips.
#[wasm_bindgen(js_name = asc_SetUserColor)]
pub fn set_user_color(color: &str) {
    session().lock().unwrap().user.color = Some(color.to_string());
}

/// OO `asc_getUserId` — the current user id (`""` before any setter ran).
#[wasm_bindgen(js_name = asc_getUserId)]
pub fn get_user_id() -> String {
    session().lock().unwrap().user.id.clone()
}

/// OO `asc_getUserName` — the current display name (`""` before any
/// setter ran; OO returns `''` in the same situation).
#[wasm_bindgen(js_name = asc_getUserName)]
pub fn get_user_name() -> String {
    session().lock().unwrap().user.username.clone()
}

/// Install the whole identity blob at once (the WO name of OO's
/// `asc_CUserInfo` constructor + `sendCommand` handshake). Accepts the
/// camelCase `WasmUserInfo` schema; returns the canonical blob.
#[wasm_bindgen(js_name = setUserInfo)]
pub fn set_user_info(json: &str) -> Result<String, String> {
    let user: WasmUserInfo =
        serde_json::from_str(json).map_err(|e| format!("Invalid user info JSON: {e}"))?;
    *session().lock().unwrap() = SessionState {
        user: user.clone(),
        ..SessionState::default()
    };
    serde_json::to_string(&user).map_err(|e| format!("JSON error: {e}"))
}

/// Read back the identity blob (canonical `WasmUserInfo` JSON).
#[wasm_bindgen(js_name = getUserInfo)]
pub fn get_user_info() -> Result<String, String> {
    serde_json::to_string(&session().lock().unwrap().user).map_err(|e| format!("JSON error: {e}"))
}

// ── Feature support (asc_isSupportFeature, Main's 1 call site) ───────

/// Capabilities the WO engine can honestly answer `true` for today. This
/// is the static half of OO's feature detection (`asc_isSupportFeature`
/// gates Main-controller affordances); features outside the table return
/// `false`, so new engine capabilities land here as they ship. Matching is
/// case-insensitive (OO's call sites pass mixed-case feature names).
const SUPPORTED_FEATURES: &[&str] = &[
    // insert_text/delete_selection + apply_structure_op over the typed model
    "support-text-editing",
    // set_property/get_property blobs + apply_formatting
    "support-text-formatting",
    // undo/redo snapshot stack
    "support-undo-redo",
    // spell_load_dictionary/spell_check_word/spell_suggest
    "support-spellcheck",
    // spell_load_hyphenation/spell_hyphenate
    "support-hyphenation",
];

/// OO `asc_isSupportFeature` — feature detection for the UI shell.
#[wasm_bindgen(js_name = asc_isSupportFeature)]
pub fn is_support_feature(feature: &str) -> bool {
    SUPPORTED_FEATURES
        .iter()
        .any(|f| f.eq_ignore_ascii_case(feature))
}

// ── Document info (document engine-query rows) ───────────────────────

fn core_props(doc_handle: u32) -> Result<wo_ooxml::model::CoreProperties, String> {
    let store = super::DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let doc = store
        .get(&doc_handle)
        .ok_or_else(|| format!("Document handle {doc_handle} not found"))?;
    Ok(doc.core_properties.clone())
}

/// Document-info blob for a parsed document (camelCase `WasmDocInfo`
/// schema; `null` fields for core properties the part does not carry).
#[wasm_bindgen(js_name = asc_getDocInfo)]
pub fn get_doc_info(doc_handle: u32) -> Result<String, String> {
    let info = WasmDocInfo::from_core(&core_props(doc_handle)?);
    serde_json::to_string(&info).map_err(|e| format!("JSON error: {e}"))
}

fn doc_info_field(
    doc_handle: u32,
    pick: fn(&WasmDocInfo) -> &Option<String>,
) -> Result<String, String> {
    let info = WasmDocInfo::from_core(&core_props(doc_handle)?);
    Ok(pick(&info).clone().unwrap_or_default())
}

/// OO `asc_getTitle`.
#[wasm_bindgen(js_name = asc_getTitle)]
pub fn get_title(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.title)
}

/// OO `asc_getSubject`.
#[wasm_bindgen(js_name = asc_getSubject)]
pub fn get_subject(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.subject)
}

/// OO `asc_getCreator` (docProps `dc:creator`).
#[wasm_bindgen(js_name = asc_getCreator)]
pub fn get_creator(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.creator)
}

/// OO `asc_getKeywords`.
#[wasm_bindgen(js_name = asc_getKeywords)]
pub fn get_keywords(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.keywords)
}

/// OO `asc_getDescription`.
#[wasm_bindgen(js_name = asc_getDescription)]
pub fn get_description(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.description)
}

/// OO `asc_getLanguage`.
#[wasm_bindgen(js_name = asc_getLanguage)]
pub fn get_language(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.language)
}

/// OO `asc_getLastModifiedBy` (docProps `cp:lastModifiedBy`).
#[wasm_bindgen(js_name = asc_getLastModifiedBy)]
pub fn get_last_modified_by(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.last_modified_by)
}

/// OO `asc_getCreated` (docProps `dcterms:created`).
#[wasm_bindgen(js_name = asc_getCreated)]
pub fn get_created(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.created)
}

/// OO `asc_getModified` (docProps `dcterms:modified`).
#[wasm_bindgen(js_name = asc_getModified)]
pub fn get_modified(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.modified)
}

/// OO `asc_getCategory`.
#[wasm_bindgen(js_name = asc_getCategory)]
pub fn get_category(doc_handle: u32) -> Result<String, String> {
    doc_info_field(doc_handle, |i| &i.category)
}

// ── Lifecycle: disconnect + reset ────────────────────────────────────

/// OO `asc_coAuthoringDisconnect` (ORM-01 row 12): the app drops the
/// co-editing session. Marks the session disconnected and pushes the
/// `WsEvent::CoAuthoringDisconnect` frame the UI banner listens for —
/// the lifecycle-aware sibling of `events::coAuthoringDisconnect`.
#[wasm_bindgen(js_name = asc_coAuthoringDisconnect)]
pub fn asc_co_authoring_disconnect(reason: &str) {
    session().lock().unwrap().connected = false;
    let _ = push(WsEvent::CoAuthoringDisconnect {
        reason: reason.to_string(),
    });
}

/// Pull getter: is the session still connected? (`false` between
/// `asc_coAuthoringDisconnect` and the next `reset_session`.)
#[wasm_bindgen(js_name = sessionIsConnected)]
pub fn session_is_connected() -> bool {
    session().lock().unwrap().connected
}

/// Reset the session to the pristine state (OO re-`asc_docs_api` on editor
/// re-init): connection fields, identity, and the connected flag.
#[wasm_bindgen(js_name = resetSession)]
pub fn reset_session() {
    *session().lock().unwrap() = SessionState::default();
}

/// Drop session state for tests (same reset, no wasm export alias).
#[cfg(test)]
pub(crate) fn reset_session_for_test() {
    reset_session();
}

// ── Macro recorder (record engine ops, replay them) ──────────────────

/// One recorded step: the engine op name (an `apply_structure_op_with_value`
/// arm, e.g. `insert-table`, `change-case-upper`) and the value it was
/// dispatched with (`""` for the ops that take none).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WasmMacroStep {
    pub op: String,
    pub value: String,
}

/// Recorder state: one capture window at a time. Steps fed while the window
/// is paused are dropped (pause = "do not capture what I do now"); playback
/// re-dispatches the recorded steps through the same engine arms and keeps
/// them, so one macro can replay any number of times (`runs` counts how).
#[derive(Debug, Default)]
struct MacroState {
    recording: bool,
    paused: bool,
    steps: Vec<WasmMacroStep>,
    runs: u32,
}

thread_local! {
    /// Thread-local rather than a `static Mutex` like [`SESSION`]: the
    /// recorder is single-editor UI state, and under native `cargo test`
    /// every test thread starts pristine without needing a test lock.
    static MACRO: std::cell::RefCell<MacroState> = std::cell::RefCell::new(MacroState::default());
}

fn macro_with<T>(f: impl FnOnce(&mut MacroState) -> T) -> T {
    MACRO.with(|m| f(&mut m.borrow_mut()))
}

/// Start a fresh capture window (any previously recorded steps are dropped).
/// Err while a recording is already running — stop it first.
#[wasm_bindgen(js_name = macroRecordStart)]
pub fn macro_record_start() -> Result<String, String> {
    macro_with(|m| {
        if m.recording {
            return Err("a macro is already recording".to_string());
        }
        *m = MacroState {
            recording: true,
            ..MacroState::default()
        };
        Ok("recording macro".to_string())
    })
}

/// Close the capture window. The steps stay and can be replayed.
#[wasm_bindgen(js_name = macroRecordStop)]
pub fn macro_record_stop() -> Result<String, String> {
    macro_with(|m| {
        if !m.recording {
            return Err("no macro is recording".to_string());
        }
        m.recording = false;
        m.paused = false;
        Ok(format!("macro recorded ({} ops)", m.steps.len()))
    })
}

/// Set the capture window's paused flag: `true` drops every step fed until
/// the flag goes back to `false`. Err when nothing is recording.
#[wasm_bindgen(js_name = macroPauseRecording)]
pub fn macro_pause_recording(paused: bool) -> Result<String, String> {
    macro_with(|m| {
        if !m.recording {
            return Err("no macro is recording".to_string());
        }
        m.paused = paused;
        Ok(if paused {
            "macro recording paused".to_string()
        } else {
            "macro recording resumed".to_string()
        })
    })
}

/// Capture one engine op into the open window (the editor's dispatch calls
/// this for every engine op while recording). Err outside a recording; a
/// step fed to a paused window is acknowledged but dropped.
#[wasm_bindgen(js_name = macroRecordOp)]
pub fn macro_record_op(op: &str, value: &str) -> Result<String, String> {
    macro_with(|m| {
        if !m.recording {
            return Err("no macro is recording".to_string());
        }
        if !m.paused {
            m.steps.push(WasmMacroStep {
                op: op.to_string(),
                value: value.to_string(),
            });
        }
        Ok(format!("recorded {} op(s)", m.steps.len()))
    })
}

/// The recorder's state as JSON: `{recording, paused, steps, runs, ops}`
/// (`ops` = the recorded op names in order).
#[wasm_bindgen(js_name = macroStatus)]
pub fn macro_status() -> String {
    macro_with(|m| {
        serde_json::to_string(&serde_json::json!({
            "recording": m.recording,
            "paused": m.paused,
            "steps": m.steps.len(),
            "runs": m.runs,
            "ops": m.steps.iter().map(|s| s.op.as_str()).collect::<Vec<_>>(),
        }))
        .unwrap_or_else(|_| "{}".to_string())
    })
}

/// Replay the recorded steps against `doc_handle`: every step is
/// re-dispatched through the very same [`crate::apply_structure_op_with_value`]
/// arm it was recorded from (with the current page setup), so the document
/// mutates exactly as it did while the window was open. Returns a JSON
/// summary `{applied, failed, errors, layout}` (`layout` = the last
/// successful op's layout JSON, `""` when nothing applied). Err while a
/// recording is open or when nothing is recorded.
#[wasm_bindgen(js_name = macroPlayback)]
pub fn macro_playback(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let steps = macro_with(|m| {
        if m.recording {
            return Err("stop the recording before playing it back".to_string());
        }
        if m.steps.is_empty() {
            return Err("there is no macro recorded to replay".to_string());
        }
        m.runs += 1;
        Ok(m.steps.clone())
    })?;
    let mut applied = 0usize;
    let mut failed = 0usize;
    let mut errors: Vec<String> = Vec::new();
    let mut layout = String::new();
    for step in &steps {
        match crate::apply_structure_op_with_value(
            doc_handle,
            &step.op,
            &step.value,
            page_size,
            orientation,
            margin_pt,
        ) {
            Ok(l) => {
                applied += 1;
                layout = l;
            }
            Err(e) => {
                failed += 1;
                errors.push(format!("{}: {e}", step.op));
            }
        }
    }
    serde_json::to_string(&serde_json::json!({
        "applied": applied,
        "failed": failed,
        "errors": errors,
        "layout": layout,
    }))
    .map_err(|e| format!("JSON error: {e}"))
}

#[cfg(test)]
mod macro_tests {
    use super::*;

    const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");

    /// Top-level body blocks (paragraphs + tables) of a handle's model.
    fn blocks(handle: u32) -> usize {
        let store = super::super::DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let doc = store.lock().unwrap().get(&handle).cloned();
        doc.and_then(|d| d.docx_body)
            .unwrap_or_default()
            .blocks
            .len()
    }

    fn para_text(handle: u32, idx: usize) -> String {
        let store = super::super::DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let doc = store.lock().unwrap().get(&handle).cloned();
        let Some(body) = doc.and_then(|d| d.docx_body) else {
            return String::new();
        };
        body.paragraphs()
            .get(idx)
            .map(|p| p.runs.iter().map(|r| r.text.clone()).collect::<String>())
            .unwrap_or_default()
    }

    fn status(v: &serde_json::Value, key: &str) -> serde_json::Value {
        v.get(key).cloned().unwrap_or_default()
    }

    #[test]
    fn a_recorded_sequence_replays_and_mutates_the_document() {
        let h = crate::create_document(BLANK, "docx").expect("open");
        crate::insert_text(h, "alpha", "A4", "portrait", 72.0).expect("type");
        let before = blocks(h);
        assert_eq!(before, 1, "blank template: one paragraph");

        // capturing outside a window refuses
        assert_eq!(
            macro_record_op("insert-table", "").unwrap_err(),
            "no macro is recording"
        );

        macro_record_start().expect("start");
        macro_record_op("insert-table", "").expect("capture table");
        macro_record_op("change-case-upper", "").expect("capture case");
        // paused steps are dropped: the rule must NOT replay
        macro_pause_recording(true).expect("pause");
        macro_record_op("horizontal-rule", "").expect("fed while paused");
        macro_pause_recording(false).expect("resume");
        macro_record_stop().expect("stop");

        let st: serde_json::Value = serde_json::from_str(&macro_status()).expect("status JSON");
        assert_eq!(status(&st, "recording"), false);
        assert_eq!(status(&st, "paused"), false);
        assert_eq!(status(&st, "steps"), 2);
        assert_eq!(
            status(&st, "ops"),
            serde_json::json!(["insert-table", "change-case-upper"])
        );

        let summary: serde_json::Value =
            serde_json::from_str(&macro_playback(h, "A4", "portrait", 72.0).expect("playback"))
                .expect("summary JSON");
        assert_eq!(status(&summary, "applied"), 2);
        assert_eq!(status(&summary, "failed"), 0);
        assert!(status(&summary, "errors").as_array().unwrap().is_empty());
        assert!(!status(&summary, "layout").as_str().unwrap().is_empty());

        // the doc mutated: the table landed AND the caret word upper-cased
        assert_eq!(blocks(h), before + 1, "insert-table added one table block");
        assert_eq!(
            para_text(h, 0),
            "ALPHA",
            "change-case-upper hit the caret word"
        );
        let st: serde_json::Value = serde_json::from_str(&macro_status()).expect("status JSON");
        assert_eq!(status(&st, "runs"), 1);

        // the macro persists: a second run re-applies the same steps
        let summary: serde_json::Value = serde_json::from_str(
            &macro_playback(h, "A4", "portrait", 72.0).expect("second playback"),
        )
        .expect("summary JSON");
        assert_eq!(status(&summary, "applied"), 2);
        assert_eq!(blocks(h), before + 2);
        let st: serde_json::Value = serde_json::from_str(&macro_status()).expect("status JSON");
        assert_eq!(status(&st, "runs"), 2);
    }

    #[test]
    fn playback_refuses_while_recording_and_when_empty_and_reports_bad_ops() {
        // pristine window: nothing recorded
        assert_eq!(
            macro_playback(1, "A4", "portrait", 72.0).unwrap_err(),
            "there is no macro recorded to replay"
        );

        macro_record_start().expect("start");
        assert_eq!(
            macro_playback(1, "A4", "portrait", 72.0).unwrap_err(),
            "stop the recording before playing it back"
        );
        // capture an op the engine does not know: playback reports it per step
        macro_record_op("no-such-op", "").expect("capture");
        macro_record_stop().expect("stop");
        let h = crate::create_document(BLANK, "docx").expect("open");
        let summary: serde_json::Value = serde_json::from_str(
            &macro_playback(h, "A4", "portrait", 72.0).expect("playback summarised"),
        )
        .expect("summary JSON");
        assert_eq!(status(&summary, "applied"), 0);
        assert_eq!(status(&summary, "failed"), 1);
        let errs = status(&summary, "errors").as_array().cloned().unwrap();
        assert!(errs[0].as_str().unwrap().starts_with("no-such-op: "));
    }

    #[test]
    fn the_window_guards_fire_in_order() {
        assert_eq!(macro_record_stop().unwrap_err(), "no macro is recording");
        assert_eq!(
            macro_pause_recording(true).unwrap_err(),
            "no macro is recording"
        );
        macro_record_start().expect("start");
        assert_eq!(
            macro_record_start().unwrap_err(),
            "a macro is already recording"
        );
        macro_record_stop().expect("stop");
        // a fresh window starts clean (no stale steps)
        macro_record_start().expect("restart");
        let st: serde_json::Value = serde_json::from_str(&macro_status()).expect("status JSON");
        assert_eq!(status(&st, "recording"), true);
        assert_eq!(status(&st, "steps"), 0);
        macro_record_stop().expect("stop");
    }
}

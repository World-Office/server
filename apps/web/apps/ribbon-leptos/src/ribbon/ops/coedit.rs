//! The word app's co-edit link: session join + WebSocket sync of ops and cursors against
//! the coauthoring-service (`:8004` behind the gateway: `/sessions`, `/ws/{session_id}`).
//! The protocol lives in the shell (`wo_editor_shell::coedit` — wire types, the join
//! flow, the client state machine, the WebSocket transport); this module binds it to the
//! editor: it joins when the boot is WOPI-backed, ships LOCAL model ops as
//! `ModelOpEnvelope`s, applies REMOTE ops through the engine's op path
//! (`wo_renderer_wasm::apply_op`), and keeps the remote cursors for rendering.
//!
//! ALL of it is best-effort by contract: a failed join, a refused socket or a dropped
//! connection degrades the link ONCE (status line says so) and the editor stays fully
//! functional solo — no retry loop, no spin, no panic. Plain boots (`?doc=` fixtures, the
//! parity sweep, the docserver gates) never even try: [`maybe_join`] is gated on the
//! WOPI detection, so the shared gates are byte-identical to before.
//!
//! Wire recap (see the shell module for the full contract): local edits are synthesized
//! `wo_common::ModelOp`s at the engine seam (typed text → Insert, Backspace/Delete →
//! Delete, ribbon formatting → Format over the caret path), wrapped in the service's
//! `document_op` envelope and rebroadcast by the service to the session; the sender's
//! own echo is filtered by user id. Remote cursors arrive as `cursor_update` events in
//! the same path coordinate space and are exposed for rendering via `woProbe("cursors")`.

use std::cell::RefCell;
use std::rc::Rc;

use leptos::prelude::*;
use serde_json::Value;
use wo_editor_shell::coedit::{self, CoEdit, CursorEvent, Incoming, LinkState};

use crate::editor::PageView;
use crate::ribbon::control::Pressed;
use crate::ribbon::engine::Doc;

/// One remote participant's cursor, render-ready: the path Json as it arrived
/// (`{"kind":"text","para":…,"run":…,"char":…}`), joined with the roster at store time —
/// display name (roster username, else the raw user id) and color (roster color, else a
/// stable palette pick). CE-PRESENCE renders flags straight from these.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteCursor {
    pub user_id: String,
    pub name: String,
    pub color: String,
    pub anchor: String,
    pub focus: Option<String>,
}

/// The editor seam the link drives once bound: the view (page pixels + overlay), the
/// ribbon's pressed set, the status line, and the render-ready remote cursors. Filled at
/// editor mount (`bind_view`); a remote frame that arrives before the mount still lands
/// in the MODEL (the handle exists from boot) — only the view refresh waits. Clone so a
/// handler can take its copy OUTSIDE the LINK borrow (the WS callbacks re-enter).
#[derive(Clone)]
struct Bound {
    view: PageView,
    pressed: Pressed,
    status: RwSignal<String>,
    cursors: RwSignal<Vec<RemoteCursor>>,
    /// The live layout JSON the presence flags resolve against (`note_layout`; "" when
    /// nothing was laid out yet). Kept only while the cursor store is non-empty — a solo
    /// editor never pays for it.
    layout: RwSignal<String>,
    /// The session roster size (self included) — the cloud tab's live count.
    count: RwSignal<usize>,
}

/// The live link, if any. Present from editor mount on every boot; on plain boots its
/// state stays `Solo` and every publish is a cheap no-op.
struct Link {
    state: Rc<RefCell<CoEdit>>,
    ws: Option<coedit::WsSender>,
    bound: Option<Bound>,
    /// The last cursor frame sent (anchor+focus Json) — dedupes redundant sends.
    last_cursor: Option<String>,
}

thread_local! {
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
}

/// The link exists on every boot from editor mount on; joins only happen on WOPI boots.
fn with_link<R>(f: impl FnOnce(&mut Link) -> R) -> Option<R> {
    LINK.with(|slot| {
        let mut slot = slot.borrow_mut();
        let link = slot.get_or_insert_with(|| Link {
            state: Rc::new(RefCell::new(CoEdit::new("", "", ""))),
            ws: None,
            bound: None,
            last_cursor: None,
        });
        Some(f(link))
    })
}

/// Editor mount: bind the view/pressed/status seam and open the render-ready cursor
/// store. Called from `editor.rs` once per boot. Plain boots just bind — no network.
pub fn bind_view(view: PageView, pressed: Pressed, status: RwSignal<String>) {
    let cursors = RwSignal::new(Vec::new());
    let layout = RwSignal::new(String::new());
    let count = RwSignal::new(0);
    with_link(|link| {
        link.bound = Some(Bound {
            view,
            pressed,
            status,
            cursors,
            layout,
            count,
        });
    });
}

/// The presence render seam for the view layer: the cursor store, the layout the flags
/// resolve against, and the live session count. `None` while the editor is not mounted
/// (host tests, plain boots before the first render) — the UI renders nothing then.
pub fn presence_seams() -> Option<(
    RwSignal<Vec<RemoteCursor>>,
    RwSignal<String>,
    RwSignal<usize>,
)> {
    with_link(|l| l.bound.as_ref().map(|b| (b.cursors, b.layout, b.count))).flatten()
}

/// The live session roster size (self included) as a signal — the cloud tab's
/// `cloud-collab-count`. `None` while the editor is not mounted.
pub fn collab_count_signal() -> Option<RwSignal<usize>> {
    with_link(|l| l.bound.as_ref().map(|b| b.count)).flatten()
}

/// The join hook, called from the `?doc_id=` boot path in `lib.rs` AFTER the document
/// session is set: a WOPI-backed doc joins the co-authoring session derived from its
/// doc id; a plain boot returns without touching the network.
pub fn maybe_join(base: &str, doc_id: &str) {
    if !crate::is_wopi_boot() {
        return;
    }
    let user = crate::current_user();
    let user_id = crate::coedit_user_id();
    let (base, doc_id) = (base.to_string(), doc_id.to_string());
    // A fresh state machine carrying THIS boot's identity replaces the placeholder —
    // the self-echo filter compares user ids, so the id must be real before any frame.
    let state = Rc::new(RefCell::new(CoEdit::new(&doc_id, &user_id, &user)));
    with_link(|l| l.state = state.clone());
    say_solo("co-edit: joining…");
    wasm_bindgen_futures::spawn_local(async move {
        let (session_id, roster) =
            match coedit::join_document_session(&base, &doc_id, &user_id, &user).await {
                Ok(joined) => joined,
                Err(e) => {
                    degrade(&state, &format!("co-edit offline — solo ({e})"));
                    return;
                }
            };
        state.borrow_mut().joined(&session_id, roster);
        note_count(&state);
        let url = coedit::ws_url(&base, &session_id, &user_id, &user);
        // The frame handler drives the pure state machine in the shell; it needs the
        // same Rc the link holds, plus the bound seam for status/cursors/view.
        let frame_state = state.clone();
        let socket = coedit::connect(
            url,
            move |text| on_frame(&frame_state, &text),
            {
                let down_state = state.clone();
                move |reason| degrade(&down_state, &format!("co-edit offline — solo ({reason})"))
            },
        );
        let peers = state.borrow().participants().len();
        match socket {
            Ok(ws) => {
                with_link(|l| {
                    l.ws = Some(ws);
                });
                note_status(format!("co-edit: joined — {peers} in session"));
            }
            Err(e) => degrade(&state, &format!("co-edit offline — solo ({e})")),
        }
    });
}

/// One received frame: run the state machine, then act — apply remote ops through the
/// engine's op path, store cursors, note presence. Every branch is best-effort.
fn on_frame(state: &Rc<RefCell<CoEdit>>, text: &str) {
    let incoming = state.borrow_mut().handle_message(text);
    match incoming {
        Incoming::RemoteOp { op_json, user_id, revision, seen } => {
            apply_converged_op(state, &user_id, revision, seen, &op_json)
        }
        Incoming::Cursor(c) => sync_cursors(state, &c),
        Incoming::Participant(p) => match p.event {
            coedit::ParticipantEvent::Joined => {
                note_count(state);
                let who = if p.username.is_empty() {
                    p.user_id
                } else {
                    p.username
                };
                note_status(format!(
                    "co-edit: {who} joined — {} in session",
                    state.borrow().participants().len()
                ))
            }
            coedit::ParticipantEvent::Left => {
                note_count(state);
                // #coa-stale-flag-after-left: the state machine dropped the cursor with
                // the participant — push the (now smaller) store into the render seam,
                // or the departed peer's flag stays mounted.
                sync_cursors(state, &coedit::CursorEvent {
                    user_id: p.user_id.clone(),
                    anchor: serde_json::Value::Null,
                    focus: None,
                });
                let who = if p.username.is_empty() {
                    p.user_id
                } else {
                    p.username
                };
                note_status(format!(
                    "co-edit: {who} left — {} in session",
                    state.borrow().participants().len()
                ))
            }
            coedit::ParticipantEvent::CursorMoved => {}
        },
        _ => {}
    }
}

/// One received remote op, made convergent (#coa-same-position-diverges). The op's path
/// is in its AUTHOR's coordinate space; this client may have typed concurrently — so
/// first transform the op against every op of ours it is CONCURRENT with (exact
/// vector-clock test on the envelope's `seen` stamp; causal ops pass through untouched),
/// then apply the transformed payload through the engine's op path, then record it —
/// the history must describe the document as it now is, or later transforms drift.
/// The engine caret moves with the applied text (ordered by the same comparator), so
/// the next local keystroke still ships a path naming the same logical spot. A handle
/// of 0 (remote frame before the document opened) is dropped silently. The bound seam
/// is taken by COPY before the refresh: the refresh re-enters the link (the overlay
/// sync publishes the caret), and the LINK borrow must never be held across it.
fn apply_converged_op(
    state: &Rc<RefCell<CoEdit>>,
    user: &str,
    revision: u64,
    seen: std::collections::BTreeMap<String, u64>,
    op_json: &str,
) {
    let (transformed, caret_after) = {
        let mut st = state.borrow_mut();
        let transformed = st.transform_remote(user, revision, &seen, op_json);
        let caret_after = st.self_merges_after(user, revision);
        (transformed, caret_after)
    };
    if apply_remote_op(user, revision, &transformed, caret_after) {
        state
            .borrow_mut()
            .note_remote_applied(user, revision, seen, &transformed);
    }
}

/// The transformed payload lands in the model through the EXISTING engine op path
/// (`apply_op_ordered` — the engine invalidates undo/selection and moves the caret
/// itself for collab edits), then the view re-lays out. `Ok` whether the op actually
/// applied (the caller records it only then).
fn apply_remote_op(user: &str, revision: u64, op_json: &str, caret_after_remote: bool) -> bool {
    let handle = crate::app_handle();
    if handle == 0 {
        return false;
    }
    match wo_renderer_wasm::apply_op_ordered(handle, op_json, caret_after_remote) {
        Ok(()) => {
            let d = Doc::from_handle(handle);
            if let Ok(layout) = d.relayout() {
                if let Some(bound) = with_link(|l| l.bound.clone()).flatten() {
                    bound.view.refresh(&bound.pressed, &d, &layout);
                }            }
            note_status(format!("co-edit: applied {user}'s edit (rev {revision})"));
            true
        }
        Err(e) => {
            note_status(format!("co-edit: {user}'s edit failed — {e}"));
            false
        }
    }
}

/// The render-ready cursor store: re-read the state machine's cursors (upserted) into the
/// signal, JOINED with the roster (display name + color — the UI never touches a raw user
/// id). The triggering event arrived for `changed` — a non-empty change guard is not
/// needed: the signal set is cheap and the flag redraw is DOM-only. The first cursor that
/// turns the store non-empty also lays the layout in (the flags need the geometry; a solo
/// editor never stored one — see [`note_layout`]).
fn sync_cursors(state: &Rc<RefCell<CoEdit>>, changed: &CursorEvent) {
    let _ = changed;
    let render: Vec<RemoteCursor> = {
        let st = state.borrow();
        st.remote_cursors()
            .into_iter()
            .map(|c| {
                let hit = st.participants().iter().find(|p| p.user_id == c.user_id);
                let (rname, rcolor) = hit
                    .map(|p| (p.username.as_str(), p.color.as_str()))
                    .unwrap_or(("", ""));
                // Render-ready: a bare id or a roster gap never reaches the UI raw.
                let name = if rname.is_empty() {
                    c.user_id.clone()
                } else {
                    rname.to_string()
                };
                let color = if rcolor.is_empty() {
                    super::presence::fallback_color(&c.user_id).to_string()
                } else {
                    rcolor.to_string()
                };
                RemoteCursor {
                    name,
                    color,
                    user_id: c.user_id,
                    anchor: c.anchor.to_string(),
                    focus: c.focus.as_ref().map(|f| f.to_string()),
                }
            })
            .collect()
    };
    let became_nonempty = with_link(|l| {
        if let Some(b) = &l.bound {
            let was = b.cursors.with(|c| c.is_empty());
            b.cursors.set(render.clone());
            was && !render.is_empty()
        } else {
            false
        }
    });
    let became_nonempty = became_nonempty.unwrap_or(false);
    if became_nonempty {
        refresh_layout();
    }
}

/// The presence flag layer resolves the peers' paths against the live layout: keep the
/// latest layout JSON while peers are on the page. A cheap no-op while the store is empty
/// (a solo editor never stores the JSON, so plain boots pay one signal read per edit).
/// Called from `PageView::refresh` — the one place every document change lands.
pub fn note_layout(layout_json: &str) {
    with_link(|l| {
        if let Some(b) = &l.bound {
            if !b.cursors.with(|c| c.is_empty()) {
                b.layout.set(layout_json.to_string());
            }
        }
    });
}

/// Lay the CURRENT layout into the store once (the 0→N cursor catch-up; after that
/// [`note_layout`] keeps it fresh on every refresh). Best-effort: a handle of 0 (frames
/// before the document opened) or a failed relayout waits for the next refresh.
fn refresh_layout() {
    let handle = crate::app_handle();
    if handle == 0 {
        return;
    }
    if let Ok(json) = Doc::from_handle(handle).relayout() {
        with_link(|l| {
            if let Some(b) = &l.bound {
                b.layout.set(json);
            }
        });
    }
}

/// The session roster size into the count signal (the cloud tab's live number).
fn note_count(state: &Rc<RefCell<CoEdit>>) {
    let n = state.borrow().participants().len();
    with_link(|l| {
        if let Some(b) = &l.bound {
            b.count.set(n);
        }
    });
}

// ---------------------------------------------------------------------------
// The local publish seam — called from the engine/input paths
// ---------------------------------------------------------------------------

/// The caret's text path Json (`{"kind":"text","para":…,"run":0,"char":…}`) — the
/// co-edit coordinate space. Run 0 because the engine's cursor JSON carries no run; the
/// remote engine locates the run from the char offset itself.
pub fn coedit_path(para: u64, char: u64) -> Value {
    wo_editor_shell::coedit::text_path(para, 0, char)
}

/// A local model op (the editor's op stream) ships as a `document_op` envelope.
/// No-op unless the link is joined; a refused send degrades once, never blocks the edit.
pub fn publish_op(op_json: &str) {
    with_link(|l| {
        let wire = match l.state.borrow_mut().note_local_op(op_json) {
            Ok(wire) => wire,
            Err(_) => return, // not joined (or degraded) — solo editing continues
        };
        if let Some(ws) = &l.ws {
            if ws.send_text(&wire).is_err() {
                degrade_with(
                    &l.state,
                    l.bound.clone(),
                    "co-edit offline — solo (socket closed)",
                );
                l.ws = None;
            }
        }
    });
}

/// A ribbon formatting command at the caret: a `format` ModelOp over the collapsed
/// caret path with the same attrs the engine got. Best-effort — no caret (nothing
/// selected/typed yet) ships nothing.
pub fn publish_format(handle: u32, fmt_json: &str) {
    let Some(at) = Doc::from_handle(handle).cursor_path_json() else {
        return;
    };
    let (Ok(at), Ok(attrs)) = (
        serde_json::from_str::<Value>(&at),
        serde_json::from_str::<Value>(fmt_json),
    ) else {
        return;
    };
    if !attrs.is_object() {
        return;
    }
    publish_op(&coedit::format_op_json(coedit::collapsed_range(at), attrs));
}

/// A typed-text insert at the pre-insert caret path. The FIRST insert of a boot has no
/// caret yet (nothing was ever clicked/typed) — the engine itself defaults to para 0,
/// so that is the address shipped (best-effort, like the whole link).
pub fn publish_insert(at_path_json: Option<String>, text: &str) {
    let at = at_path_json
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| coedit_path(0, 0));
    publish_op(&coedit::insert_op_json(at, text));
}

/// Backspace/Delete at the pre-edit caret path — a collapsed `delete` (the engine
/// resolves selection deletion itself; the remote peer sees the address, not the intent).
pub fn publish_key_delete(key: &str, at_path_json: Option<String>) {
    if !matches!(key, "Backspace" | "Delete") {
        return;
    }
    let Some(at) = at_path_json else {
        return;
    };
    let Ok(at) = serde_json::from_str::<Value>(&at) else {
        return;
    };
    publish_op(&coedit::delete_op_json(at.clone(), at));
}

/// The local caret/selection as a `cursor_update` frame — deduped on the exact paths,
/// so the per-keystroke overlay sync costs at most one small text frame per move.
pub fn publish_cursor(anchor_path_json: Option<String>, focus_path_json: Option<String>) {
    let Some(anchor) = anchor_path_json.and_then(|s| serde_json::from_str::<Value>(&s).ok())
    else {
        return;
    };
    let focus = focus_path_json.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let key = format!("{}|{}", anchor, focus.as_ref().map(|f| f.to_string()).unwrap_or_default());
    let wire = with_link(|l| {
        if l.last_cursor.as_deref() == Some(&key) {
            return None;
        }
        l.last_cursor = Some(key);
        l.state.borrow_mut().note_local_cursor(anchor, focus).ok().flatten()
    });
    let Some(wire) = wire.flatten() else {
        return;
    };
    with_link(|l| {
        if let Some(ws) = &l.ws {
            if ws.send_text(&wire).is_err() {
                degrade_with(
                    &l.state,
                    l.bound.clone(),
                    "co-edit offline — solo (socket closed)",
                );
                l.ws = None;
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Status + probes (the gates' view of the link)
// ---------------------------------------------------------------------------

/// A status-line sentence about the link (no-op unbound or when nothing changed).
fn note_status(text: String) {
    with_link(|l| {
        if let Some(b) = &l.bound {
            b.status.set(text);
        }
    });
}

/// Degrade once: mark the state machine, drop the socket, say it on the status line, and
/// clear the presence render (cursors + count) — a degraded link is solo, and a stale
/// peer flag must never outlive its session.
/// For calls OUTSIDE the LINK borrow (the join flow, the socket callbacks) — it reads
/// the bound seam itself.
fn degrade(state: &Rc<RefCell<CoEdit>>, sentence: &str) {
    let bound = with_link(|l| {
        l.ws = None;
        l.bound.clone()
    })
    .flatten();
    degrade_with(state, bound, sentence);
}

/// The state-machine half of degrade, callable while a LINK borrow IS held (the publish
/// paths): the bound seam comes in by COPY (signals and views are Copy), the socket the
/// caller clears itself.
fn degrade_with(state: &Rc<RefCell<CoEdit>>, bound: Option<Bound>, sentence: &str) {
    let was = state.borrow().state().clone();
    if matches!(was, LinkState::Degraded(_)) {
        return;
    }
    state.borrow_mut().degrade(sentence);
    if let Some(b) = bound {
        b.status.set(sentence.to_string());
        b.cursors.set(Vec::new());
        b.count.set(0);
    }
}

/// Pre-join sentences also go to the status line when bound (they only ever run on WOPI
/// boots, so the shared gates never see them).
fn say_solo(sentence: &str) {
    note_status(sentence.to_string());
}

/// `woProbe("coedit")` — the link's state as one Json line: state, session id, revision,
/// roster size. The browser gates inspect the WOPI boot through this.
pub fn probe_state() -> String {
    let Some(link) = with_link(|l| (l.state.clone(), l.ws.as_ref().map_or(false, |w| w.is_open())))
    else {
        return r#"{"state":"unbound"}"#.to_string();
    };
    let state = link.0.borrow();
    let session = state.session_id().unwrap_or("");
    let open = if link.1 { "true" } else { "false" };
    let state_name = match state.state() {
        LinkState::Solo => "solo".to_string(),
        LinkState::Joining => "joining".to_string(),
        LinkState::Joined => format!("joined (socket open: {open})"),
        LinkState::Degraded(reason) => format!("degraded: {reason}"),
    };
    serde_json::json!({
        "state": state_name,
        "session_id": session,
        "user_id": state.user_id(),
        "revision": state.revision(),
        "participants": state.participants().len(),
    })
    .to_string()
}

/// `woProbe("cursors")` — the remote cursors, render-ready: `[{user_id, name, color,
/// anchor, focus?}]` (name/color joined with the roster at store time).
pub fn probe_cursors() -> String {
    let Some(link) = with_link(|l| l.state.clone()) else {
        return "[]".to_string();
    };
    let state = link.borrow();
    let cursors = state.remote_cursors();
    serde_json::to_string(
        &cursors
            .into_iter()
            .map(|c| {
                let hit = state.participants().iter().find(|p| p.user_id == c.user_id);
                let name = hit.map(|p| p.username.as_str()).unwrap_or("");
                serde_json::json!({
                    "user_id": c.user_id,
                    "name": if name.is_empty() { &c.user_id } else { name },
                    "color": hit.map(|p| p.color.as_str()).filter(|s| !s.is_empty())
                        .unwrap_or(super::presence::fallback_color(&c.user_id)),
                    "anchor": c.anchor,
                    "focus": c.focus,
                })
            })
            .collect::<Vec<_>>(),
    )
    .unwrap_or_else(|_| "[]".to_string())
}

// ---------------------------------------------------------------------------
// Tests — the app-side seams, pinned pure (no browser, no network)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::engine::Doc;
    use wo_editor_shell::coedit::text_path;

    /// A fresh thread starts unbound: every publish is a silent no-op — solo editing
    /// costs nothing and never panics.
    #[test]
    fn publishes_are_silent_nos_ops_when_unbound() {
        publish_op(r#"{"op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"x"}"#);
        publish_insert(None, "x");
        publish_key_delete("Backspace", None);
        publish_cursor(None, None);
        publish_format(0, r#"{"bold":true}"#);
        // The link came into being but stayed solo (and no socket, no session, no frames).
        let state: Value = serde_json::from_str(&probe_state()).unwrap();
        assert_eq!(state["state"], "solo");
        assert_eq!(state["session_id"], "");
        assert_eq!(state["revision"], 0);
        assert_eq!(probe_cursors(), "[]");
    }

    /// The caret path synthesis: the engine's cursor Json (para/charIdx, no run) becomes
    /// the path-addressed co-edit coordinate space; run 0, absent cursor → None.
    #[test]
    fn caret_paths_come_from_the_engine_cursor_json() {
        let at = Doc::from_handle(0).cursor_path_json();
        assert_eq!(at, None, "no cursor before the first click/edit");
        let synthetic = text_path(3, 0, 14).to_string();
        let v: Value = serde_json::from_str(&synthetic).unwrap();
        assert_eq!(v["kind"], "text");
        assert_eq!(v["para"], 3);
        assert_eq!(v["char"], 14);
    }

    /// The remote op path applies through the engine: a peer's Insert at para 0 lands in
    /// the model and is visible via `dump_model` — the engine's `apply_op` seam, not a
    /// reimplementation.
    #[test]
    fn remote_ops_apply_through_the_engine_op_path() {
        let d = Doc::open(crate::BLANK_DOCX).expect("the blank document parses");
        let handle = d.handle();
        crate::set_app_handle(handle);
        let op = wo_editor_shell::coedit::insert_op_json(text_path(0, 0, 0), "Co-edited ");
        apply_remote_op("bob", 1, &op, false);
        let model = d.model().expect("the model dumps");
        assert!(model.contains("Co-edited"), "the remote insert landed: {model}");
        // A malformed op is a status sentence, never a crash.
        apply_remote_op("bob", 2, "{not json", false);
        crate::set_app_handle(0);
        let _ = wo_renderer_wasm::release_document(handle);
    }

    /// CE-PRESENCE data path, pinned pure on host: a peer join bumps the session count, a
    /// peer cursor lands in the store RENDER-READY (roster name + color joined, bare ids
    /// never leak), and a degraded link clears the presence render (a stale flag never
    /// outlives its session). The frame texts are the service's real wire shapes.
    #[test]
    fn presence_store_joins_roster_and_clears_on_degrade() {
        bind_view(
            crate::editor::PageView::new(),
            crate::ribbon::control::Pressed::default(),
            RwSignal::new(String::new()),
        );
        let seams = presence_seams().expect("the seam binds");
        let state = Rc::new(RefCell::new(CoEdit::new("doc-1", "me", "Me")));
        with_link(|l| l.state = state.clone());
        state.borrow_mut().joined(
            "s-1",
            vec![coedit::Participant {
                user_id: "me".into(),
                username: "Me".into(),
                color: "#2471A3".into(),
                cursor_position: None,
                selection: None,
            }],
        );
        on_frame(&state, &serde_json::json!({
            "type": "participant_update",
            "update": {"type": "joined", "user_id": "bob", "username": "Bob", "color": "#E74C3C"}
        }).to_string());
        assert_eq!(seams.2.get(), 2, "roster = me + Bob — the pill's number");
        on_frame(&state, &serde_json::json!({
            "type": "cursor_update",
            "event": {"user_id": "bob", "anchor": {"kind": "text", "para": 0, "run": 0, "char": 4}}
        }).to_string());
        let cursors = seams.0.get();
        assert_eq!(cursors.len(), 1, "one flag per peer");
        assert_eq!(cursors[0].name, "Bob", "the roster username, not the id");
        assert_eq!(cursors[0].color, "#E74C3C", "the roster color");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&cursors[0].anchor).unwrap()["char"],
            4
        );
        // An unknown peer still renders honestly: bare id + a stable palette color.
        on_frame(&state, &serde_json::json!({
            "type": "cursor_update",
            "event": {"user_id": "u-9f", "anchor": {"kind": "text", "para": 1, "run": 0, "char": 0}}
        }).to_string());
        let cursors = seams.0.get();
        let stray = cursors.iter().find(|c| c.user_id == "u-9f").unwrap();
        assert_eq!(stray.name, "u-9f");
        assert_eq!(stray.color, super::super::presence::fallback_color("u-9f"));
        // Degrade = solo: the presence render clears.
        degrade(&state, "co-edit offline — solo (test)");
        assert!(seams.0.get().is_empty(), "no stale flags after degrade");
        assert_eq!(seams.2.get(), 0, "the pill returns to 0");
        // Probes stay render-ready too.
        assert_eq!(probe_cursors(), "[]");
    }
}

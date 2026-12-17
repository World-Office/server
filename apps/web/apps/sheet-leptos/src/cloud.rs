//! The spreadsheet's cloud layer — the word app's co-edit surface, ported to the grid.
//!
//! Sheet ops are plain serde (`tag = "op"`, snake_case — `wo_sheet::model::SheetOp`), so
//! they ride the shell's co-edit wire (`wo_editor_shell::coedit::ModelOpEnvelope`) exactly
//! like the word editor's `wo_common::ModelOp`s: the envelope flattens the op Json next to
//! the session metadata, and a sheet peer re-applies it through the engine's op path.
//! Everything here is fail-safe: a plain boot never joins, a failed join degrades to solo
//! (terminal, no retry), a refused publish degrades once — editing never blocks.

use std::cell::RefCell;
use std::rc::Rc;
use wo_editor_shell::coedit::{self, CoEdit, Incoming, ModelOpEnvelope};
use wo_sheet::model::SheetOp;

/// Wrap ONE sheet op as a co-edit wire envelope: the op's exact serde Json (the same
/// payload `apply_to_workbook` takes) flattened into the envelope with the session
/// metadata. `Err` passes the shell's refusal through (a non-object op cannot ride the
/// wire — sending garbage would only bounce off the service).
pub fn envelope_for_op(
    session_id: &str,
    user_id: &str,
    revision: u64,
    op: &SheetOp,
) -> Result<ModelOpEnvelope, String> {
    let op_json = serde_json::to_string(op).map_err(|e| format!("op is not Json: {e}"))?;
    ModelOpEnvelope::build(session_id, user_id, revision, &op_json)
}

// ── the live link (the word app's Link, minus the view seam) ──────────────────────────

/// The live link, if any. Present from boot on every page load; on plain boots its state
/// stays `Solo` and every publish is a cheap no-op.
struct Link {
    state: Rc<RefCell<CoEdit>>,
    ws: Option<coedit::WsSender>,
}

thread_local! {
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
}

/// The link exists on every boot; joins only happen on WOPI boots.
fn with_link<R>(f: impl FnOnce(&mut Link) -> R) -> Option<R> {
    LINK.with(|slot| {
        let mut slot = slot.borrow_mut();
        let link = slot.get_or_insert_with(|| Link {
            state: Rc::new(RefCell::new(CoEdit::new("", "", ""))),
            ws: None,
        });
        Some(f(link))
    })
}

/// The link gave up (a failed join, a dropped socket). Terminal per page load: the editor
/// stays fully functional solo; no retry, no spin.
fn degrade(state: &Rc<RefCell<CoEdit>>, reason: &str) {
    state.borrow_mut().degrade(reason);
    with_link(|l| l.ws = None);
    crate::status_line(&format!("co-edit — {reason}"));
}

/// Join the doc session for a WOPI boot (the word app's `maybe_join`, ported): resolve or
/// create the session, open the socket, drive the state machine from the frames. A plain
/// boot returns before any network — the grid never phones home for cloud state.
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
    crate::status_line("co-edit: joining…");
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
        crate::presence_changed();
        let url = coedit::ws_url(&base, &session_id, &user_id, &user);
        // The frame handler drives the pure state machine in the shell; it needs the
        // same Rc the link holds (the WS callbacks re-enter the link).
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
                with_link(|l| l.ws = Some(ws));
                crate::status_line(&format!("co-edit: joined — {peers} in session"));
            }
            Err(e) => degrade(&state, &format!("co-edit offline — solo ({e})")),
        }
    });
}

/// One received frame: run the state machine, then act — apply remote ops through the
/// engine's op path, note presence. Every branch is best-effort.
fn on_frame(state: &Rc<RefCell<CoEdit>>, text: &str) {
    let incoming = state.borrow_mut().handle_message(text);
    match incoming {
        // `seen` is the vector-stamp counter wo_editor_shell uses for convergence;
        // the sheet applies ops through its own op path and does not track it.
        Incoming::RemoteOp { op_json, user_id, revision, .. } => {
            apply_remote_op(&user_id, revision, &op_json)
        }
        Incoming::Participant(p) => match p.event {
            coedit::ParticipantEvent::Joined => {
                let who = if p.username.is_empty() { p.user_id } else { p.username };
                crate::status_line(&format!(
                    "co-edit: {who} joined — {} in session",
                    state.borrow().participants().len()
                ));
                crate::presence_changed();
            }
            coedit::ParticipantEvent::Left => {
                let who = if p.username.is_empty() { p.user_id } else { p.username };
                crate::status_line(&format!(
                    "co-edit: {who} left — {} in session",
                    state.borrow().participants().len()
                ));
                crate::presence_changed();
            }
            coedit::ParticipantEvent::CursorMoved => {}
        },
        _ => {}
    }
}

/// A remote sheet op lands in the model through the engine's collab path
/// ([`ops::AppCtx::apply_collab_op`] — snapshot, repaint, no publish, no undo clear).
/// A frame before the document opened is dropped silently.
fn apply_remote_op(user: &str, revision: u64, op_json: &str) {
    let Some(ctx) = crate::probe_ctx() else {
        return;
    };
    let op: SheetOp = match serde_json::from_str(op_json) {
        Ok(op) => op,
        Err(e) => {
            crate::status_line(&format!("co-edit: {user}'s edit failed — {e}"));
            return;
        }
    };
    match ctx.apply_collab_op(&op) {
        Ok(_) => crate::status_line(&format!("co-edit: applied {user}'s edit (rev {revision})")),
        Err(e) => crate::status_line(&format!("co-edit: {user}'s edit failed — {e}")),
    }
}

// ── the local publish seam — called from the engine's one mutation funnel ─────────────

/// The participant count the status bar's pill binds to: the state machine's roster
/// (self included once joined — the join response seeds it; the presence updates keep
/// it live), zero on any solo/plain/degraded boot — no invented "1".
pub fn presence_count() -> usize {
    with_link(|l| l.state.borrow().participants().len()).unwrap_or(0)
}

/// A local sheet op ships as a `document_op` envelope (the word app's `publish_op`).
/// No-op unless the link is joined; a refused send degrades once, never blocks the edit.
pub fn publish_sheet_op(op: &SheetOp) {
    let op_json = match serde_json::to_string(op) {
        Ok(json) => json,
        Err(_) => return,
    };
    let state = match with_link(|l| l.state.clone()) {
        Some(state) => state,
        None => return,
    };
    let wire = match state.borrow_mut().note_local_op(&op_json) {
        Ok(wire) => wire,
        Err(_) => return, // not joined (or degraded) — solo editing continues
    };
    let send_failed = with_link(|l| {
        l.ws.as_ref().map(|ws| ws.send_text(&wire).is_err()).unwrap_or(false)
    });
    if send_failed.unwrap_or(false) {
        degrade(&state, "co-edit offline — solo (socket closed)");
    }
}

#[cfg(test)]
mod envelope_tests {
    use super::*;
    use wo_editor_shell::coedit::WIRE_SCHEMA_VERSION;
    use wo_sheet::model::{CellStyle, Range2d};

    /// A typed cell rides the wire as the engine's own op Json, flattened into a
    /// version-correct envelope carrying the session metadata.
    #[test]
    fn set_cell_envelope_carries_the_op_fields() {
        let op = SheetOp::SetCell {
            row: 5,
            col: 10,
            raw: "Test".to_string(),
        };
        let env = envelope_for_op("sess-1", "alice", 7, &op).expect("object op envelopes");
        assert_eq!(env.version, WIRE_SCHEMA_VERSION);
        assert_eq!(env.session_id, "sess-1");
        assert_eq!(env.user_id, "alice");
        assert_eq!(env.revision, 7);
        assert_eq!(env.op["op"], "set_cell");
        assert_eq!(env.op["row"], 5);
        assert_eq!(env.op["raw"], "Test");
    }

    /// The op fields alone are the exact engine payload — roundtrip identical, so a
    /// peer can `apply_to_workbook` what this envelope carries without translation.
    #[test]
    fn envelope_op_json_roundtrips_into_the_same_sheet_op() {
        let op = SheetOp::SetCell {
            row: 0,
            col: 0,
            raw: "=SUM(A1:A2)".to_string(),
        };
        let env = envelope_for_op("s", "u", 1, &op).expect("object op envelopes");
        let back: SheetOp =
            serde_json::from_str(&env.op_json()).expect("op_json is SheetOp serde");
        assert_eq!(back, op);
    }

    /// Every published op KIND is an object op (style ranges, structural row inserts) —
    /// the whole sheet op vocabulary can ride the wire, not just cell typing.
    #[test]
    fn style_and_structural_ops_envelope_like_cell_ops() {
        let style = SheetOp::SetStyle {
            range: Range2d::new(0, 0, 1, 1),
            style: CellStyle::default(),
        };
        let env = envelope_for_op("s", "u", 2, &style).expect("object op envelopes");
        assert_eq!(env.op["op"], "set_style");

        let rows = SheetOp::InsertRow { after: 3, count: 2 };
        let env = envelope_for_op("s", "u", 3, &rows).expect("object op envelopes");
        assert_eq!(env.op["op"], "insert_row");
        assert_eq!(env.op["after"], 3);
        assert_eq!(env.op["count"], 2);
    }

    /// A local op is receipted in the state machine (note_local_op) — the state machine's
    /// own revision counter advances and the wire message is the document_op frame, so a
    /// published op can never be re-applied by its own echo or a catch-up batch.
    #[test]
    fn publishing_receipts_the_op_in_the_state_machine() {
        let mut coedit = CoEdit::new("wopi_28", "alice", "Alice");
        coedit.joined("sess-9", vec![]);
        let op = SheetOp::SetCell { row: 1, col: 1, raw: "x".to_string() };
        let op_json = serde_json::to_string(&op).unwrap();
        let wire = coedit
            .note_local_op(&op_json)
            .expect("joined state machines take local ops");
        assert!(wire.contains("document_op"));
        assert!(wire.contains("sess-9"));
        assert!(coedit.has_op("alice", 1), "own op receipted — echo can't re-apply it");
        assert_eq!(coedit.revision(), 1);
    }
}

/// CE-COEDIT receive path, pinned on the host: a remote envelope travels the exact wire
/// a browser frame would — `op_json` out of the envelope, parsed as `SheetOp`, applied
/// through [`crate::ops::AppCtx::apply_collab_op`] — and the grid converges to the peer's
/// truth.
#[cfg(test)]
mod collab_apply_tests {
    use super::*;
    use crate::ops::AppCtx;
    use leptos::prelude::*;

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    /// The full receive path: envelope → op_json → SheetOp → apply_collab_op → model.
    /// The remote value WINS (last writer per cell — the service serialises op order,
    /// so the op that lands last is the truth both peers must show).
    #[test]
    fn a_remote_envelope_converges_the_grid_to_the_peer_s_value() {
        let ctx = ctx();
        ctx.apply_op(&SheetOp::SetCell {
            row: 0,
            col: 0,
            raw: "local first".to_string(),
        })
        .expect("local seed applies");

        let peer_op = SheetOp::SetCell {
            row: 0,
            col: 0,
            raw: "peer truth".to_string(),
        };
        let env = envelope_for_op("sess-1", "bob", 4, &peer_op).expect("object op envelopes");
        let op: SheetOp =
            serde_json::from_str(&env.op_json()).expect("the frame parses as SheetOp");
        ctx.apply_collab_op(&op).expect("the remote op applies");

        let raw = ctx
            .doc
            .with_untracked(|d| d.sheets[0].get_cell(0, 0).map(|c| c.raw.clone()));
        assert_eq!(raw.as_deref(), Some("peer truth"), "the grid shows the peer's edit");
    }

    /// A solo `apply_op` still works exactly as before the cloud layer existed — the
    /// publish hook is a no-op while not joined, never a behavior change.
    #[test]
    fn local_edits_stay_solo_identical_while_not_joined() {
        let ctx = ctx();
        for raw in ["one", "two", "three"] {
            ctx.apply_op(&SheetOp::SetCell { row: 2, col: 1, raw: raw.to_string() })
                .expect("solo edits apply");
        }
        let raw = ctx
            .doc
            .with_untracked(|d| d.sheets[0].get_cell(2, 1).map(|c| c.raw.clone()));
        assert_eq!(raw.as_deref(), Some("three"), "the last local edit wins");
    }
}

/// CE-PRESENCE: the participant count the status bar's pill binds to. The count is the
/// state machine's roster (self included once joined — the join response seeds it; the
/// presence updates keep it live), and a plain/solo boot reads zero — no pill, no
/// invented "1".
#[cfg(test)]
mod presence_tests {
    use super::*;

    /// Solo (plain boot, failed join, degraded link): no session, no pill.
    #[test]
    fn solo_presence_reads_zero() {
        assert_eq!(presence_count(), 0);
    }

    /// Joined: the roster IS the count — self plus the peers, exactly what the join
    /// response seeded (the word app's cloud tab count, same semantics).
    #[test]
    fn joined_presence_counts_the_roster_including_self() {
        let mut coedit = CoEdit::new("wopi_28", "alice", "Alice");
        coedit.joined(
            "sess-1",
            vec![
                coedit::Participant {
                    user_id: "alice".to_string(),
                    username: "Alice".to_string(),
                    color: "#f00".to_string(),
                    cursor_position: None,
                    selection: None,
                },
                coedit::Participant {
                    user_id: "bob".to_string(),
                    username: "Bob".to_string(),
                    color: "#0f0".to_string(),
                    cursor_position: None,
                    selection: None,
                },
            ],
        );
        with_link(|l| l.state = Rc::new(RefCell::new(coedit)));
        assert_eq!(presence_count(), 2, "self + Bob");
    }
}

//! Revisions (`ribbon::ops`): acceptAllChanges, acceptChange, nextChange, previousChange,
//! rejectAllChanges, rejectChange, toggleTrackChanges.
//!
//! The review family (Collaboration ▸ Track Changes and the change walk; the Home, Draw and
//! Plugins tabs' Track Changes buttons answer the same command). Every command is an engine op
//! (`Doc::structure_value`): `toggle-track-changes` flips `w:trackRevisions` — while it is on,
//! the engine's typing paths mark instead of executing (a typed char gets an insertion span,
//! a deleted one a deletion span whose text stays, a killed paragraph boundary a mark
//! revision); `accept-`/`reject-change` resolve the change at the caret (or the id the panel
//! passes), the `…-all` forms resolve every one, `next-`/`previous-change` walk the caret
//! along them. The statuses carry the counts the model really holds. A bare accept / reject /
//! walk button with nothing at the caret (or nothing at all) opens this panel — Word disables
//! those buttons there; the panel is the honest answer, and its list is where the other
//! changes are. The panel lists the engine's spans (`Doc::model()`): kind, author, the
//! changed text, Accept / Reject per change, and Accept All / Reject All / the walk.
//!
//! RENDER: the tracked changes themselves are drawn by the painter from the very same
//! RevisionMarker spans — every `ui.refresh(&layout)` here re-lays the model out, and the
//! layout maps each span's runs to the box the painter underlines (an insertion, just under
//! the baseline, Word's markup blue) or strikes through (a deletion, through the glyphs,
//! markup red). The glyphs never move or recolour, so resolving a change (accept / reject /
//! `…-all`) takes its rule away with the span — the family gate measures those pixels.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "acceptAllChanges",
    "acceptChange",
    "nextChange",
    "previousChange",
    "rejectAllChanges",
    "rejectChange",
    "toggleTrackChanges",
];

/// One tracked change as the panel lists it — read from the engine's model (`Doc::model()`).
#[derive(Clone, Debug, PartialEq)]
struct Change {
    id: String,
    /// "insertion" / "deletion" — the span's kind, or "paragraph mark" for a boundary.
    kind: &'static str,
    author: String,
    /// The changed text (the span's text; "" for a paragraph mark).
    text: String,
}

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<Vec<Change>>)>>;

thread_local! {
    /// `(open, changes)` of the one panel; `changes` mirrors the engine's spans.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The engine op behind `command`, with the before/after counts the status reports.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    let doc = ui.doc();
    let (op, verb) = match command {
        "toggleTrackChanges" => ("toggle-track-changes", "toggleTrackChanges"),
        "acceptChange" => ("accept-change", "acceptChange"),
        "rejectChange" => ("reject-change", "rejectChange"),
        "acceptAllChanges" => ("accept-all-changes", "acceptAllChanges"),
        "rejectAllChanges" => ("reject-all-changes", "rejectAllChanges"),
        "nextChange" => ("next-change", "nextChange"),
        "previousChange" => ("previous-change", "previousChange"),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => return Err(format!("internal: `{other}` is owned but not dispatched")),
    };
    let before = changes(doc.model().as_deref().unwrap_or(""));
    let layout = doc.structure_value(op, value)?;
    let after = changes(doc.model().as_deref().unwrap_or(""));
    let status = match command {
        "toggleTrackChanges" => format!(
            "toggleTrackChanges ok (tracking {})",
            if tracking(doc.model().as_deref().unwrap_or("")) {
                "on"
            } else {
                "off"
            }
        ),
        "acceptChange" | "rejectChange" => format!(
            "{verb} ok ({} 1 change, {} left)",
            if command == "acceptChange" {
                "accepted"
            } else {
                "rejected"
            },
            count_word(after.len())
        ),
        "acceptAllChanges" | "rejectAllChanges" => format!(
            "{verb} ok ({} {} {})",
            if command == "acceptAllChanges" {
                "accepted"
            } else {
                "rejected"
            },
            before.len(),
            if before.len() == 1 {
                "change"
            } else {
                "changes"
            }
        ),
        "nextChange" => "nextChange ok (moved to the next change)".to_string(),
        "previousChange" => "previousChange ok (moved to the previous change)".to_string(),
        _ => unreachable!("the match above exhausted the verbs"),
    };
    let _ = op;
    reload(ui);
    land(ui, &layout, status)
}

/// `n` as a word for the status line.
fn count_word(n: usize) -> String {
    if n == 0 {
        "none".into()
    } else {
        n.to_string()
    }
}

/// Land a successful op: the view refresh and the keyboard back in the editor — the last thing
/// every successful handler does. Browser only: under `cargo test` there is no DOM to focus
/// (js-sys panics off-wasm), so the host twin returns the status as is; the engine call and
/// its layout JSON are identical, and those are what the host tests exercise (the page-setup
/// module's pattern).
#[cfg(target_arch = "wasm32")]
fn land(ui: &Ui, layout: &str, status: String) -> Result<String, String> {
    ui.refresh(layout);
    crate::editor::focus_input();
    Ok(status)
}

/// Host twin of [`land`]: no view to repaint, no input to focus.
#[cfg(not(target_arch = "wasm32"))]
fn land(_ui: &Ui, _layout: &str, status: String) -> Result<String, String> {
    Ok(status)
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare Track Changes button is the engine toggle.
        ("toggleTrackChanges", None) => apply(ui, "toggleTrackChanges", ""),
        // A bare accept / reject / walk button: the op runs, and when the caret is not on a
        // change (or there are none — Word disables the button there) the panel opens and
        // says so instead of failing at the user.
        (command @ ("acceptChange" | "rejectChange"), None) => bare(ui, command),
        (command @ ("acceptAllChanges" | "rejectAllChanges"), None) => bare(ui, command),
        (command @ ("nextChange" | "previousChange"), None) => bare(ui, command),
        // A valued dispatch (the panel's buttons) runs the op.
        (command, value) => apply(ui, command, value.unwrap_or("")),
    })
}

/// The bare-button path: run the op; an honest refusal (nothing at the caret / nothing at
/// all / no change further) opens the panel — the list is where the changes are, and the view
/// really changed, so the `ok` is true: the engine's own sentence rides along. Without the
/// panel mounted (host tests) the refusal stays an error; any other error stays an error.
fn bare(ui: &Ui, command: &str) -> Result<String, String> {
    match apply(ui, command, "") {
        Err(e) if e.starts_with("there are no") || e.starts_with("there is no") => {
            if !show(ui) {
                return Err("the review panel is not mounted".into());
            }
            let n = changes(ui.doc().model().as_deref().unwrap_or("")).len();
            Ok(format!(
                "{command} ok ({e} — the review panel lists {})",
                if n == 0 {
                    "nothing".to_string()
                } else {
                    format!("{} of them", n)
                }
            ))
        }
        other => other,
    }
}

/// Open the panel and sync its list — `false` when the ribbon has not mounted it.
fn show(ui: &Ui) -> bool {
    let shown = STATE.with(|s| {
        if let Some((open, _)) = *s.borrow() {
            open.set(true);
            true
        } else {
            false
        }
    });
    if shown {
        reload(ui);
    }
    shown
}

/// The panel's list mirrors the engine's spans.
fn reload(ui: &Ui) {
    STATE.with(|s| {
        if let Some((_, list)) = *s.borrow() {
            list.set(changes(ui.doc().model().as_deref().unwrap_or("")));
        }
    });
}

/// Is change tracking on (the model's `settings.track_changes`)?
fn tracking(model: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(model)
        .ok()
        .and_then(|v| {
            v["settings"]["track_changes"]
                .as_bool()
                .or_else(|| v["settings"].as_object().map(|_| false))
        })
        .unwrap_or(false)
}

/// The document's tracked changes from the model JSON (`Doc::model()` = `DocxBody`): every
/// Start..End span's kind/author/text, then the paragraphs whose end mark is a revision.
fn changes(model: &str) -> Vec<Change> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(model) else {
        return Vec::new();
    };
    let mut runs: Vec<&serde_json::Value> = Vec::new();
    let mut paras: Vec<&serde_json::Value> = Vec::new();
    let Some(blocks) = v["blocks"].as_array() else {
        return Vec::new();
    };
    for b in blocks {
        if let Some(p) = b["paragraphs"].as_array() {
            // A table block: rows → cells → paragraphs (the flat body order).
            if b["rows"].as_array().is_some() {
                for row in b["rows"].as_array().into_iter().flatten() {
                    for cell in row["cells"].as_array().into_iter().flatten() {
                        for p in cell["paragraphs"].as_array().into_iter().flatten() {
                            paras.push(p);
                        }
                    }
                }
            } else {
                for p in p {
                    paras.push(p);
                }
            }
        }
    }
    for p in &paras {
        if let Some(rs) = p["runs"].as_array() {
            runs.extend(rs.iter());
        }
    }
    // A body block's own paragraph is `b.paragraph`-less: its runs sit directly on the block
    // (the comments reader's flat order).
    for b in blocks {
        if let Some(rs) = b["runs"].as_array() {
            runs.extend(rs.iter());
        }
    }
    let mut open: Vec<Change> = Vec::new();
    let mut out: Vec<Change> = Vec::new();
    for r in runs {
        if let Some(marker) = r["revision"].as_object() {
            if let Some((tag, body)) = marker.iter().next() {
                match tag.as_str() {
                    "Start" => open.push(Change {
                        id: body["id"].as_str().unwrap_or("").to_string(),
                        kind: match body["kind"].as_str().unwrap_or("") {
                            "Insertion" => "insertion",
                            "MoveTo" => "insertion",
                            "MoveFrom" => "deletion",
                            _ => "deletion",
                        },
                        author: body["author"].as_str().unwrap_or("").to_string(),
                        text: String::new(),
                    }),
                    "End" => {
                        if let Some(c) = open.pop() {
                            out.push(Change {
                                text: c.text.clone(),
                                ..c.clone()
                            });
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(t) = r["text"].as_str() {
            for c in open.iter_mut() {
                c.text.push_str(t);
            }
        }
    }
    out.extend(open);
    // Paragraph-mark revisions: the boundary between this paragraph and the next.
    for p in &paras {
        if let Some(rev) = p["properties"]["paragraph_mark_revision"].as_object() {
            out.push(Change {
                id: rev["id"].as_str().unwrap_or("").to_string(),
                kind: match rev["kind"].as_str().unwrap_or("") {
                    "Insertion" | "MoveTo" => "insertion",
                    _ => "deletion",
                },
                author: rev["author"].as_str().unwrap_or("").to_string(),
                text: "¶".into(),
            });
        }
    }
    out
}

/// The panel is mounted (the ribbon rendered it) — host tests run without one.
#[cfg(test)]
fn panel_mounted() -> bool {
    STATE.with(|s| s.borrow().is_some())
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // The panel's own styles (inline — the module owns nothing outside its source file).
    const CSS: &str = ".ops-panel#ops-revisions{display:none;position:absolute;top:150px;\
left:0;z-index:100;width:300px;max-height:70vh;overflow:auto;padding:10px;box-sizing:border-box;\
background:var(--wo-bg-panel,#f9f9f9);border:1px solid #ccc;border-radius:4px;\
box-shadow:0 4px 8px rgba(0,0,0,.1);font-family:sans-serif;font-size:12px;color:#222}\
.ops-panel#ops-revisions.open{display:block}.rv-title{margin:0 0 8px;font-size:12px;\
font-weight:600}.rv-bar{display:flex;gap:4px;flex-wrap:wrap}.rv-btn{padding:0 8px;height:22px;\
font:inherit;color:inherit;background:#fff;border:1px solid #ccc;border-radius:3px;\
cursor:pointer}.rv-btn:hover{background:#eef3fb}.rv-list{margin-top:8px}.rv-empty{margin:12px 0 0;\
text-align:center;color:#999}.rv-item{padding:8px 0;border-bottom:1px solid #f0f0f0}\
.rv-head{display:flex;align-items:center;justify-content:space-between;gap:4px}\
.rv-author{font-weight:600;font-size:11px}.rv-kind{margin-left:6px;font-size:10px;\
border-radius:3px;padding:1px 4px}.rv-kind[data-kind=insertion]{background:#e6f4e6;\
color:#1a7a1a}.rv-kind[data-kind=deletion]{background:#fbe4e4;color:#b21c1c}\
.rv-actions{display:flex;gap:4px}.rv-actions .rv-btn{height:20px;font-size:11px}\
.rv-reject{color:#e74c3c}.rv-text{margin:4px 0 0;white-space:pre-wrap;overflow:hidden;\
text-overflow:ellipsis}";
    let open = RwSignal::new(false);
    let list = RwSignal::new(Vec::<Change>::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, list)));

    let status = ui.status;
    // One dispatch path for every button: the status line is composed exactly as the ribbon's
    // own dispatcher does.
    let dispatch = move |command: &'static str, value: Option<String>| {
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value,
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
    };
    // Escape closes from wherever the focus is.
    let on_escape = move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    // A click anywhere else closes the panel (a ribbon button or tab is never "outside" —
    // its own click dispatch runs after the bubble and may reopen this panel).
    let on_click_outside = move |e: web_sys::Event| {
        let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        if target
            .closest("#ops-revisions, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);

    // One row per change: kind badge, author, Accept / Reject, the changed text.
    fn item(
        c: Change,
        dispatch: impl Fn(&'static str, Option<String>) + Copy + Send + 'static,
    ) -> impl IntoView {
        let Change {
            id,
            kind,
            author,
            text,
        } = c;
        let item_id = format!("revision-{id}");
        let accept_id = format!("revision-accept-{id}");
        let reject_id = format!("revision-reject-{id}");
        let accept_target = id.clone();
        let reject_target = id;
        let label = if kind == "insertion" {
            "inserted"
        } else {
            "deleted"
        };
        let shown = if text.is_empty() {
            "(no text)".to_string()
        } else {
            text
        };
        view! {
            <div class="rv-item" id=item_id>
                <div class="rv-head">
                    <span class="rv-author">{author}<span class="rv-kind" data-kind=kind>{label}</span></span>
                    <span class="rv-actions">
                        <button class="rv-btn" id=accept_id
                            on:click=move |_| dispatch("acceptChange", Some(accept_target.clone()))>
                            "Accept"
                        </button>
                        <button class="rv-btn rv-reject" id=reject_id
                            on:click=move |_| dispatch("rejectChange", Some(reject_target.clone()))>
                            "Reject"
                        </button>
                    </span>
                </div>
                <p class="rv-text">{shown}</p>
            </div>
        }
    }
    let all = move || list.get();
    let title = move || {
        let n = list.with(|c| c.len());
        if n > 0 {
            format!("Tracked changes ({n})")
        } else {
            "Tracked changes".to_string()
        }
    };
    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-revisions" class:open=move || open.get()>
            <p class="rv-title" id="revision-title">{title}</p>
            <div class="rv-bar">
                <button class="rv-btn" id="revision-accept-all"
                    on:click=move |_| dispatch("acceptAllChanges", Some("".into()))>
                    "Accept All"
                </button>
                <button class="rv-btn rv-reject" id="revision-reject-all"
                    on:click=move |_| dispatch("rejectAllChanges", Some("".into()))>
                    "Reject All"
                </button>
                <button class="rv-btn" id="revision-prev"
                    on:click=move |_| dispatch("previousChange", Some("".into()))>
                    "Previous"
                </button>
                <button class="rv-btn" id="revision-next"
                    on:click=move |_| dispatch("nextChange", Some("".into()))>
                    "Next"
                </button>
            </div>
            <div class="rv-list" id="revision-list">
                <Show when=move || list.with(|c| c.is_empty())>
                    <p class="rv-empty">"No tracked changes. Turn on Track Changes and edit."</p>
                </Show>
                <For each=all key=|c| c.id.clone() children=move |c| item(c, dispatch) />
            </div>
        </div>
    }
}

/// `window.addEventListener` without a Leptos node — the panel lives outside the reactive tree
/// it listens for. Returns `Err` off-wasm (host tests), where nothing is listened.
fn window_event_listener<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(web_sys::Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure =
        wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(web_sys::Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{:?}", e))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(command: &'static str, value: Option<&'static str>) -> Cmd {
        Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        }
    }

    /// The bare buttons answer or refuse honestly: nothing is ours but the seven commands, the
    /// toggle really flips the setting, and with no changes the walk buttons say so instead of
    /// failing.
    #[test]
    fn dispatch_without_changes() {
        let ui = ui();
        assert!(exec(&cmd("bold", None), &ui).is_none());
        // The toggle flips the engine's setting — both ways.
        assert_eq!(
            exec(&cmd("toggleTrackChanges", None), &ui),
            Some(Ok("toggleTrackChanges ok (tracking on)".into()))
        );
        assert!(tracking(&ui.doc().model().unwrap()));
        assert_eq!(
            exec(&cmd("toggleTrackChanges", None), &ui),
            Some(Ok("toggleTrackChanges ok (tracking off)".into()))
        );
        assert!(!tracking(&ui.doc().model().unwrap()));
        // No tracked changes: the panel is not mounted in a host test, so the bare buttons'
        // panel fallback is itself refused; a valued dispatch runs the op and the engine's
        // refusal comes through honestly.
        assert_eq!(
            exec(&cmd("acceptChange", None), &ui),
            Some(Err("the review panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("acceptAllChanges", Some("")), &ui),
            Some(Err("there are no tracked changes".into()))
        );
        assert_eq!(
            exec(&cmd("nextChange", None), &ui),
            Some(Err("the review panel is not mounted".into()))
        );
        assert!(!panel_mounted());
    }

    /// The binding the panel and the ribbon go through: with tracking on, typing marks; accept
    /// applies a deletion, reject keeps it; the `…-all` forms resolve every one; the walk
    /// moves the caret. The statuses say exactly what the model holds.
    #[test]
    fn the_binding_tracks_accepts_and_rejects() {
        let ui = ui();
        ui.doc().insert_text("hello world").expect("type");
        assert_eq!(
            exec(&cmd("toggleTrackChanges", None), &ui),
            Some(Ok("toggleTrackChanges ok (tracking on)".into()))
        );
        // Delete the "o" of "world" with the caret after it: the text stays, a deletion span
        // appears (tracked deletes never remove text).
        ui.doc().key("End", false, false).expect("end");
        for _ in 0..3 {
            ui.doc().key("ArrowLeft", false, false).expect("left");
        }
        ui.doc().key("Backspace", false, false).expect("delete");
        let listed = changes(&ui.doc().model().unwrap());
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].kind, listed[0].text.as_str()), ("deletion", "o"));
        assert!(ui
            .doc()
            .model()
            .unwrap()
            .contains("\"revision\":{\"Start\""));
        // Reject keeps the text (the deletion goes away), accept applies it — take one of each.
        assert_eq!(
            exec(&cmd("rejectChange", Some("")), &ui),
            Some(Ok("rejectChange ok (rejected 1 change, none left)".into()))
        );
        assert_eq!(changes(&ui.doc().model().unwrap()).len(), 0);
        // Mark it deleted again, then accept: the text really goes.
        ui.doc().key("Backspace", false, false).expect("delete");
        assert_eq!(
            exec(&cmd("acceptChange", Some("")), &ui),
            Some(Ok("acceptChange ok (accepted 1 change, none left)".into()))
        );
        let model = ui.doc().model().unwrap();
        let text: String = serde_json::from_str::<serde_json::Value>(&model).unwrap()["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|b| {
                b["runs"].as_array().map(|rs| {
                    rs.iter()
                        .map(|r| r["text"].as_str().unwrap_or(""))
                        .collect::<String>()
                })
            })
            .collect();
        assert_eq!(text, "hello wrld", "the deletion applied");
        assert!(!model.contains("\"revision\":{"), "a marker survived");
    }

    /// The model reader: spans by kind, a paragraph-mark change as `¶`, and junk input as
    /// nothing.
    #[test]
    fn the_list_reads_the_model() {
        let model = serde_json::json!({
            "settings": {"track_changes": true},
            "blocks": [
                {"runs": [
                    {"text": "ab"},
                    {"revision": {"Start": {"kind": "Deletion", "id": "1", "author": "A", "date": ""}}},
                    {"text": "c"},
                    {"revision": {"End": "Deletion"}},
                    {"text": "d"}
                ]},
                {"runs": [
                    {"revision": {"Start": {"kind": "Insertion", "id": "2", "author": "B", "date": ""}}},
                    {"text": "xy"}
                ]}
            ]
        });
        let listed = changes(&model.to_string());
        assert_eq!(
            listed
                .iter()
                .map(|c| (c.id.as_str(), c.kind, c.text.as_str(), c.author.as_str()))
                .collect::<Vec<_>>(),
            vec![("1", "deletion", "c", "A"), ("2", "insertion", "xy", "B")]
        );
        assert!(tracking(&model.to_string()));
        assert!(changes("not json").is_empty());
        let para = serde_json::json!({
            "blocks": [{"paragraphs": [{"runs": [], "properties": {"paragraph_mark_revision": {
                "kind": "Deletion", "id": "7", "author": "A", "date": ""
            }}}]}]
        });
        let listed = changes(&para.to_string());
        assert_eq!(
            (
                listed[0].id.as_str(),
                listed[0].kind,
                listed[0].text.as_str()
            ),
            ("7", "deletion", "¶")
        );
    }

    fn ui() -> Ui {
        // The owning `Doc` releases its engine document on drop — it must outlive the `Ui`.
        let d = Box::leak(Box::new(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open"),
        ));
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }
}

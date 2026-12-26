//! Comments (`ribbon::ops`): addComment, deleteComment, resolveComment, toggleComment.
//!
//! The comments panel (Collaboration ▸ Comments — Review ▸ Comments in Word; the References
//! tab's *Remove* toggles it too). Every command is a value-carrying engine op
//! (`Doc::structure_value`): `insert-comment` takes the text and anchors the thread to the
//! selection (`CommentAnchor` Start/End marker runs + a `DocxBody.comments` entry); a bare
//! caret is refused, as the React panel's disabled *Add Comment* says. `resolve-comment`
//! toggles a thread's resolved flag, `delete-comment` removes it with its anchors — both take
//! the comment id, or nothing for "the comment at the caret" (Word's Review ▸ Resolve / Delete
//! act on the comment the cursor sits in). The bare ribbon buttons open this panel: *Add
//! Comment* on the new-comment input, *Comments* / *Remove* toggle it, *Resolve* / *Delete*
//! act at the caret and, with none there, open the panel and say so. The panel lists the
//! engine's threads (`Doc::model()`), unresolved first, with Resolve / Unresolve and Delete
//! per thread — the React `CommentsPanel`'s contract, drawn as a ribbon dropdown like
//! `links.rs`.
use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "addComment",
    "deleteComment",
    "resolveComment",
    "toggleComment",
];

/// One thread as the panel lists it — read from the engine's model (`Doc::model()`).
/// `pub(crate)`: the sidebar (`ribbon::sidebar`) lists the same catalogue.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Thread {
    pub(crate) id: String,
    pub(crate) author: String,
    pub(crate) text: String,
    pub(crate) resolved: bool,
    /// The commented text between the thread's Start and End markers ("" for a bare reference).
    pub(crate) anchor: String,
}

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<Vec<Thread>>)>>;

thread_local! {
    /// `(open, threads)` of the one panel; `threads` mirrors the engine's catalogue.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// Run a caret-targeting comment op: at the caret when there is one, otherwise on the
/// panel's first thread. Word's Review ▸ Resolve / Delete act on the comment the cursor
/// sits in; with none there the Comments pane takes over (its list IS the fallback — the
/// panel's first thread is its highlighted one). An EMPTY catalogue keeps the engine's
/// honest refusal verbatim (nothing anywhere to act on — the blank document's answer).
fn at_caret_or_first_thread(
    doc: &Doc,
    op: &str,
    value: &str,
    threads: &[Thread],
) -> Result<String, String> {
    match doc.structure_value(op, value) {
        Ok(layout) => Ok(layout),
        Err(e) if e.contains("no comment at the caret") => match threads.first() {
            Some(t) => doc.structure_value(op, &t.id),
            // Propagate the original refusal without the borrow alive.
            None => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// The engine op behind `command` — the status names what landed; the layout refresh is the
/// whole change to the page.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    let doc = ui.doc();
    let (status, layout) = match command {
        "addComment" => {
            // The selection is consumed by the ranged op — read it first.
            let selected = doc.selected_text();
            let layout = doc.structure_value("insert-comment", value)?;
            // The value is the plain text or the JSON `{text, author}` (the panel's
            // @-mention/author field) — the status quotes the TEXT either way.
            let text = comment_text(value);
            (
                format!(
                    "addComment ok (comment \"{}\" on \"{}\")",
                    text.trim(),
                    quote(&selected)
                ),
                layout,
            )
        }
        "resolveComment" => {
            // The engine toggles; the statuses say which way each thread went.
            let before = threads(&doc);
            let layout = at_caret_or_first_thread(&doc, "resolve-comment", value, &before)?;
            let after = threads(&doc);
            let mut resolved = Vec::new();
            let mut reopened = Vec::new();
            for t in &after {
                let was = before.iter().find(|b| b.id == t.id).map(|b| b.resolved);
                match (was, t.resolved) {
                    (Some(false), true) => resolved.push(t.id.as_str()),
                    (Some(true), false) => reopened.push(t.id.as_str()),
                    _ => {}
                }
            }
            let status = match (resolved.is_empty(), reopened.is_empty()) {
                (false, true) => {
                    format!(
                        "resolveComment ok (resolved comment {})",
                        resolved.join(", ")
                    )
                }
                (true, false) => format!(
                    "resolveComment ok (re-opened comment {})",
                    reopened.join(", ")
                ),
                _ => "resolveComment ok (the thread is unchanged)".to_string(),
            };
            (status, layout)
        }
        "deleteComment" => {
            let before = threads(&doc);
            let layout = at_caret_or_first_thread(&doc, "delete-comment", value, &before)?;
            let after = threads(&doc);
            let gone: Vec<&str> = before
                .iter()
                .filter(|b| !after.iter().any(|a| a.id == b.id))
                .map(|b| b.id.as_str())
                .collect();
            (
                format!("deleteComment ok (deleted comment {})", gone.join(", ")),
                layout,
            )
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => return Err(format!("internal: `{other}` is owned but not dispatched")),
    };
    reload(ui);
    land(ui, &layout, status)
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
        // The bare Add Comment button opens the panel on its input.
        ("addComment", None) => open_panel(ui, "addComment ok (type the comment, then Enter)"),
        // The Comments button (and the References tab's Remove) toggles the panel.
        ("toggleComment", None) => toggle_panel(ui),
        // The bare Resolve / Delete act on the comment at the caret — and open the panel either
        // way (the list is where the other threads are).
        (command @ ("resolveComment" | "deleteComment"), None) => {
            let out = apply(ui, command, "");
            show(ui);
            out
        }
        // A valued dispatch (the panel's buttons, the input) runs the op.
        (command, value) => apply(ui, command, value.unwrap_or("")),
    })
}

/// Show the panel and sync its list from the engine; `text` is the status to show when that
/// worked.
fn open_panel(ui: &Ui, text: &'static str) -> Result<String, String> {
    if show(ui) {
        Ok(text.into())
    } else {
        Err("the comments panel is not mounted".into())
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

fn toggle_panel(ui: &Ui) -> Result<String, String> {
    let next = STATE.with(|s| {
        if let Some((open, _)) = *s.borrow() {
            let next = !open.get();
            open.set(next);
            Some(next)
        } else {
            None
        }
    });
    match next {
        Some(true) => {
            reload(ui);
            Ok("toggleComment ok (comments panel opened)".into())
        }
        Some(false) => Ok("toggleComment ok (comments panel closed)".into()),
        None => Err("the comments panel is not mounted".into()),
    }
}

/// The panel's list mirrors the engine's catalogue (unresolved first, then the resolved ones).
fn reload(ui: &Ui) {
    STATE.with(|s| {
        if let Some((_, threads)) = *s.borrow() {
            threads.set(list(ui.doc().model().as_deref().unwrap_or("")));
        }
    });
}

/// `text` as the status quotes it: collapsed whitespace, at most 40 chars.
fn quote(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 40 {
        let cut: String = flat.chars().take(40).collect();
        format!("{cut}…")
    } else {
        flat
    }
}

/// The human text of an addComment value — the plain text, or the JSON `{text, author}`
/// spec's `text` field (the panel composes the spec when an author is named).
fn comment_text(value: &str) -> String {
    match value.trim().parse::<serde_json::Value>() {
        Ok(serde_json::Value::Object(map)) => map
            .get("text")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| value.trim().to_string()),
        _ => value.trim().to_string(),
    }
}

/// The document's threads from the model JSON (`Doc::model()` = `DocxBody`): the catalogue
/// entries, each with the text between its Start and End markers.
fn list(model: &str) -> Vec<Thread> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(model) else {
        return Vec::new();
    };
    let anchors = anchored_texts(&v);
    let mut threads: Vec<Thread> = v["comments"]
        .as_array()
        .map(|cs| {
            cs.iter()
                .filter(|c| c["parent_id"].is_null())
                .map(|c| Thread {
                    id: c["id"].as_str().unwrap_or("").to_string(),
                    author: c["author"].as_str().unwrap_or("").to_string(),
                    text: c["text"].as_str().unwrap_or("").to_string(),
                    resolved: c["resolved"].as_bool().unwrap_or(false),
                    anchor: anchors
                        .iter()
                        .find(|(id, _)| Some(id.as_str()) == c["id"].as_str())
                        .map(|(_, t)| t.clone())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    threads.sort_by_key(|t| t.resolved);
    threads
}

/// The document's threads, read from its model. `pub(crate)`: the sidebar lists them too.
pub(crate) fn threads(doc: &crate::ribbon::engine::Doc) -> Vec<Thread> {
    list(&doc.model().unwrap_or_default())
}

/// A paragraph's runs (the model's `runs` array), in order.
fn push_runs<'a>(p: &'a serde_json::Value, runs: &mut Vec<&'a serde_json::Value>) {
    if let Some(rs) = p["runs"].as_array() {
        runs.extend(rs.iter());
    }
}

/// `(comment id, commented text)` for every Start..End pair in the body's run order (tables'
/// cells included; a Start never closed runs to the end of the document).
fn anchored_texts(model: &serde_json::Value) -> Vec<(String, String)> {
    let mut runs: Vec<&serde_json::Value> = Vec::new();
    let Some(blocks) = model["blocks"].as_array() else {
        return Vec::new();
    };
    for b in blocks {
        push_runs(b, &mut runs);
        for row in b["rows"].as_array().into_iter().flatten() {
            for cell in row["cells"].as_array().into_iter().flatten() {
                for p in cell["paragraphs"].as_array().into_iter().flatten() {
                    push_runs(p, &mut runs);
                }
            }
        }
    }
    let mut open: Vec<(String, String)> = Vec::new();
    let mut out: Vec<(String, String)> = Vec::new();
    for r in runs {
        let a = &r["comment_anchor"];
        if let Some((kind, id)) = a.as_object().and_then(|o| o.iter().next()) {
            let id = id.as_str().unwrap_or("");
            match kind.as_str() {
                "Start" => open.push((id.to_string(), String::new())),
                "End" | "Reference" => {
                    if let Some(k) = open.iter().rposition(|(i, _)| i == id) {
                        out.push(open.remove(k));
                    }
                }
                _ => {}
            }
        } else if let Some(t) = r["text"].as_str() {
            for (_, text) in open.iter_mut() {
                text.push_str(t);
            }
        }
    }
    out.extend(open);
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
    const CSS: &str = ".ops-panel#ops-comments{display:none;position:absolute;top:150px;left:0;\
z-index:100;width:300px;max-height:70vh;overflow:auto;padding:10px;box-sizing:border-box;\
background:var(--wo-bg-panel,#f9f9f9);border:1px solid #ccc;border-radius:4px;\
box-shadow:0 4px 8px rgba(0,0,0,.1);font-family:sans-serif;font-size:12px;color:#222}\
.ops-panel#ops-comments.open{display:block}.cm-title{margin:0 0 8px;font-size:12px;font-weight:600}\
.cm-row{display:flex;gap:6px}.cm-input{flex:1;min-width:0;height:24px;padding:0 6px;\
border:1px solid #b5b5b5;border-radius:3px;font:inherit;font-size:13px}.cm-input:focus\
{outline:1px solid #2f6fed}.cm-btn{padding:0 10px;height:24px;font:inherit;color:inherit;\
background:#fff;border:1px solid #ccc;border-radius:3px;cursor:pointer}.cm-btn:hover\
{background:#eef3fb}.cm-note{margin:8px 0 0;color:#666}.cm-list{margin-top:8px}\
.cm-empty{margin:12px 0 0;text-align:center;color:#999}.cm-item{padding:8px 0;\
border-bottom:1px solid #f0f0f0}.cm-item[data-resolved=true]{opacity:.6}.cm-head{display:flex;\
align-items:center;justify-content:space-between;gap:4px}.cm-author{font-weight:600;\
font-size:11px}.cm-actions{display:flex;gap:4px}.cm-actions .cm-btn{height:20px;font-size:11px}\
.cm-delete{color:#e74c3c}.cm-anchor{margin:4px 0;padding:2px 6px;background:#f5f5f5;\
border-radius:3px;color:#777;font-style:italic;overflow:hidden;text-overflow:ellipsis;\
white-space:nowrap}.cm-text{margin:0 0 4px;white-space:pre-wrap}.cm-resolved{margin:8px 0 0;\
padding-top:8px;border-top:1px solid #e0e0e0;font-size:11px;font-weight:600;color:#888}";
    let open = RwSignal::new(false);
    let threads = RwSignal::new(Vec::<Thread>::new());
    let value = RwSignal::new(String::new());
    // X4-WIRE: the author field's text (the @-mention class — who the comment is from).
    let author = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, threads)));

    let status = ui.status;
    // One dispatch path for the input and the per-thread buttons: the status line is composed
    // exactly as the ribbon's own dispatcher does.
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
    let submit = move || {
        let text = value.get();
        if text.trim().is_empty() {
            return;
        }
        // X4-WIRE: the @-mention/author field — the census gap "no @-mention/author
        // assignment field … author is session-derived". A named author rides the op's
        // JSON contract `{text, author}`; the plain-text contract stays for a bare note.
        let author = author.get().trim().to_string();
        value.set(String::new());
        let out = if author.is_empty() {
            text
        } else {
            serde_json::json!({ "text": text, "author": author }).to_string()
        };
        dispatch("addComment", Some(out));
    };
    let on_input = move |e: web_sys::Event| value.set(event_target_value(&e));
    // Enter in the input submits; Escape closes from wherever the focus is (the ribbon button
    // that opened the panel keeps it).
    let on_keydown = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            submit();
        }
    };
    let on_escape = move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    // A panel that asks for text takes the keyboard once it is on screen.
    let open_changed = move || {
        if open.get() {
            let focus = wasm_bindgen::closure::Closure::once_into_js(move || {
                let _ = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("comment-value"))
                    .map(|e| e.dyn_into::<web_sys::HtmlElement>().map(|t| t.focus()));
            });
            let _ = web_sys::window()
                .map(|w| w.request_animation_frame(focus.unchecked_ref::<js_sys::Function>()));
        }
    };
    Effect::new(open_changed);
    // A click anywhere else closes the panel (the ribbon's own dispatch runs after the click
    // event, so opening it still sticks).
    let on_click_outside = move |e: web_sys::Event| {
        let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        // Not inside: `closest` answers Ok(None) for that (only a JS error is Err). A ribbon
        // button's own click dispatches synchronously and may OPEN this panel after the bubble
        // reaches the window — a button (or tab) is never "outside".
        if target
            .closest("#ops-comments, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);

    // One row per thread: author, Resolve / Unresolve, Delete, the commented text, the note.
    fn item(
        t: Thread,
        dispatch: impl Fn(&'static str, Option<String>) + Copy + Send + 'static,
    ) -> impl IntoView {
        let Thread {
            id,
            author,
            text,
            resolved,
            anchor,
        } = t;
        let item_id = format!("comment-{id}");
        let resolve_id = format!("comment-resolve-{id}");
        let delete_id = format!("comment-delete-{id}");
        let resolve_target = id.clone();
        let delete_target = id;
        let has_anchor = !anchor.is_empty();
        let label = if resolved { "Unresolve" } else { "Resolve" };
        view! {
            <div class="cm-item" id=item_id data-resolved=resolved.to_string()>
                <div class="cm-head">
                    <span class="cm-author">{author}</span>
                    <span class="cm-actions">
                        <button class="cm-btn" id=resolve_id
                            on:click=move |_| dispatch("resolveComment", Some(resolve_target.clone()))>
                            {label}
                        </button>
                        <button class="cm-btn cm-delete" id=delete_id title="Delete" aria-label="Delete"
                            on:click=move |_| dispatch("deleteComment", Some(delete_target.clone()))>"×"</button>
                    </span>
                </div>
                <Show when=move || has_anchor>
                    <p class="cm-anchor">{format!("“{anchor}”")}</p>
                </Show>
                <p class="cm-text">{text}</p>
            </div>
        }
    }
    let unresolved = move || {
        threads.with(|t| {
            t.iter()
                .filter(|t| !t.resolved)
                .cloned()
                .collect::<Vec<_>>()
        })
    };
    let resolved =
        move || threads.with(|t| t.iter().filter(|t| t.resolved).cloned().collect::<Vec<_>>());
    let resolved_count = move || threads.with(|t| t.iter().filter(|t| t.resolved).count());
    let title = move || {
        let n = threads.with(|t| t.iter().filter(|t| !t.resolved).count());
        if n > 0 {
            format!("Comments ({n})")
        } else {
            "Comments".to_string()
        }
    };
    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-comments" class:open=move || open.get()>
            <p class="cm-title" id="comment-title">{title}</p>
            <div class="cm-row">
                <input id="comment-value" class="cm-input" placeholder="Comment on the selected text…"
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="cm-btn" id="comment-add" on:click=move |_| submit()>"Add"</button>
            </div>
            <div class="cm-row" style="margin-top:6px">
                <input id="comment-author" class="cm-input" placeholder="Author (@mention)"
                    title="Who the comment is from — empty keeps the session identity"
                    prop:value=move || author.get()
                    on:input=move |e: web_sys::Event| author.set(event_target_value(&e))/>
            </div>
            <p class="cm-note">"Anchors the comment to the selection; a bare caret has nothing to comment on."</p>
            <div class="cm-list" id="comment-list">
                <Show when=move || threads.with(|t| t.is_empty())>
                    <p class="cm-empty">"No comments yet. Select text, then add a comment above."</p>
                </Show>
                <For each=unresolved key=|t| t.id.clone() children=move |t| item(t, dispatch) />
                <Show when=move || resolved_count() != 0>
                    <p class="cm-resolved">{move || format!("Resolved ({})", resolved_count())}</p>
                </Show>
                <For each=resolved key=|t| t.id.clone() children=move |t| item(t, dispatch) />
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

    /// The bare buttons answer or refuse honestly: the panel openers say it is not mounted, a
    /// bare caret and a blank text are refused by the engine, and nothing else is our business.
    #[test]
    fn dispatch_without_a_panel() {
        let ui = ui();
        assert!(exec(&cmd("bold", None), &ui).is_none());
        assert_eq!(
            exec(&cmd("addComment", None), &ui),
            Some(Err("the comments panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("toggleComment", None), &ui),
            Some(Err("the comments panel is not mounted".into()))
        );
        // No selection → nothing to anchor; a blank text never reaches the document.
        assert_eq!(
            exec(&cmd("addComment", Some("note")), &ui),
            Some(Err("select the text to comment first".into()))
        );
        assert_eq!(
            exec(&cmd("addComment", Some("   ")), &ui),
            Some(Err("type the comment text".into()))
        );
        // Nothing at the caret to resolve or delete — honestly refused.
        assert_eq!(
            exec(&cmd("resolveComment", None), &ui),
            Some(Err("there is no comment at the caret".into()))
        );
        assert_eq!(
            exec(&cmd("deleteComment", Some("1")), &ui),
            Some(Err("there is no comment `1`".into()))
        );
        assert!(!panel_mounted());
    }

    /// The binding the panel and the ribbon go through: the selection becomes an anchored
    /// thread in the engine's model, Resolve toggles it (by id and at the caret), Delete
    /// removes it with its anchors, and the statuses say exactly that.
    #[test]
    fn the_binding_comments_resolves_and_deletes() {
        let ui = ui();
        ui.doc().insert_text("abc def").expect("type");
        ui.doc().key("End", false, false).expect("end");
        ui.doc().key("Home", false, true).expect("select");
        assert_eq!(ui.doc().selected_text(), "abc def");
        assert_eq!(
            exec(&cmd("addComment", Some("  check this  ")), &ui),
            Some(Ok(
                "addComment ok (comment \"check this\" on \"abc def\")".into()
            ))
        );
        let model = ui.doc().model().expect("model");
        assert!(model.contains("\"comments\":[{"), "no comment in the model");
        assert!(
            model.contains("\"comment_anchor\":{\"Start\":\"1\"}"),
            "no Start marker"
        );
        assert!(
            model.contains("\"comment_anchor\":{\"End\":\"1\"}"),
            "no End marker"
        );
        let listed = threads(&ui.doc());
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].id.as_str(), listed[0].anchor.as_str()),
            ("1", "abc def")
        );
        // Resolve by id toggles; the caret (at the selection's end) is inside the range.
        assert_eq!(
            exec(&cmd("resolveComment", Some("1")), &ui),
            Some(Ok("resolveComment ok (resolved comment 1)".into()))
        );
        assert_eq!(
            exec(&cmd("resolveComment", None), &ui),
            Some(Ok("resolveComment ok (re-opened comment 1)".into()))
        );
        assert_eq!(
            exec(&cmd("resolveComment", Some("2")), &ui),
            Some(Err("there is no comment `2`".into()))
        );
        assert_eq!(
            exec(&cmd("deleteComment", None), &ui),
            Some(Ok("deleteComment ok (deleted comment 1)".into()))
        );
        let model = ui.doc().model().expect("model");
        assert!(model.contains("\"comments\":[]"), "a comment survived");
        assert!(
            !model.contains("\"comment_anchor\":{"),
            "a marker run survived"
        );
        assert!(threads(&ui.doc()).is_empty());
    }

    /// The model reader: unresolved threads first, replies under their parent are left out,
    /// the anchored text is what sits between the Start and End markers.
    #[test]
    fn the_list_reads_the_model() {
        let model = serde_json::json!({
            "comments": [
                {"id": "1", "author": "Current User", "date": "", "text": "first", "resolved": true, "parent_id": null},
                {"id": "2", "author": "Current User", "date": "", "text": "second", "resolved": false, "parent_id": null},
                {"id": "3", "author": "Current User", "date": "", "text": "reply", "resolved": false, "parent_id": "1"}
            ],
            "blocks": [{"runs": [
                {"text": "abc "},
                {"comment_anchor": {"Start": "2"}},
                {"text": "de"},
                {"text": "f"},
                {"comment_anchor": {"End": "2"}},
                {"text": " ghi"}
            ]}]
        });
        let listed = list(&model.to_string());
        assert_eq!(
            listed
                .iter()
                .map(|t| (t.id.as_str(), t.resolved, t.anchor.as_str()))
                .collect::<Vec<_>>(),
            vec![("2", false, "def"), ("1", true, "")]
        );
        assert!(list("not json").is_empty());
        assert_eq!(quote("  a\n b  "), "a b");
        assert_eq!(quote(&"x".repeat(41)), format!("{}…", "x".repeat(40)));
    }

    /// With no comment at the caret but threads in the catalogue, the bare Resolve / Delete
    /// fall back to the panel's first thread (the pane IS the fallback in Word) instead of
    /// refusing while the list shows an actionable thread. An EMPTY catalogue still refuses
    /// (dispatch_without_a_panel) — nothing anywhere to act on.
    #[test]
    fn the_bare_buttons_fall_back_to_the_panels_first_thread() {
        let ui = ui();
        let d = ui.doc();
        d.insert_text("abc def").expect("type");
        // anchor the comment on "bc", not on the whole line
        d.key("Home", false, false).expect("home");
        d.key("ArrowRight", false, false).expect("right");
        d.key("ArrowRight", false, true).expect("shift right");
        d.key("ArrowRight", false, true).expect("shift right");
        assert_eq!(
            exec(&cmd("addComment", Some("first")), &ui)
                .expect("owned")
                .expect("ok"),
            "addComment ok (comment \"first\" on \"bc\")"
        );
        // the caret back outside the anchored range
        d.key("Home", false, false).expect("home");

        // nothing at the caret — the fallback resolves the panel's first thread
        assert_eq!(
            exec(&cmd("resolveComment", None), &ui)
                .expect("owned")
                .expect("ok"),
            "resolveComment ok (resolved comment 1)"
        );
        let ts = threads(&d);
        assert_eq!(ts.len(), 1, "{ts:?}");
        assert!(ts.iter().all(|t| t.resolved), "{ts:?}");

        // and the fallback deletes it, anchors included
        assert_eq!(
            exec(&cmd("deleteComment", None), &ui)
                .expect("owned")
                .expect("ok"),
            "deleteComment ok (deleted comment 1)"
        );
        assert!(threads(&d).is_empty());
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

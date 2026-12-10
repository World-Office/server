//! Toc (`ribbon::ops`): the References tab's reference commands —
//! `insertToc` / `addTocText` / `updateToc` (Table of Contents group), `insertIndexEntry` /
//! `insertIndex` / `updateIndex` (Index group) and `insertTableOfFigures` (Captions group).
//!
//! All seven are engine structure ops through `Doc::structure_value` (family `toc`): the
//! TOC / figures tables collect the document's headings and captions into a `TOC` field's
//! cached result, the mark entry puts an invisible `XE` field at the caret, the index
//! compiles the marks, and the table of figures numbers the captions' `SEQ` fields.
//! One panel per value-carrying command (a links-style mode panel): the bare ribbon buttons
//! open it — Table of Contents asks for the heading levels, Add Text for the text, Mark
//! Entry for the term, Table of Figures for the caption label; Enter (or Apply) runs the op
//! and the panel closes. `updateToc` / `insertIndex` / `updateIndex` need no value and run
//! the op at once.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "addTocText",
    "insertToc",
    "updateToc",
    "insertIndex",
    "insertIndexEntry",
    "updateIndex",
    "insertTableOfFigures",
    // The depth-6 dialog (DD-TOC) — a NEW name (ADR-F3): the engine-mapped toc op names
    // above stay this module's, the dialog is one more.
    "tocDialog",
];

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>, RwSignal<String>)>>;

thread_local! {
    /// `(open, mode, value)` of the one panel — `mode` is the panel-opening command's mode.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The `(engine op, status)` of a valued command — the layout refresh IS the change, so the
/// status only names what landed.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    let (op, status) = match command {
        "insertToc" => {
            let range = if value.trim().is_empty() {
                "1-3"
            } else {
                value.trim()
            };
            (
                "insert-toc",
                format!("insertToc ok (table of contents, headings {range})"),
            )
        }
        "addTocText" => (
            "add-toc-text",
            format!(
                "addTocText ok (added \"{}\" to the table of contents)",
                value.trim()
            ),
        ),
        "updateToc" => (
            "update-toc",
            "updateToc ok (the table of contents is current)".into(),
        ),
        "insertIndex" => (
            "insert-index",
            "insertIndex ok (index field at the caret)".into(),
        ),
        "insertIndexEntry" => (
            "insert-index-entry",
            format!(
                "insertIndexEntry ok (\"{}\" marked for the index)",
                value.trim()
            ),
        ),
        "updateIndex" => (
            "update-index",
            "updateIndex ok (the index is current)".into(),
        ),
        "insertTableOfFigures" => (
            "insert-table-of-figures",
            format!(
                "insertTableOfFigures ok (table of figures — {})",
                value.trim()
            ),
        ),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => return Err(format!("internal: `{other}` is owned but not dispatched")),
    };
    let layout = ui.doc().structure_value(op, value)?;
    ui.refresh(&layout);
    Ok(status)
}

/// The commands whose bare ribbon button opens the panel, with its mode and open status.
fn panel_mode(command: &str) -> Option<(&'static str, &'static str)> {
    match command {
        "insertToc" => Some(("toc", "insertToc ok (pick the heading levels, then Apply)")),
        "addTocText" => Some(("toc-text", "addTocText ok (type the text to add)")),
        "insertIndexEntry" => Some(("index-entry", "insertIndexEntry ok (type the term to mark)")),
        "insertTableOfFigures" => Some((
            "figures",
            "insertTableOfFigures ok (type the caption label)",
        )),
        _ => None,
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    if cmd.command == "tocDialog" {
        return Some(match open_dialog(ui) {
            Ok(s) => Ok(s),
            Err(e) => Err(e),
        });
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare buttons of the panel-opening commands open the panel in their mode; a
        // valued dispatch (the panel's submit, or a valued `Doc::exec`) runs the op.
        (command, None) => match panel_mode(command) {
            Some((mode, text)) => open_panel(mode, text),
            None => apply(ui, command, ""),
        },
        (command, value) => {
            let out = apply(ui, command, value.unwrap_or(""));
            if out.is_ok() {
                close_panel();
                crate::editor::focus_input();
            }
            out
        }
    })
}

/// Show the panel in `mode`; `text` is the status to show when that worked.
fn open_panel(mode: &'static str, text: &'static str) -> Result<String, String> {
    let shown = STATE.with(|s| {
        if let Some((open, m, _)) = *s.borrow() {
            m.set(mode);
            open.set(true);
            true
        } else {
            false
        }
    });
    if shown {
        Ok(text.into())
    } else {
        Err("the toc panel is not mounted".into())
    }
}

fn close_panel() {
    STATE.with(|s| {
        if let Some((open, _, _)) = *s.borrow() {
            open.set(false);
        }
    });
}

/// The panel is mounted (the ribbon rendered it) — host tests run without one.
#[cfg(test)]
fn panel_mounted() -> bool {
    STATE.with(|s| s.borrow().is_some())
}

/// What the panel shows in `mode`: `(title, input placeholder, submit command, note)`.
fn mode_texts(mode: &'static str) -> (&'static str, &'static str, &'static str, &'static str) {
    match mode {
        "toc" => (
            "Table of Contents",
            "Heading levels (1-3)",
            "insertToc",
            "Collects the document's headings into a TOC field at the caret.",
        ),
        "toc-text" => (
            "Add Text to the Table of Contents",
            "Text to add",
            "addTocText",
            "Appends a line to the table of contents without a heading of its own.",
        ),
        "index-entry" => (
            "Mark Index Entry",
            "Term (term:sub-entry nests)",
            "insertIndexEntry",
            "Puts an invisible XE mark at the caret; Update Index compiles them.",
        ),
        _ => (
            "Table of Figures",
            "Caption label (Figure, Table …)",
            "insertTableOfFigures",
            "Numbers the captions' SEQ fields and lists their lines.",
        ),
    }
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // The panel's own styles (inline — the module owns nothing outside its source file).
    const CSS: &str = ".ops-panel#ops-toc{display:none;position:absolute;top:150px;left:0;\
z-index:100;width:280px;padding:10px;box-sizing:border-box;background:var(--wo-bg-panel,#f9f9f9);\
border:1px solid #ccc;border-radius:4px;box-shadow:0 4px 8px rgba(0,0,0,.1);font-family:sans-serif;\
font-size:12px;color:#222}.ops-panel#ops-toc.open{display:block}.toc-title{margin:0 0 8px;\
font-size:12px;font-weight:600}.toc-row{display:flex;gap:6px}.toc-input{flex:1;min-width:0;\
height:24px;padding:0 6px;border:1px solid #b5b5b5;border-radius:3px;font:inherit;font-size:13px}\
.toc-input:focus{outline:1px solid #2f6fed}.toc-btn{padding:0 10px;height:24px;font:inherit;\
color:inherit;background:#fff;border:1px solid #ccc;border-radius:3px;cursor:pointer}.toc-btn:hover\
{background:#eef3fb}.toc-note{margin:8px 0 0;color:#666}";
    let open = RwSignal::new(false);
    let mode = RwSignal::new("toc");
    let value = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, mode, value)));

    let status = ui.status;
    let submit = move || {
        let command: &'static str = mode_texts(mode.get()).2;
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value: Some(value.get()),
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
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
                    .and_then(|d| d.get_element_by_id("toc-value"))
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
            .closest("#ops-toc, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-toc" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="toc-title">{move || mode_texts(mode.get()).0}</p>
            <div class="toc-row">
                <input id="toc-value" class="toc-input"
                    placeholder=move || mode_texts(mode.get()).1.to_string()
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="toc-btn" id="toc-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            <p class="toc-note">{move || mode_texts(mode.get()).3}</p>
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

    /// The bare buttons open the panel (or say it is not mounted); the value-less run-at-once
    /// commands answer honestly through the engine; nothing else is our business.
    #[test]
    fn dispatch_without_a_panel() {
        let ui = ui();
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui).is_none());
        for command in [
            "insertToc",
            "addTocText",
            "insertIndexEntry",
            "insertTableOfFigures",
        ] {
            assert_eq!(
                exec(&cmd(command, None), &ui),
                Some(Err("the toc panel is not mounted".into())),
                "{command}"
            );
        }
        // updateToc with no TOC in the document is an honest refusal, not a fake ok.
        assert_eq!(
            exec(&cmd("updateToc", None), &ui),
            Some(Err("there is no table of contents to update".into()))
        );
        assert_eq!(
            exec(&cmd("updateIndex", None), &ui),
            Some(Err("there is no index to update".into()))
        );
        assert!(!panel_mounted());
    }

    /// The binding the panel submits through: a TOC over two headings (collected into the
    /// field's cached result), an update that re-collects, an added text line, XE marks
    /// compiled into the index and a numbered caption listed by the table of figures.
    /// (The panel's own path — refresh, focus — needs the DOM: the browser gate covers it.)
    #[test]
    fn the_binding_builds_the_reference_fields() {
        let ui = ui();
        let pressed = crate::ribbon::control::Pressed::default();
        let heading = |ui: &Ui, n: u8| {
            ui.doc()
                .exec(
                    &Cmd {
                        id: "",
                        command: if n == 1 { "heading1" } else { "heading2" },
                        value: None,
                    },
                    &pressed,
                )
                .expect("heading");
        };
        // Two headings: "Alpha" (level 1) and "Beta" (level 2, after an Enter that inherits).
        ui.doc().insert_text("Alpha").expect("type");
        heading(&ui, 1);
        ui.doc().key("Enter", false, false).expect("break");
        ui.doc().insert_text("Beta").expect("type");
        heading(&ui, 2);
        // The TOC at the caret collects both headings into the cached result.
        ui.doc().structure_value("insert-toc", "1-3").expect("toc");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        let toc = &model["blocks"][2];
        assert_eq!(
            toc["fields"][0]["instruction"],
            serde_json::json!(r#" TOC \o "1-3" \h "#),
            "{toc}"
        );
        assert_eq!(
            toc["fields"][0]["cached_result"],
            serde_json::json!("Alpha\n  Beta")
        );
        assert_eq!(toc["fields"][0]["kind"], serde_json::json!("Toc"));
        // An update re-collects (nothing changed — the same lines), and added text appends.
        ui.doc().structure_value("update-toc", "").expect("update");
        ui.doc()
            .structure_value("add-toc-text", "Appendix")
            .expect("add text");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        assert_eq!(
            model["blocks"][2]["fields"][0]["cached_result"],
            serde_json::json!("Alpha\n  Beta\nAppendix"),
            "{model}"
        );
        // An XE mark is invisible; the index compiles the marks; the mark never un-heads.
        ui.doc().key("Enter", false, false).expect("break");
        ui.doc().insert_text("Rust grows").expect("type");
        ui.doc()
            .structure_value("insert-index-entry", "Rust")
            .expect("mark");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        assert!(
            model["blocks"][2]["runs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["field"]["Instruction"] == serde_json::json!(" XE \"Rust\" ")),
            "{model}"
        );
        ui.doc().key("Enter", false, false).expect("break");
        ui.doc().structure_value("insert-index", "").expect("index");
        ui.doc()
            .structure_value("update-index", "")
            .expect("compile");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        assert_eq!(
            model["blocks"][4]["fields"][0]["cached_result"],
            serde_json::json!("R\nRust"),
            "{model}"
        );
        // A caption (the field dialog's SEQ) is numbered by the table of figures.
        ui.doc().key("Enter", false, false).expect("break");
        ui.doc().insert_text("Figure ").expect("type");
        ui.doc()
            .structure_value("insert-field", "SEQ Figure")
            .expect("seq");
        ui.doc().key("Enter", false, false).expect("break");
        ui.doc()
            .structure_value("insert-table-of-figures", "Figure")
            .expect("figures");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        let caption = &model["blocks"][4];
        assert_eq!(
            caption["fields"][0]["cached_result"],
            serde_json::json!("1")
        );
        assert_eq!(
            caption["runs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["text"].as_str().unwrap_or(""))
                .collect::<Vec<_>>(),
            vec!["Figure ", "", "", "", "1", ""],
            "{caption}"
        );
        let figures = &model["blocks"][6];
        assert_eq!(
            figures["fields"][0]["instruction"],
            serde_json::json!(r#" TOC \c "Figure" \h "#)
        );
        assert_eq!(
            figures["fields"][0]["cached_result"],
            serde_json::json!("Figure 1")
        );
    }

    /// A bad value is refused by the engine and passed through as the honest reason.
    #[test]
    fn bad_values_are_refused_honestly() {
        let ui = ui();
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        ui.doc().insert_text("plain").expect("type");
        assert_eq!(
            exec(&cmd("insertToc", Some("abc")), &ui),
            Some(Err(
                "the heading levels look like \"1-3\" (two numbers, low first)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("addTocText", Some("x")), &ui),
            Some(Err(
                "insert the table of contents first — there is nothing to add the text to".into()
            ))
        );
        assert_eq!(
            exec(&cmd("insertIndexEntry", Some("   ")), &ui),
            Some(Err(
                "type a term to mark for the index (or select it first)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("insertTableOfFigures", Some("")), &ui),
            Some(Err(
                "type the caption label the table collects (Figure, Table …)".into()
            ))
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

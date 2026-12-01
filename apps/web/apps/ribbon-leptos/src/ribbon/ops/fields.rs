//! Fields (`ribbon::ops`): `insertField` (Insert > Field — the field dialog),
//! `insertPageNumber` (Insert > Page Number — `Page PAGE of NUMPAGES` in the header),
//! `insertCaption` (References > Insert Caption — a caption paragraph "Figure 1: text" after
//! the caret's block, numbered by the engine) and `insertCrossReference` (References >
//! Cross-reference — a REF field at the caret resolving a bookmark's text).
//!
//! All four are engine structure ops through `Doc::structure_value`:
//! * `insert-field` carries the field name ("PAGE", "NUMPAGES", "DATE" — upper-cased by the engine)
//! * `insert-page-number` takes none
//! * `insert-caption` carries the caption text (or "Table: text" for another label); blank is refused
//! * `insert-cross-reference` carries the bookmark name (Insert > Bookmark makes one); an
//!   unknown name is refused
//!
//! The bare Field button opens this panel; Enter (or Apply) runs the op and the panel closes.
//!
//! RENDER: a field's computed result is drawn by the painter from the very same runs —
//! every `ui.refresh(&layout)` here re-lays the model out, and the layout maps the cached
//! text between the field's `separate` and `end` markers (what the dialog inserts at the
//! caret: a PAGE / NUMPAGES result, a SEQ caption number, the REF target) to the box where
//! the painter fills Word's field-shading grey behind the glyphs. The glyphs never move, the
//! plumbing (begin / instruction / end) never shows.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "insertField",
    "insertPageNumber",
    "insertCaption",
    "insertCrossReference",
];

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<String>, RwSignal<&'static str>)>>;

thread_local! {
    /// `(open, value, mode)` of the one fields dialog; `mode` is the command Apply runs.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The engine op behind `command` — the layout refresh is the whole change, so the status just
/// names what landed.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    match command {
        "insertField" => {
            let name = value.trim().to_ascii_uppercase();
            let layout = ui.doc().structure_value("insert-field", value)?;
            ui.refresh(&layout);
            Ok(format!("insertField ok (field \"{name}\")"))
        }
        "insertPageNumber" => {
            let layout = ui.doc().structure_value("insert-page-number", "")?;
            ui.refresh(&layout);
            Ok("insertPageNumber ok (PAGE field in the header)".into())
        }
        "insertCaption" => {
            let text = value.trim();
            let layout = ui.doc().structure_value("insert-caption", text)?;
            ui.refresh(&layout);
            Ok(format!(
                "insertCaption ok (inserted \"{text}\" as a numbered caption after the caret)"
            ))
        }
        "insertCrossReference" => {
            let name = value.trim();
            let layout = ui.doc().structure_value("insert-cross-reference", name)?;
            ui.refresh(&layout);
            Ok(format!(
                "insertCrossReference ok (inserted a reference to bookmark \"{name}\" at the caret)"
            ))
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => Err(format!("internal: `{other}` is owned but not dispatched")),
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon buttons open the dialog in their own mode — Apply runs that command.
        ("insertField", None) => open_panel("insertField", "insertField ok (type the field name)"),
        ("insertCaption", None) => {
            open_panel("insertCaption", "insertCaption ok (type the caption)")
        }
        ("insertCrossReference", None) => open_panel(
            "insertCrossReference",
            "insertCrossReference ok (name the bookmark)",
        ),
        // insertPageNumber (and a valued insertField) run the op at once.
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

/// The dialog's copy follows its mode — a caption is not a field name.
fn title_of(mode: &'static str) -> &'static str {
    match mode {
        "insertCaption" => "Insert caption",
        "insertCrossReference" => "Insert cross-reference",
        _ => "Insert field",
    }
}
fn placeholder_of(mode: &'static str) -> &'static str {
    match mode {
        "insertCaption" => "Caption text (or \"Table: the text\")",
        "insertCrossReference" => "Bookmark name (Insert > Bookmark creates one)",
        _ => "Field name (PAGE, NUMPAGES, DATE …)",
    }
}
fn note_of(mode: &'static str) -> &'static str {
    match mode {
        "insertCaption" => "Lands a numbered caption paragraph after the caret's block.",
        "insertCrossReference" => {
            "Inserts a reference to the bookmark at the caret; it shows the bookmark's text."
        }
        _ => "Inserts the field at the caret; the name shows until the field is updated.",
    }
}

/// Show the dialog in `mode`; `text` is the status to show when that worked.
fn open_panel(mode: &'static str, text: &'static str) -> Result<String, String> {
    let shown = STATE.with(|s| {
        if let Some((open, value, m)) = *s.borrow() {
            m.set(mode);
            value.set(String::new());
            open.set(true);
            true
        } else {
            false
        }
    });
    if shown {
        Ok(text.into())
    } else {
        Err("the fields panel is not mounted".into())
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

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // The dialog's own styles (inline — the module owns nothing outside its source file).
    const CSS: &str = ".ops-panel#ops-fields{display:none;position:absolute;top:150px;left:0;\
z-index:100;width:280px;padding:10px;box-sizing:border-box;background:var(--wo-bg-panel,#f9f9f9);\
border:1px solid #ccc;border-radius:4px;box-shadow:0 4px 8px rgba(0,0,0,.1);font-family:sans-serif;\
font-size:12px;color:#222}.ops-panel#ops-fields.open{display:block}.fld-title{margin:0 0 8px;\
font-size:12px;font-weight:600}.fld-row{display:flex;gap:6px}.fld-input{flex:1;min-width:0;\
height:24px;padding:0 6px;border:1px solid #b5b5b5;border-radius:3px;font:inherit;font-size:13px}\
.fld-input:focus{outline:1px solid #2f6fed}.fld-btn{padding:0 10px;height:24px;font:inherit;\
color:inherit;background:#fff;border:1px solid #ccc;border-radius:3px;cursor:pointer}.fld-btn:hover\
{background:#eef3fb}.fld-note{margin:8px 0 0;color:#666}";
    let open = RwSignal::new(false);
    let value = RwSignal::new(String::new());
    let mode = RwSignal::new("insertField");
    STATE.with(|s| *s.borrow_mut() = Some((open, value, mode)));

    let status = ui.status;
    let submit = move || {
        let command = mode.get();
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
    // A dialog that asks for text takes the keyboard once it is on screen.
    let open_changed = move || {
        if open.get() {
            let focus = wasm_bindgen::closure::Closure::once_into_js(move || {
                let _ = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("field-value"))
                    .map(|e| e.dyn_into::<web_sys::HtmlElement>().map(|t| t.focus()));
            });
            let _ = web_sys::window()
                .map(|w| w.request_animation_frame(focus.unchecked_ref::<js_sys::Function>()));
        }
    };
    Effect::new(open_changed);
    // A click anywhere else closes the dialog (the ribbon's own dispatch runs after the click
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
            .closest("#ops-fields, button, [role=tab]")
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
        <div class="ops-panel" id="ops-fields" class:open=move || open.get()>
            <p class="fld-title">{move || title_of(mode.get())}</p>
            <div class="fld-row">
                <input id="field-value" class="fld-input"
                    placeholder=move || placeholder_of(mode.get())
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="fld-btn" id="field-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            <p class="fld-note">{move || note_of(mode.get())}</p>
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

    /// The bare buttons answer or refuse honestly: insertField opens the dialog (or says it is
    /// not mounted), insertPageNumber runs the engine op with no dialog, a bad field name is
    /// refused by the engine, and nothing else is our business.
    /// The bare buttons answer or refuse honestly: insertField opens the dialog (or says it is
    /// not mounted), a bad field name is refused by the engine, and nothing else is our
    /// business. The ok statuses (`insertPageNumber ok …`) ride the view refresh, which needs
    /// the DOM — the browser gate covers them; here the ENGINE truth stands in.
    #[test]
    fn dispatch_without_a_panel() {
        let ui = ui();
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui).is_none());
        assert_eq!(
            exec(&cmd("insertField", None), &ui),
            Some(Err("the fields panel is not mounted".into()))
        );
        // A blank field name is refused by the engine and passed through honestly.
        assert_eq!(
            exec(&cmd("insertField", Some("   ")), &ui),
            Some(Err("type a field name (PAGE, NUMPAGES, DATE …)".into()))
        );
        // The ok paths run the engine first: the page number into the header, the field at the
        // caret (lower case in — the engine upper-cases).
        ui.doc()
            .structure_value("insert-page-number", "")
            .expect("page number");
        ui.doc()
            .structure_value("insert-field", "numpages")
            .expect("field");
        // A caption is a numbered paragraph; a cross-reference needs a real bookmark and
        // blank values are honest errs (the panel's own empty-submit path, not a fake ok).
        ui.doc()
            .structure_value("insert-bookmark", "fig1")
            .expect("bookmark");
        ui.doc()
            .structure_value("insert-caption", "Overview")
            .expect("caption");
        ui.doc()
            .structure_value("insert-cross-reference", "fig1")
            .expect("cross-reference");
        assert!(
            ui.doc().structure_value("insert-caption", "").is_err(),
            "a blank caption is refused"
        );
        assert!(
            ui.doc()
                .structure_value("insert-cross-reference", "no-such-bookmark")
                .is_err(),
            "an unknown bookmark is refused"
        );
        let model = ui.doc().model().expect("model");
        assert!(
            model.contains("\"header\":{\"blocks\""),
            "no header in {model}"
        );
        assert!(model.contains(" PAGE "), "no PAGE field in {model}");
        assert!(model.contains(" NUMPAGES "), "no NUMPAGES field in {model}");
        assert!(
            model.contains("SEQ Figure"),
            "no SEQ Figure field in {model}"
        );
        assert!(model.contains("REF "), "no REF field in {model}");
        assert!(!panel_mounted());
    }

    /// The binding the panel submits through: the field dialog's field lands at the caret as a
    /// complex field (begin / instruction / separate / cached result / end) and the page number
    /// lands in the header's paragraph. (The panel's own path — refresh, focus — needs the DOM:
    /// the browser gate covers it.)
    #[test]
    fn the_binding_inserts_fields() {
        let ui = ui();
        ui.doc().insert_text("abc").expect("type");
        ui.doc()
            .structure_value("insert-field", "PAGE")
            .expect("field");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        let runs = model["blocks"][0]["runs"].as_array().expect("runs");
        // The complex-field markers ride the runs (unit variants as plain strings, the others
        // as their tagged form). Keep the RUN index of each marker.
        let marked: Vec<(usize, String)> = runs
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let f = &r["field"];
                if f.is_null() {
                    None
                } else {
                    let name = f
                        .as_object()
                        .and_then(|o| o.keys().next().cloned())
                        .or_else(|| f.as_str().map(Into::into))?;
                    Some((i, name))
                }
            })
            .collect();
        assert_eq!(
            marked.iter().map(|(_, m)| m.as_str()).collect::<Vec<_>>(),
            vec!["Begin", "Instruction", "Separate", "End"],
            "{marked:?}"
        );
        let at = |name: &str| {
            marked
                .iter()
                .find(|(_, m)| m.as_str() == name)
                .map(|(i, _)| *i)
                .unwrap()
        };
        assert_eq!(
            runs[at("Instruction")]["field"]["Instruction"],
            serde_json::json!(" PAGE "),
            "{runs:?}"
        );
        // The cached result between `separate` and `end` is what renders.
        assert_eq!(runs[at("Separate") + 1]["text"], serde_json::json!("PAGE"));

        ui.doc()
            .structure_value("insert-page-number", "")
            .expect("page number");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        let header = &model["header"]["blocks"];
        assert_eq!(header.as_array().map(Vec::len), Some(1), "{model}");
        let fields = header[0]["fields"].as_array().expect("fields");
        assert_eq!(
            fields
                .iter()
                .map(|f| f["kind"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["Page", "NumPages"],
            "{fields:?}"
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

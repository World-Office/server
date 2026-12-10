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
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "insertField",
    "insertPageNumber",
    "insertCaption",
    "insertCrossReference",
    // The References-depth dialog (R-CAPTION) — a NEW name (ADR-F3): the engine-mapped
    // insert-caption stays this module's op, the dialog is one more command.
    "captionDialog",
    // The References-depth dialog (R-CROSSREF) — likewise a NEW name over the engine-mapped
    // insert-cross-reference.
    "crossrefDialog",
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
    if cmd.command == "captionDialog" {
        return Some(open_caption_dialog());
    }
    if cmd.command == "crossrefDialog" {
        return Some(open_crossref_dialog(ui));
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
    // The caption dialog's signals (created once) and its form + OK hook, registered with
    // the shared shell (the DialogHost is mounted once in ops::Panels).
    LABEL.set(Some(RwSignal::new("Figure".to_string())));
    TEXT.set(Some(RwSignal::new(String::new())));
    NUMBERING.set(Some(RwSignal::new("ARABIC".to_string())));
    EXCLUDE.set(Some(RwSignal::new(false)));
    INCLUDE_CHAPTER.set(Some(RwSignal::new(false)));
    CHAPTER_STYLE.set(Some(RwSignal::new("Heading1".to_string())));
    SEPARATOR.set(Some(RwSignal::new(": ".to_string())));
    dialog::register_body(DIALOG_ID, caption_body);
    dialog::register_on_ok(DIALOG_ID, on_caption_ok);

    // The cross-reference dialog's signals (created once) and its form + OK hook.
    X_TYPE.set(Some(RwSignal::new("Bookmark".to_string())));
    X_TARGET.set(Some(RwSignal::new(String::new())));
    X_TARGETS.set(Some(RwSignal::new(Vec::new())));
    X_LINK.set(Some(RwSignal::new(true)));
    X_ABOVE.set(Some(RwSignal::new(false)));
    X_SEP.set(Some(RwSignal::new(false)));
    X_BOOKMARKS.set(Some(RwSignal::new(Vec::new())));
    X_HEADINGS.set(Some(RwSignal::new(Vec::new())));
    X_FIGURES.set(Some(RwSignal::new(Vec::new())));
    dialog::register_body(CROSSREF_ID, crossref_body);
    dialog::register_on_ok(CROSSREF_ID, on_crossref_ok);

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

// ── the caption dialog (R-CAPTION) ──────────────────────────────────────────────────────────

const DIALOG_ID: &'static str = "caption";

thread_local! {
    /// The dialog's fields, created once by the Panel (host tests run without one).
    static LABEL: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static TEXT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static NUMBERING: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static EXCLUDE: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static INCLUDE_CHAPTER: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static CHAPTER_STYLE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static SEPARATOR: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
}

/// The signal `cell` was given on mount (`Panel`) — none off-wasm.
fn sig_str(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<String>>>>) -> RwSignal<String> {
    cell.with(|c| c.get().expect("signal mounted"))
}
/// [`sig_str`] for a bool.
fn sig_bool(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(|c| c.get().expect("signal mounted"))
}

/// `captionDialog`: open the dialog (the census's tabs are EMPTY — one panel), prefilled
/// with the defaults the engine spells (`: ` separator, ARABIC, no chapter number).
fn open_caption_dialog() -> Result<String, String> {
    if TEXT.with(Cell::get).is_none() {
        return Err("the caption dialog is not mounted".into());
    }
    sig_str(&LABEL).set("Figure".to_string());
    sig_str(&TEXT).set(String::new());
    sig_str(&NUMBERING).set("ARABIC".to_string());
    sig_bool(&EXCLUDE).set(false);
    sig_bool(&INCLUDE_CHAPTER).set(false);
    sig_str(&CHAPTER_STYLE).set("Heading1".to_string());
    sig_str(&SEPARATOR).set(": ".to_string());
    dialog::open(DialogSpec {
        id: DIALOG_ID,
        title: "Insert caption",
        tabs: &[],
    });
    Ok("captionDialog ok (dialog open)".into())
}

/// The composed caption JSON — the engine's `insert-caption` structured value.
fn compose_caption_spec() -> String {
    caption_spec_json(
        &sig_str(&LABEL).get(),
        &sig_str(&TEXT).get(),
        &sig_str(&NUMBERING).get(),
        sig_bool(&EXCLUDE).get(),
        sig_bool(&INCLUDE_CHAPTER).get(),
        &sig_str(&CHAPTER_STYLE).get(),
        &sig_str(&SEPARATOR).get(),
    )
}

/// The engine's `insert-caption` structured value for these dialog fields — split from the
/// signals so host tests (no shell) can pin what OK sends.
fn caption_spec_json(
    label: &str,
    text: &str,
    numbering: &str,
    exclude_label: bool,
    include_chapter: bool,
    chapter_style: &str,
    separator: &str,
) -> String {
    serde_json::json!({
        "label": label,
        "text": text,
        "numbering": numbering,
        "excludeLabel": exclude_label,
        "includeChapter": include_chapter,
        "chapterStyle": chapter_style,
        "separator": separator,
    })
    .to_string()
}

/// The dialog's OK: insert the composed caption after the caret's block, refresh, close.
/// Errors surface verbatim and the dialog STAYS open (the toc dialog's rule).
fn on_caption_ok(ui: &Ui) {
    let applied = (|| -> Result<String, String> {
        let spec = compose_caption_spec();
        let layout = ui.doc().structure_value("insert-caption", &spec)?;
        ui.refresh(&layout);
        Ok("captionDialog ok (caption inserted)".to_string())
    })();
    match applied {
        Ok(status) => {
            ui.status.set(status);
            dialog::close();
        }
        Err(e) => ui.status.set(format!("captionDialog failed — {e}")),
    }
}

/// A checkbox with its label (the OO ch…CheckBox rows).
fn caption_check(id: &'static str, label: &'static str, sig: RwSignal<bool>) -> impl IntoView {
    let on_change = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        sig.set(checked);
    };
    view! {
        <div class="dlg-check">
            <input type="checkbox" id=id prop:checked=move || sig.get() on:change=on_change />
            <label for=id>{label}</label>
        </div>
    }
}

/// A select with its label; `options` = (value, text).
fn caption_select(
    id: &'static str,
    label: &'static str,
    sig: RwSignal<String>,
    options: &[(&'static str, &'static str)],
) -> impl IntoView {
    let on_input = move |e: web_sys::Event| sig.set(event_target_value(&e));
    view! {
        <div class="dlg-row">
            <label for=id>{label}</label>
            <select id=id prop:value=move || sig.get() on:input=on_input>
                {options.iter().map(|(v, text)| view! { <option value=*v>{*text}</option> }).collect_view()}
            </select>
        </div>
    }
}

/// A text field with its label, DISABLED while `enabled` says so (OO disables the chapter
/// style + separator combos until "Include chapter number" is checked).
fn caption_text(
    id: &'static str,
    label: &'static str,
    sig: RwSignal<String>,
    enabled: Option<RwSignal<bool>>,
) -> impl IntoView {
    let on_input = move |e: web_sys::Event| sig.set(event_target_value(&e));
    view! {
        <div class="dlg-row">
            <label for=id>{label}</label>
            <input type="text" id=id prop:value=move || sig.get() on:input=on_input
                prop:disabled=move || enabled.map(|e| !e.get()).unwrap_or(false) />
        </div>
    }
}

/// The registered caption form — the census's 8 fields minus the two the engine cannot
/// honour (`Insert` placement and OO's label-table buttons are declared deferred in the
/// golden). ids = the contract's `wo` selectors; every input has a real `<label for>`.
fn caption_body(_ui: Ui) -> AnyView {
    view! {
        <div class="dlg-row">
            <label for="caption-text">"Caption"</label>
            <input type="text" id="caption-text"
                prop:value=move || sig_str(&TEXT).get()
                on:input=move |e: web_sys::Event| sig_str(&TEXT).set(event_target_value(&e)) />
        </div>
        {caption_select(
            "caption-label",
            "Label",
            sig_str(&LABEL),
            &[("Figure", "Figure"), ("Table", "Table"), ("Equation", "Equation")],
        )}
        {caption_check(
            "caption-exclude-label",
            "Exclude label from caption",
            sig_bool(&EXCLUDE),
        )}
        {caption_select(
            "caption-numbering",
            "Numbering",
            sig_str(&NUMBERING),
            &[
                ("ARABIC", "1, 2, 3,..."),
                ("alphabetic", "a, b, c,..."),
                ("roman", "i, ii, iii,..."),
                ("ROMAN", "I, II, III,..."),
            ],
        )}
        {caption_check(
            "caption-include-chapter",
            "Include chapter number",
            sig_bool(&INCLUDE_CHAPTER),
        )}
        {caption_text(
            "caption-chapter-style",
            "Chapter starts with style",
            sig_str(&CHAPTER_STYLE),
            Some(sig_bool(&INCLUDE_CHAPTER)),
        )}
        {caption_select(
            "caption-separator",
            "Use separator",
            sig_str(&SEPARATOR),
            &[
                (": ", ": (colon)"),
                (". ", ". (period)"),
                ("- ", "- (hyphen)"),
                ("— ", "— (long dash)"),
                ("– ", "– (dash)"),
            ],
        )}
    }
    .into_any()
}

// ── the cross-reference dialog (R-CROSSREF) ─────────────────────────────────────────────────

const CROSSREF_ID: &'static str = "crossref";

/// The target option `(engine value, shown text)` — a bookmark's name, a heading's or a
/// caption's text (what the engine resolves them by).
type Options = Vec<(String, String)>;

thread_local! {
    /// The dialog's fields, created once by the Panel (host tests run without one).
    static X_TYPE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static X_TARGET: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static X_TARGETS: Cell<Option<RwSignal<Options>>> = const { Cell::new(None) };
    static X_LINK: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static X_ABOVE: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static X_SEP: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// The document's reference targets, read at open (`get_bookmarks`, the model's outline
    /// levels and SEQ captions) — the type switch re-populates the chooser from these
    /// without touching the document again.
    static X_BOOKMARKS: Cell<Option<RwSignal<Options>>> = const { Cell::new(None) };
    static X_HEADINGS: Cell<Option<RwSignal<Options>>> = const { Cell::new(None) };
    static X_FIGURES: Cell<Option<RwSignal<Options>>> = const { Cell::new(None) };
}

/// [`sig_str`] for an options list.
fn sig_list(
    cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<Options>>>>,
) -> RwSignal<Options> {
    cell.with(|c| c.get().expect("signal mounted"))
}

/// `referenceTo` of the dialog's "Reference type" choice — what the engine resolves the
/// target as. A numbered item sends "paragraph number" (the ` \n ` form) so that
/// "Separate numbers with" has something real to switch (` \w `, Word's full context); a
/// heading is resolved by its text and outline level (` STYLEREF `); a bookmark — and a
/// figure, whose caption the reference reaches through a bookmark wrapped around it —
/// resolve as plain bookmark text.
fn reference_to_of(kind: &str) -> &'static str {
    match kind {
        "Numbered item" => "paragraph number",
        "Heading" => "heading",
        _ => "bookmark text",
    }
}

/// The document's bookmarks as `(name, name)` options — the chooser's Bookmark targets.
fn crossref_bookmarks(ui: &Ui) -> Options {
    let raw = wo_renderer_wasm::get_bookmarks(ui.doc().handle()).unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .map(|list| {
            list.iter()
                .filter_map(|b| b["name"].as_str().map(String::from))
                .map(|name| (name.clone(), name))
                .collect()
        })
        .unwrap_or_default()
}

/// The document's `(headings, figures)` as text options: headings are the paragraphs with
/// an outline level (the Heading buttons set it), figures the SEQ captions — read from the
/// model dump (`blocks[].runs[].text`, `properties.outline_level`, `fields[].instruction`),
/// the same shape `woProbe("model")` shows. An empty text is nobody's target.
fn crossref_headings_figures(ui: &Ui) -> (Options, Options) {
    let Ok(model) = ui.doc().model() else {
        return (Vec::new(), Vec::new());
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&model) else {
        return (Vec::new(), Vec::new());
    };
    let mut headings = Vec::new();
    let mut figures = Vec::new();
    for b in v["blocks"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let text = b["runs"]
            .as_array()
            .map(|runs| {
                runs.iter()
                    .filter_map(|r| r["text"].as_str())
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let is_figure = b["fields"].as_array().is_some_and(|fs| {
            fs.iter().any(|f| {
                f["instruction"]
                    .as_str()
                    .is_some_and(|i| i.contains(" SEQ "))
            })
        });
        let is_heading = b["properties"]["outline_level"].as_u64().is_some();
        if is_figure {
            figures.push((text.clone(), text));
        } else if is_heading {
            headings.push((text.clone(), text));
        }
    }
    (headings, figures)
}

/// `crossrefDialog`: open the dialog on the document's targets (the census's tabs are
/// EMPTY — one panel), prefilled to a Bookmark target, linked (the engine's own default),
/// with the switches the field syntax cannot carry per type disabled.
fn open_crossref_dialog(ui: &Ui) -> Result<String, String> {
    if X_LINK.with(Cell::get).is_none() {
        return Err("the cross-reference dialog is not mounted".into());
    }
    let bookmarks = crossref_bookmarks(ui);
    let (headings, figures) = crossref_headings_figures(ui);
    sig_list(&X_BOOKMARKS).set(bookmarks.clone());
    sig_list(&X_HEADINGS).set(headings);
    sig_list(&X_FIGURES).set(figures);
    sig_str(&X_TYPE).set("Bookmark".to_string());
    sig_list(&X_TARGETS).set(bookmarks.clone());
    sig_str(&X_TARGET).set(
        bookmarks
            .first()
            .map(|(v, _)| v.clone())
            .unwrap_or_default(),
    );
    sig_bool(&X_LINK).set(true);
    sig_bool(&X_ABOVE).set(false);
    sig_bool(&X_SEP).set(false);
    dialog::open(DialogSpec {
        id: CROSSREF_ID,
        title: "Cross-reference",
        tabs: &[],
    });
    Ok("crossrefDialog ok (dialog open)".into())
}

/// The composed cross-reference JSON — the engine's structured `insert-cross-reference`.
fn compose_crossref_spec() -> String {
    crossref_spec_json(
        &sig_str(&X_TARGET).get(),
        reference_to_of(sig_str(&X_TYPE).get().as_str()),
        sig_bool(&X_LINK).get(),
        sig_bool(&X_ABOVE).get(),
        sig_bool(&X_SEP).get(),
    )
}

/// The engine's `insert-cross-reference` structured value for these dialog fields — split
/// from the signals so host tests (no shell) can pin what OK sends.
fn crossref_spec_json(
    target: &str,
    reference_to: &str,
    as_link: bool,
    include_above_below: bool,
    separate_numbers: bool,
) -> String {
    serde_json::json!({
        "target": target,
        "referenceTo": reference_to,
        "asLink": as_link,
        "includeAboveBelow": include_above_below,
        "separateNumbers": separate_numbers,
    })
    .to_string()
}

/// The dialog's OK: insert the composed reference at the caret, refresh, close. Errors
/// surface verbatim and the dialog STAYS open (the caption dialog's rule).
fn on_crossref_ok(ui: &Ui) {
    let applied = (|| -> Result<String, String> {
        let spec = compose_crossref_spec();
        let target = sig_str(&X_TARGET).get();
        let layout = ui.doc().structure_value("insert-cross-reference", &spec)?;
        ui.refresh(&layout);
        Ok(format!(
            "crossrefDialog ok (inserted the reference to `{target}`)"
        ))
    })();
    match applied {
        Ok(status) => {
            ui.status.set(status);
            dialog::close();
        }
        Err(e) => ui.status.set(format!("crossrefDialog failed — {e}")),
    }
}

/// A checkbox with its label, DISABLED while `disabled` says so (the switches the field
/// syntax cannot carry per reference type: STYLEREF has no ` \p `, "Separate numbers"
/// means something only for the paragraph-number forms).
fn crossref_check(
    id: &'static str,
    label: &'static str,
    sig: RwSignal<bool>,
    disabled: impl Fn() -> bool + Send + Sync + Copy + 'static,
) -> impl IntoView {
    let on_change = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        sig.set(checked);
    };
    view! {
        <div class="dlg-check">
            <input type="checkbox" id=id prop:checked=move || sig.get()
                prop:disabled=disabled on:change=on_change />
            <label for=id>{label}</label>
        </div>
    }
}

/// The registered cross-reference form — the census's 5 fields, ids = the contract's `wo`
/// selectors; every input has a real `<label for>`. The target chooser's options are the
/// document's own (bookmarks, headings or SEQ captions per reference type), so an OK can
/// only name a target the document carries — anything else is the engine's honest refusal.
fn crossref_body(_ui: Ui) -> AnyView {
    let kind = sig_str(&X_TYPE);
    let target = sig_str(&X_TARGET);
    let targets = sig_list(&X_TARGETS);
    let on_kind = move |e: web_sys::Event| {
        let k = event_target_value(&e);
        let list = match k.as_str() {
            "Heading" => sig_list(&X_HEADINGS).get_untracked(),
            "Figure" => sig_list(&X_FIGURES).get_untracked(),
            _ => sig_list(&X_BOOKMARKS).get_untracked(),
        };
        kind.set(k);
        sig_str(&X_TARGET).set(list.first().map(|(v, _)| v.clone()).unwrap_or_default());
        targets.set(list);
    };
    let on_target = move |e: web_sys::Event| target.set(event_target_value(&e));
    let heading_kind = move || kind.get() == "Heading";
    let number_kind = move || kind.get() == "Numbered item";
    view! {
        <div class="dlg-row">
            <label for="crossref-type">"Reference type"</label>
            <select id="crossref-type" prop:value=move || kind.get() on:input=on_kind>
                {[
                    ("Bookmark", "Bookmark"),
                    ("Numbered item", "Numbered item"),
                    ("Heading", "Heading"),
                    ("Figure", "Figure"),
                ]
                    .into_iter()
                    .map(|(v, text)| view! { <option value=v>{text}</option> })
                    .collect_view()}
            </select>
        </div>
        <div class="dlg-row">
            <label for="crossref-target">"Insert reference to"</label>
            <select id="crossref-target" prop:value=move || target.get() on:input=on_target>
                {move || {
                    let list = targets.get();
                    if list.is_empty() {
                        view! {
                            <option value="" disabled>"(none in the document)"</option>
                        }
                            .into_any()
                    } else {
                        list.into_iter()
                            .map(|(v, text)| view! { <option value=v>{text}</option> })
                            .collect_view()
                            .into_any()
                    }
                }}
            </select>
        </div>
        {crossref_check("crossref-link", "Insert as link", sig_bool(&X_LINK), || false)}
        {crossref_check(
            "crossref-above-below",
            "Include above/below",
            sig_bool(&X_ABOVE),
            heading_kind,
        )}
        {crossref_check(
            "crossref-separate",
            "Separate numbers with",
            sig_bool(&X_SEP),
            move || !number_kind(),
        )}
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The caption dialog is honest about its mounting (host tests have no shell) and the
    /// composed JSON it sends is the engine's structured caption value: OK with the
    /// defaults lands "Figure 1: text" exactly like the plain panel's string; the chapter
    /// fields ride the JSON keys the engine unit-tests pin.
    #[test]
    fn the_caption_dialog_composes_the_engine_spec() {
        let ui = ui();
        // Not mounted: one honest err (the Panel registers the form in the shell).
        let cmd = |command: &'static str| Cmd {
            id: "x",
            command,
            value: None,
        };
        assert_eq!(
            exec(&cmd("captionDialog"), &ui),
            Some(Err("the caption dialog is not mounted".into()))
        );

        // The defaults compose a caption the engine spells like the panel's plain string.
        let spec =
            caption_spec_json("Figure", "Results", "ARABIC", false, false, "Heading1", ": ");
        ui.doc()
            .structure_value("insert-caption", &spec)
            .expect("caption");
        let model = ui.doc().model().expect("model");
        assert!(model.contains(" SEQ Figure "), "{model}");
        assert!(model.contains(" ARABIC "), "{model}");
        assert!(model.contains(": Results"), "{model}");

        // The dialog's other fields travel in the same keys the engine unit-tests pin.
        let spec = caption_spec_json("Table", "Prices", "roman", true, false, "Heading1", ". ");
        ui.doc()
            .structure_value("insert-caption", &spec)
            .expect("caption");
        let model = ui.doc().model().expect("model");
        assert!(model.contains(" SEQ Table "), "{model}");
        assert!(model.contains(" roman "), "{model}");
        // The excluded label leaves no "Table " run; the separator rides verbatim.
        assert!(!model.contains("\"text\":\"Table \""), "{model}");
        assert!(model.contains(". Prices"), "{model}");
    }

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

    /// The cross-reference dialog is honest about its mounting (host tests have no shell),
    /// the type switch picks the engine's `referenceTo` and the composed JSON is the
    /// engine's structured value: OK with the dialog's defaults lands the plain string's
    /// ` REF <target> \h ` — and a target no document carries is refused verbatim with the
    /// dialog's honest status.
    #[test]
    fn the_crossref_dialog_composes_the_engine_spec() {
        let ui = ui();
        let cmd = |command: &'static str| Cmd {
            id: "x",
            command,
            value: None,
        };
        // Not mounted: one honest err (the Panel registers the form in the shell).
        assert_eq!(
            exec(&cmd("crossrefDialog"), &ui),
            Some(Err("the cross-reference dialog is not mounted".into()))
        );

        // The type switch picks what the engine resolves the target as.
        assert_eq!(reference_to_of("Bookmark"), "bookmark text");
        assert_eq!(reference_to_of("Figure"), "bookmark text");
        assert_eq!(reference_to_of("Numbered item"), "paragraph number");
        assert_eq!(reference_to_of("Heading"), "heading");

        // The defaults compose the reference the plain string spells: linked bookmark text.
        let spec = crossref_spec_json("bm1", "bookmark text", true, false, false);
        let j: serde_json::Value = serde_json::from_str(&spec).unwrap();
        assert_eq!(j["target"], "bm1");
        assert_eq!(j["referenceTo"], "bookmark text");
        assert_eq!(j["asLink"], true);
        assert_eq!(j["includeAboveBelow"], false);
        assert_eq!(j["separateNumbers"], false);

        // The document carries no bookmark: OK is refused verbatim, honestly, with the
        // dialog's status naming the command — the refusal the probe pins.
        let layout = ui.doc().structure_value("insert-cross-reference", &spec);
        let refused = format!("{layout:?}");
        assert!(refused.contains("no bookmark named `bm1`"), "{refused}");
        // And the op's number forms reach the engine through the same JSON keys.
        let spec = crossref_spec_json("bm1", "paragraph number", true, false, true);
        let j: serde_json::Value = serde_json::from_str(&spec).unwrap();
        assert_eq!(j["referenceTo"], "paragraph number");
        assert_eq!(j["separateNumbers"], true);
    }
}

//! Text to table (`ribbon::ops`): the Insert tab's `convertTextToTable` — OO's Insert ▸
//! Table ▾ "Convert Text to Table" (DocumentServer `view/TextToTableDialog.js`, the L0
//! ledger row `table.convert-text-to-table`).
//!
//! The dialog is the ONE shell (`ribbon::dialog`) window titled "Convert Text to Table"
//! with OO's three sections: Table Size (Columns, and Rows — computed, read-only like OO's
//! disabled spinner), Autofit Behavior (Fixed column width + its width field where "Auto"
//! is the empty value / Autofit to contents / Autofit to window) and Separate Text at
//! (Paragraphs / Tabs / Semicolons / Other + the one-character field). OK applies the
//! ENGINE's `convert-text-to-table` structure op (`Doc::structure_value`) with one JSON —
//! the same parser builds the preview ([`Doc::text_to_table_shape`]) and the table, so the
//! Rows field, the status line and the model cannot disagree.
//!
//! What the engine honours, and what it refuses: a character separator splits each
//! selected paragraph into a row with the run formatting travelling with the text;
//! Paragraphs makes one cell per paragraph and Columns distributes them row by row; a
//! fixed width writes `w:tblW`/`w:tblGrid`/`w:tcW`; "Autofit to contents" is an honest
//! `Err` (the layout sizes every column equally) that keeps the dialog open. The
//! selection's whole paragraphs convert (a bare caret = its paragraph, Word's rule — OO
//! disables its menu item without selected text; the ribbon's button has no disabled
//! state, and the dialog's note says what will convert). The op is one undo step.
//!
//! The brief's "quoting" option: OO's dialog source carries none (Table Size, Autofit
//! Behavior, Separate Text at are its three sections) and the engine's handling is not
//! observable from the web-apps source — none is invented.
use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, cm_to_twips};
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["convertTextToTable"];

/// The dialog id in the ONE shell.
const ID: &str = "text-to-table";

/// The engine op the OK dispatches.
pub const OP: &str = "convert-text-to-table";

/// OO's Columns spinner range (`minValue: 1, maxValue: 63`).
pub const MAX_COLUMNS: u32 = 63;

/// OO's fixed-width spinner range, cm (`minValue: 0.42, maxValue: 55.87`).
const WIDTH_MIN_CM: f64 = 0.42;
const WIDTH_MAX_CM: f64 = 55.87;

type SigStr = RwSignal<String>;

thread_local! {
    /// The one dialog's state, created once by [`Panel`]: the separator radio
    /// (`paragraphs` / `tabs` / `semicolons` / `other`), the custom character, the
    /// Columns field ("" = detected), the computed Rows, the autofit radio
    /// (`fixed` / `contents` / `window`), the fixed width in cm ("" = Auto) and the
    /// note under the fields (what will convert / why a value is refused).
    static SEP: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static CUSTOM: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static COLUMNS: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static ROWS: RefCell<Option<RwSignal<u32>>> = const { RefCell::new(None) };
    static AUTOFIT: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static WIDTH: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    /// X4-WIRE: OO's "Heading rows" checkbox — the FIRST row becomes `w:tblHeader`
    /// (the model's `DocxTableRow::is_header`, repeat-on-every-page furniture).
    static HEADING: RefCell<Option<RwSignal<bool>>> = const { RefCell::new(None) };
    static NOTE: RefCell<Option<SigStr>> = const { RefCell::new(None) };
}

fn sig(cell: &'static std::thread::LocalKey<RefCell<Option<SigStr>>>) -> SigStr {
    cell.with(|c| c.borrow().expect("text-to-table signals created by Panel"))
}

/// The computed Rows signal (the one non-string field).
fn rows_sig() -> RwSignal<u32> {
    ROWS.with(|c| c.borrow().expect("text-to-table signals created by Panel"))
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(open_dialog(ui))
}

/// The ribbon button: prefill from the current selection and open the dialog.
fn open_dialog(ui: &Ui) -> Result<String, String> {
    prefill(ui).map_err(|e| format!("the selection cannot be converted: {e}"))?;
    show_shell();
    Ok("convertTextToTable ok (dialog open)".into())
}

/// The open's DOM half: the ONE shell, titled like OO's dialog. (Host twin below — the
/// shell's listeners are web_sys; host tests exercise the prefill and the engine.)
#[cfg(target_arch = "wasm32")]
fn show_shell() {
    dialog::open(dialog::DialogSpec {
        id: ID,
        title: "Convert Text to Table",
        tabs: &[],
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn show_shell() {}

/// The open's read half (host tests exercise exactly this): the separator the selection
/// suggests (a tab beats a semicolon beats paragraphs — the React-era dialog's
/// "automatic" rule), the detected column count and the computed row count, from the
/// engine's own preview. The note names what will convert.
fn prefill(ui: &Ui) -> Result<(), String> {
    if SEP.with(|c| c.borrow().is_none()) {
        return Err("the text-to-table panel is not mounted".into());
    }
    let selected = ui.doc().selected_text();
    sig(&SEP).set(detect_separator(&selected).to_string());
    sig(&CUSTOM).set("-".to_string());
    sig(&COLUMNS).set(String::new());
    sig(&AUTOFIT).set("fixed".to_string());
    sig(&WIDTH).set(String::new());
    let shape = refresh_shape(ui)?;
    sig(&NOTE).set(format!(
        "{} paragraph(s) will convert{}",
        shape.paragraphs,
        if selected.is_empty() {
            " — nothing is selected, so the caret's paragraph"
        } else {
            ""
        }
    ));
    Ok(())
}

/// The separator the selection suggests: tabs, else semicolons, else paragraphs.
fn detect_separator(selected: &str) -> &'static str {
    if selected.contains('\t') {
        "tabs"
    } else if selected.contains(';') {
        "semicolons"
    } else {
        "paragraphs"
    }
}

/// The table shape the engine would build (`{rows, cols, paragraphs}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub rows: u32,
    pub cols: u32,
    pub paragraphs: u32,
}

fn shape(ui: &Ui, json: &str) -> Result<Shape, String> {
    let v: serde_json::Value = serde_json::from_str(&ui.doc().text_to_table_shape(json)?)
        .map_err(|e| format!("bad shape JSON: {e}"))?;
    Ok(Shape {
        rows: v["rows"].as_u64().unwrap_or(0) as u32,
        cols: v["cols"].as_u64().unwrap_or(0) as u32,
        paragraphs: v["paragraphs"].as_u64().unwrap_or(0) as u32,
    })
}

/// Compose the engine's JSON from the fields. The Columns field may be empty (= the
/// detected count); the custom character is required for `other`; a width applies to the
/// `fixed` autofit only (an empty field is OO's "Auto"). `autofit: contents` composes
/// fine — the ENGINE refuses it on OK, with its own reason.
pub fn compose(
    sep: &str,
    custom: &str,
    columns: &str,
    autofit: &str,
    width_cm: &str,
    heading: bool,
) -> Result<String, String> {
    let mut json = serde_json::json!({ "separator": sep, "autofit": autofit });
    if heading {
        json["heading_rows"] = serde_json::json!(true);
    }
    if sep == "other" {
        let c = custom.trim();
        if c.is_empty() {
            return Err("type a character for the custom separator".to_string());
        }
        json["custom"] = serde_json::json!(c.chars().next().expect("non-empty"));
    }
    let cols = columns.trim();
    if !cols.is_empty() {
        let n: u32 = cols
            .parse()
            .map_err(|_| format!("\"{cols}\" is not a column count"))?;
        if n < 1 || n > MAX_COLUMNS {
            return Err(format!("the column count must be between 1 and {MAX_COLUMNS}"));
        }
        json["columns"] = serde_json::json!(n);
    }
    if autofit == "fixed" {
        let w = width_cm.trim();
        if !w.is_empty() {
            let cm: f64 = w
                .parse()
                .map_err(|_| format!("\"{w}\" is not a column width"))?;
            if !(WIDTH_MIN_CM..=WIDTH_MAX_CM).contains(&cm) {
                return Err(format!(
                    "the column width must be between {WIDTH_MIN_CM} and {WIDTH_MAX_CM} cm"
                ));
            }
            json["width_twips"] = serde_json::json!(cm_to_twips(cm));
        }
    }
    Ok(json.to_string())
}

/// The fields as the dialog holds them → the engine JSON (the browser's event handlers
/// and the OK share this one read).
fn compose_now() -> Result<String, String> {
    compose(
        &sig(&SEP).get_untracked(),
        &sig(&CUSTOM).get_untracked(),
        &sig(&COLUMNS).get_untracked(),
        &sig(&AUTOFIT).get_untracked(),
        &sig(&WIDTH).get_untracked(),
        HEADING.with(|c| c.borrow().map(|s| s.get_untracked()).unwrap_or(false)),
    )
}

/// Re-read the engine's preview for the current fields: an empty Columns field takes the
/// detected count (OO's spinners follow the separator), Rows always follows. A refused
/// value lands in the note and leaves the numbers alone.
fn refresh_shape(ui: &Ui) -> Result<Shape, String> {
    let json = compose_now()?;
    let detected = shape(ui, &json)?;
    if sig(&COLUMNS).get_untracked().trim().is_empty() {
        sig(&COLUMNS).set(detected.cols.to_string());
    }
    rows_sig().set(detected.rows);
    sig(&NOTE).set(format!(
        "{} paragraph(s) will convert",
        detected.paragraphs
    ));
    Ok(detected)
}

/// A field changed: recompute, or say why not (the note; the OK refuses the same way).
fn field_changed(ui: &Ui) {
    if let Err(e) = refresh_shape(ui) {
        sig(&NOTE).set(e);
    }
}

/// The dialog's OK: compose, let the engine build the table, land the layout, close.
/// Every refusal — a bad value, the viewing mode, a selection that spans a table,
/// autofit-to-contents — is the honest `convertTextToTable failed — <reason>` and the
/// dialog stays open.
fn on_ok(ui: &Ui) {
    let applied = (|| -> Result<(String, Shape), String> {
        let json = compose_now()?;
        if !crate::is_edit_mode() {
            return Err("the document is in Viewing mode".to_string());
        }
        let shape = shape(ui, &json)?;
        let layout = ui.doc().structure_value(OP, &json)?;
        Ok((layout, shape))
    })();
    match applied {
        Ok((layout, s)) => {
            let sep = sig(&SEP).get_untracked();
            finish_apply(
                ui,
                &layout,
                format!(
                    "convertTextToTable ok ({}×{} table from {} paragraph(s), {})",
                    s.rows, s.cols, s.paragraphs, sep
                ),
            );
        }
        Err(e) => {
            sig(&NOTE).set(e.clone());
            ui.status.set(format!("convertTextToTable failed — {e}"));
        }
    }
}

/// The post-apply (browser): land the layout and close. (Host twin below — the engine
/// half is identical.)
#[cfg(target_arch = "wasm32")]
fn finish_apply(ui: &Ui, layout: &str, status: String) {
    ui.refresh(layout);
    ui.status.set(status);
    dialog::close();
}

#[cfg(not(target_arch = "wasm32"))]
fn finish_apply(ui: &Ui, _layout: &str, status: String) {
    ui.status.set(status);
}

// ── the form ────────────────────────────────────────────────────────────────────────────

/// One radio of a group: checked from the signal, a click sets it and re-reads the shape.
fn radio(
    id: &'static str,
    name: &'static str,
    value: &'static str,
    label: &'static str,
    current: SigStr,
    ui: Ui,
) -> impl IntoView {
    view! {
        <label class="dlg-check" for=id>
            <input type="radio" id=id name=name
                prop:checked=move || current.get() == value
                on:change=move |_| {
                    current.set(value.to_string());
                    field_changed(&ui);
                }
            />
            {label}
        </label>
    }
}

fn text_to_table_body(ui: Ui) -> AnyView {
    let sep = sig(&SEP);
    let custom = sig(&CUSTOM);
    let columns = sig(&COLUMNS);
    let rows = rows_sig();
    let autofit = sig(&AUTOFIT);
    let width = sig(&WIDTH);
    let heading = HEADING
        .with(|c| c.borrow().clone())
        .expect("text-to-table signals created by Panel");
    let note = sig(&NOTE);
    let ui_c = ui;
    let ui_a = ui;
    view! {
        <style>{CSS}</style>
        <div class="ttt-head">"Table Size"</div>
        <div class="dlg-row">
            <label for="text-to-table-columns">"Columns"</label>
            <input type="number" id="text-to-table-columns" min="1" max=MAX_COLUMNS.to_string() step="1"
                prop:value=move || columns.get()
                on:input=move |e: Event| {
                    columns.set(event_target_value(&e));
                    field_changed(&ui_c);
                }
            />
            <label for="text-to-table-rows">"Rows"</label>
            <input type="number" id="text-to-table-rows" disabled=true
                title="Follows the separator and the column count (OO's spinner is disabled too)"
                prop:value=move || rows.get().to_string()
            />
        </div>
        <div class="ttt-head">"Autofit Behavior"</div>
        <div class="ttt-group">
            <div class="dlg-row">
                {radio("text-to-table-fixed", "ttt-autofit", "fixed", "Fixed column width", autofit, ui)}
                <input type="number" id="text-to-table-width" step="0.1" min=WIDTH_MIN_CM.to_string()
                    max=WIDTH_MAX_CM.to_string() placeholder="Auto"
                    title="Column width in cm — empty is Auto (the table fills the text width)"
                    prop:value=move || width.get()
                    prop:disabled=move || autofit.get() != "fixed"
                    on:input=move |e: Event| {
                        width.set(event_target_value(&e));
                        field_changed(&ui_a);
                    }
                />
            </div>
            {radio("text-to-table-contents", "ttt-autofit", "contents", "Autofit to contents", autofit, ui)}
            {radio("text-to-table-window", "ttt-autofit", "window", "Autofit to window", autofit, ui)}
        </div>
        <div class="ttt-head">"Separate Text at"</div>
        <div class="ttt-group">
            {radio("text-to-table-para", "ttt-sep", "paragraphs", "Paragraphs", sep, ui)}
            {radio("text-to-table-tabs", "ttt-sep", "tabs", "Tabs", sep, ui)}
            {radio("text-to-table-semi", "ttt-sep", "semicolons", "Semicolons", sep, ui)}
            <div class="dlg-row">
                {radio("text-to-table-other", "ttt-sep", "other", "Other", sep, ui)}
                <input type="text" id="text-to-table-custom" maxlength="1"
                    title="The one character that separates cells"
                    prop:value=move || custom.get()
                    prop:disabled=move || sep.get() != "other"
                    on:input=move |e: Event| {
                        custom.set(event_target_value(&e).chars().take(1).collect());
                        field_changed(&ui_c);
                    }
                />
            </div>
        </div>
        <div class="dlg-row">
            <input type="checkbox" id="text-to-table-heading"
                title="Mark the FIRST row as a heading row (w:tblHeader — repeats on every page)"
                    prop:checked=move || heading.get()
                on:change=move |e: Event| {
                    let checked = e.target()
                        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                        .map(|i| i.checked())
                        .unwrap_or(false);
                    heading.set(checked);
                }
            />
            <label for="text-to-table-heading">"Heading rows"</label>
        </div>
        <div class="dlg-row">
            <span class="dlg-count" id="text-to-table-note">{move || note.get()}</span>
        </div>
    }
    .into_any()
}

/// The panel: create the dialog's signals once and register the body + OK hook with the
/// shell (the columns dialog's pattern). No DOM but the dialog.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    SEP.with(|c| *c.borrow_mut() = Some(RwSignal::new("paragraphs".to_string())));
    CUSTOM.with(|c| *c.borrow_mut() = Some(RwSignal::new("-".to_string())));
    COLUMNS.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
    ROWS.with(|c| *c.borrow_mut() = Some(RwSignal::new(0)));
    AUTOFIT.with(|c| *c.borrow_mut() = Some(RwSignal::new("fixed".to_string())));
    WIDTH.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
    HEADING.with(|c| *c.borrow_mut() = Some(RwSignal::new(false)));
    NOTE.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
    dialog::register_body(ID, text_to_table_body);
    dialog::register_on_ok(ID, on_ok);
    let _ = ui;
}

/// The dialog's own bits — the shell's ops-dialog.css carries the window, rows and
/// footer; the sections stack like OO's two tables, the fields stay narrow.
const CSS: &str = "#dialog-text-to-table .ttt-head { font-weight: 600; margin-top: 4px; }\
#dialog-text-to-table .ttt-group { display: flex; flex-direction: column; gap: 4px; padding-left: 12px; }\
#dialog-text-to-table .ttt-group .dlg-row { gap: 8px; }\
#dialog-text-to-table .dlg-check input[type=radio] { margin: 0; }\
#dialog-text-to-table input[type=number] { width: 72px; height: 26px; box-sizing: border-box; padding: 0 6px;\
  border: 1px solid #b5b5b5; border-radius: 2px; font: inherit; }\
#dialog-text-to-table input#text-to-table-custom { width: 30px; }\
#dialog-text-to-table input:disabled { opacity: 0.55; }";

// ── tests ────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::control::Pressed;
    use crate::ribbon::engine::Doc;

    fn cmd(id: &'static str, command: &'static str) -> Cmd {
        Cmd {
            id,
            command,
            value: None,
        }
    }

    fn ui() -> Ui {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        let handle = d.handle();
        std::mem::forget(d); // the doc must outlive the test scope
        Ui {
            doc: handle,
            view: crate::editor::PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }

    fn mount() {
        SEP.with(|c| *c.borrow_mut() = Some(RwSignal::new("paragraphs".to_string())));
        CUSTOM.with(|c| *c.borrow_mut() = Some(RwSignal::new("-".to_string())));
        COLUMNS.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
        ROWS.with(|c| *c.borrow_mut() = Some(RwSignal::new(0)));
        AUTOFIT.with(|c| *c.borrow_mut() = Some(RwSignal::new("fixed".to_string())));
        WIDTH.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
        HEADING.with(|c| *c.borrow_mut() = Some(RwSignal::new(false)));
        NOTE.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
    }

    /// Type two paragraphs and leave the caret at the end of the second.
    fn seed(ui: &Ui) {
        let d = ui.doc();
        d.insert_text("alpha,beta").expect("type");
        d.key("Enter", false, false).expect("enter");
        d.insert_text("gamma;delta").expect("type");
    }

    /// The body block shape of the model as a compact string: `P` per paragraph, `T[r×c]`
    /// per table, then the cell texts.
    fn blocks_of(ui: &Ui) -> String {
        let m: serde_json::Value = serde_json::from_str(&ui.doc().model().expect("model")).unwrap();
        let mut out = Vec::new();
        for b in m["blocks"].as_array().expect("blocks") {
            if let Some(rows) = b["rows"].as_array() {
                let mut cells = Vec::new();
                for row in rows {
                    for cell in row["cells"].as_array().expect("cells") {
                        let text: String = cell["paragraphs"]
                            .as_array()
                            .expect("paras")
                            .iter()
                            .map(|p| {
                                p["runs"].as_array().map(|rs| {
                                    rs.iter().map(|r| r["text"].as_str().unwrap_or("")).collect::<String>()
                                }).unwrap_or_default()
                            })
                            .collect();
                        cells.push(text);
                    }
                }
                out.push(format!("T[{}×{}]{{{}}}", rows.len(), rows[0]["cells"].as_array().unwrap().len(), cells.join("|")));
            } else {
                let text: String = b["runs"].as_array().map(|rs| {
                    rs.iter().map(|r| r["text"].as_str().unwrap_or("")).collect::<String>()
                }).unwrap_or_default();
                out.push(format!("P({text:?})"));
            }
        }
        out.join(" ")
    }

    /// Ownership: the Insert tab's button command is ours and maps to nothing else.
    #[test]
    fn ownership_is_the_one_dialog_command() {
        assert_eq!(OWNED, &["convertTextToTable"]);
        assert_eq!(OP, "convert-text-to-table");
        assert!(crate::ribbon::commands::command_to_format("convertTextToTable", None).is_none());
        assert!(crate::ribbon::commands::structure_op_for_command("convertTextToTable").is_none());
        assert!(exec(&cmd("x", "insertTable"), &ui()).is_none(), "the picker is structure.rs's");
        assert!(exec(&cmd("x", "bold"), &ui()).is_none());
    }

    /// The button without a mounted panel says so — never a fake ok.
    #[test]
    fn exec_refuses_without_the_panel() {
        SEP.with(|c| *c.borrow_mut() = None);
        assert_eq!(
            exec(&cmd("convert-text-to-table", "convertTextToTable"), &ui()),
            Some(Err("the selection cannot be converted: the text-to-table panel is not mounted".into()))
        );
    }

    /// The field reader: what composes, what refuses (OO's empty custom separator, the
    /// spinner ranges), and the unit of the width (cm → twips).
    #[test]
    fn compose_validates_the_fields() {
        let json = compose("tabs", "", "3", "fixed", "", false).expect("json");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v, serde_json::json!({"separator":"tabs","autofit":"fixed","columns":3}));
        // X4-WIRE: the Heading-rows checkbox rides the JSON (`heading_rows`) — the FIRST
        // row becomes `w:tblHeader`; off, the key is absent (the old JSON shape).
        let json = compose("paragraphs", "", "", "fixed", "", true).expect("json");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["heading_rows"], true);
        let json = compose("paragraphs", "", "", "fixed", "", false).expect("json");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(v.get("heading_rows").is_none(), "off = the old shape");
        let json = compose("other", " | ", "", "fixed", "2.5", false).expect("json");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["custom"], "|", "the first character, trimmed");
        assert_eq!(v["width_twips"], 1418, "2.5 cm = 1417.5 → 1418 twips");
        assert!(v.get("columns").is_none(), "an empty Columns field = the detected count");
        assert_eq!(
            compose("other", "", "2", "fixed", "", false).unwrap_err(),
            "type a character for the custom separator"
        );
        assert_eq!(
            compose("tabs", "", "64", "fixed", "", false).unwrap_err(),
            "the column count must be between 1 and 63"
        );
        assert_eq!(compose("tabs", "", "x", "fixed", "", false).unwrap_err(), "\"x\" is not a column count");
        assert_eq!(
            compose("tabs", "", "2", "fixed", "0.1", false).unwrap_err(),
            "the column width must be between 0.42 and 55.87 cm"
        );
        assert!(compose("tabs", "", "2", "contents", "", false).is_ok(), "the engine refuses contents");
        let v: serde_json::Value =
            serde_json::from_str(&compose("tabs", "", "2", "window", "3", false).unwrap()).unwrap();
        assert!(v.get("width_twips").is_none(), "a width applies to fixed only");
    }

    /// The separator the selection suggests — tabs beat semicolons beat paragraphs.
    #[test]
    fn detect_prefers_tabs_then_semicolons() {
        assert_eq!(detect_separator("a\tb\nc\td"), "tabs");
        assert_eq!(detect_separator("a;b;c"), "semicolons");
        assert_eq!(detect_separator("a,b,c"), "paragraphs");
        assert_eq!(detect_separator(""), "paragraphs");
    }

    /// The real thing, through the engine: a selected semicolon paragraph becomes a 1×2
    /// table with the text intact, the status names the shape, the caret sits in the
    /// first cell, and ONE undo gives the paragraph back.
    #[test]
    fn ok_converts_the_selected_paragraph_into_a_table_and_undo_restores_it() {
        let ui = ui();
        mount();
        let d = ui.doc();
        d.insert_text("gamma;delta").expect("type");
        let before = blocks_of(&ui);
        assert_eq!(before, "P(\"gamma;delta\")", "the blank doc's one paragraph holds the text");
        d.select_range(0, 0, 11).expect("select");
        assert_eq!(d.selected_text(), "gamma;delta");
        let opened = exec(&cmd("convert-text-to-table", "convertTextToTable"), &ui)
            .expect("owned")
            .expect("opens");
        assert_eq!(opened, "convertTextToTable ok (dialog open)");
        assert_eq!(sig(&SEP).get_untracked(), "semicolons", "the selection suggests the separator");
        assert_eq!(sig(&COLUMNS).get_untracked(), "2");
        assert_eq!(rows_sig().get_untracked(), 1);
        assert!(sig(&NOTE).get_untracked().starts_with("1 paragraph(s) will convert"));

        on_ok(&ui);
        assert_eq!(
            ui.status.get_untracked(),
            "convertTextToTable ok (1×2 table from 1 paragraph(s), semicolons)"
        );
        assert_eq!(
            blocks_of(&ui),
            "T[1×2]{gamma|delta} P(\"\")",
            "the table replaces the paragraph; one ending the body gets its trailing paragraph"
        );
        // the caret is in the first cell and the selection is gone
        assert_eq!(d.selected_text(), "");
        let pos: serde_json::Value = serde_json::from_str(
            &wo_renderer_wasm::get_cursor_position(d.handle()),
        )
        .unwrap();
        assert_eq!(pos["para"], 0, "flat paragraph 0 = the first cell");
        assert_eq!(pos["charIdx"], 0);
        // one undo step: the paragraph is back, the table gone
        let layout = d.key("z", true, false).expect("undo");
        assert!(!layout.is_empty());
        assert_eq!(before, blocks_of(&ui));
    }

    /// A bare caret converts its paragraph (Word's rule) with the Paragraphs separator;
    /// the button's note says so.
    #[test]
    fn a_bare_caret_converts_its_paragraph() {
        let ui = ui();
        mount();
        seed(&ui);
        exec(&cmd("convert-text-to-table", "convertTextToTable"), &ui)
            .expect("owned")
            .expect("opens");
        assert_eq!(sig(&SEP).get_untracked(), "paragraphs");
        assert_eq!(sig(&COLUMNS).get_untracked(), "1");
        assert_eq!(rows_sig().get_untracked(), 1);
        assert!(sig(&NOTE).get_untracked().contains("nothing is selected"));
        on_ok(&ui);
        assert_eq!(
            ui.status.get_untracked(),
            "convertTextToTable ok (1×1 table from 1 paragraph(s), paragraphs)"
        );
        assert_eq!(blocks_of(&ui), "P(\"alpha,beta\") T[1×1]{gamma;delta} P(\"\")", "a table ending the body gets its trailing paragraph");
    }

    /// A tab-separated paragraph splits into columns with the formatting per run; the
    /// custom separator drives the split when the user picks Other.
    #[test]
    fn tab_and_custom_separators_split_the_row() {
        let ui = ui();
        mount();
        let d = ui.doc();
        d.insert_text("a\tb\tc").expect("type");
        d.select_range(0, 0, 5).expect("select");
        exec(&cmd("convert-text-to-table", "convertTextToTable"), &ui)
            .expect("owned")
            .expect("opens");
        assert_eq!(sig(&SEP).get_untracked(), "tabs");
        assert_eq!(rows_sig().get_untracked(), 1);
        assert_eq!(sig(&COLUMNS).get_untracked(), "3");
        // the user picks Other ':' and two columns: the third cell folds into the second
        sig(&SEP).set("other".into());
        sig(&CUSTOM).set(":".into());
        sig(&COLUMNS).set("2".into());
        let s = refresh_shape(&ui).expect("shape");
        assert_eq!(s, Shape { rows: 1, cols: 2, paragraphs: 1 });
        sig(&SEP).set("tabs".into());
        sig(&COLUMNS).set("2".into());
        on_ok(&ui);
        assert_eq!(
            blocks_of(&ui),
            "T[1×2]{a|b\tc} P(\"\")",
            "a 2-column table: the tail folds into the last cell, separator intact"
        );
    }

    /// What the engine cannot do is the engine's own refusal, verbatim, and the dialog
    /// keeps its state: autofit to contents, a value the engine rejects, the viewing
    /// mode. Nothing mutates.
    #[test]
    fn ok_surfaces_the_engine_refusals_and_leaves_the_document_alone() {
        let ui = ui();
        mount();
        seed(&ui);
        ui.doc().select_range(1, 0, 4).expect("select");
        let before = blocks_of(&ui);
        exec(&cmd("convert-text-to-table", "convertTextToTable"), &ui)
            .expect("owned")
            .expect("opens");
        sig(&SEP).set("other".into());
        sig(&CUSTOM).set(String::new());
        on_ok(&ui);
        assert_eq!(
            ui.status.get_untracked(),
            "convertTextToTable failed — type a character for the custom separator"
        );
        assert_eq!(sig(&NOTE).get_untracked(), "type a character for the custom separator");
        sig(&SEP).set("paragraphs".into());
        sig(&AUTOFIT).set("contents".into());
        on_ok(&ui);
        assert_eq!(
            ui.status.get_untracked(),
            "convertTextToTable failed — the engine's table layout sizes every column equally — autofit to contents is not available"
        );
        sig(&AUTOFIT).set("fixed".into());
        assert_eq!(before, blocks_of(&ui), "no refusal touched the document");
    }

    /// A fixed column width lands in the model as `w:tblW` + `w:tblGrid` + `w:tcW`.
    #[test]
    fn a_fixed_width_is_written_into_the_table() {
        let ui = ui();
        mount();
        let d = ui.doc();
        d.insert_text("a\tb").expect("type");
        d.select_range(0, 0, 3).expect("select");
        exec(&cmd("convert-text-to-table", "convertTextToTable"), &ui)
            .expect("owned")
            .expect("opens");
        sig(&WIDTH).set("3".into());
        on_ok(&ui);
        assert!(ui.status.get_untracked().starts_with("convertTextToTable ok (1×2"));
        let m: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
        let t = &m["blocks"][0];
        assert_eq!(t["properties"]["width"], 3402, "2 × 3 cm in twips");
        assert_eq!(
            t["raw_tbl_grid"],
            "<w:tblGrid><w:gridCol w:w=\"1701\"/><w:gridCol w:w=\"1701\"/></w:tblGrid>"
        );
        assert_eq!(t["rows"][0]["cells"][0]["width"], 1701);
        assert_eq!(t["rows"][0]["cells"][1]["width"], 1701);
    }

    /// The op is the engine's, reached under the family's name: the dialog's own refusals
    /// (a column count over OO's maximum, an unknown separator) are the engine's too.
    #[test]
    fn the_engine_op_is_reachable_by_name() {
        let ui = ui();
        let d = ui.doc();
        let err = d
            .structure_value(OP, r#"{"separator":"tabs","columns":64}"#)
            .expect_err("over OO's spinner maximum");
        assert!(err.contains("maximum of 63"), "{err}");
        let err = d.text_to_table_shape(r#"{"separator":"pipes"}"#).expect_err("unknown separator");
        assert!(err.contains("unknown separator"), "{err}");
        // a well-formed value on a blank document converts its one (empty) paragraph
        d.structure_value(OP, r#"{"separator":"paragraphs"}"#).expect("converts the caret paragraph");
        assert_eq!(blocks_of(&ui), "T[1×1]{} P(\"\")");
    }
}

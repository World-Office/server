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
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::{Cell, RefCell};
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

// ── the depth-6 dialog (DD-TOC): the Table of contents / Table of figures window ───────────
//
// OO's `TableOfContentsSettings` (gate/dialogs/oo-contract.json, 24 keys): one window whose
// top chooser picks WHICH table to build — the shell's two tabs here. OK composes ONE
// settings JSON the engine's `insert-toc` / `update-toc` ops parse (`parse_spec` in core
// …/ops/toc.rs): the two-pass page numbers (`pages`), the right-aligned tab cells
// (`rightAlign`), the ` \h ` bookmark hyperlinks (`links`), the ` \o ` range (`levels`) and
// the figures pair ` \c ` / ` \a ` (`caption` + `fullCaption`) with the figures tab's own
// page-number pair and `leader` ("dots" | "none" — the layout's leader band) and the
// "Build table of figures from" branch (`buildFrom`, the honoured Caption one). The keys
// the engine cannot honour — the style-based collection, the presentation presets, a
// label-less figures table — are NOT shown: they are declared deferred in the golden with
// their reasons. The figures tab is OO's Table-of-figures window (the `figures` golden
// measures it); the tabs compose independently, like OO's two windows.

/// The dialog's id in the shell (the contract's key).
const DIALOG_ID: &str = "toc";

thread_local! {
    /// "Show page numbers" — rows carry the two-pass page numbers.
    static SHOW_PAGES: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// "Right align page numbers" — the number is a tab-separated cell (the layout draws
    /// the dot leader).
    static RIGHT_ALIGN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// "Format … as links" — ONE flag for both tabs (the engine carries one ` \h ` switch:
    /// the entry runs become internal hyperlinks to the entries' bookmarks).
    static LINKS: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// "Outline levels" — the ` TOC \o ` range the dialog offers ("1-3" / "1-9").
    static LEVELS: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Caption" — the label whose `SEQ` captions the ` TOC \c ` table collects.
    static CAPTION: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// "Include label and number" — ` TOC \c ` (on) vs ` TOC \a ` (entries only).
    static FULL_CAPTION: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// The figures tab's own "Show page numbers" / "Right align page numbers" (OO's
    /// Table-of-figures window carries its OWN pair — one dialog here, two independent
    /// tabs, each composing its own settings JSON on OK).
    static TOF_PAGES: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static TOF_RIGHT: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// The figures tab's "Leader": the dots band between entry text and page number
    /// ("dots", the default) or none (the cell stays right-aligned, no dots).
    static TOF_LEADER: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// OO's "Build table of figures from" radio: the engine collects the captions of ONE
    /// label (the ` \c ` / ` \a ` pair), so the tab offers the honoured Caption branch
    /// only — the value OK composes (`buildFrom: "caption"`).
    static BUILD_FROM: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// Whether the document already carries a TOC field — OK then UPDATES the first one
    /// (the engine rebuilds it to the composed spec) instead of inserting a second.
    static HAS_TOC: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
}

fn sig_bool(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(Cell::get).expect("dialog signals created by Panel")
}
fn sig_str(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<String>>>>) -> RwSignal<String> {
    cell.with(Cell::get).expect("dialog signals created by Panel")
}

/// A ` TOC ` field's dialog switches out of an instruction: `(levels, caption, links)` —
/// `caption` is `Some((label, full))` (` \c ` spells the full caption, ` \a ` entries only).
fn parse_toc_instruction(instruction: &str) -> (Option<String>, Option<(String, bool)>, bool) {
    let caption = quoted_switch(instruction, 'c')
        .map(|l| (l, true))
        .or_else(|| quoted_switch(instruction, 'a').map(|l| (l, false)));
    (quoted_switch(instruction, 'o'), caption, instruction.contains(r"\h"))
}

/// The switch's quoted argument: ` \x "arg" ` → `arg` (the first occurrence).
fn quoted_switch(instruction: &str, switch: char) -> Option<String> {
    let marker = format!("\\{}", switch);
    let at = instruction.find(&marker)?;
    let rest = instruction[at + marker.len()..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// The row flags the CURRENT cached result spells: rows carry page numbers when a row ends
/// in a digit, and the number is a right-aligned tab cell when a row holds a tab.
fn row_flags(cached: &str) -> (bool, bool) {
    let pages = cached
        .lines()
        .any(|l| l.chars().last().is_some_and(|c| c.is_ascii_digit()));
    (pages, cached.contains('\t'))
}

/// Prefill from the document's FIRST TOC field (the model's truth); the dialog's defaults
/// when there is none yet (pages + right-align + links on over levels 1-3 — Word's own
/// defaults, and exactly what OK will compose).
fn prefill(ui: &Ui) {
    let model: serde_json::Value = serde_json::from_str(&ui.doc().model().unwrap_or_default())
        .unwrap_or(serde_json::Value::Null);
    let field = model["blocks"].as_array().and_then(|blocks| {
        blocks
            .iter()
            .find_map(|b| {
                b["fields"]
                    .as_array()?
                    .iter()
                    .find(|f| f["kind"] == serde_json::json!("Toc"))
                    .cloned()
            })
    });
    let (pages, right, links, levels, caption, full, has) = match &field {
        Some(f) => {
            let instruction = f["instruction"].as_str().unwrap_or_default();
            let cached = f["cached_result"].as_str().unwrap_or_default();
            let (levels, cap, links) = parse_toc_instruction(instruction);
            let (pages, right) = row_flags(cached);
            let full = cap.as_ref().map(|c| c.1).unwrap_or(true);
            let label = cap.map(|c| c.0).unwrap_or_else(|| "Figure".into());
            // The select offers the two ranges the engine documents ("1-3" / "1-9"); any
            // other range keeps the default rather than a value OK would silently change.
            let levels = levels
                .filter(|l| l == "1-3" || l == "1-9")
                .unwrap_or_else(|| "1-3".into());
            (pages, right, links, levels, label, full, true)
        }
        None => (true, true, true, "1-3".to_string(), "Figure".to_string(), true, false),
    };
    sig_bool(&SHOW_PAGES).set(pages);
    sig_bool(&RIGHT_ALIGN).set(right);
    sig_bool(&LINKS).set(links);
    sig_str(&LEVELS).set(levels);
    sig_str(&CAPTION).set(caption);
    sig_bool(&FULL_CAPTION).set(full);
    sig_bool(&HAS_TOC).set(has);
    prefill_figures(&field);
}

/// The figures tab's prefill: from the document's own figures table (a ` \c ` / ` \a `
/// instruction — the row flags and the leader the cached result and instruction spell)
/// when there is one, else the defaults OO's Table-of-figures window boots with (page
/// numbers + right align + dots on, the Caption branch). The plain TOC's field leaves
/// these alone — OO's windows are independent.
fn prefill_figures(field: &Option<serde_json::Value>) {
    let instruction = field
        .as_ref()
        .and_then(|f| f["instruction"].as_str())
        .unwrap_or_default();
    let cached = field
        .as_ref()
        .and_then(|f| f["cached_result"].as_str())
        .unwrap_or_default();
    let figures = matches!(
        parse_toc_instruction(instruction).1,
        Some((_, _))
    );
    let (pages, right) = if figures {
        row_flags(cached)
    } else {
        (true, true)
    };
    // The leader: ` \p "none" ` (the engine's one private spelling) is dots OFF.
    let leader = if quoted_switch(instruction, 'p').as_deref() == Some("none") {
        "none"
    } else {
        "dots"
    };
    sig_bool(&TOF_PAGES).set(pages);
    sig_bool(&TOF_RIGHT).set(right);
    sig_str(&TOF_LEADER).set(leader.to_string());
    sig_str(&BUILD_FROM).set("caption".to_string());
}

/// `tocDialog`: open the dialog (tabs: Table of contents / Table of figures), prefilled
/// from the document's own TOC.
fn open_dialog(ui: &Ui) -> Result<String, String> {
    if SHOW_PAGES.with(Cell::get).is_none() {
        return Err("the toc dialog is not mounted".into());
    }
    prefill(ui);
    dialog::open(DialogSpec {
        id: DIALOG_ID,
        title: "Table of contents",
        tabs: &["Table of contents", "Table of figures"],
    });
    Ok("tocDialog ok (dialog open)".into())
}

/// The composed settings JSON — the engine's `insert-toc` / `update-toc` contract. Tab 0
/// composes the plain TOC's switches, tab 1 the figures table's ` \c ` / ` \a ` pair.
fn compose_spec() -> String {
    let active = dialog::active_tab(DIALOG_ID).unwrap_or(0);
    if active == 1 {
        serde_json::json!({
            "caption": sig_str(&CAPTION).get(),
            "fullCaption": sig_bool(&FULL_CAPTION).get(),
            "links": sig_bool(&LINKS).get(),
            "pages": sig_bool(&TOF_PAGES).get(),
            "rightAlign": sig_bool(&TOF_RIGHT).get(),
            "leader": sig_str(&TOF_LEADER).get(),
            "buildFrom": sig_str(&BUILD_FROM).get(),
        })
    } else {
        serde_json::json!({
            "levels": sig_str(&LEVELS).get(),
            "pages": sig_bool(&SHOW_PAGES).get(),
            "rightAlign": sig_bool(&RIGHT_ALIGN).get(),
            "links": sig_bool(&LINKS).get(),
        })
    }
    .to_string()
}

/// The dialog's OK: insert the table at the caret (no TOC in the document yet) or update
/// the FIRST one to the composed spec — one engine call, one refresh, close. Errors stay
/// honest: the status line names them and the dialog STAYS open.
fn on_ok(ui: &Ui) {
    let op = if sig_bool(&HAS_TOC).get() {
        "update-toc"
    } else {
        "insert-toc"
    };
    let applied = (|| -> Result<String, String> {
        let spec = compose_spec();
        let figures = dialog::active_tab(DIALOG_ID) == Some(1);
        let layout = ui.doc().structure_value(op, &spec)?;
        ui.refresh(&layout);
        Ok(match (op, figures) {
            ("update-toc", true) => "tocDialog ok (the table of figures is current)".to_string(),
            ("update-toc", false) => "tocDialog ok (the table of contents is current)".to_string(),
            (_, true) => "tocDialog ok (table of figures inserted)".to_string(),
            (_, false) => "tocDialog ok (table of contents inserted)".to_string(),
        })
    })();
    match applied {
        Ok(status) => {
            ui.status.set(status);
            dialog::close();
        }
        Err(e) => ui.status.set(format!("tocDialog failed — {e}")),
    }
}

/// A checkbox with its label (the OO ch…CheckBox rows).
fn check_field(id: &'static str, label: &'static str, sig: RwSignal<bool>) -> impl IntoView {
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
fn select_field(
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

/// A radio option with its label (`aria-label` carries the GROUP's label — OO's
/// "Build table of figures from" — while the visible `<label for>` names the option).
fn radio_field(
    id: &'static str,
    option: &'static str,
    group: &'static str,
    sig: RwSignal<String>,
    value: &'static str,
) -> impl IntoView {
    let on_change = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        if checked {
            sig.set(value.to_string());
        }
    };
    view! {
        <div class="dlg-check">
            <input
                type="radio"
                name="tof-build"
                id=id
                aria-label=group
                prop:checked=move || sig.get() == value
                on:change=on_change
            />
            <label for=id>{option}</label>
        </div>
    }
}

/// The registered dialog form — only the ACTIVE tab's fields render (a real tablist, like
/// OO). ids = the contract's `wo` selectors; every input has a real `<label for>`. The
/// keys the engine cannot honour are NOT here: they are declared deferred in the golden.
fn dialog_body(_ui: Ui) -> AnyView {
    let Some(active) = dialog::active_tab(DIALOG_ID) else {
        return ().into_any();
    };
    if active == 0 {
        view! {
            {check_field("toc-show-pages", "Show page numbers", sig_bool(&SHOW_PAGES))}
            {check_field("toc-right-align", "Right align page numbers", sig_bool(&RIGHT_ALIGN))}
            {check_field("toc-links", "Format table of contents as links", sig_bool(&LINKS))}
            {select_field(
                "toc-levels",
                "Outline levels",
                sig_str(&LEVELS),
                &[("1-3", "1-3"), ("1-9", "1-9")],
            )}
        }
        .into_any()
    } else {
        view! {
            {select_field(
                "toc-caption",
                "Caption",
                sig_str(&CAPTION),
                &[("Figure", "Figure"), ("Equation", "Equation"), ("Table", "Table")],
            )}
            {check_field("toc-full-caption", "Include label and number", sig_bool(&FULL_CAPTION))}
            {check_field("toc-links-of", "Format table of figures as links", sig_bool(&LINKS))}
            {check_field("tof-show-pages", "Show page numbers", sig_bool(&TOF_PAGES))}
            {check_field("tof-right-align", "Right align page numbers", sig_bool(&TOF_RIGHT))}
            {select_field(
                "tof-leader",
                "Leader",
                sig_str(&TOF_LEADER),
                &[("dots", "dots"), ("none", "none")],
            )}
            {radio_field(
                "tof-build-caption",
                "Caption label",
                "Build table of figures from",
                sig_str(&BUILD_FROM),
                "caption",
            )}
        }
        .into_any()
    }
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
    // The dialog's signals are created once (the `PanelState` pattern every ops module
    // uses) and the form + OK hook registered with the shell (DialogHost is mounted once
    // in ops::Panels).
    SHOW_PAGES.set(Some(RwSignal::new(true)));
    RIGHT_ALIGN.set(Some(RwSignal::new(true)));
    LINKS.set(Some(RwSignal::new(true)));
    LEVELS.set(Some(RwSignal::new("1-3".to_string())));
    CAPTION.set(Some(RwSignal::new("Figure".to_string())));
    FULL_CAPTION.set(Some(RwSignal::new(true)));
    TOF_PAGES.set(Some(RwSignal::new(true)));
    TOF_RIGHT.set(Some(RwSignal::new(true)));
    TOF_LEADER.set(Some(RwSignal::new("dots".to_string())));
    BUILD_FROM.set(Some(RwSignal::new("caption".to_string())));
    HAS_TOC.set(Some(RwSignal::new(false)));
    dialog::register_body(DIALOG_ID, dialog_body);
    dialog::register_on_ok(DIALOG_ID, on_ok);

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
        // The depth-6 dialog is honest about its mounting too (host tests have no shell).
        assert_eq!(
            exec(&cmd("tocDialog", None), &ui),
            Some(Err("the toc dialog is not mounted".into()))
        );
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
            // The ` \h ` table mints the caption's `_Toc…` bookmark: the empty runs before
            // "Figure " and after "1" carry its Start/End markers (DD-TOC row links).
            vec!["", "Figure ", "", "", "", "1", "", ""],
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

    /// The dialog's pure helpers: the instruction switches the prefill reads and the row
    /// flags the cached result spells (the browser gate covers the form itself).
    #[test]
    fn the_dialog_helpers_read_the_field_truth() {
        // ` TOC \o "1-3" \h `: levels, no caption, links on.
        let (levels, caption, links) = parse_toc_instruction(r#" TOC \o "1-3" \h "#);
        assert_eq!(levels.as_deref(), Some("1-3"));
        assert_eq!(caption, None);
        assert!(links);
        // The figures pair: ` \c ` = full captions, ` \a ` = entries only.
        let (levels, caption, links) = parse_toc_instruction(r#" TOC \c "Table" "#);
        assert_eq!(levels, None);
        assert_eq!(caption, Some(("Table".to_string(), true)));
        assert!(!links);
        let (_, caption, _) = parse_toc_instruction(r#" TOC \a "Figure" "#);
        assert_eq!(caption, Some(("Figure".to_string(), false)));
        // A switch that is not there answers None (the ` \h ` check is a plain substring).
        let (levels, _, _) = parse_toc_instruction(" TOC \\o \"1-9\" ");
        assert_eq!(levels.as_deref(), Some("1-9"));
        let (levels, _, _) = parse_toc_instruction(" TOC ");
        assert_eq!(levels, None);

        // The row flags: tab cells = right-aligned; a digit-final row = page numbers.
        assert_eq!(row_flags("Alpha\t1\n  Beta\t2"), (true, true));
        assert_eq!(row_flags("Alpha\n  Beta"), (false, false));
        assert_eq!(row_flags("Alpha 1\n  Beta 2"), (true, false));

        // The figures tab's prefill: the document's own figures table spells the switches
        // (row flags + the ` \p "none" ` leader), a plain TOC leaves the defaults alone.
        TOF_PAGES.set(Some(RwSignal::new(true)));
        TOF_RIGHT.set(Some(RwSignal::new(true)));
        TOF_LEADER.set(Some(RwSignal::new("dots".to_string())));
        BUILD_FROM.set(Some(RwSignal::new("caption".to_string())));
        let figures_field = serde_json::json!({
            "instruction": r#" TOC \c "Figure" \h \p "none" "#,
            "cached_result": "Figure 1\t1\nFigure 2\t2",
        });
        prefill_figures(&Some(figures_field));
        assert!(sig_bool(&TOF_PAGES).get() && sig_bool(&TOF_RIGHT).get(), "the cached rows spell pages + right-aligned cells");
        assert_eq!(sig_str(&TOF_LEADER).get(), "none");
        assert_eq!(sig_str(&BUILD_FROM).get(), "caption");
        let plain_field = serde_json::json!({
            "instruction": r#" TOC \o "1-3" \h "#,
            "cached_result": "Alpha\t1",
        });
        prefill_figures(&Some(plain_field));
        assert_eq!(sig_str(&TOF_LEADER).get(), "dots", "a plain TOC leaves the figures tab alone");
        prefill_figures(&None);
        assert!(sig_bool(&TOF_PAGES).get() && sig_bool(&TOF_RIGHT).get());
        assert_eq!(sig_str(&TOF_LEADER).get(), "dots");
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

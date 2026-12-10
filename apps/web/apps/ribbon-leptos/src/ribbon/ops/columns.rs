//! Columns (`ribbon::ops`): the Layout tab's Columns button — OO's `CustomColumnsDialog`
//! ("Columns") — and the section's multi-column page flow (DD-COLUMNS, dialog depth 7/8).
//!
//! The dialog is the ONE shell (`ribbon::dialog`) window titled "Columns": the number of
//! columns (1-3), the spacing between them, the Width field (disabled while "Equal column
//! width" is on — the engine then auto-equalizes over the content box), and the "Column
//! divider" checkbox. OK applies through the ENGINE's `set-columns` structure op
//! (`Doc::structure_value`), which writes `w:cols` into the body's `sectPr` — so the next
//! layout flows the body text column-wise (down column 1, then column 2, …) and a
//! save/reload keeps the setup (wo-ooxml keeps `w:sectPr` verbatim and re-emits it).
//!
//! Every field maps to something the engine honours: count → `w:cols/@w:num`, spacing →
//! `@w:space`, divider → `@w:sep`, and the Width field (with "Equal column width" off) →
//! explicit `w:col` widths the layout packs from the left edge at the size they carry.
//! The flow's honest limits — tables and images keep the full-width page flow, and
//! per-column widths are one value for all (the dialog's single Width field) — are the
//! engine's, documented in `wo-renderer-wasm/src/layout.rs`; nothing here pretends more.
//!
//! `columns` was the lang module's Ok-with-pending-note before this (the engine had no
//! column layout); the note is gone because the layout is real now, not because the
//! wording was scrubbed.
use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, cm_to_twips, twips_to_cm, DialogSpec};
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers (the `Some` cases of [`exec`]): the Layout tab's
/// `columns` button — OO opens the dialog straight from it — plus the free dialog name
/// (ADR-F3: both are free; `columns` was the lang module's pending note, never engine-mapped).
pub const OWNED: &[&str] = &["columns", "columnsDialog"];

/// The dialog id in the ONE shell.
const ID: &str = "columns";

/// The column counts the ENGINE flows (layout.rs reads any `w:num`, the dialog offers
/// the 1-3 the OO dialog's preview draws).
const COUNTS: &[(&str, &str)] = &[("1", "1"), ("2", "2"), ("3", "3")];

type SigStr = RwSignal<String>;

thread_local! {
    /// The one panel's dialog state: count / width / spacing (cm strings), the two
    /// checkboxes, and the content-box width in cm (for the disabled Width's computed
    /// display) — created once by [`Panel`].
    static COUNT: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static WIDTH: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static SPACING: RefCell<Option<SigStr>> = const { RefCell::new(None) };
    static EQUAL: RefCell<Option<RwSignal<bool>>> = const { RefCell::new(None) };
    static DIVIDER: RefCell<Option<RwSignal<bool>>> = const { RefCell::new(None) };
    static BOX_CM: RefCell<Option<RwSignal<f64>>> = const { RefCell::new(None) };
}

fn sig_str(cell: &'static std::thread::LocalKey<RefCell<Option<SigStr>>>) -> SigStr {
    cell.with(|c| c.borrow().expect("columns dialog signals created by Panel"))
}

fn sig_bool(cell: &'static std::thread::LocalKey<RefCell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(|c| c.borrow().expect("columns dialog signals created by Panel"))
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(open_columns_dialog(ui))
}

/// Open the Columns dialog, prefilled from the document's own `sectPr` (`w:cols` — the
/// engine's `get_columns`, Word's one-column defaults when absent). The spacing comes
/// out in cm; the Width field shows the explicit width when the section carries one,
/// else the auto-equal width computed from the page box (disabled while equal is on).
fn open_columns_dialog(ui: &Ui) -> Result<String, String> {
    prefill_columns(ui)?;
    dialog::open(DialogSpec {
        id: ID,
        title: "Columns",
        tabs: &[],
    });
    Ok("columnsDialog ok (dialog open)".into())
}

/// The open's read half: set the dialog's signals from the document's own `w:cols`.
/// (The browser's `open` above is the write half; host tests exercise exactly this.)
fn prefill_columns(ui: &Ui) -> Result<(), String> {
    if COUNT.with(|c| c.borrow().is_none()) {
        return Err("the columns panel is not mounted".into());
    }
    let cols = ui
        .doc()
        .columns()
        .map_err(|e| format!("the document has no column setup: {e}"))?;
    let v: serde_json::Value =
        serde_json::from_str(&cols).map_err(|e| format!("bad column JSON: {e}"))?;
    let num = v["num"].as_i64().unwrap_or(1).to_string();
    let space_cm = twips_to_cm(v["space"].as_i64().unwrap_or(720) as i32);
    let equal = v["width"].as_i64().is_none();
    let box_cm = content_box_cm(ui);
    let width_cm = match v["width"].as_i64() {
        Some(w) => twips_to_cm(w as i32),
        None => equal_width_cm(box_cm, num.parse().unwrap_or(1), space_cm),
    };
    sig_str(&COUNT).set(num);
    sig_str(&SPACING).set(fmt_cm(space_cm));
    sig_str(&WIDTH).set(fmt_cm(width_cm));
    sig_bool(&EQUAL).set(equal);
    sig_bool(&DIVIDER).set(v["sep"].as_bool().unwrap_or(false));
    BOX_CM.with(|c| {
        if let Some(s) = c.borrow().as_ref() {
            s.set(box_cm);
        }
    });
    Ok(())
}

/// The dialog's OK: compose the `set-columns` JSON from the fields and apply it. Errors
/// surface honestly ("columnsDialog failed — …") and the dialog stays.
fn columns_ok(ui: &Ui) {
    let applied = (|| -> Result<(), String> {
        let num: i64 = sig_str(&COUNT)
            .get()
            .trim()
            .parse()
            .map_err(|_| "the column count is not a number".to_string())?;
        let space = cm_to_twips(cm_field(sig_str(&SPACING))?);
        let width = if sig_bool(&EQUAL).get() {
            None // equal columns: the layout auto-equalizes over the content box
        } else {
            Some(cm_to_twips(cm_field(sig_str(&WIDTH))?))
        };
        let mut json = serde_json::json!({ "num": num, "space": space });
        if sig_bool(&DIVIDER).get() {
            json["sep"] = serde_json::json!(true);
        }
        if let Some(w) = width {
            json["width"] = serde_json::json!(w);
        }
        let layout = ui
            .doc()
            .structure_value("set-columns", &json.to_string())
            .map_err(|e| {
                ui.status.set(format!("columnsDialog failed — {e}"));
                e
            })?;
        finish_apply(ui, &layout, format!("columnsDialog ok ({num} columns)"));
        Ok(())
    })();
    if let Err(e) = applied {
        ui.status.set(format!("columnsDialog failed — {e}"));
    }
}

/// The dialog's post-apply (browser): land the layout (the column flow re-paints) and
/// close. (Host twin below — the engine half is identical.)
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

/// Parse one cm field ("" = refuse — an empty spacing is not 0 silently).
fn cm_field(cell: SigStr) -> Result<f64, String> {
    let raw = cell.get().trim().to_string();
    raw.parse::<f64>()
        .map_err(|_| format!("\"{raw}\" is not a number"))
}

/// The content box's width in cm (page w − l − r from the document's geometry) — the
/// basis of the auto-equal width the disabled Width field displays.
fn content_box_cm(ui: &Ui) -> f64 {
    let geo = ui.doc().page_geometry().ok();
    let v: serde_json::Value = geo
        .as_deref()
        .and_then(|g| serde_json::from_str(g).ok())
        .unwrap_or(serde_json::json!({}));
    let pt = |k: &str| v[k].as_f64().unwrap_or(0.0);
    (pt("w") - pt("l") - pt("r")) / 28.3465
}

/// The auto-equal column width: the content box minus the gaps, over the count.
fn equal_width_cm(box_cm: f64, num: i64, space_cm: f64) -> f64 {
    let n = num.max(1) as f64;
    ((box_cm - (n - 1.0) * space_cm) / n).max(0.0)
}

fn fmt_cm(cm: f64) -> String {
    format!("{:.2}", (cm * 100.0).round() / 100.0)
}

/// A number field with its label (the OO spinners). `disabled` greys it out — the Width
/// field while Equal column width is on (the layout computes the width itself).
fn cm_input(
    id: &'static str,
    label: &'static str,
    value: SigStr,
    disabled: Option<RwSignal<bool>>,
) -> impl IntoView {
    let on_input = move |e: Event| value.set(event_target_value(&e));
    view! {
        <label for=id>{label}</label>
        <input type="number" id=id step="0.1" min="0"
            prop:value=move || value.get()
            prop:disabled=move || disabled.map(|d| d.get()).unwrap_or(false)
            on:input=on_input
        />
    }
}

/// The Columns dialog's fields (the contract's `wo` selectors) and the preview: the page
/// box with the chosen number of column bands (the divider ticks when the checkbox asks).
fn columns_body(_ui: Ui) -> AnyView {
    let count = sig_str(&COUNT);
    let equal = sig_bool(&EQUAL);
    let divider = sig_bool(&DIVIDER);
    let spacing = sig_str(&SPACING);
    let width = sig_str(&WIDTH);
    let box_cm = BOX_CM.with(|c| c.borrow().expect("columns dialog signals created by Panel"));
    // The preview's bands: one div per column, the divider line between them.
    let bands = move || {
        let n: usize = count.get().trim().parse().unwrap_or(1);
        let n = n.clamp(1, 3);
        let space_cm: f64 = spacing.get().trim().parse().unwrap_or(0.0);
        let gap_pct = if box_cm.get() > 0.0 {
            (space_cm / box_cm.get() * 100.0).clamp(0.0, 40.0)
        } else {
            0.0
        };
        let band_pct = (100.0 - (n - 1) as f64 * gap_pct) / n as f64;
        (0..n)
            .map(|i| {
                view! {
                    <div class="col-band" style=format!(
                        "width:{band_pct:.2}%;{}",
                        if divider.get() && i > 0 { "border-left:1px solid #444;" } else { "" }
                    )></div>
                }
            })
            .collect_view()
    };
    view! {
        <style>{CSS}</style>
        <div class="dlg-row">
            <label for="columns-count">"Number of columns"</label>
            <select id="columns-count" prop:value=move || count.get()
                on:input=move |e: Event| count.set(event_target_value(&e))>
                {COUNTS
                    .iter()
                    .map(|(v, text)| view! { <option value=*v>{*text}</option> })
                    .collect_view()}
            </select>
            <div class="dlg-check">
                <input type="checkbox" id="columns-equal"
                    prop:checked=move || equal.get()
                    on:change=move |e: Event| {
                        let checked = e.target()
                            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                            .map(|i| i.checked())
                            .unwrap_or(false);
                        equal.set(checked);
                    }
                />
                <label for="columns-equal">"Equal column width"</label>
            </div>
        </div>
        <div class="dlg-row">
            {cm_input("columns-width", "Width", width, Some(equal))}
            {cm_input("columns-spacing", "Spacing", spacing, None)}
            <div class="dlg-check">
                <input type="checkbox" id="columns-divider"
                    prop:checked=move || divider.get()
                    on:change=move |e: Event| {
                        let checked = e.target()
                            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                            .map(|i| i.checked())
                            .unwrap_or(false);
                        divider.set(checked);
                    }
                />
                <label for="columns-divider">"Column divider"</label>
            </div>
        </div>
        <div class="dlg-row">
            <div id="columns-preview" role="img" aria-label="Preview" title="Columns preview">
                {bands}
            </div>
        </div>
    }
    .into_any()
}

/// The panel: create the dialog's signals once and register the body + OK hook with the
/// shell (the page-setup dialogs' pattern). No ribbon control of its own — the Layout
/// tab's `columns` button dispatches here.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    COUNT.with(|c| *c.borrow_mut() = Some(RwSignal::new("1".to_string())));
    WIDTH.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
    SPACING.with(|c| *c.borrow_mut() = Some(RwSignal::new("1.27".to_string())));
    EQUAL.with(|c| *c.borrow_mut() = Some(RwSignal::new(true)));
    DIVIDER.with(|c| *c.borrow_mut() = Some(RwSignal::new(false)));
    BOX_CM.with(|c| *c.borrow_mut() = Some(RwSignal::new(16.0)));
    dialog::register_body(ID, columns_body);
    dialog::register_on_ok(ID, columns_ok);
    let _ = ui;
}

const CSS: &str = "#dialog-columns .dlg-row input[type=number] { flex: 0 0 84px; min-width: 0; }\
#dialog-columns #columns-count { flex: 0 0 72px; }\
#columns-preview { display: flex; gap: 0; width: 100%; height: 96px; box-sizing: border-box;\
  border: 1px solid var(--wo-chrome-border, #cfcfcf); background: #fafafa; padding: 6px; }\
#columns-preview .col-band { background: #fff; border: 1px solid #ddd; }";

// ── tests ────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::control::Pressed;

    fn cmd(id: &'static str, command: &'static str, value: Option<&str>) -> Cmd {
        Cmd {
            id,
            command,
            value: value.map(String::from),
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
        COUNT.with(|c| *c.borrow_mut() = Some(RwSignal::new("1".to_string())));
        WIDTH.with(|c| *c.borrow_mut() = Some(RwSignal::new(String::new())));
        SPACING.with(|c| *c.borrow_mut() = Some(RwSignal::new("1.27".to_string())));
        EQUAL.with(|c| *c.borrow_mut() = Some(RwSignal::new(true)));
        DIVIDER.with(|c| *c.borrow_mut() = Some(RwSignal::new(false)));
        BOX_CM.with(|c| *c.borrow_mut() = Some(RwSignal::new(16.0)));
    }

    use crate::ribbon::engine::Doc;

    /// Ownership: the Layout tab's button command and the free dialog name are ours,
    /// nothing else is; `columns` left the lang module (disjointness lives in mod.rs).
    #[test]
    fn ownership_is_the_two_dialog_names() {
        assert_eq!(OWNED, &["columns", "columnsDialog"]);
        assert!(!crate::ribbon::ops::lang::OWNED.contains(&"columns"));
    }

    /// OK applies through the engine's `set-columns` op: the model's sectPr carries the
    /// cols, the dialog reports ok, and — the honest-persistence proof — a save/reload
    /// (serialize → re-open) keeps the setup.
    #[test]
    fn ok_applies_and_survives_a_save_reload() {
        let ui = ui();
        mount();
        sig_str(&COUNT).set("3".to_string());
        sig_str(&SPACING).set("0.75".to_string());
        sig_bool(&DIVIDER).set(true);
        columns_ok(&ui);
        assert_eq!(ui.status.get_untracked(), "columnsDialog ok (3 columns)");
        let cols = ui.doc().columns().expect("columns");
        let v: serde_json::Value = serde_json::from_str(&cols).unwrap();
        assert_eq!(v["num"], 3);
        // 0.75 cm = 425.25 → 425 twips.
        assert_eq!(v["space"], 425);
        assert_eq!(v["sep"], true);
        assert_eq!(v["width"], serde_json::Value::Null, "equal is on: no width");

        // Save → re-open: the setup is the document's, not the session's.
        let bytes = ui.doc().to_docx().expect("saves");
        let h2 = wo_renderer_wasm::create_document(&bytes, "docx").expect("re-opens");
        let v2: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_columns(h2).unwrap()).unwrap();
        assert_eq!(v2["num"], 3);
        assert_eq!(v2["space"], 425);
        assert_eq!(v2["sep"], true);        wo_renderer_wasm::release_document(h2).ok();
    }

    /// The Width field (Equal column width off) applies the explicit width; turning
    /// equal back on drops it (the layout auto-equalizes again).
    #[test]
    fn the_width_field_applies_when_equal_is_off() {
        let ui = ui();
        mount();
        sig_str(&COUNT).set("2".to_string());
        sig_str(&SPACING).set("0.75".to_string());
        sig_bool(&EQUAL).set(false);
        sig_str(&WIDTH).set("4".to_string());
        columns_ok(&ui);
        let v: serde_json::Value =
            serde_json::from_str(&ui.doc().columns().unwrap()).unwrap();
        // 4 cm = 2268 twips.
        assert_eq!(v["width"], 2268);
        assert_eq!(v["num"], 2);
    }

    /// A bad field refuses honestly ("columnsDialog failed — …") and touches nothing.
    #[test]
    fn a_bad_field_refuses_honestly() {
        let ui = ui();
        mount();
        sig_str(&SPACING).set("not a number".to_string());
        columns_ok(&ui);
        assert!(
            ui.status.get_untracked().starts_with("columnsDialog failed — "),
            "{}",
            ui.status.get_untracked()
        );
        // The document is untouched.
        let v: serde_json::Value =
            serde_json::from_str(&ui.doc().columns().unwrap()).unwrap();
        assert_eq!(v["num"], 1);
    }

    /// Opening without the panel mounted is the honest module error (no dialog).
    #[test]
    fn open_without_the_panel_refuses() {
        let ui = ui();
        assert_eq!(
            exec(&cmd("columns", "columns", None), &ui),
            Some(Err("the columns panel is not mounted".into()))
        );
    }

    /// The prefill reads the document's own sectPr: a fresh document is one column /
    /// 0.5" spacing / equal on / no divider; a re-opened 3-column file prefills 3.
    #[test]
    fn open_prefills_from_the_document() {
        let ui = ui();
        mount();
        // Apply 3 columns through the engine, save, re-open, prefill THAT.
        ui.doc()
            .structure_value("set-columns", r#"{"num":3,"space":425,"sep":true}"#)
            .expect("applies");
        let bytes = ui.doc().to_docx().expect("saves");
        let h2 = wo_renderer_wasm::create_document(&bytes, "docx").expect("re-opens");
        let ui2 = Ui {
            doc: h2,
            ..ui
        };
        prefill_columns(&ui2).expect("prefills");
        assert_eq!(sig_str(&COUNT).get(), "3");
        assert_eq!(sig_str(&SPACING).get(), "0.75", "425 twips ≈ 0.75 cm");
        assert!(sig_bool(&DIVIDER).get());
        assert!(sig_bool(&EQUAL).get(), "no explicit width: equal prefills on");
        wo_renderer_wasm::release_document(h2).ok();
    }

    /// The auto-equal width the disabled Width field displays: the content box minus the
    /// gaps over the count (the A4/Letter box the fresh document carries).
    #[test]
    fn the_prefilled_width_is_the_equal_width() {
        let ui = ui();
        mount();
        prefill_columns(&ui).expect("prefills");
        let box_cm = BOX_CM.with(|c| c.borrow().as_ref().map(|s| s.get())).unwrap_or(0.0);
        assert!(box_cm > 10.0, "the content box is real: {box_cm}");
        let want = equal_width_cm(box_cm, 1, twips_to_cm(720));
        assert_eq!(sig_str(&WIDTH).get(), fmt_cm(want));
    }
}

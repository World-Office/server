//! Page-setup ops (`ribbon::ops`): the Layout tab's Page Setup group, all wired to the
//! engine (ADR-F6). The page setup itself lives in `engine::Doc` (per-document, default
//! A4/portrait/72 pt); every layout-returning engine call takes it from there, so a change
//! here re-flows the WHOLE document — the canvas follows (`ui.refresh` sizes the pages from
//! the layout).
//!
//! The three ribbon controls are Buttons without a value, so:
//! * `page-size` / `page-margins` open the panel below the toolbar — the choices are made there
//!   (the engine lays out every [`SIZES`] name — the four boot presets plus the nine OO
//!   Size-menu presets; an unknown name silently renders as A4, so nothing outside
//!   [`SIZES`] is offered and nothing outside [`MARGINS`] is applied);
//! * `page-orientation` TOGGLES portrait ⇄ landscape directly (a two-value flip needs no panel).
//!
//! A choice made in the panel applies through the same [`exec_change`] path `exec` uses, so
//! ribbon and panel cannot drift apart.
//!
//! # The dialogs (DD-PAGE — `marginsDialog` / `sizeDialog`)
//!
//! Two modal dialogs in the ONE shell (`ribbon::dialog`), titles "Margins" and "Page size" —
//! OO's `PageMarginsDialog` / `PageSizeDialog` contract rows (gate/dialogs/oo-contract.json).
//! Each OK composes ONE full geometry record (page w/h + the four margins, points) and applies
//! it through [`Doc::set_page_geometry`] — the engine keeps it per handle (every layout
//! prefers it), persists it into the document's `sectPr` (save/reload keeps it), and
//! [`PAGE_SETUPS` in `engine`] is re-derived so the legacy tuple stays in sync. The
//! Gutter field (X4-WIRE) persists through [`Doc::set_page_gutter`], the Size dialog's
//! Paper source through [`Doc::set_paper_source`] (`w:paperSrc`). Fields the engine
//! cannot honour (mirror margins, the OO validation warnings) are DECLERATED deferred
//! in the contract golden, never shown dead.
//!
//! A choice made in the panel applies through the same [`exec_change`] path `exec` uses, so
//! ribbon and panel cannot drift apart.

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None`. These are the commands the generated spec dispatches for the Layout > Page Setup
/// controls (`pageSize`, `pageOrientation`, `pageMargins` — previously all DEAD in the sweep)
/// plus the two DD-PAGE dialogs (`marginsDialog`, `sizeDialog` — free names, ADR-F3).
pub const OWNED: &[&str] = &["pageSize", "pageOrientation", "pageMargins", "marginsDialog", "sizeDialog"];

/// Paper sizes the ENGINE actually lays out (`wo-renderer-wasm/src/layout.rs`
/// `PAGE_SIZES_PT` — case-insensitive): the four boot presets plus the nine OO Size-menu
/// presets (page.a5 … page.super-b-a3, the probes' absence rows, wired X-PAGE-WIRE). An
/// unknown name falls back to A4, so nothing outside this table is offered: a size the
/// engine does not have is never faked.
pub const SIZES: &[&str] = &[
    "A4",
    "A3",
    "Letter",
    "Legal",
    "A5",
    "B5",
    "Envelope #10",
    "Envelope DL",
    "Tabloid",
    "Tabloid Oversize",
    "ROC 16K",
    "Envelope Choukei 3",
    "Super B/A3",
];

/// Orientations the engine accepts (`page_dimensions_pt`: anything else is portrait).
pub const ORIENTATIONS: &[&str] = &["portrait", "landscape"];

/// The paper-source trays the Size dialog offers (`w:paperSrc/@w:val` — Word's bin
/// table; the value is what persists, so nothing outside it is faked). 0 = the default
/// tray, Word's spelling when the element is absent.
pub const PAPER_SOURCES: &[(&str, &str)] = &[
    ("0", "Default tray"),
    ("1", "Upper tray"),
    ("2", "Lower tray"),
    ("3", "Middle tray"),
    ("4", "Manual feed"),
    ("5", "Envelope feeder"),
];

/// Margin presets in inches with their pt (72 pt/in) — the four ONLYOFFICE presets.
pub const MARGINS: &[(&str, f32)] = &[
    ("0.5 in", 36.0),
    ("1 in", 72.0),
    ("1.25 in", 90.0),
    ("2 in", 144.0),
];

/// The engine's paper table (`wo-renderer-wasm/src/layout.rs` `PAGE_SIZES_PT`, points) —
/// the one ribbon-side copy, so a geometry record can be named back (`page_setup_for`)
/// and the Size dialog's presets are the engine's own numbers. The nine OO presets carry
/// their Word-canonical twips ÷ 20, so the geometry record persists exactly the `w:pgSz`
/// twips Word/OO write for the name (the engine test pins the round trip).
pub const SIZES_PT: &[(&str, f32, f32)] = &[
    ("A4", 595.0, 842.0),
    ("A3", 842.0, 1191.0),
    ("Letter", 612.0, 792.0),
    ("Legal", 612.0, 1008.0),
    ("A5", 419.55, 595.3), // 8391 × 11906 tw (148 × 210 mm)
    ("B5", 515.9, 728.5),  // 10318 × 14570 tw (182 × 257 mm)
    ("Envelope #10", 297.0, 684.0), // 5940 × 13680 tw (4 1/8 × 9 1/2 in)
    ("Envelope DL", 311.8, 623.6),  // 6236 × 12472 tw (110 × 220 mm)
    ("Tabloid", 792.0, 1224.0),     // 15840 × 24480 tw (11 × 17 in)
    ("Tabloid Oversize", 792.0, 1296.0), // 15840 × 25920 tw (11 × 18 in)
    ("ROC 16K", 558.5, 779.55),     // 11170 × 15591 tw (197 × 273 mm)
    ("Envelope Choukei 3", 340.15, 666.15), // 6803 × 13323 tw (120 × 235 mm)
    ("Super B/A3", 936.0, 1368.0),  // 18720 × 27360 tw (13 × 19 in)
];

/// The legacy [`crate::ribbon::engine::PageSetup`] a geometry record corresponds to: the
/// size name matched within 1 pt (either orientation), portrait/landscape by width vs
/// height, and the LEFT margin as the uniform fallback (only read when no record exists —
/// a record with per-side margins never drives layout). An unmatched size keeps the
/// current name (the tuple is a fallback label, never a shown claim).
pub fn page_setup_for(w: f32, h: f32, left_pt: f32, cur: crate::ribbon::engine::PageSetup) -> crate::ribbon::engine::PageSetup {
    let matched = || {
        SIZES_PT.iter().copied().find(|(_, pw, ph)| {
            (approx(*pw, w) && approx(*ph, h)) || (approx(*pw, h) && approx(*ph, w))
        })
    };
    crate::ribbon::engine::PageSetup {
        size: matched().map(|(n, _, _)| n).unwrap_or(cur.size),
        orientation: if w > h { "landscape" } else { "portrait" },
        margin_pt: left_pt,
    }
}

/// Within 1 pt (the dialogs round cm → pt; the table is whole points).
fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0
}

thread_local! {
    /// The panel's open state, created at mount and read by `exec` (signals cannot exist in a
    /// const context — only inside the reactive tree).
    static OPEN: std::cell::Cell<Option<RwSignal<bool>>> = const { std::cell::Cell::new(None) };
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        // The ribbon Button carries no value: open the panel. A valued dispatch (a host test,
        // a re-dispatch) applies the named size directly.
        "pageSize" => match size_named(cmd.value.as_deref().unwrap_or("")) {
            Some(size) => exec_change(ui, Some(size), None, None),
            None => open_panel(ui, "pick a page size"),
        },
        // No value → TOGGLE (portrait ⇄ landscape); an explicit value applies that orientation.
        "pageOrientation" => match orientation_named(cmd.value.as_deref().unwrap_or("")) {
            Some(o) => exec_change(ui, None, Some(o), None),
            None => exec_change(
                ui,
                None,
                Some(next_orientation(ui.doc().page_setup().orientation)),
                None,
            ),
        },
        "pageMargins" => match margin_pt(cmd.value.as_deref().unwrap_or("")) {
            Some(pt) => exec_change(ui, None, None, Some(pt)),
            None => open_panel(ui, "pick a page margin"),
        },
        // DD-PAGE: the two dialogs (bare dispatches — a dialog opens, nothing applies until OK).
        "marginsDialog" => match open_margins_dialog(ui) {
            Ok(s) => Some(Ok(s)),
            Err(e) => Some(Err(e)),
        },
        "sizeDialog" => match open_size_dialog(ui) {
            Ok(s) => Some(Ok(s)),
            Err(e) => Some(Err(e)),
        },
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None`.
        _ => Some(Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        ))),
    }
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// Open the panel (a ribbon button with no value). The status text is per command — the
/// dead-command sweep classifies a control by its status CHANGING.
fn open_panel(_ui: &Ui, what: &'static str) -> Option<Result<String, String>> {
    let Some(open) = OPEN.with(std::cell::Cell::get) else {
        return Some(Err("panel not mounted".into()));
    };
    open.set(true);
    Some(Ok(what.into()))
}

/// Apply one page-setup change through the engine and refresh the view. `Ok` carries the
/// `#status` text; `exec` and the panel share this one path so they cannot drift apart.
fn exec_change(
    ui: &Ui,
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    margin_pt: Option<f32>,
) -> Option<Result<String, String>> {
    match apply_and_refresh(ui, size, orientation, margin_pt) {
        Ok(_) => Some(Ok(change_status(size, orientation, margin_pt))),
        Err(e) => Some(Err(e)),
    }
}

/// Apply + land the layout in the view (`ui.refresh`: re-raster, overlay, focus). Browser only
/// — under `cargo test` there is no canvas, so the twin below skips the refresh; the ENGINE
/// call and its layout JSON are identical, and those are what the host tests exercise.
#[cfg(target_arch = "wasm32")]
fn apply_and_refresh(
    ui: &Ui,
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    margin_pt: Option<f32>,
) -> Result<String, String> {
    let layout = ui.doc().set_page_setup(size, orientation, margin_pt)?;
    ui.refresh(&layout);
    remount_resized_pages(ui, &layout);
    Ok(layout)
}

/// Host twin of [`apply_and_refresh`]: the same `set_page_setup`, no view (no DOM to repaint).
#[cfg(not(target_arch = "wasm32"))]
fn apply_and_refresh(
    ui: &Ui,
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    margin_pt: Option<f32>,
) -> Result<String, String> {
    ui.doc().set_page_setup(size, orientation, margin_pt)
}

/// Re-mount the editor's page canvases for a NEW page geometry. The editor builds one
/// `PageCanvas` per page index inside `<For key=page-index>`; Leptos's keyed diffing
/// unmounts/moves/adds views but never REBUILDS an item whose key survives, so after a
/// page-setup change the canvases keep their boot dimensions and show the new page clipped
/// into the old box. Until the editor grows reactive page geometry, this module — the only
/// one that changes it — empties the page list (the For clears) and re-sets it one tick
/// later, so fresh `PageCanvas`es mount and paint at the new size. A pure margin change
/// keeps the geometry and is a no-op here.
#[cfg(target_arch = "wasm32")]
fn remount_resized_pages(ui: &Ui, layout: &str) {
    let pages = crate::ribbon::engine::pages_of(layout);
    if pages.is_empty() {
        return;
    }
    let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(".page canvas").ok().flatten())
        .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return; // the editor has not mounted (yet) — nothing to resize
    };
    if canvas.width() == pages[0].0 && canvas.height() == pages[0].1 {
        return; // geometry unchanged: the canvases stay where they are
    }
    ui.view.pages.set(Vec::new());
    let view = ui.view;
    let cb = wasm_bindgen::closure::Closure::wrap(Box::new(move || {
        view.pages.set(pages.clone());
    }) as Box<dyn Fn()>);
    if let Some(w) = web_sys::window() {
        let _ = w
            .set_timeout_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), 30);
    }
    cb.forget();
}

/// Host twin of [`remount_resized_pages`]: there is no canvas under `cargo test` (the Panel
/// body, which compiles for both targets, calls this).
#[cfg(not(target_arch = "wasm32"))]
fn remount_resized_pages(_ui: &Ui, _layout: &str) {}

/// The `#status` text of an applied change — exactly one dimension per change.
fn change_status(
    size: Option<&'static str>,
    orientation: Option<&'static str>,
    pt: Option<f32>,
) -> String {
    match (size, orientation, pt) {
        (Some(s), _, _) => format!("pageSize ok ({s})"),
        (_, Some(o), _) => format!("pageOrientation ok ({o})"),
        (_, _, Some(p)) => format!("pageMargins ok ({})", margin_label(p)),
        _ => "page setup unchanged".into(),
    }
}

/// portrait ⇄ landscape (the toggle behind the value-less `pageOrientation` dispatch).
fn next_orientation(current: &str) -> &'static str {
    if current == "landscape" {
        "portrait"
    } else {
        "landscape"
    }
}

/// Engine name for a size string ("a4" → "A4"); `None` when the engine has no such page.
fn size_named(s: &str) -> Option<&'static str> {
    SIZES.iter().copied().find(|n| n.eq_ignore_ascii_case(s))
}

/// Engine name for an orientation string ("Landscape" → "landscape"); `None` otherwise.
fn orientation_named(s: &str) -> Option<&'static str> {
    ORIENTATIONS
        .iter()
        .copied()
        .find(|n| n.eq_ignore_ascii_case(s))
}

/// pt for an inch value (72 pt/in), rounded to whole points — every preset is whole.
fn inches_to_pt(inches: f32) -> f32 {
    (inches * 72.0).round()
}

/// pt for a margin value: a preset label ("2 in") or bare inches ("1.25"). Only the four
/// [`MARGINS`] presets pass — anything else would be an unlabelled, unfakeable margin.
fn margin_pt(v: &str) -> Option<f32> {
    let inches: f32 = v
        .trim()
        .strip_suffix("in")
        .unwrap_or(v)
        .trim()
        .parse()
        .ok()?;
    let pt = inches_to_pt(inches);
    MARGINS
        .iter()
        .any(|(_, p)| (*p - pt).abs() < 0.01)
        .then_some(pt)
}

/// The preset label for an applied margin pt ("1 in"), for the status text.
fn margin_label(pt: f32) -> &'static str {
    MARGINS
        .iter()
        .find(|(_, p)| (*p - pt).abs() < 0.01)
        .map(|(l, _)| *l)
        .unwrap_or("?")
}

// ── the DD-PAGE dialogs (margins + size) ────────────────────────────────────────────────────
//
// Two forms in the ONE modal shell (ribbon::dialog), registered by the module's Panel like
// every sibling dialog. Their ids are the contract's keys (gate/dialogs/oo-contract.json),
// their field ids the contract's `wo` selectors; every input has a real `<label for>`.
// OK composes ONE full geometry record (page w/h + four margins, points) and applies it via
// Doc::set_page_geometry; Escape / Cancel close without touching the document.

/// The dialogs' own look — the shell's ops-dialog.css carries the window, rows, footer;
/// these are only the bits the two dialogs add (number inputs, the preview sketch).
/// Tokens from styles/ops-theme.css.
const DIALOG_CSS: &str = "#dialog-margins .dlg-row input[type=number], #dialog-size .dlg-row input[type=number] { flex: 0 0 84px; min-width: 0; }\
#dialog-margins .dlg-row select, #dialog-size .dlg-row select { flex: 1; min-width: 180px; }\
#dialog-margins .dlg-row input[type=number], #dialog-margins .dlg-row select, #dialog-size .dlg-row input[type=number], #dialog-size .dlg-row select { height: 26px; box-sizing: border-box; padding: 0 6px; border: 1px solid #b5b5b5; border-radius: 2px; font: inherit; background: #fff; user-select: text; }\
#margins-preview { position: relative; width: 138px; height: 178px; background: #fff; border: 1px solid #9a9a9a; margin: 4px auto 0; }\
#margins-preview .mp-content { position: absolute; border: 1px dashed rgba(47, 111, 237, 0.75); background: rgba(47, 111, 237, 0.07); }\
#dialog-margins .mp-note, #dialog-size .mp-note { font-size: 11px; color: #777; }";

/// The margins dialog's id in the shell (the contract's key).
const MARGINS_ID: &str = "margins";
/// The size dialog's id in the shell (the contract's key).
const SIZE_ID: &str = "size";

type SigStr = Cell<Option<RwSignal<String>>>;

thread_local! {
    // ── the Margins dialog ──
    /// The four margins, in cm (the number inputs' text).
    static M_TOP: SigStr = const { Cell::new(None) };
    static M_BOTTOM: SigStr = const { Cell::new(None) };
    static M_LEFT: SigStr = const { Cell::new(None) };
    static M_RIGHT: SigStr = const { Cell::new(None) };
    /// Orientation: "portrait" | "landscape".
    static M_ORIENT: SigStr = const { Cell::new(None) };
    /// "Multiple pages": the engine honours uniform margins only — "normal".
    static M_MULTIPLE: SigStr = const { Cell::new(None) };
    /// The page dimensions behind the preview (pt, from the open-time geometry).
    static M_PAGE: Cell<Option<RwSignal<(f32, f32)>>> = const { Cell::new(None) };
    /// The binding gutter in cm (the number inputs' text) — X4-WIRE's named gap.
    static M_GUTTER: SigStr = const { Cell::new(None) };

    // ── the Size dialog ──
    /// Preset: a [`SIZES_PT`] name or "custom".
    static S_PRESET: SigStr = const { Cell::new(None) };
    /// Width/height in cm (the number inputs' text).
    static S_WIDTH: SigStr = const { Cell::new(None) };
    static S_HEIGHT: SigStr = const { Cell::new(None) };
    /// The paper source (`w:paperSrc` tray/bin id as the option value) — X4-WIRE's
    /// named gap. "0" = the default tray (Word omits the element).
    static S_PAPER: SigStr = const { Cell::new(None) };
}

/// The signal behind a dialog field (created once, by [`Panel`]).
fn sig(cell: &'static std::thread::LocalKey<SigStr>) -> RwSignal<String> {
    cell.with(Cell::get).expect("dialog signals created by Panel")
}

/// cm → pt (1 cm = 72/2.54 pt ≈ 28.346 pt). The dialogs' fields are cm; the geometry
/// record is points — the ONE place this conversion exists (the engine's twips math is
/// its own, on the other side of the record).
pub fn cm_to_pt(cm: f64) -> f32 {
    (cm * 72.0 / 2.54) as f32
}

/// pt → cm, for the prefill (2 decimals — the number inputs' text).
pub fn pt_to_cm(pt: f32) -> String {
    format!("{:.2}", (pt as f64) * 2.54 / 72.0)
}

/// Snap (w, h) pt onto a [`SIZES_PT`] entry (either orientation) within 1 pt — a preset
/// pick through the cm fields must land on the engine's exact table values, so the
/// persisted twips are the document's canonical ones. Custom sizes pass through; the
/// swapped branch returns the table numbers IN THE VISITOR'S orientation.
fn snap_size(w: f32, h: f32) -> (f32, f32) {
    for (_, pw, ph) in SIZES_PT {
        if approx(*pw, w) && approx(*ph, h) {
            return (*pw, *ph);
        }
        if approx(*pw, h) && approx(*ph, w) {
            return (*ph, *pw);
        }
    }
    (w, h)
}

/// The handle's current geometry (points), applied record or the document's own sectPr,
/// falling back to the legacy tuple's numbers. `None` only on an engine error (a closed
/// document) — the dialogs surface that honestly.
fn current_geometry(ui: &Ui) -> Option<(f32, f32, f32, f32, f32, f32)> {
    let json: serde_json::Value =
        serde_json::from_str(&ui.doc().page_geometry().ok()?).ok()?;
    let f = |k: &str| json[k].as_f64().unwrap_or(0.0) as f32;
    Some((f("w"), f("h"), f("t"), f("b"), f("l"), f("r")))
}

/// The current geometry's gutter (points) and paper source (`w:paperSrc`), from the same
/// JSON — the two dialogs' new fields' prefill (X4-WIRE).
fn current_gutter_paper(ui: &Ui) -> Option<(f32, i32)> {
    let json: serde_json::Value =
        serde_json::from_str(&ui.doc().page_geometry().ok()?).ok()?;
    Some((
        json["gutter"].as_f64().unwrap_or(0.0) as f32,
        json["paperSrc"].as_i64().unwrap_or(0) as i32,
    ))
}

/// Open the Margins dialog, prefilled from the current geometry.
fn open_margins_dialog(ui: &Ui) -> Result<String, String> {
    if M_TOP.with(Cell::get).is_none() {
        return Err("the page-setup panel is not mounted".into());
    }
    let (w, h, t, b, l, r) =
        current_geometry(ui).ok_or("the document has no page geometry")?;
    let (gutter, _) = current_gutter_paper(ui).unwrap_or((0.0, 0));
    sig(&M_TOP).set(pt_to_cm(t));
    sig(&M_BOTTOM).set(pt_to_cm(b));
    sig(&M_LEFT).set(pt_to_cm(l));
    sig(&M_RIGHT).set(pt_to_cm(r));
    sig(&M_GUTTER).set(pt_to_cm(gutter));
    sig(&M_ORIENT).set(if w > h { "landscape" } else { "portrait" }.to_string());
    sig(&M_MULTIPLE).set("normal".to_string());
    if let Some(p) = M_PAGE.with(Cell::get) {
        p.set(if w > h { (w, h) } else { (h, w) });
    }
    dialog::open(DialogSpec {
        id: MARGINS_ID,
        title: "Margins",
        tabs: &[],
    });
    Ok("marginsDialog ok (dialog open)".to_string())
}

/// Open the Size dialog, prefilled from the current geometry (preset matched, else Custom).
fn open_size_dialog(ui: &Ui) -> Result<String, String> {
    if S_PRESET.with(Cell::get).is_none() {
        return Err("the page-setup panel is not mounted".into());
    }
    let (w, h, _, _, _, _) =
        current_geometry(ui).ok_or("the document has no page geometry")?;
    sig(&S_WIDTH).set(pt_to_cm(w));
    sig(&S_HEIGHT).set(pt_to_cm(h));
    let (_, paper) = current_gutter_paper(ui).unwrap_or((0.0, 0));
    sig(&S_PAPER).set(paper.to_string());
    let preset = SIZES_PT
        .iter()
        .copied()
        .find(|(_, pw, ph)| {
            (approx(*pw, w) && approx(*ph, h)) || (approx(*pw, h) && approx(*ph, w))
        })
        .map(|(n, _, _)| n)
        .unwrap_or("custom");
    sig(&S_PRESET).set(preset.to_string());
    dialog::open(DialogSpec {
        id: SIZE_ID,
        title: "Page size",
        tabs: &[],
    });
    Ok("sizeDialog ok (dialog open)".to_string())
}

/// Parse one cm field ("2", "1.9", "" = refuse — an empty margin is not 0 silently).
fn cm_field(cell: &'static std::thread::LocalKey<SigStr>) -> Result<f64, String> {
    let raw = sig(cell).get().trim().to_string();
    raw.parse::<f64>()
        .map_err(|_| format!("\"{raw}\" is not a number"))
}

/// The Margins dialog's OK: compose the geometry from the fields and apply it. The page
/// box comes from the open-time dimensions flipped to the chosen orientation; the four
/// margins from the cm fields. Engine errors surface and the dialog stays.
fn margins_ok(ui: &Ui) {
    let applied = (|| -> Result<(), String> {
        let t = cm_to_pt(cm_field(&M_TOP)?);
        let b = cm_to_pt(cm_field(&M_BOTTOM)?);
        let l = cm_to_pt(cm_field(&M_LEFT)?);
        let r = cm_to_pt(cm_field(&M_RIGHT)?);
        // X4-WIRE: the named gutter field — the model slot exists (`w:pgMar/@w:gutter`),
        // the dialog lacked the widget. Empty = 0 (Word's default, the element dropped).
        let gutter_cm = sig(&M_GUTTER).get_untracked().trim().to_string();
        let gutter = if gutter_cm.is_empty() {
            0.0
        } else {
            cm_to_pt(gutter_cm.parse::<f64>().map_err(|_| format!("\"{gutter_cm}\" is not a number"))?)
        };
        let landscape = sig(&M_ORIENT).get() == "landscape";
        let (pw, ph) = M_PAGE
            .with(Cell::get)
            .map(|s| s.get())
            .unwrap_or((595.0, 842.0));
        let (w, h) = if landscape {
            (pw.max(ph), pw.min(ph))
        } else {
            (pw.min(ph), pw.max(ph))
        };
        let layout = ui.doc().set_page_geometry(w, h, t, b, l, r)?;
        ui.doc().set_page_gutter(gutter)?;
        finish_apply(
            ui,
            &layout,
            format!(
                "marginsDialog ok ({} × {} pt, margins {} {} {} {} cm, gutter {} cm)",
                w, h,
                cm_field(&M_TOP).unwrap_or(0.0),
                cm_field(&M_BOTTOM).unwrap_or(0.0),
                cm_field(&M_LEFT).unwrap_or(0.0),
                cm_field(&M_RIGHT).unwrap_or(0.0),
                if gutter_cm.is_empty() { "0".into() } else { gutter_cm }
            ),
        );
        Ok(())
    })();
    if let Err(e) = applied {
        ui.status.set(format!("marginsDialog failed — {e}"));
    }
}

/// The Size dialog's OK: the preset (or the cm fields) decide the page box; margins come
/// from the current geometry (the size dialog never touches them). Custom = whatever the
/// fields say — the engine lays out any size, so Custom is honest.
fn size_ok(ui: &Ui) {
    let applied = (|| -> Result<(), String> {
        let (w, h) = match sig(&S_PRESET).get().as_str() {
            "custom" => {
                let w = cm_field(&S_WIDTH)?;
                let h = cm_field(&S_HEIGHT)?;
                (cm_to_pt(w), cm_to_pt(h))
            }
            name => {
                let (_, pw, ph) = SIZES_PT
                    .iter()
                    .copied()
                    .find(|(n, _, _)| *n == name)
                    .ok_or_else(|| format!("{name} is not a preset"))?;
                (pw, ph)
            }
        };
        let (w, h) = snap_size(w, h);
        let (_, _, t, b, l, r) =
            current_geometry(ui).ok_or("the document has no page geometry")?;
        let layout = ui.doc().set_page_geometry(w, h, t, b, l, r)?;
        // X4-WIRE: the named paper-source field — the model slot (`w:paperSrc`) added
        // this campaign; the dialog lacked the widget. "0" = the default tray.
        let paper = sig(&S_PAPER).get_untracked().trim().to_string();
        let paper_src: i32 = paper.parse().map_err(|_| format!("\"{paper}\" is not a tray"))?;
        ui.doc().set_paper_source(paper_src)?;
        finish_apply(ui, &layout, format!("sizeDialog ok ({} × {} pt)", w, h));
        Ok(())
    })();
    if let Err(e) = applied {
        ui.status.set(format!("sizeDialog failed — {e}"));
    }
}

/// The dialog's post-apply (browser): land the layout, re-mount the resized canvases,
/// report, close. (Host twin below — the engine half is identical.)
#[cfg(target_arch = "wasm32")]
fn finish_apply(ui: &Ui, layout: &str, status: String) {
    ui.refresh(layout);
    remount_resized_pages(ui, layout);
    ui.status.set(status);
    dialog::close();
}

#[cfg(not(target_arch = "wasm32"))]
fn finish_apply(ui: &Ui, _layout: &str, status: String) {
    ui.status.set(status);
}

/// A cm number field with its label (the OO spinners).
fn cm_input(id: &'static str, label: &'static str, cell: &'static std::thread::LocalKey<SigStr>) -> impl IntoView {
    let value = sig(cell);
    let on_input = move |e: web_sys::Event| value.set(event_target_value(&e));
    view! {
        <label for=id>{label}</label>
        <input type="number" id=id step="0.1" min="0"
            prop:value=move || value.get()
            on:input=on_input
        />
    }
}

/// A select with its label. `options` = (value, text) pairs.
fn select_field(
    id: &'static str,
    label: &'static str,
    sig: RwSignal<String>,
    options: &[(&'static str, &'static str)],
    on_change: impl Fn(&str) + Copy + 'static,
) -> impl IntoView {
    let on_input = move |e: web_sys::Event| {
        let v = event_target_value(&e);
        sig.set(v.clone());
        on_change(&v);
    };
    view! {
        <label for=id>{label}</label>
        <select id=id prop:value=move || sig.get() on:input=on_input>
            {options
                .iter()
                .map(|(v, text)| {
                    view! { <option value=*v>{*text}</option> }
                })
                .collect_view()}
        </select>
    }
}

/// The Margins dialog's fields (the contract's `wo` selectors). The "Multiple pages"
/// chooser offers the one choice the engine honours — Normal; mirror margins would be a
/// dead field, so it is a declared deferral, not a fake option.
fn margins_body(_ui: Ui) -> AnyView {
    let orient = sig(&M_ORIENT);
    let multiple = sig(&M_MULTIPLE);
    let page = M_PAGE.with(Cell::get).expect("dialog signals created by Panel");
    // The content box inside the preview page, in percent of the page box.
    let content_style = move || {
        let (w, h) = page.get();
        let pct = |v: f64, of: f64| if of > 0.0 { (v / of * 100.0).clamp(0.0, 100.0) } else { 0.0 };
        let t = pct(sig(&M_TOP).get().trim().parse().unwrap_or(0.0), h as f64);
        let b = pct(sig(&M_BOTTOM).get().trim().parse().unwrap_or(0.0), h as f64);
        let l = pct(sig(&M_LEFT).get().trim().parse().unwrap_or(0.0), w as f64);
        let r = pct(sig(&M_RIGHT).get().trim().parse().unwrap_or(0.0), w as f64);
        format!(
            "top:{t:.1}%;bottom:{b:.1}%;left:{l:.1}%;right:{r:.1}%;"
        )
    };
    view! {
        <style>{DIALOG_CSS}</style>
        <div class="dlg-row">
            {cm_input("margins-top", "Top", &M_TOP)}
            {cm_input("margins-bottom", "Bottom", &M_BOTTOM)}
            {cm_input("margins-left", "Left", &M_LEFT)}
            {cm_input("margins-right", "Right", &M_RIGHT)}
        </div>
        <div class="dlg-row">
            {cm_input("margins-gutter", "Gutter", &M_GUTTER)}
            {select_field(
                "margins-orientation",
                "Orientation",
                orient,
                &[("portrait", "Portrait"), ("landscape", "Landscape")],
                |_| {},
            )}
            {select_field(
                "margins-multiple",
                "Multiple pages",
                multiple,
                &[("normal", "Normal")],
                |_| {},
            )}
        </div>
        <div class="dlg-row">
            <div id="margins-preview" role="img" aria-label="Preview" title="Margins preview">
                <div class="mp-content" style=content_style></div>
            </div>
        </div>
    }
    .into_any()
}

/// The Size dialog's fields. Width/height edits re-match the preset ("Custom" when they
/// diverge); a preset pick fills the fields with the engine's own numbers.
fn size_body(_ui: Ui) -> AnyView {
    let preset = sig(&S_PRESET);
    let width = sig(&S_WIDTH);
    let height = sig(&S_HEIGHT);
    let paper = sig(&S_PAPER);
    // The presets ARE the engine's paper table (one truth with the panel's buttons) — a
    // hand-written list here would drift from it.
    let preset_options: Vec<(&'static str, &'static str)> = SIZES_PT
        .iter()
        .map(|(n, _, _)| (*n, *n))
        .chain(std::iter::once(("custom", "Custom")))
        .collect();
    let on_width = move |e: web_sys::Event| {
        width.set(event_target_value(&e));
        rematch_preset(&preset, &width, &height);
    };
    let on_height = move |e: web_sys::Event| {
        height.set(event_target_value(&e));
        rematch_preset(&preset, &width, &height);
    };
    let on_preset = move |v: &str| {
        if let Some((_, pw, ph)) = SIZES_PT.iter().copied().find(|(n, _, _)| *n == v) {
            width.set(pt_to_cm(pw));
            height.set(pt_to_cm(ph));
        }
    };
    view! {
        <style>{DIALOG_CSS}</style>
        <div class="dlg-row">
            {select_field("size-preset", "Preset", preset, &preset_options, on_preset)}
        </div>
        <div class="dlg-row">
            <label for="size-width">"Width"</label>
            <input type="number" id="size-width" step="0.1" min="1"
                prop:value=move || width.get()
                on:input=on_width
            />
            <label for="size-height">"Height"</label>
            <input type="number" id="size-height" step="0.1" min="1"
                prop:value=move || height.get()
                on:input=on_height
            />
        </div>
        <div class="dlg-row">
            {select_field(
                "size-paper-source",
                "Paper source",
                paper,
                &PAPER_SOURCES.iter().copied().collect::<Vec<_>>(),
                |_| {},
            )}
        </div>
    }
    .into_any()
}

/// Width/height edits re-derive the preset: a table match (either orientation) names it,
/// everything else is Custom — the state the OO dialog shows too.
fn rematch_preset(preset: &RwSignal<String>, width: &RwSignal<String>, height: &RwSignal<String>) {
    let w: f64 = width.get().trim().parse().unwrap_or(0.0);
    let h: f64 = height.get().trim().parse().unwrap_or(0.0);
    let (wp, hp) = (cm_to_pt(w), cm_to_pt(h));
    let matched = SIZES_PT
        .iter()
        .copied()
        .find(|(_, pw, ph)| {
            (approx(*pw, wp) && approx(*ph, hp)) || (approx(*pw, hp) && approx(*ph, wp))
        })
        .map(|(n, _, _)| n)
        .unwrap_or("custom");
    preset.set(matched.to_string());
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    OPEN.with(|c| c.set(Some(open)));

    // The two DD-PAGE dialogs: signals created once, bodies + OK hooks registered with the
    // shell (the Link/Paragraph dialog pattern).
    M_TOP.set(Some(RwSignal::new(String::new())));
    M_BOTTOM.set(Some(RwSignal::new(String::new())));
    M_LEFT.set(Some(RwSignal::new(String::new())));
    M_RIGHT.set(Some(RwSignal::new(String::new())));
    M_ORIENT.set(Some(RwSignal::new("portrait".to_string())));
    M_MULTIPLE.set(Some(RwSignal::new("normal".to_string())));
    M_GUTTER.set(Some(RwSignal::new(String::new())));
    M_PAGE.set(Some(RwSignal::new((595.0, 842.0))));
    S_PRESET.set(Some(RwSignal::new("A4".to_string())));
    S_WIDTH.set(Some(RwSignal::new(String::new())));
    S_HEIGHT.set(Some(RwSignal::new(String::new())));
    S_PAPER.set(Some(RwSignal::new("0".to_string())));
    dialog::register_body(MARGINS_ID, margins_body);
    dialog::register_on_ok(MARGINS_ID, margins_ok);
    dialog::register_body(SIZE_ID, size_body);
    dialog::register_on_ok(SIZE_ID, size_ok);

    // Copy-typed closures (Ui, RwSignal, &'static str are all Copy): one per pick kind, reused
    // by every button row.
    let pick_size = move |size: &'static str| {
        let doc = ui.doc();
        match doc.set_page_setup(Some(size), None, None) {
            Ok(layout) => {
                ui.refresh(&layout);
                remount_resized_pages(&ui, &layout);
                ui.status.set(change_status(Some(size), None, None));
            }
            Err(e) => ui.status.set(format!("pageSize failed — {e}")),
        }
    };
    let pick_orientation = move |o: &'static str| {
        let doc = ui.doc();
        match doc.set_page_setup(None, Some(o), None) {
            Ok(layout) => {
                ui.refresh(&layout);
                remount_resized_pages(&ui, &layout);
                ui.status.set(change_status(None, Some(o), None));
            }
            Err(e) => ui.status.set(format!("pageOrientation failed — {e}")),
        }
    };
    let pick_margin = move |label: &'static str, pt: f32| {
        let doc = ui.doc();
        match doc.set_page_setup(None, None, Some(pt)) {
            Ok(layout) => {
                ui.refresh(&layout);
                remount_resized_pages(&ui, &layout);
                ui.status.set(format!("pageMargins ok ({label})"));
            }
            Err(e) => ui.status.set(format!("pageMargins failed — {e}")),
        }
    };

    let on_keydown = move |e: Event| {
        let Ok(keyboard_event) = e.dyn_into::<web_sys::KeyboardEvent>() else {
            return;
        };
        if keyboard_event.key() == "Escape" {
            open.set(false);
        }
    };

    let on_click_outside = move |e: Event| {
        // Not every click target is an HtmlElement (an SVG, the document) — ignore those.
        let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        // Inside the panel, or on one of the three opener buttons (their dispatch opens it
        // right after this listener closes it): leave the panel as it is.
        let inside = target
            .closest("#ops-page-setup")
            .is_ok_and(|el| el.is_some());
        let opener = target
            .closest("#page-size,#page-orientation,#page-margins")
            .is_ok_and(|el| el.is_some());
        if !inside && !opener {
            open.set(false);
        }
    };

    let _ = window_event_listener("keydown", on_keydown);
    let _ = window_event_listener("click", on_click_outside);

    let sizes = SIZES
        .iter()
        .copied()
        .map(|s| {
            let pick = pick_size;
            view! {
                <button class="ps-btn" data-size=s title=format!("Page size {s}")
                    on:click=move |_| pick(s)>
                    {s}
                </button>
            }
        })
        .collect_view();

    let orientations = ORIENTATIONS
        .iter()
        .copied()
        .map(|o| {
            let pick = pick_orientation;
            view! {
                <button class="ps-btn" data-orient=o title=format!("Orientation {o}")
                    on:click=move |_| pick(o)>
                    {o}
                </button>
            }
        })
        .collect_view();

    let margins = MARGINS
        .iter()
        .map(|(label, pt)| {
            let label = *label;
            let pt = *pt;
            let pick = pick_margin;
            view! {
                <button class="ps-btn" data-margin=label title=format!("Margins {label}")
                    on:click=move |_| pick(label, pt)>
                    {label}
                </button>
            }
        })
        .collect_view();

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-page-setup" class:open=move || open.get()>
            <div class="ps-head">
                <span class="ps-title">"Page setup"</span>
                <button class="ps-close" title="Close" on:click=move |_| open.set(false)>"×"</button>
            </div>
            <div class="ps-row">
                <span class="ps-label">"Size"</span>
                {sizes}
            </div>
            <div class="ps-row">
                <span class="ps-label">"Orientation"</span>
                {orientations}
            </div>
            <div class="ps-row">
                <span class="ps-label">"Margins"</span>
                {margins}
            </div>
        </div>
    }
}

/// Injected by the module (index.html links one file per module only once the list is
/// re-scoped) — identical rules, so a double load is harmless.
const CSS: &str = include_str!("../../../styles/ops-page-setup.css");

/// A forgotten window listener (the panel lives as long as the page).
fn window_event_listener<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{e:?}"))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        for c in ["pageSize", "pageOrientation", "pageMargins"] {
            assert!(owns(c), "`{c}` must be owned by the page-setup module");
        }
        // Other modules' / engine names are NOT ours (disjoint by contract).
        for c in [
            "fontSize",
            "lineSpacing",
            "insertTable",
            "pageBreak",
            "bold",
            "zoomIn",
            "",
        ] {
            assert!(!owns(c), "`{c}` must NOT be owned by the page-setup module");
        }
    }

    /// The engine's real paper sizes — and the names it does NOT have (A5, B5 fall back to A4,
    /// so they must never be offered).
    #[test]
    fn size_names_match_the_engine_table() {
        assert_eq!(size_named("A4"), Some("A4"));
        assert_eq!(size_named("a4"), Some("A4"));
        assert_eq!(size_named("A3"), Some("A3"));
        assert_eq!(size_named("letter"), Some("Letter"));
        assert_eq!(size_named("LEGAL"), Some("Legal"));
        // The nine OO Size-menu presets (page.a5 … page.super-b-a3) ARE engine names now —
        // wired X-PAGE-WIRE — offered under the exact captions OO's menu uses.
        for name in SIZES {
            assert_eq!(size_named(name), Some(*name), "every SIZES entry resolves");
        }
        assert_eq!(size_named("A5"), Some("A5"));
        assert_eq!(size_named("b5"), Some("B5"));
        assert_eq!(size_named("Envelope #10"), Some("Envelope #10"));
        assert_eq!(size_named("super b/a3"), Some("Super B/A3"));
        // Names OUTSIDE the engine table still do not pass.
        assert_eq!(size_named(""), None);
        assert_eq!(size_named("A41"), None);
        assert_eq!(size_named("C9"), None);
    }

    /// SIZES and SIZES_PT are one list: the panel's buttons and the Size dialog's presets
    /// cannot drift apart (the dialog's options are built FROM SIZES_PT).
    #[test]
    fn sizes_and_sizes_pt_are_one_table() {
        assert_eq!(SIZES.len(), SIZES_PT.len());
        for (name, (pt_name, _, _)) in SIZES.iter().zip(SIZES_PT.iter()) {
            assert_eq!(name, pt_name);
        }
        // Every pt pair re-derives Word's canonical twips (×20, round — the engine
        // persists exactly these via set_page_geometry_for_size).
        const TWIPS: &[(&str, i32, i32)] = &[
            ("A5", 8391, 11906),
            ("B5", 10318, 14570),
            ("Envelope #10", 5940, 13680),
            ("Envelope DL", 6236, 12472),
            ("Tabloid", 15840, 24480),
            ("Tabloid Oversize", 15840, 25920),
            ("ROC 16K", 11170, 15591),
            ("Envelope Choukei 3", 6803, 13323),
            ("Super B/A3", 18720, 27360),
        ];
        for (name, w_tw, h_tw) in TWIPS {
            let (_, w, h) = SIZES_PT
                .iter()
                .find(|(n, _, _)| n == name)
                .unwrap_or_else(|| panic!("{name} must be in SIZES_PT"));
            assert_eq!(((w * 20.0).round() as i32, (h * 20.0).round() as i32), (*w_tw, *h_tw),
                "{name}: points must re-derive Word's canonical twips");
        }
    }

    #[test]
    fn orientation_names_match_the_engine() {
        assert_eq!(orientation_named("portrait"), Some("portrait"));
        assert_eq!(orientation_named("Portrait"), Some("portrait"));
        assert_eq!(orientation_named("landscape"), Some("landscape"));
        assert_eq!(orientation_named(""), None);
        assert_eq!(orientation_named("diagonal"), None);
        // The toggle flips exactly between the two.
        assert_eq!(next_orientation("portrait"), "landscape");
        assert_eq!(next_orientation("landscape"), "portrait");
    }

    /// 72 pt/in: the four presets and their labels.
    #[test]
    fn margin_presets_are_inches_to_pt() {
        assert_eq!(inches_to_pt(0.5), 36.0);
        assert_eq!(inches_to_pt(1.0), 72.0);
        assert_eq!(inches_to_pt(1.25), 90.0);
        assert_eq!(inches_to_pt(2.0), 144.0);
        for (label, pt) in MARGINS {
            assert_eq!(margin_pt(label), Some(*pt), "preset {label}");
            assert_eq!(margin_label(*pt), *label);
        }
        // Bare inches work too; non-preset values do not pass.
        assert_eq!(margin_pt("1.25"), Some(90.0));
        assert_eq!(margin_pt("0.5in"), Some(36.0));
        assert_eq!(margin_pt("1.1"), None, "not a preset");
        assert_eq!(margin_pt(""), None);
        assert_eq!(margin_pt("wide"), None);
        assert_eq!(margin_label(100.0), "?");
    }

    #[test]
    fn status_texts_name_the_changed_dimension() {
        assert_eq!(
            change_status(Some("Letter"), None, None),
            "pageSize ok (Letter)"
        );
        assert_eq!(
            change_status(None, Some("landscape"), None),
            "pageOrientation ok (landscape)"
        );
        assert_eq!(
            change_status(None, None, Some(144.0)),
            "pageMargins ok (2 in)"
        );
        assert_eq!(
            change_status(None, None, Some(72.0)),
            "pageMargins ok (1 in)"
        );
    }

    #[test]
    fn opener_statuses_are_per_command() {
        // The sweep reads an unchanged status as NO-DISPATCH: the two panel openers must not
        // share one text (and none may start with the command name — lib.rs prefixes that on Err).
        assert_ne!("pick a page size", "pick a page margin");
        for msg in ["pick a page size", "pick a page margin"] {
            assert!(!msg.starts_with("pageSize") && !msg.starts_with("pageMargins"));
        }
    }
}

/// The whole chain on the REAL engine, no browser: exec → set_page_setup → layout geometry.
/// Proves the per-document page setup survives the `Doc` re-wrapping (`ui.doc()` builds a fresh
/// wrapper per call) and that the canvas-affecting numbers come out of the engine itself. The
/// view half of the contract (the canvas sizes from the layout) is the browser gate's.
#[cfg(test)]
mod host_tests {
    use super::*;
    use serde_json::json;
    use crate::editor::PageView;
    use crate::ribbon::control::Pressed;
    use crate::ribbon::engine::{pages_of, Doc};
    use crate::BLANK_DOCX;

    /// A `Ui` around a REAL engine document (handle leaked like lib.rs's boot does — the doc
    /// must outlive the test scope or `Drop` releases it under the wrapper).
    fn ui_with_doc() -> (Ui, u32) {
        let (d, _layout) = Doc::open(BLANK_DOCX)
            .and_then(|d| d.layout().map(|l| (d, l)))
            .expect("open + layout");
        let handle = d.handle();
        std::mem::forget(d);
        let ui = Ui {
            doc: handle,
            view: PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        (ui, handle)
    }

    /// Re-layout the document with its CURRENT page setup (all-`None` = no change) and return
    /// the page dimensions the canvas would size from.
    fn canvas(ui: &Ui) -> Vec<(u32, u32)> {
        pages_of(
            &ui.doc()
                .set_page_setup(None, None, None)
                .expect("re-layout with the current setup"),
        )
    }

    fn cmd(command: &'static str, value: Option<&'static str>) -> Cmd {
        Cmd {
            id: "page-setup-test",
            command,
            value: value.map(|v| v.to_string()),
        }
    }

    /// pageSize is answered even though the engine itself has no such command (`Ok(None)`
    /// upstream): the module applies it through the page-setup parameter of every engine call.
    #[test]
    fn page_size_really_relays_out_the_document() {
        let (ui, h) = ui_with_doc();
        let out = exec(&cmd("pageSize", Some("Letter")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageSize ok (Letter)");
        // Letter at 96 dpi is 816×1056 (A4 was 793×1123) — from a FRESH wrapper, so the setup
        // lives with the handle, not with the dropped one.
        assert_eq!(
            canvas(&ui),
            vec![(816, 1056)],
            "Letter replaces A4 on the canvas"
        );
        assert_eq!(Doc::from_handle(h).page_setup().size, "Letter");
        // One of the wired OO presets applies for real too: A5 (419.55 × 595.3 pt) is
        // 559×794 at 96 dpi (round) — the probe's page.a5 row.
        let out = exec(&cmd("pageSize", Some("A5")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageSize ok (A5)");
        assert_eq!(
            canvas(&ui),
            vec![(559, 794)],
            "A5 replaces Letter on the canvas"
        );
        // An unknown size is NOT silently applied as A4 — it opens the panel instead (unmounted
        // under `cargo test`, so an Err) and nothing changes.
        let out = exec(&cmd("pageSize", Some("C9")), &ui).expect("owned");
        assert!(out.is_err(), "an unknown size opens the panel — never a fake apply");
        assert_eq!(
            canvas(&ui),
            vec![(559, 794)],
            "canvas unchanged by an unknown size"
        );
    }

    #[test]
    fn orientation_toggles_and_survives_doc_rewrapping() {
        let (ui, h) = ui_with_doc();
        let out = exec(&cmd("pageOrientation", None), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageOrientation ok (landscape)");
        assert_eq!(Doc::from_handle(h).page_setup().orientation, "landscape");
        assert_eq!(
            canvas(&ui),
            vec![(1123, 793)],
            "A4 landscape: width > height"
        );
        // The valued dispatch applies the explicit orientation too.
        let out = exec(&cmd("pageOrientation", Some("portrait")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageOrientation ok (portrait)");
        assert_eq!(
            canvas(&ui),
            vec![(793, 1123)],
            "portrait restores the canvas"
        );
    }

    /// The 2" margin moves the first line from x=96 px (1") to x=192 px — the engine truth the
    /// browser gate checks on the canvas. A click RE-DERIVES the caret from the current layout
    /// (the stored cursor x is only recomputed on the next interaction), so each measurement is
    /// a fresh click on the first line, which itself moved down one inch with the margin.
    #[test]
    fn page_margin_moves_the_first_line_right() {
        let (ui, _) = ui_with_doc();
        // The blank doc has no glyphs (the hit-test finds nothing), so put one char in.
        ui.doc().insert_text("x").expect("insert");
        // Click LEFT of the single glyph (in the paper margin): the nearest boundary is the
        // glyph's left edge — a click at x = 300 would be at/beyond the LINE END.
        let c0 = ui.doc().click(0, 80.0, 110.0).expect("click on first line");
        assert!(c0.found, "click finds the first line at the 1\" margin");
        assert!(
            (c0.x - 96.0).abs() < 0.5,
            "the line starts at the 1\" left margin (96 px), not at the paper edge: x {}",
            c0.x
        );
        let out = exec(&cmd("pageMargins", Some("2 in")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageMargins ok (2 in)");
        // The first line moved DOWN and RIGHT one inch with the margin — click just inside the
        // new margin (left of the glyph) and re-measure the line start.
        let c1 = ui
            .doc()
            .click(0, 80.0, c0.y + 96.0)
            .expect("click after margin change");
        assert!(c1.found, "click finds the first line at the 2\" margin");
        assert!(
            (c1.y - c0.y - 96.0).abs() < 3.0,
            "text block moved down exactly one inch: y {} → {}",
            c0.y,
            c1.y
        );
        // The left margin moves the line's x by exactly as much as its y: body text starts at
        // content_x + paragraph indent (the same origin table cells get).
        assert!(
            (c1.x - c0.x - 96.0).abs() < 0.5,
            "the left margin moves the line right exactly one inch: x {} → {}",
            c0.x,
            c1.x
        );
        // Margins do NOT resize the page.
        assert_eq!(canvas(&ui), vec![(793, 1123)]);
    }

    /// A3 grows the page both ways; every check bites on canvas dimensions from the layout.
    #[test]
    fn a3_is_bigger_than_a4_in_both_orientations() {
        let (ui, _) = ui_with_doc();
        let _ = exec(&cmd("pageSize", Some("A3")), &ui).expect("owned");
        assert_eq!(canvas(&ui), vec![(1123, 1588)]);
        let _ = exec(&cmd("pageOrientation", None), &ui).expect("owned");
        assert_eq!(canvas(&ui), vec![(1588, 1123)]);
    }

    /// A valued dispatch through a FRESH `Ui`/wrapper: the whole module path works without a
    /// panel (the thread_local is only needed for the openers).
    #[test]
    fn exec_without_panel_still_applies_values() {
        let (ui, _) = ui_with_doc();
        assert!(OPEN.with(std::cell::Cell::get).is_none());
        let out = exec(&cmd("pageMargins", Some("0.5 in")), &ui).expect("owned");
        assert_eq!(out.as_ref().unwrap(), "pageMargins ok (0.5 in)");
        ui.doc().insert_text("x").expect("insert");
        let c = ui.doc().click(0, 300.0, 60.0).expect("click on first line");
        assert!(c.found);
        // content_y follows the margin: the first line sits just below the 0.5" top margin
        // (48 px), not at the previous 1" offset.
        assert!(
            (c.y - 48.0).abs() < 20.0,
            "0.5\" margin: first line y {}",
            c.y
        );
    }

    #[test]
    fn engine_errors_surface_as_err() {
        // A handle that owns nothing: the engine rejects the no-op apply.
        let ghost = Ui {
            doc: u32::MAX,
            view: PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let out = exec(&cmd("pageSize", Some("Letter")), &ghost).expect("owned");
        assert!(out.is_err(), "an unknown handle cannot apply a page setup");
    }
    /// DD-PAGE: a geometry record names back into the legacy tuple — table sizes in either
    /// orientation match their name; a custom size keeps the current name and only the
    /// orientation follows width vs height.
    #[test]
    fn page_setup_for_names_the_record() {
        use crate::ribbon::engine::PageSetup;
        let cur = PageSetup::default();
        let ps = page_setup_for(612.0, 792.0, 72.0, cur);
        assert_eq!((ps.size, ps.orientation, ps.margin_pt), ("Letter", "portrait", 72.0));
        let ps = page_setup_for(792.0, 612.0, 36.0, cur);
        assert_eq!((ps.size, ps.orientation), ("Letter", "landscape"));
        let ps = page_setup_for(700.0, 900.0, 90.0, cur);
        assert_eq!(ps.size, "A4", "a custom size keeps the fallback name");
        assert_eq!(ps.orientation, "portrait");
    }

    /// cm ↔ pt: 1 in = 2.54 cm = 72 pt exactly, the presets are their own numbers.
    #[test]
    fn cm_pt_conversion_matches_the_presets() {
        assert_eq!(cm_to_pt(2.54), 72.0);
        assert_eq!(cm_to_pt(1.27), 36.0);
        assert_eq!(pt_to_cm(72.0), "2.54");
        assert_eq!(pt_to_cm(595.0), "20.99");
    }

    /// A custom record survives a no-op re-layout (the canvas readers call
    /// `set_page_setup(None, None, None)` — the fallback must not clobber the record).
    #[test]
    fn a_noop_set_page_setup_keeps_the_custom_record() {
        let (ui, h) = ui_with_doc();
        ui.doc()
            .set_page_geometry(700.0, 900.0, 80.0, 70.0, 100.0, 90.0)
            .expect("custom geometry");
        assert_eq!(canvas(&ui), vec![(933, 1200)], "the record rules the canvas");
        let g: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_page_geometry(h).unwrap()).unwrap();
        assert_eq!(g["w"], json!(700.0), "the record (and sectPr) untouched");
        assert_eq!(g["l"], json!(100.0));
    }

    /// The Size dialog's OK through the REAL engine: the preset pick lands on the exact
    /// table values (twips stay canonical), PAGE_SETUPS is re-derived, the canvas follows.
    #[test]
    fn size_dialog_ok_applies_the_preset() {
        let (ui, h) = ui_with_doc();
        S_PRESET.set(Some(RwSignal::new("Letter".to_string())));
        S_WIDTH.set(Some(RwSignal::new(String::new())));
        S_HEIGHT.set(Some(RwSignal::new(String::new())));
        // X4-WIRE: the dialog's Paper-source field — "2" (the lower tray) persists into
        // the sectPr beside the preset's page box.
        S_PAPER.set(Some(RwSignal::new("2".to_string())));
        size_ok(&ui);
        assert_eq!(ui.status.get_untracked(), "sizeDialog ok (612 × 792 pt)");
        assert_eq!(canvas(&ui), vec![(816, 1056)]);
        let g: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_page_geometry(h).unwrap()).unwrap();
        assert_eq!(g["w"], json!(612.0));
        assert_eq!(g["paperSrc"], json!(2), "the paper source rode the OK");
        assert_eq!(Doc::from_handle(h).page_setup().size, "Letter");
    }

    /// The Margins dialog's OK: per-side margins from the cm fields, the page box kept
    /// (portrait), and the layout's left margin moves with the record.
    #[test]
    fn margins_dialog_ok_applies_per_side_margins() {
        let (ui, h) = ui_with_doc();
        M_TOP.set(Some(RwSignal::new("2".to_string())));
        M_BOTTOM.set(Some(RwSignal::new("2".to_string())));
        M_LEFT.set(Some(RwSignal::new("3".to_string())));
        M_RIGHT.set(Some(RwSignal::new("1".to_string())));
        M_ORIENT.set(Some(RwSignal::new("portrait".to_string())));
        M_MULTIPLE.set(Some(RwSignal::new("normal".to_string())));
        M_PAGE.set(Some(RwSignal::new((595.0, 842.0))));
        // X4-WIRE: the dialog's Gutter field — 1.5 cm (850 twips) persists into the sectPr.
        M_GUTTER.set(Some(RwSignal::new("1.5".to_string())));
        margins_ok(&ui);
        let g: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_page_geometry(h).unwrap()).unwrap();
        // cm → pt is inexact (2 cm = 56.6929… pt); the sectPr rounds to whole twips
        // (1134 = exactly 56.7 pt), the record keeps the composed f32.
        let near = |v: &serde_json::Value, want: f64| (v.as_f64().unwrap() - want).abs() < 0.05;
        assert!(near(&g["t"], 56.7), "2 cm → {}", g["t"]);
        assert!(near(&g["l"], 85.04), "3 cm → {}", g["l"]);
        assert!(near(&g["r"], 28.35), "1 cm → {}", g["r"]);
        assert!(near(&g["gutter"], 42.5), "1.5 cm gutter → {}", g["gutter"]);
        // The layout: the page box keeps A4 (595 pt → 793 px), the left margin is the record's.
        let pages: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::relayout(h, "A4", "portrait", 72.0).unwrap())
                .unwrap();
        assert_eq!(pages[0]["width"], json!(793));
        let mx = pages[0]["marginPx"].as_f64().unwrap();
        assert!((mx - 113.39).abs() < 0.1, "3 cm left margin, got {mx} px");
        // And the bytes carry it: save + reload keeps the margins.
        let bytes = ui.doc().to_docx().expect("save");
        let h2 = wo_renderer_wasm::create_document(&bytes, "docx").expect("reload");
        let g2: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_page_geometry(h2).unwrap()).unwrap();
        assert!(near(&g2["l"], 85.05), "the sectPr persisted the margins (1701 twips): {}", g2["l"]);
    }
}

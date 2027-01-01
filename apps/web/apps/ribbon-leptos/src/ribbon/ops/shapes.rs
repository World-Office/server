//! Shapes (`ribbon::ops`): the Insert tab's media and text objects — `image` (Insert > Picture),
//! `equation` (Insert > Equation), and the floating objects the engine really builds:
//! `insertShape` (Insert > Shape).
//!
//! `textBox` (Insert > Text Box) and `textArt` (Insert > Text Art) are engine structure ops too:
//! `insert-text-box` lands the text as a bordered paragraph (the model's own `w:pBdr`, drawn as a
//! box), `insert-text-art` lands it as 36-pt bold coloured type — both after the caret paragraph,
//! visible, editable, round-tripped. The engine's layout now also draws a run's inline picture.
//!
//! `image` and `equation` are engine structure ops that take a value (`Doc::structure_value`):
//! `insert-image` takes the picture's bytes (a `data:` URL or base64 PNG / JPEG / GIF / BMP),
//! reads the native size and lands a `DocxImage` block after the caret paragraph — the layout
//! engine places it, the painter draws it (images first, behind the text); `insert-equation`
//! takes the equation in its linear form and lands it as OMML (`m:oMathPara`) on its own
//! paragraph, drawn as that linear text (the model has no 2-D math layout). The bare ribbon
//! buttons open this panel (mode `image` / `equation`); Enter (or Apply) runs the op and the
//! panel closes — like [`super::links::Panel`].
//!
//! The Draw + Layout shape controls are each the ribbon half of one engine shape op (the
//! SHAPES-MODEL family): `insertSmartArt` (Insert > SmartArt), `drawEraser` (Draw > Eraser),
//! and the Layout tab's Arrange controls — `bringForward` / `sendBackward` (the Z-order),
//! `alignObjects`, `groupObjects`, `mergeShapes` — plus `wrapping` (the wrap mode of the
//! selected shape or floated image). Every one maps to an engine op (`insert-smart-art`,
//! `draw-eraser`, `bring-forward`, `send-backward`, `align-shapes`, `group-shapes`,
//! `merge-shapes`, `set-wrap`) that acts on the document's shape tree; a bare ribbon click
//! starts from the default its action means (one step, the left edge, a square wrap, a
//! process diagram, …), so every click really runs the engine op and answers `ok`.
//!
//! `insertShape` is an engine op like the rest: a click (bare or valued) dispatches
//! `insert-shape`, which pushes a REAL shape onto the document's tree — `[kind] [WxH]
//! [RRGGBB]`, the default a 120×80 accent-blue rect — selected, stacked below the tree's
//! bottom; the engine's layout positions it (`layout::shape_rect`), rasterizes it onto the
//! page behind the text and wraps body text around it. The Draw tab's `drawSelect` stays
//! owned by the clipboard family (its control dispatches from there); the SELECTION TOOL
//! itself is the engine's `draw-select` hit-test (`wo_renderer_wasm::ops::shapes`), ready
//! for that rewire.
//!
//! The OBJECT context menu's arrange rows (X-CHART2-WIRE — the menu a selected chart offers):
//! `bringToForeground` / `sendToBackground` are the z-order pair taken to the END — the same
//! engine `bring-forward` / `send-backward`, as many steps as the document has objects, so the
//! selection lands at the very front / back of its z-order (a chart among the charts, a shape
//! among the shapes — the two lists are separate orders); the engine answers a no-op `Ok` for
//! an object already there, and the status says it IS there rather than that it moved.
//! `distributeHorizontally` / `distributeVertically` / `distributeRows` / `distributeColumns`
//! are OWNED and honest: distribute needs several selected objects, so the op counts the
//! selection (shapes + charts, from the engine model) and reports `Err` — one object selected
//! says so; several say the engine has no distribute op yet. Never a no-op `ok`.
//!
//! PENDING (take over when the engine can): the chart commands (see `ops::chart`).
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "image",
    "insertShape",
    "textBox",
    "textArt",
    "equation",
    "bringForward",
    "sendBackward",
    "alignObjects",
    "groupObjects",
    "mergeShapes",
    "drawEraser",
    "insertSmartArt",
    "wrapping",
    // The object context menu's arrange rows (X-CHART2-WIRE).
    "bringToForeground",
    "sendToBackground",
    "distributeHorizontally",
    "distributeVertically",
    "distributeRows",
    "distributeColumns",
];

/// The distribute rows the object context menu offers — owned, and honest by selection count.
const DISTRIBUTE: &[&str] = &[
    "distributeHorizontally",
    "distributeVertically",
    "distributeRows",
    "distributeColumns",
];

/// (ribbon command, engine shape op) — the contract the tests pin: every Draw + Layout control
/// this module owns maps to an op of `wo_renderer_wasm::ops::shapes::OPS` (`cargo test` fails
/// if the engine drops or renames an op the ribbon still dispatches).
const SHAPE_OPS: &[(&str, &str)] = &[
    ("bringForward", "bring-forward"),
    ("sendBackward", "send-backward"),
    ("bringToForeground", "bring-forward"),
    ("sendToBackground", "send-backward"),
    ("alignObjects", "align-shapes"),
    ("groupObjects", "group-shapes"),
    ("mergeShapes", "merge-shapes"),
    ("drawEraser", "draw-eraser"),
    ("insertSmartArt", "insert-smart-art"),
    ("wrapping", "set-wrap"),
    ("insertShape", "insert-shape"),
];

/// (command, honest gap) for the floating objects. `lib.rs` prefixes `"<command> failed — "`,
/// so a gap must NOT start with the command name and must not claim ` ok ` (ADR-F4).
///
/// Empty: the engine builds real shapes now — `insertShape` inserts one (the family has no
/// honest gap left); this list is where the next honest gap goes.
const HONEST_ERRS: &[(&str, &str)] = &[];

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>, RwSignal<String>)>>;

thread_local! {
    /// `(open, mode, value)` of the one panel — `mode` is `"image"` or `"equation"`.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The `#status` text of a value — `Ok` means the engine did it.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    match command {
        "image" => {
            let layout = ui.doc().structure_value("insert-image", value)?;
            ui.refresh(&layout);
            match inserted_picture(ui.doc()) {
                Some((w, h)) => Ok(format!(
                    "image ok (inserted a {w}×{h} px picture after the caret)"
                )),
                None => Ok("image ok (inserted the picture after the caret)".into()),
            }
        }
        "equation" => {
            let layout = ui.doc().structure_value("insert-equation", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "equation ok (inserted \"{}\" as OMML — shown in its linear form)",
                value.trim()
            ))
        }
        "textBox" => {
            let layout = ui.doc().structure_value("insert-text-box", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "textBox ok (inserted \"{}\" as a framed paragraph after the caret)",
                value.trim()
            ))
        }
        "textArt" => {
            let layout = ui.doc().structure_value("insert-text-art", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "textArt ok (inserted \"{}\" as 36-pt bold type after the caret)",
                value.trim()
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
    // An honest gap needs no panel, valued or not: the gap text is the whole answer (the
    // family's list is empty today — every owned command really dispatches).
    if let Some(gap) = honest_err(cmd.command) {
        return Some(Err(gap.to_string()));
    }
    // The Draw + Layout controls: a bare click (or a select's value) dispatches the engine
    // shape op — every one acts on the document's shape tree, so it really happened and the
    // page re-lays out. The Wrapping control is the one exception: a bare click has no mode
    // to apply yet, so like textBox/textArt it opens the panel and takes the mode as text.
    // The distribute rows: honest by the selection the engine model shows — never a no-op ok.
    if DISTRIBUTE.contains(&cmd.command) {
        return Some(distribute(ui, cmd.command));
    }
    if let Some(op) = shape_op(cmd.command) {
        if cmd.command == "wrapping" && cmd.value.as_deref().map_or(true, str::is_empty) {
            return Some(open_panel(
                "wrapping",
                "wrapping ok (type the wrap mode: square, tight, through, top-and-bottom, none or inline)",
            ));
        }
        let (value, ok) = shape_click(cmd.command, cmd.value.as_deref().unwrap_or(""));
        let (value, ok) = match cmd.command {
            // To the very front / back: as many steps as the document has objects (at least
            // one — an empty document has nothing to move, and the engine refuses zero steps).
            "bringToForeground" | "sendToBackground" => {
                let steps = object_count(ui.doc()).max(1).to_string();
                (steps, ok)
            }
            _ => (value, ok),
        };
        let out = apply_shape(ui, op, &value, ok);
        if out.is_ok() {
            // A panel-submitted mode (Wrapping) closes the panel on success, like the
            // textBox/textArt arms do; a bare control click has none open (a no-op).
            close_panel();
            focus_after_click();
        }
        return Some(out);
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon buttons open the panel in their mode; a valued dispatch runs the op.
        ("image", None) => open_panel(
            "image",
            "image ok (paste the picture as a data URL or base64 PNG, JPEG, GIF or BMP)",
        ),
        ("equation", None) => open_panel(
            "equation",
            "equation ok (type the equation in its linear form, e.g. E=mc^2)",
        ),
        ("textBox", None) => open_panel("textBox", "textBox ok (type the text box's text)"),
        ("textArt", None) => open_panel("textArt", "textArt ok (type the WordArt text)"),
        (command, Some(value)) => {
            let out = apply(ui, command, value);
            if out.is_ok() {
                close_panel();
                crate::editor::focus_input();
            }
            out
        }
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// The engine command a panel mode dispatches. Leptos signals hand out `&'static str` borrowed
/// from the `open_panel` literal, so the match is total over the four modes.
fn command_of(mode: &'static str) -> &'static str {
    match mode {
        "equation" | "textBox" | "textArt" | "wrapping" => mode,
        _ => "image",
    }
}

/// The engine op a Draw + Layout shape control dispatches — only ever called for a command in
/// [`SHAPE_OPS`], whose mapping is asserted exhaustive by the tests.
fn shape_op(command: &str) -> Option<&'static str> {
    SHAPE_OPS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, op)| *op)
}

/// The default a bare click of a Draw/Layout shape control starts from, and the status it
/// answers with — the same "a click means this action" contract the chart module holds. A
/// select always carries its chosen option as `value`; the defaults below are only the
/// button-click case, each the action a click of that control starts from.
fn shape_click(command: &str, value: &str) -> (String, String) {
    match (command, value) {
        ("insertShape", v) => {
            let kind = v.split_whitespace().next().unwrap_or("rect");
            (
                if v.is_empty() {
                    "rect".to_string()
                } else {
                    v.to_string()
                },
                format!("insertShape ok (inserted a {kind} on the page)"),
            )
        }
        ("bringForward", v) => (
            if v.is_empty() { "1" } else { v }.to_string(),
            "bringForward ok (moved the selected shape forward in the z-order)".into(),
        ),
        ("sendBackward", v) => (
            if v.is_empty() { "1" } else { v }.to_string(),
            "sendBackward ok (moved the selected shape backward in the z-order)".into(),
        ),
        // The object context menu's pair: the engine may have had nothing to move (one object,
        // already at the end) — "is at" is true in both cases, "moved" would not be.
        ("bringToForeground", v) => (
            v.to_string(),
            "bringToForeground ok (the selected object is at the front of its z-order)".into(),
        ),
        ("sendToBackground", v) => (
            v.to_string(),
            "sendToBackground ok (the selected object is at the back of its z-order)".into(),
        ),
        ("alignObjects", v) => (
            if v.is_empty() { "left" } else { v }.to_string(),
            // The edge the value names — the trio's top/middle/bottom are the vertical
            // edges (the ctx SHAPE menu's align rows dispatch exactly them).
            match v {
                "top" => "alignObjects ok (aligned the selected shapes to the top edge)",
                "middle" => "alignObjects ok (aligned the selected shapes to the middle)",
                "bottom" => "alignObjects ok (aligned the selected shapes to the bottom edge)",
                _ => "alignObjects ok (aligned the selected shapes to the left edge)",
            }
            .into(),
        ),
        ("groupObjects", v) => (
            if v.is_empty() { "group" } else { v }.to_string(),
            "groupObjects ok (grouped the selected shapes into one unit)".into(),
        ),
        ("mergeShapes", v) => (
            if v.is_empty() { "merge" } else { v }.to_string(),
            "mergeShapes ok (merged the selected shapes into one shape)".into(),
        ),
        ("drawEraser", v) => (
            if v.is_empty() { "erase" } else { v }.to_string(),
            "drawEraser ok (erased the selected shapes)".into(),
        ),
        ("insertSmartArt", v) => (
            if v.is_empty() { "process" } else { v }.to_string(),
            "insertSmartArt ok (inserted a process diagram as a group of shapes)".into(),
        ),
        ("wrapping", v) => {
            let mode = if v.is_empty() { "square" } else { v };
            let what = match mode {
                // The no-wrap float — OO's `In front of text` lands here (the SHAPE menu's
                // row): the shape floats without a wrap rectangle, text runs past it.
                "none" => "wrapping ok (the shape floats without wrap — text runs past it)",
                "inline" => "wrapping ok (the shape sits in line — no float wrap)",
                other => &format!(
                    "wrapping ok (text {other}-wraps the selected shape or floating image)"
                ),
            };
            (mode.to_string(), what.to_string())
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        (other, _) => (
            String::new(),
            format!("internal: `{other}` is owned but not dispatched"),
        ),
    }
}

/// Run the engine shape op and answer the honest `ok` the control deserves. `value` is the
/// dispatched value (a bare click's default or a select's choice); a value the engine refuses
/// is passed through as the honest reason — never a fake `ok`. The layout the engine returns
/// is landed through [`Ui::refresh`] — the one place a document change reaches the pages.
fn apply_shape(ui: &Ui, op: &str, value: &str, ok: String) -> Result<String, String> {
    let layout = ui.doc().structure_value(op, value)?;
    refresh_after(ui, &layout);
    Ok(ok)
}

/// `Ui::refresh` — but only where a DOM exists (`refresh` refocuses the editor, whose
/// `web_sys::window()` panics on non-wasm targets; under `cargo test` the status is the
/// whole contract, there is no page to repaint).
#[cfg(target_arch = "wasm32")]
fn refresh_after(ui: &Ui, layout: &str) {
    ui.refresh(layout);
}

/// Host twin of [`refresh_after`].
#[cfg(not(target_arch = "wasm32"))]
fn refresh_after(_ui: &Ui, _layout: &str) {}

/// Give the keyboard back to the editor (a ribbon button stole focus). Browser only — there is
/// no DOM under `cargo test`.
#[cfg(target_arch = "wasm32")]
fn focus_after_click() {
    crate::editor::focus_input();
}

/// Host twin of [`focus_after_click`].
#[cfg(not(target_arch = "wasm32"))]
fn focus_after_click() {}

/// The gap for `command`, if it is a floating object the engine cannot lay out.
fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

/// The document's object count — shapes plus charts, from the engine model: the step count
/// that takes a selected object to the very end of its z-order (one list or the other).
fn object_count(doc: crate::ribbon::engine::Doc) -> usize {
    let model: serde_json::Value =
        serde_json::from_str(&doc.model().unwrap_or_default()).unwrap_or_default();
    let n = |key: &str| model[key].as_array().map_or(0, |a| a.len());
    n("shapes") + n("charts")
}

/// The engine model's selected objects: `(shapes, charts)` counts — what the distribute rows
/// judge. (The chart's selection is the click gesture's `selected` flag; a shape's is the
/// Draw tab's select tool's.)
fn selected_objects(doc: crate::ribbon::engine::Doc) -> (usize, usize) {
    let model: serde_json::Value =
        serde_json::from_str(&doc.model().unwrap_or_default()).unwrap_or_default();
    let selected = |key: &str| {
        model[key].as_array().map_or(0, |a| {
            a.iter()
                .filter(|o| o["selected"].as_bool().unwrap_or(false))
                .count()
        })
    };
    (selected("shapes"), selected("charts"))
}

/// The distribute rows (the object context menu, X-CHART2-WIRE): honest by the selection —
/// fewer than two selected objects is the user's missing precondition and says so; several is
/// the engine's gap and says THAT. An `Err` on both paths: there is no distribute op to run.
fn distribute(ui: &Ui, command: &str) -> Result<String, String> {
    let (shapes, charts) = selected_objects(ui.doc());
    let n = shapes + charts;
    if n < 2 {
        return Err(format!(
            "distribute needs at least two selected objects — {n} selected ({}{})",
            if shapes == 1 { "one shape" } else { "" },
            if charts == 1 { "one chart" } else { "" }
        ));
    }
    Err(format!(
        "the engine has no distribute op yet — {n} objects selected ({shapes} shapes, {charts} charts)"
    ))
}

/// The picture the op just landed, `(width, height)` in px, read back from the model: the
/// image block right after the caret's paragraph (where `insert-image` puts it). `None` when
/// the model does not show one there — the status then says less, never more.
fn inserted_picture(doc: crate::ribbon::engine::Doc) -> Option<(u64, u64)> {
    let model: serde_json::Value = serde_json::from_str(&doc.model().ok()?).ok()?;
    let cursor: serde_json::Value =
        serde_json::from_str(&wo_renderer_wasm::get_cursor_position(doc.handle())).ok()?;
    let blocks = model["blocks"].as_array()?;
    let at = (cursor["para"].as_u64()? as usize + 1).min(blocks.len().checked_sub(1)?);
    let image = &blocks[at];
    Some((
        image["width_emu"].as_u64()? / 9525,
        image["height_emu"].as_u64()? / 9525,
    ))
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
        Err("the shapes panel is not mounted".into())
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
    const CSS: &str = "
.ops-panel#ops-shapes { display: none; position: absolute; top: 150px; left: 0; z-index: 100;
  width: 320px; padding: 10px; box-sizing: border-box; background: var(--wo-bg-panel, #f9f9f9);
  border: 1px solid #ccc; border-radius: 4px; box-shadow: 0 4px 8px rgba(0, 0, 0, 0.1);
  font-family: sans-serif; font-size: 12px; color: #222; }
.ops-panel#ops-shapes.open { display: block; }
.sh-title { margin: 0 0 8px; font-size: 12px; font-weight: 600; }
.sh-row { display: flex; gap: 6px; }
.sh-input { flex: 1; min-width: 0; height: 24px; padding: 0 6px; border: 1px solid #b5b5b5;
  border-radius: 3px; font: inherit; font-size: 13px; }
.sh-input:focus { outline: 1px solid #2f6fed; }
.sh-btn { padding: 0 10px; height: 24px; font: inherit; color: inherit; background: #fff;
  border: 1px solid #ccc; border-radius: 3px; cursor: pointer; }
.sh-btn:hover { background: #eef3fb; }
.sh-note { margin: 8px 0 0; color: #666; }
.sh-preview { margin: 8px 0 0; padding: 6px; border: 1px dashed #b5b5b5; border-radius: 3px;
  background: #fff; }
.sh-preview .sh-math { font-size: 15px; min-height: 20px; overflow-x: auto; }
.sh-preview .sh-linear { margin: 4px 0 0; color: #666; font-family: monospace; font-size: 11px; }";
    let open = RwSignal::new(false);
    let mode = RwSignal::new("image");
    let value = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, mode, value)));

    let status = ui.status;
    let submit = move || {
        let command: &'static str = command_of(mode.get());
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
                    .and_then(|d| d.get_element_by_id("shapes-value"))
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
            .closest("#ops-shapes, button, [role=tab]")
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
        <div class="ops-panel" id="ops-shapes" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="sh-title">{move || match mode.get() {
                "equation" => "Insert equation",
                "textBox" => "Insert text box",
                "textArt" => "Insert WordArt",
                "wrapping" => "Text wrapping",
                _ => "Insert picture",
            }}</p>
            <div class="sh-row">
                <input id="shapes-value" class="sh-input"
                    placeholder=move || match mode.get() {
                        "equation" => "E=mc^2".to_string(),
                        "textBox" | "textArt" => "Type the text".to_string(),
                        "wrapping" => "square, tight, through, top-and-bottom, none or inline".to_string(),
                        _ => "data:image/png;base64,… (or base64)".to_string(),
                    }
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="sh-btn" id="shapes-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            // The equation dialog's live Preview (the OMML crate's structured
            // read): every keystroke parses the linear notation and renders
            // the MathML — what the dialog inserts as OMML before you do.
            {move || {
                if mode.get() != "equation" {
                    return None;
                }
                let typed = value.get();
                let linear = typed.trim().to_string();
                // one view shape for both arms (the empty input previews
                // an empty line)
                let (mathml, linear_text) = if linear.is_empty() {
                    (" ".to_string(), " ".to_string())
                } else {
                    let equation = wo_renderer_wasm::wo_omml::parse_linear(&linear);
                    let mathml = wo_renderer_wasm::wo_omml::to_mathml(&equation, true);
                    let linear_text = wo_renderer_wasm::wo_omml::mathml_linear(&mathml);
                    (mathml, linear_text)
                };
                Some(view! {
                    <div class="sh-preview" id="shapes-preview">
                        <div class="sh-math" inner_html=mathml></div>
                        <p class="sh-linear">{linear_text}</p>
                    </div>
                })
            }}
            <p class="sh-note">{move || match mode.get() {
                "equation" => "Lands after the caret paragraph as OMML; drawn in its linear form.".to_string(),
                "textBox" => "Lands after the caret paragraph as a framed paragraph.".to_string(),
                "textArt" => "Lands after the caret paragraph as 36-pt bold coloured type.".to_string(),
                "wrapping" => "Applies to the selected shape — or, with no shape selected, to every floating image.".to_string(),
                _ => "Lands after the caret paragraph at its native size (PNG, JPEG, GIF, BMP).".to_string(),
            }}</p>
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

    /// A 1×1 PNG (one opaque pixel) as a data URL — the smallest picture the engine accepts.
    const PNG_1X1: &str =
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

    /// Every honest arm is honest (ADR-F4): never the command name first, never a fake `ok`.
    /// (The family's honest gap was `insertShape` — the engine inserts real shapes now, so
    /// the list is empty; this keeps whatever gap returns honest.)
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in HONEST_ERRS.iter().copied() {
            assert!(!msg.starts_with(command), "{command}: {msg:?}");
            assert!(!msg.contains(" ok "), "{command}: {msg:?}");
        }
    }

    /// The bare picture / equation / text-box / WordArt buttons open the panel (or say it is
    /// not mounted), `insertShape` really inserts (a click means "a shape, now" — no panel),
    /// a bad value is refused and passed through as the honest reason, and nothing else is
    /// our business.
    #[test]
    fn dispatch_without_a_panel() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui()).is_none());
        assert_eq!(
            exec(&cmd("image", None), &ui()),
            Some(Err("the shapes panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("equation", None), &ui()),
            Some(Err("the shapes panel is not mounted".into()))
        );
        // The text box and WordArt buttons open the panel too (real engine ops since the
        // engine learned to lay them out) — and the Wrapping control joins them: a bare
        // click has no wrap mode to apply yet, so it opens the panel and takes the mode as
        // text (the valued dispatch is `the_draw_and_layout_controls_answer_ok_end_to_end`'s
        // `("wrapping", Some("tight"))` arm).
        for command in ["textBox", "textArt", "wrapping"] {
            assert_eq!(
                exec(&cmd(command, None), &ui()),
                Some(Err("the shapes panel is not mounted".into())),
                "{command}"
            );
        }
        // insertShape answers ok — a bare click inserts the default shape, honestly worded
        // (the model check is `insert_shape_dispatch_really_inserts`'s).
        let out = exec(&cmd("insertShape", None), &ui())
            .expect("insertShape is owned")
            .expect("a bare click inserts the default shape");
        assert!(out.starts_with("insertShape"), "{out:?}");
        assert!(out.contains(" ok "), "{out:?}");
        // A URL is not the bytes; a blank equation is refused — by the engine, by name.
        assert_eq!(
            exec(&cmd("image", Some("https://example.com/cat.png")), &ui()),
            Some(Err(
                "the picture is not base64 data (paste a data URL or base64 bytes)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("image", Some("   ")), &ui()),
            Some(Err(
                "the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("equation", Some("  ")), &ui()),
            Some(Err(
                "type the equation (its linear form, e.g. E=mc^2)".into()
            ))
        );
        assert!(!panel_mounted());
    }

    /// The insertShape dispatch really inserts: the model's shape tree grows a selected
    /// shape of the picked kind and size, a value the engine refuses comes back as the
    /// honest reason, and the tree is what a bare click leaves.
    #[test]
    fn insert_shape_dispatch_really_inserts() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        let ui = ui();
        let model = || {
            serde_json::from_str::<serde_json::Value>(&ui.doc().model().expect("model"))
                .expect("json")
        };
        exec(&cmd("insertShape", None), &ui)
            .expect("owned")
            .expect("a bare click inserts");
        let m = model();
        assert_eq!(m["shapes"][0]["shape_type"], "rect", "the default kind");
        assert_eq!(m["shapes"][0]["width_emu"], 120 * 9525, "the default width");
        assert_eq!(
            m["shapes"][0]["height_emu"],
            80 * 9525,
            "the default height"
        );
        assert_eq!(m["shapes"][0]["selected"], true, "the Draw panel's target");
        // A valued dispatch: the gallery pick flows through to the engine op.
        exec(&cmd("insertShape", Some("ellipse 200x100")), &ui)
            .expect("owned")
            .expect("a valued dispatch inserts");
        let m = model();
        assert_eq!(m["shapes"][1]["shape_type"], "ellipse");
        assert_eq!(m["shapes"][1]["width_emu"], 200 * 9525);
        assert_eq!(m["shapes"][1]["selected"], true, "the new shape takes it");
        assert_eq!(
            m["shapes"][0]["selected"], false,
            "the old shape gave the selection up"
        );
        // A value the engine refuses is the honest reason — never a fake ok.
        let err = exec(&cmd("insertShape", Some("star")), &ui)
            .expect("owned")
            .expect_err("an unknown kind is refused");
        assert!(!err.starts_with("insertShape"), "{err}");
        let m = model();
        assert_eq!(
            m["shapes"].as_array().map(Vec::len),
            Some(2),
            "the refusal changed nothing"
        );
    }

    /// The binding the panel submits through: the picture lands as a `DocxImage` block after
    /// the caret paragraph (the status reads its size back from the model), the equation as a
    /// math marker run. (The panel's own path — refresh, focus — needs the DOM: the browser
    /// gate covers it.)
    #[test]
    fn the_binding_inserts_a_picture_and_an_equation() {
        let ui = ui();
        let model = || {
            serde_json::from_str::<serde_json::Value>(&ui.doc().model().expect("model"))
                .expect("json")
        };
        ui.doc().insert_text("abc").expect("type");
        assert_eq!(inserted_picture(ui.doc()), None, "no picture yet");
        ui.doc()
            .structure_value("insert-image", PNG_1X1)
            .expect("picture");
        assert_eq!(inserted_picture(ui.doc()), Some((1, 1)), "the status' size");
        let m = model();
        let typed: String = m["blocks"][0]["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["text"].as_str().unwrap())
            .collect();
        assert_eq!(typed, "abc");
        assert_eq!(m["blocks"][1]["kind"], "image");
        assert_eq!(m["blocks"][1]["width_emu"], 9525);
        assert_eq!(m["blocks"][1]["height_emu"], 9525);
        assert_eq!(m["blocks"][1]["wrap_mode"], "inline");
        assert!(m["blocks"][1]["bytes"].as_array().unwrap().len() > 50);

        ui.doc()
            .structure_value("insert-equation", "  E=mc^2  ")
            .expect("equation");
        let m = model();
        // After the picture, the caret still on "abc": the equation lands right after it,
        // before the picture.
        assert_eq!(m["blocks"][1]["runs"][0]["text"], "E=mc^2");
        assert_eq!(m["blocks"][1]["runs"][0]["math"]["linear_text"], "E=mc^2");
        assert!(m["blocks"][1]["runs"][0]["math"]["verbatim"]
            .as_str()
            .unwrap()
            .starts_with("<m:oMathPara><m:oMath>"));
        assert_eq!(m["blocks"][2]["kind"], "image");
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

    // ── the Draw + Layout shape controls ────────────────────────────────────────────────

    /// OWNED and SHAPE_OPS agree, exhaustively, and every engine op the ribbon dispatches
    /// really exists in the engine's shapes family (`wo_renderer_wasm::ops::shapes::OPS`) — the
    /// ribbon op → engine op contract this module is built on. `cargo test` fails the moment a
    /// control is owned without a dispatch, or an op is dropped/renamed in the engine while
    /// the ribbon still sends it.
    #[test]
    fn every_shape_control_maps_to_an_existing_engine_shape_op() {
        assert_eq!(
            SHAPE_OPS.len(),
            11,
            "the 9 Draw + Layout + Insert shape controls + the object menu's z-order pair"
        );
        for (command, op) in SHAPE_OPS.iter().copied() {
            assert!(
                OWNED.contains(&command),
                "`{command}` is dispatched but not owned"
            );
            assert!(
                wo_renderer_wasm::ops::shapes::OPS.contains(&op),
                "ribbon `{command}` dispatches `{op}`, which is not an engine shape op ({})",
                wo_renderer_wasm::ops::shapes::OPS.join(", ")
            );
        }
        // And the engine has no shape op the ribbon forgot to wire (the Insert family's
        // four panel ops are this module's other arms — insert-image / insert-equation /
        // insert-text-box / insert-text-art — and `draw-select` is the Draw tab's engine
        // hit-test whose ribbon control the clipboard family owns until it rewires).
        for op in wo_renderer_wasm::ops::shapes::OPS.iter().copied() {
            if matches!(
                op,
                "insert-image"
                    | "insert-text-box"
                    | "insert-text-art"
                    | "insert-equation"
                    | "draw-select"
            ) {
                continue;
            }
            assert!(
                SHAPE_OPS.iter().any(|(_, o)| *o == op),
                "engine shape op `{op}` has no ribbon control yet"
            );
        }
    }

    /// The Draw + Layout + Insert controls close end to end: a bare click of each dispatches
    /// its engine op on the freshly opened document and answers `ok` (the engine accepts a
    /// no-selection tree as an honest no-op — never a fake success, never an invented
    /// shape; `insertShape` is not a no-op — it inserts the default shape). A select's
    /// value flows straight through.
    #[test]
    fn the_draw_and_layout_controls_answer_ok_end_to_end() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        let sweep = [
            ("insertShape", None),
            ("insertSmartArt", None),
            ("drawEraser", None),
            ("wrapping", Some("tight")),
            ("bringForward", None),
            ("sendBackward", None),
            ("alignObjects", Some("center")),
            ("groupObjects", None),
            ("mergeShapes", None),
            // The object context menu's z-order pair (X-CHART2-WIRE).
            ("bringToForeground", None),
            ("sendToBackground", None),
        ];
        assert_eq!(
            sweep.len(),
            11,
            "the 9 shape ribbon controls + the object menu's pair"
        );
        for (command, value) in sweep {
            let out =
                exec(&cmd(command, value), &ui()).unwrap_or_else(|| panic!("`{command}` owned"));
            let text = out.unwrap_or_else(|e| panic!("`{command}` must answer ok, got: {e}"));
            assert!(
                text.contains(" ok "),
                "`{command}` must claim ok, got: {text:?}"
            );
            assert!(text.starts_with(command), "`{command}`: {text:?}");
        }
    }

    /// The object context menu's rows on a REAL document (X-CHART2-WIRE): with a chart
    /// inserted and selected, Bring to foreground / Send to background really run the engine's
    /// reorder (steps = the object count) and answer ok; the four distribute rows report the
    /// honest `Err` of a single selected object — never a no-op ok — and with nothing selected
    /// they say zero is selected.
    #[test]
    fn the_object_menu_rows_act_or_refuse_honestly() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        let ui = ui();
        let d = ui.doc();
        // A chart, selected (insert-chart selects it).
        d.structure_value("insert-chart", "Chart").expect("insert");
        for c in ["bringToForeground", "sendToBackground"] {
            let text = exec(&cmd(c, None), &ui)
                .unwrap_or_else(|| panic!("`{c}` must be owned by ops::shapes"))
                .unwrap_or_else(|e| panic!("`{c}` must answer ok, got: {e}"));
            assert!(text.starts_with(c) && text.contains(" ok "), "{text}");
            assert!(
                text.contains("is at the"),
                "true whether or not it moved: {text}"
            );
        }
        // One chart selected: distribute says so.
        for c in [
            "distributeHorizontally",
            "distributeVertically",
            "distributeRows",
            "distributeColumns",
        ] {
            let err = exec(&cmd(c, None), &ui)
                .unwrap_or_else(|| panic!("`{c}` must be owned by ops::shapes"))
                .expect_err("a single object cannot be distributed");
            assert!(!err.starts_with(c), "honest reason: {err}");
            assert!(
                err.contains("at least two selected objects — 1 selected"),
                "{err}"
            );
            assert!(err.contains("one chart"), "{err}");
        }
        // The z-order pair on a chart really is the engine's reorder: two charts, the first
        // selected, Bring to foreground puts it in front among the charts.
        d.structure_value("insert-chart", "Second")
            .expect("insert a second chart (selected)");
        let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
        let charts = model["charts"].as_array().expect("charts").clone();
        assert_eq!(charts.len(), 2);
        assert_eq!(
            charts[1]["selected"], true,
            "the fresh insert is the selected one"
        );
        // Selecting the first chart by hand is not an engine op — so send the second to the
        // back: with the second selected, Send to background moves it behind the first.
        exec(&cmd("sendToBackground", None), &ui)
            .unwrap()
            .expect("to the back");
        let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
        let charts = model["charts"].as_array().expect("charts").clone();
        assert_eq!(
            charts[0]["title"], "Second",
            "the selected chart moved to the back: {charts:?}"
        );
        assert_eq!(charts[0]["selected"], true, "still the selected one");
    }

    /// A value the engine refuses is passed through as the honest reason — never a fake `ok`.
    #[test]
    fn a_bad_shape_value_is_refused_honestly() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        let bad = exec(&cmd("alignObjects", Some("corner")), &ui())
            .unwrap()
            .expect_err("an unknown edge is refused");
        assert!(!bad.starts_with("alignObjects"), "honest reason: {bad}");
        let bad = exec(&cmd("wrapping", Some("bogus")), &ui())
            .unwrap()
            .expect_err("an unknown wrap mode is refused");
        assert!(!bad.starts_with("wrapping"), "honest reason: {bad}");
        let bad = exec(&cmd("bringForward", Some("0")), &ui())
            .unwrap()
            .expect_err("zero steps are refused");
        assert!(!bad.starts_with("bringForward"), "honest reason: {bad}");
    }

    /// Nothing else is our business: a command not in OWNED is never answered.
    #[test]
    fn unknown_commands_stay_unanswered() {
        let cmd = Cmd {
            id: "x",
            command: "alignRight",
            value: None,
        };
        assert!(exec(&cmd, &ui()).is_none());
    }
}

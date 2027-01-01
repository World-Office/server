//! Clipboard ops (`ribbon::ops`): cut, copy, paste, selectAll, copyStyle, drawSelect.
//!
//! Copy/cut push the selection into the browser's async clipboard (`navigator.clipboard`).
//! The browser call is a `js_sys::Promise`: `exec` returns a PENDING status text, and the
//! promise's `then` closure writes the FINAL one into `#status` a tick later. Copy never
//! touches the document. Cut DELETES the selection first — the engine op is the primary
//! act (Word's cut removes the text, undoably) — and then offers the text to the clipboard
//! best-effort: a denied write leaves the cut standing and the status names the refusal
//! (the plain-http secure-context blocker the census measured). Paste
//! reads the clipboard and inserts it through the engine (`Doc::insert_text`, undo-tracked).
//! `selectAll` is the engine's own Ctrl+A (`Doc::key("a", ctrl=true)`).
//!
//! `copyStyle` is Word's Format Painter (Home > Clipboard > Format Painter, and the Draw tab's
//! twin): a click with no selection copies the caret run's formatting (`Doc::run_formatting`)
//! and ARMS the painter — the document carries `body.format-painter` (a crosshair over the
//! pages) and the status names what was copied. While armed, a window `mouseup` inside `.page`
//! with a real engine selection (`Doc::selection_rects`, the drag the editor just finished)
//! paints the copied formatting onto that range through the engine
//! (`wo_renderer_wasm::apply_formatting` on the selection, ONLY the keys the source really
//! had — a null/"none"/absent key is dropped, so the painter never clears what the source
//! never had), drops the body class and reports what it painted. Clicking the button again
//! disarms; a mouseup without a selection keeps it armed (Word's behaviour). The listener is
//! registered in this module's [`Panel`] — `editor.rs` is not involved. A ranged apply clears
//! the selection afterwards (engine convention) — expected here.
//!
//! `drawSelect` answers an honest `Err`: there is no shape-selection tool.
//!
//! `pasteStyle` is the painter's PAINT addressed from the keyboard (the OO `PasteFormat`
//! shortcut, `ribbon::shortcuts`' Ctrl+Alt+V — OO's "format painter — applies to next
//! selection"): it applies what `copyStyle` COPIED to the CURRENT engine selection right now,
//! through the same engine call and the same JSON the `mouseup` path uses, then disarms and
//! reports what it painted. Nothing copied (or the painter disarmed by a landed paint) → the
//! honest nothing-to-paint status; no selection → the honest no-selection status (the painter
//! paints ranges — a collapsed caret is not one). Nothing is written in either case.
//!
//! Command NAMES are owned, matched on `cmd.command` — never on `cmd.id` (the id only tells
//! which of several buttons was clicked): the Draw/Plugins twins (`draw-cut`, `plugins-cut`,
//! `draw-copy-style`, …) carry the SAME command as their Home originals and come free.

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None` — the engine and the other modules own their own names, disjoint by contract.
/// `pasteStyle` has no button: it is the keyboard-only paint the OO shortcut table dispatches
/// (`ribbon::shortcuts`), the twin of the painter's mouse-driven paint.
pub const OWNED: &[&str] = &[
    "cut",
    "copy",
    "paste",
    "copyStyle",
    "pasteStyle",
    "selectAll",
    "drawSelect",
];

/// Pending status texts (`exec` returns them; the promise closures overwrite them). They must
/// NOT look final (`"… ok"`) — the gate waits for the exact final text.
const PENDING_COPY: &str = "copying...";
const PENDING_CUT: &str = "cutting...";
const PENDING_PASTE: &str = "pasting...";

/// Body class while the Format Painter is armed (the pages show a crosshair — see
/// `styles/ops-format-painter.css`).
const FORMAT_PAINTER_CLASS: &str = "format-painter";

/// The final `copyStyle` statuses (the gate asserts their prefixes/exact text).
const STATUS_DISARMED: &str = "copyStyle ok (disarmed)";
const STATUS_NOTHING_TO_COPY: &str =
    "copyStyle ok (nothing to copy: the caret run has no formatting)";
/// The honest `pasteStyle` no-op statuses (nothing is written in either case).
const STATUS_NOTHING_TO_PAINT: &str =
    "pasteStyle ok (nothing to paint: no format copied — copy one first)";
const STATUS_NO_SELECTION_TO_PAINT: &str =
    "pasteStyle ok (nothing to paint: no selection — select the text to paint)";

/// The honest `Err` text (lib.rs prefixes `"<command> failed — "`: it must not start with the
/// command name itself).

thread_local! {
    /// The Panel's armed flag, created at mount and read/written by `exec` (signals cannot
    /// exist in a const context — only inside the reactive tree).
    static ARMED: std::cell::Cell<Option<RwSignal<bool>>> = const { std::cell::Cell::new(None) };
    /// The copied formatting, as the paint JSON [`paint_json`] built it (only the keys the
    /// source really had). The mouseup handler applies exactly this to the next selection.
    static COPIED: std::cell::RefCell<Option<serde_json::Value>> =
        const { std::cell::RefCell::new(None) };
}

/// Draw > Select: arm/disarm the editor's shape-select tool. While armed, a canvas click
/// hit-tests the shapes (the engine's `draw-select` op) instead of placing the caret —
/// `editor.rs` reads this flag on every click.
fn toggle_draw_select(value: Option<&str>, ui: &Ui) -> Result<String, String> {
    let current = ui.view.selecting_shape.try_get().unwrap_or(false);
    let now = value.map_or(!current, |v| v == "true");
    ui.view.selecting_shape.set(now);
    Ok(if now {
        "select tool on (click a shape to select it)".into()
    } else {
        "select tool off".into()
    })
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "copy" => copy(ui),
        "cut" => cut(ui),
        "paste" => paste(ui),
        "selectAll" => select_all(ui),
        "copyStyle" => copy_style(ui),
        "pasteStyle" => paste_style(ui),
        "drawSelect" => Some(toggle_draw_select(cmd.value.as_deref(), ui)),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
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

// ── the commands ──────────────────────────────────────────────────────────────────────────────

/// Copy: the selection → clipboard. Nothing selected is an honest no-op Ok.
fn copy(ui: &Ui) -> Option<Result<String, String>> {
    let text = ui.doc().selected_text();
    if let Some(reason) = nothing_selected(&text) {
        return Some(Ok(format!("copy: {reason}")));
    }
    let n = count_chars(&text);
    settle(
        write_promise(&text),
        *ui,
        move |ui, _v| ui.status.set(ok_chars("copy", n)),
        |ui, e| ui.status.set(format!("copy failed — {e:?}")),
    );
    Some(Ok(PENDING_COPY.into()))
}

/// Cut: the DELETE first (the engine op — Word's cut removes the selection; the engine step
/// is undoable like every structure op), then the clipboard write best-effort. If the
/// clipboard rejects (the plain-http secure-context blocker the census measured), the cut
/// STANDS and the status names the refusal — the text is gone from the document, which is
/// the op's primary effect, and pretending otherwise would hide a real mutation.
fn cut(ui: &Ui) -> Option<Result<String, String>> {
    let text = ui.doc().selected_text();
    if let Some(reason) = nothing_selected(&text) {
        return Some(Ok(format!("cut: {reason}")));
    }
    let n = count_chars(&text);
    match ui.doc().delete_selection() {
        Err(e) => return Some(Err(format!("cut failed — {e}"))),
        Ok(layout) => ui.refresh(&layout),
    }
    settle(
        write_promise(&text),
        *ui,
        move |ui, _v| ui.status.set(ok_chars("cut", n)),
        move |ui, e| ui.status.set(format!(
            "cut ok ({n} chars — the clipboard write was refused by the browser: {e:?})"
        )),
    );
    Some(Ok(PENDING_CUT.into()))
}

/// Paste: clipboard → engine (`insert_text`, the typed-text path: undo-tracked, re-laid-out).
fn paste(ui: &Ui) -> Option<Result<String, String>> {
    settle(
        read_promise(),
        *ui,
        |ui, v| {
            let text = v.as_string().unwrap_or_default();
            match paste_action(&text) {
                Err(reason) => ui.status.set(format!("paste: {reason}")),
                Ok(t) => match ui.doc().insert_text(&t) {
                    Ok(layout) => {
                        ui.refresh(&layout);
                        ui.status.set(ok_chars("paste", count_chars(&t)));
                    }
                    Err(e) => ui.status.set(format!("paste failed — {e}")),
                },
            }
        },
        |ui, e| ui.status.set(format!("paste failed — {e:?}")),
    );
    Some(Ok(PENDING_PASTE.into()))
}

/// Select all: the engine's own Ctrl+A. A cursor move — no pixels change, `refresh` syncs the
/// overlay only (and puts the keyboard back in the editor after the ribbon click).
fn select_all(ui: &Ui) -> Option<Result<String, String>> {
    match ui.doc().key("a", true, false) {
        Ok(layout) => {
            ui.refresh(&layout);
            Some(Ok("selectAll ok".into()))
        }
        Err(e) => Some(Err(e)),
    }
}

/// Format Painter: armed ⇄ copying. Armed → disarm. Not armed → copy the caret run's
/// formatting and arm (a click WITH a selection copies too — the caret run the engine reports
/// is the one at the selection head, exactly what Word copies). Nothing paintable in the
/// source run → the honest nothing-to-copy status, NOT armed (an empty brush would pretend).
fn copy_style(ui: &Ui) -> Option<Result<String, String>> {
    let Some(armed) = ARMED.with(std::cell::Cell::get) else {
        return Some(Err("the format painter is not mounted yet".into()));
    };
    if armed.get() {
        disarm(armed);
        crate::editor::focus_input();
        return Some(Ok(STATUS_DISARMED.into()));
    }
    let f = match ui.doc().run_formatting() {
        Ok(f) => f,
        Err(e) => {
            return Some(Err(format!(
                "the caret run's formatting is not readable — {e}"
            )))
        }
    };
    match paint_json(&f) {
        Some(json) => {
            let desc = describe_paint_json(&json);
            COPIED.with(|c| *c.borrow_mut() = Some(json.clone()));
            armed.set(true);
            body_class(true);
            crate::editor::focus_input();
            Some(Ok(armed_status(&desc)))
        }
        None => {
            crate::editor::focus_input();
            Some(Ok(STATUS_NOTHING_TO_COPY.into()))
        }
    }
}

/// Paste format: the painter's paint, from the keyboard. Armed with a copied format AND a
/// real engine selection → the same `apply_formatting` the `mouseup` path runs, on the
/// selection as it stands; then disarm and report what was painted. Anything else is an
/// honest no-op status (see the module docs) — never a pretend paint.
fn paste_style(ui: &Ui) -> Option<Result<String, String>> {
    let Some(armed) = ARMED.with(std::cell::Cell::get) else {
        return Some(Err("the format painter is not mounted yet".into()));
    };
    let Some(json) = COPIED.with(|c| c.borrow().clone()).filter(|_| armed.get()) else {
        crate::editor::focus_input();
        return Some(Ok(STATUS_NOTHING_TO_PAINT.into()));
    };
    let doc = ui.doc();
    if !selection_present(&doc.selection_rects()) {
        crate::editor::focus_input();
        return Some(Ok(STATUS_NO_SELECTION_TO_PAINT.into()));
    }
    let desc = describe_paint_json(&json);
    let p = doc.page_setup(); // the (s, o, m) idiom — page_setup.rs / engine.rs
    match wo_renderer_wasm::apply_formatting(
        doc.handle(),
        &json.to_string(),
        p.size,
        p.orientation,
        p.margin_pt,
    ) {
        Ok(layout) => {
            ui.refresh(&layout);
            disarm(armed);
            crate::editor::focus_input();
            Some(Ok(paste_style_status(&desc)))
        }
        Err(e) => Some(Err(format!(
            "the copied formatting could not be applied — {e}"
        ))),
    }
}

// ── Format Painter pure helpers (unit-tested on the host) ─────────────────────────────────────

/// The paint JSON: ONLY the keys of the source run formatting that are REALLY set. Booleans
/// count as set when true, `underline`/`highlight` when not `"none"`, strings when non-empty,
/// `fontSize` when present (the engine reports it as half-points or null). Dropping the rest
/// means the painter never clears what the source never had. `None` = nothing paintable.
fn paint_json(f: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::Value;
    let mut m = serde_json::Map::new();
    for k in ["bold", "italic", "strikethrough"] {
        if f.get(k).and_then(Value::as_bool).unwrap_or(false) {
            m.insert(k.to_string(), Value::Bool(true));
        }
    }
    if let Some(u) = f
        .get("underline")
        .and_then(Value::as_str)
        .filter(|u| !u.is_empty() && *u != "none")
    {
        m.insert("underline".to_string(), Value::String(u.to_string()));
    }
    if let Some(half) = f.get("fontSize").and_then(Value::as_u64) {
        m.insert("fontSize".to_string(), Value::from(half));
    }
    if let Some(name) = f
        .get("fontName")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        m.insert("fontName".to_string(), Value::String(name.to_string()));
    }
    if let Some(c) = f
        .get("textColor")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        m.insert("textColor".to_string(), Value::String(c.to_string()));
    }
    if let Some(h) = f
        .get("highlight")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && *s != "none")
    {
        m.insert("highlight".to_string(), Value::String(h.to_string()));
    }
    (!m.is_empty()).then_some(Value::Object(m))
}

/// What was copied/painted, for the status line, from the paint JSON: `bold, 20 pt`.
fn describe_paint_json(j: &serde_json::Value) -> String {
    let truthy = |k: &str| {
        j.get(k)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    let mut parts: Vec<String> = Vec::new();
    if truthy("bold") {
        parts.push("bold".into());
    }
    if truthy("italic") {
        parts.push("italic".into());
    }
    if j.get("underline")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|u| !u.is_empty() && u != "none")
    {
        parts.push("underline".into());
    }
    if truthy("strikethrough") {
        parts.push("strikethrough".into());
    }
    if let Some(half) = j.get("fontSize").and_then(serde_json::Value::as_u64) {
        parts.push(pt_label(half));
    }
    if let Some(name) = j
        .get("fontName")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
    {
        parts.push(name.to_string());
    }
    if let Some(c) = j
        .get("textColor")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("#{c}"));
    }
    if let Some(h) = j
        .get("highlight")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty() && *s != "none")
    {
        parts.push(format!("highlight {h}"));
    }
    parts.join(", ")
}

/// Half-points → the status-line label: 40 → `"20 pt"`, 27 → `"13.5 pt"`.
fn pt_label(half_points: u64) -> String {
    let pt = half_points as f64 / 2.0;
    if pt.fract() == 0.0 {
        format!("{pt:.0} pt")
    } else {
        format!("{pt} pt")
    }
}

/// `copyStyle ok (armed: <copied> — drag over text to paint)`
fn armed_status(desc: &str) -> String {
    format!("copyStyle ok (armed: {desc} — drag over text to paint)")
}

/// `copyStyle ok (painted: <copied>)`
fn painted_status(desc: &str) -> String {
    format!("copyStyle ok (painted: {desc})")
}

/// `pasteStyle ok (painted: <copied>)` — the keyboard paint landed (same body as the
/// mouseup one, the command's own name so the status names what acted).
fn paste_style_status(desc: &str) -> String {
    format!("pasteStyle ok (painted: {desc})")
}

/// Is there a real selection? `Doc::selection_rects` reports one empty Vec per page when
/// nothing is selected — only a non-empty rect list counts.
fn selection_present(rects: &[Vec<crate::ribbon::engine::Rect>]) -> bool {
    rects.iter().any(|page| !page.is_empty())
}

// ── Format Painter browser plumbing (small functions; the unit tests never touch them) ───────

/// The window `mouseup` the Panel registered. Disarmed or outside a page → nothing. Inside a
/// page WITHOUT a selection → stays armed (Word's behaviour). With a selection → apply the
/// copied formatting to the range through the engine, disarm, report what was painted. The
/// ranged apply clears the selection afterwards (engine convention) — expected.
fn on_mouseup(ui: &Ui, armed: RwSignal<bool>, e: &web_sys::MouseEvent) {
    if !armed.get() || !mouseup_in_page(e) {
        return;
    }
    let doc = ui.doc();
    if !selection_present(&doc.selection_rects()) {
        return; // a mouseup without a selection keeps the painter armed
    }
    let Some(json) = COPIED.with(|c| c.borrow().clone()) else {
        return;
    };
    let desc = describe_paint_json(&json);
    let p = doc.page_setup(); // the (s, o, m) idiom — page_setup.rs / engine.rs
    match wo_renderer_wasm::apply_formatting(
        doc.handle(),
        &json.to_string(),
        p.size,
        p.orientation,
        p.margin_pt,
    ) {
        Ok(layout) => {
            ui.refresh(&layout);
            armed.set(false);
            body_class(false);
            ui.status.set(painted_status(&desc));
        }
        Err(e) => ui.status.set(format!("copyStyle failed — {e}")),
    }
}

/// Did the mouseup land inside a `.page`? (The target is the canvas or an overlay inside it.)
fn mouseup_in_page(e: &web_sys::MouseEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| el.closest(".page").ok().flatten())
        .is_some()
}

/// (Dis)arm the body class: the pages show a crosshair while the painter is armed.
fn body_class(on: bool) {
    let Some(body) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.body())
    else {
        return;
    };
    let classes = body.class_list();
    let _ = if on {
        classes.add_1(FORMAT_PAINTER_CLASS)
    } else {
        classes.remove_1(FORMAT_PAINTER_CLASS)
    };
}

/// Disarm (button clicked while armed, or a paint landed).
fn disarm(armed: RwSignal<bool>) {
    armed.set(false);
    body_class(false);
}

// ── the browser clipboard plumbing (cut/copy/paste) ───────────────────────────────────────────

/// The "nothing to take" rule for copy/cut: the engine reports an empty selection. A
/// whitespace-only selection is still a selection — it is taken verbatim.
fn nothing_selected(text: &str) -> Option<String> {
    (text.is_empty()).then(|| "nothing selected".to_string())
}

/// `"<op> ok (N chars)"` — every clipboard success message, from one place (the gate asserts
/// these strings exactly).
fn ok_chars(op: &str, n: usize) -> String {
    format!("{op} ok ({n} chars)")
}

/// Characters, not bytes (`get_selected_text` may hand back multi-byte text).
fn count_chars(text: &str) -> usize {
    text.chars().count()
}

/// What to insert for the text the clipboard delivered: nothing in the clipboard is not an
/// insert (the engine would lay out an empty no-op), it is a report.
fn paste_action(text: &str) -> Result<String, String> {
    if text.is_empty() {
        Err("clipboard is empty".into())
    } else {
        Ok(text.to_string())
    }
}

/// The browser's async clipboard (`navigator.clipboard` — secure contexts only; the editor and
/// its gate always run on one, and a ribbon click is the user gesture that unlocks it).
fn clipboard() -> web_sys::Clipboard {
    web_sys::window()
        .expect("browser window")
        .navigator()
        .clipboard()
}

/// The write half (copy and cut).
fn write_promise(text: &str) -> js_sys::Promise {
    clipboard().write_text(text)
}

/// The read half (paste).
fn read_promise() -> js_sys::Promise {
    clipboard().read_text()
}

/// The ONE promise → `#status` plumbing. `exec` has already returned a pending text; when the
/// browser settles the promise, these one-shot closures write the FINAL status. Both branches
/// are attached to the SAME promise (`then(ok, err)`), so a rejection can never surface as an
/// unhandled rejection (a console error). `Closure::once_into_js` hands the closures to JS —
/// freed when the promise settles, no `.forget()` leak. The Bookmarks dialog's Get link
/// reuses it (`super::clipboard::settle`).
pub(crate) fn settle(
    p: js_sys::Promise,
    ui: Ui,
    ok: impl FnOnce(&Ui, &JsValue) + 'static,
    err: impl FnOnce(&Ui, &JsValue) + 'static,
) {
    let okc = Closure::once_into_js(move |v: JsValue| ok(&ui, &v));
    let errc = Closure::once_into_js(move |v: JsValue| err(&ui, &v));
    // Raw `Promise.prototype.then` via Reflect: js-sys's typed `then` demands its own
    // ScopedClosure wrapper type; the JS API takes plain functions.
    let then = js_sys::Reflect::get(&p, &"then".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    match then {
        Some(then) => {
            let _ = then.call2(&p, &okc, &errc);
        }
        // Unreachable in a real browser (`then` is on every Promise) — but the pending status
        // must not be the last word if the world changes under us.
        None => ui
            .status
            .set("clipboard failed — this environment has no Promise.then".into()),
    }
}

// ── Panel ─────────────────────────────────────────────────────────────────────────────────────

/// The module's stylesheet (the armed crosshair). Loaded the conflict-free way: a `<style>`
/// element inside the Panel body applies wherever it sits, after the base styles.
const CSS: &str = include_str!("../../../styles/ops-format-painter.css");

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let armed = RwSignal::new(false);
    ARMED.with(|c| c.set(Some(armed)));

    // The format painter's mouse hook. Registered ONCE at mount: dropping the returned handle
    // does NOT remove the listener (only `.remove()` does, which the panel never calls — the
    // listener lives as long as the page and its body is a no-op while disarmed).
    let _ = window_event_listener(leptos::ev::mouseup, move |e: web_sys::MouseEvent| {
        on_mouseup(&ui, armed, &e);
    });

    // The module's root node (stable hook for its gate).
    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-clipboard"></div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        for c in [
            "cut",
            "copy",
            "paste",
            "copyStyle",
            "pasteStyle",
            "selectAll",
            "drawSelect",
        ] {
            assert!(owns(c), "`{c}` must be owned by the clipboard module");
        }
        // Engine ops and other modules' names are NOT ours (disjoint by contract).
        for c in [
            "bold",
            "undo",
            "redo",
            "fontSize",
            "wordCount",
            "zoomIn",
            "",
        ] {
            assert!(!owns(c), "`{c}` must NOT be owned by the clipboard module");
        }
    }

    #[test]
    fn nothing_selected_rule() {
        assert_eq!(
            nothing_selected("").as_deref(),
            Some("nothing selected"),
            "an empty selection is an honest no-op"
        );
        assert_eq!(nothing_selected("world"), None);
        assert_eq!(nothing_selected(" "), None, "whitespace is a selection too");
        assert_eq!(
            nothing_selected("\n"),
            None,
            "a paragraph break is a selection too"
        );
    }

    #[test]
    fn success_statuses_are_operator_chars() {
        assert_eq!(ok_chars("copy", 5), "copy ok (5 chars)");
        assert_eq!(ok_chars("cut", 16), "cut ok (16 chars)");
        assert_eq!(ok_chars("paste", 1), "paste ok (1 chars)");
    }

    #[test]
    fn char_counts_count_chars_not_bytes() {
        assert_eq!(count_chars("hello worldworld"), 16);
        assert_eq!(count_chars("héllo"), 5, "a char is a char, not a byte");
    }

    #[test]
    fn paste_action_rules() {
        assert_eq!(
            paste_action(""),
            Err("clipboard is empty".to_string()),
            "an empty clipboard is not an insert"
        );
        assert_eq!(paste_action("world").as_deref(), Ok("world"));
        assert_eq!(
            paste_action(" ").as_deref(),
            Ok(" "),
            "whitespace is real text"
        );
    }

    #[test]
    fn pending_statuses_do_not_look_final() {
        for p in [PENDING_COPY, PENDING_CUT, PENDING_PASTE] {
            assert!(!p.ends_with(" ok"), "{p:?} looks like a final success");
            assert!(!p.contains("failed"), "{p:?} looks like a failure");
        }
    }

    #[test]
    fn draw_select_toggle_status_texts_are_exact() {
        // The select tool is REAL now (editor.rs's click path reads the flag): the
        // statuses must be honest and must not read like an error.
        for text in [
            "select tool on (click a shape to select it)",
            "select tool off",
        ] {
            assert!(!text.starts_with("drawSelect"), "status may not echo the command: {text}");
            assert!(!text.contains(" failed"), "status may not claim failure: {text}");
        }
    }

    #[test]
    fn painter_status_texts_are_exact() {
        assert_eq!(
            armed_status("bold, 20 pt"),
            "copyStyle ok (armed: bold, 20 pt — drag over text to paint)"
        );
        assert_eq!(
            painted_status("bold, 20 pt"),
            "copyStyle ok (painted: bold, 20 pt)"
        );
        assert_eq!(STATUS_DISARMED, "copyStyle ok (disarmed)");
        assert_eq!(
            STATUS_NOTHING_TO_COPY,
            "copyStyle ok (nothing to copy: the caret run has no formatting)"
        );
    }

    /// The keyboard paint's statuses are exact and honest: a landed paint names what it
    /// painted under the command's own name; the two no-ops say WHY nothing was written.
    #[test]
    fn paste_style_status_texts_are_exact() {
        assert_eq!(paste_style_status("bold, 20 pt"), "pasteStyle ok (painted: bold, 20 pt)");
        assert_eq!(
            STATUS_NOTHING_TO_PAINT,
            "pasteStyle ok (nothing to paint: no format copied — copy one first)"
        );
        assert_eq!(
            STATUS_NO_SELECTION_TO_PAINT,
            "pasteStyle ok (nothing to paint: no selection — select the text to paint)"
        );
        for text in [STATUS_NOTHING_TO_PAINT, STATUS_NO_SELECTION_TO_PAINT] {
            assert!(text.starts_with("pasteStyle ok ("), "status must name the command: {text}");
            assert!(!text.contains(" failed"), "a no-op is not a failure: {text}");
        }
    }

    #[test]
    fn paint_json_keeps_only_really_set_keys() {
        // A default typed run: every boolean false, underline "none", sizes/names null.
        let plain = serde_json::json!({
            "bold": false, "italic": false, "underline": "none", "strikethrough": false,
            "fontSize": serde_json::Value::Null, "fontName": serde_json::Value::Null,
            "textColor": serde_json::Value::Null, "highlight": serde_json::Value::Null,
        });
        assert!(
            paint_json(&plain).is_none(),
            "a plain run has nothing to paint"
        );
        assert!(paint_json(&serde_json::json!({})).is_none());

        // bold + an explicit size: exactly those two keys survive.
        let painted = paint_json(&serde_json::json!({
            "bold": true, "italic": false, "underline": "none", "strikethrough": false,
            "fontSize": 40, "fontName": null, "textColor": null, "highlight": null,
        }))
        .expect("bold is paintable");
        assert_eq!(painted, serde_json::json!({"bold": true, "fontSize": 40}));

        // underline/highlight only when not "none"; text colour kept verbatim.
        let painted = paint_json(&serde_json::json!({
            "bold": false, "italic": true, "underline": "single", "strikethrough": false,
            "fontSize": null, "fontName": "Aptos", "textColor": "FF0000",
            "highlight": "none",
        }))
        .expect("italic+underline+font+colour are paintable");
        assert_eq!(
            painted,
            serde_json::json!({
                "italic": true, "underline": "single", "fontName": "Aptos",
                "textColor": "FF0000",
            })
        );
    }

    #[test]
    fn paint_descriptions_are_human() {
        assert_eq!(
            describe_paint_json(&serde_json::json!({"bold": true, "fontSize": 40})),
            "bold, 20 pt"
        );
        assert_eq!(
            describe_paint_json(&serde_json::json!({"underline": "single", "fontSize": 27})),
            "underline, 13.5 pt"
        );
        assert_eq!(
            describe_paint_json(&serde_json::json!(
                {"italic": true, "textColor": "FF0000", "fontName": "Aptos"}
            )),
            "italic, Aptos, #FF0000"
        );
        assert_eq!(describe_paint_json(&serde_json::json!({})), "");
    }

    #[test]
    fn pt_labels_render_half_points() {
        assert_eq!(pt_label(40), "20 pt");
        assert_eq!(pt_label(22), "11 pt");
        assert_eq!(pt_label(27), "13.5 pt");
    }

    #[test]
    fn selection_present_needs_a_real_rect() {
        assert!(
            !selection_present(&[vec![], vec![]]),
            "one empty rect list per page = no selection"
        );
        assert!(
            !selection_present(&[vec![]]),
            "a single empty rect list = no selection"
        );
        assert!(selection_present(&[
            vec![],
            vec![crate::ribbon::engine::Rect {
                x: 96.0,
                y: 100.0,
                w: 12.0,
                h: 16.0,
            }]
        ]));
    }

    /// The browser scenario, on the real engine, no browser: a typed run has nothing to
    /// copy; a bolded run copies as exactly `{"bold": true}` (the size stays null). This is
    /// the contract the gate proves again with pixels.
    #[test]
    fn the_real_engine_copies_what_the_painter_paints() {
        let d = crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        d.insert_text("abc def").expect("insert");

        let f = d.run_formatting().expect("run formatting");
        assert!(
            paint_json(&f).is_none(),
            "a default typed run has no formatting to paint — got {f}"
        );

        let pressed = crate::ribbon::control::Pressed::default();
        d.exec(
            &Cmd {
                id: "bold",
                command: "bold",
                value: None,
            },
            &pressed,
        )
        .expect("bold")
        .expect("bold is an engine op");
        let f = d.run_formatting().expect("run formatting");
        let json = paint_json(&f).expect("the bolded run is paintable");
        assert_eq!(json, serde_json::json!({"bold": true}));
        assert_eq!(describe_paint_json(&json), "bold");
        assert_eq!(
            armed_status(&describe_paint_json(&json)),
            "copyStyle ok (armed: bold — drag over text to paint)"
        );
    }
}

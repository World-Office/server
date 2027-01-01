//! The canvas host: pages rasterized by the engine, the text-input path (keyboard, IME,
//! clipboard), and the caret/selection/gridlines overlay. Same flow as the React
//! `CanvasEditor.tsx`: click → engine hit-test → caret; edit → layout JSON → repaint.
//! Differences are deliberate:
//! typed text goes through `insert_text` (UTF-8 safe), the overlay is positioned DOM nodes (a
//! caret move never re-uploads page pixels), and the clipboard uses native copy/cut/paste events.

use leptos::ev::InputEvent;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{
    ClipboardEvent, HtmlCanvasElement, HtmlElement, HtmlTextAreaElement, KeyboardEvent, MouseEvent,
};

use crate::ribbon::control::{Cmd, Pressed};
use crate::ribbon::engine::{pages_of, pressed_from_formatting, Doc, Rect};

/// Everything the page view needs. `rev` bumps ONLY when page pixels change (→ repaint); the
/// overlay moves many times per second and must not cost a 3.5 MB `putImageData` each time.
#[derive(Clone, Copy)]
pub struct PageView {
    pub pages: RwSignal<Vec<(u32, u32)>>,
    pub rev: RwSignal<u32>,
    pub overlay: RwSignal<Overlay>,
    /// View > Gridlines (`ribbon::ops::view` flips it): the overlay draws the document grid
    /// over every page while it is on. Host-side view state — the engine has no gridlines op
    /// and the pixels are untouched, the grid lives in the DOM overlay like caret/selection.
    pub gridlines: RwSignal<bool>,
    /// Draw > Select (`ribbon::ops::clipboard` arms it): while set, canvas clicks hit-test
    /// shapes (the engine's `draw-select` op) instead of placing the text caret.
    pub selecting_shape: RwSignal<bool>,
}

/// Cheap overlay state, drawn as absolutely-positioned `<div>`s on top of the page canvases.
#[derive(Clone, Default, PartialEq)]
pub struct Overlay {
    /// `(page, x, y)` in canvas px. `page` is the page of the last click — see `Doc::caret_xy`.
    pub caret: Option<(usize, f32, f32)>,
    pub selection: Vec<Vec<Rect>>,
    /// The find dialog's match highlights (light yellow), per page — `ops::find_replace`
    /// sets them from `Doc::range_rects` while Highlight results is on; cleared on close.
    pub find_highlights: Vec<Vec<Rect>>,
}

/// Whether any chart is selected in a layout JSON (the engine's per-page `charts` entries
/// — X-CHART-WIRE): the Chart Design tab's context, read from whatever layout the change
/// produced. `false` for anything that is not a page array (a cursor JSON, an error string).
fn chart_selected_in(layout: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(layout)
        .ok()
        .and_then(|v| {
            v.as_array().map(|pages| {
                pages.iter().any(|p| {
                    p["charts"]
                        .as_array()
                        .map(|cs| cs.iter().any(|c| c["selected"].as_bool().unwrap_or(false)))
                        .unwrap_or(false)
                })
            })
        })
        .unwrap_or(false)
}

impl PageView {
    pub fn new() -> Self {
        Self {
            pages: RwSignal::new(vec![]),
            rev: RwSignal::new(0),
            overlay: RwSignal::new(Overlay::default()),
            gridlines: RwSignal::new(false),
            selecting_shape: RwSignal::new(false),
        }
    }

    /// Apply what every mutating engine call returns (the new layout) and sync the ribbon's
    /// toggled buttons to the formatting at the caret. The ONE place document changes land.
    pub fn refresh(&self, pressed: &Pressed, d: &Doc, layout: &str) {
        // Only a page layout (top-level array) can change pixels. `{}` (engine no-op), a cursor
        // JSON or `""` just move the caret/selection — never a putImageData.
        let pages = pages_of(layout);
        if !pages.is_empty() {
            self.pages.set(pages);
            self.rev.update(|r| *r += 1);
            // CE-PRESENCE: the remote cursor flags resolve against this layout. A no-op while
            // the co-edit cursor store is empty (solo never stores the JSON).
            crate::ribbon::ops::coedit::note_layout(layout);
        }
        // The Chart Design tab's context (X-CHART-WIRE) follows the ENGINE's selection: the
        // layout's per-page `charts` entries carry each chart's `selected` flag — insert-chart
        // selects its chart (Word's fresh-insert selection, the tab opens), the click gesture
        // and every other layout change keep it in step. Only a real flip re-renders.
        crate::set_chart_selected(chart_selected_in(layout));
        self.sync_overlay(pressed, d);
    }

    /// Caret + selection from the engine, ribbon toggles from the formatting at the caret.
    /// For moves that change no pixels (click, drag-select): the overlay is DOM, the canvas stays.
    /// The find dialog's match highlights are KEPT (they are this module's own state, and a
    /// sync must not silently drop them).
    pub fn sync_overlay(&self, pressed: &Pressed, d: &Doc) {
        let page = self
            .overlay
            .try_with(|o| o.caret.map_or(0, |c| c.0))
            .unwrap_or(0);
        let find_highlights = self
            .overlay
            .try_with(|o| o.find_highlights.clone())
            .unwrap_or_default();
        let selection = d.selection_rects();
        let selecting = selection.iter().flatten().next().is_some();
        self.overlay.set(Overlay {
            // OnlyOffice hides the caret while a selection is shown.
            caret: if selecting {
                None
            } else {
                d.caret_xy().map(|(x, y)| (page, x, y))
            },
            selection,
            find_highlights,
        });
        if let Ok(f) = d.run_formatting() {
            // The caret's run formatting, plus the chart elements the document's current chart
            // shows (X-CHART2-WIRE — the Chart Elements checklist's ☑/☐, reported by the chart
            // module from the engine model; a no-op chain while no chart op has run).
            pressed.set(
                pressed_from_formatting(&f)
                    .into_iter()
                    .chain(crate::ribbon::ops::chart::pressed_elements())
                    .collect(),
            );
        }
        // CE-CLIENT: the caret is also a co-edit cursor frame (deduped in the link; a
        // no-op when not in a session). The engine's cursor JSON has no selection end,
        // so the frame is a collapsed caret — best-effort, like the rest of the link.
        crate::ribbon::ops::coedit::publish_cursor(d.cursor_path_json(), None);
    }

    /// The find dialog's match highlights, per page (light yellow). Empty = cleared.
    pub fn set_find_highlights(&self, rects: Vec<Vec<Rect>>) {
        self.overlay.update(|o| o.find_highlights = rects);
    }
}

/// Keys the engine handles itself (the rest are plain text or left to the browser). Only these
/// get `prevent_default` — Tab, F-keys and Alt combos must keep their browser behaviour (the
/// OO shortcut table in `ribbon::shortcuts` is the one sanctioned exception: its Alt combos are
/// the editor's own, and it `prevent_default`s them itself).
const ENGINE_KEYS: [&str; 9] = [
    "Enter",
    "Backspace",
    "Delete",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "ArrowDown",
    "Home",
    "End",
];

/// Ctrl/⌘ combos `handle_key_event` implements (lib.rs ctrl branch). The OO shortcut table
/// (`ribbon::shortcuts`, S-WIRE) is asked FIRST and dispatches its combos on the ribbon's
/// command bus; everything else — Ctrl+S, Ctrl+P… — stays with the browser rather than
/// becoming an engine no-op.
const ENGINE_CTRL: [&str; 6] = ["a", "z", "y", "b", "i", "u"];

/// Whether a keydown edits the document — Viewing mode refuses exactly these. Navigation,
/// selection (Ctrl+A) and bare modifiers only move or select.
fn edits_document(key: &str, ctrl: bool) -> bool {
    if ctrl {
        return matches!(
            key.to_ascii_lowercase().as_str(),
            "b" | "i" | "u" | "z" | "y"
        );
    }
    matches!(key, "Enter" | "Backspace" | "Delete" | "Tab")
}

fn input_el() -> Option<HtmlTextAreaElement> {
    window()
        .document()?
        .get_element_by_id("ime-bridge")?
        .dyn_into()
        .ok()
}

/// The viewport point the context menu opens at for the keyboard (Shift+F10): the caret's
/// own position when the overlay shows one, else the first page's centre — the menu is the
/// canvas's own (`context_menu.rs`'s window `contextmenu` listener), so this only supplies
/// WHERE, exactly like a right-click's client coordinates.
#[cfg(target_arch = "wasm32")]
fn ctx_menu_point() -> (f64, f64) {
    let doc = window().document();
    let rect = |sel: &str| {
        doc.as_ref()
            .and_then(|d| d.query_selector(sel).ok().flatten())
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
            .map(|el| el.get_bounding_client_rect())
    };
    rect(".caret")
        .map(|r| (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0))
        .or_else(|| {
            rect(".page canvas").map(|r| (r.x() + r.width() / 2.0, r.y() + r.height() / 3.0))
        })
        .unwrap_or_else(|| {
            let w = window();
            (
                w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(400.0) / 2.0,
                w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(300.0) / 2.0,
            )
        })
}

/// Host twin: no DOM under `cargo test` — the lane is browser-only.
#[cfg(not(target_arch = "wasm32"))]
fn ctx_menu_point() -> (f64, f64) {
    (200.0, 200.0)
}

/// Everything an input handler needs, by copy (all signals + the `u32` document handle).
#[derive(Clone, Copy)]
struct Host {
    doc: u32,
    view: PageView,
    pressed: Pressed,
    status: RwSignal<String>,
    blink: RwSignal<bool>,
    /// Text inserted into the document through this input element (IME commits, typed text,
    /// `input`-event text, paste) — the IME gate reads these (`#ime-out`).
    composed: RwSignal<String>,
    committed: RwSignal<String>,
    /// The ribbon's command bus: an OO shortcut (`ribbon::shortcuts`) dispatches its command
    /// here exactly as its button does — `lib.rs`'s effect runs the one dispatch.
    cmd: RwSignal<Option<Cmd>>,
}

impl Host {
    /// A document change ended: new layout in, or the failure reported loudly.
    fn apply(self, r: Result<String, String>, what: &str) {
        match r {
            Ok(l) => {
                self.view
                    .refresh(&self.pressed, &Doc::from_handle(self.doc), &l);
                self.blink.set(true); // caret visible immediately after every edit
                self.status.set(format!("{what} ok"));
            }
            Err(e) => self.status.set(format!("{what} failed — {e}")),
        }
    }

    /// Viewing mode refuses what edits the document and keeps what only moves or selects —
    /// Word's Viewing mode still scrolls and selects. Records the honest status and answers
    /// `true` when refused.
    fn refused(self, what: &str) -> bool {
        if crate::is_edit_mode() {
            return false;
        }
        self.status
            .set(format!("{what} failed — the document is in Viewing mode"));
        true
    }

    /// Keydown: the OO shortcut table first (a bound combo is its button's command on the bus),
    /// then navigation/edit keys and engine Ctrl combos only. Printable characters are NOT
    /// handled here — the browser types them into the textarea and `input` delivers them, which
    /// is also the only signal mobile keyboards, dictation and emoji pickers send (no keydown).
    fn key(self, e: KeyboardEvent) {
        if e.is_composing() {
            return; // IME in flight: `compositionend` commits
        }
        let key = e.key();
        let ctrl = e.ctrl_key() || e.meta_key();
        // S-WIRE: the OO shortcut table answers BEFORE the Alt bail below — its Ctrl+Alt+… and
        // Alt+; combos belong to the editor, not the browser. The dispatch is the button's own
        // (one bus, one handler per op); Viewing mode refuses the document-writing rows like
        // it refuses Ctrl+B, with the same honest status.
        if let Some(b) = crate::ribbon::shortcuts::lookup(&key, ctrl, e.alt_key(), e.shift_key()) {
            e.prevent_default();
            if b.edits && self.refused(b.command) {
                return;
            }
            self.cmd.set(Some(b.command()));
            return;
        }
        // OO's OpenContextMenu (Shift+F10): the keyboard twin of the canvas's own
        // contextmenu path — the menu opens through the SAME opener the right-click's
        // window listener uses (context_menu.rs), so a shortcut and a right-click are ONE
        // menu, never a second handler. The point is the caret's own viewport position
        // (Word opens the menu where the caret is), falling back to the page centre.
        if key == "F10" && e.shift_key() && !ctrl && !e.alt_key() {
            e.prevent_default();
            let (x, y) = ctx_menu_point();
            crate::ribbon::context_menu::open_keyboard_at(self.doc, x, y);
            return;
        }
        if e.alt_key() {
            return; // Alt belongs to the browser
        }
        if edits_document(&key, ctrl) && self.refused(&format!("key {key}")) {
            e.prevent_default();
            return;
        }
        // Clipboard keys stay native so the textarea fires copy/cut/paste — no permission prompt.
        if ctrl && matches!(key.as_str(), "c" | "C" | "x" | "X" | "v" | "V") {
            return;
        }
        let ours = if ctrl {
            key.len() == 1 && ENGINE_CTRL.contains(&key.to_ascii_lowercase().as_str())
        } else {
            ENGINE_KEYS.contains(&key.as_str())
        };
        if !ours {
            return;
        }
        e.prevent_default();
        let d = Doc::from_handle(self.doc);
        let at = d.cursor_path_json();
        let result = d.key(&key, ctrl, e.shift_key());
        // CE-CLIENT: Backspace/Delete are model deletions — ship them (a no-op when not
        // in a session). Everything else (navigation, undo/redo) stays local.
        if result.is_ok() {
            crate::ribbon::ops::coedit::publish_key_delete(&key, at);
        }
        self.apply(result, &format!("key {key}"));
    }

    /// Text the browser put into the textarea: typed characters, mobile keyboards, dictation,
    /// emoji pickers, CDP `insertText`. Composition text is skipped — `compositionend` commits
    /// it once (Safari re-delivers it afterwards as `insertFromComposition`).
    fn input(self, e: InputEvent) {
        let kind = e.input_type();
        if !self.composed.get().is_empty() || e.is_composing() || kind.ends_with("Composition") {
            return;
        }
        if let Some(text) = e.data().filter(|t| !t.is_empty()) {
            self.insert(&text, "insert");
        }
    }

    /// Soft keyboards delete via `beforeinput` (often without a keydown the engine could see).
    fn beforeinput(self, e: InputEvent) {
        let kind = e.input_type();
        let key = match kind.as_str() {
            "deleteContentBackward" | "deleteWordBackward" => "Backspace",
            "deleteContentForward" | "deleteWordForward" => "Delete",
            _ => return,
        };
        e.prevent_default();
        if self.refused(&format!("key {key}")) {
            return;
        }
        self.apply(
            Doc::from_handle(self.doc).key(key, false, false),
            &format!("key {key}"),
        );
    }

    /// Text from the input channel: drain the textarea (the document holds the text), record it
    /// for the IME gate, insert through the engine.
    fn insert(self, text: &str, what: &str) {
        if let Some(t) = input_el() {
            t.set_value("");
        }
        if self.refused(what) {
            return;
        }
        self.committed.update(|c| c.push_str(text));
        let d = Doc::from_handle(self.doc);
        let at = d.cursor_path_json(); // the PRE-insert caret: where the text lands
        let result = d.insert_text(text);
        if result.is_ok() {
            crate::ribbon::ops::coedit::publish_insert(at, text);
        }
        self.apply(result, what);
    }

    /// `(x, y)` in canvas px: CSS px corrected for any CSS scaling of the canvas.
    fn page_xy(e: &MouseEvent, c: &HtmlCanvasElement) -> (f32, f32) {
        let r = c.get_bounding_client_rect();
        (
            ((e.client_x() as f32 - r.left() as f32) * c.width() as f32 / r.width() as f32)
                .max(0.0),
            ((e.client_y() as f32 - r.top() as f32) * c.height() as f32 / r.height() as f32)
                .max(0.0),
        )
    }

    fn click(self, page: usize, e: &MouseEvent, c: &HtmlCanvasElement) {
        // The click gestures are LEFT-button work (Word's rule): a right-click
        // opens the context menu WITHOUT acting — the text selection and the
        // engine's chart/shape selection survive it, which is exactly what the
        // menu rows then act on. (X-CTX3-WIRE: the right-click's mousedown used
        // to run the caret click too and collapsed a selected range before the
        // menu opened — the menu rows saw "nothing selected".)
        if e.button() != 0 {
            return;
        }
        let (x, y) = Self::page_xy(e, c);
        let d = Doc::from_handle(self.doc);
        // The chart click gesture (X-CHART-WIRE): a hit on a chart's painted rect selects the
        // chart — the repaint carries its selection ring — and the Chart Design tab's
        // `chartSelected` context flips on (refresh syncs it from the layout). A miss
        // clears the selection and falls through to the text-caret path, like Word's
        // click: the chart lets go, the caret lands.
        if let Some(layout) = d.select_chart(x, y) {
            self.view.refresh(&self.pressed, &d, &layout);
            if chart_selected_in(&layout) {
                self.status.set("chart selected".to_string());
                return;
            }
            self.status.set("chart deselected".to_string());
        }
        // The select tool is armed: hit-test the shapes (the engine's draw-select op
        // paints the selection ring in the next layout) — the text caret stays put. The
        // op succeeds on a miss too (it clears the selection), so the answer is read from
        // the model: how many shapes are selected NOW decides the status. A miss says so
        // in its own words — never "shape selected" for a click that selected nothing.
        if self.view.selecting_shape.try_get().unwrap_or(false) {
            if let Some(layout) = d.draw_select(x, y, e.shift_key()) {
                self.view.refresh(&self.pressed, &d, &layout);
                let selected = d
                    .model()
                    .ok()
                    .and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok())
                    .and_then(|m| {
                        m.get("shapes")?.as_array().map(|a| {
                            a.iter()
                                .filter(|s| {
                                    s.get("selected").and_then(|v| v.as_bool()).unwrap_or(false)
                                })
                                .count()
                        })
                    })
                    .unwrap_or(0);
                self.status.set(match selected {
                    0 => "no shape at that point".to_string(),
                    1 => "shape selected".to_string(),
                    n => format!("{n} shapes selected"),
                });
                return;
            }
            self.status.set("no shape at that point".to_string());
            return;
        }
        match d.click(page as u32, x, y) {
            Ok(c) if c.found => {
                self.view
                    .overlay
                    .update(|o| o.caret = Some((page, c.x, c.y)));
                self.view.sync_overlay(&self.pressed, &d);
                self.status.set("click ok".to_string());
            }
            Ok(_) => self.status.set("click missed the text".to_string()),
            Err(err) => self.status.set(format!("click failed — {err}")),
        }
    }

    fn drag(self, page: usize, e: &MouseEvent, c: &HtmlCanvasElement) {
        if e.buttons() & 1 == 0 {
            return;
        }
        let (x, y) = Self::page_xy(e, c);
        let d = Doc::from_handle(self.doc);
        match d.drag(page as u32, x, y) {
            Ok(()) => {
                self.view.sync_overlay(&self.pressed, &d);
                self.status.set("select ok".to_string());
            }
            Err(err) => self.status.set(format!("select failed — {err}")),
        }
    }

    /// Double-click: the layout re-paints (the engine store the anchor/caret), the ribbon
    /// pressed state follows the word's formatting — same contract as a drag selection.
    fn dblclick(self, page: usize, e: &MouseEvent, c: &HtmlCanvasElement) {
        let (x, y) = Self::page_xy(e, c);
        let d = Doc::from_handle(self.doc);
        match d.select_word(page as u32, x, y) {
            Ok(layout) => {
                self.view.refresh(&self.pressed, &d, &layout);
                self.status.set("word selected".to_string());
            }
            Err(err) => self.status.set(format!("select word failed — {err}")),
        }
    }

    fn copy(self, e: &ClipboardEvent) {
        let text = Doc::from_handle(self.doc).selected_text();
        if !text.is_empty() {
            if let Some(dt) = e.clipboard_data() {
                let _ = dt.set_data("text/plain", &text);
            }
            e.prevent_default();
        }
    }
}

/// Upload one page's RGBA bytes into its `<canvas>`.
fn paint(c: &HtmlCanvasElement, doc: u32, page: u32, w: u32, h: u32) -> Result<(), String> {
    let ctx = c
        .get_context("2d")
        .map_err(|e| format!("2d context: {e:?}"))?
        .ok_or("no 2d context")?
        .dyn_into::<web_sys::CanvasRenderingContext2d>()
        .map_err(|_| "not a 2d context".to_string())?;
    let px = Doc::from_handle(doc).page_rgba(page, w, h)?;
    // `ImageData(data, sw)`: the height follows from the byte length (w×h×4).
    let img =
        web_sys::ImageData::new_with_u8_clamped_array(wasm_bindgen::Clamped(px.as_slice()), w)
            .map_err(|e| format!("ImageData {w}×{h}: {e:?}"))?;
    ctx.put_image_data(&img, 0.0, 0.0)
        .map_err(|e| format!("putImageData {w}×{h}: {e:?}"))
}

/// Focus the input textarea (the editor's keyboard/IME target) by its fixed id. Also called
/// after every ribbon command: ribbon buttons take focus on click, the document must keep it.
pub(crate) fn focus_input() {
    let _ = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("ime-bridge"))
        .map(|e| e.dyn_into::<HtmlElement>().map(|t| t.focus()));
}

fn px(v: f32) -> String {
    format!("{}px", (v * 100.0).round() / 100.0)
}

fn rect_style(r: Rect) -> String {
    format!(
        "left:{};top:{};width:{};height:{}",
        px(r.x),
        px(r.y),
        px(r.w),
        px(r.h)
    )
}

/// Grid spacing: half an inch at 96 dpi — Word's default document grid.
const GRID_STEP_PX: i32 = 48;
/// Grid line colour: a hairline grey that reads against the white paper without competing
/// with the text.
const GRID_LINE: &str = "rgba(0,0,0,0.14)";

/// The gridlines overlay's inline style: 1 px lines every [`GRID_STEP_PX`] px in both
/// directions over the whole page. Inline (like the `.sel` rects, not a CSS file), and drawn
/// inside `.page` so it scales with the CSS zoom exactly like the canvas underneath;
/// `pointer-events: none` keeps clicks on the canvas.
fn grid_style() -> String {
    format!(
        "position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none;\
         background-image:repeating-linear-gradient(to right,{line} 0,{line} 1px,transparent 1px,{step}px),\
         repeating-linear-gradient(to bottom,{line} 0,{line} 1px,transparent 1px,{step}px)",
        line = GRID_LINE,
        step = GRID_STEP_PX,
    )
}

/// One page: the raster plus its selection rects and caret. Repaints when `view.rev` moves.
#[component]
fn PageCanvas(page: usize, w: u32, h: u32, host: Host) -> impl IntoView {
    let canvas: NodeRef<leptos::html::Canvas> = NodeRef::new();
    Effect::new(move |_| {
        host.view.rev.track();
        if let Some(c) = canvas.get() {
            if let Err(e) = paint(&c, host.doc, page as u32, w, h) {
                host.status
                    .set(format!("paint page {} failed — {e}", page + 1));
            }
        }
    });
    view! {
        // ponytail: w/h are fixed at mount — page setup (orientation, paper size) is not wired.
        <div class="page" style=format!("width:{}px;height:{}px", w, h)
            on:mousedown=move |e: MouseEvent| {
                e.prevent_default();
                focus_input();
                host.click(page, &e, &canvas.get().expect("page canvas"));
            }
            on:mousemove=move |e: MouseEvent| {
                host.drag(page, &e, &canvas.get().expect("page canvas"))
            }
            on:dblclick=move |e: MouseEvent| {
                e.prevent_default();
                host.dblclick(page, &e, &canvas.get().expect("page canvas"));
            }
        >
            <canvas node_ref=canvas width=w height=h></canvas>
            <Show when=move || host.view.gridlines.get()>
                <div class="gridlines" style=grid_style()></div>
            </Show>
            // The find dialog's match highlights (light yellow) — under the selection so a
            // selected match still reads as selected.
            <For
                each=move || {
                    host.view.overlay.with(|o| o.find_highlights.get(page).cloned().unwrap_or_default())
                        .into_iter()
                        .enumerate()
                        .collect::<Vec<_>>()
                }
                key=|(i, r)| (*i, rect_style(*r))
                children=move |(_, r)| view! {
                    <div class="find-hl" style=rect_style(r)></div>
                }
            />
            <For
                each=move || {
                    host.view.overlay.with(|o| o.selection.get(page).cloned().unwrap_or_default())
                        .into_iter()
                        .enumerate()
                        .collect::<Vec<_>>()
                }
                key=|(i, r)| (*i, rect_style(*r))
                children=move |(_, r)| view! {
                    <div class="sel" style=rect_style(r)></div>
                }
            />
            <Show when=move || host.view.overlay.with(|o| o.caret.is_some_and(|c| c.0 == page))>
                <div class="caret" class:off=move || !host.blink.get()
                    style=move || host.view.overlay.with(|o| match o.caret {
                        Some((_, x, y)) => format!("left:{};top:{}", px(x), px(y)),
                        None => String::new(),
                    })
                ></div>
            </Show>
            // CE-PRESENCE: the remote participants' named cursor flags on THIS page. Mounts
            // nothing while the co-edit cursor store is empty (solo = zero ink).
            <crate::ribbon::ops::presence::RemoteFlags page />
        </div>
    }
}

/// Caret blink. Leptos 0.8 ships no interval helper, so this is the platform's. The closure
/// outlives the call (`forget`): the editor lives as long as the page.
fn blink_every(blink: RwSignal<bool>, ms: i32) {
    let cb = Closure::<dyn FnMut()>::wrap(Box::new(move || blink.update(|b| *b = !*b)));
    if let Some(w) = web_sys::window() {
        let _ = w.set_interval_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            ms,
        );
    }
    cb.forget();
}

/// The document area: a hidden textarea as the focus target (keyboard + IME + clipboard events)
/// and one `<canvas>` per page. `cmd` is the ribbon's command bus — the OO shortcuts
/// (`ribbon::shortcuts`) dispatch their button's command through it.
#[component]
pub fn Editor(
    doc: u32,
    view: PageView,
    pressed: Pressed,
    status: RwSignal<String>,
    cmd: RwSignal<Option<Cmd>>,
) -> impl IntoView {
    // CE-CLIENT: bind the view seam to the co-edit link (a no-op binding on plain boots
    // — the link only ever joins on a WOPI boot) and the caret store for remote cursors.
    crate::ribbon::ops::coedit::bind_view(view, pressed, status);
    let host = Host {
        doc,
        view,
        pressed,
        status,
        blink: RwSignal::new(true),
        composed: RwSignal::new(String::new()),
        committed: RwSignal::new(String::new()),
        cmd,
    };
    // Caret blink at the React host's cadence.
    blink_every(host.blink, 530);

    view! {
        <div class="pages" role="region" aria-label="Document">
            <textarea
                id="ime-bridge"
                aria-label="Document text input"
                style="position:fixed;left:0;top:0;width:1px;height:1px;opacity:0.01;outline:none"
                on:keydown=move |e: KeyboardEvent| host.key(e)
                on:input=move |e: web_sys::Event| host.input(e.unchecked_into())
                on:beforeinput=move |e: InputEvent| host.beforeinput(e)
                on:compositionstart=move |e| host.composed.set(e.data().unwrap_or_default())
                on:compositionupdate=move |e| host.composed.set(e.data().unwrap_or_default())
                on:compositionend=move |e| {
                    host.composed.set(String::new());
                    let text = e.data().unwrap_or_default();
                    if !text.is_empty() {
                        host.insert(&text, "ime commit");
                    }
                }
                // Native clipboard events: no permission prompt, unlike navigator.clipboard.
                on:copy=move |e: ClipboardEvent| host.copy(&e)
                on:cut=move |e: ClipboardEvent| {
                    host.copy(&e);
                    if host.refused("cut") {
                        return;
                    }
                    host.apply(Doc::from_handle(doc).delete_selection(), "cut");
                }
                on:paste=move |e: ClipboardEvent| {
                    if host.refused("paste") {
                        e.prevent_default(); // not into the textarea either: it would commit later
                        return;
                    }
                    let text = e.clipboard_data().and_then(|dt| dt.get_data("text/plain").ok())
                        .unwrap_or_default();
                    if !text.is_empty() {
                        e.prevent_default();
                        host.committed.update(|c| c.push_str(&text));
                        host.apply(Doc::from_handle(doc).insert_text(&text), "paste");
                    }
                }
            ></textarea>
            <output id="ime-out" data-composed=move || host.composed.get() data-committed=move || host.committed.get()></output>
            <For
                each=move || { host.view.pages.get().into_iter().enumerate().collect::<Vec<_>>() }
                key=|(i, _)| *i
                children=move |(i, (w, h))| view! { <PageCanvas page=i w h host/> }
            />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gridlines overlay: a half-inch grid in both directions, over the whole page,
    /// transparent to clicks.
    #[test]
    fn gridlines_style_draws_a_half_inch_grid() {
        let s = super::grid_style();
        assert!(s.contains("repeating-linear-gradient(to right"), "{s}");
        assert!(s.contains("repeating-linear-gradient(to bottom"), "{s}");
        assert!(s.contains("48px"), "{s}");
        assert!(s.contains("position:absolute"), "{s}");
        assert!(s.contains("pointer-events:none"), "{s}");
    }

    /// The flag the View > Gridlines toggle flips starts off (the spec's default) and lives
    /// on the view, so every mounted page canvas sees the same state.
    #[test]
    fn gridlines_flag_starts_off() {
        let v = super::PageView::new();
        assert!(!v.gridlines.get());
        v.gridlines.set(true);
        assert!(v.gridlines.get());
    }

    /// Viewing mode refuses the keys that edit and keeps the ones that only move or select.
    #[test]
    fn only_editing_keys_edit_the_document() {
        for key in ["Enter", "Backspace", "Delete", "Tab"] {
            assert!(edits_document(key, false), "{key} edits");
        }
        for key in [
            "ArrowLeft",
            "ArrowRight",
            "ArrowUp",
            "ArrowDown",
            "Home",
            "End",
            "x",
            " ",
        ] {
            assert!(!edits_document(key, false), "{key} only moves or types");
        }
        for key in ["b", "I", "u", "z", "y"] {
            assert!(edits_document(key, true), "Ctrl+{key} edits");
        }
        for key in ["a", "c", "f", "Home"] {
            assert!(
                !edits_document(key, true),
                "Ctrl+{key} only selects or views"
            );
        }
    }
}

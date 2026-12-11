//! Ruler (`ribbon::ops`): `toggleRuler` — the horizontal ruler above the FIRST page.
//!
//! WHAT the user sees: a bar as wide as page 1, sitting directly above it inside `.pages` (the
//! same centered, scrolled and ZOOMED context — `styles/ops-view.css` scales `.page` with
//! `zoom: var(--wo-zoom, 1)`; `styles/ops-ruler.css` gives `#ops-ruler` the same rule, so the
//! bar tracks the page at every factor). It shows
//! 1. the margins as shaded bands (`marginPx` of page 0 from the layout JSON),
//! 2. ticks every 1/8 in (12 px at 96 dpi), longer every 1/2 in, a number every inch,
//! 3. the caret paragraph's indent markers: the left-indent marker at the text's left edge
//!    (the 2nd and later lines' `x`) and the first-line marker at the FIRST line's `x`, both
//!    exposed as `data-left-px` / `data-first-px` on `#ops-ruler` and drawn as-is: the
//!    engine's `lines[].x` is page px (a fresh document's text sits on the margin, measured
//!    96.0 for `marginPx` 96, see `line_x_is_page_relative`), so no margin is added.
//!
//! HOW the markers stay current: a 150 ms `set_interval` while shown (cleared on hide) that
//! re-reads the caret (`wo_renderer_wasm::get_cursor_position`) and re-lays-out
//! (`Doc::relayout` — the live layout of the EDITED model; the selection is kept) ONLY when
//! the caret's paragraph or the view's `rev` (bumped by every repaint) changed. The caret
//! JSON carries `para` (a document-global paragraph index) but no `page`; the layout is
//! flattened page by page in document order, so the global index finds the paragraph — and
//! with it the page — without one.
//!
//! TOGGLE TRUTH: `control.rs`'s checkbox keeps its own click count, initialized from
//! `checked_when` (the spec's `rulerVisible`, default true), while the ruler starts hidden —
//! the two drift, so the module toggles ITS OWN state and then writes the real state back to
//! the checkbox's DOM (`aria-pressed` + the box glyph). Dragging markers is not implemented;
//! the status says so.

use std::cell::{Cell, RefCell};

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["toggleRuler"];

/// Shown / hidden, exactly as the gate asserts them. The parentheticals are TRUE: the markers
/// follow the caret, dragging is not implemented, and hidden really means gone.
const STATUS_SHOWN: &str =
    "toggleRuler ok (shown — markers follow the caret; dragging is not implemented)";
const STATUS_HIDDEN: &str = "toggleRuler ok (hidden)";
/// lib.rs prefixes `"<command> failed — "`: the text must not start with the command name.
const ERR_NO_PANEL: &str = "the ruler panel is not mounted";

/// 96 dpi: an eighth of an inch is 12 px, half an inch 48 px, an inch 96 px.
const PX_PER_EIGHTH: f32 = 12.0;
const PX_PER_INCH: f32 = 96.0;
/// The poll cadence (ms). ponytail: 150 ms poll; a caret signal if editor.rs ever exposes one.
const POLL_MS: i32 = 150;

// ── the panel's state (created in the reactive tree, reached from exec) ───────────────────────

thread_local! {
    static SHOWN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static GEOM: Cell<Option<RwSignal<Geom>>> = const { Cell::new(None) };
    static MARKS: Cell<Option<RwSignal<(f32, f32)>>> = const { Cell::new(None) };
    /// The `set_interval` id (0 = none) and the closure that keeps it alive.
    static TIMER: Cell<i32> = const { Cell::new(0) };
    static POLL: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// `#ops-ruler` was moved into `.pages` (above page 1) — done once, kept forever.
    static MOVED: Cell<bool> = const { Cell::new(false) };
    /// Last poll key: (caret paragraph, view rev). relayout runs only when it changes.
    static LAST: Cell<(Option<usize>, u32)> = const { Cell::new((None, 0)) };
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "toggleRuler" => toggle(ui),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

// ── the command ───────────────────────────────────────────────────────────────────────────────

/// Flip the ruler. The checkbox's `value` ("true"/"false") is NOT trusted: its click count
/// starts from the spec's `rulerVisible` default (true) while the ruler starts hidden, so the
/// stream is inverted; the module owns the truth and syncs the checkbox DOM after every flip.
fn toggle(ui: &Ui) -> Result<String, String> {
    let Some(shown) = SHOWN.with(Cell::get) else {
        return Err(ERR_NO_PANEL.into());
    };
    let now = !shown.get();
    if now {
        // Geometry and markers land BEFORE the bar becomes visible (no flash of defaults).
        mount_node()?;
        poll_once(ui);
        start_poll(*ui);
    } else {
        stop_poll();
    }
    shown.set(now);
    sync_checkbox(now);
    // Ribbon clicks steal focus — the keyboard goes back to the editor.
    crate::editor::focus_input();
    Ok(if now {
        STATUS_SHOWN.into()
    } else {
        STATUS_HIDDEN.into()
    })
}

/// Put `#ops-ruler` inside `.pages`, above page 1 — the same centered, scrolled, zoomed context
/// the page lives in. Leptos owns the node, not its place in the tree; the panels' view is
/// static, so nothing re-renders the old parent while the bar lives in the scroller.
fn mount_node() -> Result<(), String> {
    if MOVED.with(Cell::get) {
        return Ok(());
    }
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let el = doc
        .get_element_by_id("ops-ruler")
        .ok_or("the #ops-ruler node is missing")?;
    let pages = doc
        .query_selector(".pages")
        .map_err(|e| format!("query .pages: {e:?}"))?
        .ok_or("no .pages element")?;
    if el.parent_node().as_ref() != Some(&pages) {
        let first = pages.first_child();
        pages
            .insert_before(&el, first.as_ref())
            .map_err(|e| format!("moving the ruler failed: {e:?}"))?;
    }
    MOVED.with(|c| c.set(true));
    Ok(())
}

/// The checkbox must show the REAL state. `control.rs` renders `aria-pressed` from its own
/// click count and the box glyph from `checked_when` (the ribbon context, which never
/// changes) — after a toggle both are brought back to the truth. The writes stick: the
/// control's reactive attributes only update when ITS signals change (the next click), which
/// happens before this runs.
fn sync_checkbox(shown: bool) {
    let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("ruler"))
    else {
        return; // the View tab is not active — nothing to sync yet
    };
    let Ok(btn) = el.dyn_into::<HtmlElement>() else {
        return;
    };
    let _ = btn.set_attribute("aria-pressed", if shown { "true" } else { "false" });
    if let Ok(Some(glyph)) = btn.query_selector(".box") {
        let text = if shown { "☑" } else { "☐" };
        let _ = glyph
            .dyn_into::<HtmlElement>()
            .map(|g| g.set_text_content(Some(text)));
    }
}

// ── the poll ──────────────────────────────────────────────────────────────────────────────────

/// One tick: re-read the caret, re-lay-out and re-render the markers ONLY when the caret's
/// paragraph or the view's `rev` (bumped by every repaint) changed. A pure cursor move or a
/// selection drag changes neither — no relayout, the selection is untouched.
fn poll_once(ui: &Ui) {
    let Some(geom) = GEOM.with(Cell::get) else {
        return;
    };
    let Some(marks) = MARKS.with(Cell::get) else {
        return;
    };
    let d = ui.doc();
    let para = cursor_para(&d);
    let rev = ui.view.rev.try_get().unwrap_or(0);
    let key = (para, rev);
    if LAST.with(Cell::get) == key {
        return;
    }
    LAST.with(|c| c.set(key));
    let layout = match d.relayout() {
        Ok(l) => l,
        Err(_) => return, // keep the last known geometry; the next tick retries
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&layout) else {
        return;
    };
    if let Some(g) = geom_of(&v) {
        geom.set(g);
    }
    marks.set(para.and_then(|p| marks_of(&v, p)).unwrap_or((0.0, 0.0)));
}

/// The caret's paragraph as the engine reports it (`para`, a document-global index), or None
/// before the first edit/click.
fn cursor_para(d: &Doc) -> Option<usize> {
    let raw = wo_renderer_wasm::get_cursor_position(d.handle());
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.get("para").and_then(|p| p.as_u64()).map(|p| p as usize)
}

fn start_poll(ui: Ui) {
    stop_poll();
    let cb = Closure::<dyn FnMut()>::wrap(Box::new(move || poll_once(&ui)));
    if let Some(w) = web_sys::window() {
        if let Ok(id) = w.set_interval_with_callback_and_timeout_and_arguments_0(
            cb.as_ref().unchecked_ref(),
            POLL_MS,
        ) {
            TIMER.with(|t| t.set(id));
            POLL.with(|c| *c.borrow_mut() = Some(cb)); // keeps the closure alive
        }
    }
}

fn stop_poll() {
    let id = TIMER.with(Cell::get);
    if id != 0 {
        if let Some(w) = web_sys::window() {
            w.clear_interval_with_handle(id); // returns ()
        }
        TIMER.with(|t| t.set(0));
    }
    POLL.with(|c| {
        c.borrow_mut().take();
    });
}

// ── pure geometry (host-tested) ───────────────────────────────────────────────────────────────

/// The ruler's page geometry, from the layout JSON (page 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geom {
    /// Page width in layout px (793 for A4 at 96 dpi).
    pub width_px: f32,
    /// The left/right margin band, in the same px (96 for 1").
    pub margin_px: f32,
}

impl Default for Geom {
    fn default() -> Self {
        Self {
            width_px: 793.0,
            margin_px: 96.0,
        }
    }
}

impl Geom {
    /// The width between the margin bands.
    pub fn content_w(&self) -> f32 {
        (self.width_px - 2.0 * self.margin_px).max(0.0)
    }
}

/// Tick positions across `content_w` px, as `(x from the content edge, level)`: level 1 an
/// eighth of an inch, 2 a half, 3 a full inch (a number joins it — see [`inch_marks`]).
pub fn ticks(content_w: f32) -> Vec<(f32, u8)> {
    if !content_w.is_finite() || content_w <= 0.0 {
        return Vec::new();
    }
    let eighths = (content_w / PX_PER_EIGHTH).floor() as i64;
    (0..=eighths)
        .map(|k| {
            let level = if k % 8 == 0 {
                3 // 96 px = 1"
            } else if k % 4 == 0 {
                2 // 48 px = 1/2"
            } else {
                1 // 12 px = 1/8"
            };
            (k as f32 * PX_PER_EIGHTH, level)
        })
        .collect()
}

/// The inch numbers: `(x from the content edge, n)`, one every 96 px, starting at 1.
pub fn inch_marks(content_w: f32) -> Vec<(f32, u32)> {
    if !content_w.is_finite() || content_w <= 0.0 {
        return Vec::new();
    }
    let mut v = Vec::new();
    let mut n: u32 = 1;
    while n as f32 * PX_PER_INCH <= content_w {
        v.push((n as f32 * PX_PER_INCH, n));
        n += 1;
    }
    v
}

/// Page 0's `(width, marginPx)` from a layout JSON array.
pub fn geom_of(v: &serde_json::Value) -> Option<Geom> {
    let p = v.as_array()?.first()?;
    Some(Geom {
        width_px: p["width"].as_f64()? as f32,
        margin_px: p["marginPx"].as_f64()? as f32,
    })
}

/// The caret paragraph's `(left, first)` indent in page px, as the engine reports them: `first` is the FIRST
/// line's `x`, `left` the 2nd and later lines' `x` (a single-line paragraph has no later line —
/// its text edge is the first line's). `para` is the engine's document-global paragraph index;
/// the layout is flattened page by page in document order, which is the same sequence.
pub fn marks_of(v: &serde_json::Value, para: usize) -> Option<(f32, f32)> {
    let lines = v
        .as_array()?
        .iter()
        .filter_map(|p| p["paragraphs"].as_array())
        .flatten()
        .nth(para)?
        .get("lines")?
        .as_array()?;
    let x_of = |l: &serde_json::Value| l["x"].as_f64().map(|x| x as f32);
    let first = x_of(lines.first()?)?;
    let left = lines.get(1).and_then(x_of).unwrap_or(first);
    Some((left, first))
}

/// A px number for styles and the `data-*` attributes: `0`, `48`, `12.5` — no exponent noise.
pub fn px_str(v: f32) -> String {
    format!("{}", (v * 100.0).round() / 100.0)
}

// ── the panel ─────────────────────────────────────────────────────────────────────────────────

/// The module's stylesheet. `index.html` links one file per module; this module ships its own
/// so it is in effect regardless of that list (a `<style>` element applies wherever it sits).
const CSS: &str = include_str!("../../../styles/ops-ruler.css");

/// Hosts the ruler state: `shown`, the geometry (width + margin from the layout JSON) and the
/// two markers. Hidden it takes no room; shown it is as wide as the page, above page 1.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // A signal can only be created inside the reactive tree: this is the one place.
    let shown = RwSignal::new(false);
    let geom = RwSignal::new(Geom::default());
    let marks = RwSignal::new((0.0f32, 0.0f32));
    SHOWN.with(|c| c.set(Some(shown)));
    GEOM.with(|c| c.set(Some(geom)));
    MARKS.with(|c| c.set(Some(marks)));
    let _ = &ui; // the poll reaches the engine through Ui; the panel only hosts the signals

    // Absolute positions (margin offset folded in) so the For children stay self-contained.
    let ticks_at = Memo::new(move |_| {
        let g = geom.get();
        ticks(g.content_w())
            .into_iter()
            .map(|(x, l)| (g.margin_px + x, l))
            .collect::<Vec<_>>()
    });
    let inches_at = Memo::new(move |_| {
        let g = geom.get();
        inch_marks(g.content_w())
            .into_iter()
            .map(|(x, n)| (g.margin_px + x, n))
            .collect::<Vec<_>>()
    });
    // (left band, right band x), absolute px
    let bands = Memo::new(move |_| {
        let g = geom.get();
        (g.margin_px, g.width_px - g.margin_px)
    });
    // The markers are the one position that comes from the engine — already page px.
    let markers = Memo::new(move |_| marks.get());

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-ruler" class:shown=move || shown.get()
            title="Ruler (View tab)"
            style=move || format!("width:{}px", geom.get().width_px.round())
            data-left-px=move || px_str(marks.get().0)
            data-first-px=move || px_str(marks.get().1)
        >
            <div class="rl-band" style=move || format!("left:0;width:{}px", px_str(bands.get().0))></div>
            <div class="rl-band" style=move || format!("left:{}px;width:{}px", px_str(bands.get().1), px_str(bands.get().0))></div>
            <For each=move || { ticks_at.get().into_iter().enumerate().collect::<Vec<_>>() }
                key=|(i, _)| *i
                children=move |(_, (x, level))| view! {
                    <div class="rl-tick" class:half=level == 2 class:inch=level == 3
                        style=format!("left:{}px", px_str(x))></div>
                }
            />
            <For each=move || { inches_at.get().into_iter().enumerate().collect::<Vec<_>>() }
                key=|(i, _)| *i
                children=move |(_, (x, n))| view! {
                    <div class="rl-num" style=format!("left:{}px", px_str(x))>{n}</div>
                }
            />
            <div class="rl-mark rl-mark-first" title="First-line indent"
                style=move || format!("left:{}px", px_str(markers.get().1))></div>
            <div class="rl-mark rl-mark-left" title="Left indent"
                style=move || format!("left:{}px", px_str(markers.get().0))></div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The status texts are a frozen contract (ADR-F4): the two `ok`s exact, an `Err` never the
    /// command name and never a fake success.
    #[test]
    fn status_texts_are_honest() {
        assert_eq!(
            STATUS_SHOWN,
            "toggleRuler ok (shown — markers follow the caret; dragging is not implemented)"
        );
        assert_eq!(STATUS_HIDDEN, "toggleRuler ok (hidden)");
        assert!(
            !ERR_NO_PANEL.starts_with("toggleRuler"),
            "Err for toggleRuler must not start with the command name: {ERR_NO_PANEL:?}"
        );
        assert!(!ERR_NO_PANEL.contains(" ok "), "Err must not claim success");
    }

    #[test]
    fn ticks_span_the_content_area() {
        let t = ticks(601.0);
        assert_eq!(t.len(), 51, "0..600 px in 12 px steps — got {:?}", t.len());
        assert_eq!(t[0], (0.0, 3), "the content edge is an inch mark");
        assert_eq!(t[1], (12.0, 1), "1/8 in");
        assert_eq!(t[4], (48.0, 2), "1/2 in");
        assert_eq!(t[8], (96.0, 3), "1 in");
        assert_eq!(t[50], (600.0, 1), "600 px = 6.25 in — an eighth mark");
        assert!(ticks(0.0).is_empty() && ticks(f32::NAN).is_empty());
    }

    #[test]
    fn inch_numbers_every_96_px() {
        let n = inch_marks(601.0);
        assert_eq!(
            n,
            vec![
                (96.0, 1),
                (192.0, 2),
                (288.0, 3),
                (384.0, 4),
                (480.0, 5),
                (576.0, 6)
            ]
        );
        assert!(inch_marks(95.0).is_empty());
    }

    #[test]
    fn marks_read_the_lines_of_the_caret_paragraph() {
        let v: serde_json::Value = serde_json::json!([
            {
                "width": 793.0, "marginPx": 96.0,
                "paragraphs": [
                    { "lines": [ { "x": 20.0 }, { "x": 0.0 }, { "x": 0.0 } ] },
                    { "lines": [ { "x": 48.0 }, { "x": 48.0 } ] }
                ]
            },
            { "width": 793.0, "marginPx": 96.0, "paragraphs": [ { "lines": [ { "x": 12.5 } ] } ] }
        ]);
        // first paragraph: first line 20 px in, later lines 0 — a hanging indent
        assert_eq!(marks_of(&v, 0), Some((0.0, 20.0)));
        // second paragraph: both markers on the text edge
        assert_eq!(marks_of(&v, 1), Some((48.0, 48.0)));
        // single-line paragraph (page 2): left falls back to the first line's x
        assert_eq!(marks_of(&v, 2), Some((12.5, 12.5)));
        // out of range / not a layout
        assert_eq!(marks_of(&v, 3), None);
        assert_eq!(marks_of(&serde_json::json!({}), 0), None);
        // geometry comes from page 0
        assert_eq!(
            geom_of(&v),
            Some(Geom {
                width_px: 793.0,
                margin_px: 96.0
            })
        );
        assert_eq!(Geom::default().content_w(), 601.0);
    }

    /// The margin decision, MEASURED on the real engine: a fresh document's first line has
    /// `x == marginPx == 96` — the layout's `lines[].x` is page px, so the markers take it
    /// as-is and must NOT add the margin again (that painted them 96 px too far right).
    #[test]
    fn line_x_is_page_relative() {
        let d = crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open");
        let _ = d.layout().expect("layout");
        let _ = d.insert_text("hello").expect("insert");
        let l = d.relayout().expect("relayout");
        let v: serde_json::Value = serde_json::from_str(&l).expect("layout json");
        let g = geom_of(&v).expect("geom");
        assert!((g.width_px - 793.0).abs() < 1.0, "A4 width: {}", g.width_px);
        assert!(
            (g.margin_px - 96.0).abs() < 0.5,
            "1\" margin: {}",
            g.margin_px
        );
        let (left, first) = marks_of(&v, 0).expect("marks");
        assert!(
            (first - g.margin_px).abs() < 0.01,
            "line x is page px, the text sits on the margin: {} vs margin {}",
            first,
            g.margin_px
        );
        assert_eq!(left, first, "one line — both markers on the text edge");
    }

    #[test]
    fn px_strings_are_plain_numbers() {
        assert_eq!(px_str(0.0), "0");
        assert_eq!(px_str(48.0), "48");
        assert_eq!(px_str(12.5), "12.5");
    }
}

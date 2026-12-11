//! View ops (`ribbon::ops`): zoomIn, zoomOut, zoomTo100, fitToWidth, fitToPage,
//! toggleDarkDocument and toggleGridlines. The macro controls (`macros`,
//! `recordMacro`, `pauseMacroRecording`) drive the ENGINE's session macro recorder
//! (`wo_renderer_wasm::session`); gridlines are host-side (the editor's
//! `PageView` flag + overlay). Multiple pages, the ruler, the navigation pane and the
//! interface theme live in their own modules (`multipage`, `ruler`, `navigation`,
//! `theme`), each owning its files.
//!
//! Zoom is HOST-SIDE: the engine has no zoom op and the canvas bitmap never changes. The module
//! keeps one factor (1.0 = 100%) in a signal created by [`Panel`] (a signal can only be made
//! inside the reactive tree; `exec` reaches it through a thread-local) and writes it to the
//! document root as the CSS custom property `--wo-zoom`. `styles/ops-view.css` binds
//! `.page { zoom: var(--wo-zoom, 1) }`: the canvas, the caret and the selection rects all live
//! inside `.page`, so they scale together, and the host's click mapping (canvas px = client px ×
//! bitmap / bounding rect) stays right at every factor.
//!
//! The dark document is a `dark-document` class on `<body>` plus a CSS filter on the canvas: the
//! user sees inverted paper, the engine's pixels are untouched (`woProbe('dark')` is identical).
//!
//! Gridlines are HOST-SIDE too: the flag lives on the editor's [`crate::editor::PageView`] and
//! the editor's overlay layer (`editor.rs`, the one that draws caret and selection) renders a
//! half-inch grid over every page while it is on — no re-raster, the canvas pixels are untouched.
//!
//! Command NAMES are owned, matched on `cmd.command` — never on `cmd.id`: the View/Home/Plugins/
//! Draw twins (`draw-zoom-in`, `draw-fit-to-page`, …) carry the SAME command as their originals.

use std::cell::Cell;

use super::Ui;
use crate::ribbon::control::Cmd;
use js_sys::Reflect;
use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::HtmlElement;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None` — the engine and the other modules own their own names, disjoint by contract.
pub const OWNED: &[&str] = &[
    "zoomIn",
    "zoomOut",
    "zoomTo100",
    "fitToPage",
    "fitToWidth",
    "toggleDarkDocument",
    "toggleGridlines",
    "macros",
    "recordMacro",
    "pauseMacroRecording",
];

/// The zoom range, as factors: 25% ..= 500%.
pub const MIN_ZOOM: f64 = 0.25;
pub const MAX_ZOOM: f64 = 5.0;
/// zoomIn / zoomOut move by ten percentage points.
pub const STEP: f64 = 0.10;
/// Room the fit modes leave around the page (all sides together), in CSS px.
/// Hoisted to wo-core-math — this alias keeps the ribbon on the single definition.
pub const FIT_MARGIN: f64 = crate::wo_core_math::FIT_MARGIN_PX;
/// The DEFAULT open view's gutter lives in wo-core-math too (`AUTOFIT_MARGIN_PX = 20`):
/// `autofit_pct` below applies it with the cap-100 on-open rule; OO's measured rule
/// (DocumentServer 9.4, same fixture, 827..1920px) is zoom = min(100%, fit) — it NEVER
/// scales above 100% and only shrinks when the page would overflow.
/// The custom property `styles/ops-view.css` binds `.page { zoom: var(--wo-zoom, 1) }` to.
const ZOOM_PROPERTY: &str = "--wo-zoom";
/// Body class of the dark document (styles in `styles/ops-view.css`).
const DARK_CLASS: &str = "dark-document";

const FIT_WIDTH_TEXT: &str = "fit to width";
const FIT_PAGE_TEXT: &str = "fit to page";

/// The honest `Err` text (lib.rs prefixes `"<command> failed — "`: it must not start with
/// the command name itself).
const ERR_NO_PANEL: &str = "the view panel is not mounted";

thread_local! {
    /// The live zoom factor, created by [`Panel`] at mount (`RwSignal` is `Copy`, so a plain
    /// `Cell<Option<_>>` needs no `RefCell`). Read and written by `exec` through [`zoom_signal`].
    static ZOOM: Cell<Option<RwSignal<f64>>> = const { Cell::new(None) };
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "zoomIn" => step(STEP),
        "zoomOut" => step(-STEP),
        "zoomTo100" => apply_zoom(1.0, None),
        "fitToWidth" => fit(Fit::Width),
        "fitToPage" => fit(Fit::Page),
        "toggleDarkDocument" => toggle_dark_document(cmd.value.as_deref()),
        "toggleGridlines" => toggle_gridlines(cmd.value.as_deref(), ui),
        "macros" => play(ui),
        "recordMacro" => toggle_recording(),
        "pauseMacroRecording" => pause_recording(cmd.value.as_deref()),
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

// ── the commands ──────────────────────────────────────────────────────────────────────────────

/// The panel's zoom signal, or `Err` when the panel is not mounted (nothing to keep the factor).
fn zoom_signal() -> Result<RwSignal<f64>, String> {
    zoom_signal_opt().ok_or_else(|| ERR_NO_PANEL.to_string())
}

pub(crate) fn zoom_signal_opt() -> Option<RwSignal<f64>> {
    ZOOM.with(Cell::get)
}

/// zoomIn / zoomOut: ten points up/down the 10% grid, clamped to the range.
fn step(delta: f64) -> Result<String, String> {
    let s = zoom_signal()?;
    // Untracked read on purpose: `exec` runs inside lib.rs's dispatch effect.
    let current = s.try_get().unwrap_or(1.0);
    apply_zoom(step_zoom(current, delta), None)
}

fn fit(mode: Fit) -> Result<String, String> {
    let s = zoom_signal()?;
    let current = s.try_get().unwrap_or(1.0);
    let a = measure()?;
    let z = match mode {
        Fit::Width => fit_to_width(a.container_w, a.page_w, current),
        Fit::Page => fit_to_page(a.container_w, a.page_w, a.container_h, a.page_h, current),
    };
    apply_zoom(z, Some(mode.text()))
}

/// Land a factor: the CSS property (the thing that scales the page), the signal (the readout),
/// then the keyboard back in the editor — ribbon buttons steal focus on click.
pub(crate) fn apply_zoom(next: f64, how: Option<&str>) -> Result<String, String> {
    let s = zoom_signal()?;
    let z = clamp_zoom(next);
    write_dom_zoom(z)?;
    set_user_zoom(true); // a manual zoom (including a chosen fit) is the user's choice: persist it
    s.set(z);
    crate::editor::focus_input();
    Ok(zoom_status(z, how))
}

/// Dark document on/off. The checkbox sends the new state ("true"/"false"); without a value the
/// class is toggled. Success is only reported once the body really carries (or dropped) the class.
fn toggle_dark_document(value: Option<&str>) -> Result<String, String> {
    let list = document_body()?.class_list();
    let on = value.map_or_else(|| !list.contains(DARK_CLASS), |v| v == "true");
    let changed = if on {
        list.add_1(DARK_CLASS)
    } else {
        list.remove_1(DARK_CLASS)
    };
    changed.map_err(|e| format!("the browser refused the body class: {e:?}"))?;
    if list.contains(DARK_CLASS) != on {
        return Err("the body class did not change".into());
    }
    crate::editor::focus_input();
    Ok(if on {
        "dark document on".into()
    } else {
        "dark document off".into()
    })
}

// ── the macros (the engine's session recorder, `wo_renderer_wasm::session`) ───────────────────

/// The recorder's state blob (`{recording, paused, steps, runs, ops}`), or the default
/// (nothing recording) if the engine's JSON ever failed to parse.
fn macro_state() -> serde_json::Value {
    serde_json::from_str(&wo_renderer_wasm::session::macro_status()).unwrap_or_default()
}

/// recordMacro: open/close the capture window, Word-style. The first click starts the
/// engine's recorder, the next click stops it — the engine's "already recording" refusal is
/// for direct `macroRecordStart` calls, which the toggle never issues.
fn toggle_recording() -> Result<String, String> {
    if macro_state()
        .get("recording")
        .and_then(|r| r.as_bool())
        .unwrap_or(false)
    {
        wo_renderer_wasm::session::macro_record_stop()
    } else {
        wo_renderer_wasm::session::macro_record_start()
    }
}

/// pauseMacroRecording: set the capture window's paused flag. The checkbox sends the new
/// state ("true"/"false"); without a value the flag toggles. Engine refusals (nothing is
/// recording) pass verbatim.
fn pause_recording(value: Option<&str>) -> Result<String, String> {
    let paused = match value {
        Some(v) => v == "true",
        None => !macro_state()
            .get("paused")
            .and_then(|p| p.as_bool())
            .unwrap_or(false),
    };
    wo_renderer_wasm::session::macro_pause_recording(paused)
}

/// macros: replay the recorded engine ops against the live document and land the replay's
/// last layout. The engine's summary carries `{applied, failed, errors, layout}`; the status
/// reports what really landed, the refusals (window still open, nothing recorded) verbatim.
fn play(ui: &Ui) -> Result<String, String> {
    let setup = ui.doc().page_setup();
    let summary = wo_renderer_wasm::session::macro_playback(
        ui.doc,
        setup.size,
        setup.orientation,
        setup.margin_pt,
    )?;
    let v: serde_json::Value = serde_json::from_str(&summary)
        .map_err(|e| format!("the macro summary is not JSON: {e}"))?;
    let applied = v.get("applied").and_then(|a| a.as_u64()).unwrap_or(0);
    let failed = v.get("failed").and_then(|f| f.as_u64()).unwrap_or(0);
    land(ui, v.get("layout").and_then(|l| l.as_str()).unwrap_or(""));
    Ok(format!(
        "macro played ({applied}/{} ops applied)",
        applied + failed
    ))
}

/// Land the replayed layout: repaint the pages and put the keyboard back. Browser only:
/// under `cargo test` there is no view to repaint (js-sys panics off-wasm), so the host twin
/// is a no-op — the engine call and its summary are identical, and those are what the host
/// tests exercise (the comments module's pattern).
#[cfg(target_arch = "wasm32")]
fn land(ui: &Ui, layout: &str) {
    ui.refresh(layout);
}

/// Host twin of [`land`]: no view to repaint, no input to focus.
#[cfg(not(target_arch = "wasm32"))]
fn land(ui: &Ui, layout: &str) {
    let _ = (ui, layout);
}
/// Gridlines on/off. The checkbox sends the new state ("true"/"false"); without a value the
/// flag flips. The flag is the editor's [`crate::editor::PageView::gridlines`] signal — the
/// overlay draws the document grid over every page while it is on — so this is a REAL toggle:
/// the pages visibly change, the engine's pixels and layout do not (there is no engine op and
/// none is needed; the grid is view furniture, like the ruler).
fn toggle_gridlines(value: Option<&str>, ui: &Ui) -> Result<String, String> {
    // Untracked read on purpose: `exec` runs inside lib.rs's dispatch effect.
    let current = ui.view.gridlines.try_get().unwrap_or(false);
    let now = next_gridlines(value, current);
    ui.view.gridlines.set(now);
    sync_gridlines_dom(now);
    Ok(if now {
        "gridlines on".into()
    } else {
        "gridlines off".into()
    })
}

/// The next gridlines state: the checkbox's explicit value ("true"/"false") wins, no value
/// flips. (The checkbox's click count starts from the spec's `gridlinesVisible` default —
/// `false` — which is also the flag's, so value and flip agree here.)
fn next_gridlines(value: Option<&str>, current: bool) -> bool {
    value.map_or(!current, |v| v == "true")
}

/// Browser-only touches after a gridlines flip: sync the View checkbox's DOM (its glyph follows
/// the spec's ctx field, which nothing updates — same drift [`super::ruler`] fixes) and put the
/// keyboard back in the editor. Host twin below: under `cargo test` there is no DOM.
#[cfg(target_arch = "wasm32")]
fn sync_gridlines_dom(on: bool) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("gridlines"))
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    {
        let _ = el.set_attribute("aria-pressed", if on { "true" } else { "false" });
        if let Ok(Some(glyph)) = el.query_selector(".box") {
            let text = if on { "☑" } else { "☐" };
            let _ = glyph
                .dyn_into::<HtmlElement>()
                .map(|g| g.set_text_content(Some(text)));
        }
    }
    crate::editor::focus_input();
}

/// Host twin of [`sync_gridlines_dom`]: no DOM to sync, no input to refocus.
#[cfg(not(target_arch = "wasm32"))]
fn sync_gridlines_dom(_on: bool) {}

// ── pure geometry (host-tested) ───────────────────────────────────────────────────────────────

/// Keep a factor on the 1% grid and inside 25% ..= 500%. Also kills floating-point drift
/// (`1.1 - 0.1` is `1.0000000000000002`).
pub fn clamp_zoom(z: f64) -> f64 {
    let pct = (z * 100.0).round();
    if !pct.is_finite() {
        return 1.0;
    }
    pct.clamp(MIN_ZOOM * 100.0, MAX_ZOOM * 100.0) / 100.0
}

/// One zoomIn (`direction > 0`) / zoomOut (`direction < 0`) step from `current`.
pub fn step_zoom(current: f64, direction: f64) -> f64 {
    clamp_zoom(current + direction.signum() * STEP)
}

/// The factor that fits a page of `page_w` RENDERED px (already times `current_zoom`) into a
/// container of `container_w` px, leaving [`FIT_MARGIN`]; for `page` mode the height limits too.
/// Snapped DOWN to 1% so the page never overflows the container, then clamped.
fn fit_factor(
    container_w: f64,
    page_w: f64,
    container_h: Option<f64>,
    page_h: f64,
    current_zoom: f64,
) -> f64 {
    let scale = |avail: f64, rendered: f64| avail / (rendered / current_zoom);
    let mut z = scale(container_w - FIT_MARGIN, page_w);
    if let Some(h) = container_h {
        z = z.min(scale(h - FIT_MARGIN, page_h));
    }
    if current_zoom <= 0.0 || page_w <= 0.0 || !z.is_finite() {
        return 1.0; // no page / no container measured: leave the view alone
    }
    // The floor + clamp tail of the fit rule lives in wo-core-math.
    crate::wo_core_math::fit_pct(
        z * 100.0,
        (MIN_ZOOM * 100.0) as u32,
        (MAX_ZOOM * 100.0) as u32,
    ) as f64
        / 100.0
}

/// fitToWidth as a pure function of the measured sizes.
pub fn fit_to_width(container_w: f64, page_w: f64, current_zoom: f64) -> f64 {
    fit_factor(container_w, page_w, None, 0.0, current_zoom)
}

/// fitToPage: the smaller of the width and the height fit.
pub fn fit_to_page(
    container_w: f64,
    page_w: f64,
    container_h: f64,
    page_h: f64,
    current_zoom: f64,
) -> f64 {
    fit_factor(container_w, page_w, Some(container_h), page_h, current_zoom)
}

/// The `#status` text of a zoom: `zoom 120%`, `zoom 195% (fit to width)`.
pub fn zoom_status(z: f64, how: Option<&str>) -> String {
    match how {
        Some(h) => format!("zoom {}% ({h})", percent(z)),
        None => format!("zoom {}%", percent(z)),
    }
}

/// Whole percent, for texts.
pub fn percent(z: f64) -> i32 {
    (z * 100.0).round() as i32
}

/// The custom property's value (`"1.2"`, `"0.25"`, `"5"`) — plain decimal, no exponent.
pub fn css_zoom(z: f64) -> String {
    format!("{}", (z * 100.0).round() / 100.0)
}

enum Fit {
    Width,
    Page,
}

impl Fit {
    fn text(self) -> &'static str {
        match self {
            Fit::Width => FIT_WIDTH_TEXT,
            Fit::Page => FIT_PAGE_TEXT,
        }
    }
}

// ── the host (wasm only) ──────────────────────────────────────────────────────────────────────

/// What the fit modes measure: the `.pages` container (its client box) and the first `.page`
/// (its RENDERED box — the CSS zoom is already in it, hence the division by the current zoom).
struct Area {
    container_w: f64,
    container_h: f64,
    page_w: f64,
    page_h: f64,
}

fn measure() -> Result<Area, String> {
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let query = |sel: &str| -> Result<HtmlElement, String> {
        doc.query_selector(sel)
            .map_err(|e| format!("query {sel}: {e:?}"))?
            .ok_or_else(|| format!("no {sel} element"))?
            .dyn_into::<HtmlElement>()
            .map_err(|_| format!("{sel} is not an element"))
    };
    let pages = query(".pages")?;
    let page = query(".page")?;
    let r = page.get_bounding_client_rect();
    Ok(Area {
        container_w: pages.client_width() as f64,
        container_h: pages.client_height() as f64,
        page_w: r.width(),
        page_h: r.height(),
    })
}

fn document_root() -> Result<HtmlElement, String> {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
        .ok_or("no document root")?
        .dyn_into::<HtmlElement>()
        .map_err(|_| "the document root is not an element".into())
}

fn document_body() -> Result<HtmlElement, String> {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.body())
        .ok_or_else(|| "no document body".to_string())
}

/// The one line that scales the page (`.page { zoom: var(--wo-zoom, 1) }`).
fn write_dom_zoom(z: f64) -> Result<(), String> {
    document_root()?
        .style()
        .set_property(ZOOM_PROPERTY, &css_zoom(z))
        .map_err(|e| format!("the browser refused the zoom property: {e:?}"))?;
    // The rulers (ribbon::sidebar) and the status bar's % show the same zoom the page does —
    // every zoom path comes through here, so this is the one place they hear about it.
    crate::ribbon::sidebar::zoom_changed();
    Ok(())
}

/// The factor currently applied to the document root (1.0 when none was set).
/// The zoom the DOM currently carries (the `--wo-zoom` inline style on `<html>`), clamped.
pub(crate) fn dom_zoom() -> f64 {
    document_root()
        .ok()
        .and_then(|r| r.style().get_property_value(ZOOM_PROPERTY).ok())
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(clamp_zoom)
        .unwrap_or(1.0)
}

// ── the panel ─────────────────────────────────────────────────────────────────────────────────

/// Hosts the zoom state and shows the factor (Word's status-bar zoom). Fixed in a corner of the
/// document area, `pointer-events: none` — it takes no layout room and no clicks.
/// OO fits the page to the window on open (until the user picks a zoom). We persist a manual
/// zoom in localStorage so a reload keeps it; absent that, the panel auto-fits to width once.
fn user_set_zoom() -> bool {
    get_local_storage("wo-zoom").map(|v| v == "1").unwrap_or(false)
}

fn set_user_zoom(flag: bool) {
    set_local_storage("wo-zoom", if flag { "1" } else { "0" });
}

fn get_local_storage(key: &str) -> Option<String> {
    let win = web_sys::window()?;
    let local_storage = Reflect::get(&win, &JsValue::from_str("localStorage")).ok()?;
    let value = Reflect::get(&local_storage, &JsValue::from_str(key)).ok()?;
    value.as_string()
}

fn set_local_storage(key: &str, value: &str) {
    let Some(win) = web_sys::window() else { return };
    let Some(local_storage) = Reflect::get(&win, &JsValue::from_str("localStorage")).ok() else { return };
    let _ = Reflect::set(&local_storage, &JsValue::from_str(key), &JsValue::from_str(value));
}

/// Fit the page to the window width (OO's default open view), unless the user already chose a
/// zoom. Tries synchronously, then again on a few animation frames — the editor's `.page` lays
/// out a tick or two after the ribbon, so early reads may predate a measurable width. Each retry
/// Fit to the window width (OO's default open view) unless the user already chose a zoom.
/// The page may not be measurable yet — on the docserver boot path (`?doc_id`) the document
/// fetches asynchronously, so a `.page` appears a few hundred ms after mount. Poll on a 100 ms
/// timer (up to ~5 s) until it is measurable; each poll re-checks the user-zoom flag so a manual
/// zoom that lands mid-wait is never overridden.
fn autofit(zoom: RwSignal<f64>) {
    if user_set_zoom() || do_fit(zoom) {
        return;
    }
    let Some(win) = web_sys::window() else {
        return;
    };
    schedule_autofit(win, zoom, 50);
}

/// The window is captured by VALUE: the setTimeout fires asynchronously, long after the caller's
/// local has gone out of scope, so a `&Window` would dangle. Owning it keeps the poll alive.
fn schedule_autofit(win: web_sys::Window, zoom: RwSignal<f64>, tries_left: u32) {
    if user_set_zoom() || do_fit(zoom) || tries_left == 0 {
        return;
    }
    // 100 ms between polls: the docserver round-trip is the slow leg. Clone the window for the
    // timer (the original moves into the closure) so the call does not use it after the move.
    let timer = win.clone();
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        schedule_autofit(win, zoom, tries_left - 1);
    });
    let _ = timer.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), 100);
}

/// One fit attempt. `true` when a zoom was applied (so the caller can skip the rAF retry).
fn do_fit(zoom: RwSignal<f64>) -> bool {
    let Ok(a) = measure() else {
        return false;
    };
    if a.container_w <= 0.0 || a.page_w <= 0.0 {
        return false;
    }
    // OO's default view: never above 100%; below that, fit leaving the small default gutter.
    // The whole rule (20px gutter, cap 100, floor + [25, 100] clamp) lives in wo-core-math.
    let z = crate::wo_core_math::autofit_pct(a.container_w, a.page_w) as f64 / 100.0;
    if z.is_finite() && z > 0.0 && write_dom_zoom(z).is_ok() {
        zoom.set(z);
        true
    } else {
        false
    }
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // A signal can only be created inside the reactive tree: this is the one place.
    let zoom = RwSignal::new(dom_zoom());
    ZOOM.with(|c| c.set(Some(zoom)));
    let _ = &ui; // host-side only: no engine call, the document never changes
    // OO behavior: fit the page to the window on open unless the user already set a zoom.
    // The component body runs once at mount, so run the (sync + rAF-retry) fit here.
    autofit(zoom);
    view! {
        <div class="ops-panel" id="ops-view" title="Zoom (View tab)" aria-label=move || zoom_status(zoom.get(), None)>
            <span class="zoom-readout">{move || format!("{}%", percent(zoom.get()))}</span>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tenth(z: f64) -> f64 {
        (z * 100.0).round()
    }

    fn on_ten_percent_grid(z: f64) -> bool {
        tenth(z) % 10.0 == 0.0
    }

    #[test]
    fn zoom_in_steps_ten_points_along_the_grid() {
        let a = step_zoom(1.0, 1.0);
        let b = step_zoom(a, 1.0);
        assert_eq!(zoom_status(a, None), "zoom 110%");
        assert_eq!(zoom_status(b, None), "zoom 120%");
        assert!(on_ten_percent_grid(a) && on_ten_percent_grid(b));
        // a fit factor (off the 10% grid) still steps by exactly ten points
        assert_eq!(zoom_status(step_zoom(1.95, 1.0), None), "zoom 205%");
    }

    #[test]
    fn zoom_out_from_200_is_100_after_ten_steps_with_no_drift() {
        let mut z = 2.0;
        for _ in 0..10 {
            z = step_zoom(z, -1.0);
            assert!(on_ten_percent_grid(z), "{z}");
        }
        assert_eq!(tenth(z), 100.0);
    }

    #[test]
    fn zoom_out_clamps_at_25_percent() {
        let mut z = 1.0;
        for _ in 0..10 {
            z = step_zoom(z, -1.0);
        }
        assert_eq!(zoom_status(z, None), "zoom 25%");
        assert_eq!(zoom_status(step_zoom(z, -1.0), None), "zoom 25%");
        // 30% - 10 points lands below the floor: clamped, not 20%
        assert_eq!(zoom_status(step_zoom(0.30, -1.0), None), "zoom 25%");
        // back in: ten points up from the clamped floor
        assert_eq!(zoom_status(step_zoom(z, 1.0), None), "zoom 35%");
    }

    #[test]
    fn zoom_in_clamps_at_500_percent() {
        assert_eq!(zoom_status(step_zoom(5.0, 1.0), None), "zoom 500%");
        assert_eq!(zoom_status(step_zoom(4.95, 1.0), None), "zoom 500%");
        let mut z = 1.0;
        for _ in 0..60 {
            z = step_zoom(z, 1.0);
        }
        assert_eq!(zoom_status(z, None), "zoom 500%");
    }

    #[test]
    fn stepping_round_trips_through_the_grid() {
        let mut z = 1.0;
        // seven steps reach 30% (the floor is the next one), seven come back to exactly 100%
        for _ in 0..7 {
            z = step_zoom(z, -1.0);
        }
        assert_eq!(tenth(z), 30.0);
        for _ in 0..7 {
            z = step_zoom(z, 1.0);
        }
        assert_eq!(tenth(z), 100.0);
        assert_eq!(clamp_zoom(1.0000000000000002), 1.0);
        assert_eq!(clamp_zoom(0.30000000000000004), 0.3);
    }

    #[test]
    fn fit_to_width_fills_the_container_minus_the_margin() {
        // A4 at 100%: 793 px wide in a 1600 px container → 1552 / 793 = 1.957 → snapped down
        assert_eq!(fit_to_width(1600.0, 793.0, 1.0), 1.95);
        assert_eq!(
            zoom_status(fit_to_width(1600.0, 793.0, 1.0), Some(FIT_WIDTH_TEXT)),
            "zoom 195% (fit to width)"
        );
        // the same page measured while zoomed to 25% (198.25 rendered px) gives the same answer
        assert_eq!(fit_to_width(1600.0, 198.25, 0.25), 1.95);
        assert_eq!(fit_to_width(1600.0, 1586.0, 2.0), 1.95);
    }

    #[test]
    fn fit_to_page_takes_the_smaller_of_width_and_height() {
        // 1600×800 container: the height (752 / 1123 = 0.669) limits
        assert_eq!(fit_to_page(1600.0, 793.0, 800.0, 1123.0, 1.0), 0.66);
        // a tall container: the width limits, same as fit-to-width
        assert_eq!(fit_to_page(1600.0, 793.0, 3000.0, 1123.0, 1.0), 1.95);
        // zoom-independent (rendered sizes at 50%)
        assert_eq!(fit_to_page(1600.0, 396.5, 800.0, 561.5, 0.5), 0.66);
    }

    #[test]
    fn fit_never_overflows_and_stays_in_range() {
        for (cw, ch) in [
            (1600.0, 800.0),
            (1024.0, 700.0),
            (600.0, 500.0),
            (793.0, 1123.0),
        ] {
            let zw = fit_to_width(cw, 793.0, 1.0);
            let zp = fit_to_page(cw, 793.0, ch, 1123.0, 1.0);
            assert!(zw * 793.0 <= cw - FIT_MARGIN + 1e-9, "{cw}: {zw}");
            assert!(zp * 1123.0 <= ch - FIT_MARGIN + 1e-9, "{ch}: {zp}");
            assert!(zp <= zw);
        }
        // a container narrower than the margin or a huge one: clamped
        assert_eq!(fit_to_width(100.0, 793.0, 1.0), MIN_ZOOM);
        assert_eq!(fit_to_width(100_000.0, 793.0, 1.0), MAX_ZOOM);
        assert_eq!(
            fit_to_page(100_000.0, 793.0, 100_000.0, 1123.0, 1.0),
            MAX_ZOOM
        );
    }

    #[test]
    fn fit_survives_degenerate_measurements() {
        // no page measured (0 px) or a zero zoom: the view is left alone (100%)
        assert_eq!(fit_to_width(1600.0, 0.0, 1.0), 1.0);
        assert_eq!(fit_to_page(1600.0, 793.0, 800.0, 1123.0, 0.0), 1.0);
    }

    #[test]
    fn status_and_css_texts() {
        assert_eq!(zoom_status(1.2, None), "zoom 120%");
        assert_eq!(zoom_status(0.25, None), "zoom 25%");
        assert_eq!(
            zoom_status(0.66, Some(FIT_PAGE_TEXT)),
            "zoom 66% (fit to page)"
        );
        assert_eq!(percent(5.0), 500);
        assert_eq!(css_zoom(1.2), "1.2");
        assert_eq!(css_zoom(0.25), "0.25");
        assert_eq!(css_zoom(1.95), "1.95");
        assert_eq!(css_zoom(5.0), "5");
    }

    #[test]
    fn owned_commands_are_dispatched() {
        for c in OWNED {
            assert!(owns(c), "{c} must be owned");
        }
        // the module does not touch the engine's names
        for c in ["bold", "fontSize", "undo", "cut", "selectAll"] {
            assert!(!owns(c), "{c} belongs to another module");
        }
    }

    /// A minimal `Ui` for command tests: a fresh view (gridlines off, the spec's
    /// `gridlinesVisible` default), no document behind the handle (gridlines never touch it).
    fn grid_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::new(Vec::new()),
            status: RwSignal::new(String::new()),
        }
    }

    fn grid_cmd(value: Option<&str>) -> Cmd {
        Cmd {
            id: "gridlines",
            command: "toggleGridlines",
            value: value.map(str::to_string),
        }
    }

    /// THE toggle: `toggleGridlines` flips the editor's gridlines flag — the flag the page
    /// overlay draws the document grid from. The checkbox sends the new state explicitly;
    /// a command without a value flips. Status says the truth either way.
    #[test]
    fn toggle_gridlines_flips_the_page_view_flag() {
        let ui = grid_ui();
        assert!(!ui.view.gridlines.get(), "starts off (the spec default)");
        let r = exec(&grid_cmd(Some("true")), &ui)
            .expect("toggleGridlines is owned")
            .expect("toggling on must succeed");
        assert_eq!(r, "gridlines on");
        assert!(ui.view.gridlines.get());

        let r = exec(&grid_cmd(Some("false")), &ui).unwrap().unwrap();
        assert_eq!(r, "gridlines off");
        assert!(!ui.view.gridlines.get());

        // no value: flips (an out-of-band caller, e.g. the keyboard path, gets the same deal)
        exec(&grid_cmd(None), &ui).unwrap().unwrap();
        assert!(ui.view.gridlines.get());
        exec(&grid_cmd(None), &ui).unwrap().unwrap();
        assert!(!ui.view.gridlines.get());
        // "false" while off stays off (idempotent, still reported honestly)
        assert_eq!(
            exec(&grid_cmd(Some("false")), &ui).unwrap().unwrap(),
            "gridlines off"
        );
    }

    /// The state decision itself, without the dispatch: an explicit value wins, nothing flips.
    #[test]
    fn next_gridlines_value_wins_flip_falls_back() {
        assert!(next_gridlines(Some("true"), false));
        assert!(next_gridlines(Some("true"), true));
        assert!(!next_gridlines(Some("false"), true));
        assert!(!next_gridlines(Some("false"), false));
        assert!(next_gridlines(None, false));
        assert!(!next_gridlines(None, true));
        // anything but "true" is off — the checkbox only ever sends "true"/"false"
        assert!(!next_gridlines(Some(""), true));
    }
}

/// The macro controls drive the engine's session recorder end to end, on the real engine
/// (host round trips like `structure.rs`'s: model + layout truth, no DOM to repaint).
#[cfg(test)]
mod macro_tests {
    use super::*;
    use crate::editor::PageView;
    use crate::ribbon::control::Pressed;
    use crate::ribbon::engine::Doc;

    fn ui(d: &Doc) -> Ui {
        Ui {
            doc: d.handle(),
            view: PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }

    fn cmd(command: &'static str, value: Option<&str>) -> Cmd {
        Cmd {
            id: command,
            command,
            value: value.map(str::to_string),
        }
    }

    /// Top-level body blocks (paragraphs + tables) — the model truth a replay must move.
    fn blocks(d: &Doc) -> usize {
        serde_json::from_str::<serde_json::Value>(&d.model().expect("model"))
            .expect("model JSON")
            .get("blocks")
            .and_then(|b| b.as_array())
            .map(|a| a.len())
            .unwrap_or_default()
    }

    #[test]
    fn record_playback_and_pause_drive_the_engine_recorder() {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        d.insert_text("alpha").expect("type");
        let ui = ui(&d);
        let before = blocks(&d);

        // click 1: the capture window opens
        assert_eq!(
            exec(&cmd("recordMacro", None), &ui)
                .expect("owned")
                .expect("start"),
            "recording macro"
        );
        // the editor's dispatch feeds the recorder while the window is open
        wo_renderer_wasm::session::macro_record_op("insert-table", "").expect("capture");
        // pause through the control, feed, resume: the paused step must NOT replay
        assert_eq!(
            exec(&cmd("pauseMacroRecording", None), &ui)
                .expect("owned")
                .expect("pause"),
            "macro recording paused"
        );
        wo_renderer_wasm::session::macro_record_op("horizontal-rule", "").expect("dropped");
        assert_eq!(
            exec(&cmd("pauseMacroRecording", Some("false")), &ui)
                .expect("owned")
                .expect("resume"),
            "macro recording resumed"
        );
        // click 2 on the SAME control stops the window: one op captured, one dropped
        assert_eq!(
            exec(&cmd("recordMacro", None), &ui)
                .expect("owned")
                .expect("stop"),
            "macro recorded (1 ops)"
        );

        // playback mutates the document: the table lands, the dropped rule does not
        assert_eq!(
            exec(&cmd("macros", None), &ui)
                .expect("owned")
                .expect("playback"),
            "macro played (1/1 ops applied)"
        );
        assert_eq!(
            blocks(&d),
            before + 1,
            "insert-table replayed, the paused rule did not"
        );
        // the macro persists: the same sequence replays again
        assert_eq!(
            exec(&cmd("macros", None), &ui)
                .expect("owned")
                .expect("replay"),
            "macro played (1/1 ops applied)"
        );
        assert_eq!(blocks(&d), before + 2, "the same macro replays");
    }

    #[test]
    fn refusals_pass_through_verbatim_outside_a_capture_window() {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        let ui = ui(&d);
        assert_eq!(
            exec(&cmd("pauseMacroRecording", None), &ui)
                .expect("owned")
                .unwrap_err(),
            "no macro is recording"
        );
        assert_eq!(
            exec(&cmd("macros", None), &ui).expect("owned").unwrap_err(),
            "there is no macro recorded to replay"
        );
        // the toggle opens the window; a direct start then refuses; playback refuses mid-window
        assert!(
            exec(&cmd("recordMacro", None), &ui).expect("owned").is_ok(),
            "the window opens"
        );
        assert_eq!(
            wo_renderer_wasm::session::macro_record_start().unwrap_err(),
            "a macro is already recording"
        );
        assert_eq!(
            exec(&cmd("macros", None), &ui).expect("owned").unwrap_err(),
            "stop the recording before playing it back"
        );
        wo_renderer_wasm::session::macro_record_stop().expect("stop");
    }
}

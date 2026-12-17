//! Multipage (`ribbon::ops`): `multiplePages`, `toggleMultiplePages`.
//!
//! Two-page grid: the `.pages` container becomes a 2-column grid with 24 px gap,
//! `justify-content: safe center`, `align-items: safe start`. The zoom is re-fitted
//! so two pages fit the container width.

use std::cell::{Cell, RefCell};

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

/// Injected by the module — disjoint files, parallel tasks.
const CSS: &str = include_str!("../../../styles/ops-multipage.css");

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["multiplePages", "toggleMultiplePages"];

/// Gap between pages in the grid, in CSS px.
const GRID_GAP: f64 = 24.0;

/// The class added to `.pages` when multi-page mode is active.
const MULTI_CLASS: &str = "multi";

thread_local! {
    /// The live multi-page state, created by [`Panel`] at mount.
    static MULTI: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// Bumped on every multi-page state change — the status bar's Multiple pages button
    /// (`ribbon::statusbar`) reads its pressed state off it, the `sidebar::zoom_revision`
    /// pattern: created by whoever asks first, so a reader that mounts before [`Panel`]
    /// still tracks.
    static MULTI_REVISION: RefCell<Option<RwSignal<u32>>> = const { RefCell::new(None) };
}

/// The multi-page state signal, once [`Panel`] mounted it (`ops::view::zoom_signal_opt`'s
/// pattern); `None` = not mounted, which is off.
pub(crate) fn multi_signal_opt() -> Option<RwSignal<bool>> {
    MULTI.with(Cell::get)
}

/// The revision signal every multi-page state change bumps (the status bar tracks it).
pub fn multi_revision() -> RwSignal<u32> {
    MULTI_REVISION.with(|r| *r.borrow_mut().get_or_insert_with(|| RwSignal::new(0)))
}

/// Set the multi-page state signal.
pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }

    let multi_signal_opt = MULTI.with(Cell::get);
    let Some(multi_signal) = multi_signal_opt else {
        return Some(Err("the multipage panel is not mounted".into()));
    };

    let mode = match cmd.command {
        "multiplePages" => true,
        "toggleMultiplePages" => !multi_signal.get(),
        _ => {
            return Some(Err(format!(
                "internal: `{}` is owned but not dispatched",
                cmd.command
            )))
        }
    };

    // Set the state
    multi_signal.set(mode);
    multi_revision().try_update(|n| *n += 1);

    // Update the DOM class
    if let Err(e) = set_pages_class(mode) {
        return Some(Err(format!("failed to set pages class: {e}")));
    }

    // Apply the zoom fit for multi-page mode
    if mode {
        if let Err(e) = fit_multi_page_zoom() {
            return Some(Err(format!("failed to fit zoom: {e}")));
        }
    }

    // Check the number of pages
    let page_count = ui.view.pages.get().len();

    // The status names the command that was dispatched (ADR-F4): the Draw tab's toggle answers
    // as `toggleMultiplePages`, not as the Home tab's `multiplePages`.
    let status = format!(
        "{} ok ({})",
        cmd.command,
        if mode {
            if page_count >= 2 {
                "2 columns"
            } else {
                "2 columns — the document has one page"
            }
        } else {
            "1 column"
        }
    );

    crate::editor::focus_input();
    Some(Ok(status))
}

/// Is this command name ours?
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// Set the multi class on the .pages element.
fn set_pages_class(on: bool) -> Result<(), String> {
    let doc = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("no document")?;
    let pages = doc
        .query_selector(".pages")
        .map_err(|e| format!("query .pages: {e:?}"))?
        .ok_or_else(|| "no .pages element".to_string())?
        .dyn_into::<HtmlElement>()
        .map_err(|_| "pages is not an element".to_string())?;

    let class_list = pages.class_list();
    if on {
        class_list
            .add_1(MULTI_CLASS)
            .map_err(|e| format!("add class: {e:?}"))?;
    } else {
        class_list
            .remove_1(MULTI_CLASS)
            .map_err(|e| format!("remove class: {e:?}"))?;
    }
    Ok(())
}

/// Measure the container and page for zoom fitting.
struct MultiPageArea {
    container_w: f64,
    page_w: f64,
}

fn measure_multi_page() -> Result<MultiPageArea, String> {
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
    Ok(MultiPageArea {
        container_w: pages.client_width() as f64,
        page_w: r.width(),
    })
}

/// Fit the zoom so two pages fit the container width.
/// Formula: z = (container_w - gap) / (2 * original_page_w)
/// where original_page_w = page_w / current_zoom (page_w is the rendered width).
/// Matches view::fit_factor: floors to the nearest percent and clamps.
fn fit_multi_page_zoom() -> Result<(), String> {
    use super::view::{MAX_ZOOM, MIN_ZOOM};

    let a = measure_multi_page()?;
    let current_zoom = super::view::zoom_signal_opt()
        .ok_or("zoom signal not available")?
        .try_get()
        .unwrap_or(1.0);

    // page_w is the RENDERED width (already scaled by current_zoom)
    // original_page_w = page_w / current_zoom
    // z = (container_w - gap) / (2 * original_page_w)
    //   = (container_w - gap) * current_zoom / (2 * page_w)
    if current_zoom <= 0.0 || a.page_w <= 0.0 {
        return Ok(());
    }
    let raw_z = (a.container_w - GRID_GAP) * current_zoom / (2.0 * a.page_w);
    if !raw_z.is_finite() {
        return Ok(());
    }

    // Floor to the nearest percent (like view::fit_factor), then clamp
    let pct = (raw_z * 100.0).floor();
    let z = pct.clamp(MIN_ZOOM * 100.0, MAX_ZOOM * 100.0) / 100.0;

    // Apply the zoom
    super::view::apply_zoom(z, Some("fit to width (multi-page)"))?;

    Ok(())
}

// ── the panel ─────────────────────────────────────────────────────────────────────────────────

/// The panel that hosts the multi-page state and applies the CSS class effect.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // A signal can only be created inside the reactive tree.
    let multi = RwSignal::new(false);
    MULTI.with(|c| c.set(Some(multi)));

    // Effect to watch the signal and update the DOM class
    Effect::new(move |_| {
        multi.track();
        let on = multi.get();
        let _ = set_pages_class(on);
    });

    let _ = &ui;
    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-multipage"></div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_disjoint() {
        let owned: std::collections::HashSet<_> = OWNED.iter().copied().collect();
        assert_eq!(owned.len(), OWNED.len(), "OWNED has duplicates");
    }

    #[test]
    fn clamp_zoom_rounds_to_percent() {
        use super::super::view::clamp_zoom;
        assert_eq!(clamp_zoom(0.5), 0.5);
        assert_eq!(clamp_zoom(0.501), 0.5);
        assert_eq!(clamp_zoom(0.505), 0.51);
    }

    #[test]
    fn fit_zoom_formula_two_pages() {
        // Container: 1600px, Gap: 24px, Page width at 100%: 793px
        // z = (1600 - 24) / (2 * 793) = 1576 / 1586 = 0.9937...
        // At 100% current zoom, page_w = 793
        let container_w = 1600.0;
        let page_w = 793.0;
        let current_zoom = 1.0;

        let raw_z = (container_w - GRID_GAP) * current_zoom / (2.0 * page_w);
        let z = super::super::view::clamp_zoom(raw_z);

        // 1576 / 1586 = 0.99369... -> rounds to 0.99
        assert!((z - 0.99).abs() < 0.001, "z = {z}, expected ~0.99");
    }
}

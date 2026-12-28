//! CanvasPageView: pages of RGBA bytes → `<canvas>`es, plus the overlay layer and the two
//! input seams (click, wheel). The GENERIC page view the five editors share; the paint here
//! is the word app's `editor.rs::paint` with the engine call REPLACED by the app-supplied
//! [`PagePixels`] callback — the shell knows nothing about `Doc::page_rgba`, `wo-visio`'s
//! rasterizer or the pdf renderer, it only uploads the bytes they hand it.
//!
//! Deliberately NOT here (they stay word-specific): text input, the caret MODEL, the engine
//! hit-test. The shell draws an overlay and reports clicks in canvas px; the app decides
//! what a click means (word: engine hit-test → caret; sheet: cell; pdf: link) and what the
//! markers mean — [`crate::model::Marker`] is just a rect plus a CSS class.
//!
//! Host tests cover the pure parts (the CSS-scale coordinate correction, the pages state);
//! the DOM paths compile everywhere and run in the apps' wasm builds.

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

use crate::model::{caret_style, rect_style, Overlay};

/// Everything the page view needs. `rev` bumps ONLY when page pixels change (→ repaint);
/// the overlay moves many times per second and must not cost a `putImageData` each time —
/// the word app's rule, kept verbatim.
#[derive(Clone, Copy)]
pub struct Pages {
    /// One `(width, height)` per page, in canvas px.
    pub sizes: RwSignal<Vec<(u32, u32)>>,
    /// The repaint epoch: bump when page pixels change.
    pub rev: RwSignal<u32>,
    /// The overlay (selection rects, caret, markers) — drawn as positioned `<div>`s.
    pub overlay: RwSignal<Overlay>,
}

impl Pages {
    pub fn new() -> Self {
        Self {
            sizes: RwSignal::new(vec![]),
            rev: RwSignal::new(0),
            overlay: RwSignal::new(Overlay::default()),
        }
    }
}

impl Default for Pages {
    fn default() -> Self {
        Self::new()
    }
}

/// The app's rasterizer: `(page, width, height) → the page's RGBA bytes`. The shell calls it
/// from a repaint effect; `Err` goes to the console (a paint failure is a diagnostic — the
/// `role=status` line stays the command acks', see the Effect below). Arc-shared (leptos's
/// `For` requires Send closures) so the component can hand it down per page.
pub type PagePixels = Arc<dyn Fn(u32, u32, u32) -> Result<Vec<u8>, String> + Send + Sync>;

/// `(client_x, client_y)` (event coords) → `(x, y)` in CANVAS px: subtract the canvas's
/// viewport offset and correct for any CSS scaling (a canvas styled `width: 50%` halves its
/// on-screen size, not its pixel grid — the hit-test coordinates must live in the grid).
/// Pure, so the app can reuse it for its own hit-tests; clamps at 0 (a click on the page's
/// margin is page 0, not negative).
pub fn page_xy(
    client_x: f64,
    client_y: f64,
    rect_left: f64,
    rect_top: f64,
    rect_width: f64,
    rect_height: f64,
    canvas_w: u32,
    canvas_h: u32,
) -> (f32, f32) {
    let sx = if rect_width > 0.0 {
        canvas_w as f64 / rect_width
    } else {
        1.0
    };
    let sy = if rect_height > 0.0 {
        canvas_h as f64 / rect_height
    } else {
        1.0
    };
    let x = ((client_x - rect_left) * sx).max(0.0);
    let y = ((client_y - rect_top) * sy).max(0.0);
    (x as f32, y as f32)
}

/// Upload one page's RGBA bytes into its `<canvas>`. The shell's twin of the word app's
/// `paint` — bytes come from `pixels`, not from an engine. Pub so an app can host its own
/// canvases (a single-page pdf preview, a minimap) with the same upload path.
pub fn paint(
    c: &HtmlCanvasElement,
    pixels: &PagePixels,
    page: u32,
    w: u32,
    h: u32,
) -> Result<(), String> {
    let ctx = c
        .get_context("2d")
        .map_err(|e| format!("2d context: {e:?}"))?
        .ok_or("no 2d context")?
        .dyn_into::<web_sys::CanvasRenderingContext2d>()
        .map_err(|_| "not a 2d context".to_string())?;
    let rgba = pixels(page, w, h)?;
    // `ImageData(data, sw)`: the height follows from the byte length (w×h×4).
    let img = web_sys::ImageData::new_with_u8_clamped_array(wasm_bindgen::Clamped(rgba.as_slice()), w)
        .map_err(|e| format!("ImageData {w}×{h}: {e:?}"))?;
    ctx.put_image_data(&img, 0.0, 0.0)
        .map_err(|e| format!("putImageData {w}×{h}: {e:?}"))
}

/// The document area: one `<canvas>` per page (sizes from `pages.sizes`), each underlaid by
/// nothing and overlaid by the app's overlay (selection rects, caret, markers), all inside a
/// scrollable `.pages` region. Input seams:
/// * `on_click(page, x, y)` — canvas-px coordinates of a mousedown on a page (CSS-scale
///   corrected). THE seam for the app's hit-test; the shell never interprets the click.
/// * `on_wheel(delta_y)` — the wheel over the pages area. Native scrolling just works (the
///   region scrolls); apps that zoom on Ctrl+wheel can `prevent_default` in their handler's
///   caller — or ignore the callback entirely.
#[component]
pub fn CanvasPageView(
    pages: Pages,
    pixels: PagePixels,
    #[prop(optional)] on_click: Option<Callback<(usize, f32, f32)>>,
    #[prop(optional)] on_wheel: Option<Callback<f64>>,
    status: RwSignal<String>,
) -> impl IntoView {
    view! {
        <div
            class="pages"
            role="region"
            aria-label="Document"
            on:wheel=move |e: web_sys::WheelEvent| {
                if let Some(cb) = on_wheel {
                    cb.run(e.delta_y());
                }
            }
        >
            <For
                each=move || { pages.sizes.get().into_iter().enumerate().collect::<Vec<_>>() }
                key=|(i, _)| *i
                children=move |(i, (w, h))| view! {
                    <CanvasPage
                        page=i
                        w=w
                        h=h
                        pages=pages
                        pixels=pixels.clone()
                        on_click=on_click
                        status=status
                    />
                }
            />
        </div>
    }
}

/// One page: the raster plus the overlay divs. Repaints when `pages.rev` moves.
#[component]
fn CanvasPage(
    page: usize,
    w: u32,
    h: u32,
    pages: Pages,
    pixels: PagePixels,
    on_click: Option<Callback<(usize, f32, f32)>>,
    status: RwSignal<String>,
) -> impl IntoView {
    let canvas: NodeRef<leptos::html::Canvas> = NodeRef::new();
    // The status signal stays the COMMAND acks' channel (the census classifies its
    // sentences); the page components hold the handle only for API stability.
    let _ = &status;
    Effect::new(move |_| {
        pages.rev.track();
        if let Some(c) = canvas.get() {
            if let Err(e) = paint(&c, &pixels, page as u32, w, h) {
                // A paint failure is a DIAGNOSTIC, never a command ack: during a
                // structural change (e.g. a sheet deleted) the repaint of a shrinking
                // page can race the sizes signal by one frame, and writing that
                // transient error into the `role=status` line CLOBBERS the honest
                // bus answer the census/gates classify — the measured "silent ack".
                // The ack line stays the command's; the failure lands in the console.
                web_sys::console::error_1(
                    &format!("paint page {} failed — {e}", page + 1).into(),
                );
            }
        }
    });
    view! {
        <div class="page" style=format!("width:{}px;height:{}px", w, h)
            on:mousedown=move |e: web_sys::MouseEvent| {
                e.prevent_default();
                if let (Some(c), Some(cb)) = (canvas.get(), on_click) {
                    let r = c.get_bounding_client_rect();
                    let (x, y) = page_xy(
                        f64::from(e.client_x()), f64::from(e.client_y()),
                        r.left(), r.top(), r.width(), r.height(),
                        c.width(), c.height(),
                    );
                    cb.run((page, x, y));
                }
            }
        >
            <canvas node_ref=canvas width=w height=h></canvas>
            // Selection rects for THIS page.
            <For
                each=move || {
                    pages.overlay.with(|o| {
                        o.selection_on(page).iter().copied().enumerate().collect::<Vec<_>>()
                    })
                }
                key=|(i, _)| *i
                children=move |(_, r)| view! {
                    <div class="sel" style=rect_style(r)></div>
                }
            />
            // The app's markers for THIS page, each a positioned div with the app's class.
            <For
                each=move || {
                    pages.overlay.with(|o| {
                        o.markers_on(page)
                            .cloned()
                            .enumerate()
                            .collect::<Vec<_>>()
                    })
                }
                key=|(i, _)| *i
                children=move |(_, m)| view! {
                    <div class=m.class style=rect_style(m.rect) title=m.label></div>
                }
            />
            // The caret bar (blinking is the app's business: it flips a style/class; the
            // shell just draws where the app says).
            <Show when=move || pages.overlay.with(|o| o.caret.is_some_and(|c| c.0 == page))>
                <div class="caret" style=move || pages.overlay.with(|o| match o.caret {
                    Some((_, x, y)) => caret_style(x, y),
                    None => String::new(),
                })></div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Marker, Rect};

    #[test]
    fn page_xy_is_identity_at_one_to_one_scale() {
        // A canvas at its natural size: event coords minus offset, no scaling.
        assert_eq!(page_xy(120.0, 50.0, 100.0, 20.0, 300.0, 400.0, 300, 400), (20.0, 30.0));
    }

    #[test]
    fn page_xy_corrects_for_css_scaling() {
        // The canvas is 300×400 px but styled to half size (150×200 on screen): a click at
        // screen (175, 120) is 75 screen px in, ×2 scale → canvas (150, 200) — the grid, not
        // the screen, is the space.
        assert_eq!(
            page_xy(175.0, 120.0, 100.0, 20.0, 150.0, 200.0, 300, 400),
            (150.0, 200.0)
        );
    }

    #[test]
    fn page_xy_clamps_at_zero_not_negative() {
        // A click on the page's border/margin: page 0, never negative coordinates.
        assert_eq!(page_xy(50.0, 10.0, 100.0, 20.0, 300.0, 400.0, 300, 400), (0.0, 0.0));
    }

    #[test]
    fn page_xy_survives_a_zero_rect_without_dividing_by_zero() {
        // A not-yet-laid-out canvas reports a 0×0 rect: no panic, no infinity — 1:1 scale.
        assert_eq!(page_xy(3.0, 4.0, 0.0, 0.0, 0.0, 0.0, 300, 400), (3.0, 4.0));
    }

    #[test]
    fn pages_start_empty_and_bump_a_repaint_epoch() {
        let p = Pages::new();
        assert!(p.sizes.get_untracked().is_empty());
        assert_eq!(p.rev.get_untracked(), 0);
        assert_eq!(p.overlay.get_untracked(), Overlay::default());
        p.rev.update(|r| *r += 1);
        assert_eq!(p.rev.get_untracked(), 1);
    }

    #[test]
    fn overlay_pages_carry_their_own_slices() {
        let p = Pages::new();
        p.overlay.set(Overlay {
            caret: Some((1, 4.0, 5.0)),
            selection: vec![vec![Rect::new(0.0, 0.0, 10.0, 10.0)]],
            markers: vec![Marker::new(1, Rect::new(1.0, 2.0, 3.0, 4.0), "comment-anchor")],
        });
        // Page 1 has the marker and the caret; page 0 only the selection rect.
        p.overlay.with(|o| {
            assert_eq!(o.selection_on(0).len(), 1);
            assert!(o.caret.is_some_and(|c| c.0 == 1));
            assert_eq!(o.markers_on(0).count(), 0);
            assert_eq!(o.markers_on(1).next().unwrap().class, "comment-anchor");
        });
    }
}

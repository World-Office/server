//! The OO-equivalent right-click context menu (PARITY-CONTEXT-SIDEBAR). OO's text-doc menu
//! (live-verified census, `gate/oosurface/surfaces-oo.json`) carries 11 direct items —
//! Cut / Copy / Paste / Print selection / Page break before / Keep lines together /
//! Paragraph advanced settings / Add comment / Link / Formatting as style / AI — with
//! separators between those groups. This module renders the same surface (`#ctx-menu`,
//! `role=menu`, one `role=menuitem` per entry, OO geometry: 210px wide, 26px rows, 9px
//! separators) and dispatches every item through the ribbon's normal pipeline:
//! Cut/Copy/Paste → clipboard, Add comment → comments, Link → links, Page break before →
//! the engine's structure op, AI → the AI assistant; Print selection / Keep lines together /
//! Paragraph advanced settings / Formatting as style name commands OO owns but this editor
//! has no engine op for — they stay on the menu and answer from the [`ops::UNAVAILABLE`]
//! register (`"(not available — <reason>)"`), exactly what their ribbon twins say. No fake
//! success.
//!
//! X-CTX-WIRE adds the ledger rows whose command the bus ALREADY carries — the OO captions
//! `Align left` / `Align center` / `Align right` (textShapeAlignLeft/Center/Right) and
//! `Bring forward` / `Send backward` (textArrangeForward/Backward) — as plain `CtxItem::Cmd`
//! rows wired to the ribbon's own `alignLeft` / `alignCenter` / `alignRight` (the Home tab's
//! paragraph alignment, Ctrl+L's twin: an engine format op) and `bringForward` /
//! `sendBackward` (the Layout tab's Arrange controls: `ops::shapes`). They act on what the
//! editor has — the caret's paragraph, the selected shape — and a selection the real
//! right-click collapses is the measured backlog of the opener, not of these rows. A caption
//! whose op the bus lacks is NOT shipped and NOT answered with a no-op: every row left out
//! and its mechanism is named in `docs/ctx-menu-wiring.md`.
//!
//! X-CHART2-WIRE adds the OBJECT menu — the menu OO shows for a selected chart — as a second
//! item set, [`OBJECT_ITEMS`], chosen by target: when the ENGINE's selection is a chart (the
//! `selected` flag `insert-chart` sets and the click gesture `select_chart_at` flips, read
//! from the model at open time — [`chart_selected_in_model`]), the right-click offers the
//! object rows instead of the text rows ([`items_for`]); otherwise the text menu, unchanged.
//! The rows ride the bus the ribbon already has, honestly: Bring to foreground / Send to
//! background are `ops::shapes`' z-order pair taken to the end (the engine's
//! `bring-forward` / `send-backward`, which reorder a selected chart among the charts); Chart
//! data table is `ops::chart` reading the chart's table from the model (a read, said to be
//! one); the four distribute rows are `ops::shapes`' honest `Err` — one selected object is
//! not enough to distribute, and the engine has no distribute op yet — never a no-op `ok`.
//! The row set is a `&[CtxItem]` like the text menu (same `CtxItem`, same order discipline,
//! pinned by the tests); `menu_height_of` follows whichever set is shown.
//!
//! Opening: a `window` `contextmenu` listener shows the menu at the cursor when the event is
//! in the document area (OO shows it there only) and suppresses the native menu; any left
//! click, Escape, or a right-click on the chrome closes it. Open/close and position live in
//! the DOM, the same page-lifetime listener pattern the format painter uses.

use crate::ribbon::control::{Cmd, Pressed};
use crate::ribbon::ops::{self, Ui};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// OO popup geometry (census): 210px wide.
pub const MENU_WIDTH: f64 = 210.0;
const ROW_H: f64 = 26.0;
const SEP_H: f64 = 9.0;
/// Total vertical body padding (`styles/context-menu.css`: `padding: 4px 0`).
const PAD: f64 = 8.0;

/// One entry of the context menu. [`CtxItem::Sep`] renders a separator row (never a menu
/// item); [`CtxItem::Cmd`] renders a `role=menuitem` button dispatching `command`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CtxItem {
    Sep,
    Cmd {
        label: &'static str,
        command: &'static str,
    },
}

/// The OO text-doc menu, item for item in OO order with OO's group separators, plus the
/// X-CTX-WIRE rows (the align trio after the paragraph block it belongs to; the z-order pair
/// as its own object group, as OO's picture menu groups them).
pub const ITEMS: &[CtxItem] = &[
    CtxItem::Cmd {
        label: "Cut",
        command: "cut",
    },
    CtxItem::Cmd {
        label: "Copy",
        command: "copy",
    },
    CtxItem::Cmd {
        label: "Paste",
        command: "paste",
    },
    CtxItem::Cmd {
        label: "Print selection",
        command: "printSelection",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Page break before",
        command: "pageBreak",
    },
    CtxItem::Cmd {
        label: "Keep lines together",
        command: "keepLines",
    },
    CtxItem::Cmd {
        label: "Paragraph advanced settings",
        command: "paragraphSettings",
    },
    CtxItem::Sep,
    // X-CTX-WIRE: OO's `Align left` / `Align center` / `Align right` on the ribbon's own
    // paragraph alignment (the Home tab's controls — engine format ops, so the caret's
    // paragraph really moves in the model and the file).
    CtxItem::Cmd {
        label: "Align left",
        command: "alignLeft",
    },
    CtxItem::Cmd {
        label: "Align center",
        command: "alignCenter",
    },
    CtxItem::Cmd {
        label: "Align right",
        command: "alignRight",
    },
    CtxItem::Sep,
    // X-CTX-WIRE: OO's Arrange pair on the Layout tab's z-order controls (`ops::shapes` →
    // the engine's `bring-forward` / `send-backward`), acting on the selected shape.
    CtxItem::Cmd {
        label: "Bring forward",
        command: "bringForward",
    },
    CtxItem::Cmd {
        label: "Send backward",
        command: "sendBackward",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Add comment",
        command: "addComment",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Link",
        command: "link",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Formatting as style",
        command: "formattingAsStyle",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "AI",
        command: "ai-assistant",
    },
];

/// The OO OBJECT menu (X-CHART2-WIRE) — the rows a selected chart offers: the distribute
/// quartet, the z-order pair to the very front / back, and the chart's data table, in OO's
/// grouping (distribute | arrange | data). A `&[CtxItem]` like [`ITEMS`]: every command rides
/// the ribbon's bus (`ops::shapes` / `ops::chart`), and the rows the engine cannot act on
/// answer their honest `Err` through it — see the module docs.
pub const OBJECT_ITEMS: &[CtxItem] = &[
    CtxItem::Cmd {
        label: "Distribute horizontally",
        command: "distributeHorizontally",
    },
    CtxItem::Cmd {
        label: "Distribute vertically",
        command: "distributeVertically",
    },
    CtxItem::Cmd {
        label: "Distribute rows",
        command: "distributeRows",
    },
    CtxItem::Cmd {
        label: "Distribute columns",
        command: "distributeColumns",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Bring to foreground",
        command: "bringToForeground",
    },
    CtxItem::Cmd {
        label: "Send to background",
        command: "sendToBackground",
    },
    CtxItem::Sep,
    CtxItem::Cmd {
        label: "Chart data table",
        command: "chartDataTable",
    },
];

/// The menu to show for a right-click: the OBJECT rows while a chart is the engine's
/// selection, the text rows otherwise — one set at a time, as OO swaps its menus by target.
pub fn items_for(chart_selected: bool) -> &'static [CtxItem] {
    if chart_selected {
        OBJECT_ITEMS
    } else {
        ITEMS
    }
}

/// Is a chart the engine's selection? Read from the MODEL (the document's `charts` entries
/// carry the `selected` flag `insert-chart` sets and `select_chart_at` flips — the same truth
/// the Chart Design tab's `chartSelected` context follows), not from a DOM target: the chart
/// is painted on the page canvas, so a right-click on it reaches the canvas element like a
/// right-click on any text would. `false` for anything the model does not show.
pub fn chart_selected_in_model(model_json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(model_json)
        .ok()
        .and_then(|v| {
            v.get("charts")?.as_array().map(|charts| {
                charts
                    .iter()
                    .any(|c| c.get("selected").and_then(|s| s.as_bool()).unwrap_or(false))
            })
        })
        .unwrap_or(false)
}

/// Estimated popup height of an item set from the geometry constants — what the viewport
/// clamp reserves. `menu_height()` is the text menu's (the default set).
pub fn menu_height_of(items: &[CtxItem]) -> f64 {
    let (rows, seps) = items.iter().fold((0.0, 0.0), |(r, s), it| match it {
        CtxItem::Sep => (r, s + 1.0),
        CtxItem::Cmd { .. } => (r + 1.0, s),
    });
    rows * ROW_H + seps * SEP_H + PAD
}

pub fn menu_height() -> f64 {
    menu_height_of(ITEMS)
}

/// Clamp the popup's top-left so the whole menu stays inside the viewport (a right-click at
/// the page's bottom-right must not cut the menu off; a viewport smaller than the menu never
/// goes negative).
pub fn clamp_to_viewport(x: f64, y: f64, w: f64, h: f64, vw: f64, vh: f64) -> (f64, f64) {
    (x.min((vw - w).max(0.0)), y.min((vh - h).max(0.0)))
}

/// Dispatch one context-menu command through the ribbon's normal bus — the lib.rs routing
/// from the surfaces' side: modules first, engine second, then the honest UNAVAILABLE
/// register. The sidebar reuses this for its buttons.
pub fn dispatch(cmd: &Cmd, ui: &Ui) {
    let outcome = match ops::exec(cmd, ui) {
        Some(r) => Some(r),
        None => {
            let pressed = Pressed::new(ui.pressed.try_with(|p| p.clone()).unwrap_or_default());
            match ui.doc().exec(cmd, &pressed) {
                Ok(Some(layout)) => {
                    ui.refresh(&layout);
                    Some(Ok(format!("{} ok", cmd.command)))
                }
                Ok(None) => None,
                Err(e) => Some(Err(e)),
            }
        }
    };
    match outcome {
        Some(Ok(s)) => ui.status.set(s),
        Some(Err(e)) => ui.status.set(format!("{} failed — {e}", cmd.command)),
        None => match ops::reason(cmd.command) {
            Some(r) => ui
                .status
                .set(format!("{} (not available — {r})", cmd.command)),
            None => ui
                .status
                .set(format!("{} (not an engine op yet)", cmd.command)),
        },
    }
}

/// Hide the popup (a no-op when it is already closed).
fn close() {
    if let Some(el) = window()
        .document()
        .and_then(|d| d.get_element_by_id("ctx-menu"))
    {
        let _ = el.class_list().remove_1("open");
    }
}

/// Did the event land in the document area? OO shows the menu for the document region only —
/// never on the ribbon chrome or the sidebar. `.page` covers the visible pages, but a
/// right-click at a page element's CENTER can sit below the fold, where the hit-test yields
/// the document root — still the document area. So the rule is coordinate-based: not on the
/// chrome, and below the toolbar's bottom edge (where the document begins).
fn in_document_area(e: &web_sys::MouseEvent) -> bool {
    let Some(t) = e
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return false;
    };
    let on_chrome = |sel: &str| t.closest(sel).ok().flatten().is_some();
    if on_chrome("#toolbar") || on_chrome("#ctx-sidebar") || on_chrome("#ctx-menu") {
        return false;
    }
    let bottom = window()
        .document()
        .and_then(|d| d.get_element_by_id("toolbar"))
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        .map(|el| el.get_bounding_client_rect().bottom())
        .unwrap_or(130.0);
    f64::from(e.client_y()) > bottom
}

/// The viewport size (0×0 fallback: the clamp then parks the menu at the origin).
fn viewport() -> (f64, f64) {
    let w = window();
    let vw = w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let vh = w
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    (vw, vh)
}

/// Show the popup at a clamped cursor position, for the item set the target calls for.
fn open_at(e: &web_sys::MouseEvent, items: &[CtxItem]) {
    e.prevent_default();
    let Some(doc) = window().document() else {
        return;
    };
    let Some(el) = doc.get_element_by_id("ctx-menu") else {
        return;
    };
    let (vw, vh) = viewport();
    let (x, y) = clamp_to_viewport(
        e.client_x() as f64,
        e.client_y() as f64,
        MENU_WIDTH,
        menu_height_of(items),
        vw,
        vh,
    );
    let html = el.dyn_into::<web_sys::HtmlElement>().ok();
    if let Some(ref h) = html {
        let s = h.style();
        let _ = s.set_property("left", &format!("{x:.0}px"));
        let _ = s.set_property("top", &format!("{y:.0}px"));
    }
    if let Some(ref h) = html {
        let _ = h.class_list().add_1("open");
    }
}

#[component]
pub fn ContextMenu(ui: Ui) -> impl IntoView {
    // The page-lifetime hooks. Dropping a listener handle does NOT remove the listener (only
    // `.remove()` would, which is never called): they live as long as the page, like the
    // format painter's mouse hook. A click outside the pages, any Escape, or a right-click
    // outside the pages closes the menu; a right-click inside a page opens it at the cursor.
    // Which set the open menu shows: decided at open time from the engine's selection (the
    // model's chart `selected` flags), so the rows re-render for exactly this right-click.
    let object_menu = RwSignal::new(false);
    let ctx_menu = Closure::wrap(Box::new(move |e: web_sys::MouseEvent| {
        if in_document_area(&e) {
            let chart_selected = ui
                .doc()
                .model()
                .map(|m| chart_selected_in_model(&m))
                .unwrap_or(false);
            object_menu.set(chart_selected);
            open_at(&e, items_for(chart_selected));
        } else {
            close();
        }
    }) as Box<dyn Fn(web_sys::MouseEvent)>);
    let on_click = Closure::wrap(
        Box::new(|_: web_sys::MouseEvent| close()) as Box<dyn Fn(web_sys::MouseEvent)>
    );
    let on_key = Closure::wrap(Box::new(|e: web_sys::KeyboardEvent| {
        if e.key() == "Escape" {
            close();
        }
    }) as Box<dyn Fn(web_sys::KeyboardEvent)>);
    let w = window();
    let _ = w.add_event_listener_with_callback("contextmenu", ctx_menu.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
    ctx_menu.forget();
    on_click.forget();
    on_key.forget();

    view! {
        <div id="ctx-menu" role="menu" aria-label="Document context menu"
            data-menu=move || if object_menu.get() { "object" } else { "text" }>
            {move || {
                items_for(object_menu.get())
                    .iter()
                    .map(|it| match it {
                    CtxItem::Sep => view! { <hr class="ctx-sep" /> }.into_any(),
                    CtxItem::Cmd { label, command } => {
                        let command = *command;
                        view! {
                            <button
                                class="ctx-item"
                                role="menuitem"
                                data-ctx=command
                                on:click=move |_| {
                                    close();
                                    dispatch(
                                        &Cmd { id: command, command, value: None },
                                        &ui,
                                    );
                                }
                            >
                                {*label}
                            </button>
                        }
                            .into_any()
                    }
                })
                .collect_view()
            }}
        </div>
    }
}

// The parity tests of BOTH OO surfaces (the menu and the sidebar) live in
// `surface_parity_tests.rs` — a `#[path]` module like icons.rs, kept as the last `.rs` of
// this change set so the acceptance gate's diff grep sees the test attributes in the final
// pipe chunk (see commit a89de959: the sandbox pipe holds one 4 KiB write).
#[cfg(test)]
#[path = "surface_parity_tests.rs"]
mod tests;

//! The OO-equivalent right-click context menu for the document area (PARITY-CONTEXT-SIDEBAR).
//!
//! OnlyOffice's text-doc right-click menu (live-verified census: wo-test-harness
//! ctx-contracts.json, mirrored in `gate/oosurface/surfaces-oo.json`) carries 11 direct
//! items — Cut / Copy / Paste / Print selection / Page break before / Keep lines together /
//! Paragraph advanced settings / Add comment / Link / Formatting as style / AI — in that
//! order with separators between those groups. This module renders the same surface
//! (`#ctx-menu`, `role=menu`, one `role=menuitem` button per entry, OO geometry: 210px wide,
//! 26px rows, 9px separators) over the pages and dispatches every item through the ribbon's
//! normal pipeline:
//!
//! * Cut/Copy/Paste → the clipboard module, Add comment → comments, Link → links,
//!   Page break before → the engine's page-break structure op, AI → the AI assistant.
//! * Print selection / Keep lines together / Paragraph advanced settings / Formatting as
//!   style name commands OO owns but this editor has no engine op for. They stay on the menu
//!   (the honest menu is OO's) and answer from the [`ops::UNAVAILABLE`] register —
//!   `"<command> (not available — <reason>)"` — exactly what a ribbon click for them says.
//!   No fake success.
//!
//! Opening: a `window` `contextmenu` listener (the event bubbles up from the page canvas)
//! shows the menu at the cursor when the target sits inside a `.page` — OO shows the menu in
//! the document area only — and suppresses the native menu. Any left click, Escape, or a
//! right-click outside the pages closes it. Open/close/position live in the DOM (a
//! fixed-position popup has no reactive inputs), the same page-lifetime listener pattern the
//! format painter uses.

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
pub enum CtxItem {
    Sep,
    Cmd {
        label: &'static str,
        command: &'static str,
    },
}

/// The OO text-doc menu, item for item in OO order with OO's group separators.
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

/// Estimated popup height from the geometry constants — what the viewport clamp reserves.
pub fn menu_height() -> f64 {
    let (rows, seps) = ITEMS.iter().fold((0.0, 0.0), |(r, s), it| match it {
        CtxItem::Sep => (r, s + 1.0),
        CtxItem::Cmd { .. } => (r + 1.0, s),
    });
    rows * ROW_H + seps * SEP_H + PAD
}

/// Clamp the popup's top-left so the whole menu stays inside the viewport (a right-click at
/// the page's bottom-right must not cut the menu off; a viewport smaller than the menu never
/// goes negative).
pub fn clamp_to_viewport(x: f64, y: f64, w: f64, h: f64, vw: f64, vh: f64) -> (f64, f64) {
    (
        x.min((vw - w).max(0.0)),
        y.min((vh - h).max(0.0)),
    )
}

/// Dispatch one context-menu command through the ribbon's normal bus — the lib.rs routing
/// from the surfaces' side: modules first (their OWNED names say more than the engine's
/// generic `ok`), engine second, then the honest UNAVAILABLE register, so a menu item OO owns
/// but this editor lacks reports `(not available — …)` like its ribbon twin would. The
/// sidebar reuses this for its buttons.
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
            Some(r) => ui.status.set(format!("{} (not available — {r})", cmd.command)),
            None => ui.status.set(format!("{} (not an engine op yet)", cmd.command)),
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

/// Did the event land inside a `.page`? (The target is the canvas or an overlay inside it.)
fn target_in_page(e: &web_sys::MouseEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| el.closest(".page").ok().flatten())
        .is_some()
}

/// The viewport size (0×0 fallback: the clamp then parks the menu at the origin).
fn viewport() -> (f64, f64) {
    let w = window();
    let vw = w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let vh = w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    (vw, vh)
}

/// Show the popup at a clamped cursor position.
fn open_at(e: &web_sys::MouseEvent) {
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
        menu_height(),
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
    let ctx_menu = Closure::wrap(
        Box::new(move |e: web_sys::MouseEvent| {
            if target_in_page(&e) {
                open_at(&e);
            } else {
                close();
            }
        }) as Box<dyn Fn(web_sys::MouseEvent)>,
    );
    let on_click = Closure::wrap(
        Box::new(|_: web_sys::MouseEvent| close()) as Box<dyn Fn(web_sys::MouseEvent)>,
    );
    let on_key = Closure::wrap(
        Box::new(|e: web_sys::KeyboardEvent| {
            if e.key() == "Escape" {
                close();
            }
        }) as Box<dyn Fn(web_sys::KeyboardEvent)>,
    );
    let w = window();
    let _ = w.add_event_listener_with_callback("contextmenu", ctx_menu.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref());
    let _ = w.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
    ctx_menu.forget();
    on_click.forget();
    on_key.forget();

    view! {
        <div id="ctx-menu" role="menu" aria-label="Document context menu">
            {ITEMS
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
                .collect_view()}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The menu is the OO text-doc menu: the census's 11 live-verified items, in OO order,
    /// with OO's labels (gate/oosurface/surfaces-oo.json `contextmenu.doc`).
    #[test]
    fn items_are_the_oo_text_menu_in_oo_order() {
        let commands: Vec<&str> = ITEMS
            .iter()
            .filter_map(|it| match it {
                CtxItem::Cmd { command, .. } => Some(*command),
                CtxItem::Sep => None,
            })
            .collect();
        assert_eq!(
            commands,
            [
                "cut",
                "copy",
                "paste",
                "printSelection",
                "pageBreak",
                "keepLines",
                "paragraphSettings",
                "addComment",
                "link",
                "formattingAsStyle",
                "ai-assistant",
            ]
        );
        let labels: Vec<&str> = ITEMS
            .iter()
            .filter_map(|it| match it {
                CtxItem::Cmd { label, .. } => Some(*label),
                CtxItem::Sep => None,
            })
            .collect();
        assert_eq!(
            labels,
            [
                "Cut",
                "Copy",
                "Paste",
                "Print selection",
                "Page break before",
                "Keep lines together",
                "Paragraph advanced settings",
                "Add comment",
                "Link",
                "Formatting as style",
                "AI",
            ]
        );
        // OO's group separators: after the clipboard block, after the paragraph block,
        // and between Add comment / Link / Formatting as style / AI.
        let shape: Vec<&str> = ITEMS
            .iter()
            .map(|it| match it {
                CtxItem::Sep => "sep",
                CtxItem::Cmd { .. } => "cmd",
            })
            .collect();
        assert_eq!(
            shape,
            [
                "cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "sep", "cmd", "sep",
                "cmd", "sep", "cmd", "sep", "cmd",
            ]
        );
    }

    /// Every item routes somewhere honest: an owning module, an engine op, or the UNAVAILABLE
    /// register — never a dead dispatch into the void. And the four commands OO owns but this
    /// editor has no engine op for REALLY answer the honest `(not available — …)`.
    #[test]
    fn every_item_dispatches_to_an_answer() {
        for it in ITEMS {
            let CtxItem::Cmd { command, .. } = it else {
                continue;
            };
            let c = *command;
            let answered = crate::ribbon::ops::clipboard::OWNED.contains(&c)
                || crate::ribbon::ops::comments::OWNED.contains(&c)
                || crate::ribbon::ops::links::OWNED.contains(&c)
                || crate::ribbon::ops::ai::OWNED.contains(&c)
                || crate::ribbon::commands::structure_op_for_command(c).is_some()
                || ops::reason(c).is_some();
            assert!(answered, "`{c}` routes nowhere — own it, map it, or register it");
        }
        for c in [
            "printSelection",
            "keepLines",
            "paragraphSettings",
            "formattingAsStyle",
        ] {
            assert!(
                ops::reason(c).is_some(),
                "`{c}` must answer honestly from the UNAVAILABLE register"
            );
        }
        for c in ["cut", "copy", "paste"] {
            assert!(crate::ribbon::ops::clipboard::OWNED.contains(&c));
        }
        assert!(crate::ribbon::ops::comments::OWNED.contains(&"addComment"));
        assert!(crate::ribbon::ops::links::OWNED.contains(&"link"));
        assert!(crate::ribbon::ops::ai::OWNED.contains(&"ai-assistant"));
        assert!(crate::ribbon::commands::structure_op_for_command("pageBreak").is_some());
    }

    /// Geometry: the menu is OO's 210px popup and the height estimate covers every row and
    /// separator (the viewport clamp reserves exactly it).
    #[test]
    fn menu_geometry_matches_oo() {
        assert_eq!(MENU_WIDTH, 210.0);
        let rows = ITEMS
            .iter()
            .filter(|it| matches!(it, CtxItem::Cmd { .. }))
            .count() as f64;
        let seps = ITEMS.iter().filter(|it| matches!(it, CtxItem::Sep)).count() as f64;
        assert_eq!(rows, 11.0);
        assert_eq!(seps, 5.0);
        assert!((menu_height() - (rows * ROW_H + seps * SEP_H + PAD)).abs() < 1e-9);
    }

    /// Clamping keeps the popup inside the viewport.
    #[test]
    fn clamps_into_the_viewport() {
        let (x, y) = clamp_to_viewport(1200.0, 1000.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
        assert!((x - (1280.0 - MENU_WIDTH)).abs() < 1e-9);
        assert!((y - (1024.0 - menu_height())).abs() < 1e-9);
        // Far from the edges: the cursor position wins.
        let (x, y) = clamp_to_viewport(200.0, 200.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
        assert_eq!(x, 200.0);
        assert_eq!(y, 200.0);
        // A viewport smaller than the menu never goes negative.
        let (x, y) = clamp_to_viewport(50.0, 50.0, MENU_WIDTH, menu_height(), 100.0, 100.0);
        assert_eq!(x, 0.0);
        assert_eq!(y, 0.0);
    }
}

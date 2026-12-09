//! The shared modal dialog shell (DD-SEARCH) — the ONE modal window every depth dialog
//! (search, paragraph, link, margins, size, list, toc, columns) opens in. OO look: white
//! window over a dimmed full-viewport overlay, ~34px title bar, tablist when the dialog has
//! tabs, right-aligned footer with the primary OK.
//!
//! Contract (the later dialog tasks call these — keep the names):
//! * [`DialogSpec`] + [`open`] / [`close`] / [`is_open`] / [`active_tab`] — the ONE open
//!   dialog (`thread_local! OPEN`, the `PanelState` pattern every ops module uses).
//! * [`register_body`] — a dialog module registers its form as `fn(Ui) -> AnyView`; a dialog
//!   MAY also register an OK hook ([`register_on_ok`]) and a close hook ([`register_on_close`])
//!   (the find dialog's OK = find next, its Escape collapses the selection).
//! * [`DialogHost`] — mounted ONCE in `ops::Panels`; renders `#dialog-overlay >
//!   #dialog-<id>` while a dialog is open and nothing otherwise.
//! * [`refocus`] — after a `ui.refresh()` triggered from inside the dialog (a refresh puts
//!   the keyboard back in the editor), hand the keyboard back to the dialog.
//! * [`cm_to_twips`] / [`twips_to_cm`] — the ONE unit conversion (1 cm = 567 twips); dialog
//!   fields are cm/pt, the engine stays twips. Never write a second one.
//!
//! Keyboard: Escape = Cancel (close), Enter = OK (unless focus is on a `<select>`/`<textarea>`),
//! Tab / Shift+Tab cycle INSIDE the dialog, Ctrl+Z / Ctrl+Y reach the engine's undo/redo (a
//! replace must be undoable while the dialog stays open). Focus goes to the first field on
//! open (after the DOM exists — request_animation_frame) and back to the editor on close.

use leptos::prelude::*;
use std::cell::Cell;
use std::collections::HashMap;
use wasm_bindgen::closure::Closure as WasmClosure;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

use super::ops::Ui;

/// Which dialog to show and with which tabs (`&[]` = no tablist).
#[derive(Clone, Copy)]
pub struct DialogSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub tabs: &'static [&'static str],
}

thread_local! {
    /// The ONE open dialog and its active tab. `None` = closed (the host renders nothing).
    static OPEN: std::cell::RefCell<Option<(DialogSpec, usize)>> = const { std::cell::RefCell::new(None) };
    /// id → registered form (`fn(Ui) -> AnyView`).
    static BODIES: std::cell::RefCell<HashMap<&'static str, fn(Ui) -> AnyView>> = std::cell::RefCell::new(HashMap::new());
    /// id → OK hook (Enter / the OK button).
    static ON_OK: std::cell::RefCell<HashMap<&'static str, fn(&Ui)>> = std::cell::RefCell::new(HashMap::new());
    /// id → extra footer view (a per-dialog action button, e.g. the Link dialog's Remove)
    /// rendered between Cancel and OK. Empty map = the plain Cancel/OK footer.
    static FOOTERS: std::cell::RefCell<HashMap<&'static str, fn(Ui) -> AnyView>> = std::cell::RefCell::new(HashMap::new());
    /// id → close hook (Escape / Cancel — the find dialog collapses the selection here).
    static ON_CLOSE: std::cell::RefCell<HashMap<&'static str, fn(&Ui)>> = std::cell::RefCell::new(HashMap::new());
    /// The host's render bump (signals need a reactive owner — created by DialogHost).
    static RENDER: Cell<Option<RwSignal<u32>>> = const { Cell::new(None) };
    /// The host's `Ui` (Copy) — what the keyboard handlers and OK/Close hooks run against.
    static HOST_UI: Cell<Option<Ui>> = const { Cell::new(None) };
    /// The window keydown listener while a dialog is open.
    static KEY: std::cell::RefCell<Option<WasmClosure<dyn FnMut(&KeyboardEvent)>>> = std::cell::RefCell::new(None);
    /// The last focused element INSIDE the open dialog — `refocus` returns there.
    static LAST_FOCUS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// The document focusin listener while a dialog is open (feeds LAST_FOCUS).
    static FOCUSIN: std::cell::RefCell<Option<WasmClosure<dyn FnMut(&web_sys::FocusEvent)>>> = std::cell::RefCell::new(None);
}

/// cm → twips (1 cm = 567 twips). THE conversion — dialog fields are cm, the engine twips.
pub fn cm_to_twips(cm: f64) -> i32 {
    (cm * 567.0).round() as i32
}

/// twips → cm. THE conversion back.
pub fn twips_to_cm(twips: i32) -> f64 {
    twips as f64 / 567.0
}

fn bump() {
    if let Some(r) = RENDER.with(Cell::get) {
        r.update(|v| *v += 1);
    }
}

fn spec_now() -> Option<DialogSpec> {
    OPEN.with(|o| o.borrow().as_ref().map(|(s, _)| *s))
}

/// Open the dialog (closes whatever was open — there is ONE). Tab 0 active.
pub fn open(spec: DialogSpec) {
    OPEN.with(|o| *o.borrow_mut() = Some((spec, 0)));
    LAST_FOCUS.with(|l| *l.borrow_mut() = None);
    bump();
    attach_listeners();
    // Focus the first field once the freshly-rendered DOM exists (the next animation frame).
    if let Some(w) = web_sys::window() {
        let cb = WasmClosure::<dyn FnMut(f64)>::new(move |_ts| focus_first_field());
        let _ = w.request_animation_frame(cb.as_ref().unchecked_ref::<js_sys::Function>());
        cb.forget(); // runs once; the leak is one tiny closure per dialog open
    }
}

/// Close the open dialog (Cancel semantics): run the dialog's close hook, hand the keyboard
/// back to the editor, drop the listeners and the match highlights' trigger (the module's
/// hook does its own overlay cleanup).
pub fn close() {
    let closed = OPEN.with(|o| o.borrow_mut().take());
    detach_listeners();
    bump();
    let Some((spec, _)) = closed else { return };
    if let Some(ui) = HOST_UI.with(Cell::get) {
        let f = ON_CLOSE.with(|m| m.borrow().get(spec.id).copied());
        if let Some(f) = f {
            f(&ui);
        }
    }
    crate::editor::focus_input();
}

/// Is THIS dialog open?
pub fn is_open(id: &str) -> bool {
    OPEN.with(|o| o.borrow().as_ref().is_some_and(|(s, _)| s.id == id))
}

/// The active tab of THIS open dialog (0-based), None when closed (or not this dialog).
pub fn active_tab(id: &str) -> Option<usize> {
    OPEN.with(|o| {
        o.borrow()
            .as_ref()
            .filter(|(s, _)| s.id == id)
            .map(|(_, t)| *t)
    })
}

/// Switch the open dialog's tab (a tab button's click).
pub fn set_active_tab(id: &str, tab: usize) {
    OPEN.with(|o| {
        if let Some((s, t)) = o.borrow_mut().as_mut() {
            if s.id == id {
                *t = tab;
            }
        }
    });
    bump();
}

/// Register the dialog's form. Called once from the module's `Panel` (mounted at startup).
pub fn register_body(id: &'static str, body: fn(Ui) -> AnyView) {
    BODIES.with(|b| b.borrow_mut().insert(id, body));
}

/// Register the OK hook (Enter / `#dialog-ok`). Without one, OK = Cancel.
pub fn register_on_ok(id: &'static str, f: fn(&Ui)) {
    ON_OK.with(|m| m.borrow_mut().insert(id, f));
}

/// Register an extra footer view for THIS dialog (rendered between Cancel and OK — e.g. the
/// Link dialog's Remove). `fn(Ui) -> AnyView` like the body; register once from the module's
/// `Panel`.
pub fn register_footer(id: &'static str, f: fn(Ui) -> AnyView) {
    FOOTERS.with(|m| m.borrow_mut().insert(id, f));
}

/// Register the close hook (Escape / Cancel / the ✕ button).
pub fn register_on_close(id: &'static str, f: fn(&Ui)) {
    ON_CLOSE.with(|m| m.borrow_mut().insert(id, f));
}

/// Re-focus the open dialog after a `ui.refresh` triggered from inside it (a refresh hands
/// the keyboard to the editor; the dialog stays open and keeps the keyboard). Focus returns
/// to the element that had it inside the dialog, else the first field.
pub fn refocus() {
    let Some(spec) = spec_now() else { return };
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let last = LAST_FOCUS.with(|l| l.borrow().clone());
    if let Some(id) = last {
        if let Some(el) = doc.get_element_by_id(&id) {
            if let Ok(input) = el.dyn_into::<HtmlElement>() {
                let _ = input.focus();
                return;
            }
        }
    }
    focus_first_field_in(&spec.id, &doc);
}

/// Focus the first field (input/select/textarea) of the open dialog.
fn focus_first_field() {
    let Some(spec) = spec_now() else { return };
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    focus_first_field_in(spec.id, &doc);
}

fn focus_first_field_in(id: &str, doc: &web_sys::Document) {
    let Some(container) = doc.get_element_by_id(&format!("dialog-{id}")) else { return };
    if let Ok(Some(el)) =
        container.query_selector("input:not([type=hidden]):not([disabled]), select, textarea")
    {
        if let Ok(input) = el.dyn_into::<HtmlElement>() {
            let _ = input.focus();
        }
    }
}

// ── window listeners (alive only while a dialog is open) ────────────────────────────────────

fn attach_listeners() {
    if KEY.with(|k| k.replace(None)).is_some() {
        return; // already attached (a dialog opened over a dialog)
    }
    let key = WasmClosure::<dyn FnMut(&KeyboardEvent)>::new(move |e: &KeyboardEvent| {
        let Some(ui) = HOST_UI.with(Cell::get) else { return };
        on_key(&ui, e);
    });
    let focus = WasmClosure::<dyn FnMut(&web_sys::FocusEvent)>::new(|e: &web_sys::FocusEvent| {
        // record focus INSIDE the open dialog only (the editor's textarea steals focus on a
        // refresh — that move must not overwrite the remembered in-dialog element)
        let Some(spec) = spec_now() else { return };
        let Some(el) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
        let inside = el
            .closest(&format!("#dialog-{}", spec.id))
            .ok()
            .flatten()
            .is_some();
        if inside {
            let id = el.get_attribute("id");
            LAST_FOCUS.with(|l| *l.borrow_mut() = id);
        }
    });
    if let Some(w) = web_sys::window() {
        let _ = w.add_event_listener_with_callback(
            "keydown",
            key.as_ref().unchecked_ref::<js_sys::Function>(),
        );
        let _ = w.add_event_listener_with_callback(
            "focusin",
            focus.as_ref().unchecked_ref::<js_sys::Function>(),
        );
    }
    KEY.with(|k| *k.borrow_mut() = Some(key));
    FOCUSIN.with(|f| *f.borrow_mut() = Some(focus));
}

fn detach_listeners() {
    let key = KEY.with(|k| k.replace(None));
    let focus = FOCUSIN.with(|k| k.replace(None));
    if let Some(w) = web_sys::window() {
        if let Some(key) = key {
            let _ = w.remove_event_listener_with_callback(
                "keydown",
                key.as_ref().unchecked_ref::<js_sys::Function>(),
            );
        }
        if let Some(focus) = focus {
            let _ = w.remove_event_listener_with_callback(
                "focusin",
                focus.as_ref().unchecked_ref::<js_sys::Function>(),
            );
        }
    }
}

/// The open dialog's keys: Escape = Cancel, Enter = OK (not on select/textarea — those need
/// their own), Tab cycles inside, Ctrl+Z / Ctrl+Y are the engine's undo/redo.
fn on_key(ui: &Ui, e: &KeyboardEvent) {
    let Some((spec, _)) = OPEN.with(|o| o.borrow().clone()) else { return };
    match e.key().as_str() {
        "Escape" => {
            e.prevent_default();
            e.stop_propagation();
            close();
        }
        "Enter" => {
            let tag = e
                .target()
                .and_then(|t| t.dyn_into::<HtmlElement>().ok())
                .map(|el| el.tag_name())
                .unwrap_or_default();
            if tag == "SELECT" || tag == "TEXTAREA" {
                return; // those keys belong to the control
            }
            e.prevent_default();
            e.stop_propagation();
            let f = ON_OK.with(|m| m.borrow().get(spec.id).copied());
            if let Some(f) = f {
                f(ui);
            } else {
                close(); // no OK hook registered: OK applies nothing, so it cancels
            }
        }
        "Tab" => {
            e.prevent_default();
            e.stop_propagation();
            cycle_focus(spec.id, e.shift_key());
        }
        k if (e.ctrl_key() || e.meta_key()) && (k == "z" || k == "Z") => {
            e.prevent_default();
            e.stop_propagation();
            undo_redo(ui, "z");
        }
        k if (e.ctrl_key() || e.meta_key()) && (k == "y" || k == "Y") => {
            e.prevent_default();
            e.stop_propagation();
            undo_redo(ui, "y");
        }
        _ => {}
    }
}

/// Ctrl+Z / Ctrl+Y while the dialog is open: the document undo/redo (a replace must be
/// undoable without closing). Full refresh, then the keyboard goes back to the dialog.
fn undo_redo(ui: &Ui, key: &str) {
    let d = ui.doc();
    if let Ok(layout) = d.key(key, true, false) {
        ui.refresh(&layout);
        refocus();
    }
}

/// Tab / Shift+Tab cycle INSIDE the open dialog (a modal keeps the keyboard). The focusable
/// set is collected by walking the window (no query_selector_all: web-sys ships it behind
/// the NodeList feature this crate does not enable).
fn cycle_focus(id: &str, backwards: bool) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Some(container) = doc.get_element_by_id(&format!("dialog-{id}")) else { return };
    let nodes = {
        let mut out: Vec<web_sys::Element> = Vec::new();
        walk_elements(&container, &mut out);
        out
    };
    let focusable: Vec<HtmlElement> = nodes
        .into_iter()
        .filter_map(|n| n.dyn_into::<HtmlElement>().ok())
        .filter(|el| {
            let tag = el.tag_name();
            if tag == "INPUT" {
                if let Some(i) = el.dyn_ref::<web_sys::HtmlInputElement>() {
                    if i.disabled() || i.type_() == "hidden" {
                        return false;
                    }
                }
            }
            if tag == "BUTTON" {
                if let Some(b) = el.dyn_ref::<web_sys::HtmlButtonElement>() {
                    if b.disabled() {
                        return false;
                    }
                }
            }
            if tag == "SELECT" {
                if let Some(s) = el.dyn_ref::<web_sys::HtmlSelectElement>() {
                    if s.disabled() {
                        return false;
                    }
                }
            }
            // hidden (display:none) controls — the dropped replace row — keep no Tab stop
            let r = el.get_bounding_client_rect();
            r.width() > 0.0 && r.height() > 0.0
        })
        .collect();
    if focusable.is_empty() {
        return;
    }
    let cur_node: Option<web_sys::Node> = doc
        .active_element()
        .and_then(|c| c.dyn_into::<web_sys::Node>().ok());
    let idx = cur_node
        .as_ref()
        .and_then(|cn| {
            focusable
                .iter()
                .position(|el| el.dyn_ref::<web_sys::Node>().is_some_and(|n| n.is_same_node(Some(cn))))
        })
        .unwrap_or(0);
    let next = if backwards {
        if idx == 0 {
            focusable.len() - 1
        } else {
            idx - 1
        }
    } else {
        (idx + 1) % focusable.len()
    };
    let _ = focusable[next].focus();
}

/// Depth-first collect of every descendant ELEMENT (buttons, inputs, selects, textareas and
/// explicit tabindex holders qualify as focus stops; see [`cycle_focus`]). Element-tree walk
/// (first_element_child / next_element_sibling) — Node::child_nodes ships behind the
/// NodeList feature this crate does not enable.
fn walk_elements(el: &web_sys::Element, out: &mut Vec<web_sys::Element>) {
    let mut cur = el.first_element_child();
    while let Some(c) = cur {
        let tag = c.tag_name();
        let qualifies = matches!(tag.as_str(), "BUTTON" | "INPUT" | "SELECT" | "TEXTAREA")
            || c.get_attribute("tabindex")
                .map(|t| t != "-1")
                .unwrap_or(false);
        if qualifies {
            out.push(c.clone());
        }
        walk_elements(&c, out);
        cur = c.next_element_sibling();
    }
}

// ── the host ────────────────────────────────────────────────────────────────────────────────

/// The ONE modal host. Mounted once in `ops::Panels`; renders nothing while closed.
#[component]
pub fn DialogHost(ui: Ui) -> impl IntoView {
    let render = RwSignal::new(0u32);
    RENDER.with(|c| c.set(Some(render)));
    HOST_UI.with(|c| c.set(Some(ui)));

    view! {
        <Show when=move || {
            render.track();
            OPEN.with(|o| o.borrow().is_some())
        } fallback=|| ()>
            {move || {
                render.track();
                let Some((spec, active)) = OPEN.with(|o| o.borrow().clone()) else { return None };
                let id = format!("dialog-{}", spec.id);
                let has_tabs = spec.tabs.len() > 1;
                // The dialog module's form, rebuilt on every render (tab switches, refreshes).
                let body: Option<AnyView> =
                    BODIES.with(|b| b.borrow().get(spec.id).map(|f| f(ui)));
                Some(view! {
                    <div id="dialog-overlay">
                        <div id=id.clone() role="dialog" aria-modal="true" aria-labelledby="dialog-title">
                            <div class="dlg-titlebar">
                                <span id="dialog-title" aria-label={spec.title}>{spec.title}</span>
                                <button class="dlg-close" title="Close" aria-label="Close"
                                    on:click=move |_| close()>"✕"</button>
                            </div>
                            <Show when=move || has_tabs fallback=|| ()>
                                <div class="dlg-tabs" role="tablist">
                                    {spec.tabs.iter().enumerate().map(|(i, t)| {
                                        let tab_id = format!("dialog-{}-tab-{}", spec.id, i);
                                        let selected = i == active;
                                        view! {
                                            <button id=tab_id role="tab" aria-selected=selected
                                                class="dlg-tab" class:selected
                                                on:click=move |_| set_active_tab(spec.id, i)>
                                                {t.to_string()}
                                            </button>
                                        }
                                    }).collect_view()}
                                </div>
                            </Show>
                            <div class="dlg-body">{body}</div>
                            <div class="dlg-footer">
                                {FOOTERS.with(|m| {
                                    m.borrow().get(spec.id).map(|f| f(ui))
                                })}
                                <button id="dialog-cancel" on:click=move |_| close()>"Cancel"</button>
                                <button id="dialog-ok" on:click=move |_| {
                                    let f = ON_OK.with(|m| m.borrow().get(spec.id).copied());
                                    if let Some(ui_now) = HOST_UI.with(Cell::get) {
                                        if let Some(f) = f {
                                            f(&ui_now);
                                        } else {
                                            close();
                                        }
                                    }
                                }>"OK"</button>
                            </div>
                        </div>
                    </div>
                })
            }}
        </Show>
    }
}

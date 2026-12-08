//! OO's LEFT chrome (measured on DocumentServer 9.4, de-DE, 1600x1000 — see the session memory
//! "OO 9.4 chrome spec"): below the ribbon sits a 40px icon rail — Suchen, Kommentare, Chat,
//! Überschriften (Navigation), Über das Produkt — and the panel a rail button opens docks
//! BESIDE the rail (x40, 260px, white). The comments list lives in that LEFT panel in OO and
//! is CLOSED by default; there is no persistent right sidebar.
//!
//! This module is that rail + panel: the buttons toggle the panel, the panel carries the live
//! comment threads read from the engine's model, the two comment commands the OO panel and the
//! context menu share (Add comment / Comments), and the document stats (pages rendered, lines).
//! The panel re-reads the engine once a second — reading only, never writing: a command landing
//! through the context menu or the ribbon shows up here on the next tick without this module
//! dispatching anything of its own. The comment commands it does carry route through
//! [`context_menu::dispatch`], the ribbon's normal bus, so an engine that cannot answer still
//! answers honestly in `#status`.
//!
//! The rulers (horizontal 26px under the ribbon, vertical 19px in the rail column) are here too:
//! they are the same "document chrome below the ribbon" slot, and they must follow the zoom the
//! same way the page does.

use crate::ribbon::context_menu::dispatch;
use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::{comments, Ui};
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// How often the sidebar re-reads the engine (ms).
const TICK_MS: i32 = 1000;

/// One comment thread as the sidebar lists it — the engine model's words, not the panel's.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentRow {
    pub author: String,
    pub text: String,
    pub resolved: bool,
}

/// The document's threads, shaped for the sidebar.
pub fn comment_rows(doc: &Doc) -> Vec<CommentRow> {
    comments::threads(doc)
        .into_iter()
        .map(|t| CommentRow {
            author: t.author,
            text: t.text,
            resolved: t.resolved,
        })
        .collect()
}

/// Pages currently rendered in the document area (the editor's `.page` hosts).
fn page_count() -> usize {
    window()
        .document()
        .map(|d| d.get_elements_by_class_name("page").length() as usize)
        .unwrap_or(0)
}

/// The panel's open state, shared with the rail's active highlight and the host page
/// (`window.woToggleSidebar`, so the host / a gate can open it). One global — a single
/// document editor has one left panel.
thread_local! {
    static PANEL_OPEN: std::cell::RefCell<Option<RwSignal<bool>>> = const { std::cell::RefCell::new(None) };
}

/// `true` while the left panel is open.
pub fn panel_open() -> bool {
    PANEL_OPEN.with(|p| p.borrow().as_ref().and_then(|s| s.try_get()).unwrap_or(false))
}

/// Flip the left panel; returns the new state.
pub fn toggle_panel() -> bool {
    PANEL_OPEN.with(|p| {
        let mut slot = p.borrow_mut();
        let sig = slot.get_or_insert_with(|| RwSignal::new(false));
        let next = !sig.get();
        sig.set(next);
        next
    })
}

/// Run `f` on the next animation frame (one-shot; nothing ever cancels it).
fn request_animation_frame(f: impl Fn() + 'static) {
    // The browser passes a timestamp: take it and ignore it. `forget` keeps the closure alive
    // for the one call (a `once` closure cannot be handed to web-sys as a `&Function`).
    let cb = Closure::wrap(Box::new(move |_ts: f64| f()) as Box<dyn Fn(f64)>);
    let _ = window().request_animation_frame(cb.as_ref().unchecked_ref());
    cb.forget();
}

/// Draw both rulers for the current zoom. OO's rulers are in the document's units and stretch
/// with the zoom; a tick every 1 cm (minor) and every 5 cm (major, taller) is the same visual
/// rhythm at the same `--wo-zoom` the page uses. `1cm` = 96/2.54 CSS px.
pub fn draw_rulers(zoom: f64) {
    let Some(doc) = window().document() else { return };
    let _ = &zoom;
    let cm = 96.0 / 2.54 * zoom;
    for (id, horizontal) in [("wo-ruler-h", true), ("wo-ruler-v", false)] {
        let Some(canvas) = doc
            .get_element_by_id(id)
            .and_then(|e| e.first_element_child())
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            continue;
        };
        let rect = canvas.get_bounding_client_rect();
        let (w, h) = (rect.width() as u32, rect.height() as u32);
        if w == 0 || h == 0 {
            continue;
        }
        if canvas.width() != w * 2 || canvas.height() != h * 2 {
            canvas.set_width(w * 2); // 2x: crisp ticks on HiDPI
            canvas.set_height(h * 2);
        }
        let ctx: web_sys::CanvasRenderingContext2d = match canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into().ok())
        {
            Some(c) => c,
            None => continue,
        };
        ctx.set_transform(2.0, 0.0, 0.0, 2.0, 0.0, 0.0).ok();
        ctx.clear_rect(0.0, 0.0, w as f64, h as f64);
        let _ = ctx.set_stroke_style(&"#8c8c8c".into());
        ctx.set_line_width(1.0);
        ctx.begin_path();
        let len = if horizontal { w } else { h } as f64;
        let (major_len, minor_len) = if horizontal { (9.0, 5.0) } else { (9.0, 5.0) };
        let mut i = 0;
        loop {
            let pos = i as f64 * cm;
            if pos > len { break; }
            let tick = if i % 5 == 0 { major_len } else { minor_len };
            if horizontal {
                ctx.move_to(pos + 0.5, (h as f64 - 1.0) - tick);
                ctx.line_to(pos + 0.5, h as f64 - 1.0);
            } else {
                ctx.move_to((w as f64 - 1.0) - tick, pos + 0.5);
                ctx.line_to(w as f64 - 1.0, pos + 0.5);
            }
            i += 1;
        }
        ctx.stroke();
    }
}

/// The rail's icon set, inline (no icon font dependency): OO's own glyphs are outline style.
#[component]
fn RailIcon(kind: &'static str) -> impl IntoView {
    let paths = match kind {
        "search" => r#"<circle cx="7.5" cy="7.5" r="5"/><path d="M11.2 11.2 15.5 15.5"/>"#,
        "comments" => r#"<path d="M3 4.5h12v8H8l-3.5 3v-3H3z"/>"#,
        "chat" => r#"<path d="M3 4.5h12v7.5H8l-3.5 3v-3H3z"/><path d="M6 8h6"/>"#,
        "navigation" => r#"<path d="M4 5h10M4 9h10M4 13h6"/>"#,
        "paragraph" => r#"<path d="M3 5h10M3 9h7M3 13h10"/><path d="M14.5 5.5v8M13 14.5h3"/>"#,
        "table" => r#"<rect x="3" y="4" width="12" height="10"/><path d="M3 9h12M9 4v10"/>"#,
        "image" => r#"<rect x="3" y="4" width="12" height="10"/><circle cx="6.5" cy="7" r="1.2"/><path d="M3 12.5 7 9l3 2.5 5-4"/>"#,
        "shape" => r#"<rect x="3" y="6" width="8" height="8"/><circle cx="12.5" cy="6.5" r="3"/>"#,
        "wordart" => r#"<path d="M3 14 6.5 4h1L11 14M4.3 10.5h5.4"/><path d="M12.5 6.5h2.5v7.5"/>"#,
        "mailmerge" => r#"<path d="M3 5h12v8H3z"/><path d="M3 6l6 4.5L15 6"/>"#,
        _ => r#"<circle cx="9" cy="9" r="6.5"/><path d="M9 8v4M9 5.6v.6"/>"#,
    };
    let html = format!("<svg viewBox=\"0 0 18 18\" aria-hidden=\"true\">{paths}</svg>");
    view! { <span inner_html=html></span> }
}

#[component]
pub fn SidebarPanel(ui: Ui) -> impl IntoView {
    // A signal can only be created inside the reactive tree (this component body). Keep the
    // first one ever made so a re-mount does not orphan the rail's highlight.
    let open = PANEL_OPEN.with(|p| *p.borrow_mut().get_or_insert_with(|| RwSignal::new(false)));
    let rows = RwSignal::new(Vec::<CommentRow>::new());
    let pages = RwSignal::new(String::new());
    let lines = RwSignal::new(String::new());

    // Read the engine into the panel: threads from the model, stats from the boot layout and
    // the rendered pages. Reading only — the tick never writes the document or the status.
    let tick = {
        move || {
            rows.set(comment_rows(&ui.doc()));
            pages.set(page_count().to_string());
            lines.set(crate::BOOT_LAYOUT.with(|l| l.borrow().clone()));
        }
    };
    tick();
    let cb = Closure::wrap(Box::new(tick) as Box<dyn Fn()>);
    // Page-lifetime: the sidebar polls for as long as the page lives (the format painter's
    // listener pattern; nothing ever removes it).
    let empty_args = js_sys::Array::new();
    let _ = window().set_interval_with_callback_and_timeout_and_arguments(
        cb.as_ref().unchecked_ref(),
        TICK_MS,
        &empty_args,
    );
    cb.forget();

    // The rulers redraw on resize (the canvases change width) and once after the first frame
    // (no layout at mount). Zoom changes are pushed in by `ops::view` — it owns the zoom and
    // calls [`draw_rulers`] wherever it writes it (this panel mounts BEFORE the view panel
    // creates its signal, so a subscription here would miss it).
    let on_resize = Closure::<dyn Fn()>::new(|| redraw_soon());
    let _ = window().add_event_listener_with_callback("resize", on_resize.as_ref().unchecked_ref());
    on_resize.forget();
    redraw_soon();

    let add = move |_| {
        dispatch(
            &Cmd { id: "ctx-sidebar-add", command: "addComment", value: None },
            &ui,
        );
    };
    let toggle = move |_| {
        dispatch(
            &Cmd { id: "ctx-sidebar-comments", command: "toggleComment", value: None },
            &ui,
        );
    };
    let toggle_panel = move |_: leptos::ev::MouseEvent| {
        toggle_panel();
    };
    // OO's left rail (de-DE, measured): Suchen, Kommentare (Ctrl+Shift+H), Chat (Alt+Q),
    // Überschriften, Über das Produkt. Each is the ribbon's own command on the same bus.
    let fire = |command: &'static str| {
        let ui = ui.clone();
        move |_: leptos::ev::MouseEvent| {
            dispatch(&Cmd { id: "rail", command, value: None }, &ui);
        }
    };

    view! {
        <nav id="wo-left-rail" aria-label="Werkzeuge">
            <button id="rail-search" title="Suchen" aria-label="Suchen" on:click=fire("find")><RailIcon kind="search"/></button>
            <button id="rail-comments" title="Kommentare (Ctrl+Shift+H)" aria-label="Kommentare" class=("active", move || open.get()) on:click=toggle_panel><RailIcon kind="comments"/></button>
            <button id="rail-chat" title="Chat (Alt+Q)" aria-label="Chat" on:click=fire("chat")><RailIcon kind="chat"/></button>
            <button id="rail-navigation" title="Überschriften" aria-label="Überschriften" on:click=fire("toggleNavigation")><RailIcon kind="navigation"/></button>
            <button id="rail-about" title="Über das Produkt" aria-label="Über das Produkt" on:click=fire("aboutProduct")><RailIcon kind="about"/></button>
        </nav>
        // OO's right rail (de-DE, measured): the object-settings buttons. Only the paragraph
        // settings are live without a selection; the rest are disabled until a table, picture,
        // shape, WordArt or mail-merge field is selected — exactly OO's state on a blank doc.
        <nav id="wo-right-rail" aria-label="Einstellungen">
            <button id="rail-paragraph" title="Absatzeinstellungen" aria-label="Absatzeinstellungen" on:click=fire("paragraphSettings")><RailIcon kind="paragraph"/></button>
            <button id="rail-table" title="Tabellen-Einstellungen" aria-label="Tabellen-Einstellungen" disabled><RailIcon kind="table"/></button>
            <button id="rail-image" title="Bild-Einstellungen" aria-label="Bild-Einstellungen" disabled><RailIcon kind="image"/></button>
            <button id="rail-shape" title="Formeinstellungen" aria-label="Formeinstellungen" disabled><RailIcon kind="shape"/></button>
            <button id="rail-wordart" title="TextArt-Einstellungen" aria-label="TextArt-Einstellungen" disabled><RailIcon kind="wordart"/></button>
            <button id="rail-mailmerge" title="Seriendruckeinstellungen" aria-label="Seriendruckeinstellungen" disabled><RailIcon kind="mailmerge"/></button>
        </nav>
        <div id="wo-ruler-h" aria-hidden="true"><canvas></canvas></div>
        <div id="wo-ruler-v" aria-hidden="true"><canvas></canvas></div>
        <aside id="ctx-sidebar" class="wo-sidebar" class=("hidden", move || !open.get()) aria-label="Sidebar" aria-hidden=move || (!open.get()).to_string()>
            <h2>"Comments"</h2>
            <div class="ctx-sidebar-actions">
                <button id="ctx-sidebar-add" class="ctx-sidebar-btn" on:click=add>"Add comment"</button>
                <button id="ctx-sidebar-comments" class="ctx-sidebar-btn" on:click=toggle>"Comments"</button>
            </div>
            <p class="ctx-empty" hidden=move || !rows.get().is_empty()>
                "No comments yet — right-click the page and pick Add comment."
            </p>
            <ul class="ctx-thread-list" hidden=move || rows.get().is_empty()>
                {move || {
                    rows
                        .get()
                        .iter()
                        .map(|r| {
                            view! {
                                <li class="ctx-thread" class=("resolved", r.resolved)>
                                    <span class="ctx-author">{r.author.clone()}</span>
                                    <span class="ctx-text">{r.text.clone()}</span>
                                </li>
                            }
                        })
                        .collect_view()
                }}
            </ul>
            <h2>"Document"</h2>
            <dl class="ctx-stats">
                <dt>"Pages"</dt>
                <dd>{move || pages.get()}</dd>
                <dt>"Lines"</dt>
                <dd>{move || lines.get()}</dd>
            </dl>
        </aside>
    }
}

/// A tick counter every DOM zoom write bumps (`ops::view::write_dom_zoom`). The rulers redraw
/// off it and the status bar's % reads it — a plain signal, so neither depends on the view
/// panel's mount order. Created on first use from inside the reactive tree.
thread_local! {
    static ZOOM_REVISION: std::cell::RefCell<Option<RwSignal<u32>>> = const { std::cell::RefCell::new(None) };
}

/// The zoom-changed signal (create it on first use — call this from a component body).
pub fn zoom_revision() -> RwSignal<u32> {
    ZOOM_REVISION.with(|r| *r.borrow_mut().get_or_insert_with(|| RwSignal::new(0)))
}

/// `ops::view` calls this after every zoom write: bump the signal (if anyone holds it) and
/// redraw the rulers on the next frame.
pub fn zoom_changed() {
    ZOOM_REVISION.with(|r| {
        if let Some(s) = r.borrow().as_ref() {
            s.try_update(|n| *n += 1);
        }
    });
    request_animation_frame(|| draw_rulers(crate::ribbon::ops::view::dom_zoom()));
}

/// Redraw the rulers for the zoom the DOM currently carries, on the next frame.
pub fn redraw_soon() {
    request_animation_frame(|| draw_rulers(crate::ribbon::ops::view::dom_zoom()));
}

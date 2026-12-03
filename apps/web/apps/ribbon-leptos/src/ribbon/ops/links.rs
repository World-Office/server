//! Links (`ribbon::ops`): `link` (Insert > Link, Ctrl+K) and `insertBookmark` (Insert > Bookmark).
//!
//! Both are engine structure ops that take a value (`Doc::structure_value`): `insert-hyperlink`
//! takes the address and links the selected text, `insert-bookmark` takes a name and spans the
//! selection (a bare caret makes a point bookmark). The bare ribbon buttons open this panel;
//! Enter (or Apply) runs the op and the panel closes.
//!
//! # Phase 0 Ledger Awareness
//! 
//! This module is the ribbon-side host for one of the 8 Phase 0 L0 ledger items:
//! - **Item**: `references.dlg-bookmarks` (Dialog rclass)
//! - **Description**: Bookmarks dialog through Insert > Bookmark button
//! - **Host crate**: `ribbon-leptos`
//! - **Host file**: `src/ribbon/ops/links.rs`
//! - **Ribbon op file**: `src/ribbon/ops/links.rs` (self)
//! - **Acceptance criteria**: Bookmarks dialog answers `(not an engine op yet)`; 
//!   REFERENCES tab Link > Bookmarks must open DIALOG_IDS["Bookmarks"] with add/goto/delete.
//! 
//! Note: Current implementation: bookmark insertion works (call-side), but dialog background
//! iterative start landing: insetBookmark op lands first, then dialog uplift turns it into
//! the DIALOG_IDS["Bookmarks"] with list/CRUD.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["link", "insertBookmark"];

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>, RwSignal<String>)>>;

thread_local! {
    /// `(open, mode, value)` of the one panel — `mode` is `"link"` or `"bookmark"`.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The `#status` text of a value — `Ok` means the engine did it.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    match command {
        "link" => {
            // The selection is consumed by the ranged op — read it first.
            let selected = ui.doc().selected_text();
            let layout = ui.doc().structure_value("insert-hyperlink", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "link ok (linked \"{selected}\" → {})",
                value.trim()
            ))
        }
        "insertBookmark" => {
            let layout = ui.doc().structure_value("insert-bookmark", value)?;
            ui.refresh(&layout);
            Ok(format!("insertBookmark ok (bookmark \"{}\")", value.trim()))
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => Err(format!("internal: `{other}` is owned but not dispatched")),
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon button opens the panel; a valued dispatch runs the op.
        ("link", None) => open_panel("link", "link ok (type the link address)"),
        ("insertBookmark", None) => {
            open_panel("bookmark", "insertBookmark ok (type a bookmark name)")
        }
        (command, Some(value)) => {
            let out = apply(ui, command, value);
            if out.is_ok() {
                close_panel();
                crate::editor::focus_input();
            }
            out
        }
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// Show the panel in `mode`; `text` is the status to show when that worked.
fn open_panel(mode: &'static str, text: &'static str) -> Result<String, String> {
    let shown = STATE.with(|s| {
        if let Some((open, m, _)) = *s.borrow() {
            m.set(mode);
            open.set(true);
            true
        } else {
            false
        }
    });
    if shown {
        Ok(text.into())
    } else {
        Err("the links panel is not mounted".into())
    }
}

fn close_panel() {
    STATE.with(|s| {
        if let Some((open, _, _)) = *s.borrow() {
            open.set(false);
        }
    });
}

/// The panel is mounted (the ribbon rendered it) — host tests run without one.
#[cfg(test)]
fn panel_mounted() -> bool {
    STATE.with(|s| s.borrow().is_some())
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    const CSS: &str = include_str!("../../../styles/ops-links.css");
    let open = RwSignal::new(false);
    let mode = RwSignal::new("link");
    let value = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, mode, value)));

    let status = ui.status;
    let submit = move || {
        let command: &'static str = if mode.get() == "link" {
            "link"
        } else {
            "insertBookmark"
        };
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value: Some(value.get()),
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
    };
    let on_input = move |e: web_sys::Event| value.set(event_target_value(&e));
    // Enter in the input submits; Escape closes from wherever the focus is (the ribbon button
    // that opened the panel keeps it).
    let on_keydown = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            submit();
        }
    };
    let on_escape = move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    // A panel that asks for text takes the keyboard once it is on screen.
    let open_changed = move || {
        if open.get() {
            let focus = wasm_bindgen::closure::Closure::once_into_js(move || {
                let _ = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("link-value"))
                    .map(|e| e.dyn_into::<web_sys::HtmlElement>().map(|t| t.focus()));
            });
            let _ = web_sys::window()
                .map(|w| w.request_animation_frame(focus.unchecked_ref::<js_sys::Function>()));
        }
    };
    Effect::new(open_changed);
    // A click anywhere else closes the panel (the ribbon's own dispatch runs after the click
    // event, so opening it still sticks).
    let on_click_outside = move |e: web_sys::Event| {
        let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        // Not inside: `closest` answers Ok(None) for that (only a JS error is Err). A ribbon
        // button's own click dispatches synchronously and may OPEN this panel after the bubble
        // reaches the window — a button (or tab) is never "outside".
        if target
            .closest("#ops-links, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-links" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="lk-title">{move || if mode.get() == "link" { "Insert link" } else { "Insert bookmark" }}</p>
            <div class="lk-row">
                <input id="link-value" class="lk-input"
                    placeholder=move || (if mode.get() == "link" { "Address (https://…)" } else { "Bookmark name" }).to_string()
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="lk-btn" id="link-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            <p class="lk-note">{move || if mode.get() == "link" { "Links the selected text." } else { "Spans the selection; a bare caret makes a point bookmark." }}</p>
        </div>
    }
}

/// `window.addEventListener` without a Leptos node — the panel lives outside the reactive tree
/// it listens for. Returns `Err` off-wasm (host tests), where nothing is listened.
fn window_event_listener<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(web_sys::Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure =
        wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(web_sys::Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{:?}", e))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bare buttons open the panel (or say it is not mounted), a bad value is refused by the
    /// engine and passed through as the honest reason, and nothing else is our business.
    #[test]
    fn dispatch_without_a_panel() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui()).is_none());
        assert_eq!(
            exec(&cmd("link", None), &ui()),
            Some(Err("the links panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("insertBookmark", None), &ui()),
            Some(Err("the links panel is not mounted".into()))
        );
        // No selection → nothing to link; a bad name never reaches the document.
        assert_eq!(
            exec(&cmd("link", Some("https://example.com")), &ui()),
            Some(Err("select the text to link first".into()))
        );
        assert_eq!(
            exec(&cmd("insertBookmark", Some("2bad")), &ui()),
            Some(Err(
                "a bookmark name starts with a letter, has no spaces and at most 40 chars".into()
            ))
        );
        assert!(!panel_mounted());
    }

    /// The binding the panel submits through: the selection becomes a blue link and the bookmark
    /// lands in the engine's catalogue. (The panel's own path — refresh, focus — needs the DOM:
    /// the browser gate covers it.)
    #[test]
    fn the_binding_links_and_bookmarks() {
        let ui = ui();
        ui.doc().insert_text("abc def").expect("type");
        ui.doc().key("Home", false, true).expect("select");
        assert_eq!(ui.doc().selected_text(), "abc def");
        let layout = ui
            .doc()
            .structure_value("insert-hyperlink", "https://example.com")
            .expect("link");
        let layout: serde_json::Value = serde_json::from_str(&layout).unwrap();
        assert_eq!(
            layout[0]["paragraphs"][0]["lines"][0]["chars"][0]["color"],
            "#0563C1"
        );
        ui.doc()
            .structure_value("insert-bookmark", "bm1")
            .expect("bookmark");
        assert_eq!(
            wo_renderer_wasm::get_bookmarks(ui.doc().handle()).unwrap(),
            r#"[{"id":"1","name":"bm1"}]"#
        );
    }

    fn ui() -> Ui {
        // The owning `Doc` releases its engine document on drop — it must outlive the `Ui`.
        let d = Box::leak(Box::new(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open"),
        ));
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }
}

//! Navigation (`ribbon::ops`): `toggleNavigation` — the View > Navigation pane (id
//! `navigation`, label "Headings").
//!
//! The pane is a 220 px column LEFT of the pages: showing it adds `with-nav` to the pages
//! container's parent (`.app`), which `styles/ops-navigation.css` re-flows into
//! `[220 px pane | 16 px gap | pages]` (the pages keep their own `align-items: safe center`).
//! The entries come from the ENGINE, not from a host-side model: `Doc::relayout()` returns the
//! layout JSON of the edited document, and every paragraph now carries `outlineLevel` (the
//! model paragraph's `outline_level`, set by the Heading styles/buttons) and `text` (its first
//! 80 characters). Each `<li data-level="n">` is one paragraph with a level; clicking it moves
//! the caret into that paragraph (`Doc::click` on the page + first-line geometry) — the same
//! nearest-glyph hit-test a page click uses, so the click point is placed just past the
//! heading's first-line text, which the engine's end-of-line rule snaps to THAT line (a fixed
//! `marginPx + 4` would land beside the short heading and could resolve to a neighbouring
//! line's tail).
//!
//! The list rebuilds on every toggle and on a 500 ms interval while the pane is shown — the
//! document can change under an open pane (typing in the editor). Hidden: the interval is
//! stopped and the list cleared. There is no layout-changed event to subscribe to, hence the
//! poll (see the `ponytail:` note in [`start_interval`]).

use std::cell::{Cell, RefCell};

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use serde::Deserialize;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["toggleNavigation"];

/// The app class that re-flows the pages container's parent (styles/ops-navigation.css).
const WITH_NAV: &str = "with-nav";
/// The module's pane root (`#ops-navigation`) and its list (`#ops-navigation-list`).
const PANE_ID: &str = "ops-navigation";
const LIST_ID: &str = "ops-navigation-list";
/// The pane rebuild interval while shown, in ms.
const REBUILD_MS: i32 = 500;

/// Honest `Err` text (lib.rs prefixes `"<command> failed — "`: it must not start with the
/// command name itself).
const ERR_NO_PANEL: &str = "the navigation pane is not mounted";
const ERR_NO_PAGES: &str = "the document area is not mounted";
const ERR_NO_LIST: &str = "the navigation list is not mounted";

thread_local! {
    /// Pane visibility, created by [`Panel`] at mount (`RwSignal` is `Copy`, so a plain
    /// `Cell<Option<_>>` needs no `RefCell`). Read and written by `exec` through [`open_signal`].
    static OPEN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// Click targets of the current `<li>`s (`data-i` → entry). Cleared and rebuilt with the list.
    static ENTRIES: RefCell<Vec<NavEntry>> = const { RefCell::new(Vec::new()) };
    /// The live rebuild interval's handle while shown; `None` when the pane is hidden.
    static INTERVAL: Cell<Option<i32>> = const { Cell::new(None) };
    /// The interval's callback. Kept so hiding can drop it (after clearing the interval —
    /// a live interval calling into a dropped closure would be a use-after-free).
    static CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

/// Where a click on a pane entry lands: engine page + canvas px (see [`pane_entries`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct NavEntry {
    page: u32,
    x: f32,
    y: f32,
}

/// One pane entry: a heading paragraph with its level, its text and its click target.
#[derive(Clone, Debug, PartialEq)]
struct PaneEntry {
    level: u32,
    text: String,
    click: NavEntry,
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "toggleNavigation" => toggle(ui, cmd.value.as_deref()),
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

/// The pane's visibility signal, or `Err` when the panel is not mounted.
fn open_signal() -> Result<RwSignal<bool>, String> {
    OPEN.with(Cell::get).ok_or_else(|| ERR_NO_PANEL.to_string())
}

/// The pages container's parent (`.app`) — the element `with-nav` re-flows.
fn pages_parent() -> Result<web_sys::Element, String> {
    let doc = window_document()?;
    doc.query_selector(".pages")
        .map_err(|e| format!("the pages container cannot be found: {e:?}"))?
        .ok_or_else(|| ERR_NO_PAGES.to_string())?
        .parent_element()
        .ok_or_else(|| ERR_NO_PAGES.to_string())
}

fn window_document() -> Result<web_sys::Document, String> {
    web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| "the browser document is not available".to_string())
}

/// toggleNavigation: show or hide the pane (the checkbox sends the new state as `cmd.value`;
/// a value-less dispatch flips the current state).
fn toggle(ui: &Ui, value: Option<&str>) -> Result<String, String> {
    let open = open_signal()?;
    // Untracked read on purpose: `exec` runs inside lib.rs's dispatch effect.
    let show = value.map_or_else(|| !open.try_get().unwrap_or(false), |v| v == "true");

    if show {
        // Build FIRST: a failure (no document handle, unparseable layout) must leave the pane
        // closed and the layout untouched, with the honest `failed —` status.
        let count = rebuild(ui)?;
        open.set(true);
        pages_parent()?
            .class_list()
            .add_1(WITH_NAV)
            .map_err(|e| format!("the browser refused the with-nav class: {e:?}"))?;
        start_interval(ui);
        // The ribbon checkbox stole the focus when it was clicked (and a heading click below
        // needs the editor focused again to receive typing).
        crate::editor::focus_input();
        Ok(shown_status(count))
    } else {
        open.set(false);
        stop_interval();
        if let Ok(parent) = pages_parent() {
            let _ = parent.class_list().remove_1(WITH_NAV);
        }
        clear_pane();
        Ok("toggleNavigation ok (hidden)".into())
    }
}

/// The exact status text for a shown pane with `count` headings.
fn shown_status(count: usize) -> String {
    if count == 0 {
        "toggleNavigation ok (shown — no headings: apply a Heading style first)".into()
    } else {
        format!("toggleNavigation ok (shown — {count} headings)")
    }
}

// ── the pane's content ────────────────────────────────────────────────────────────────────────

/// Rebuild the `<li>`s from the live layout. Returns the heading count.
fn rebuild(ui: &Ui) -> Result<usize, String> {
    let json = ui.doc().relayout()?;
    let entries = pane_entries(&json)?;
    let list = window_document()?
        .get_element_by_id(LIST_ID)
        .ok_or_else(|| ERR_NO_LIST.to_string())?;
    list.set_inner_html("");
    ENTRIES.with(|c| {
        *c.borrow_mut() = entries.iter().map(|e| e.click).collect();
    });
    let doc = window_document()?;
    for (i, entry) in entries.iter().enumerate() {
        let li = doc
            .create_element("li")
            .map_err(|e| format!("the browser refused a list item: {e:?}"))?;
        li.set_attribute("data-level", &entry.level.to_string())
            .map_err(|e| format!("the browser refused data-level: {e:?}"))?;
        li.set_attribute("data-i", &i.to_string())
            .map_err(|e| format!("the browser refused data-i: {e:?}"))?;
        li.set_text_content(Some(&entry.text));
        list.append_child(&li)
            .map_err(|e| format!("the browser refused to append a list item: {e:?}"))?;
    }
    Ok(entries.len())
}

/// Empty the list and forget its click targets (on hide).
fn clear_pane() {
    ENTRIES.with(|c| c.borrow_mut().clear());
    if let Ok(doc) = window_document() {
        if let Some(list) = doc.get_element_by_id(LIST_ID) {
            list.set_inner_html("");
        }
    }
}

/// The layout JSON (`Doc::relayout()`) → one [`PaneEntry`] per paragraph with an
/// `outlineLevel`. Pure, so it is host-tested.
fn pane_entries(json: &str) -> Result<Vec<PaneEntry>, String> {
    let pages: Vec<NavLayoutPage> =
        serde_json::from_str(json).map_err(|e| format!("layout json: {e}"))?;
    let mut out = Vec::new();
    for (page_index, page) in pages.iter().enumerate() {
        for para in &page.paragraphs {
            let Some(level) = para.outline_level else {
                continue;
            };
            // Click point: the engine's hit-test is nearest-glyph-centre, with clicks at or
            // past a line's text extent snapped to that line's END — so x just past the FIRST
            // LINE's own text always resolves into THIS paragraph. (A fixed `marginPx + 4`
            // sits beside a short heading, where a NEIGHBOURING line's tail can win; an empty
            // heading has no line box to aim at, so there the fallback is `marginPx + 4`.)
            let (x, y) = match para.lines.first() {
                Some(line) => (line.x + line.width + 4.0, line.y + line.height / 2.0),
                None => (page.margin_px + 4.0, para.y + para.height / 2.0),
            };
            out.push(PaneEntry {
                level,
                text: para.text.clone(),
                click: NavEntry {
                    page: page_index as u32,
                    x,
                    y,
                },
            });
        }
    }
    Ok(out)
}

/// The pages this module reads from the layout JSON (only what a pane entry needs).
#[derive(Deserialize)]
struct NavLayoutPage {
    #[serde(rename = "marginPx", default)]
    margin_px: f32,
    #[serde(default)]
    paragraphs: Vec<NavPara>,
}

#[derive(Deserialize)]
struct NavPara {
    #[serde(rename = "outlineLevel", default)]
    outline_level: Option<u32>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    height: f32,
    #[serde(default)]
    lines: Vec<NavLine>,
}

#[derive(Deserialize)]
struct NavLine {
    #[serde(default)]
    x: f32,
    #[serde(default)]
    width: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    height: f32,
}

// ── the 500 ms rebuild while shown ────────────────────────────────────────────────────────────

fn start_interval(ui: &Ui) {
    stop_interval();
    let ui = *ui;
    let f = Closure::<dyn FnMut()>::new(move || {
        // ponytail: a 500 ms poll instead of a layout-changed event — the engine has none.
        // The interval is stopped and the callback dropped when the pane hides (see
        // `stop_interval`); until then the list follows typing in the editor.
        let _ = rebuild(&ui);
    });
    let id = web_sys::window().and_then(|w| {
        w.set_interval_with_callback_and_timeout_and_arguments_0(
            f.as_ref().unchecked_ref::<js_sys::Function>(),
            REBUILD_MS,
        )
        .ok()
    });
    INTERVAL.with(|c| c.set(id));
    CALLBACK.with(|c| *c.borrow_mut() = Some(f));
}

/// Stop the poll, then drop its callback (in that order — see `CALLBACK`).
fn stop_interval() {
    if let Some(id) = INTERVAL.with(Cell::take) {
        if let Some(w) = web_sys::window() {
            w.clear_interval_with_handle(id);
        }
    }
    CALLBACK.with(|c| *c.borrow_mut() = None);
}

// ── the Panel ─────────────────────────────────────────────────────────────────────────────────

/// The module's stylesheet. `index.html` is out of this module's scope; a `<style>` element
/// applies wherever it sits (same pattern as insert_text/font).
const CSS: &str = include_str!("../../../styles/ops-navigation.css");

/// A click on a pane entry: move the caret into that paragraph (engine click at the entry's
/// page + canvas point), sync the overlay (a cursor move changes no pixels), focus the editor
/// so the next keystrokes land in the document.
fn pane_click(ui: Ui, e: web_sys::MouseEvent) {
    let Some(el) = e
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return;
    };
    let Some(index) = el
        .get_attribute("data-i")
        .and_then(|v| v.parse::<usize>().ok())
    else {
        return;
    };
    let Some(entry) = ENTRIES.with(|c| c.borrow().get(index).copied()) else {
        return;
    };
    let d = ui.doc();
    if let Ok(caret) = d.click(entry.page, entry.x, entry.y) {
        if caret.found {
            ui.view
                .overlay
                .update(|o| o.caret = Some((entry.page as usize, caret.x, caret.y)));
            ui.view.sync_overlay(&ui.pressed, &d);
        }
    }
    crate::editor::focus_input();
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    OPEN.with(|c| c.set(Some(open)));
    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id=PANE_ID class:open=move || open.get()>
            <p class="ops-nav-title">"Navigation"</p>
            <ul class="ops-nav-list" id=LIST_ID on:click=move |e| pane_click(ui, e)></ul>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The status texts are a frozen contract: exact words, an `ok` only for what really
    /// happened, and the `Err`s never start with the command name.
    #[test]
    fn status_texts_are_honest() {
        assert_eq!(shown_status(2), "toggleNavigation ok (shown — 2 headings)");
        assert_eq!(
            shown_status(0),
            "toggleNavigation ok (shown — no headings: apply a Heading style first)"
        );
        assert_eq!(shown_status(1), "toggleNavigation ok (shown — 1 headings)");
        for msg in [ERR_NO_PANEL, ERR_NO_PAGES, ERR_NO_LIST] {
            assert!(
                !msg.starts_with("toggleNavigation"),
                "Err must not start with the command name: {msg:?}"
            );
            assert!(!msg.contains(" ok "), "Err must not claim success: {msg:?}");
        }
    }

    /// The pane entries come from the layout JSON the engine emits: one per paragraph with a
    /// non-null `outlineLevel`, in document order, with page / first-line click geometry.
    #[test]
    fn pane_entries_from_layout_json() {
        // Two pages: page 0 has body + H1 + H2, page 1 has an empty H3 and a body para.
        let json = r#"[
            {"width":793,"height":1123,"marginPx":96,"selection_rects":[],"paragraphs":[
                {"outlineLevel":null,"text":"Intro","y":96.0,"height":18.4,"lines":[
                    {"x":0.0,"width":24.4,"y":96.0,"height":18.4,"chars":[]}]},
                {"outlineLevel":1,"text":"Top","y":114.4,"height":18.4,"lines":[
                    {"x":0.0,"width":21.8,"y":114.4,"height":18.4,"chars":[]}]},
                {"outlineLevel":2,"text":"Sub","y":132.8,"height":18.4,"lines":[
                    {"x":0.0,"width":17.3,"y":132.8,"height":18.4,"chars":[]}]}
            ]},
            {"width":793,"height":1123,"marginPx":96,"selection_rects":[],"paragraphs":[
                {"outlineLevel":3,"text":"","y":96.0,"height":18.4,"lines":[]},
                {"outlineLevel":null,"text":"tail","y":114.4,"height":18.4,"lines":[]}
            ]}
        ]"#;
        let entries = pane_entries(json).expect("parse");
        assert_eq!(entries.len(), 3, "one entry per heading paragraph");
        assert_eq!(entries[0].level, 1);
        assert_eq!(entries[0].text, "Top");
        // Click just past the first line's text (0 + 21.8 + 4), at the line's vertical middle.
        assert_eq!(
            entries[0].click,
            NavEntry {
                page: 0,
                x: 25.8,
                y: 123.6
            }
        );
        assert_eq!(entries[1].level, 2);
        assert_eq!(entries[1].text, "Sub");
        assert_eq!(
            entries[1].click,
            NavEntry {
                page: 0,
                x: 21.3,
                y: 142.0
            }
        );
        // Page index and the empty-line fallback (marginPx + 4, paragraph middle).
        assert_eq!(entries[2].level, 3);
        assert_eq!(
            entries[2].click,
            NavEntry {
                page: 1,
                x: 100.0,
                y: 105.2
            }
        );
    }

    /// A layout without headings yields no entries — and no error (an empty pane is honest).
    #[test]
    fn pane_entries_without_headings() {
        let json = r#"[{"width":793,"height":1123,"marginPx":96,"paragraphs":[
            {"outlineLevel":null,"text":"plain","y":96.0,"height":18.4,"lines":[]}]}]"#;
        assert!(pane_entries(json).expect("parse").is_empty());
        // A page without a paragraphs key at all (defensive: the field is `default`).
        let json = r#"[{"width":793,"height":1123,"marginPx":96}]"#;
        assert!(pane_entries(json).expect("parse").is_empty());
    }

    /// Unparseable JSON is an `Err`, never an empty pane that would claim "no headings".
    #[test]
    fn pane_entries_reject_garbage() {
        assert!(pane_entries("not json").is_err());
        assert!(pane_entries("{}").is_err());
    }
}

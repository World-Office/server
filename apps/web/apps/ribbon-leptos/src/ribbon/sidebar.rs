//! The OO-equivalent sidebar (PARITY-CONTEXT-SIDEBAR). OO's doc editor exposes contextual
//! side panels docked below the toolbar at the census width (a left navigation rail and a
//! right settings sidebar — `gate/oosurface/surfaces-oo.json` `sidebar`). For a plain text
//! document the panel OO actually fills is the comments rail; this module docks one
//! persistent right sidebar (`aside#ctx-sidebar`) with exactly that: the live comment threads
//! read from the engine's model, the two comment commands the OO rail and the context menu
//! share (Add comment / Comments), and the document stats (pages rendered, lines).
//!
//! The panel is always present (OO's rail is, at the census width) and re-reads the engine
//! once a second — reading only, never writing: a command landing through the context menu or
//! the ribbon shows up here on the next tick without this module dispatching anything of its
//! own. The comment commands it does carry route through [`context_menu::dispatch`], the
//! ribbon's normal bus, so an engine that cannot answer still answers honestly in `#status`.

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

#[component]
pub fn SidebarPanel(ui: Ui) -> impl IntoView {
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

    let add = move |_| {
        dispatch(
            &Cmd {
                id: "ctx-sidebar-add",
                command: "addComment",
                value: None,
            },
            &ui,
        );
    };
    let toggle = move |_| {
        dispatch(
            &Cmd {
                id: "ctx-sidebar-comments",
                command: "toggleComment",
                value: None,
            },
            &ui,
        );
    };

    view! {
        <aside id="ctx-sidebar" class="wo-sidebar" aria-label="Sidebar">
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The sidebar's comment list is the ENGINE's catalogue: a fresh document lists nothing,
    /// a comment added through the engine appears with its author and text (and un-resolved).
    #[test]
    fn sidebar_lists_threads_from_the_engine_model() {
        // The leaked Doc releases its engine document on drop — it must outlive the test.
        let d = Box::leak(Box::new(
            Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
        ));
        assert!(
            comment_rows(d).is_empty(),
            "a fresh document has no comments to list"
        );
        // The engine anchors a comment to the selection: type a line, select it, comment it.
        d.insert_text("abc def").expect("type");
        d.key("End", false, false).expect("end");
        d.key("Home", false, true).expect("select all");
        assert_eq!(d.selected_text(), "abc def");
        d.structure_value("insert-comment", "parity probe")
            .expect("insert a comment into the model");
        let rows = comment_rows(d);
        assert_eq!(rows.len(), 1, "the sidebar must list the engine's threads");
        assert_eq!(rows[0].text, "parity probe");
        assert!(!rows[0].resolved);
        assert!(!rows[0].author.is_empty(), "the thread carries its author");
    }

    /// The two sidebar buttons route through the ribbon's bus to commands an owner answers:
    /// Add comment and Comments are the comments module's names.
    #[test]
    fn sidebar_buttons_route_to_owned_commands() {
        for c in ["addComment", "toggleComment"] {
            assert!(
                comments::OWNED.contains(&c),
                "`{c}` must be owned by the comments module"
            );
        }
    }
}

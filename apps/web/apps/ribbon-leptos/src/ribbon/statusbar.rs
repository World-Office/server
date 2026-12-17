//! The OO status bar (`#status`, PARITY-STATUSBAR). Measured on DocumentServer 9.4 at
//! 1600x1000: a 32px bar at the window's bottom, 1px top border, light gradient; LEFT a page
//! counter ("Seite 1 von 1") and a word-count button; RIGHT a row of 24x24 buttons — multiple
//! pages (`#status-btn-multiple-pages`, the ledger's statusbar.status-btn-multiple-pages row:
//! OO's "Multiple pages" toggle left of the zoom group), fit page, fit width, zoom out, the
//! zoom % , zoom in. Everything that is a button dispatches the SAME command the ribbon does
//! (`toggleMultiplePages`, `fitToWidth`, `zoomIn`, …) through the command bus, so the status
//! line and the ribbon agree by construction.
//!
//! `#status` stays the ONE status LINE the gates and the host read (`textContent === 'ready'`,
//! the live op strings): the counters and buttons are SIBLINGS inside the bar, not children of
//! the `<p>`, so its text is still exactly the op's answer.
//!
//! The page/word counters read the engine the way the comments panel does — the model dump,
//! non-destructively, once a second — never through a select-all (which would move the caret).

use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::Ui;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

/// How often the counters re-read (ms).
const TICK_MS: i32 = 1000;

/// The zoom the DOM carries (`--wo-zoom` on `<html>`), clamped — the same source the rulers use.
fn dom_zoom() -> f64 {
    crate::ribbon::ops::view::dom_zoom()
}

/// Count the BODY's words the way `ops::tools::word_count` does (whitespace-separated tokens,
/// same `split_whitespace` rule) — without touching the selection: from the model's run text.
/// Body blocks only: comments, the footer and other satellite parts are NOT what the ribbon's
/// word count reports (measured on rich-fixture: body 39, +comments/footer 48), so the status
/// bar must not count them either.
fn count_words(doc: &Doc) -> usize {
    let model: serde_json::Value = doc.model().ok().and_then(|m| serde_json::from_str(&m).ok())
        .unwrap_or(serde_json::Value::Null);
    body_words(&model)
}

/// The word count of a model dump's body (`blocks`, tables' cells included).
fn body_words(model: &serde_json::Value) -> usize {
    fn walk(v: &serde_json::Value, words: &mut usize) {
        match v {
            serde_json::Value::Object(m) => {
                if let Some(t) = m.get("text").and_then(|t| t.as_str()) {
                    *words += t.split_whitespace().count();
                }
                for x in m.values().filter(|x| !x.is_string()) {
                    walk(x, words);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, words)),
            _ => {}
        }
    }
    let mut words = 0usize;
    walk(&model["blocks"], &mut words);
    words
}

#[cfg(test)]
mod tests {
    use super::{body_words, multi_on};

    /// The Multiple pages button reads `ops::multipage`'s state, never its own: without that
    /// panel the state is off (the button renders unpressed — no pressed state is invented).
    #[test]
    fn multiple_pages_button_is_unpressed_without_the_multipage_panel() {
        assert!(!multi_on());
    }

    #[test]
    fn body_words_counts_body_text_only() {
        let model = serde_json::json!({
            "blocks": [
                {"runs": [{"text": "alpha beta gamma"}, {"text": "and more"}]},
                {"rows": [{"cells": [{"paragraphs": [{"runs": [{"text": "cell word"}]}]}]}]}
            ],
            "comments": [{"text": "not body"}],
            "footer": {"blocks": [{"runs": [{"text": "not body either"}]}]}
        });
        assert_eq!(body_words(&model), 7, "3 + 2 body + 2 table-cell words; comments/footer excluded");
    }

    #[test]
    fn body_words_is_zero_without_a_body() {
        assert_eq!(body_words(&serde_json::Value::Null), 0);
        assert_eq!(body_words(&serde_json::json!({"comments": [{"text": "x"}]})), 0);
    }
}

/// Pages currently rendered in the document area (the editor's `.page` hosts).
fn page_count() -> usize {
    window()
        .document()
        .map(|d| d.get_elements_by_class_name("page").length() as usize)
        .unwrap_or(0)
}

/// The page the caret is on, 1-based (the editor's caret overlay carries the 0-based index).
fn current_page(ui: &Ui) -> usize {
    ui.view.overlay.try_with(|o| o.caret.map_or(0, |c| c.0)).unwrap_or(0) + 1
}

/// Is the two-page grid on? `ops::multipage`'s own state (the Draw tab's toggle and the
/// status bar button share it); its panel not mounted = off.
fn multi_on() -> bool {
    crate::ribbon::ops::multipage::multi_signal_opt()
        .and_then(|s| s.try_get())
        .unwrap_or(false)
}

#[component]
pub fn StatusBar(ui: Ui, cmd: RwSignal<Option<Cmd>>, status: RwSignal<String>) -> impl IntoView {
    let pages = RwSignal::new(0usize);
    let page = RwSignal::new(1usize);
    let words = RwSignal::new(0usize);
    let zoom = RwSignal::new(dom_zoom());
    let multi = RwSignal::new(multi_on());
    let revision = crate::ribbon::sidebar::zoom_revision();
    let multi_revision = crate::ribbon::ops::multipage::multi_revision();

    // The counters re-read the engine once a second; the zoom % updates at once because
    // `ops::view::write_dom_zoom` bumps `revision` on every zoom write, and so does the
    // Multiple pages button's pressed state off `multi_revision`. Reading only — nothing
    // here writes the document.
    let tick = {
        move || {
            pages.set(page_count());
            page.set(current_page(&ui));
            words.set(count_words(&ui.doc()));
            zoom.set(dom_zoom());
            multi.set(multi_on());
        }
    };
    tick();
    let cb = Closure::wrap(Box::new(tick) as Box<dyn Fn()>);
    let empty_args = js_sys::Array::new();
    let _ = window().set_interval_with_callback_and_timeout_and_arguments(
        cb.as_ref().unchecked_ref(),
        TICK_MS,
        &empty_args,
    );
    cb.forget();
    Effect::new(move |_| {
        revision.track();
        zoom.set(dom_zoom());
    });
    Effect::new(move |_| {
        multi_revision.track();
        multi.set(multi_on());
    });

    // Every button is the ribbon's own command: same bus, same engine path, same status line.
    let fire = |command: &'static str| {
        move |_: leptos::ev::MouseEvent| {
            cmd.set(Some(Cmd { id: "status", command, value: None }));
        }
    };

    view! {
        <div id="statusbar" role="statusbar" aria-label="Statusleiste">
            <span id="status-page" class="sb-item">{move || format!("Seite {} von {}", page.get(), pages.get().max(1))}</span>
            <button id="status-words" class="sb-btn sb-wide" title="Wörter zählen" aria-label="Wörter zählen"
                on:click=fire("wordCount")>{move || format!("{} Wörter", words.get())}</button>
            <p id="status">{status}</p>
            <span class="sb-spacer"></span>
            <button id="status-btn-multiple-pages" class="sb-btn" title="Mehrere Seiten" aria-label="Mehrere Seiten"
                aria-pressed=move || multi.get().to_string() on:click=fire("toggleMultiplePages")>"◫"</button>
            <button id="status-fit-page" class="sb-btn" title="Seite einpassen" aria-label="Seite einpassen" on:click=fire("fitToPage")>"⤢"</button>
            <button id="status-fit-width" class="sb-btn" title="An Breite anpassen" aria-label="An Breite anpassen" on:click=fire("fitToWidth")>"⤡"</button>
            <button id="status-zoom-out" class="sb-btn" title="Verkleinern" aria-label="Verkleinern" on:click=fire("zoomOut")>"−"</button>
            <span id="status-zoom" class="sb-item sb-zoom">{move || format!("{}%", (zoom.get() * 100.0).round() as u32)}</span>
            <button id="status-zoom-in" class="sb-btn" title="Vergrößern" aria-label="Vergrößern" on:click=fire("zoomIn")>"+"
            </button>
        </div>
    }
}

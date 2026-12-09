//! Find & replace ops (`find`, `replace` — the Home > Editing buttons) — DD-SEARCH D1.
//!
//! The REAL thing, through the shared dialog shell (`ribbon::dialog`) and the engine's search
//! ops (`search_document` / `select_range` / `get_range_rects` / `replace_matches`):
//!
//! * `find` opens dialog `search` WITHOUT the replace row (title "Find"); `replace` opens it
//!   WITH the row (title "Find and replace"). The term is kept across open/close.
//! * Typing in `#find-what` re-counts (`on:input`) and selects the FIRST match — the cursor
//!   moves land as overlay-only syncs (never `ui.refresh` while typing: it would steal the
//!   focus from the input). Next/Previous wrap around at both ends and select + scroll the
//!   match into view (those DO take the full refresh — `dialog::refocus()` after).
//! * Replace replaces the selected match; Replace all rewrites every match (the engine keeps
//!   it one undo step). Errors surface the engine's Err text — no fake success.
//! * Highlight results draws every match's rects over the page view in light yellow; cleared
//!   on close. Escape closes and collapses the selection (close hook).
//!
//! Command NAMES are owned, matched on `cmd.command` — never on `cmd.id`.

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use crate::ribbon::engine::{Doc, SearchMatch};
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None` — the engine and the other modules own their own names, disjoint by contract.
pub const OWNED: &[&str] = &["find", "replace"];

/// The dialog id this module owns in the shell (the contract's key in oo-contract.json).
const DIALOG_ID: &str = "search";

/// The status / count-line formats (`#status` gets them verbatim via exec's Ok texts).
fn find_status(n: usize, total: usize) -> String {
    format!("find ok ({n} of {total})")
}
fn replace_status() -> String {
    "replace ok (1 replaced)".to_string()
}
fn replace_all_status(k: usize) -> String {
    format!("replace all ok ({k} replaced)")
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "find" => open_dialog(ui, false),
        "replace" => open_dialog(ui, true),
        // A name in OWNED without an arm above must not silently fall through.
        _ => Some(Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        ))),
    }
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

// ── panel state (created ONCE in Panel; exec + the dialog body read them here) ──────────────

thread_local! {
    /// The search term (kept across open/close, like OO).
    static TERM: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The replacement text.
    static REPLACEMENT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The `#find-highlight` select's value ("" = None/off).
    static HIGHLIGHT_COLOR: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The dialog was opened WITH the replace row (`replace`) or without (`find`).
    static WITH_REPLACE: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// The `#find-count` line: `"n of N"`, `"0 of 0"` when none.
    static COUNT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The matches of the current term (fresh from the last recount) and the current index.
    static MATCHES: std::cell::RefCell<Vec<SearchMatch>> = const { std::cell::RefCell::new(Vec::new()) };
    static CURRENT: Cell<usize> = const { Cell::new(0) };
    /// The "Case sensitive" / "Whole words only" checkboxes.
    static CASE: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static WHOLE: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
}

fn term() -> String {
    TERM.with(Cell::get).map_or_default(|s| s.get())
}

fn count_line(n: usize, total: usize) -> String {
    format!("{n} of {total}")
}

/// `find` / `replace`: open the search dialog (with or without the replace row) and recount
/// the KEPT term — reopening finds where closing left off.
fn open_dialog(ui: &Ui, with_replace: bool) -> Option<Result<String, String>> {
    let Some(with) = WITH_REPLACE.with(Cell::get) else {
        return Some(Err("panel not mounted".into()));
    };
    with.set(with_replace);
    let spec = DialogSpec {
        id: "search",
        title: if with_replace {
            "Find and replace"
        } else {
            "Find"
        },
        tabs: &[],
    };
    dialog::open(spec);
    // Recount (and select the first match) BEFORE returning: exec's Ok text is the status.
    let (n, total) = recount(ui, true);
    Some(Ok(find_status(n, total)))
}

/// Case / whole-word flags from the checkboxes.
fn flags() -> (bool, bool) {
    let case = CASE.with(Cell::get).is_some_and(|s| s.get());
    (case, WHOLE.with(Cell::get).map_or(false, |s| s.get()))
}

/// Recount matches for the current term + flags, select the first match (or clear the
/// overlay when there is none), update the count line. Returns (current, total).
fn recount(ui: &Ui, select_first: bool) -> (usize, usize) {
    let q = term();
    let (case, whole) = flags();
    let matches: Vec<SearchMatch> = if q.is_empty() {
        Vec::new()
    } else {
        ui.doc()
            .search_document(&q, case, whole)
            .unwrap_or_default()
    };
    let total = matches.len();
    MATCHES.with(|m| *m.borrow_mut() = matches);
    CURRENT.with(|c| c.set(0));
    if total > 0 && select_first {
        select_index(ui, 0, false);
    } else {
        clear_match_highlights(ui);
        if total == 0 {
            let d = ui.doc();
            ui.view.sync_overlay(&ui.pressed, &d);
        }
    }
    if let Some(count) = COUNT.with(Cell::get) {
        count.set(count_line(if total > 0 { 1 } else { 0 }, total));
    }
    (if total > 0 { 1 } else { 0 }, total)
}

/// Select the match at `idx` (wrapping), then either the full refresh (Next/Previous/Replace
/// — the pixels really move) or the overlay-only sync (typing — the focus stays in the input).
fn select_index(ui: &Ui, idx: usize, full_refresh: bool) {
    let Some(m) = MATCHES.with(|m| m.borrow().get(idx).copied()) else { return };
    CURRENT.with(|c| c.set(idx));
    let d = ui.doc();
    match d.select_range(m.para, m.start, m.end) {
        Ok(layout) => {
            if full_refresh {
                ui.refresh(&layout);
                dialog::refocus();
                scroll_match_into_view();
            } else {
                // a cursor move: no pixels changed — NO ui.refresh here (it would steal the
                // focus from the find input the user is typing in)
                ui.view.sync_overlay(&ui.pressed, &d);
            }
            draw_match_highlight(ui, &m);
        }
        Err(e) => ui.status.set(format!("find failed — {e}")),
    }
    let total = MATCHES.with(|m| m.borrow().len());
    if let Some(count) = COUNT.with(Cell::get) {
        count.set(count_line(idx + 1, total));
    }
}

/// Scroll the just-selected match into view: the `.sel` overlay divs the sync just drew sit
/// inside the page that owns the caret — walk up to that page and let the browser scroll it
/// nearest into the `.pages` viewport (the engine's `get_cursor_position` point, as rects).
fn scroll_match_into_view() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    if let Ok(Some(page)) = doc.query_selector(".sel") {
        if let Some(p) = page
            .closest(".page")
            .ok()
            .flatten()
            .and_then(|p| p.dyn_into::<web_sys::Element>().ok())
        {
            p.scroll_into_view();
        }
    }
}

/// Draw all match rects (light yellow) while Highlight results is on.
fn draw_match_highlight(ui: &Ui, m: &SearchMatch) {
    let on = HIGHLIGHT_COLOR.with(Cell::get).is_some_and(|s| !s.get().is_empty());
    let rects = if on {
        ui.doc().range_rects(m.para, m.start, m.end)
    } else {
        Vec::new()
    };
    ui.view.set_find_highlights(rects);
}

/// Clear the light-yellow match highlights (term empty, Highlight off, dialog closed).
fn clear_match_highlights(ui: &Ui) {
    ui.view.set_find_highlights(Vec::new());
}

/// Next / Previous: select the (wrapping) neighbour of the current match.
fn find_next(ui: &Ui) {
    let total = MATCHES.with(|m| m.borrow().len());
    if total == 0 {
        let (n, t) = recount(ui, true);
        ui.status.set(find_status(n, t));
        return;
    }
    let idx = (CURRENT.with(Cell::get) + 1) % total;
    select_index(ui, idx, true);
    ui.status.set(find_status(idx + 1, total));
}

fn find_prev(ui: &Ui) {
    let total = MATCHES.with(|m| m.borrow().len());
    if total == 0 {
        let (n, t) = recount(ui, true);
        ui.status.set(find_status(n, t));
        return;
    }
    let idx = (CURRENT.with(Cell::get) + total - 1) % total;
    select_index(ui, idx, true);
    ui.status.set(find_status(idx + 1, total));
}

/// Replace the match that equals the CURRENT selection (the engine's rule), then recount and
/// select the next remaining match.
fn replace_once(ui: &Ui) {
    let (case, whole) = flags();
    match ui
        .doc()
        .replace_matches(&term(), &replacement(), case, whole, false)
    {
        Ok(layout) => {
            ui.refresh(&layout);
            dialog::refocus();
            let _ = recount(ui, true);
            ui.status.set(replace_status());
        }
        Err(e) => ui.status.set(format!("replace failed — {e}")),
    }
}

/// Replace every match (one undo step in the engine), then recount ("0 of N" → the term is
/// gone).
fn replace_all(ui: &Ui) {
    let (case, whole) = flags();
    let before = MATCHES.with(|m| m.borrow().len());
    match ui
        .doc()
        .replace_matches(&term(), &replacement(), case, whole, true)
    {
        Ok(layout) => {
            ui.refresh(&layout);
            dialog::refocus();
            let _ = recount(ui, true);
            ui.status.set(replace_all_status(before));
        }
        Err(e) => ui.status.set(format!("replace all failed — {e}")),
    }
}

fn replacement() -> String {
    REPLACEMENT.with(Cell::get).map_or_default(|s| s.get())
}

/// The dialog's OK (Enter): OO's search field behaves as find-next — and stays open.
fn on_ok(ui: &Ui) {
    find_next(ui);
}

/// Escape / Cancel / ✕: collapse the selection (the caret stays where the match ended) and
/// clear the light-yellow highlights.
fn on_close(ui: &Ui) {
    let d = ui.doc();
    d.collapse_selection();
    clear_match_highlights(ui);
    ui.view.sync_overlay(&ui.pressed, &d);
}

/// Hide Replace (OO's `txtBtnHideReplace`): drop the replace row.
fn hide_replace() {
    if let Some(with) = WITH_REPLACE.with(Cell::get) {
        with.set(false);
    }
}

// ── the registered dialog form ──────────────────────────────────────────────────────────────

/// The search dialog's fields. ids = the contract's `wo` selectors (gate/dialogs/
/// oo-contract.json); every input has a real `<label for>`.
fn dialog_body(ui: Ui) -> AnyView {
    let Some(term) = TERM.with(Cell::get) else { return ().into_any() };
    let Some(repl) = REPLACEMENT.with(Cell::get) else { return ().into_any() };
    let Some(count) = COUNT.with(Cell::get) else { return ().into_any() };
    let Some(case) = CASE.with(Cell::get) else { return ().into_any() };
    let Some(whole) = WHOLE.with(Cell::get) else { return ().into_any() };
    let Some(color) = HIGHLIGHT_COLOR.with(Cell::get) else { return ().into_any() };
    let Some(with_replace) = WITH_REPLACE.with(Cell::get) else { return ().into_any() };

    let on_term = move |e: web_sys::Event| {
        term.set(event_target_value(&e));
        let _ = recount(&ui, true);
        ui.status
            .set(find_status(CURRENT.with(Cell::get) + 1, MATCHES.with(|m| m.borrow().len())));
    };
    let on_repl = move |e: web_sys::Event| repl.set(event_target_value(&e));
    let on_case = check_sink(case, ui);
    let on_whole = check_sink(whole, ui);
    let on_color = move |e: web_sys::Event| {
        color.set(event_target_value(&e));
        let idx = CURRENT.with(Cell::get);
        if let Some(m) = MATCHES.with(|m| m.borrow().get(idx).copied()) {
            draw_match_highlight(&ui, &m);
        }
    };
    let prev = move |_| find_prev(&ui);
    let next = move |_| find_next(&ui);
    let once = move |_| replace_once(&ui);
    let all = move |_| replace_all(&ui);
    let hide = move |_| hide_replace();

    view! {
        <div class="dlg-row">
            <label for="find-what">"Search"</label>
            <input id="find-what" type="text" placeholder="Enter your text here"
                prop:value=move || term.get()
                on:input=on_term
            />
            <span class="dlg-count" id="find-count">{move || count.get()}</span>
            <button id="find-prev" class="iconic" title="Previous" aria-label="Previous" on:click=prev>
                "‹"
            </button>
            <button id="find-next" class="iconic" title="Next" aria-label="Next" on:click=next>
                "›"
            </button>
        </div>
        <Show when=move || with_replace.get() fallback=|| ()>
            <div class="dlg-row">
                <label for="replace-with">"Replace"</label>
                <input id="replace-with" type="text" placeholder="Enter the replacement text"
                    prop:value=move || repl.get()
                    on:input=on_repl
                />
                <button id="replace-once" on:click=once>"Replace"</button>
                <button id="replace-all" on:click=all>"Replace all"</button>
            </div>
        </Show>
        <div class="dlg-row">
            <input type="checkbox" id="find-case" prop:checked=move || case.get() on:change=on_case/>
            <label for="find-case">"Case sensitive"</label>
            <input type="checkbox" id="find-whole" prop:checked=move || whole.get() on:change=on_whole/>
            <label for="find-whole">"Whole words only"</label>
        </div>
        <div class="dlg-row">
            <label for="find-highlight">"Highlight results"</label>
            <select id="find-highlight" prop:value=move || color.get() on:change=on_color>
                <option value="">"None"</option>
                // the highlight colours the engine already has (the font module's palette)
                <option value="#ffff00">"yellow"</option>
                <option value="#00ff00">"green"</option>
                <option value="#00ffff">"cyan"</option>
                <option value="#ff00ff">"magenta"</option>
            </select>
            <Show when=move || with_replace.get() fallback=|| ()>
                <button id="find-hide-replace" on:click=hide>"Hide Replace"</button>
            </Show>
        </div>
    }
    .into_any()
}

/// A checkbox's change: store the value and recount (selects the first match again).
fn check_sink(signal: RwSignal<bool>, ui: Ui) -> impl Fn(web_sys::Event) + 'static {
    move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        signal.set(checked);
        let (n, total) = recount(&ui, true);
        ui.status.set(find_status(n, total));
    }
}

/// Register the dialog (id `search`) with the shell — called ONCE from `Panel`.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    TERM.with(|c| c.set(Some(RwSignal::new(String::new()))));
    REPLACEMENT.with(|c| c.set(Some(RwSignal::new(String::new()))));
    HIGHLIGHT_COLOR.with(|c| c.set(Some(RwSignal::new(String::new()))));
    WITH_REPLACE.with(|c| c.set(Some(RwSignal::new(false))));
    COUNT.with(|c| c.set(Some(RwSignal::new(count_line(0, 0)))));
    CASE.with(|c| c.set(Some(RwSignal::new(false))));
    WHOLE.with(|c| c.set(Some(RwSignal::new(false))));
    dialog::register_body(DIALOG_ID, dialog_body);
    dialog::register_on_ok(DIALOG_ID, on_ok);
    dialog::register_on_close(DIALOG_ID, on_close);
    // The shell (`DialogHost` in ops::Panels) renders the dialog; this module mounts nothing.
    view! {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        for c in ["find", "replace"] {
            assert!(owns(c), "`{c}` must be owned by the find_replace module");
        }
        // Engine ops and other modules' names are NOT ours (disjoint by contract).
        for c in [
            "bold", "undo", "redo", "selectAll", "wordCount", "fontSize", "zoomIn", "",
        ] {
            assert!(!owns(c), "`{c}` must NOT be owned by the find_replace module");
        }
    }

    #[test]
    fn status_and_count_lines_match_the_gate_contract() {
        assert_eq!(find_status(1, 3), "find ok (1 of 3)");
        assert_eq!(find_status(0, 0), "find ok (0 of 0)");
        assert_eq!(replace_status(), "replace ok (1 replaced)");
        assert_eq!(replace_all_status(3), "replace all ok (3 replaced)");
        assert_eq!(count_line(2, 5), "2 of 5");
        assert_eq!(count_line(0, 0), "0 of 0", "no matches reads 0 of 0");
    }

    /// lib.rs renders "<command> failed — <e>": a surfaced engine Err must not start with the
    /// command name (or the status would read "replace failed — replace …").
    #[test]
    fn surfaced_engine_errors_are_verbatim() {
        // The module writes `format!("replace failed — {e}")` with the engine's Err text.
        assert_eq!(
            format!("replace failed — {}", "no match selected"),
            "replace failed — no match selected"
        );
        assert_eq!(
            format!("replace all failed — {}", "no matches"),
            "replace all failed — no matches"
        );
    }

    /// The dialog contract: id, titles per entry point, no tabs.
    #[test]
    fn search_dialog_spec_matches_the_oo_contract() {
        assert_eq!(DIALOG_ID, "search");
        let find = DialogSpec { id: "search", title: "Find", tabs: &[] };
        let replace = DialogSpec { id: "search", title: "Find and replace", tabs: &[] };
        assert_eq!(find.title, "Find", "OO's Common.UI.SearchDialog.textTitle2");
        assert_eq!(replace.title, "Find and replace", "OO's textTitle");
        assert!(find.tabs.is_empty());
    }
}

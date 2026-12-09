//! Links (`ribbon::ops`): `link` (Insert > Link, Ctrl+K — DD-LINK) and `insertBookmark`
//! (Insert > Bookmark).
//!
//! `link` opens the ONE modal shell's `link` dialog (`ribbon::dialog`, title "Link
//! settings"). The dialog prefills from `get_selection_link` — an existing hyperlink puts it
//! in edit mode (prefilled address/anchor, Display and ScreenTip, and the Remove footer
//! button). OK applies the engine's widened `insert-hyperlink` (one JSON:
//! `{address|anchor, display, tooltip}` — external XOR place-in-document; a emptied target
//! on a linked selection removes the link through `remove-hyperlink`). Escape / Cancel close
//! without touching the document. The context menu's "Link" item dispatches the same
//! command, so it comes alive for free.
//!
//! `insertBookmark` keeps the small `#ops-links` panel: the value-taking structure op with
//! Enter (or Apply) to run it and the panel closing — the bookmark flow never had a modal.
//!
//! # Phase 0 Ledger Awareness
//!
//! This module hosts `references.dlg-bookmarks` (Insert > Bookmark with list/CRUD is a later
//! uplift); the Link dialog itself is DD-LINK's OO `HyperlinkSettingsDialog` contract row.
use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::Cell;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["link", "insertBookmark"];

/// The Link dialog's own look — the shell's ops-dialog.css carries the window, rows and
/// footer; these are only the bits this dialog adds (the radio pair, the dimmed inactive
/// row, the Remove footer button). Tokens from styles/ops-theme.css.
const DIALOG_CSS: &str = "#dialog-link .lk-kind { display: flex; align-items: center; gap: 10px; }\
#dialog-link .lk-kind input[type=radio] { margin: 0; }\
#dialog-link input.lk-dim, #dialog-link select.lk-dim { opacity: 0.55; }\
#dialog-link .dlg-row input[type=text], #dialog-link .dlg-row select { flex: 1; min-width: 260px; }\
.dlg-footer .lk-remove { margin-right: auto; }";

/// The dialog id this module owns in the shell (the contract's key in oo-contract.json).
const DIALOG_ID: &str = "link";

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>, RwSignal<String>)>>;

thread_local! {
    /// `(open, mode, value)` of the bookmark panel — the panel is the bookmark flow only.
    static STATE: PanelState = const { RefCell::new(None) };
    /// The link kind the radios choose: "external" | "internal".
    static KIND: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The external address ("Link to").
    static ADDRESS: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The internal target chooser's value: "_top" (Beginning of document), "bm:<name>"
    /// (a bookmark), "selection" (a transient pick that fills Display).
    static PLACE: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The bookmark names the chooser offers (from `get_bookmarks`, read at open).
    static BOOKMARKS: Cell<Option<RwSignal<Vec<String>>>> = const { Cell::new(None) };
    /// The display text ("Display"; OO's "Selected text fragment" fills it).
    static DISPLAY: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The ScreenTip ("ScreenTip text").
    static TOOLTIP: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// The selected text at open — what "Selected text fragment" puts into Display.
    static SELECTION: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    /// Edit mode: the selection carries a hyperlink (prefilled; the Remove button shows).
    static EDITING: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
}

fn sig_str(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<String>>>>) -> RwSignal<String> {
    cell.with(Cell::get)
        .expect("dialog signals created by Panel")
}
fn sig_bool(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(Cell::get)
        .expect("dialog signals created by Panel")
}

/// The `#status` text of a valued dispatch — `Ok` means the engine did it.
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
        // The bare ribbon button (and the context menu's "Link") open the dialog; a valued
        // dispatch runs the op directly.
        ("link", None) => open_dialog(ui),
        ("insertBookmark", None) => {
            open_panel("bookmark", "insertBookmark ok (type a bookmark name)")
        }
        (command, Some(value)) => {
            let out = apply(ui, command, value);
            if out.is_ok() && command == "insertBookmark" {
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

// ── the Link dialog ─────────────────────────────────────────────────────────────────────────

/// The hyperlink under the selection as JSON (the engine's read side), or `null`-ish on an
/// error (a closed document has no selection to read).
fn selection_link(ui: &Ui) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(
        &wo_renderer_wasm::get_selection_link(ui.doc().handle()).unwrap_or_default(),
    )
    .unwrap_or(serde_json::json!({ "kind": "none" }))
}

/// The bookmark names the internal chooser offers.
fn bookmark_names(ui: &Ui) -> Vec<String> {
    let raw = wo_renderer_wasm::get_bookmarks(ui.doc().handle()).unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .map(|list| {
            list.iter()
                .filter_map(|b| b["name"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Prefill the fields from the selection (`get_selection_link`): an existing hyperlink
/// opens the dialog in edit mode — address/anchor, Display and ScreenTip back, and the
/// Remove footer button. A fresh selection shows its text as the Display ("Selected text
/// fragment").
fn prefill(ui: &Ui) {
    let link = selection_link(ui);
    let kind = link["kind"].as_str().unwrap_or("none");
    let editing = kind != "none";
    let address = link["address"].as_str().unwrap_or_default().to_string();
    let anchor = link["anchor"].as_str().unwrap_or_default().to_string();
    let tooltip = link["tooltip"].as_str().unwrap_or_default().to_string();
    let display = link["display"].as_str().unwrap_or_default().to_string();

    if let Some(s) = KIND.with(Cell::get) {
        s.set(if kind == "anchor" { "internal" } else { "external" }.to_string());
    }
    if let Some(s) = ADDRESS.with(Cell::get) {
        s.set(address);
    }
    // The chooser's value: the link's own anchor when it is one of the offered targets,
    // else the beginning of the document.
    if let Some(s) = PLACE.with(Cell::get) {
        let value = if anchor.is_empty() || anchor == "_Top" {
            "_top".to_string()
        } else {
            // The anchor is one of the chooser's bookmark options ("bm:<name>").
            format!("bm:{anchor}")
        };
        s.set(value);
    }
    if let Some(s) = BOOKMARKS.with(Cell::get) {
        s.set(bookmark_names(ui));
    }
    if let Some(s) = DISPLAY.with(Cell::get) {
        s.set(display);
    }
    if let Some(s) = TOOLTIP.with(Cell::get) {
        s.set(tooltip);
    }
    if let Some(s) = SELECTION.with(Cell::get) {
        s.set(link["display"].as_str().unwrap_or_default().to_string());
    }
    if let Some(s) = EDITING.with(Cell::get) {
        s.set(editing);
    }
}

/// `link` (bare): open the dialog on the current selection, prefilled. The shell renders
/// the dialog only after this module's `Panel` ran (the signals live there) — without it the
/// honest answer is the module's mount error, never a silent no-op.
fn open_dialog(ui: &Ui) -> Result<String, String> {
    if KIND.with(Cell::get).is_none() {
        return Err("the links panel is not mounted".into());
    }
    prefill(ui);
    dialog::open(DialogSpec {
        id: DIALOG_ID,
        title: "Link settings",
        tabs: &[],
    });
    Ok("link ok (dialog open)".to_string())
}

/// The OK's value: the engine's `{address|anchor, display?, tooltip?}` JSON, its target (for
/// the status), and whether it is an internal link. An empty target on an EMPTY selection is
/// an honest refusal; the remove decision lives in `on_ok`.
fn compose_value() -> Result<(String, String, bool), String> {
    let external = sig_str(&KIND).get() != "internal";
    let target = if external {
        let a = sig_str(&ADDRESS).get().trim().to_string();
        if a.is_empty() {
            return Err("the link needs an address".to_string());
        }
        a
    } else {
        let place = sig_str(&PLACE).get();
        match place.as_str() {
            "_top" => "_Top".to_string(),
            p if p.starts_with("bm:") => p.trim_start_matches("bm:").to_string(),
            other => {
                return Err(format!(
                    "choose where the link goes ({other} is a category, not a target)"
                ))
            }
        }
    };
    let mut fields: Vec<String> = vec![if external {
        format!("\"address\":\"{}\"", escape_json(&target))
    } else {
        format!("\"anchor\":\"{}\"", escape_json(&target))
    }];
    let display = sig_str(&DISPLAY).get().trim().to_string();
    if !display.is_empty() {
        fields.push(format!("\"display\":\"{}\"", escape_json(&display)));
    }
    let tooltip = sig_str(&TOOLTIP).get().trim().to_string();
    if !tooltip.is_empty() {
        fields.push(format!("\"tooltip\":\"{}\"", escape_json(&tooltip)));
    }
    Ok((format!("{{{}}}", fields.join(",")), target, !external))
}

/// `"` and `\` into JSON string escapes (the engine parses this back).
fn escape_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Remove the link off the selection (the footer button and the emptied-target OK).
fn do_remove(ui: &Ui) -> Result<String, String> {
    let layout = ui.doc().structure_value("remove-hyperlink", "")?;
    ui.refresh(&layout);
    ui.status.set("link ok (removed)".to_string());
    dialog::close();
    Ok("link ok (removed)".to_string())
}

/// The dialog's OK: apply the composed link (one undo step), refresh, close. An emptied
/// target on a LINKED selection removes the link instead (the dialog's remove path); on a
/// fresh selection it is the honest refusal. Engine errors surface and the dialog stays.
fn on_ok(ui: &Ui) {
    let kind_now = selection_link(ui)["kind"].as_str().unwrap_or("none").to_string();
    let (value, target, is_internal) = match compose_value() {
        Ok(triple) => triple,
        Err(e) => {
            // An emptied target is a remove request — but only where there IS a link.
            if e == "the link needs an address" && kind_now != "none" {
                let _ = do_remove(ui);
                return;
            }
            ui.status.set(format!("link failed — {e}"));
            return;
        }
    };
    let selected = ui.doc().selected_text();
    match ui.doc().structure_value("insert-hyperlink", &value) {
        Ok(layout) => {
            ui.refresh(&layout);
            ui.status.set(format!(
                "link ok (linked \"{selected}\" → {})",
                if is_internal {
                    format!("#{target}")
                } else {
                    target
                }
            ));
            dialog::close();
        }
        Err(e) => ui.status.set(format!("link failed — {e}")),
    }
}

/// The footer's Remove: clear the link off the selection and close.
fn on_remove(ui: &Ui) {
    if do_remove(ui).is_err() {
        ui.status.set("link failed — select the linked text to remove its link".to_string());
    }
}

/// The dialog's fields. ids = the contract's `wo` selectors (gate/dialogs/oo-contract.json);
/// every input has a real `<label for>`. The two target rows are alternatives — the radio
/// picks the live one, the other dims (disabled), both stay visible so the chooser is never
/// a hidden state.
fn dialog_body(_ui: Ui) -> AnyView {
    let kind = sig_str(&KIND);
    let address = sig_str(&ADDRESS);
    let place = sig_str(&PLACE);
    let bookmarks = BOOKMARKS.with(Cell::get).expect("dialog signals created by Panel");
    let display = sig_str(&DISPLAY);
    let tooltip = sig_str(&TOOLTIP);
    let selection = sig_str(&SELECTION);

    let on_kind = move |e: web_sys::Event| {
        let v = event_target_value(&e);
        kind.set(v);
    };
    let on_address = move |e: web_sys::Event| address.set(event_target_value(&e));
    let on_display = move |e: web_sys::Event| display.set(event_target_value(&e));
    let on_tooltip = move |e: web_sys::Event| tooltip.set(event_target_value(&e));
    // "Selected text fragment" fills Display with the selection and reverts the chooser —
    // it is a display helper, not a target.
    let on_place = move |e: web_sys::Event| {
        let v = event_target_value(&e);
        if v == "selection" {
            display.set(selection.get());
            place.set("_top".to_string());
        } else {
            place.set(v);
        }
    };

    let external = move || kind.get() != "internal";
    let internal = move || kind.get() == "internal";

    view! {
        <div class="dlg-row lk-kind">
            <input type="radio" id="link-external" name="link-kind" value="external"
                prop:checked=external
                on:change=on_kind
            />
            <label for="link-external">"External link"</label>
            <input type="radio" id="link-internal" name="link-kind" value="internal"
                prop:checked=internal
                on:change=on_kind
            />
            <label for="link-internal">"Place in document"</label>
        </div>
        <div class="dlg-row">
            <label for="link-address">"Link to"</label>
            <input type="text" id="link-address" placeholder="https://…"
                prop:value=move || address.get()
                prop:disabled=internal
                class:lk-dim=internal
                on:input=on_address
            />
        </div>
        <div class="dlg-row">
            <label for="link-place">"Place"</label>
            <select id="link-place"
                prop:value=move || place.get()
                prop:disabled=external
                class:lk-dim=external
                on:input=on_place
            >
                <option value="_top">"Beginning of document"</option>
                <option value="headings" disabled>"Headings"</option>
                <option value="bookmarks" disabled>"Bookmarks"</option>
                {bookmarks.get().into_iter().map(|name| {
                    let v = format!("bm:{name}");
                    view! { <option value=v>{name}</option> }
                }).collect_view()}
                <option value="selection">"Selected text fragment"</option>
            </select>
        </div>
        <div class="dlg-row">
            <label for="link-display">"Display"</label>
            <input type="text" id="link-display"
                prop:value=move || display.get()
                on:input=on_display
            />
        </div>
        <div class="dlg-row">
            <label for="link-tooltip">"ScreenTip text"</label>
            <input type="text" id="link-tooltip"
                prop:value=move || tooltip.get()
                on:input=on_tooltip
            />
        </div>
    }
    .into_any()
}

/// The footer's Remove button — only in edit mode (the selection carries a link).
fn footer_body(ui: Ui) -> AnyView {
    let editing = sig_bool(&EDITING);
    view! {
        <Show when=move || editing.get() fallback=|| ()>
            <button id="link-remove" class="lk-remove" title="Remove the link"
                on:click=move |_| on_remove(&ui)>
                "Remove"
            </button>
        </Show>
    }
    .into_any()
}

// ── the bookmark panel (unchanged flow) ─────────────────────────────────────────────────────

/// Show the bookmark panel; `text` is the status to show when that worked.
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
    let mode = RwSignal::new("bookmark");
    let value = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, mode, value)));
    // The dialog's signals (created once, here) + its registration with the shell.
    KIND.set(Some(RwSignal::new("external".to_string())));
    ADDRESS.set(Some(RwSignal::new(String::new())));
    PLACE.set(Some(RwSignal::new("_top".to_string())));
    BOOKMARKS.set(Some(RwSignal::new(Vec::new())));
    DISPLAY.set(Some(RwSignal::new(String::new())));
    TOOLTIP.set(Some(RwSignal::new(String::new())));
    SELECTION.set(Some(RwSignal::new(String::new())));
    EDITING.set(Some(RwSignal::new(false)));
    dialog::register_body(DIALOG_ID, dialog_body);
    dialog::register_on_ok(DIALOG_ID, on_ok);
    dialog::register_footer(DIALOG_ID, footer_body);

    let status = ui.status;
    let submit = move || {
        let command: &'static str = "insertBookmark";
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
    // event, so opening it still sticks). The modal dialog overlay is NOT "outside": it
    // closes through its own buttons only.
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
        <style>{DIALOG_CSS}</style>
        <div class="ops-panel" id="ops-links" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="lk-title">"Insert bookmark"</p>
            <div class="lk-row">
                <input id="link-value" class="lk-input"
                    placeholder="Bookmark name"
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="lk-btn" id="link-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            <p class="lk-note">"Spans the selection; a bare caret makes a point bookmark."</p>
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

    /// The binding the dialog composes: the field signals become the engine's JSON, targets
    /// resolve (a bookmark name out of the chooser, "_Top" out of the beginning), escapes
    /// ride through, and an emptied external address is the honest refusal.
    #[test]
    fn compose_value_resolves_targets_and_escapes() {
        let make = |v: &str| RwSignal::new(v.to_string());
        KIND.set(Some(make("external")));
        ADDRESS.set(Some(make("https://example.com/a\"b")));
        PLACE.set(Some(make("_top")));
        DISPLAY.set(Some(make("the \"display\"")));
        TOOLTIP.set(Some(make("tip")));
        let (value, target, is_internal) = compose_value().expect("compose");
        assert!(!is_internal);
        assert_eq!(
            value,
            r#"{"address":"https://example.com/a\"b","display":"the \"display\"","tooltip":"tip"}"#
        );
        assert_eq!(target, "https://example.com/a\"b");
        // The value parses back into the engine's LinkSpec fields.
        let v: serde_json::Value = serde_json::from_str(&value).unwrap();
        assert_eq!(v["address"], "https://example.com/a\"b");
        assert_eq!(v["display"], "the \"display\"");
        assert_eq!(v["tooltip"], "tip");

        // Internal: a bookmark option resolves to its name; the beginning maps to _Top.
        sig_str(&KIND).set("internal".to_string());
        sig_str(&PLACE).set("bm:Chapter 1".to_string());
        let (value, target, is_internal) = compose_value().expect("compose");
        assert!(is_internal);
        let v: serde_json::Value = serde_json::from_str(&value).unwrap();
        assert_eq!(v["anchor"], "Chapter 1");
        assert_eq!(target, "Chapter 1");
        sig_str(&PLACE).set("_top".to_string());
        let (_, target, _) = compose_value().expect("compose");
        assert_eq!(target, "_Top");

        // An emptied external address is refused (the dialog turns it into a remove when
        // the selection carries a link — `on_ok`'s business, tested through the engine).
        sig_str(&KIND).set("external".to_string());
        sig_str(&ADDRESS).set("   ".to_string());
        assert_eq!(
            compose_value(),
            Err("the link needs an address".to_string())
        );
    }

    /// The bare buttons: `link` opens the dialog (or says the shell is not mounted — host
    /// tests have no DialogHost), a bad bookmark value is the engine's honest refusal, and
    /// nothing else is our business.
    #[test]
    fn dispatch_without_the_shell() {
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

    /// The binding the panel submits through: the selection becomes a blue link and the
    /// bookmark lands in the engine's catalogue; the link reads back through
    /// `get_selection_link` (the dialog's prefill source). The panel's own DOM path —
    /// refresh, focus, the dialog's click-through — is the browser gate's business.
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
        // Read side: the dialog's prefill sees an external link with the display text.
        ui.doc().key("End", false, false).expect("to the line end");
        ui.doc().key("Home", false, true).expect("reselect");
        let link: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_selection_link(ui.doc().handle()).unwrap())
                .unwrap();
        assert_eq!(link["kind"], "external");
        assert_eq!(link["address"], "https://example.com");
        assert_eq!(link["display"], "abc def");
        // And the widened JSON form carries a ScreenTip.
        ui.doc()
            .structure_value(
                "insert-hyperlink",
                r#"{"address":"https://example.com/x","tooltip":"Tip"}"#,
            )
            .expect("json link");
        ui.doc().key("End", false, false).expect("to the line end");
        ui.doc().key("Home", false, true).expect("reselect");
        let link: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_selection_link(ui.doc().handle()).unwrap())
                .unwrap();
        assert_eq!(link["tooltip"], "Tip");
        // Remove side.
        ui.doc().structure_value("remove-hyperlink", "").expect("remove");
        let link: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_selection_link(ui.doc().handle()).unwrap())
                .unwrap();
        assert_eq!(link["kind"], "none");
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

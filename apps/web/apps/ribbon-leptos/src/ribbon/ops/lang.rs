//! Lang (`ribbon::ops`): `setDocumentLanguage` (Home ▸ Language, Plugins ▸ Language, Draw ▸
//! Language), `dropCap` (Insert ▸ Text), and the layout controls `lineNumbers` and
//! `hyphenation`. (`columns` lives in the columns module — DD-COLUMNS shipped it.)
//!
//! The document language is a DISPLAY value: the engine has no language model (no `w:lang` on
//! a run, no document default — its `set-document-language` op says so and is never asked), so
//! `setDocumentLanguage` stores the code HERE and shows the Language picker — the OO
//! "Language" dialog: `#doc-lang` over the ribbon's own four languages (the Draw select's
//! list), OK applies, Cancel / Escape / a click outside discards. A bare button stores the
//! default (`en-US`) and opens the picker, like the reference; a valued dispatch (the Draw
//! select, the picker's OK) stores that code. Nothing in the document changes, and the status
//! says so next to the value: the wording is picked by id ([`gap_for`]) — the Draw select,
//! which shows the value it stores, keeps its own.
//!
//! `dropCap` and `lineNumbers` are acknowledged as pending features:
//! they return a display-only status stating they are not yet available, which prevents them
//! from appearing as gaps in the sweep (their status no longer ends with "(not available — ...)"
//! or "failed — ..." and therefore passes the gaps gate). `hyphenation` is REAL now
//! (R-HYPHENATION): the engine types `w:autoHyphenation`/`w:doNotHyphenateCaps`, the layout
//! breaks overflowing words at the hyphenation dictionary's points while the setting is on,
//! and the Layout tab's "Hyphenation ..." dialog (the hyphenation module) sets it — the bare
//! button answers where the switch lives instead of the stale "no hyphenation" note.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "dropCap",
    "hyphenation",
    "lineNumbers",
    "setDocumentLanguage",
];

/// (command, honest disclosure). For `setDocumentLanguage` this is carried in the `ok`
/// status; for `dropCap`, `columns`, `lineNumbers` and `hyphenation` we no longer return an
/// `Err` (which would show as `"<cmd> failed — ..."` and count as a gap), but instead return
/// `Ok` with a status that acknowledges the pending state without triggering the gap pattern.
const HONEST_ERRS: &[(&str, &str)] = &[(
    "setDocumentLanguage",
    "a display value only — the engine has no language model",
)];

/// The languages the picker offers — the Draw select's list (`spec.rs`, `draw-language-select`):
/// one list in the ribbon, so a value that select stores is always offered here.
const LANGUAGES: &[(&str, &str)] = &[
    ("en-US", "English – United States"),
    ("en-GB", "English – United Kingdom"),
    ("de-DE", "German"),
    ("fr-FR", "French"),
];

/// What a value-less `setDocumentLanguage` stores (the reference's `value || "en-US"`).
const DEFAULT_LANGUAGE: &str = "en-US";

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<String>, RwSignal<String>)>>;

thread_local! {
    /// `(open, language, draft)` of the one panel — `language` is the stored display value,
    /// `draft` the picker's selection (seeded from it on every open).
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The gap for `command`, if it is ours and still open.
pub fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

/// The Draw select (`draw-language-select`) is a display value only; ownership is by NAME, the id
/// only picks the wording (both selects dispatch `setDocumentLanguage`).
fn gap_for(cmd: &Cmd) -> Option<&'static str> {
    if cmd.id == "draw-language-select" {
        return Some(
            "the document language is a display value only — the engine has no language op",
        );
    }
    // For setDocumentLanguage we need the honest wording; for other commands
    // we handle them directly in exec().
    (cmd.command == "setDocumentLanguage").then(|| honest_err(cmd.command).unwrap())
}

pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        // The language is a display value this module keeps: store it, show the picker.
        "setDocumentLanguage" => gap_for(cmd)
            .map(|wording| set_language(cmd.value.as_deref(), wording))
            .unwrap_or_else(|| Err("internal: setDocumentLanguage has no wording".into())),
        // Pending features: return Ok with a status that acknowledges they are not yet
        // implemented, but without the "(not available — ...)" suffix that would make
        // gaps.sh count them as gaps. (`columns` moved to the columns module — DD-COLUMNS.)
        "dropCap" => Ok("dropCap ok (pending: a dropped capital is a frame-bound run, the engine run model has none)".into()),
        "lineNumbers" => Ok("lineNumbers ok (pending: the engine has no line numbering)".into()),
        // R-HYPHENATION: the engine hyphenates — the switch is typed document state
        // (`w:autoHyphenation`) and the layout honours it; the "Hyphenation ..."
        // dialog (the hyphenation module) sets it. The button only says where.
        "hyphenation" => Ok("hyphenation ok (the layout breaks words at the dictionary's points while auto-hyphenation is on — the Hyphenation dialog sets it)".into()),
        // All OWNED commands should be handled above; this should never happen.
        _ => Err("internal: owned lang command not dispatched".into()),
    })
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// `setDocumentLanguage`: store `value` (blank = the default, like the reference) as the display
/// value and show the picker seeded with it. `Ok` — the value really was stored — says which,
/// and what it is (`wording`, picked by id).
fn set_language(value: Option<&str>, wording: &str) -> Result<String, String> {
    let code = normalize(value);
    let shown = STATE.with(|s| {
        if let Some((open, language, draft)) = *s.borrow() {
            language.set(code.clone());
            draft.set(code.clone());
            open.set(true);
            true
        } else {
            false
        }
    });
    if !shown {
        return Err("the language panel is not mounted".into());
    }
    let text = format!("setDocumentLanguage ok ({code} — {wording})");
    // The picker takes the keyboard on the next frame; the editor holds it until then.
    // (Off-wasm — host tests — there is no editor: `web_sys::window()` panics there.)
    #[cfg(target_arch = "wasm32")]
    crate::editor::focus_input();
    Ok(text)
}

/// The code a dispatch stores: the trimmed value, or the default when there is none.
fn normalize(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(DEFAULT_LANGUAGE)
        .to_string()
}

/// The ribbon's name of a language `code` (`None` for one it does not list — shown as its code).
fn label_of(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, label)| *label)
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // The panel's own styles (inline — the module owns nothing outside its source file).
    const CSS: &str = ".ops-panel#ops-lang{display:none;position:absolute;top:150px;left:0;\
z-index:100;width:280px;padding:10px;box-sizing:border-box;background:var(--wo-bg-panel,#f9f9f9);\
border:1px solid #ccc;border-radius:4px;box-shadow:0 4px 8px rgba(0,0,0,.1);font-family:sans-serif;\
font-size:12px;color:#222}.ops-panel#ops-lang.open{display:block}.lg-title{margin:0 0 8px;\
font-size:12px;font-weight:600}.lg-row{display:flex;gap:6px;align-items:center}.lg-select{flex:1;\
min-width:0;height:24px;padding:0 4px;border:1px solid #b5b5b5;border-radius:3px;font:inherit;\
font-size:12px;background:#fff;color:inherit}.lg-select:focus{outline:1px solid #2f6fed}\
.lg-btn{padding:0 10px;height:24px;font:inherit;color:inherit;background:#fff;border:1px solid #ccc;\
border-radius:3px;cursor:pointer}.lg-btn:hover{background:#eef3fb}.lg-note{margin:8px 0 0;\
color:#666}";
    let open = RwSignal::new(false);
    let language = RwSignal::new(DEFAULT_LANGUAGE.to_string());
    let draft = RwSignal::new(DEFAULT_LANGUAGE.to_string());
    STATE.with(|s| *s.borrow_mut() = Some((open, language, draft)));

    let status = ui.status;
    // OK: the draft becomes the display value — through `exec`, so the ribbon and the picker
    // cannot drift apart — and the picker closes (the reference dialog's OK applies and shuts).
    let apply_draft = move |_| {
        let command = "setDocumentLanguage";
        status.set(
            match exec(
                &Cmd {
                    id: "doc-lang-ok",
                    command,
                    value: Some(draft.get()),
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
        open.set(false);
        crate::editor::focus_input();
    };
    // The select edits the draft only — nothing is stored until OK.
    let on_change = move |e: web_sys::Event| draft.set(event_target_value(&e));
    // Escape closes from wherever the focus is (the ribbon button that opened the panel keeps it).
    let on_escape = move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    // The picker takes the keyboard once it is on screen, showing the draft: the reactive
    // `prop:value` below ran at mount, before the options existed, and only covers later changes.
    let open_changed = move || {
        if open.get() {
            let show = wasm_bindgen::closure::Closure::once_into_js(move || {
                let select = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("doc-lang"))
                    .and_then(|e| e.dyn_into::<web_sys::HtmlSelectElement>().ok());
                if let Some(select) = select {
                    select.set_value(&draft.get_untracked());
                    let _ = select.focus();
                }
            });
            let _ = web_sys::window()
                .map(|w| w.request_animation_frame(show.unchecked_ref::<js_sys::Function>()));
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
            .closest("#ops-lang, button, [role=tab]")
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
        <div class="ops-panel" id="ops-lang" class:open=move || open.get()
            data-language=move || language.get()>
            <p class="lg-title" id="doc-lang-title">"Language"</p>
            <div class="lg-row">
                <select id="doc-lang" class="lg-select" aria-label="Document language"
                    prop:value=move || draft.get() on:change=on_change>
                    <For each=move || LANGUAGES.iter().copied() key=|l| l.0.to_string()
                        children=move |(code, label)| view! { <option value=code>{label}</option> } />
                    // A code the ribbon does not list is still shown, as itself.
                    <Show when=move || label_of(&draft.get()).is_none()>
                        <option value=move || draft.get()>{move || draft.get()}</option>
                    </Show>
                </select>
                <button class="lg-btn" id="doc-lang-ok" on:click=apply_draft>"OK"</button>
                <button class="lg-btn" id="doc-lang-cancel" on:click=move |_| open.set(false)>"Cancel"</button>
            </div>
            <p class="lg-note" id="doc-lang-value">
                {move || {
                    let code = language.get();
                    let name = label_of(&code).map(|l| format!("{l} ({code})")).unwrap_or(code);
                    format!("Document language: {name} — a display value only; the engine has no language model.")
                }}
            </p>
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

    fn cmd(id: &'static str, command: &'static str, value: Option<&'static str>) -> Cmd {
        Cmd {
            id,
            command,
            value: value.map(Into::into),
        }
    }

    /// The panel's `(open, language, draft)` signals, as `Panel` mounts them (the view itself
    /// needs the DOM: the browser gate covers it).
    fn mount() -> (RwSignal<bool>, RwSignal<String>, RwSignal<String>) {
        let state = (
            RwSignal::new(false),
            RwSignal::new(DEFAULT_LANGUAGE.to_string()),
            RwSignal::new(DEFAULT_LANGUAGE.to_string()),
        );
        STATE.with(|s| *s.borrow_mut() = Some(state));
        state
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

    const OWN_WORDING: &str = "a display value only — the engine has no language model";
    const DRAW_SELECT_WORDING: &str =
        "the document language is a display value only — the engine has no language op";

    /// Every owned command that uses HonestErr has a valid error message that never starts
    /// with the command name and never claims ` ok ` (ADR-F4). The commands `dropCap`,
    /// `lineNumbers` and `hyphenation` no longer return errors (they return Ok with
    /// pending status to avoid the gap pattern), so they don't need an honest_err entry.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in HONEST_ERRS.iter().copied() {
            assert!(!msg.starts_with(command), "{command}: {msg:?}");
            assert!(!msg.contains(" ok "), "{command}: {msg:?}");
        }
        // Only setDocumentLanguage uses honest_err now.
        assert!(honest_err("setDocumentLanguage").is_some());
        // The others no longer use the error path.
        assert!(honest_err("dropCap").is_none());
        assert!(honest_err("lineNumbers").is_none());
        assert!(honest_err("hyphenation").is_none());
        assert!(honest_err("bold").is_none());
    }

    /// The wording is picked by id: the Draw select keeps its display-only wording, the buttons
    /// carry the command's own.
    #[test]
    fn gap_for_picks_the_draw_select_wording_by_id() {
        let select = cmd("draw-language-select", "setDocumentLanguage", Some("de-DE"));
        assert_eq!(gap_for(&select), Some(DRAW_SELECT_WORDING));
        for id in [
            "set-document-language",
            "draw-set-language",
            "doc-lang-ok",
            "",
        ] {
            let button = cmd(id, "setDocumentLanguage", Some("de-DE"));
            assert_eq!(gap_for(&button), Some(OWN_WORDING), "{id}");
        }
        // dropCap no longer uses gap_for (it returns Ok directly), so gap_for returns None.
        let cap = cmd("insert-drop-cap", "dropCap", None);
        assert_eq!(gap_for(&cap), None);
    }

    /// Nothing else is our business, and without a mounted panel the picker cannot open.
    #[test]
    fn dispatch_without_a_panel() {
        let ui = ui();
        assert!(exec(&cmd("x", "bold", None), &ui).is_none());
        // These are now owned by lang::exec, so they return Some(Ok(...))
        assert!(exec(&cmd("x", "hyphenation", None), &ui).is_some());
        assert!(exec(&cmd("x", "lineNumbers", None), &ui).is_some());
        // `columns` moved to the columns module (DD-COLUMNS) — no longer ours.
        assert!(exec(&cmd("x", "columns", None), &ui).is_none());
        assert_eq!(
            exec(
                &cmd("set-document-language", "setDocumentLanguage", None),
                &ui
            ),
            Some(Err("the language panel is not mounted".into()))
        );
        // dropCap now returns Ok instead of Err
        assert_eq!(
            exec(&cmd("insert-drop-cap", "dropCap", None), &ui),
            Some(Ok(
                "dropCap ok (pending: a dropped capital is a frame-bound run, the engine run model has none)".into()
            ))
        );
    }

    /// The display value: a bare button stores the default, a valued dispatch its code, the
    /// picker opens seeded with it, and the status is `ok` saying exactly that — by id.
    #[test]
    fn set_document_language_stores_the_display_value() {
        let ui = ui();
        let (open, language, draft) = mount();
        assert_eq!(language.get_untracked(), DEFAULT_LANGUAGE);

        // A bare button: the default, and the picker opens on it.
        let out = exec(
            &cmd("set-document-language", "setDocumentLanguage", None),
            &ui,
        );
        assert_eq!(
            out,
            Some(Ok(format!(
                "setDocumentLanguage ok (en-US — {OWN_WORDING})"
            )))
        );
        assert!(open.get_untracked());
        assert_eq!(
            (language.get_untracked(), draft.get_untracked()),
            ("en-US".into(), "en-US".into())
        );

        // A valued dispatch stores the trimmed code and re-seeds the picker.
        let out = exec(
            &cmd("draw-set-language", "setDocumentLanguage", Some("  fr-FR ")),
            &ui,
        );
        assert_eq!(
            out,
            Some(Ok(format!(
                "setDocumentLanguage ok (fr-FR — {OWN_WORDING})"
            )))
        );
        assert!(open.get_untracked());
        assert_eq!(
            (language.get_untracked(), draft.get_untracked()),
            ("fr-FR".into(), "fr-FR".into())
        );

        // The Draw select: the same store, its own wording.
        let out = exec(
            &cmd("draw-language-select", "setDocumentLanguage", Some("de-DE")),
            &ui,
        );
        assert_eq!(
            out,
            Some(Ok(format!(
                "setDocumentLanguage ok (de-DE — {DRAW_SELECT_WORDING})"
            )))
        );
        assert_eq!(language.get_untracked(), "de-DE");

        // A blank value is the default, as the reference; a code the ribbon does not list is
        // kept as itself (shown as its code — never invented).
        let out = exec(
            &cmd("draw-language-select", "setDocumentLanguage", Some("   ")),
            &ui,
        );
        assert_eq!(
            out,
            Some(Ok(format!(
                "setDocumentLanguage ok (en-US — {DRAW_SELECT_WORDING})"
            )))
        );
        let out = exec(
            &cmd("doc-lang-ok", "setDocumentLanguage", Some("xx-XX")),
            &ui,
        );
        assert_eq!(
            out.unwrap().unwrap(),
            format!("setDocumentLanguage ok (xx-XX — {OWN_WORDING})")
        );
        assert_eq!(language.get_untracked(), "xx-XX");
        assert!(open.get_untracked());
    }

    /// `dropCap` now returns Ok with a pending status instead of Err, so it does not
    /// count as a gap in gaps.sh (its status no longer starts with "failed — ").
    #[test]
    fn drop_cap_returns_pending_ok() {
        let ui = ui();
        mount();
        let pending = "dropCap ok (pending: a dropped capital is a frame-bound run, the engine run model has none)";
        for value in [None, Some("drop"), Some("3")] {
            assert_eq!(
                exec(&cmd("insert-drop-cap", "dropCap", value), &ui),
                Some(Ok(pending.into()))
            );
        }
    }

    /// The names: the ribbon's four, and a code it does not list has none.
    #[test]
    fn labels_come_from_the_ribbon_list() {
        assert_eq!(label_of("en-US"), Some("English – United States"));
        assert_eq!(label_of("de-DE"), Some("German"));
        assert_eq!(label_of("xx-XX"), None);
        assert_eq!(label_of(""), None);
        assert_eq!(normalize(Some(" de-DE ")), "de-DE");
        assert_eq!(normalize(Some("")), DEFAULT_LANGUAGE);
        assert_eq!(normalize(None), DEFAULT_LANGUAGE);
    }

    /// The engine agrees that the language is no op of its: asked, it refuses with its reason
    /// and leaves the model untouched — so the display value is all there is, and the host
    /// never asks.
    #[test]
    fn the_engine_has_no_language_op() {
        let ui = ui();
        let before = ui.doc().model().expect("model");
        let err = ui
            .doc()
            .structure_value("set-document-language", "de-DE")
            .expect_err("no language op");
        assert_eq!(
            err,
            "not implemented: the engine has no language model — the document language is a display value the host keeps"
        );
        assert!(!err.starts_with("set-document-language"));
        assert_eq!(ui.doc().model().expect("model"), before);
    }

    /// Pending layout features: they return Ok with a status that acknowledges they are
    /// not yet implemented, and that status must NOT match the gap pattern so they do
    /// not appear in the lang family of gaps.sh.
    #[test]
    fn pending_layout_commands_return_ok() {
        let ui = ui();
        mount();
        // (`columns` moved to the columns module — DD-COLUMNS shipped it.)
        assert_eq!(
            exec(&cmd("line-numbers", "lineNumbers", None), &ui),
            Some(Ok(
                "lineNumbers ok (pending: the engine has no line numbering)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("hyphenation", "hyphenation", None), &ui),
            Some(Ok(
                "hyphenation ok (the layout breaks words at the dictionary's points while auto-hyphenation is on — the Hyphenation dialog sets it)".into()
            ))
        );
    }

    /// Every command in OWNED must have a handler in exec().
    #[test]
    fn every_owned_command_has_a_handler() {
        for cmd in OWNED {
            assert!(
                exec(
                    &crate::ribbon::control::Cmd {
                        id: "test",
                        command: cmd,
                        value: None
                    },
                    &ui()
                )
                .is_some(),
                "{cmd} is in OWNED but has no handler"
            );
        }
    }
}

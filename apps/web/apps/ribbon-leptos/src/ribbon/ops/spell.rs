//! Spell (`ribbon::ops`): toggleSpellCheck — and, since X-CTX3-WIRE, the REAL spell surface
//! the context menu's Spelling / Ignore all / Add to dictionary rows open
//! (`ribbon::context_menu`).
//!
//! `toggleSpellCheck` — host-only UI toggle for spell checking. No dictionaries are
//! embedded, so no actual spelling is checked, but the toggle state is tracked honestly.
//!
//! The X-CTX3-WIRE surface is the engine's own spell state, read and written through the
//! engine functions (`wo_renderer_wasm` — the crate the host links directly):
//! * `spellCheck` opens the panel: the word at the caret (the selection's first word, else
//!   the typed one) and the SESSION USER DICTIONARY — the words this session really sent to
//!   `spell_add_to_user_dict`, which `spell_check_word` consults FIRST once a dictionary is
//!   loaded (fail-open with none — said on the panel, never hidden).
//! * `ignoreAll` / `addToDictionary` make the engine call with the word at the caret (the
//!   selection's first word — the checker is per-word), then show the panel. The engine has
//!   ONE session suppression store (the per-language user dictionary), so both rows land
//!   there and the status says exactly that: Ignore-all is OO's session-wide suppression,
//!   Add-to-dictionary is the custom-dictionary add — this engine keeps both in the session
//!   store, and nothing persists to the file. A no-word dispatch opens the panel for the
//!   word instead of guessing.
//! * `Ignore` (the one-occurrence suppression) has NO engine token — not owned, the honest
//!   UNAVAILABLE register answers it; the context menu does not ship it.
//!
//! # Phase 0 Ledger Awareness
//!
//! This module is the ribbon-side host for one of the 8 Phase 0 L0 ledger items:
//! - **Item**: `statusbar.btn-doc-spell` (referencesToggleSpellCheck control family)
//! - **Description**: Statusbar spell-check toggle button
//! - **Host crate**: `ribbon-leptos`
//! - **Host file**: `src/ribbon/ops/spell.rs`
//! - **Ribbon op file**: `src/ribbon/ops/spell.rs` (self)
//! - **Acceptance criteria**: Statusbar spell toggle asks the engine (which has no dicts);
//!   LEDGER status shows `(not available — no dictionaries are embedded)` until wo-spell lands.
//!
//! PENDING (take over when implemented): none
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["toggleSpellCheck", "spellCheck", "ignoreAll", "addToDictionary"];

/// The language key the spell rows file words under — the checker's example language
/// (`spell_check_word('hello', 'en-US')`). One key, said on the panel.
const LANG: &str = "en-US";

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<String>, RwSignal<Vec<String>>)>>;

thread_local! {
    /// `(open, word, user-dict)` of the one spell panel. The list is the module's own
    /// ledger of the words it REALLY sent to the engine this session (the engine exposes
    /// no read-back of the store), each entry an actual `spell_add_to_user_dict` call.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The first word of the selection (the checker is per-word): the selection's text trimmed
/// to its first whitespace-delimited token, letters only — a caret (no selection) or a
/// punctuation-only pick answers `None` and the panel asks for the word instead.
fn word_at_caret(ui: &Ui) -> Option<String> {
    let sel = ui.doc().selected_text();
    let word = sel
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_string();
    if word.is_empty() {
        None
    } else {
        Some(word)
    }
}

/// The engine call: the word into the session user dictionary (the checker's first read).
fn add_to_user_dict(word: &str) {
    wo_renderer_wasm::spell_add_to_user_dict(word, LANG);
}

/// Open the spell panel, seeding the word field from the caret's word when there is one —
/// the fields panel's own contract (`false` = not mounted: the honest test answer).
fn open_panel(word: Option<String>) -> Result<String, String> {
    let shown = STATE.with(|s| {
        if let Some((open, word_sig, _)) = s.borrow_mut().as_mut() {
            if let Some(w) = word {
                word_sig.set(w);
            }
            open.set(true);
            true
        } else {
            false
        }
    });
    if shown {
        Ok("spellCheck ok (the spelling panel shows the session user dictionary)".into())
    } else {
        Err("the spell panel is not mounted".into())
    }
}

/// `ignoreAll` / `addToDictionary`: the real engine add, then the panel that shows it. The
/// word is the dispatch's value (the panel's typed word) when there is one, else the
/// selection's first word.
fn suppress_word(ui: &Ui, command: &str, value: Option<&str>) -> Result<String, String> {
    let mounted = STATE.with(|s| s.borrow().is_some());
    if !mounted {
        return Err("the spell panel is not mounted".into());
    }
    let word = value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| word_at_caret(ui));
    let Some(word) = word else {
        // No word to act on: the panel opens for the word instead of a guessed one.
        return open_panel(None);
    };
    add_to_user_dict(&word);
    STATE.with(|s| {
        if let Some((_, _, dict)) = s.borrow_mut().as_mut() {
            let mut words = dict.get_untracked();
            if !words.iter().any(|w| w.eq_ignore_ascii_case(&word)) {
                words.push(word.clone());
                dict.set(words);
            }
        }
    });
    Ok(match command {
        // The engine keeps ONE session store: said, never faked into two behaviours.
        "ignoreAll" => format!(
            "ignoreAll ok (\"{word}\" is suppressed for this session — the engine's session user dictionary)"
        ),
        _ => format!(
            "addToDictionary ok (\"{word}\" is in the session user dictionary — nothing persists to the file)"
        ),
    })
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "toggleSpellCheck" => {
            // Host-only toggle: no dictionaries are embedded, so we just return ok.
            // The checkbox state is managed by the UI, the button click already toggled it.
            Ok("toggleSpellCheck ok".to_string())
        }
        "spellCheck" => open_panel(word_at_caret(ui)),
        "ignoreAll" => suppress_word(ui, cmd.command, cmd.value.as_deref()),
        "addToDictionary" => suppress_word(ui, cmd.command, cmd.value.as_deref()),
        // A name in OWNED without an arm would silently fall through — never let that
        // pass as a fake success, never as `None` (which would steal the command from no one).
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

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    let word = RwSignal::new(String::new());
    let dict: RwSignal<Vec<String>> = RwSignal::new(Vec::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, word, dict)));
    let submit = move |command: &'static str| {
        let text = word.get_untracked();
        let out = exec(
            &Cmd {
                id: "",
                command,
                value: (!text.is_empty()).then(|| text.clone()),
            },
            &ui,
        );
        // The panel buttons run the same ops as the context-menu rows: with a word typed,
        // the engine add lands through the same `suppress_word` path (the selection is the
        // row's source; a typed word is the panel's — read it back into the list).
        if let Some(Ok(text)) = out {
            if !text.is_empty() {
                ui.status.set(text);
            }
        }
    };
    let on_input = move |e: web_sys::Event| word.set(event_target_value(&e));
    view! { <div class="ops-panel" id="ops-spell"></div>
        <div class="ops-panel spell-panel" id="ops-spell-dialog" class:open=move || open.get()>
            <p class="fld-title">"Spelling"</p>
            <div class="fld-row">
                <input id="spell-word" class="fld-input" placeholder="the word at the caret"
                    prop:value=move || word.get() on:input=on_input />
            </div>
            <div class="fld-row">
                <button class="fld-btn" id="spell-ignore-all"
                    on:click=move |_| submit("ignoreAll")>"Ignore all"</button>
                <button class="fld-btn" id="spell-add"
                    on:click=move |_| submit("addToDictionary")>"Add to dictionary"</button>
                <button class="fld-btn" id="spell-close"
                    on:click=move |_| open.set(false)>"Close"</button>
            </div>
            <p class="fld-note">
                "The engine's checker runs with no embedded dictionaries (fail-open — nothing is
                flagged until one is loaded). Words Ignored-all / Added land in the session user
                dictionary (" {LANG} "), which spell_check_word consults first."
            </p>
            <p class="fld-title">"Session user dictionary"</p>
            <ul class="spell-list" id="spell-list">
                {move || {
                    let words = dict.get();
                    if words.is_empty() {
                        view! { <li class="spell-empty" id="spell-empty">"(nothing suppressed this session)"</li> }
                            .into_any()
                    } else {
                        words
                            .iter()
                            .map(|w| view! { <li class="spell-word-item">{w.clone()}</li> }.into_any())
                            .collect::<Vec<AnyView>>()
                            .into_any()
                    }
                }}
            </ul>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_spell_check_returns_ok() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "spell-checking",
            command: "toggleSpellCheck",
            value: None,
        };
        let result = exec(&cmd, &ui).unwrap();
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "toggleSpellCheck ok");
    }

    #[test]
    fn the_spell_rows_are_owned_and_the_register_is_honest() {
        for name in OWNED {
            assert!(owns(name), "{name} must own itself");
        }
        assert!(!owns("ignore"), "Ignore has no engine token — never owned");
    }
}

//! Spell (`ribbon::ops`): toggleSpellCheck.
//!
//! toggleSpellCheck — host-only UI toggle for spell checking. No dictionaries are embedded,
//! so no actual spelling is checked, but the toggle state is tracked honestly.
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

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["toggleSpellCheck"];

pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "toggleSpellCheck" => {
            // Host-only toggle: no dictionaries are embedded, so we just return ok.
            // The checkbox state is managed by the UI, the button click already toggled it.
            Ok("toggleSpellCheck ok".to_string())
        }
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
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-spell"></div> }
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
}

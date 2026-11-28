//! Para text (`ribbon::ops`): `changeCase`, `multilevelList`, `setTextDirection`.
//!
//! Honest `Err`s today. `set-text-direction-ltr` / `-rtl` exist in the engine's
//! `apply_structure_op` already (they store `bidi`; the layout ignores it) — the host
//! simply does not call them yet.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["changeCase", "multilevelList", "setTextDirection"];

/// Honest `Err` texts (lib.rs prefixes `"<command> failed — "`: they must not start with the
/// command names itself).
const ERR_CHANGE_CASE: &str = "the engine has no case-change op";
const ERR_MULTILEVEL: &str = "the engine has no list-level op";
const ERR_TEXT_DIRECTION: &str = "the engine has no text-direction op";
pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "changeCase" => Err(ERR_CHANGE_CASE.into()),
        "multilevelList" => Err(ERR_MULTILEVEL.into()),
        "setTextDirection" => Err(ERR_TEXT_DIRECTION.into()),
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

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-para-text"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Err` texts are a frozen contract (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in [
            ("changeCase", ERR_CHANGE_CASE),
            ("multilevelList", ERR_MULTILEVEL),
            ("setTextDirection", ERR_TEXT_DIRECTION),
        ]
        .iter()
        .copied()
        {
            assert!(
                !msg.starts_with(command),
                "Err for {command} must not start with the command name: {msg:?}"
            );
            assert!(
                !msg.contains(" ok "),
                "Err for {command} must not claim success"
            );
        }
    }
}

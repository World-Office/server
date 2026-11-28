//! Multipage (`ribbon::ops`): `multiplePages`, `toggleMultiplePages`.
//!
//! Honest `Err` today: the editor lays its pages out in one column. The module exists so
//! the task that builds the grid owns ONE file (ADR-F3: ownership by command name).
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["multiplePages", "toggleMultiplePages"];

/// Honest `Err` texts (lib.rs prefixes `"<command> failed — "`: they must not start with the
/// command names itself).
const ERR_MULTIPLE_PAGES: &str = "pages are shown in one column — no multi-page grid yet";
pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "multiplePages" | "toggleMultiplePages" => Err(ERR_MULTIPLE_PAGES.into()),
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
    view! { <div class="ops-panel" id="ops-multipage"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Err` texts are a frozen contract (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in [
            ("multiplePages", ERR_MULTIPLE_PAGES),
            ("toggleMultiplePages", ERR_MULTIPLE_PAGES),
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

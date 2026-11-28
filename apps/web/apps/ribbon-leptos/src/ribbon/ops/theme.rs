//! Theme (`ribbon::ops`): `interfaceTheme`.
//!
//! Honest `Err` today. The Select sends `office` / `classic` / `dark` / `contrast` as the
//! value; nothing reads it yet.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["interfaceTheme"];

/// Honest `Err` text (lib.rs prefixes `"<command> failed — "`: it must not start with the
/// command name itself).
const ERR_THEMES: &str = "interface themes are not available yet";
pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "interfaceTheme" => Err(ERR_THEMES.into()),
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
    view! { <div class="ops-panel" id="ops-theme"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Err` texts are a frozen contract (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in [("interfaceTheme", ERR_THEMES)].iter().copied() {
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

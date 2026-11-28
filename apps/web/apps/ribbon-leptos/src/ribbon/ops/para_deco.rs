//! Para deco (`ribbon::ops`): `shading`, `borders`.
//!
//! Honest `Err`s today: the model (`DocxParagraphProperties::{shading, borders}`) has both,
//! the engine's format keys and painter have neither.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["shading", "borders"];

/// Honest `Err` texts (lib.rs prefixes `"<command> failed — "`: they must not start with the
/// command names itself).
const ERR_SHADING: &str = "the engine has no shading op";
const ERR_BORDERS: &str = "the engine has no borders op";
pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "shading" => Err(ERR_SHADING.into()),
        "borders" => Err(ERR_BORDERS.into()),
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
    view! { <div class="ops-panel" id="ops-para-deco"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Err` texts are a frozen contract (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in [("shading", ERR_SHADING), ("borders", ERR_BORDERS)]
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

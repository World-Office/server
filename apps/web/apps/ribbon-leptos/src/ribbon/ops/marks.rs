//! Marks (`ribbon::ops`): `toggleNonprinting` — Home > Paragraph > Show/Hide ¶.
//!
//! The flag lives in the engine (`wo_renderer_wasm::set_show_marks`): the painter adds grey
//! overlays on the next render, so nothing in the model changes. This module keeps the state in
//! a thread-local so the ribbon's bare button flips it, a valued dispatch (`"true"` / `"false"`)
//! sets it, and either way the page is re-laid out and repainted.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::Cell;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["toggleNonprinting"];

thread_local! {
    /// Whether the marks are shown — the host's mirror of the engine flag.
    static ON: Cell<bool> = const { Cell::new(false) };
}

/// Are the marks shown?
pub fn shown() -> bool {
    ON.with(Cell::get)
}

/// The state a dispatch asks for: a value sets it (`"true"` / `"false"`, anything else is a
/// refusal), no value flips it.
fn wanted(value: Option<&str>, current: bool) -> Result<bool, String> {
    match value {
        None => Ok(!current),
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(other) => Err(format!("unknown nonprinting state `{other}`")),
    }
}

/// The `#status` text of a state (ADR-F4: the command, `ok`, and what really happened).
fn status(on: bool) -> String {
    format!(
        "toggleNonprinting ok ({})",
        if on { "shown" } else { "hidden" }
    )
}

/// Set the engine flag, repaint the live layout, remember the state. `exec`'s only path.
fn set(ui: &Ui, on: bool) -> Result<String, String> {
    wo_renderer_wasm::set_show_marks(on);
    let layout = ui.doc().relayout()?;
    ui.refresh(&layout);
    crate::editor::focus_input();
    ON.with(|c| c.set(on));
    Ok(status(on))
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "toggleNonprinting" => wanted(cmd.value.as_deref(), shown()).and_then(|on| set(ui, on)),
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

/// No panel: the ribbon button is the whole UI. (`ops/mod.rs` mounts every module's `Panel`.)
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-marks"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value sets the state, no value flips it, and anything but `true` / `false` is refused
    /// before the engine — without claiming success.
    #[test]
    fn a_value_sets_the_state_and_no_value_flips_it() {
        assert_eq!(wanted(None, false), Ok(true));
        assert_eq!(wanted(None, true), Ok(false));
        assert_eq!(wanted(Some("true"), false), Ok(true));
        assert_eq!(wanted(Some("false"), true), Ok(false));
        for odd in ["maybe", "True", ""] {
            let err = wanted(Some(odd), false).expect_err("refused");
            assert!(!err.starts_with("toggleNonprinting"), "{err:?}");
            assert!(!err.contains(" ok "), "{err:?}");
            assert!(err.contains('`'), "{err:?}");
        }
    }

    /// The status texts are a frozen contract (ADR-F4): the command, `ok`, and the state.
    #[test]
    fn status_texts_are_frozen() {
        assert_eq!(status(true), "toggleNonprinting ok (shown)");
        assert_eq!(status(false), "toggleNonprinting ok (hidden)");
    }

    /// Commands that are not ours are none of our business; the state starts hidden.
    #[test]
    fn other_commands_pass_through() {
        assert!(!owns("bold"));
        assert!(owns("toggleNonprinting"));
        assert!(!shown());
    }
}

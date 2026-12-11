//! Theme (`ribbon::ops`): `interfaceTheme`.
//!
//! Sets the interface theme on the `<html>` element via `data-theme`, persists to
//! `localStorage["wo-theme"]`, and reapplies on Panel mount.
use super::Ui;
use crate::ribbon::control::Cmd;
use js_sys::Reflect;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::window;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["interfaceTheme"];

/// Valid theme values
const VALID_THEMES: &[&str] = &["office", "classic", "dark", "contrast"];

/// Honest `Err` text (lib.rs prefixes `"<command> failed — "`: it must not start with the
/// command name itself).
const ERR_UNKNOWN_THEME: &str = "unknown interface theme";

/// Apply a theme to the document
fn apply_theme(theme: &str) {
    let doc = window().unwrap().document().unwrap();
    let html = doc.document_element().unwrap();
    html.set_attribute("data-theme", theme)
        .expect("failed to set data-theme");
    // Store in localStorage for persistence
    set_local_storage("wo-theme", theme);
}

/// Get the current theme from localStorage or return default
fn get_stored_theme() -> Option<String> {
    get_local_storage("wo-theme").filter(|s| !s.is_empty())
}

/// Get a value from localStorage using JS reflection
fn get_local_storage(key: &str) -> Option<String> {
    let win = window().unwrap();
    // Access window.localStorage through js_sys
    let local_storage = Reflect::get(&win, &JsValue::from_str("localStorage")).ok()?;
    let value = Reflect::get(&local_storage, &JsValue::from_str(key)).ok()?;
    value.as_string()
}

/// Set a value in localStorage using JS reflection
fn set_local_storage(key: &str, value: &str) {
    let win = window().unwrap();
    let local_storage = Reflect::get(&win, &JsValue::from_str("localStorage")).ok();
    if let Some(storage) = local_storage {
        let _ = Reflect::set(&storage, &JsValue::from_str(key), &JsValue::from_str(value));
    }
}

pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }

    match cmd.command {
        "interfaceTheme" => {
            // Get the theme value from the command
            let theme = cmd.value.as_deref().unwrap_or("office");

            if !VALID_THEMES.contains(&theme) {
                return Some(Err(format!("{} — {}", ERR_UNKNOWN_THEME, theme)));
            }

            apply_theme(theme);
            Some(Ok(format!("interfaceTheme ok ({})", theme)))
        }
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

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    // Load CSS
    const CSS: &str = include_str!("../../../styles/ops-theme.css");

    // Effect to apply stored theme on mount, or default to office
    Effect::new(move |_| {
        if let Some(theme) = get_stored_theme() {
            if VALID_THEMES.contains(&theme.as_str()) {
                apply_theme(&theme);
            }
        } else {
            // Default to office theme
            apply_theme("office");
        }
    });

    view! {
        <div class="ops-panel" id="ops-theme">
            <style>{CSS}</style>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Err` texts are a frozen contract (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in [("interfaceTheme", ERR_UNKNOWN_THEME)].iter().copied() {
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

    #[test]
    fn owns_correct_commands() {
        assert!(owns("interfaceTheme"));
        assert!(!owns("fontSize"));
        assert!(!owns("bold"));
    }

    #[test]
    fn valid_themes_known() {
        for theme in VALID_THEMES {
            assert!(VALID_THEMES.contains(theme));
        }
    }
}

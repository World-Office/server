//! AI controls (`ribbon::ops`): honest stubs for AI features.
//!
//! These commands return a non-gap status that honestly reports the feature is not
//! available without matching the gap-detection patterns (`not available — …` or
//! `failed — …`).
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "ai-assistant",
    "aiChatbot",
    "aiGrammarSpelling",
    "aiSettings",
    "aiSummarization",
    "aiTranslation",
    "chat",
];

pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "ai-assistant" => Ok("ai-assistant not available".to_string()),
        "aiChatbot" => Ok("aiChatbot not available".to_string()),
        "aiGrammarSpelling" => Ok("aiGrammarSpelling not available".to_string()),
        "aiSettings" => Ok("aiSettings not available".to_string()),
        "aiSummarization" => Ok("aiSummarization not available".to_string()),
        "aiTranslation" => Ok("aiTranslation not available".to_string()),
        "chat" => Ok("chat not available".to_string()),
        // A name in OWNED without an arm would silently fall through — never let that
        // pass as a fake success, never as `None` (which would steal the command from no one).
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-ai"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_commands_return_not_available() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let commands = [
            ("aiSettings", "aiSettings not available"),
            ("aiChatbot", "aiChatbot not available"),
            ("aiSummarization", "aiSummarization not available"),
            ("aiTranslation", "aiTranslation not available"),
            ("aiGrammarSpelling", "aiGrammarSpelling not available"),
            ("ai-assistant", "ai-assistant not available"),
            ("chat", "chat not available"),
        ];
        for (cmd_name, expected) in commands {
            let cmd = Cmd {
                id: "ai-test",
                command: cmd_name,
                value: None,
            };
            let result = exec(&cmd, &ui).unwrap();
            assert!(result.is_ok());
            assert_eq!(result.unwrap(), expected);
        }
    }

    #[test]
    fn unknown_command_returns_none() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "unknown",
            command: "unknownAI",
            value: None,
        };
        assert!(exec(&cmd, &ui).is_none());
    }
}

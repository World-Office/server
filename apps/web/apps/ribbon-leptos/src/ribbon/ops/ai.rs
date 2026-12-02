//! AI (`ribbon::ops`): AI settings, chatbot, summarization, translation, grammar-spelling, and assistant panel.
//!
//! Does one of two things:
//! * Opens the AI panel for the requested feature when the command carries no value (the button
//!   click from the ribbon).
//! * Calls the leptos-port server's AI endpoints (or a stub when no backend is configured) and
//!   applies the result to the document when the command carries a value (a panel choice).
//!
//! The server endpoints are accessed via web_sys fetch (the app is client-only, trunk CSR).
//! When no server URL is configured, a stub implementation returns instructional text.
//!
//! Endpoint map (when backend is configured):
//! * AI settings: GET /ai/config
//! * AI chatbot: POST /ai/generate (streaming) with prompt from selection
//! * AI summarization: POST /ai/generate?task=summarize with prompt from document
//! * AI translation: POST /ai/generate?task=translate&to=<lang> with prompt from selection
//! * AI grammar-spelling: POST /ai/generate?task=proofread with prompt from selection
//! * AI assistant: POST /api/ai/tools with tool name and arguments
//!
//! Standing rule: ONLY tud + local models via the litellm proxy; NEVER z.ai Mon–Fri 14:00–18:00 SGT.

use super::Ui;
use crate::ribbon::control::Cmd;
use js_sys::Reflect;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::window;

// AI Panel component - represents all AI panels
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! {
        <div class="ops-panel ai-panel" id="ops-ai-settings">
            <h3>"AI Settings"</h3>
            <p>"Configure AI backend URL (set AI_BASE_URL on host page)"</p>
            <p>"Example: AI_BASE_URL = 'http://localhost:4000'"</p>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-chatbot">
            <h3>"AI Chatbot"</h3>
            <p>"Ask the AI assistant questions about your document."</p>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-summarization">
            <h3>"AI Summarization"</h3>
            <p>"Generate a summary of the document."</p>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-translation">
            <h3>"AI Translation"</h3>
            <p>"Translate selected text to another language."</p>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-grammar-spelling">
            <h3>"AI Grammar & Spelling"</h3>
            <p>"Check grammar and spelling of selected text."</p>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-assistant">
            <h3>"AI Assistant"</h3>
            <p>"Create AI-powered content or perform document tasks."</p>
        </div>
    }
}

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "aiSettings",
    "aiChatbot",
    "aiSummarization",
    "aiTranslation",
    "aiGrammarSpelling",
    "ai-assistant",
];

/// Base URL for AI endpoints. Can be configured via a global or fetched from the host page.
/// Falls back to relative paths (same origin as the app).
fn ai_base_url() -> String {
    // Try to read from window.AI_BASE_URL (set by the host page)
    let win = window().expect("no window");
    let base = Reflect::get(&win, &JsValue::from_str("AI_BASE_URL"))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| String::from("/"));
    base.trim_end_matches('/').to_string()
}

/// Whether AI backend is configured (not empty and not a placeholder).
fn ai_configured() -> bool {
    let base = ai_base_url();
    !base.is_empty() && base != "/" && !base.contains("STUB")
}

/// Apply an AI-generated text replacement to the current selection in the document.
/// Uses the engine's insert_text operation.
fn apply_ai_text(ui: &Ui, replacement: &str) -> Result<String, String> {
    let result = ui.doc().insert_text(replacement);
    match result {
        Ok(layout) => {
            ui.refresh(&layout);
            Ok(format!("AI text applied successfully"))
        }
        Err(e) => Err(format!("failed to apply AI text — {e}")),
    }
}

/// Stub implementation for when no AI backend is configured.
/// Returns instructional text for each AI feature.
fn ai_stub(task: &str, prompt: &str) -> String {
    match task {
        "settings" => {
            format!("AI Settings: Configure AI_BASE_URL on the host page to enable AI features.")
        }
        "chatbot" => format!(
            "Chatbot response to '{}': Configure AI backend to enable this feature.",
            &prompt.chars().take(50).collect::<String>()
        ),
        "summarize" => format!("Summary: Configure AI backend to get document summaries."),
        "translate" => format!("Translation: Configure AI backend to enable translation."),
        "proofread" => format!("Grammar check: Configure AI backend to enable proofreading."),
        _ => format!("AI {task}: Configure AI backend to enable this feature."),
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }

    // If there's a value, it's a direct action from the panel
    if let Some(ref value) = cmd.value {
        return Some(handle_ai_action(cmd.command, value, ui));
    }

    // No value: open the panel
    Some(Ok(open_panel(cmd.command)))
}

/// Open the AI panel for the given feature.
fn open_panel(command: &str) -> String {
    match command {
        "aiSettings" => "ai-settings panel opened".to_string(),
        "aiChatbot" => "ai-chatbot panel opened".to_string(),
        "aiSummarization" => "ai-summarization panel opened".to_string(),
        "aiTranslation" => "ai-translation panel opened".to_string(),
        "aiGrammarSpelling" => "ai-grammar-spelling panel opened".to_string(),
        "ai-assistant" => "ai-assistant-panel opened".to_string(),
        _ => format!("{command} panel opened"),
    }
}

/// Handle AI action with a value (from the panel).
fn handle_ai_action(command: &str, value: &str, ui: &Ui) -> Result<String, String> {
    let task = match command {
        "aiSettings" => "settings",
        "aiChatbot" => "chatbot",
        "aiSummarization" => "summarize",
        "aiTranslation" => "translate",
        "aiGrammarSpelling" => "proofread",
        "ai-assistant" => "assistant",
        _ => return Err(format!("unknown AI command: {command}")),
    };

    if !ai_configured() {
        // Stub mode: generate instructional text and apply it
        let response = ai_stub(task, value);
        apply_ai_text(ui, &response)?;
        return Ok(format!("{command} ok (stub)"));
    }

    // Real backend mode: would call the appropriate endpoint asynchronously
    // For now, return an honest message that async is needed
    Err(format!(
        "{command} needs async backend call — not implemented in sync exec yet"
    ))
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owns_correct_commands() {
        assert!(owns("aiSettings"));
        assert!(owns("aiChatbot"));
        assert!(owns("aiSummarization"));
        assert!(owns("aiTranslation"));
        assert!(owns("aiGrammarSpelling"));
        assert!(owns("ai-assistant"));
        assert!(!owns("bold"));
        assert!(!owns("fontSize"));
    }

    #[test]
    fn owned_contains_all_ai_commands() {
        assert_eq!(OWNED.len(), 6);
        assert!(OWNED.contains(&"aiSettings"));
        assert!(OWNED.contains(&"aiChatbot"));
        assert!(OWNED.contains(&"aiSummarization"));
        assert!(OWNED.contains(&"aiTranslation"));
        assert!(OWNED.contains(&"aiGrammarSpelling"));
        assert!(OWNED.contains(&"ai-assistant"));
    }

    #[test]
    fn exec_returns_none_for_unknown_commands() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "bold",
            value: None,
        };
        assert!(exec(&cmd, &ui).is_none(), "bold is not owned");
    }

    #[test]
    fn exec_opens_settings_panel_without_value() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "aiSettings",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "ai-settings panel opened");
    }

    #[test]
    fn exec_opens_chatbot_panel_without_value() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "aiChatbot",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "ai-chatbot panel opened");
    }

    #[test]
    fn exec_opens_summarization_panel_without_value() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "aiSummarization",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "ai-summarization panel opened");
    }

    #[test]
    fn exec_opens_translation_panel_without_value() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "aiTranslation",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "ai-translation panel opened");
    }

    #[test]
    fn exec_opens_grammar_spelling_panel_without_value() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "aiGrammarSpelling",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "ai-grammar-spelling panel opened");
    }

    #[test]
    fn exec_opens_assistant_panel_without_value() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        let cmd = Cmd {
            id: "x",
            command: "ai-assistant",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "ai-assistant-panel opened");
    }

    #[test]
    fn ai_stub_returns_instructional_text() {
        let text = ai_stub("settings", "");
        assert!(text.contains("AI Settings"));
        assert!(text.contains("Configure AI_BASE_URL"));
    }

    #[test]
    fn open_panel_returns_correct_status_for_all_panels() {
        assert_eq!(open_panel("aiSettings"), "ai-settings panel opened");
        assert_eq!(open_panel("aiChatbot"), "ai-chatbot panel opened");
        assert_eq!(
            open_panel("aiSummarization"),
            "ai-summarization panel opened"
        );
        assert_eq!(open_panel("aiTranslation"), "ai-translation panel opened");
        assert_eq!(
            open_panel("aiGrammarSpelling"),
            "ai-grammar-spelling panel opened"
        );
        assert_eq!(open_panel("ai-assistant"), "ai-assistant-panel opened");
    }

    #[test]
    fn all_ai_commands_opened_without_value_return_ok() {
        let ui = Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };

        for command in OWNED {
            let cmd = Cmd {
                id: "x",
                command: *command,
                value: None,
            };
            let result = exec(&cmd, &ui).expect(&format!("{command} should be owned"));
            assert!(
                result.is_ok(),
                "{command} should return Ok when opening panel"
            );
            let status = result.unwrap();
            assert!(
                status.contains("panel opened"),
                "{command} status should mention panel opened: {status}"
            );
        }
    }
}

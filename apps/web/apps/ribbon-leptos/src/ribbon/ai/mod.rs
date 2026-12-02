//! AI panel components for the ribbon.
//!
//! Each AI feature has its own panel component that can be opened from the ribbon.

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

mod settings;
mod chatbot;
mod summarization;
mod translation;
mod grammar_spelling;
mod assistant;

pub use settings::AiSettingsPanel;
pub use chatbot::AiChatbotPanel;
pub use summarization::AiSummarizationPanel;
pub use translation::AiTranslationPanel;
pub use grammar_spelling::AiGrammarSpellingPanel;
pub use assistant::AiAssistantPanel;

/// The main AI panel that renders all AI sub-panels.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    view! {
        <settings::AiSettingsPanel ui/>
        <chatbot::AiChatbotPanel ui/>
        <summarization::AiSummarizationPanel ui/>
        <translation::AiTranslationPanel ui/>
        <grammar_spelling::AiGrammarSpellingPanel ui/>
        <assistant::AiAssistantPanel ui/>
    }
}

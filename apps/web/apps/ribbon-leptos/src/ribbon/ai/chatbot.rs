//! AI Chatbot panel

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

/// AI Chatbot panel component
#[component]
pub fn AiChatbotPanel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    view! {
        <div class="ops-panel ai-panel" id="ops-ai-chatbot">
            <h3>"AI Chatbot"</h3>
            <p>"Ask the AI assistant questions about your document."</</p>
        </div>
    }
}

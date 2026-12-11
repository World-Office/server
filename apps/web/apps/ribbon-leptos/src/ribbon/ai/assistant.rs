//! AI Assistant panel

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

/// AI Assistant panel component
#[component]
pub fn AiAssistantPanel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    view! {
        <div class="ops-panel ai-panel" id="ops-ai-assistant">
            <h3>"AI Assistant"</h3>
            <p>"Create AI-powered content or perform document tasks."</</p>
        </div>
    }
}

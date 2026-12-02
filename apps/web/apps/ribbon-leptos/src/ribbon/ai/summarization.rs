//! AI Summarization panel

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

/// AI Summarization panel component
#[component]
pub fn AiSummarizationPanel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    view! {
        <div class="ops-panel ai-panel" id="ops-ai-summarization">
            <h3>"AI Summarization"</h3>
            <p>"Generate a summary of the document."</</p>
        </div>
    }
}

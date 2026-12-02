//! AI Translation panel

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

/// AI Translation panel component
#[component]
pub fn AiTranslationPanel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    view! {
        <div class="ops-panel ai-panel" id="ops-ai-translation">
            <h3>"AI Translation"</h3>
            <p>"Translate selected text to another language."</</p>
        </div>
    }
}

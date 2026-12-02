//! AI Grammar and Spelling panel

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

/// AI Grammar and Spelling panel component
#[component]
pub fn AiGrammarSpellingPanel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    view! {
        <div class="ops-panel ai-panel" id="ops-ai-grammar-spelling">
            <h3>"AI Grammar & Spelling"</h3>
            <p>"Check grammar and spelling of selected text."</</p>
        </div>
    }
}

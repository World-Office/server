//! AI Settings panel

use crate::ribbon::ops::Ui;
use leptos::prelude::*;

/// AI Settings panel component
#[component]
pub fn AiSettingsPanel(ui: Ui) -> impl IntoView {
    let _ = &ui;

    view! {
        <div class="ops-panel ai-panel" id="ops-ai-settings">
            <h3>"AI Settings"</h3>
            <p>"Configure AI backend URL (set AI_BASE_URL on host page)"</</p>
            <p>"Example: AI_BASE_URL = 'http://localhost:4000'"</p>
        </div>
    }
}

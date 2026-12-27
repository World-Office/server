//! AI (`ribbon::ops`): AI settings, chatbot, summarization, translation, grammar-spelling, and assistant panel.
//!
//! Does one of two things:
//! * Opens the AI panel for the requested feature when the command carries no value (the button
//!   click from the ribbon). The panel holds a real prompt input whose Run button re-dispatches
//!   the same command WITH a value.
//! * Calls the leptos-port server's AI endpoints and applies the returned markdown to the
//!   document when the command carries a value.
//!
//! The server endpoints are accessed via web_sys fetch (the app is client-only, trunk CSR).
//! `window.AI_BASE_URL` defaults to the same origin (index.html): "unset" therefore means the
//! origin serving the app must answer `POST /ai/generate` itself (the docserver does). When it
//! does not (404) or is unreachable, the value path answers honestly
//! "AI not wired — …" and NEVER mutates the document — no fake successes.
//! When no backend is configured at all (native hosts: no window), the value path answers
//! honestly "AI not wired" instead of faking a success or mutating the document.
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
//!
//! SUPERSEDED — tf/AI-HOST-CLIENT (e30b4dcc, +362 lines here) never merged and is fully
//! superseded by the WIRING-AI-ROUNDTRIP work that landed first on leptos-port (6e4e4758,
//! b01872eb). Nothing in it survives review:
//! * its "streaming" call was not streaming — it read the whole body with `resp.text()` and its
//!   own comment admitted SSE "would require additional handling"; the server has no SSE route
//!   either (`wo-docserver::ai::ai_generate` answers ONE JSON object, which this module's
//!   `ai_generate` parses via the `markdown` field);
//! * its unconfigured path inserted stub text into the document (`ai_stub` + `apply_ai_text`) —
//!   a fake success this module deliberately replaced with the honest "AI not wired" answer
//!   that never mutates the document;
//! * its configured path was a dead end: `Err("… needs async backend call …")` with no fetch;
//!   this module actually fetches (`spawn_local` → `ai_run_async`);
//! * its `AiSettings {model, temperature, max_tokens, stream}` does not match the real
//!   `GET /ai/config` shape `{base_url, model, key_set, mode}` and would fail to parse;
//!   `AiStream`/`StreamChunk` were test-only simulations of a chunk shape no server produces.
//! Pinned by `tf_ai_host_client_branch_is_superseded` in the tests below.

use super::Ui;
use crate::ribbon::control::Cmd;

// One AI dialog at a time: the command name of the open panel ("" = none).
// Thread-local because the panel DOM and the dispatcher share one wasm thread.
thread_local! {
    static OPEN: std::cell::RefCell<Option<RwSignal<String>>> = const {
        std::cell::RefCell::new(None)
    };
}
#[cfg(target_arch = "wasm32")]
use js_sys::Reflect;
use leptos::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use web_sys::window;

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// The server-side task label for a ribbon command; the `/ai/generate` payload maps the prompt
/// onto that task when a real backend answers.
fn task_for(command: &str) -> &'static str {
    match command {
        "aiSettings" => "settings",
        "aiChatbot" => "chatbot",
        "aiSummarization" => "summarize",
        "aiTranslation" => "translate",
        "aiGrammarSpelling" => "proofread",
        "ai-assistant" => "assistant",
        _ => "assistant",
    }
}

/// Base URL for AI endpoints. Can be configured via a global or fetched from the host page.
/// Falls back to relative paths (same origin as the app). The plugins family (ops/tools.rs)
/// reads the same base: one wired origin answers `POST /ai/generate` for every AI surface.
pub(crate) fn ai_base_url() -> String {
    // window.AI_BASE_URL is set by index.html to the same origin (the docserver that
    // serves /word/ also serves POST /ai/generate). Host pages may override it before boot.
    // Native tests have no window (web-sys statics are unreachable outside wasm), so this
    // is wasm-only by construction.
    #[cfg(target_arch = "wasm32")]
    {
        let Some(win) = window() else {
            return String::new();
        };
        let base = Reflect::get(&win, &JsValue::from_str("AI_BASE_URL"))
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_else(|| {
                // same-origin default if the host page never set it
                win.location()
                    .origin()
                    .map(|o| o.into())
                    .unwrap_or_default()
            });
        return base.trim_end_matches('/').to_string();
    }
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}

/// Whether a base URL counts as a wired AI backend. Empty (the property unset and no origin to
/// fall back to — native hosts) and the bare "/" mean not wired.
pub(crate) fn base_is_wired(base: &str) -> bool {
    !base.is_empty() && base != "/"
}

/// Whether AI backend is configured (a non-empty `window.AI_BASE_URL`; native tests have no
/// window and are never "configured", so the honest not-wired path is what they exercise).
fn ai_configured() -> bool {
    base_is_wired(&ai_base_url())
}

/// Apply an AI-generated text replacement to the current selection in the document.
/// Uses the engine's insert_text operation.
#[cfg(target_arch = "wasm32")]
fn apply_ai_text(ui: &Ui, replacement: &str) -> Result<String, String> {
    let result = ui.doc().insert_text(replacement);
    match result {
        Ok(layout) => {
            ui.refresh(&layout);
            Ok("AI text applied successfully".to_string())
        }
        Err(e) => Err(format!("failed to apply AI text — {e}")),
    }
}

/// `POST {base}/ai/generate` — the docserver route (lib.rs). Base may carry a trailing
/// slash; normalise here so the URL never doubles up.
fn generate_url(base: &str) -> String {
    format!("{}/ai/generate", base.trim_end_matches('/'))
}

/// The honest value-path failure line for a fetch that never produced markdown. Status 404
/// (the origin serving the app implements no /ai/generate) and status 0 (unreachable origin:
/// refused, offline, CORS) both mean "AI not wired" — the panel says so and the document is
/// left alone. Any other HTTP status is a live backend failing, reported verbatim.
fn wire_failure(url: &str, status: u16) -> String {
    match status {
        0 => format!(
            "AI not wired — {url} is unreachable; \
             set window.AI_BASE_URL to a backend that answers POST /ai/generate"
        ),
        404 => format!(
            "AI not wired — {url} answers 404; \
             set window.AI_BASE_URL to a backend that implements POST /ai/generate"
        ),
        s => format!("POST /ai/generate failed — {s} {url}"),
    }
}

/// `POST {base}/ai/generate` with `{prompt, format:"markdown"}`; returns the `markdown` field of
/// the JSON response. Mirrors `lib.rs::fetch_doc` (plain web-sys, one wasm module, no JS glue).
/// The plugins family (ops/tools.rs: translator, thesaurus, ocr) rides the SAME route.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn ai_generate(base: &str, prompt: &str) -> Result<String, String> {
    ai_generate_with_image(base, prompt, None).await
}

/// [`ai_generate`] with an optional IMAGE (a data URL) riding the same body — the ocr
/// plugin's vision request. The backend that answers `/ai/generate` runs the image through
/// a vision-capable model when the `image` field is present (the docserver's `ai.rs`); a
/// backend that ignores it simply answers the text prompt, so the contract is additive.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn ai_generate_with_image(
    base: &str,
    prompt: &str,
    image: Option<&str>,
) -> Result<String, String> {
    let url = generate_url(&base);
    let win = window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    let headers = web_sys::Headers::new().map_err(|_| "headers failed")?;
    headers
        .set("Content-Type", "application/json")
        .map_err(|_| "set header failed")?;
    init.set_headers(&headers);
    let body = match image {
        Some(img) => serde_json::json!({
            "prompt": prompt, "format": "markdown", "image": img
        }),
        None => serde_json::json!({ "prompt": prompt, "format": "markdown" }),
    }
    .to_string();
    init.set_body(&JsValue::from_str(&body));
    let req =
        web_sys::Request::new_with_str_and_init(&url, &init).map_err(|_| "request rejected")?;
    let resp = wasm_bindgen_futures::JsFuture::from(win.fetch_with_request(&req))
        .await
        .map_err(|_| wire_failure(&url, 0))?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| "no response")?;
    if !resp.ok() {
        return Err(wire_failure(&url, resp.status()));
    }
    let text = wasm_bindgen_futures::JsFuture::from(resp.text().map_err(|_| "body read failed")?)
        .await
        .map_err(|_| "body parse failed")?
        .as_string()
        .ok_or("body not text")?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("bad json: {e}"))?;
    v.get("markdown")
        .and_then(|m| m.as_str())
        .map(str::to_string)
        .ok_or_else(|| "no markdown in response".to_string())
}

/// Handle an AI action with a value (from the panel's Run button).
///
/// * Not configured: honest "AI not wired" status — never touch the document.
/// * Configured: POST to `/ai/generate`, apply the returned markdown to the selection, and set
///   `#status` when the fetch lands (async; the immediate return says the request went out).
#[cfg(target_arch = "wasm32")]
async fn ai_run_async(base: String, command: &'static str, prompt: String, ui: Ui) {
    let out = match ai_generate(&base, &prompt).await {
        Ok(md) => match apply_ai_text(&ui, &md) {
            Ok(s) => format!("{command} ok ({s})"),
            Err(e) => format!("{command} failed — {e}"),
        },
        Err(e) => format!("{command} failed — {e}"),
    };
    ui.status.set(out);
}

/// Handle an AI action with a value (from the panel's Run button).
///
/// * Not configured: honest "AI not wired" status — never touch the document.
/// * Configured: POST to `/ai/generate`, apply the returned markdown to the selection, and set
///   `#status` when the fetch lands (async; the immediate return says the request went out).
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_variables))]
fn handle_ai_action(command: &'static str, value: &str, ui: &Ui) -> Result<String, String> {
    let _ = task_for(command); // label for future task-specific prompts
    if !ai_configured() {
        return Ok(format!(
            "{command}: AI not wired — set window.AI_BASE_URL on the host page (e.g. the litellm proxy URL)"
        ));
    }
    #[cfg(target_arch = "wasm32")]
    {
        let base = ai_base_url();
        let prompt = value.to_string();
        wasm_bindgen_futures::spawn_local(ai_run_async(base, command, prompt, *ui));
        Ok(format!("{command} ok (AI request sent…)"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    Err(format!(
        "{command}: async backend call only runs in the browser; AI not wired — set window.AI_BASE_URL on the host page"
    ))
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }

    // If there's a value, it's a direct action from the panel
    if let Some(ref value) = cmd.value {
        return Some(handle_ai_action(cmd.command, value, ui));
    } // `Cmd.command` is `&'static str`, so the spawned future can own it

    // No value: open the panel
    Some(Ok(open_panel(cmd.command)))
}

/// Open the AI panel for the given feature.
fn open_panel(command: &str) -> String {
    // The panel DOM registers its open signal here; a value-less command opens it.
    OPEN.with(|s| {
        if let Some(sig) = s.borrow().clone() {
            sig.set(command.to_string());
        }
    });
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

/// One AI feature's panel body: a prompt input + Run button. Run re-dispatches the command with
/// the typed value, exactly like `links.rs`'s panel submits a valued command.
#[component]
fn AiRunBox(
    ui: Ui,
    command: &'static str,
    title: &'static str,
    placeholder: &'static str,
) -> impl IntoView {
    let text = RwSignal::new(String::new());
    let status = ui.status;
    let run = move || {
        let prompt = text.get();
        if prompt.trim().is_empty() {
            status.set(format!("{command}: type a prompt first"));
            return;
        }
        let out = match exec(
            &Cmd {
                id: "",
                command,
                value: Some(prompt),
            },
            &ui,
        ) {
            Some(Ok(t)) => t,
            Some(Err(e)) => format!("{command} failed — {e}"),
            None => format!("{command} (not an engine op yet)"),
        };
        status.set(out);
    };
    let on_input = move |e: web_sys::Event| text.set(event_target_value(&e));
    let on_key = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            run();
        }
    };
    view! {
        <div class="ops-panel ai-feature">
            <h3>{title}</h3>
            <input
                class="ai-prompt"
                placeholder=placeholder
                prop:value=move || text.get()
                on:input=on_input
                on:keydown=on_key
            />
            <button class="ai-run" on:click=move |_| run()>"Run"</button>
        </div>
    }
}

/// AI panel: one Run box per feature. `#ops-ai-*` ids mirror the feature names so the sweep's
/// per-control status text matches what a human would click.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // The dialog's own styles (inline — the module owns nothing outside its source file).
    // Without this, every panel was a static block at width 100% (half the screen).
    const CSS: &str = ".ops-panel.ai-panel{display:none;position:absolute;top:150px;left:0;z-index:100;width:340px;padding:10px;box-sizing:border-box;background:var(--wo-bg-panel,#f9f9f9);border:1px solid #ccc;border-radius:4px;box-shadow:0 4px 8px rgba(0,0,0,.1);font-family:sans-serif;font-size:12px;color:#222}.ops-panel.ai-panel.open{display:block}.ai-panel h3{margin:0 0 8px;font-size:12px;font-weight:600}.ai-panel p{margin:0 0 8px;color:#666}.ai-panel .ai-prompt{width:100%;height:24px;padding:0 6px;border:1px solid #b5b5b5;border-radius:3px;font:inherit;font-size:13px;box-sizing:border-box}.ai-panel .ai-run{margin-top:6px;padding:0 10px;height:24px;font:inherit;color:inherit;background:#fff;border:1px solid #ccc;border-radius:3px;cursor:pointer}.ai-panel .ai-run:hover{background:#eef3fb}";
    let open = RwSignal::new(String::new());
    OPEN.with(|s| *s.borrow_mut() = Some(open));

    view! {
        <style>{CSS}</style>
        <div class="ops-panel ai-panel" id="ops-ai-settings"
            class:open=move || open.get() == "aiSettings">
            <h3>"AI Settings"</h3>
            <p>{move || {
                let b = ai_base_url();
                if b.is_empty() { "Backend: not configured — set window.AI_BASE_URL on the host page".to_string() }
                else { format!("Backend: {b}") }
            }}</p>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-chatbot"
            class:open=move || open.get() == "aiChatbot">
            <AiRunBox ui command="aiChatbot" title="AI Chatbot" placeholder="Ask about the document…"/>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-summarization"
            class:open=move || open.get() == "aiSummarization">
            <AiRunBox ui command="aiSummarization" title="AI Summarization" placeholder="Document text to summarize…"/>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-translation"
            class:open=move || open.get() == "aiTranslation">
            <AiRunBox ui command="aiTranslation" title="AI Translation" placeholder="Text to translate…"/>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-grammar-spelling"
            class:open=move || open.get() == "aiGrammarSpelling">
            <AiRunBox ui command="aiGrammarSpelling" title="AI Grammar & Spelling" placeholder="Text to proofread…"/>
        </div>
        <div class="ops-panel ai-panel" id="ops-ai-assistant"
            class:open=move || open.get() == "ai-assistant">
            <AiRunBox ui command="ai-assistant" title="AI Assistant" placeholder="What should AI create or do?…"/>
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

mod tests {
    use super::*;

    fn test_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }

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
        let ui = test_ui();
        let cmd = Cmd {
            id: "x",
            command: "bold",
            value: None,
        };
        assert!(exec(&cmd, &ui).is_none(), "bold is not owned");
    }

    #[test]
    fn exec_opens_panel_without_value() {
        let ui = test_ui();
        for (command, expected) in [
            ("aiSettings", "ai-settings panel opened"),
            ("aiChatbot", "ai-chatbot panel opened"),
            ("aiSummarization", "ai-summarization panel opened"),
            ("aiTranslation", "ai-translation panel opened"),
            ("aiGrammarSpelling", "ai-grammar-spelling panel opened"),
            ("ai-assistant", "ai-assistant-panel opened"),
        ] {
            let cmd = Cmd {
                id: "x",
                command,
                value: None,
            };
            let result = exec(&cmd, &ui).expect("owned");
            assert_eq!(result.unwrap(), expected, "{command}");
        }
    }

    #[test]
    fn value_path_is_honest_when_unconfigured() {
        // No window in native tests => never "configured": the value path must say AI is not
        // wired and must NOT touch the document (stub text must not be inserted).
        let ui = test_ui();
        let cmd = Cmd {
            id: "x",
            command: "aiChatbot",
            value: Some("hello".to_string()),
        };
        let result = exec(&cmd, &ui).expect("owned");
        let status = result.unwrap();
        assert!(
            status.contains("AI not wired"),
            "expected honest not-wired status, got: {status}"
        );
    }

    #[test]
    fn task_for_maps_every_command() {
        for c in OWNED {
            assert!(!task_for(c).is_empty(), "{c}");
        }
        assert_eq!(task_for("aiChatbot"), "chatbot");
        assert_eq!(task_for("aiGrammarSpelling"), "proofread");
    }

    #[test]
    fn generate_url_is_base_plus_ai_generate() {
        // the value path must POST to {base}/ai/generate — the docserver route (lib.rs:1417)
        assert_eq!(
            generate_url("https://editor.cloud.graphwiz.ai"),
            "https://editor.cloud.graphwiz.ai/ai/generate"
        );
        // trailing slash on the base must not double up
        assert_eq!(
            generate_url("https://x.example/"),
            "https://x.example/ai/generate"
        );
    }

    #[test]
    fn base_is_wired_only_for_a_real_base() {
        assert!(base_is_wired("http://127.0.0.1:8700"));
        assert!(base_is_wired("https://editor.cloud.graphwiz.ai"));
        // unset / unusable bases keep the panel on the honest not-wired answer
        assert!(!base_is_wired(""), "empty base = AI not wired");
        assert!(!base_is_wired("/"), "bare slash base = AI not wired");
    }

    #[test]
    fn wire_failure_missing_route_says_not_wired() {
        // 404: the origin serving the app has no /ai/generate — the honest answer names it
        let m = wire_failure("http://127.0.0.1:8701/ai/generate", 404);
        assert!(m.contains("not wired"), "{m}");
        assert!(m.contains("http://127.0.0.1:8701/ai/generate"), "{m}");
    }

    #[test]
    fn wire_failure_unreachable_origin_says_not_wired() {
        // status 0: refused / offline / CORS — same honest answer, no document mutation
        let m = wire_failure("http://127.0.0.1:8702/ai/generate", 0);
        assert!(m.contains("not wired"), "{m}");
    }

    #[test]
    fn wire_failure_backend_error_is_reported_verbatim() {
        // a live backend that errors is NOT "not wired" — the status reports it as-is
        let m = wire_failure("https://ai.example/ai/generate", 500);
        assert!(!m.contains("not wired"), "{m}");
        assert!(m.contains("500"), "{m}");
        assert!(m.contains("https://ai.example/ai/generate"), "{m}");
    }

    #[test]
    fn tf_ai_host_client_branch_is_superseded() {
        // Pin the three contracts that supersede tf/AI-HOST-CLIENT (e30b4dcc) — a re-apply of
        // that branch would regress each of these.
        // (1) The branch built `?task=` query URLs and claimed streaming; the wiring POSTs the
        //     docserver route and reads the `markdown` field of its ONE JSON answer (no SSE).
        assert_eq!(
            generate_url("http://127.0.0.1:8700/"),
            "http://127.0.0.1:8700/ai/generate"
        );
        // (2) The branch's unconfigured value path inserted stub text into the document
        //     (ai_stub → apply_ai_text); the wiring answers honestly and never mutates it.
        let ui = test_ui();
        let cmd = Cmd {
            id: "x",
            command: "aiSummarization",
            value: Some("sum this".to_string()),
        };
        let out = exec(&cmd, &ui).expect("owned").unwrap();
        assert!(out.contains("AI not wired"), "{out}");
        assert!(!out.contains("Summary:"), "no branch stub text: {out}");
        // (3) The branch's configured path was a dead end — Err("needs async backend call");
        //     the wiring never returns that refusal: the native (no-window) value path answers
        //     the honest not-wired line instead.
        let native = handle_ai_action("aiChatbot", "hello", &ui).expect("honest Ok off-browser");
        assert!(native.contains("AI not wired"), "{native}");
        assert!(!native.contains("async backend call"), "{native}");
    }
}

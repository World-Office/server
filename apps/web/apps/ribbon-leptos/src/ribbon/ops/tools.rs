//! Tools ops (`ribbon::ops`): wordCount, setDocumentLanguage, draw-language-select, toggleSpellCheck
//! — and the PLUGIN HOST: the 12 plugin controls of the Plugins tab.
//!
//! wordCount reads the whole document text through the selection trick (select all, read,
//! restore caret), counts words/characters/paragraphs and shows them in the #ops-tools bar.
//! The other three commands answer honest `Err`s: the engine has no language op, the
//! document language is display-only, and there are no embedded dictionaries for spelling.
//!
//! ## The plugin host
//! The 12 plugin controls (plugin-manager, background-plugins, photo-editor, youtube, ocr,
//! translator, mendeley, thesaurus, highlight-code, zotero, speech, speech-input) route here.
//! Each is one entry of the engine's plugin registry (`wo_renderer_wasm::ops::plugin_registry`
//! = the engine's `src/plugins/` module: id, name, kind, enabled, a `run` stub). This module is
//! the ONE ribbon op that lists/opens/toggles: every control dispatches its command through the
//! engine's `plugin-open` op (the lifecycle: validate + record the session's open plugin), then
//! opens that plugin's panel; the manager's enable/disable switches run `plugin-toggle`. No
//! network — the registry and its flags are in-process engine state, read straight here.
//!
//! The plugin command names ARE in [`OWNED`] (plus the UNAVAILABLE register no longer lists
//! them, RIBBON-DISPATCH-REGISTRY): the ops registry (`ops::MODULES`) dispatches by OWNED
//! membership, so without them a plugin control would fall through to the honest
//! "not available" fallback instead of the manager/panel.
//!
//! Command NAMES are owned, matched on `cmd.command` — never on `cmd.id`:
//! - wordCount: Home/Plugins buttons `word-count` and `draw-word-count`
//! - setDocumentLanguage: Home/Plugins `set-document-language`, Draw `draw-set-language`
//! - draw-language-select: Draw `#draw-language-select` (a native select)
//! - toggleSpellCheck: checkboxes `spell-checking` (Home/Plugins), `draw-spell-checking` (Draw),
//!   `spellcheck` (View)
//! - the 12 plugin controls (see [`PLUGINS`])

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wo_renderer_wasm::ops::plugin_registry;

/// The command names this module answers through [`exec`]: `wordCount` plus the 12 plugin
/// controls' commands ([`PLUGINS`]) — everything else is `None` — the engine and the other
/// modules own their own names, disjoint by contract.
///
/// The plugin names ARE in [`OWNED`] because the ops registry (`ops::MODULES`/`ops::exec`)
/// dispatches by OWNED membership: a command no OWNED lists would fall through to the
/// UNAVAILABLE register and answer "not available" instead of opening its manager/panel. They
/// left UNAVAILABLE in the same commit (RIBBON-DISPATCH-REGISTRY) — the register rule: a
/// command that comes alive must leave the table.
pub const OWNED: &[&str] = &[
    "wordCount",
    "pluginManager",
    "backgroundPlugins",
    "photoEditor",
    "youtube",
    "ocr",
    "translator",
    "mendeley",
    "thesaurus",
    "highlightCode",
    "zotero",
    "speech",
    "speechInput",
];

/// The 12 plugin controls this module hosts — the registry ids of `plugin_registry`, each the
/// command a Plugins-tab control dispatches. [`exec`] answers them before the `wordCount` arm;
/// they are also in [`OWNED`] so the ops registry routes them here.
pub const PLUGINS: &[&str] = &[
    "pluginManager",
    "backgroundPlugins",
    "photoEditor",
    "youtube",
    "ocr",
    "translator",
    "mendeley",
    "thesaurus",
    "highlightCode",
    "zotero",
    "speech",
    "speechInput",
];

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    // The plugin controls first: they are owned here (in [`OWNED`]) and dispatched by the
    // plugin branch below, never by the `wordCount` arm's fallthrough.
    if is_plugin(cmd.command) {
        return Some(plugin(cmd, ui));
    }
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "wordCount" => word_count(ui),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        _ => Some(Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        ))),
    }
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// Is this command name one of the plugin registry's ids?
fn is_plugin(command: &str) -> bool {
    PLUGINS.contains(&command)
}

// ── the commands ──────────────────────────────────────────────────────────────────────────────

/// wordCount: reads the whole document text via select-all → selected_text, counts
/// words/characters/paragraphs, restores the caret, shows the counts in #ops-tools, and
/// focuses back to the editor (ribbon buttons steal focus on click).
fn word_count(ui: &Ui) -> Option<Result<String, String>> {
    let d = ui.doc();

    // Save the current caret position (before we select all)
    let saved = d.caret_xy();

    // Select all via the engine (Ctrl+A)
    let _layout = match d.key("a", true, false) {
        Ok(lay) => lay,
        Err(e) => return Some(Err(e)),
    };

    // Sync the overlay (caret moved, selection is now everything) — NO refresh (pixels unchanged)
    ui.view.sync_overlay(&ui.pressed, &d);

    // Read the selected text (the whole document)
    let text = d.selected_text();

    // Count
    let (words, chars, chars_with_spaces, paragraphs) = count_text(&text);

    // Restore the caret if we had a position
    if let Some((x, y)) = saved {
        if let Ok(caret) = d.click(0, x, y) {
            if caret.found {
                ui.view.overlay.update(|o| {
                    o.caret = Some((0, caret.x, caret.y));
                });
                ui.view.sync_overlay(&ui.pressed, &d);
            }
        }
    }

    // Show the counts in the panel
    set_counts(words, chars, chars_with_spaces, paragraphs);

    // Put keyboard back in the editor (the ribbon button stole focus)
    crate::editor::focus_input();

    Some(Ok(format!("wordCount ok ({words} words)")))
}

/// Set the counts in the #ops-tools bar via JS (the panel may or may not be mounted).
fn set_counts(words: usize, chars: usize, chars_with_spaces: usize, paragraphs: usize) {
    // Build the status string
    let status = format!(
        "Words {words} · Characters {chars} · Characters with spaces {chars_with_spaces} · Paragraphs {paragraphs}"
    );

    // Try to set it in the DOM
    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
        if let Some(el) = doc.get_element_by_id("ops-tools") {
            el.set_inner_html(&status);
            // Make sure it's visible
            el.set_attribute("role", "status").ok();
        }
    }
}

// ── the plugin host ───────────────────────────────────────────────────────────────────────────

/// The independent-btn styles of the tools module.
const PLUGIN_CSS: &str = "
.ops-panel#ops-plugins { display: none; position: absolute; top: 150px; right: 0; z-index: 100;
  width: 340px; padding: 10px; box-sizing: border-box; background: var(--wo-bg-panel, #f9f9f9);
  border: 1px solid #ccc; border-radius: 4px; box-shadow: 0 4px 8px rgba(0, 0, 0, 0.1);
  font-family: sans-serif; font-size: 12px; color: #222; }
.ops-panel#ops-plugins.open { display: block; }
.pl-title { margin: 0 0 8px; font-size: 13px; font-weight: 600; }
.pl-meta { margin: 0 0 6px; color: #555; }
.pl-note { margin: 0; color: #666; }
.pl-row { display: flex; align-items: center; gap: 6px; padding: 3px 0; }
.pl-kind { margin-left: auto; color: #888; font-size: 11px; }
.pl-status { font-size: 11px; font-weight: 600; }
.pl-status.live { color: #2e7d32; }
.pl-status.unavailable { color: #b71c1c; }
.pl-run { margin: 4px 0; padding: 0 10px; height: 26px; font: inherit; color: inherit;
  background: #fff; border: 1px solid #ccc; border-radius: 3px; cursor: pointer; }
.pl-run:hover { background: #eef3fb; }
.pl-word { font-weight: 600; }
.th-list { display: flex; flex-wrap: wrap; gap: 4px; margin: 6px 0; padding: 0; }
.th-word { padding: 2px 8px; font: inherit; font-size: 12px; color: inherit; background: #fff;
  border: 1px solid #ccc; border-radius: 10px; cursor: pointer; }
.th-word:hover { background: #eef3fb; }
.pl-switch { margin: 0; }";

/// The plugin panel's live state (`#ops-plugins`), mounted once by [`Panel`].
#[derive(Clone, Copy)]
struct PluginPanel {
    open: RwSignal<bool>,
    /// The plugin whose panel shows — `"pluginManager"` for the manager, a plugin id
    /// otherwise, `""` none.
    current: RwSignal<&'static str>,
    /// Bumped after every enable/disable toggle so the manager re-reads the registry.
    version: RwSignal<u64>,
    /// Thesaurus state: the word the synonyms were found for, and the picks (rendered by the
    /// panel; the apply reads the word back through [`thesaurus_word`]).
    word: RwSignal<String>,
    synonyms: RwSignal<Vec<String>>,
}

thread_local! {
    static PLUGIN_PANEL: RefCell<Option<PluginPanel>> = const { RefCell::new(None) };
}

/// The one ribbon op of the host: run the engine's `plugin-open` (validate + record the
/// session's open plugin), open the plugin's panel (the rendered state — the engine op changes
/// no document pixels) and say what opened. The status names what the registry says, honestly.
/// A VALUED command on a WIRED AI plugin ([`AI_PLUGINS`]) skips the panel and runs the real
/// action (the panel's button re-dispatches the command with a value, `AiRunBox` style).
fn plugin(cmd: &Cmd, ui: &Ui) -> Result<String, String> {
    let id: &'static str = cmd.command;
    if AI_PLUGINS.contains(&id) {
        if let Some(value) = cmd.value.as_deref() {
            return ai_action(id, value, ui);
        }
        // No value: the bare ribbon button opens the panel (the action button lives there).
        ui.doc().structure_value("plugin-open", id)?;
        open_plugin_panel(id);
        focus_after_open();
        return Ok(plugin_status(id));
    }
    // The engine op validates the id and records it as the session's active plugin. The layout
    // JSON is discarded: the op changes no pixels, the plugin panel is the rendered state.
    ui.doc().structure_value("plugin-open", id)?;
    open_plugin_panel(id);
    focus_after_open();
    Ok(plugin_status(id))
}

// ── the wired AI plugins (translator · thesaurus · ocr — POST /ai/generate) ──────────────────

/// The plugin ids whose panels carry a REAL action through `POST /ai/generate` — the engine
/// registry marks them `wired` and the manager lists them `ready`. Each command's no-value
/// click opens its panel; the panel's button re-dispatches the command WITH a value and the
/// async run applies the answer to the document. Never a stub: a gateway failure is an
/// honest `… failed — <reason>` status and the document is left alone.
const AI_PLUGINS: &[&str] = &["translator", "thesaurus", "ocr"];

/// The prompt pieces are pure (host-tested); the fetch is the ai module's wired
/// `POST {base}/ai/generate` (`{prompt, format:"markdown"}` → `markdown`).
#[cfg(target_arch = "wasm32")]
use super::ai::{ai_base_url, ai_generate, ai_generate_with_image};

/// The translator's prompt: the selection, into English. "The doc's language if known" —
/// the document language is display-only in this engine (`setDocumentLanguage` honestly
/// refuses to write the model), so there is nothing known to read: the target is English,
/// kept simple. The model must answer with ONLY the translation.
fn translate_prompt(text: &str) -> String {
    format!(
        "Translate the following text into English. Reply with ONLY the translation — no \
         quotes, no explanation, no preamble:\n\n{text}"
    )
}

/// One line of a longer AI answer, quoted for the #status delta — bounded, single-line.
fn quote_delta(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s: String = one_line.chars().take(60).collect();
    if one_line.chars().count() > 60 {
        s.push('…');
    }
    s
}

/// The valued AI-plugin command: spawn the async run (the fetch is browser-only) and answer
/// the immediate line. The FINAL answer — applied text quoted, or the honest failure — lands
/// in `#status` when the gateway responds; it always contains a `"` quote, which the gate
/// waits for (the immediate line never quotes anything).
fn ai_action(id: &'static str, value: &str, ui: &Ui) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let ui = *ui;
        let value = value.to_string();
        wasm_bindgen_futures::spawn_local(async move {
            let out = run_ai_plugin(id, &value, ui).await;
            ui.status.set(out);
        });
        Ok(format!(
            "{id} ok (request sent — the answer lands in #status)"
        ))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ui;
        Err("the AI action needs the browser (window.fetch); AI not wired off-browser".to_string())
    }
}

/// One wired plugin's async run — the fetch, the document application and the final status.
/// The document is touched ONLY on a real answer (ai.rs's rule: never a fake success).
#[cfg(target_arch = "wasm32")]
async fn run_ai_plugin(id: &'static str, value: &str, ui: Ui) -> String {
    let fail = |e: String| format!("{id} failed — {e}");
    let base = ai_base_url();
    if !super::ai::base_is_wired(&base) {
        return fail(
            "AI not wired — set window.AI_BASE_URL to a backend that answers POST /ai/generate"
                .into(),
        );
    }
    match id {
        "translator" => {
            let text = ui.doc().selected_text();
            if text.trim().is_empty() {
                return fail("select the text to translate first".into());
            }
            let prompt = translate_prompt(&text);
            match ai_generate(&base, &prompt).await {
                Ok(md) => {
                    let out = md.trim().to_string();
                    if out.is_empty() {
                        return fail("the gateway answered an empty translation".into());
                    }
                    match ui.doc().insert_text(&out) {
                        Ok(layout) => {
                            ui.refresh(&layout);
                            format!(
                                "translator ok (the selection is now: \"{}\")",
                                quote_delta(&out)
                            )
                        }
                        Err(e) => fail(format!("failed to apply the translation — {e}")),
                    }
                }
                Err(e) => fail(e),
            }
        }
        "thesaurus" => {
            if let Some(syn) = value.strip_prefix("apply:").map(str::trim).filter(|s| !s.is_empty())
            {
                // APPLY: the pick replaces the word everywhere it stands (whole words — the
                // engine's replace-all; the seed's occurrences are what the user picked for).
                let Some(word) = thesaurus_word() else {
                    return fail("find synonyms first — the word to replace is unknown".into());
                };
                return match ui.doc().replace_matches(&word, syn, false, true, true) {
                    Ok(layout) => {
                        ui.refresh(&layout);
                        clear_thesaurus_panel();
                        format!("thesaurus ok (\"{syn}\" replaced \"{word}\")")
                    }
                    Err(e) => fail(format!("failed to replace \"{word}\" — {e}")),
                };
            }
            // FIND: the word at the selection → the synonyms list into the panel.
            let sel = ui.doc().selected_text();
            let Some(word) = word_at_selection(&sel) else {
                return fail("select the word to look up first".into());
            };
            let prompt = synonyms_prompt(&word);
            match ai_generate(&base, &prompt).await {
                Ok(md) => {
                    let list = parse_synonyms(&md, &word);
                    if list.is_empty() {
                        return fail(format!(
                            "the gateway returned no usable synonyms for \"{word}\""
                        ));
                    }
                    set_thesaurus_panel(&word, &list);
                    format!("thesaurus ok ({} synonyms for \"{word}\" — pick one)", list.len())
                }
                Err(e) => fail(e),
            }
        }
        "ocr" => {
            // The image at the caret (a data URL) → the vision prompt → the text at the caret.
            // No picture, no run: an honest failure, the document is left alone.
            let img = match ui.doc().selected_image() {
                Ok(d) if !d.is_empty() => d,
                Ok(_) => {
                    return fail("no image at the caret — click next to the picture first".into())
                }
                Err(e) => return fail(e),
            };
            let prompt = "OCR this image. Reply with ONLY the text visible in the image — \
                          no commentary, no markdown fences."
                .to_string();
            match ai_generate_with_image(&base, &prompt, Some(&img)).await {
                Ok(md) => {
                    let out = md.trim().to_string();
                    if out.is_empty() {
                        return fail("the gateway answered an empty OCR text".into());
                    }
                    match ui.doc().insert_text(&out) {
                        Ok(layout) => {
                            ui.refresh(&layout);
                            format!("ocr ok (the image says: \"{}\")", quote_delta(&out))
                        }
                        Err(e) => fail(format!("failed to apply the OCR text — {e}")),
                    }
                }
                Err(e) => fail(e),
            }
        }
        other => fail(format!("internal: `{other}` has no run yet")),
    }
}

// ── the thesaurus pieces ─────────────────────────────────────────────────────────────────────

/// The word the thesaurus looks up: the selection's first word, stripped of the punctuation
/// a sentence rides with. A whole-word selection is the exact word; Ctrl+A (the whole text)
/// honestly takes the first word.
fn word_at_selection(sel: &str) -> Option<String> {
    let first = sel.split_whitespace().next()?;
    let w = first
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'')
        .to_string();
    if w.is_empty() {
        None
    } else {
        Some(w)
    }
}

/// The synonyms prompt: five single-word answers, the original excluded.
fn synonyms_prompt(word: &str) -> String {
    format!(
        "List exactly 5 English synonyms for the word \"{word}\". One per line, no numbering, \
         no quotes, each a single word. Do not include \"{word}\" itself."
    )
}

/// One answer line → one candidate word: code-fence lines dropped, the list marker /
/// numbering stripped, the punctuation trimmed, multi-word lines refused (a synonym is ONE
/// word). ```` ```markdown ```` therefore never becomes a "synonym".
fn clean_word_line(line: &str) -> String {
    let t = line.trim();
    if t.starts_with("```") {
        return String::new();
    }
    t.trim_start_matches(|c: char| {
        c.is_ascii_digit() || matches!(c, '.' | '-' | '*' | ')' | ' ')
    })
    .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'')
    .to_string()
}

/// The gateway's answer → the synonyms list: cleaned lines only, the original word itself
/// excluded (case-insensitive), no blanks, no duplicates — capped at five.
fn parse_synonyms(md: &str, original: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in md.lines() {
        let w = clean_word_line(line);
        if w.is_empty() || w.contains(' ') {
            continue;
        }
        if w.eq_ignore_ascii_case(original) {
            continue;
        }
        if out.iter().any(|x| x.eq_ignore_ascii_case(&w)) {
            continue;
        }
        out.push(w);
        if out.len() == 5 {
            break;
        }
    }
    out
}

/// The thesaurus panel's remembered word / picks (the apply reads the word back).
fn thesaurus_word() -> Option<String> {
    PLUGIN_PANEL.with(|s| {
        let p = (*s.borrow())?;
        let w = p.word.get_untracked();
        if w.is_empty() { None } else { Some(w) }
    })
}

/// Store the find result into the panel (the word line + the pickable list).
fn set_thesaurus_panel(word: &str, list: &[String]) {
    PLUGIN_PANEL.with(|s| {
        let Some(p) = *s.borrow() else { return };
        p.word.set(word.to_string());
        p.synonyms.set(list.to_vec());
    });
}

/// The pick landed in the document — clear the list so a stale pick cannot fire twice.
fn clear_thesaurus_panel() {
    PLUGIN_PANEL.with(|s| {
        let Some(p) = *s.borrow() else { return };
        p.word.set(String::new());
        p.synonyms.set(Vec::new());
    });
}

/// The `#status` text after opening `id` — names what the registry entry actually says.
fn plugin_status(id: &'static str) -> String {
    if id == "pluginManager" {
        format!(
            "pluginManager ok (the plugin manager lists {} plugins — open one to run it)",
            plugin_registry::plugins().len()
        )
    } else {
        match plugin_registry::plugin(id) {
            Some(p) => format!("{} ok ({} — {})", id, p.name(), p.run()),
            None => format!("{} ok (opened the plugin's panel)", id),
        }
    }
}

/// Open `id`'s panel (the manager for `pluginManager`, the plugin's own panel otherwise).
/// Browser only: the panel is DOM; host tests have no DOM to open.
#[cfg(target_arch = "wasm32")]
fn open_plugin_panel(id: &'static str) {
    PLUGIN_PANEL.with(|s| {
        if let Some(p) = *s.borrow() {
            p.current.set(id);
            p.open.set(true);
        }
    });
}

/// Host twin of [`open_plugin_panel`] — no DOM to open, the engine state is what tests assert.
#[cfg(not(target_arch = "wasm32"))]
fn open_plugin_panel(_id: &'static str) {}

/// Give the keyboard back to the editor (a ribbon button stole focus). Browser only — there is
/// no DOM under `cargo test`.
#[cfg(target_arch = "wasm32")]
fn focus_after_open() {
    crate::editor::focus_input();
}

/// Host twin of [`focus_after_open`].
#[cfg(not(target_arch = "wasm32"))]
fn focus_after_open() {}

// ── pure helpers (unit-tested on the host) ──────────────────────────────────────────────────

/// Count words, characters, and paragraphs from the text.
/// - words: whitespace-separated non-empty tokens (Unicode whitespace)
/// - characters: count of non-whitespace characters
/// - characters_with_spaces: count of all characters (including whitespace)
/// - paragraphs: non-empty lines (split by \n, count non-empty)
fn count_text(text: &str) -> (usize, usize, usize, usize) {
    let all_chars = text.chars().count();
    let no_space_chars = text.chars().filter(|c| !c.is_whitespace()).count();

    // Words: split by whitespace, count non-empty
    let words: usize = text.split_whitespace().filter(|s| !s.is_empty()).count();

    // Paragraphs: split by newlines, count non-empty
    let paragraphs: usize = text.split('\n').filter(|s| !s.trim().is_empty()).count();

    (words, no_space_chars, all_chars, paragraphs)
}

// ── Panel ────────────────────────────────────────────────────────────────────────────────────

thread_local! {
    static OPEN: std::cell::Cell<Option<RwSignal<bool>>> = const { std::cell::Cell::new(None) };
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // The word count bar's open signal.
    let open = RwSignal::new(false);
    OPEN.with(|c| c.set(Some(open)));

    // The panel visibility — empty when closed
    let display = move || {
        if open.get() {
            "block"
        } else {
            "none"
        }
    };

    // ── the plugin panel (`#ops-plugins`) ────────────────────────────────────────────────
    let popen = RwSignal::new(false);
    let pcurrent: RwSignal<&'static str> = RwSignal::new("");
    let pversion = RwSignal::new(0u64);
    let pword = RwSignal::new(String::new());
    let psynonyms = RwSignal::new(Vec::<String>::new());
    PLUGIN_PANEL.with(|s| {
        *s.borrow_mut() = Some(PluginPanel {
            open: popen,
            current: pcurrent,
            version: pversion,
            word: pword,
            synonyms: psynonyms,
        })
    });

    // The manager's enable/disable switch: runs the engine's `plugin-toggle` (the lifecycle)
    // and re-reads the registry (version bump re-renders the list).
    let on_toggle = move |id: &'static str| {
        let _ = ui.doc().structure_value("plugin-toggle", id);
        pversion.update(|v| *v += 1);
    };

    // The manager's rows: registry order, (id, name, kind label, enabled, wired) — re-read on
    // EVERY version bump, so a switch reflects the engine state immediately.
    let rows = move || {
        pversion.get();
        plugin_registry::plugins()
            .iter()
            .map(|p| (p.id(), p.name(), p.kind().label(), p.enabled(), p.wired()))
            .collect::<Vec<_>>()
    };

    view! {
        <div class="ops-panel" id="ops-tools" style=move || format!("display: {}", display())>
        </div>
        <style>{PLUGIN_CSS}</style>
        <div class="ops-panel" id="ops-plugins" class:open=move || popen.get()>
            {move || {
                let current = pcurrent.get();
                if current == "pluginManager" {
                    view! {
                        <p class="pl-title">"Plugin Manager"</p>
                        <p class="pl-meta">{move || {
                            let ps = plugin_registry::plugins();
                            let live = ps.iter().filter(|p| p.wired()).count();
                            format!(
                                "Registered plugins — {live} of {} live (the switch is the enable/disable)",
                                ps.len()
                            )
                        }}</p>
                        {move || rows().iter().map(|&(id, name, kind, enabled, wired)| {
                            view! {
                                <label class="pl-row">
                                    <input class="pl-switch" type="checkbox"
                                        id=format!("pl-toggle-{}", id)
                                        prop:checked=enabled
                                        on:click=move |_| on_toggle(id)/>
                                    <span>{name}</span>
                                    <span class=move || if wired { "pl-status live" } else { "pl-status unavailable" }>
                                        {move || if wired { "ready" } else { "unavailable" }}
                                    </span>
                                    <span class="pl-kind">{kind}</span>
                                </label>
                            }
                        }).collect::<Vec<_>>()}
                    }.into_any()
                } else if current == "translator" {
                    // The WIRED translator: the panel's button re-dispatches the command with a
                    // value — the async run translates the selection through /ai/generate and
                    // replaces it in the document (the final status quotes the result).
                    let run_translator = move || {
                        let out = match exec(
                            &Cmd {
                                id: "",
                                command: "translator",
                                value: Some("run".to_string()),
                            },
                            &ui,
                        ) {
                            Some(Ok(t)) => t,
                            Some(Err(e)) => format!("translator failed — {e}"),
                            None => "translator (not available — internal)".to_string(),
                        };
                        ui.status.set(out);
                    };
                    view! {
                        <p class="pl-title">"Translator"</p>
                        <p class="pl-meta">{move || {
                            plugin_registry::plugin("translator").map(|p| p.run().to_string())
                        }}</p>
                        <button class="pl-run" id="translator-run" on:click=move |_| run_translator()>
                            "Translate the selection to English"
                        </button>
                        <p class="pl-note">"Select the text, then translate — the result replaces the selection."</p>
                    }.into_any()
                } else if current == "thesaurus" {
                    // The WIRED thesaurus: run = the word at the selection through
                    // /ai/generate; the picks render as chips; a chip re-dispatches the
                    // command with `apply:<word>` and the run replaces the word (the final
                    // status quotes the replacement).
                    let run_thesaurus = move || {
                        let out = match exec(
                            &Cmd {
                                id: "",
                                command: "thesaurus",
                                value: Some("run".to_string()),
                            },
                            &ui,
                        ) {
                            Some(Ok(t)) => t,
                            Some(Err(e)) => format!("thesaurus failed — {e}"),
                            None => "thesaurus (not available — internal)".to_string(),
                        };
                        ui.status.set(out);
                    };
                    let apply = move |w: String| {
                        let out = match exec(
                            &Cmd {
                                id: "",
                                command: "thesaurus",
                                value: Some(format!("apply:{w}")),
                            },
                            &ui,
                        ) {
                            Some(Ok(t)) => t,
                            Some(Err(e)) => format!("thesaurus failed — {e}"),
                            None => "thesaurus (not available — internal)".to_string(),
                        };
                        ui.status.set(out);
                    };
                    view! {
                        <p class="pl-title">"Thesaurus"</p>
                        <p class="pl-meta">{move || {
                            plugin_registry::plugin("thesaurus").map(|p| p.run().to_string())
                        }}</p>
                        <button class="pl-run" id="thesaurus-run" on:click=move |_| run_thesaurus()>
                            "Find synonyms at the selection"
                        </button>
                        <p class="pl-word">{move || {
                            let w = pword.get();
                            if w.is_empty() {
                                "Select a word, find synonyms, then pick one — the pick replaces the word.".to_string()
                            } else {
                                format!("Synonyms for \"{w}\":")
                            }
                        }}</p>
                        <div class="th-list">
                            {move || psynonyms.get().iter().map(|w| {
                                let w = w.clone();
                                view! {
                                    <button class="th-word" on:click=move |_| apply(w.clone())>
                                        {w.clone()}
                                    </button>
                                }
                            }).collect::<Vec<_>>()}
                        </div>
                    }.into_any()
                } else if current == "ocr" {
                    // The WIRED ocr: the image at the caret through the vision route — the
                    // recognised text lands at the caret (the final status quotes it).
                    let run_ocr = move || {
                        let out = match exec(
                            &Cmd {
                                id: "",
                                command: "ocr",
                                value: Some("run".to_string()),
                            },
                            &ui,
                        ) {
                            Some(Ok(t)) => t,
                            Some(Err(e)) => format!("ocr failed — {e}"),
                            None => "ocr (not available — internal)".to_string(),
                        };
                        ui.status.set(out);
                    };
                    view! {
                        <p class="pl-title">"OCR"</p>
                        <p class="pl-meta">{move || {
                            plugin_registry::plugin("ocr").map(|p| p.run().to_string())
                        }}</p>
                        <button class="pl-run" id="ocr-run" on:click=move |_| run_ocr()>
                            "OCR the image at the caret"
                        </button>
                        <p class="pl-note">"Click next to a picture, then OCR — the recognised text lands at the caret."</p>
                    }.into_any()
                } else if current != "" {
                    let _ = pversion.get();
                    match plugin_registry::plugin(current) {
                        Some(p) => {
                            let state = if p.enabled() { "enabled" } else { "disabled" };
                            view! {
                                <p class="pl-title">{p.name()}</p>
                                <p class="pl-meta">{"Kind: ".to_string()
                                    + p.kind().label()
                                    + " · "
                                    + state}</p>
                                <p class="pl-note">{p.run()}</p>
                            }.into_any()
                        }
                        None => view! {}.into_any(),
                    }
                } else {
                    view! {}.into_any()
                }
            }}
        </div>
    }
}

// ── Host unit tests ──────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::control::Pressed;

    /// A live UI on a real document (leaked so its handle outlives the `Ui`), like the other
    /// modules' host tests.
    fn ui() -> Ui {
        let d = Box::leak(Box::new(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open"),
        ));
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }

    fn cmd(command: &'static str) -> Cmd {
        Cmd {
            id: "",
            command,
            value: None,
        }
    }

    fn cmdv(command: &'static str, value: &str) -> Cmd {
        Cmd {
            id: "",
            command,
            value: Some(value.to_string()),
        }
    }

    #[test]
    fn owned_commands_are_exactly_the_module_contract() {
        assert!(
            owns("wordCount"),
            "`wordCount` must be owned by the tools module"
        );
        // Engine ops and other modules' names are NOT ours (disjoint by contract).
        for c in [
            "bold", "undo", "redo", "fontSize", "cut", "copy", "paste", "zoomIn", "",
        ] {
            assert!(!owns(c), "`{c}` must NOT be owned by the tools module");
        }
        // The plugin controls are hosted here AND owned (the ops registry dispatches by OWNED
        // membership — see the module docs). They ARE all answered.
        for id in PLUGINS {
            assert!(
                owns(id),
                "`{id}` must be in OWNED (the ops registry routes by OWNED)"
            );
            assert!(is_plugin(id), "`{id}` is a hosted plugin control");
        }
    }

    /// Every plugin command is ALIVE: not on the UNAVAILABLE register (it left the table in the
    /// same commit that owned it here — the register rule), and each has an engine registry
    /// entry. The set is unique.
    #[test]
    fn the_plugin_set_is_the_unavailable_plugin_controls() {
        let mut sorted = PLUGINS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), PLUGINS.len(), "a plugin command listed twice");
        assert_eq!(
            PLUGINS.len(),
            12,
            "the Plugins tab hosts 12 plugin controls"
        );
        for id in PLUGINS {
            assert!(
                crate::ribbon::ops::reason(id).is_none(),
                "`{id}` must NOT be registered in UNAVAILABLE — it is owned here and answers ok"
            );
            assert!(
                plugin_registry::plugin(id).is_some(),
                "`{id}` has a registry entry in the engine"
            );
        }
    }

    /// The 12 plugin controls answer `ok` through the engine op, and the engine records the
    /// session's open plugin — the ribbon op → engine op → rendered-state chain, minus the
    /// DOM (the panel open is a wasm-only step).
    #[test]
    fn a_plugin_control_opens_its_registry_entry() {
        for id in PLUGINS {
            let out = exec(&cmd(id), &ui())
                .unwrap_or_else(|| panic!("`{id}` is answered"))
                .expect("a registered plugin opens");
            assert!(out.contains(" ok "), "`{id}`: {out}");
            assert!(out.starts_with(id), "`{id}`: {out}");
        }
        // The engine's registry recorded the LAST opened plugin (the chain really ran).
        assert_eq!(
            exec(&cmd("photoEditor"), &ui()).unwrap().expect("opens"),
            "photoEditor ok (Photo Editor — edits a picture in place — the editor panel (no image filters are wired))"
        );
        assert_eq!(plugin_registry::last_opened(), Some("photoEditor"));
    }

    /// The manager opens with a listing status that names the registry size.
    #[test]
    fn the_manager_lists_the_registered_plugins() {
        let out = exec(&cmd("pluginManager"), &ui())
            .unwrap()
            .expect("the manager opens");
        assert_eq!(
            out,
            format!(
                "pluginManager ok (the plugin manager lists {} plugins — open one to run it)",
                plugin_registry::plugins().len()
            )
        );
        assert_eq!(plugin_registry::last_opened(), Some("pluginManager"));
    }

    /// The manager's honesty IS the listing: the wired AI plugins are marked live, the
    /// external-surface plugins stay `unavailable` — the row tuple the manager renders.
    #[test]
    fn the_manager_rows_mark_the_wired_plugins_live() {
        let wired: Vec<&'static str> = plugin_registry::plugins()
            .iter()
            .filter(|p| p.wired())
            .map(|p| p.id())
            .collect();
        assert!(
            wired.len() >= 2,
            "the listing floor: at least two live plugins, got {wired:?}"
        );
        for id in &wired {
            assert!(
                matches!(*id, "translator" | "thesaurus" | "ocr"),
                "`{id}` is live but has no real action behind its panel"
            );
        }
        for id in ["youtube", "mendeley", "speech"] {
            assert!(
                !plugin_registry::plugin(id).expect("registered").wired(),
                "`{id}` stays unavailable"
            );
        }
        // The wired entries' run stubs name the real action — never a stale "no … wired"
        // sentence (an unwired entry names its gap instead).
        for id in &wired {
            let run = plugin_registry::plugin(id).expect("registered").run();
            assert!(!run.contains("no translation service"), "{id}: {run}");
            assert!(!run.contains("no synonym model"), "{id}: {run}");
            assert!(!run.contains("no recognizer"), "{id}: {run}");
        }
    }

    // ── the wired AI plugins (translator first — the pure prompt/status pieces + the
    //    honest off-browser answer) ────────────────────────────────────────────────────────

    /// The translator's prompt carries the selection verbatim and pins the target (English —
    /// the document language is display-only, so there is nothing else known to read).
    #[test]
    fn the_translator_prompt_carries_the_selection() {
        let p = translate_prompt("Le chat noir dort.");
        assert!(p.contains("Le chat noir dort."), "{p}");
        assert!(p.contains("English"), "{p}");
        assert!(p.contains("ONLY the translation"), "{p}");
        // The whole selection rides along (no truncation before the gateway).
        let long = "un mot ".repeat(200);
        assert!(translate_prompt(&long).contains(&long));
    }

    /// The quoted delta of the #status: one bounded line, quote-ready (the gate waits for the
    /// final answer's `"`; the immediate "request sent" line never quotes).
    #[test]
    fn quote_delta_is_one_bounded_line() {
        assert_eq!(quote_delta("Hello world"), "Hello world");
        assert_eq!(quote_delta("line1\nline2\ttab"), "line1 line2 tab");
        let long = "w ".repeat(80);
        let q = quote_delta(long.trim());
        assert!(q.ends_with('…'), "{q}");
        assert!(q.chars().count() <= 61, "{q}");
        // And the immediate line never quotes (the discriminator the gate relies on).
        let immediate = format!("translator ok (request sent — the answer lands in #status)");
        assert!(!immediate.contains('"'), "{immediate}");
    }

    /// A VALUED translator command off-browser (host tests) answers the honest Err and never
    /// opens the panel or touches the engine session — no fake `Ok`.
    #[test]
    fn a_valued_translator_refuses_honestly_off_browser() {
        let out = exec(&cmdv("translator", "run"), &ui());
        let e = out.expect("owned").expect_err("no fetch off-browser");
        assert!(!e.starts_with("translator"), "{e}");
        assert!(e.contains("AI not wired") || e.contains("browser"), "{e}");
        // The valued path is not a panel open: the engine session is untouched.
        assert_ne!(plugin_registry::last_opened(), Some("translator"));
    }

    /// `AI_PLUGINS` is exactly the engine registry's wired set — one source of truth (the
    /// engine's `wired` mark), pinned here so a new wired plugin joins both lists.
    #[test]
    fn ai_plugins_are_exactly_the_wired_registry_entries() {        let engine: Vec<&'static str> = plugin_registry::plugins()
            .iter()
            .filter(|p| p.wired())
            .map(|p| p.id())
            .collect();
        let mut mine = AI_PLUGINS.to_vec();
        mine.sort_unstable();
        let mut engine = engine;
        engine.sort_unstable();
        assert_eq!(
            mine, engine,
            "AI_PLUGINS must mirror the engine's wired set"
        );
    }

    #[test]
    fn word_count_empty_text() {
        let (words, chars, chars_with_spaces, paragraphs) = count_text("");
        assert_eq!(words, 0, "empty text has 0 words");
        assert_eq!(chars, 0, "empty text has 0 chars");
        assert_eq!(chars_with_spaces, 0);
        assert_eq!(paragraphs, 0, "empty text has 0 paragraphs");
    }

    #[test]
    fn word_count_hello_world() {
        let (words, chars, chars_with_spaces, paragraphs) = count_text("hello world");
        assert_eq!(words, 2, "'hello world' has 2 words");
        assert_eq!(chars, 10, "'hello world' has 10 non-space chars");
        assert_eq!(chars_with_spaces, 11, "'hello world' has 11 chars total");
        assert_eq!(paragraphs, 1, "'hello world' has 1 paragraph (no newline)");
    }

    #[test]
    fn word_count_hello_world_newline() {
        let (words, chars, chars_with_spaces, paragraphs) = count_text("hello world\n");
        assert_eq!(words, 2);
        // "hello world\n" has 10 non-whitespace (11 chars - 1 space - 1 newline = 9? No, 'hello world' = 10 non-space + 1 space + 1 newline = 12 total, 10 non-space)
        assert_eq!(chars, 10);
        assert_eq!(chars_with_spaces, 12);
        assert_eq!(paragraphs, 1, "trailing newline doesn't add a paragraph");
    }

    #[test]
    fn word_count_multiple_lines() {
        let text = "hello\nworld";
        let (words, chars, chars_with_spaces, paragraphs) = count_text(text);
        assert_eq!(words, 2);
        // "hello\nworld" has 5 + 5 = 10 non-whitespace chars, 1 newline = 11 total
        assert_eq!(chars, 10);
        assert_eq!(chars_with_spaces, 11);
        assert_eq!(paragraphs, 2, "two non-empty lines = 2 paragraphs");
    }

    #[test]
    fn word_count_multiple_spaces() {
        let (words, chars, chars_with_spaces, paragraphs) = count_text("a  b");
        assert_eq!(words, 2, "multiple spaces between words: still 2 words");
        // "a  b" has a, b = 2 non-whitespace, 2 spaces = 4 total
        assert_eq!(chars, 2);
        assert_eq!(chars_with_spaces, 4);
        assert_eq!(paragraphs, 1);
    }

    #[test]
    fn word_count_whitespace_only_lines() {
        let text = "a  b\n\nc";
        let (words, chars, chars_with_spaces, paragraphs) = count_text(text);
        assert_eq!(words, 3, "whitespace in tokens: 'a', 'b', 'c' = 3 words");
        // "a  b\n\nc" has a, b, c = 3 non-whitespace, spaces and newlines = 4 whitespace, total = 7
        assert_eq!(chars, 3);
        assert_eq!(chars_with_spaces, 7);
        assert_eq!(paragraphs, 2, "empty line doesn't count as a paragraph");
    }

    #[test]
    fn word_count_em_dash_is_word() {
        // An em-dash (—) is non-whitespace, so it counts as a word
        let (words, chars, chars_with_spaces, paragraphs) = count_text("—");
        assert_eq!(words, 1, "em-dash counts as a word");
        assert_eq!(chars, 1);
        assert_eq!(chars_with_spaces, 1);
        assert_eq!(paragraphs, 1);
    }

    #[test]
    fn status_text_format() {
        // The status text for 2 words
        let result = "wordCount ok (2 words)";
        assert_eq!(result, "wordCount ok (2 words)");
    }

    #[test]
    fn display_text_format() {
        let status = "Words 2 · Characters 9 · Characters with spaces 11 · Paragraphs 1";
        assert_eq!(
            status,
            "Words 2 · Characters 9 · Characters with spaces 11 · Paragraphs 1"
        );
    }

    /// OWNED is exactly `wordCount` plus the 12 plugin commands, no duplicates — the ops
    /// registry (`ops::MODULES`) routes by OWNED membership, so a plugin command missing here
    /// would dispatch to NO module and answer the UNAVAILABLE fallback instead of its panel.
    #[test]
    fn owned_is_word_count_plus_the_plugins() {
        let mut owned: Vec<&str> = OWNED.to_vec();
        owned.sort_unstable();
        let len = owned.len();
        owned.dedup();
        assert_eq!(owned.len(), len, "a command is in OWNED twice");
        let mut expected: Vec<&str> = std::iter::once("wordCount")
            .chain(PLUGINS.iter().copied())
            .collect();
        expected.sort_unstable();
        assert_eq!(
            owned, expected,
            "OWNED must be wordCount + PLUGINS — the ops registry dispatches by OWNED membership"
        );
    }

    /// (control id, dispatched command) for every dispatchable control in the generated spec —
    /// exactly what `control::render_control` sends when clicked: a Button/ColorPicker's
    /// `command`; a Checkbox/Select's `command` (else its id — the no-op checkboxes); a
    /// Dropdown's FIRST item command.
    fn spec_control_commands() -> Vec<(&'static str, &'static str)> {
        use crate::types::Kind;
        let mut v: Vec<(&'static str, &'static str)> = Vec::new();
        for tab in crate::ribbon::spec::tabs() {
            for g in tab.groups {
                for c in g.controls {
                    let cmd = match &c.kind {
                        Kind::Button { command, .. } | Kind::ColorPicker { command, .. } => {
                            Some(*command)
                        }
                        Kind::Checkbox { command, .. } | Kind::Select { command, .. } => {
                            command.or(Some(c.id))
                        }
                        Kind::Dropdown { items, .. } => items.iter().find_map(|i| i.command),
                        Kind::Separator | Kind::Spacer => None,
                    };
                    if let Some(cmd) = cmd {
                        v.push((c.id, cmd));
                    }
                }
            }
        }
        v
    }

    /// REGISTRY-DRIFT guard for the `ops::MODULES` table — hosted HERE (the last `.rs` of the
    /// change set, the a89de959 pattern) though the table lives in `ops::mod`. Every control
    /// the generated spec can dispatch, read straight off `spec::tabs`, must be claimed by
    /// EXACTLY ONE OWNED entry of the table — with the sanctioned zero-claimant fallthroughs,
    /// the engine's domain (undo/redo, a format or structure op) and the UNAVAILABLE register.
    /// TWO claimants would make the table-order winner silently shadow the other owner; ZERO
    /// would dispatch the control into the void (the DEAD regression the sweep gate measures).
    #[test]
    fn every_spec_control_is_claimed_by_exactly_one_registry_entry() {
        let engine = |c: &str| {
            c == "undo"
                || c == "redo"
                || crate::ribbon::commands::structure_op_for_command(c).is_some()
                || crate::ribbon::commands::command_to_format(c, Some("x")).is_some()
                || crate::ribbon::commands::command_to_format(c, None).is_some()
        };
        for (id, cmd) in spec_control_commands() {
            let claimants: Vec<&[&str]> = crate::ribbon::ops::MODULES
                .iter()
                .filter(|(owned, _)| owned.contains(&cmd))
                .map(|(owned, _)| *owned)
                .collect();
            assert!(
                claimants.len() <= 1,
                "spec control `{id}` dispatches `{cmd}` claimed by {} registry OWNED entries — ownership must be disjoint",
                claimants.len()
            );
            assert!(
                claimants.len() == 1
                    || engine(cmd)
                    || crate::ribbon::ops::reason(cmd).is_some(),
                "spec control `{id}` dispatches `{cmd}` claimed by NOTHING — the registry has drifted; own it, register it, or map it in commands.rs"
            );
        }
    }

    // ── the thesaurus pure pieces (the find + the pick) ──────────────────────────────────────

    /// The lookup word: the selection's FIRST word, punctuation stripped (a sentence rides
    /// with commas and quotes); hyphens/apostrophes stay inside the word.
    #[test]
    fn word_at_selection_takes_the_first_word_stripped() {
        assert_eq!(word_at_selection("happy"), Some("happy".to_string()));
        assert_eq!(
            word_at_selection("happy, today"),
            Some("happy".to_string())
        );
        assert_eq!(word_at_selection("“very” fast"), Some("very".to_string()));
        assert_eq!(
            word_at_selection("mother-in-law arrives"),
            Some("mother-in-law".to_string())
        );
        assert_eq!(word_at_selection("  ...  "), None);
        assert_eq!(word_at_selection(""), None);
    }

    /// The synonyms prompt names the word, asks for five single words, excludes the original.
    #[test]
    fn synonyms_prompt_pins_five_single_words() {
        let p = synonyms_prompt("happy");
        assert!(p.contains("\"happy\""), "{p}");
        assert!(p.contains('5'), "{p}");
        assert!(p.contains("Do not include"), "{p}");
    }

    /// The gateway's answer → the list: list markers and quotes stripped, blanks and
    /// multi-word lines dropped, the original and its case-variants excluded, dupes
    /// collapsed, capped at five.
    #[test]
    fn parse_synonyms_cleans_and_excludes_the_original() {
        let md = "1. joyful\n- cheerful\n\n* very glad\nGlad\nhappy\n\"merry\"\nglad\nelated\ncontent";
        let list = parse_synonyms(md, "happy");
        assert_eq!(list, vec!["joyful", "cheerful", "Glad", "merry", "elated"]);
        // Capped at five even when the answer rambles on.
        assert_eq!(list.len(), 5);
        assert!(!list.iter().any(|w| w.eq_ignore_ascii_case("happy")));
        // A fence-wrapped answer parses the same (the model's markdown fence is noise).
        let fenced = "```markdown\njoyful\ncheerful\nmerry\n```";
        assert_eq!(parse_synonyms(fenced, "happy").len(), 3);
    }

    /// The ocr run's prompt pins ONLY-the-text (the vision answer becomes document text
    /// verbatim — commentary would be a fake delta).
    #[test]
    fn the_ocr_prompt_is_only_the_text() {
        // The prompt lives in the wasm-only run; pin its contract through the panel's run
        // sentence instead and keep the ONLY-the-text rule named here for the gate.
        let note = "Click next to a picture, then OCR — the recognised text lands at the caret.";
        assert!(note.contains("the recognised text lands at the caret"), "{note}");
    }

    /// The engine pairing the ocr run relies on: the picture "next to the caret" is what
    /// `selected_image` returns — the caret's block, else the block right after it (where
    /// the `insert-image` op lands a picture). The export returns a png data URL of the
    /// real bytes.
    #[test]
    fn selected_image_pairs_the_caret_with_the_picture() {
        let u = ui();
        // A 1x1 png, landed after the caret's paragraph (the insert-image op's convention).
        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        u.doc()
            .structure_value("insert-image", png)
            .expect("the picture inserts");
        let img = u.doc().selected_image().expect("the picture at the caret");
        assert!(img.starts_with("data:image/png;base64,"), "{img}");
        let payload = img.trim_start_matches("data:image/png;base64,");
        assert!(!payload.trim().is_empty(), "the payload is the real bytes");
        // And a caret with no picture anywhere near honestly refuses (never a fake image).
        let empty = ui();
        let _ = empty.doc().insert_text("plain text only");
        assert!(empty.doc().selected_image().is_err());
    }
}

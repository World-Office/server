//! word-dom — the Pivot-1 spike: a `contenteditable` semantic-DOM Word editor whose every edit
//! is a `wo_ooxml_ops::DocOp`. The browser owns layout, caret, selection, IME and scrolling;
//! Rust owns the model. The DOM is a *projection* of the model that is reconciled in place
//! (never re-rendered wholesale), so the caret survives every keystroke — the kill criterion.

mod dom;

use std::cell::RefCell;

use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement};

use dom::{Caret, DomCtx, caret_dom, caret_to_model, reconcile_para};
use wo_ooxml::OoxmlParser;
use wo_ooxml::model::{DocxBlock, DocxBody, OoxmlDocument};
use wo_ooxml_ops::{DocModel, DocOp, RunAttrs};

/// The parity fixture — a running footer, a field TOC and an anchored comment; see
/// `ribbon-leptos/tests/fixture/make-fixture.py`. Embedded so the spike boots offline.
const FIXTURE_DOCX: &[u8] = include_bytes!("../../ribbon-leptos/tests/fixture/rich-fixture.docx");

thread_local! {
    /// The model. Every `DocOp` goes through here; the DOM is rebuilt from it after each op.
    static BODY: RefCell<DocxBody> = RefCell::new(DocxBody::new());
    /// Undo stack of inverse ops (the ops crate returns the inverse of every apply).
    static UNDO: RefCell<Vec<DocOp>> = const { RefCell::new(Vec::new()) };
    static REDO: RefCell<Vec<DocOp>> = const { RefCell::new(Vec::new()) };
    static DOM: RefCell<DomCtx> = RefCell::new(DomCtx::default());
    /// The status line IS a Leptos signal — a plain thread_local String is invisible to the
    /// reactivity (the spike's 4th finding: the status never updated although every op ran).
    static STATUS: RwSignal<String> = RwSignal::new(String::new());
}

fn set_status(s: impl Into<String>) {
    STATUS.with(|st| st.set(s.into()));
}

fn status() -> String {
    STATUS.with(|st| st.get())
}

/// Apply an op to the model, reconcile the DOM in place, restore the caret. Returns the inverse.
fn apply(op: DocOp) -> Result<DocOp, String> {
    let inverse = BODY.with(|b| {
        let mut b = b.borrow_mut();
        DocModel { body: &mut b }
            .apply(&op)
            .map_err(|e| e.to_string())
    })?;
    DOM.with(|dom| {
        let mut dom = dom.borrow_mut();
        dom.revision += 1;
        // Paragraph count changed (Enter / merge): re-render the whole page — rare, so a
        // caret restore through the model offset is acceptable here.
        let rendered = dom.rendered_blocks;
        let now = BODY.with(|b| b.borrow().blocks.len());
        let body = BODY.with(|b| b.borrow().clone());
        if rendered != now {
            dom.render_all(&body);
        } else {
            reconcile_para(&mut dom, &body);
        }
    });
    Ok(inverse)
}

/// Where the caret is, in model coordinates; `None` when it is outside the page.
fn model_caret() -> Option<Caret> {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    page.as_ref().and_then(caret_to_model)
}

/// Set the caret from model coordinates after an edit.
fn restore_caret(c: Caret) {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    if let Some(page) = page {
        caret_dom(&page, c);
    }
}

/// `beforeinput` — THE editing path. Every edit is intercepted, turned into a `DocOp`, and
/// the browser's own DOM mutation is cancelled (`prevent_default`), so the DOM can never
/// drift from the model.
fn on_beforeinput(ev: web_sys::InputEvent) {
    let input_type = ev.input_type();
    // Cancel the browser's own mutation FIRST: whatever happens below, the DOM must never
    // drift from the model. (An early return before this line was the spike's second finding:
    // the native insertion went through and the caret-restore then fought it.)
    ev.prevent_default();
    let Some(c) = model_caret() else {
        set_status("caret not in a block");
        return;
    };
    let mut merge_caret: Option<usize> = None;
    let result = (|| -> Result<DocOp, String> {
        match input_type.as_str() {
            "insertText" => {
                let text = ev.data().unwrap_or_default();
                // One op per character keeps undo granular and mirrors the engine's own path.
                // The offset ADVANCES with each char — inserting every char at the caret the
                // event started with reverses multi-char insertions (the spike's 3rd finding).
                let mut offset = c.offset;
                let mut last = None;
                for ch in text.chars() {
                    last = Some(apply(DocOp::InsertText {
                        para: c.block,
                        char: offset,
                        text: ch.to_string(),
                    })?);
                    offset += 1;
                }
                last.ok_or_else(|| "insertText without data".to_string())
            }
            "insertReplacementText" => apply(DocOp::InsertText {
                para: c.block,
                char: c.offset,
                text: ev.data().unwrap_or_default(),
            }),
            "insertParagraph" => apply(DocOp::SplitParagraph {
                para: c.block,
                char: c.offset,
            }),
            "deleteContentBackward" => {
                if c.offset > 0 {
                    apply(DocOp::DeleteText {
                        para: c.block,
                        start_char: c.offset - 1,
                        end_char: c.offset,
                    })
                } else if c.block > 0 {
                    // The caret lands at the join point: the previous paragraph's length
                    // BEFORE the merge (the spike's 5th finding: it went to 0, so the next
                    // Backspace hit the document start instead of the joined text).
                    merge_caret = Some(para_len(c.block - 1));
                    apply(DocOp::MergeWithPrevious { para: c.block })
                } else {
                    return Err("delete at document start".into());
                }
            }
            "deleteContentForward" => {
                let len = para_len(c.block);
                if c.offset < len {
                    apply(DocOp::DeleteText {
                        para: c.block,
                        start_char: c.offset,
                        end_char: c.offset + 1,
                    })
                } else {
                    return Err("delete at paragraph end".into());
                }
            }
            "deleteWordBackward" => {
                let (s, e) = word_range(c.block, c.offset, true);
                apply(DocOp::DeleteText {
                    para: c.block,
                    start_char: s,
                    end_char: e,
                })
            }
            "deleteWordForward" => {
                let (s, e) = word_range(c.block, c.offset, false);
                apply(DocOp::DeleteText {
                    para: c.block,
                    start_char: s,
                    end_char: e,
                })
            }
            // Everything else (historyUndo/Redo, formatBold…) is handled by the keydown
            // interceptor or deliberately left to the browser's native behaviour in the
            // spike; `insertFromPaste` is the `paste` event, not here.
            other => return Err(format!("unhandled beforeinput {other}")),
        }
    })();
    match result {
        Ok(inverse) => {
            UNDO.with(|u| u.borrow_mut().push(inverse));
            REDO.with(|r| r.borrow_mut().clear());
            // The model knows where the caret must be. NEVER read it back from the DOM here:
            // Chrome may still be holding its pre-event selection when this runs.
            let new_offset = match input_type.as_str() {
                "insertText" | "insertReplacementText" => {
                    c.offset + ev.data().map(|d| d.chars().count()).unwrap_or(0)
                }
                "deleteContentBackward" => merge_caret.unwrap_or(c.offset.saturating_sub(1)),
                "deleteWordBackward" => word_range(c.block, c.offset, true).0,
                "deleteContentForward" | "deleteWordForward" => c.offset,
                "insertParagraph" => 0,
                _ => c.offset,
            };
            // Enter / merge changed the block count: the caret goes to the start of the new
            // paragraph (split) or stays at the merge point.
            let block = match input_type.as_str() {
                "insertParagraph" => c.block + 1,
                "deleteContentBackward" if merge_caret.is_some() => c.block - 1,
                _ => c.block,
            };
            restore_caret(Caret {
                block,
                offset: new_offset,
            });
            set_status(input_type);
        }
        Err(e) => set_status(e),
    }
}

/// `paste` — rich HTML through `wo-html` → `HtmlToDocxConverter` is the day-2 target; the
/// spike takes `text/plain` (and keeps the HTML path visible for the follow-up).
fn on_paste(ev: web_sys::ClipboardEvent) {
    ev.prevent_default();
    let Some(c) = model_caret() else { return };
    let Some(dt) = ev.clipboard_data() else {
        return;
    };
    let text = dt.get_data("text/plain").unwrap_or_default();
    let mut last = None;
    let mut offset = c.offset;
    for ch in text.chars() {
        match apply(DocOp::InsertText {
            para: c.block,
            char: offset,
            text: ch.to_string(),
        }) {
            Ok(inv) => last = Some(inv),
            Err(e) => {
                set_status(e);
                return;
            }
        }
        offset += 1;
    }
    if let Some(inv) = last {
        UNDO.with(|u| u.borrow_mut().push(inv));
    }
    restore_caret(Caret {
        block: c.block,
        offset: c.offset + text.chars().count(),
    });
    set_status("paste");
}

/// Ctrl/⌘+B/I/U and Ctrl/⌘+Z / Shift+Z — the format toggles go through `FormatRun`.
fn on_keydown(ev: web_sys::KeyboardEvent) {
    let (ctrl, key) = (ev.ctrl_key() || ev.meta_key(), ev.key());
    if !ctrl {
        return;
    }
    match key.as_str() {
        "b" | "i" | "u" => {
            let Some(c) = model_caret() else { return };
            let Some((s, e)) = selection_range(&c) else {
                return;
            };
            ev.prevent_default();
            let attrs = match key.as_str() {
                "b" => RunAttrs {
                    bold: Some(!run_is_bold(c.block, s)),
                    ..Default::default()
                },
                "i" => RunAttrs {
                    italic: Some(!run_is_italic(c.block, s)),
                    ..Default::default()
                },
                _ => RunAttrs {
                    underline: (!run_is_underlined(c.block, s))
                        .then_some(wo_ooxml::model::UnderlineType::Single),
                    ..Default::default()
                },
            };
            match apply(DocOp::FormatRun {
                para: c.block,
                start_char: s,
                end_char: e,
                attrs,
            }) {
                Ok(inv) => {
                    UNDO.with(|u| u.borrow_mut().push(inv));
                    set_status(key);
                }
                Err(e) => set_status(e),
            }
        }
        "z" => {
            ev.prevent_default();
            if ev.shift_key() {
                if let Some(op) = REDO.with(|r| r.borrow_mut().pop()) {
                    if let Ok(inv) = apply(op) {
                        UNDO.with(|u| u.borrow_mut().push(inv));
                    }
                }
            } else if let Some(op) = UNDO.with(|u| u.borrow_mut().pop()) {
                if let Ok(inv) = apply(op) {
                    REDO.with(|r| r.borrow_mut().push(inv));
                }
            }
        }
        _ => {}
    }
}

fn para_len(block: usize) -> usize {
    BODY.with(|b| match b.borrow().blocks.get(block) {
        Some(DocxBlock::Paragraph(p)) => p.runs.iter().map(|r| r.text.chars().count()).sum(),
        _ => 0,
    })
}

/// Word boundary for Ctrl/⌘+Backspace/Delete — a simple split on whitespace/punctuation.
fn word_range(block: usize, offset: usize, backward: bool) -> (usize, usize) {
    let text: Vec<char> = paragraph_text(block).chars().collect();
    let n = text.len();
    let is_w = |c: char| c.is_whitespace() || c.is_ascii_punctuation();
    if backward {
        let mut s = offset.min(n);
        while s > 0 && is_w(text[s - 1]) {
            s -= 1;
        }
        while s > 0 && !is_w(text[s - 1]) {
            s -= 1;
        }
        (s, offset.min(n))
    } else {
        let mut e = offset.min(n);
        while e < n && is_w(text[e]) {
            e += 1;
        }
        while e < n && !is_w(text[e]) {
            e += 1;
        }
        (offset.min(n), e)
    }
}

fn paragraph_text(block: usize) -> String {
    BODY.with(|b| match b.borrow().blocks.get(block) {
        Some(DocxBlock::Paragraph(p)) => p.runs.iter().map(|r| r.text.as_str()).collect(),
        _ => String::new(),
    })
}

/// The DOM selection as a model range in ONE paragraph (the spike's scope).
fn selection_range(c: &Caret) -> Option<(usize, usize)> {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    page.as_ref()
        .and_then(dom::selection_to_model)
        .map(|r| match r {
            dom::ModelRange::Within { block, start, end } if block == c.block => {
                (start.min(end), start.max(end))
            }
            _ => (c.offset, c.offset),
        })
}

fn run_is_bold(block: usize, at: usize) -> bool {
    BODY.with(|b| run_attr_at(&b.borrow(), block, at, |r| r.bold))
}

fn run_is_italic(block: usize, at: usize) -> bool {
    BODY.with(|b| run_attr_at(&b.borrow(), block, at, |r| r.italic))
}

fn run_is_underlined(block: usize, at: usize) -> bool {
    BODY.with(|b| run_attr_at(&b.borrow(), block, at, |r| r.underline.is_some()))
}

fn run_attr_at(
    body: &DocxBody,
    block: usize,
    at: usize,
    f: impl Fn(&wo_ooxml::model::DocxRun) -> bool,
) -> bool {
    let Some(DocxBlock::Paragraph(p)) = body.blocks.get(block) else {
        return false;
    };
    let mut off = 0usize;
    for r in &p.runs {
        let len = r.text.chars().count();
        if at < off + len || (len == 0 && at == off) {
            return f(r);
        }
        off += len;
    }
    p.runs.last().map(f).unwrap_or(false)
}

/// Open DOCX bytes: parse → model → DOM.
#[wasm_bindgen]
pub fn open_docx(bytes: &[u8]) -> Result<(), JsValue> {
    let doc = OoxmlParser::new()
        .parse(bytes)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    let body = doc.docx_body.clone().unwrap_or_default();
    BODY.with(|b| *b.borrow_mut() = body);
    UNDO.with(|u| u.borrow_mut().clear());
    REDO.with(|r| r.borrow_mut().clear());
    let body = BODY.with(|b| b.borrow().clone());
    DOM.with(|dom| dom.borrow_mut().render_all(&body));
    set_status(format!(
        "opened {} blocks",
        BODY.with(|b| b.borrow().blocks.len())
    ));
    Ok(())
}

/// The edited document as DOCX bytes (what Save sends).
fn current_docx() -> Result<Vec<u8>, String> {
    let doc = OoxmlDocument {
        format: wo_ooxml::model::OoxmlFormat::Docx,
        version: "1.0".into(),
        content_types: vec![],
        main_part: Some("word/document.xml".into()),
        shared_strings: vec![],
        part_count: 0,
        core_properties: Default::default(),
        relationships: vec![],
        docx_body: Some(BODY.with(|b| b.borrow().clone())),
        xlsx_workbook: None,
    };
    wo_ooxml::OoxmlSerializer::new()
        .serialize(&doc)
        .map_err(|e| e.to_string())
}

/// Save to the docserver (`PUT /api/documents/{id}`) when a session doc is open; otherwise
/// download. Kept honest: no session → an honest error, never a fake success.
#[wasm_bindgen]
pub async fn save() -> Result<(), JsValue> {
    let bytes = current_docx().map_err(|e| JsValue::from_str(&e))?;
    let id = crate::doc_id();
    let base = crate::docserver_base();
    if let Some(id) = id {
        let url = format!("{base}/api/documents/{id}");
        let resp = fetch(&url, "PUT", &bytes).await?;
        if !resp.ok() {
            return Err(JsValue::from_str(&format!("save: HTTP {}", resp.status())));
        }
        set_status("saved");
        Ok(())
    } else {
        download("document.docx", &bytes);
        set_status("downloaded");
        Ok(())
    }
}

fn doc_id() -> Option<String> {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .and_then(|q| {
            q.trim_start_matches('?')
                .split('&')
                .find_map(|kv| kv.strip_prefix("doc_id="))
                .map(str::to_string)
        })
}

fn docserver_base() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default()
}

async fn fetch(url: &str, method: &str, body: &[u8]) -> Result<web_sys::Response, JsValue> {
    let opts = web_sys::RequestInit::new();
    opts.set_method(method);
    opts.set_body(&js_sys::Uint8Array::from(body));
    let req = web_sys::Request::new_with_str_and_init(url, &opts)?;
    web_sys::window()
        .unwrap()
        .fetch_with_request(&req)
        .await
        .map(JsValue::from)
        .map(|v| v.unchecked_into())
}

fn download(name: &str, bytes: &[u8]) {
    let Some(w) = web_sys::window() else { return };
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let blob = match web_sys::Blob::new_with_u8_array_sequence(&parts) {
        Ok(b) => b,
        Err(_) => return,
    };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Some(doc) = w.document() {
        if let Ok(a) = doc.create_element("a") {
            let _ = a.set_attribute("href", &url);
            let _ = a.set_attribute("download", name);
            if let Some(h) = a.dyn_ref::<HtmlElement>() {
                h.click();
            }
        }
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

/// Attach the editing listeners the house way (wo-editor-shell `coedit.rs`, `editor.rs`):
/// a raw `Closure` on the element, forgotten for the page's lifetime. Leptos's typed
/// `on:beforeinput` did NOT fire for this surface in the browser — the spike's first finding.
fn attach_editing_listeners(page: &Element) {
    let bi = Closure::<dyn FnMut(web_sys::InputEvent)>::wrap(Box::new(on_beforeinput));
    page.add_event_listener_with_callback("beforeinput", bi.as_ref().unchecked_ref())
        .ok();
    bi.forget();
    let paste = Closure::<dyn FnMut(web_sys::ClipboardEvent)>::wrap(Box::new(on_paste));
    page.add_event_listener_with_callback("paste", paste.as_ref().unchecked_ref())
        .ok();
    paste.forget();
    let kd = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::wrap(Box::new(on_keydown));
    page.add_event_listener_with_callback("keydown", kd.as_ref().unchecked_ref())
        .ok();
    kd.forget();
}

#[component]
fn PageDom() -> impl IntoView {
    let page = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        page.with(|p| {
            let el: Element = p
                .clone()
                .expect("node_ref mounted")
                .dyn_into()
                .expect("node_ref is a <div>");
            attach_editing_listeners(&el);
            DOM.with(|dom| {
                let mut dom = dom.borrow_mut();
                dom.page = Some(el);
                if dom.rendered_blocks == 0 {
                    let body = BODY.with(|b| b.borrow().clone());
                    dom.render_all(&body);
                }
            });
        });
    });
    view! {
        <header>
            <button on:click=move |_| { let _ = save_async(); }>"Save"</button>
            <button on:click=move |_| { UNDO.with(|u| { if let Some(op) = u.borrow_mut().pop() { if let Ok(inv) = apply(op) { REDO.with(|r| r.borrow_mut().push(inv)); } } }); }>"Undo"</button>
            <button on:click=move |_| { REDO.with(|r| { if let Some(op) = r.borrow_mut().pop() { if let Ok(inv) = apply(op) { UNDO.with(|u| u.borrow_mut().push(inv)); } } }); }>"Redo"</button>
            <span class="sep"></span>
            <button on:click=move |_| toggle_format(|r| r.bold, |b| RunAttrs { bold: Some(b), ..Default::default() })>"B"</button>
            <button on:click=move |_| toggle_format(|r| r.italic, |i| RunAttrs { italic: Some(i), ..Default::default() })>"I"</button>
            <button on:click=move |_| toggle_format(|r| r.underline.is_some(), |u| RunAttrs { underline: u.then_some(wo_ooxml::model::UnderlineType::Single), ..Default::default() })>"U"</button>
            <span id="status">{move || status()}</span>
        </header>
        <div id="pages">
            // THE page: a contenteditable div. `on:beforeinput` is the editing path; the
            // browser's own mutation is always cancelled (`prevent_default` in the handler).
            <div class="page" contenteditable="true" spellcheck="false" node_ref=page></div>
        </div>
    }
}

fn toggle_format(is: fn(&wo_ooxml::model::DocxRun) -> bool, make: fn(bool) -> RunAttrs) {
    let Some(c) = model_caret() else { return };
    let Some((s, e)) = selection_range(&c) else {
        return;
    };
    let body = BODY.with(|b| b.borrow().clone());
    let attrs = make(!run_attr_at(&body, c.block, s, is));
    match apply(DocOp::FormatRun {
        para: c.block,
        start_char: s,
        end_char: e,
        attrs,
    }) {
        Ok(inv) => {
            UNDO.with(|u| u.borrow_mut().push(inv));
            set_status("format");
        }
        Err(e) => set_status(e),
    }
}

fn save_async() {
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = save().await {
            set_status(e.as_string().unwrap_or_else(|| "save failed".into()));
        }
    });
}

/// The DOM root for the status line probes (the spike's one test hook).
#[wasm_bindgen]
pub fn wo_status() -> String {
    status()
}

/// Diagnostic: where the mapping thinks the caret is (JSON), or why it bailed.
#[wasm_bindgen]
pub fn wo_caret() -> String {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    let Some(page) = page else {
        return "no page".into();
    };
    match caret_to_model(&page) {
        Some(c) => format!("{}:{}", c.block, c.offset),
        None => {
            let sel = web_sys::window().and_then(|w| w.get_selection().ok().flatten());
            let desc = match sel {
                None => "no selection".to_string(),
                Some(s) if s.range_count() == 0 => "no ranges".to_string(),
                Some(s) => {
                    let r = s.get_range_at(0).ok();
                    match r.and_then(|r| r.end_container().ok()) {
                        Some(n) => format!(
                            "container node_type={} name={:?} in_page={}",
                            n.node_type(),
                            n.node_name(),
                            page.contains(Some(&n))
                        ),
                        None => "no end container".to_string(),
                    }
                }
            };
            format!("caret unmapped: {desc}")
        }
    }
}

/// Model truth for tests: the body as JSON.
#[wasm_bindgen]
pub fn wo_model() -> String {
    BODY.with(|b| serde_json::to_string(&*b.borrow()).unwrap_or_default())
}

#[wasm_bindgen]
pub fn wo_dom_text() -> String {
    DOM.with(|dom| {
        dom.borrow()
            .page
            .as_ref()
            .map(|p| p.text_content().unwrap_or_default())
            .unwrap_or_default()
    })
}

#[component]
fn App() -> impl IntoView {
    view! { <PageDom /> }
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn mount() {
    console_error_panic_hook::set_once();
    // `?doc=<url>` loads a document by URL; otherwise the embedded fixture.
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    let doc_url = query
        .trim_start_matches('?')
        .split('&')
        .find_map(|kv| kv.strip_prefix("doc="))
        .map(str::to_string);
    match doc_url {
        Some(url) => {
            let url = url.to_string();
            wasm_bindgen_futures::spawn_local(async move {
                match fetch_bytes(&url).await {
                    Ok(bytes) => {
                        let _ = open_docx(&bytes);
                    }
                    Err(e) => set_status(e.as_string().unwrap_or_else(|| "load failed".into())),
                }
                mount_at();
            });
        }
        None => {
            let _ = open_docx(FIXTURE_DOCX);
            mount_at();
        }
    }
}

fn mount_at() {
    leptos::mount::mount_to_body(move || view! { <App /> });
}

async fn fetch_bytes(url: &str) -> Result<Vec<u8>, JsValue> {
    let resp: web_sys::Response = web_sys::window()
        .unwrap()
        .fetch_with_str(url)
        .await?
        .unchecked_into();
    let buf = wasm_bindgen_futures::JsFuture::from(resp.array_buffer()?).await?;
    let _ = &buf;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

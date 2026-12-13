//! word-dom — the Pivot-1 spike: a `contenteditable` semantic-DOM Word editor whose every edit
//! is a `wo_ooxml_ops::DocOp`. The browser owns layout, caret, selection, IME and scrolling;
//! Rust owns the model. The DOM is a *projection* of the model that is reconciled in place
//! (never re-rendered wholesale), so the caret survives every keystroke — the kill criterion.

mod dom;

use std::cell::{Cell, RefCell};

use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement};

use dom::{
    Caret, DomCtx, ModelRange, Target, caret_dom, caret_range, caret_to_model, count_paras,
    get_para, reconcile_para, sel_dom, selection_to_model,
};
use wo_ooxml::OoxmlParser;
use wo_ooxml::model::{DocxBody, OoxmlDocument};
use wo_ooxml_ops::{DocModel, DocOp, RunAttrs};

/// The parity fixture — a running footer, a field TOC and an anchored comment; see
/// `ribbon-leptos/tests/fixture/make-fixture.py`. Embedded so the spike boots offline.
const FIXTURE_DOCX: &[u8] = include_bytes!("../../ribbon-leptos/tests/fixture/rich-fixture.docx");

/// One history entry: the op that inverts the edit, and the selection the edit replaced. Undo
/// brings that selection back — the letter flow caught the caret landing at the paragraph end
/// after an undo instead of where the undone edit happened.
struct Step {
    inverse: DocOp,
    before: Option<ModelRange>,
}

thread_local! {
    /// The model. Every `DocOp` goes through here; the DOM is rebuilt from it after each op.
    static BODY: RefCell<DocxBody> = RefCell::new(DocxBody::new());
    /// History, newest last: `UNDO` inverts edits, `REDO` inverts undos.
    static UNDO: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
    static REDO: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
    static DOM: RefCell<DomCtx> = RefCell::new(DomCtx::default());
    /// The status line IS a Leptos signal — a plain thread_local String is invisible to the
    /// reactivity (the spike's 4th finding: the status never updated although every op ran).
    static STATUS: RwSignal<String> = RwSignal::new(String::new());
    /// Active IME composition start caret; `Some` while the browser owns preedit rendering.
    static COMPOSING: Cell<Option<Caret>> = const { Cell::new(None) };
}

fn target_para(target: Target) -> usize {
    match target {
        Target::Body(i) => i,
        Target::Cell { para, .. } => para,
    }
}

fn wrap_op(target: Target, op: DocOp) -> DocOp {
    match target {
        Target::Body(_) => op,
        Target::Cell {
            table, row, cell, ..
        } => DocOp::InCell {
            table,
            row,
            cell,
            op: Box::new(op),
        },
    }
}

fn next_para(target: Target) -> Target {
    match target {
        Target::Body(i) => Target::Body(i + 1),
        Target::Cell {
            table,
            row,
            cell,
            para,
        } => Target::Cell {
            table,
            row,
            cell,
            para: para + 1,
        },
    }
}

fn prev_para(target: Target) -> Option<Target> {
    match target {
        Target::Body(i) if i > 0 => Some(Target::Body(i - 1)),
        Target::Cell {
            table,
            row,
            cell,
            para,
        } if para > 0 => Some(Target::Cell {
            table,
            row,
            cell,
            para: para - 1,
        }),
        _ => None,
    }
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
        // Paragraph count changed (Enter / merge, in body or cell): re-render the page — rare,
        // so a caret restore through the model offset is acceptable here.
        let rendered = dom.rendered_paras;
        let body = BODY.with(|b| b.borrow().clone());
        if rendered != count_paras(&body) {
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

/// The selection as it is now, in model coordinates — taken BEFORE an edit changes the DOM.
fn selection_before() -> Option<ModelRange> {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    page.as_ref().and_then(selection_to_model)
}

/// Bring a remembered selection back. A selection across paragraphs is not restored (the
/// format and paste paths act within one paragraph).
fn restore_selection(sel: Option<ModelRange>) {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    if let Some(page) = page
        && let Some(ModelRange::Within { target, start, end }) = sel
    {
        sel_dom(&page, target, start, end);
    }
}

/// An edit landed in the document: it can be undone, and redo starts anew.
fn record(inverse: DocOp, before: Option<ModelRange>) {
    UNDO.with(|u| u.borrow_mut().push(Step { inverse, before }));
    REDO.with(|r| r.borrow_mut().clear());
}

/// Undo (`Ctrl+Z`) / redo (`Ctrl+Shift+Z`) — the keyboard and the toolbar share this path. The
/// selection the undone edit replaced comes back; the selection it displaces is remembered for
/// the way back.
fn history(redo: bool) {
    let displaced = selection_before();
    let step = if redo {
        REDO.with(|r| r.borrow_mut().pop())
    } else {
        UNDO.with(|u| u.borrow_mut().pop())
    };
    let Some(step) = step else {
        return;
    };
    if let Ok(inverse) = apply(step.inverse) {
        let back = Step {
            inverse,
            before: displaced,
        };
        if redo {
            UNDO.with(|u| u.borrow_mut().push(back));
        } else {
            REDO.with(|r| r.borrow_mut().push(back));
        }
    }
    restore_selection(step.before);
}

/// Typing, pasting or deleting over a selection acts on the selection, as in every editor: the
/// selection is deleted first and `Some(where the replacement starts)` is returned. Undone, the
/// letters go back one by one and the selection comes back last (Word undoes a replacement in
/// one step — not yet).
fn replace_selection(before: &Option<ModelRange>, c: &Caret) -> Result<Option<usize>, String> {
    let Some(ModelRange::Within { target, start, end }) = before else {
        return Ok(None);
    };
    if *target != c.target || *end <= *start {
        return Ok(None);
    }
    apply(wrap_op(
        *target,
        DocOp::DeleteText {
            para: target_para(*target),
            start_char: *start,
            end_char: *end,
        },
    ))
    .map(|inv| {
        record(inv, before.clone());
        Some(*start)
    })
}

/// `beforeinput` — THE editing path. Every edit is intercepted, turned into a `DocOp`, and
/// the browser's own DOM mutation is cancelled (`prevent_default`), so the DOM can never
/// drift from the model. Exception: during an active IME composition (`compositionstart` ..
/// `compositionend`), the browser renders preedit natively and `compositionend` commits the
/// final string into the model and reconciles the DOM back to canonical spans.
fn on_beforeinput(ev: web_sys::InputEvent) {
    let input_type = ev.input_type();
    if input_type == "insertCompositionText" || COMPOSING.with(|c| c.get().is_some()) {
        return;
    }
    // Cancel the browser's own mutation FIRST: whatever happens below, the DOM must never
    // drift from the model. (An early return before this line was the spike's second finding:
    // the native insertion went through and the caret-restore then fought it.)
    ev.prevent_default();
    let Some(c) = model_caret() else {
        set_status("caret not in a block");
        return;
    };
    let mut c = c;
    let mut before = selection_before();
    let mut replaced = false;
    if matches!(
        input_type.as_str(),
        "insertText"
            | "insertReplacementText"
            | "insertParagraph"
            | "deleteContentBackward"
            | "deleteContentForward"
    ) {
        match replace_selection(&before, &c) {
            Ok(Some(at)) => {
                c.offset = at;
                before = Some(caret_range(c));
                replaced = true;
            }
            Ok(None) => {}
            Err(e) => {
                set_status(e);
                return;
            }
        }
    }
    // Backspace or Delete over a selection: the deletion is the whole edit.
    if replaced
        && matches!(
            input_type.as_str(),
            "deleteContentBackward" | "deleteContentForward"
        )
    {
        restore_caret(c);
        set_status(input_type);
        return;
    }
    let para = target_para(c.target);
    let mut merge_caret: Option<(Target, usize)> = None;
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
                    last = Some(apply(wrap_op(
                        c.target,
                        DocOp::InsertText {
                            para,
                            char: offset,
                            text: ch.to_string(),
                        },
                    ))?);
                    offset += 1;
                }
                last.ok_or_else(|| "insertText without data".to_string())
            }
            "insertReplacementText" => apply(wrap_op(
                c.target,
                DocOp::InsertText {
                    para,
                    char: c.offset,
                    text: ev.data().unwrap_or_default(),
                },
            )),
            "insertParagraph" => apply(wrap_op(
                c.target,
                DocOp::SplitParagraph {
                    para,
                    char: c.offset,
                },
            )),
            "deleteContentBackward" => {
                if c.offset > 0 {
                    apply(wrap_op(
                        c.target,
                        DocOp::DeleteText {
                            para,
                            start_char: c.offset - 1,
                            end_char: c.offset,
                        },
                    ))
                } else if let Some(prev) = prev_para(c.target) {
                    // The caret lands at the join point: the previous paragraph's length
                    // BEFORE the merge (the spike's 5th finding: it went to 0, so the next
                    // Backspace hit the document start instead of the joined text).
                    merge_caret = Some((prev, para_len(prev)));
                    apply(wrap_op(c.target, DocOp::MergeWithPrevious { para }))
                } else {
                    return Err(match c.target {
                        Target::Body(_) => "delete at document start".into(),
                        Target::Cell { .. } => "delete at cell start".into(),
                    });
                }
            }
            "deleteContentForward" => {
                let len = para_len(c.target);
                if c.offset < len {
                    apply(wrap_op(
                        c.target,
                        DocOp::DeleteText {
                            para,
                            start_char: c.offset,
                            end_char: c.offset + 1,
                        },
                    ))
                } else {
                    return Err("delete at paragraph end".into());
                }
            }
            "deleteWordBackward" => {
                let (s, e) = word_range(c.target, c.offset, true);
                apply(wrap_op(
                    c.target,
                    DocOp::DeleteText {
                        para,
                        start_char: s,
                        end_char: e,
                    },
                ))
            }
            "deleteWordForward" => {
                let (s, e) = word_range(c.target, c.offset, false);
                apply(wrap_op(
                    c.target,
                    DocOp::DeleteText {
                        para,
                        start_char: s,
                        end_char: e,
                    },
                ))
            }
            // Everything else (historyUndo/Redo, formatBold…) is handled by the keydown
            // interceptor or deliberately left to the browser's native behaviour in the
            // spike; `insertFromPaste` is the `paste` event, not here.
            other => return Err(format!("unhandled beforeinput {other}")),
        }
    })();
    match result {
        Ok(inverse) => {
            record(inverse, before);
            // The model knows where the caret must be. NEVER read it back from the DOM here:
            // Chrome may still be holding its pre-event selection when this runs.
            let (target, new_offset) = match input_type.as_str() {
                "insertText" | "insertReplacementText" => (
                    c.target,
                    c.offset + ev.data().map(|d| d.chars().count()).unwrap_or(0),
                ),
                "deleteContentBackward" => {
                    merge_caret.unwrap_or((c.target, c.offset.saturating_sub(1)))
                }
                "deleteWordBackward" => (c.target, word_range(c.target, c.offset, true).0),
                "deleteContentForward" | "deleteWordForward" => (c.target, c.offset),
                "insertParagraph" => (next_para(c.target), 0),
                _ => (c.target, c.offset),
            };
            restore_caret(Caret {
                target,
                offset: new_offset,
            });
            set_status(input_type);
        }
        Err(e) => set_status(e),
    }
}

fn on_compositionstart(_ev: web_sys::CompositionEvent) {
    COMPOSING.with(|c| c.set(model_caret()));
}

fn on_compositionend(ev: web_sys::CompositionEvent) {
    let Some(start) = COMPOSING.with(|c| c.take()) else {
        return;
    };
    let text = ev.data().unwrap_or_default();
    // Always invalidate the paragraph's cached signature so reconcile replaces the browser's
    // native preedit DOM nodes with the canonical model spans (even if composition cancelled).
    DOM.with(|dom| dom.borrow().invalidate_para(start.target));
    if text.is_empty() {
        let body = BODY.with(|b| b.borrow().clone());
        DOM.with(|dom| reconcile_para(&mut dom.borrow_mut(), &body));
        restore_caret(start);
        set_status("compositioncancel");
        return;
    }
    let op = wrap_op(
        start.target,
        DocOp::InsertText {
            para: target_para(start.target),
            char: start.offset,
            text: text.clone(),
        },
    );
    match apply(op) {
        Ok(inv) => {
            record(inv, Some(caret_range(start)));
            restore_caret(Caret {
                target: start.target,
                offset: start.offset + text.chars().count(),
            });
            set_status("compositionend");
        }
        Err(e) => {
            let body = BODY.with(|b| b.borrow().clone());
            DOM.with(|dom| reconcile_para(&mut dom.borrow_mut(), &body));
            restore_caret(start);
            set_status(e);
        }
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
    let text = dt
        .get_data("text/plain")
        .unwrap_or_default()
        .replace('\r', "");
    let mut c = c;
    match replace_selection(&selection_before(), &c) {
        Ok(Some(at)) => c.offset = at,
        Ok(None) => {}
        Err(e) => {
            set_status(e);
            return;
        }
    }
    let mut target = c.target;
    let mut offset = c.offset;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            // A line break in pasted text starts a new paragraph, as in Word — never a raw
            // newline inside a run.
            match apply(wrap_op(
                target,
                DocOp::SplitParagraph {
                    para: target_para(target),
                    char: offset,
                },
            )) {
                Ok(inv) => record(inv, Some(caret_range(Caret { target, offset }))),
                Err(e) => {
                    set_status(e);
                    return;
                }
            }
            target = next_para(target);
            offset = 0;
        }
        for ch in line.chars() {
            match apply(wrap_op(
                target,
                DocOp::InsertText {
                    para: target_para(target),
                    char: offset,
                    text: ch.to_string(),
                },
            )) {
                // One history entry per character, like typing.
                Ok(inv) => record(inv, Some(caret_range(Caret { target, offset }))),
                Err(e) => {
                    set_status(e);
                    return;
                }
            }
            offset += 1;
        }
    }
    restore_caret(Caret { target, offset });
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
            let before = selection_before();
            ev.prevent_default();
            let attrs = match key.as_str() {
                "b" => RunAttrs {
                    bold: Some(!run_is_bold(c.target, s)),
                    ..Default::default()
                },
                "i" => RunAttrs {
                    italic: Some(!run_is_italic(c.target, s)),
                    ..Default::default()
                },
                _ => RunAttrs {
                    underline: (!run_is_underlined(c.target, s))
                        .then_some(wo_ooxml::model::UnderlineType::Single),
                    ..Default::default()
                },
            };
            match apply(wrap_op(
                c.target,
                DocOp::FormatRun {
                    para: target_para(c.target),
                    start_char: s,
                    end_char: e,
                    attrs,
                },
            )) {
                // Word keeps the selection after a format toggle.
                Ok(inv) => {
                    record(inv, before.clone());
                    restore_selection(before);
                    set_status(key);
                }
                Err(e) => set_status(e),
            }
        }
        "z" => {
            ev.prevent_default();
            history(ev.shift_key());
        }
        _ => {}
    }
}

fn para_len(target: Target) -> usize {
    BODY.with(|b| match get_para(&b.borrow(), target) {
        Some(p) => p.runs.iter().map(|r| r.text.chars().count()).sum(),
        None => 0,
    })
}

/// Word boundary for Ctrl/⌘+Backspace/Delete — a simple split on whitespace/punctuation.
fn word_range(target: Target, offset: usize, backward: bool) -> (usize, usize) {
    let text: Vec<char> = paragraph_text(target).chars().collect();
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

fn paragraph_text(target: Target) -> String {
    BODY.with(|b| match get_para(&b.borrow(), target) {
        Some(p) => p.runs.iter().map(|r| r.text.as_str()).collect(),
        None => String::new(),
    })
}

/// The DOM selection as a model range in ONE paragraph (the spike's scope).
fn selection_range(c: &Caret) -> Option<(usize, usize)> {
    let page = DOM.with(|dom| dom.borrow().page.clone());
    page.as_ref()
        .and_then(dom::selection_to_model)
        .map(|r| match r {
            dom::ModelRange::Within { target, start, end } if target == c.target => {
                (start.min(end), start.max(end))
            }
            _ => (c.offset, c.offset),
        })
}

fn run_is_bold(target: Target, at: usize) -> bool {
    BODY.with(|b| run_attr_at(&b.borrow(), target, at, |r| r.bold))
}

fn run_is_italic(target: Target, at: usize) -> bool {
    BODY.with(|b| run_attr_at(&b.borrow(), target, at, |r| r.italic))
}

fn run_is_underlined(target: Target, at: usize) -> bool {
    BODY.with(|b| run_attr_at(&b.borrow(), target, at, |r| r.underline.is_some()))
}

fn run_attr_at(
    body: &DocxBody,
    target: Target,
    at: usize,
    f: impl Fn(&wo_ooxml::model::DocxRun) -> bool,
) -> bool {
    let Some(p) = get_para(body, target) else {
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

/// The edited document as DOCX bytes (what Save sends). Public for the native round-trip
/// test, which drives the same open → save path.
pub fn current_docx() -> Result<Vec<u8>, String> {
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
    let cs = Closure::<dyn FnMut(web_sys::CompositionEvent)>::wrap(Box::new(on_compositionstart));
    page.add_event_listener_with_callback("compositionstart", cs.as_ref().unchecked_ref())
        .ok();
    cs.forget();
    let ce = Closure::<dyn FnMut(web_sys::CompositionEvent)>::wrap(Box::new(on_compositionend));
    page.add_event_listener_with_callback("compositionend", ce.as_ref().unchecked_ref())
        .ok();
    ce.forget();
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
            let focus_target = el.clone();
            DOM.with(|dom| {
                let mut dom = dom.borrow_mut();
                dom.page = Some(el);
                if dom.rendered_paras == 0 {
                    let body = BODY.with(|b| b.borrow().clone());
                    dom.render_all(&body);
                }
            });
            // Opening the editor puts the user into the document, ready to type.
            focus_target.unchecked_ref::<HtmlElement>().focus().ok();
            caret_dom(
                &focus_target,
                Caret {
                    target: Target::Body(0),
                    offset: 0,
                },
            );
        });
    });
    view! {
        // The toolbar must not take the selection away from the page (standard editor trick).
        <header on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()>
            <button on:click=move |_| { let _ = save_async(); }>"Save"</button>
            <button on:click=move |_| history(false)>"Undo"</button>
            <button on:click=move |_| history(true)>"Redo"</button>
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
    let before = selection_before();
    let attrs = make(!run_attr_at(&body, c.target, s, is));
    match apply(wrap_op(
        c.target,
        DocOp::FormatRun {
            para: target_para(c.target),
            start_char: s,
            end_char: e,
            attrs,
        },
    )) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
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
        Some(Caret {
            target: Target::Body(b),
            offset,
        }) => format!("{b}:{offset}"),
        Some(Caret {
            target:
                Target::Cell {
                    table,
                    row,
                    cell,
                    para,
                },
            offset,
        }) => format!("{table}:{row}:{cell}:{para}:{offset}"),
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

// `start`: opening the page must mount the editor. Trunk's generated snippet only runs the wasm
// init; nobody calls into the module unless the module starts itself.
#[wasm_bindgen::prelude::wasm_bindgen(start)]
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

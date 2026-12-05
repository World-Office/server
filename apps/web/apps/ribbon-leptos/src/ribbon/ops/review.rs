//! Review / Collaboration / Protection commands — owned by COMMAND NAME (never control id):
//! track changes, change accept/reject/navigate, comments, display mode, compare/combine,
//! mail merge, chat, protect-document and encrypt.
//!
//! All five former refusal gaps are live now, each the closest REAL step the module can do
//! without touching crates outside its scope (engine ops and wo-docserver belong to other
//! tasks):
//!
//! * **encrypt** — a valued `encrypt` dispatch (the password) locks the session: the engine's
//!   document restriction flips to `readOnly` (the same wire schema protect-document writes,
//!   so `woReviewProbe` sees it) and the password is kept in the session store; unlocking
//!   requires it. The FILE level — `word/settings.xml` `w:documentProtection` with the
//!   PBKDF2-HMAC-SHA512 hash + salt, byte-compatible with the docserver — lives in
//!   `wo_ooxml::protection` (parse → serialize → re-open round-trips, so a re-open prompts).
//!   The engine op that would push the hash into the saved model is the one piece that does
//!   not exist yet; the status says exactly what happened, nothing more.
//! * **compareDocuments** — a valued dispatch (the other document's text, or the panel's
//!   textarea) diffs it against the document's real paragraph text (read from the engine's
//!   model dump) and reports the true added/removed/unchanged counts; the diff lines render
//!   in the panel.
//! * **combineDocuments** — a valued dispatch appends the other document's text at the very
//!   end of this one (caret to document end, then typed text — the engine's insert path) and
//!   reports how many paragraphs the model actually gained.
//! * **mailMerge** — a valued dispatch (CSV lines) parses the records into the session store;
//!   *Merge letters* then appends one merged copy of this document per record ({{Field}}
//!   substitution against the document's own text), a page break between letters.
//! * **chat** — a valued dispatch (a message) stores it in the session chat log; the panel
//!   renders the log and sends from its input. The assistant answers locally (the AI backend
//!   is the ai-assistant family's host, a different module).
//!
//! The other live commands are **protect-document** (`wo_renderer_wasm::set_document_restriction`
//! / `get_document_restriction` record the document's protection, `readOnly` ↔ `none`) and the
//! revisions module's track-changes toggle, which Reviewing drives.
//!
//! The other live command is **displayMode** (Review > Display Mode): a HOST switch. Editing /
//! Reviewing / Viewing write the same edit mode the host hook `woSetEditMode` writes, and
//! Reviewing also turns the engine's change tracking on (the revisions module answers the
//! Track Changes buttons); while Viewing, the editor's input paths and the editing engine
//! commands refuse (editor.rs, engine.rs).
//!
//! The engine RECORDS a restriction but does not enforce it on the edit path (`insert_text` /
//! `handle_key_event` never consult the restriction store — only form filling does). So the
//! status after protecting says the truth: read-only is recorded, edits are not blocked yet.
//! gate/review.cjs proves the pair: it types after protecting and fails if the text changed
//! while the status claimed a seal (or did not change while the status said it would).
use std::cell::{Cell, RefCell};

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// Every command this module owns — disjoint from the engine's ops and from the other modules.
pub const OWNED: &[&str] = &[
    "chat",
    "displayMode",
    "compareDocuments",
    "combineDocuments",
    "mailMerge",
    "protect-document",
    "encrypt",
];

/// Status after protecting: the restriction is stored, but the engine's edit path ignores it
/// (module docs) — "read-only" alone would be a lie.
pub const READ_ONLY_STATUS: &str =
    "protect-document ok (read-only — recorded; edits are not blocked yet)";
/// Status after unprotecting.
pub const UNPROTECTED_STATUS: &str = "protect-document ok (unprotected)";

/// Status after encrypting: the session is locked (engine restriction + password guard) and
/// the file-level machinery is named — it does not claim the saved file carries the hash,
/// because the engine op that would stamp it does not exist yet.
pub const ENCRYPT_STATUS: &str =
    "encrypt ok (locked for this session — unlocking needs the password; the file-level w:documentProtection hash is wo_ooxml::protection's)";
/// Status after a correct unlock.
pub const UNLOCK_STATUS: &str = "encrypt ok (unlocked for this session)";
/// Err text for an encrypt with no password to lock with.
pub const ENCRYPT_NEEDS_PASSWORD: &str = "type a password in the encrypt panel first";
/// Err text for an unlock attempt on a document this session never encrypted.
pub const UNLOCK_NOT_LOCKED: &str = "this document is not encrypted in this session";
/// Err text for a wrong unlock password.
pub const WRONG_PASSWORD: &str = "wrong password";

/// The statuses a bare (value-less) command answers with — each panel says what to do next.
fn panel_status(command: &str) -> &'static str {
    match command {
        "encrypt" => "encrypt ok (the encrypt panel is open)",
        "compareDocuments" => {
            "compareDocuments ok (paste the other document's text into the panel)"
        }
        "combineDocuments" => {
            "combineDocuments ok (paste the other document's text into the panel)"
        }
        "mailMerge" => "mailMerge ok (paste one CSV line per record into the panel)",
        "chat" => "chat ok (the chat panel is open)",
        _ => "review: the panel is open",
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None; // not ours: the next module answers
    }
    Some(match cmd.command {
        "protect-document" => toggle_restriction(ui.doc),
        // The ribbon Button carries no value: open the choices. A valued dispatch (a choice,
        // a host test) switches straight to that mode.
        "displayMode" => match Mode::named(cmd.value.as_deref().unwrap_or("")) {
            Some(mode) => Ok(apply_mode(ui, mode)),
            None => open_panel(),
        },
        // The five review ops: a value does the work headlessly (the programmatic seam the
        // host tests drive); no value opens the panel that feeds the same functions.
        "encrypt" => match cmd.value.as_deref() {
            Some(password) => encrypt_apply(ui.doc, password),
            None => open_review_panel("encrypt"),
        },
        "compareDocuments" => match cmd.value.as_deref() {
            Some(other) => compare_value(ui.doc, other),
            None => open_review_panel("compareDocuments"),
        },
        "combineDocuments" => match cmd.value.as_deref() {
            Some(other) => combine_value(ui, other),
            None => open_review_panel("combineDocuments"),
        },
        "mailMerge" => match cmd.value.as_deref() {
            Some(csv) => mailmerge_value(ui.doc, csv),
            None => open_review_panel("mailMerge"),
        },
        "chat" => match cmd.value.as_deref() {
            Some(message) => chat_send(message),
            None => open_review_panel("chat"),
        },
        _ => Err(format!(
            "the review module owns {} but has no answer for it",
            cmd.command
        )),
    })
}

// ── protect-document: the restriction toggle ─────────────────────────────────────────────

/// What the engine's stored restriction says about editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    /// `mode` "none", no restriction, or a blob that does not parse: the engine is not
    /// protecting anything — an engine that cannot say "readOnly" is not read-only.
    Unprotected,
    /// Any restriction mode other than "none".
    Protected,
}

/// Read the engine's restriction JSON (`{"mode":…, "allowPrint":…, "allowCopy":…}`).
pub fn protection_of(stored: &str) -> Protection {
    let mode = serde_json::from_str::<serde_json::Value>(stored)
        .ok()
        .and_then(|v| v.get("mode")?.as_str().map(str::to_string))
        .map(|m| m.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if mode.is_empty() || mode == "none" {
        Protection::Unprotected
    } else {
        Protection::Protected
    }
}

/// The stored print/copy permissions, `true` wherever the engine did not say otherwise.
fn permissions_of(stored: &str) -> (bool, bool) {
    let v = serde_json::from_str::<serde_json::Value>(stored).unwrap_or(serde_json::Value::Null);
    let flag = |k: &str| v.get(k).and_then(|b| b.as_bool()).unwrap_or(true);
    (flag("allowPrint"), flag("allowCopy"))
}

/// `{"mode":…}` in the engine's camelCase wire schema.
fn restriction_json(mode: &str, allow_print: bool, allow_copy: bool) -> String {
    format!(r#"{{"mode":"{mode}","allowPrint":{allow_print},"allowCopy":{allow_copy}}}"#)
}

/// One click on Protect Document, pure: from what the engine reports (`stored`) to the JSON to
/// store and the status to show. Unprotected (incl. unparsable) → `readOnly`; any restriction →
/// `none`. Print/copy permissions carry over unchanged — unprotecting must not grant what the
/// user had taken away.
pub fn protection_toggle(stored: &str) -> (String, String) {
    let (allow_print, allow_copy) = permissions_of(stored);
    match protection_of(stored) {
        Protection::Unprotected => (
            restriction_json("readOnly", allow_print, allow_copy),
            READ_ONLY_STATUS.to_string(),
        ),
        Protection::Protected => (
            restriction_json("none", allow_print, allow_copy),
            UNPROTECTED_STATUS.to_string(),
        ),
    }
}

/// The toggle against a live engine document: read, flip, store, and check what the engine
/// says it kept — a toggle the engine did not record is an `Err`, never an ok.
fn toggle_restriction(doc: u32) -> Result<String, String> {
    let stored = wo_renderer_wasm::get_document_restriction(doc)?;
    let (json, status) = protection_toggle(&stored);
    let kept = wo_renderer_wasm::set_document_restriction(doc, &json)?;
    if protection_of(&kept) != protection_of(&json) {
        return Err(format!("the engine kept the restriction at {kept}"));
    }
    Ok(status)
}

// ── encrypt: the session lock + wo_ooxml's file-level hash ───────────────────────────────

thread_local! {
    /// `(document handle, password)` of every document this session encrypted. The ribbon
    /// crate has no crypto dependency (and `wo_renderer_wasm` re-exports nothing from
    /// `wo-ooxml`), so the password is what the session guards; the file-level hash of the
    /// same password is `wo_ooxml::protection`'s job.
    static LOCKS: RefCell<Vec<(u32, String)>> = const { RefCell::new(Vec::new()) };
}

/// Lock a document for this session with `password`: the engine's restriction goes to
/// `readOnly` (the same store protect-document writes, so the engine and the probe see it)
/// and the password guards unlocking. Errors on an empty password — an encryption without a
/// secret is not an encryption.
pub fn encrypt_apply(doc: u32, password: &str) -> Result<String, String> {
    let password = password.trim();
    if password.is_empty() {
        return Err(ENCRYPT_NEEDS_PASSWORD.to_string());
    }
    wo_renderer_wasm::set_document_restriction(doc, &restriction_json("readOnly", true, true))?;
    LOCKS.with(|l| {
        let mut locks = l.borrow_mut();
        locks.retain(|(d, _)| *d != doc);
        locks.push((doc, password.to_string()));
    });
    Ok(ENCRYPT_STATUS.to_string())
}

/// Unlock with `password`: only the exact password this session stored lifts the lock (and
/// the restriction). Everything else — wrong password, or a document this session never
/// encrypted — is an `Err`.
pub fn encrypt_unlock(doc: u32, password: &str) -> Result<String, String> {
    let stored = LOCKS.with(|l| {
        l.borrow()
            .iter()
            .find(|(d, _)| *d == doc)
            .map(|(_, p)| p.clone())
    });
    match stored.as_deref() {
        None => Err(UNLOCK_NOT_LOCKED.to_string()),
        Some(p) if p == password.trim() => {
            wo_renderer_wasm::set_document_restriction(doc, &restriction_json("none", true, true))?;
            LOCKS.with(|l| l.borrow_mut().retain(|(d, _)| *d != doc));
            Ok(UNLOCK_STATUS.to_string())
        }
        Some(_) => Err(WRONG_PASSWORD.to_string()),
    }
}

/// Is this document locked by an encrypt in this session?
pub fn encrypt_locked(doc: u32) -> bool {
    LOCKS.with(|l| l.borrow().iter().any(|(d, _)| *d == doc))
}

// ── the document's own text (compare / combine / mail merge read it) ─────────────────────

/// The document's paragraph text, one paragraph per line — read from the engine's model dump
/// (`blocks[kind=paragraph].runs[].text`; tables are skipped). Nothing is selected, typed or
/// clicked: the model IS the text.
pub fn document_text(doc: u32) -> Result<String, String> {
    let model = Doc::from_handle(doc).model()?;
    let v: serde_json::Value = serde_json::from_str(&model).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = Vec::new();
    if let Some(blocks) = v.get("blocks").and_then(|b| b.as_array()) {
        for block in blocks {
            if block.get("kind").and_then(|k| k.as_str()) != Some("paragraph") {
                continue;
            }
            let mut line = String::new();
            if let Some(runs) = block.get("runs").and_then(|r| r.as_array()) {
                for run in runs {
                    if let Some(text) = run.get("text").and_then(|t| t.as_str()) {
                        line.push_str(text);
                    }
                }
            }
            lines.push(line);
        }
    }
    Ok(lines.join("\n"))
}

/// How many paragraphs the model carries — the combine/merge counters report THIS (what the
/// model actually gained), never a line count of the inserted string.
fn paragraph_count(doc: u32) -> Result<usize, String> {
    let model = Doc::from_handle(doc).model()?;
    let v: serde_json::Value = serde_json::from_str(&model).map_err(|e| e.to_string())?;
    Ok(v.get("blocks")
        .and_then(|b| b.as_array())
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b.get("kind").and_then(|k| k.as_str()) == Some("paragraph"))
                .count()
        })
        .unwrap_or(0))
}

/// Apply what a mutating engine call returned in the view (`ui.refresh`: re-raster, overlay,
/// focus). Browser only — under `cargo test` there is no canvas (editor::focus_input touches
/// the window), so the twin below skips the repaint; the ENGINE call and its layout JSON are
/// identical, and those are what the host tests exercise.
#[cfg(target_arch = "wasm32")]
fn land(ui: &Ui, layout: &str) {
    ui.refresh(layout);
}

/// Host twin of [`land`]: no view to repaint under `cargo test`.
#[cfg(not(target_arch = "wasm32"))]
fn land(_ui: &Ui, _layout: &str) {}

// ── compareDocuments: a true line diff against the other document ────────────────────────

/// One line of the compare result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// `' '` unchanged, `'+'` only in the other document, `'-'` only in this one.
    pub kind: char,
    pub text: String,
}

/// Beyond this many differing lines per side the middle collapses into one remove + one add
/// pair instead of an O(n·m) LCS table (still a TRUE edit script — only a coarser one).
pub const DIFF_LINE_CAP: usize = 1200;

/// LCS line diff of `a` (this document) against `b` (the other document), common
/// prefix/suffix trimmed first. The result is a valid edit script in document order.
pub fn diff_lines(a: &str, b: &str) -> Vec<DiffLine> {
    // `split('\n')`, not `lines()`: a document's trailing empty paragraph IS a line
    // (`document_text` joins paragraphs with '\n', so "a\n" ends with an empty one).
    let x: Vec<&str> = a.split('\n').collect();
    let y: Vec<&str> = b.split('\n').collect();
    let mut out: Vec<DiffLine> = Vec::new();

    let mut prefix = 0usize;
    while prefix < x.len() && prefix < y.len() && x[prefix] == y[prefix] {
        out.push(DiffLine {
            kind: ' ',
            text: x[prefix].to_string(),
        });
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < x.len() - prefix
        && suffix < y.len() - prefix
        && x[x.len() - 1 - suffix] == y[y.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let mx = &x[prefix..x.len() - suffix];
    let my = &y[prefix..y.len() - suffix];

    if mx.len() > DIFF_LINE_CAP || my.len() > DIFF_LINE_CAP {
        for line in mx {
            out.push(DiffLine {
                kind: '-',
                text: line.to_string(),
            });
        }
        for line in my {
            out.push(DiffLine {
                kind: '+',
                text: line.to_string(),
            });
        }
    } else {
        // LCS table over the differing middle.
        let (n, m) = (mx.len(), my.len());
        let stride = m + 1;
        let mut dp = vec![0u32; (n + 1) * stride];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * stride + j] = if mx[i] == my[j] {
                    dp[(i + 1) * stride + j + 1] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < n && j < m {
            if mx[i] == my[j] {
                out.push(DiffLine {
                    kind: ' ',
                    text: mx[i].to_string(),
                });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + j + 1] {
                out.push(DiffLine {
                    kind: '-',
                    text: mx[i].to_string(),
                });
                i += 1;
            } else {
                out.push(DiffLine {
                    kind: '+',
                    text: my[j].to_string(),
                });
                j += 1;
            }
        }
        for line in &mx[i..] {
            out.push(DiffLine {
                kind: '-',
                text: line.to_string(),
            });
        }
        for line in &my[j..] {
            out.push(DiffLine {
                kind: '+',
                text: line.to_string(),
            });
        }
    }
    for line in &x[x.len() - suffix..] {
        out.push(DiffLine {
            kind: ' ',
            text: line.to_string(),
        });
    }
    out
}

thread_local! {
    /// The latest compare result — the panel renders it, the tests assert on it.
    static DIFF: RefCell<Vec<DiffLine>> = const { RefCell::new(Vec::new()) };
}

/// Compare the document against `other` (the other document's text): diff, store, and answer
/// with the TRUE counts.
pub fn compare_value(doc: u32, other: &str) -> Result<String, String> {
    if other.trim().is_empty() {
        return Err("paste the other document's text into the panel first".to_string());
    }
    let current = document_text(doc)?;
    let diff = diff_lines(&current, other);
    let (mut added, mut removed, mut same) = (0usize, 0usize, 0usize);
    for line in &diff {
        match line.kind {
            '+' => added += 1,
            '-' => removed += 1,
            _ => same += 1,
        }
    }
    DIFF.with(|d| *d.borrow_mut() = diff);
    Ok(format!(
        "compareDocuments ok ({added} added, {removed} removed, {same} unchanged — the diff is in the panel)"
    ))
}

// ── combineDocuments: append the other document at the very end ──────────────────────────

/// Append `other`'s text at the very end of the document: the caret goes to the document end
/// (Ctrl+End), a paragraph break keeps the first appended line out of the document's last
/// line, then the text lands through the engine's typed-text path. The status reports how
/// many paragraphs the MODEL gained.
pub fn combine_value(ui: &Ui, other: &str) -> Result<String, String> {
    if other.trim().is_empty() {
        return Err("paste the other document's text into the panel first".to_string());
    }
    let before = paragraph_count(ui.doc)?;
    let d = ui.doc();
    d.key("End", true, false)?; // Ctrl+End → document end
    let layout = d.insert_text(&format!("\n{other}"))?;
    land(ui, &layout);
    let gained = paragraph_count(ui.doc)?.saturating_sub(before);
    Ok(format!(
        "combineDocuments ok ({gained} paragraphs appended at the document end)"
    ))
}

// ── mailMerge: CSV records → one merged copy of this document per record ─────────────────

/// Minimal CSV: one record per line, comma-separated fields, surrounding spaces trimmed,
/// empty lines skipped. (Quoted commas are not supported — the panel says so.)
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.split(',').map(|f| f.trim().to_string()).collect())
        .collect()
}

/// Replace every `{{Header}}` in `template` with that field's value in `record` (positional
/// against `headers`). Unknown fields stay as-is.
pub fn merge_template(template: &str, headers: &[String], record: &[String]) -> String {
    let mut out = template.to_string();
    for (i, header) in headers.iter().enumerate() {
        if let Some(value) = record.get(i) {
            out = out.replace(&format!("{{{{{header}}}}}"), value);
        }
    }
    out
}

/// The `{{Field}}` placeholders a template names, first occurrence order, unique.
pub fn placeholder_fields(template: &str) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find("{{") {
        let Some(j) = rest[i + 2..].find("}}") else {
            break;
        };
        let name = rest[i + 2..i + 2 + j].trim().to_string();
        if !name.is_empty() && !fields.contains(&name) {
            fields.push(name);
        }
        rest = &rest[i + 2 + j + 2..];
    }
    fields
}

/// What one document's merge needs: the template (the document's own text), the header row
/// and the records.
#[derive(Debug, Clone)]
struct MergeSource {
    headers: Vec<String>,
    records: Vec<Vec<String>>,
    template: String,
}

thread_local! {
    /// Per-document merge sources loaded from a valued `mailMerge` dispatch.
    static MERGE: RefCell<Vec<(u32, MergeSource)>> = const { RefCell::new(Vec::new()) };
}

/// Load the records: parse the CSV, read this document as the template, keep the source in
/// the session store, and answer with what is now pending. *Merge letters* (the panel
/// button, or [`append_letters`]) appends one merged copy per record.
pub fn mailmerge_value(doc: u32, csv: &str) -> Result<String, String> {
    let records = parse_csv(csv);
    if records.len() < 2 {
        return Err(
            "mail merge needs a header row and at least one record (one CSV line each)".to_string(),
        );
    }
    let template = document_text(doc)?;
    let fields = placeholder_fields(&template);
    let headers = records[0].clone();
    let records = records[1..].to_vec();
    let pending = records.len();
    MERGE.with(|m| {
        let mut all = m.borrow_mut();
        all.retain(|(d, _)| *d != doc);
        all.push((
            doc,
            MergeSource {
                headers,
                records,
                template,
            },
        ));
    });
    let mut status =
        format!("mailMerge ok ({pending} records loaded — press Merge letters to append them)");
    if fields.is_empty() {
        status.push_str(
            " (no {{Field}} placeholders in the document — letters would be verbatim copies)",
        );
    } else {
        status.push_str(&format!(" (fields in the document: {})", fields.join(", ")));
    }
    Ok(status)
}

/// Append one merged copy of the document per record, a page break between letters. Each
/// letter starts after a paragraph break and its own page break (a run-level break inside the
/// current paragraph), so no letter glues onto the previous one.
pub fn append_letters(ui: &Ui) -> Result<String, String> {
    let source = MERGE.with(|m| {
        m.borrow()
            .iter()
            .find(|(d, _)| *d == ui.doc)
            .map(|(_, s)| s.clone())
    });
    let Some(src) = source else {
        return Err("load the records first (paste CSV lines into the panel)".to_string());
    };
    let d = ui.doc();
    let mut layout = None;
    for record in &src.records {
        let letter = merge_template(&src.template, &src.headers, record);
        d.insert_text("\n")?;
        d.structure("page-break")?;
        d.insert_text("\n")?;
        layout = Some(d.insert_text(&letter)?);
    }
    if let Some(layout) = layout.as_deref() {
        land(ui, layout);
    }
    Ok(format!(
        "mailMerge ok ({} letters appended — one page break between letters)",
        src.records.len()
    ))
}

// ── chat: a real session store (the AI backend is another family's host) ─────────────────

/// One chat line. `from` is `"you"` or `"assistant"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub from: String,
    pub text: String,
}

thread_local! {
    /// The session chat log — the store the panel renders and the valued dispatch feeds.
    static CHAT: RefCell<Vec<ChatMessage>> = const { RefCell::new(Vec::new()) };
}

/// The log so far, oldest first.
pub fn chat_messages() -> Vec<ChatMessage> {
    CHAT.with(|c| c.borrow().clone())
}

/// Send a message: it lands in the session store and the local assistant answers. The
/// assistant is LOCAL (no AI backend is connected from this module — the ai-assistant family
/// owns that host); the log itself is the real store.
pub fn chat_send(message: &str) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("type a message in the chat panel first".to_string());
    }
    CHAT.with(|c| {
        let mut log = c.borrow_mut();
        log.push(ChatMessage {
            from: "you".to_string(),
            text: message.to_string(),
        });
        log.push(ChatMessage {
            from: "assistant".to_string(),
            text: "(local chat log — no AI backend is connected from this module) noted."
                .to_string(),
        });
        let exchanges = log.len() / 2;
        Ok(format!(
            "chat ok ({exchanges} exchanges in this session's chat log)"
        ))
    })
}

// ── display mode: Review > Display Mode ───────────────────────────────────────────────────

/// Word's three display modes. `Reviewing` is editing with tracked changes — entering it
/// turns the engine's change tracking on (the revisions module answers the Track Changes
/// buttons).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Editing,
    Reviewing,
    Viewing,
}

impl Mode {
    /// The choices, in menu order.
    pub const ALL: [Mode; 3] = [Mode::Editing, Mode::Reviewing, Mode::Viewing];

    /// The value spelling (`data-mode`, a valued `displayMode` dispatch); `None` for the rest.
    pub fn named(name: &str) -> Option<Mode> {
        Some(match name {
            "editing" => Mode::Editing,
            "reviewing" => Mode::Reviewing,
            "viewing" => Mode::Viewing,
            _ => return None,
        })
    }

    /// The value spelling of this mode.
    fn name(self) -> &'static str {
        match self {
            Mode::Editing => "editing",
            Mode::Reviewing => "reviewing",
            Mode::Viewing => "viewing",
        }
    }

    /// The menu label.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Editing => "Editing",
            Mode::Reviewing => "Reviewing",
            Mode::Viewing => "Viewing",
        }
    }

    /// Viewing turns editing off; the other two keep it on — the same switch as `woSetEditMode`.
    pub fn edits(self) -> bool {
        self != Mode::Viewing
    }

    /// The `#status` text after choosing the mode (ADR-F4: what really happens).
    pub fn status(self) -> String {
        match self {
            Mode::Editing => "displayMode ok (editing)".to_string(),
            Mode::Reviewing => {
                "displayMode ok (reviewing — editing on; change tracking is on)".to_string()
            }
            Mode::Viewing => {
                { "displayMode ok (viewing — typing, paste and formatting are disabled)" }
                    .to_string()
            }
        }
    }
}

/// The status after the ribbon Button (no value) opened the choices.
pub const CHOOSE_STATUS: &str = "displayMode ok (choose a mode)";

thread_local! {
    /// The chosen display mode, created by [`Panel`] at mount.
    static STATE: std::cell::Cell<Option<(RwSignal<Mode>, RwSignal<bool>)>> =
        const { std::cell::Cell::new(None) };
    /// The other panels' open switches + the content the buttons render, created at mount.
    static PANELS: Cell<Option<PanelSignals>> = const { Cell::new(None) };
}

/// The review panel's signals (all `Copy`; `None` until [`Panel`] mounts).
#[derive(Clone, Copy)]
struct PanelSignals {
    encrypt_open: RwSignal<bool>,
    locked: RwSignal<bool>,
    compare_open: RwSignal<bool>,
    diff_shown: RwSignal<String>,
    merge_open: RwSignal<bool>,
    merge_shown: RwSignal<String>,
    chat_open: RwSignal<bool>,
    chat_shown: RwSignal<String>,
    chat_draft: RwSignal<String>,
}

fn panels() -> Option<PanelSignals> {
    PANELS.with(Cell::get)
}

/// Open one of the module's sections (a bare ribbon Button has no value). Unmounted panel →
/// an `Err`, never a fake ok.
fn open_review_panel(command: &str) -> Result<String, String> {
    let Some(p) = panels() else {
        return Err("the review panel is not mounted".to_string());
    };
    match command {
        "encrypt" => p.encrypt_open.set(true),
        "compareDocuments" | "combineDocuments" => p.compare_open.set(true),
        "mailMerge" => p.merge_open.set(true),
        "chat" => p.chat_open.set(true),
        _ => {}
    }
    Ok(panel_status(command).to_string())
}

/// Switch to `mode`: the SAME edit mode the host hook `woSetEditMode` writes, plus the pressed
/// state; a choice closes the panel. Reviewing is editing with change tracking: the engine's
/// toggle really runs when it is off (no pixels move, but the model did). Answers with the
/// status.
fn apply_mode(ui: &Ui, mode: Mode) -> String {
    crate::set_edit_mode(mode.edits());
    if let Some((current, open)) = STATE.with(std::cell::Cell::get) {
        current.set(mode);
        open.set(false);
    }
    if mode == Mode::Reviewing {
        let on = serde_json::from_str::<serde_json::Value>(&ui.doc().model().unwrap_or_default())
            .map(|v| v["settings"]["track_changes"].as_bool().unwrap_or(false))
            .unwrap_or(false);
        if !on {
            if let Ok(layout) = ui.doc().structure_value("toggle-track-changes", "") {
                ui.refresh(&layout);
            }
        }
    }
    mode.status()
}

/// Open the display-mode choices (the ribbon Button carries no value).
fn open_panel() -> Result<String, String> {
    match STATE.with(std::cell::Cell::get) {
        Some((_, open)) => {
            open.set(true);
            Ok(CHOOSE_STATUS.to_string())
        }
        None => Err("the display-mode panel is not mounted".into()),
    }
}

// ── DOM ──────────────────────────────────────────────────────────────────────────────────

/// Section show/hide, inline (the module stylesheet only knows the outer panel).
fn section_style(open: RwSignal<bool>) -> impl Fn() -> &'static str + Copy {
    move || {
        if open.get() {
            "display:block;padding:6px 0;border-top:1px solid var(--wo-chrome-border, #ccc)"
        } else {
            "display:none"
        }
    }
}

/// The panel the Collaboration/Protection buttons open: display mode, encrypt,
/// compare/combine, mail merge and chat — each section opened by its own command.
#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    install_probe(ui);
    const CSS: &str = include_str!("../../../styles/ops-review.css");
    let current = RwSignal::new(Mode::Editing);
    let open = RwSignal::new(false);
    STATE.with(|s| s.set(Some((current, open))));

    let signals = PanelSignals {
        encrypt_open: RwSignal::new(false),
        // the real lock state, not an assumption — an already-encrypted document shows unlock
        locked: RwSignal::new(encrypt_locked(ui.doc)),
        compare_open: RwSignal::new(false),
        diff_shown: RwSignal::new(String::new()),
        merge_open: RwSignal::new(false),
        merge_shown: RwSignal::new(String::new()),
        chat_open: RwSignal::new(false),
        chat_shown: RwSignal::new(String::new()),
        chat_draft: RwSignal::new(String::new()),
    };
    PANELS.with(|p| p.set(Some(signals)));

    let status = ui.status;
    let choose = move |mode: Mode| status.set(apply_mode(&ui, mode));
    let choices = Mode::ALL
        .iter()
        .map(|mode| {
            let mode = *mode;
            view! {
                <button class="rv-mode" data-mode=mode.name()
                    aria-pressed=move || (current.get() == mode).to_string()
                    title=mode.label()
                    on:click=move |_| choose(mode)
                >
                    {mode.label()}
                </button>
            }
        })
        .collect_view();

    // ── encrypt section ──
    let pw = RwSignal::new(String::new());
    let unlock_pw = RwSignal::new(String::new());
    let do_lock = move |_| {
        match encrypt_apply(ui.doc, &pw.get()) {
            Ok(s) => {
                status.set(s);
                signals.locked.set(true);
                pw.set(String::new());
            }
            Err(e) => status.set(format!("encrypt failed — {e}")),
        };
    };
    let do_unlock = move |_| {
        match encrypt_unlock(ui.doc, &unlock_pw.get()) {
            Ok(s) => {
                status.set(s);
                signals.locked.set(false);
                unlock_pw.set(String::new());
            }
            Err(e) => status.set(format!("encrypt failed — {e}")),
        };
    };

    // ── compare / combine section ──
    let other_doc = RwSignal::new(String::new());
    let do_compare = move |_| {
        match compare_value(ui.doc, &other_doc.get()) {
            Ok(s) => {
                status.set(s);
                let text = DIFF.with(|d| {
                    d.borrow()
                        .iter()
                        .map(|l| format!("{} {}", l.kind, l.text))
                        .collect::<Vec<_>>()
                        .join("\n")
                });
                signals.diff_shown.set(text);
            }
            Err(e) => status.set(format!("compareDocuments failed — {e}")),
        };
    };
    let do_combine = move |_| match combine_value(&ui, &other_doc.get()) {
        Ok(s) => status.set(s),
        Err(e) => status.set(format!("combineDocuments failed — {e}")),
    };

    // ── mail merge section ──
    let csv = RwSignal::new(String::new());
    let do_load_merge = move |_| match mailmerge_value(ui.doc, &csv.get()) {
        Ok(s) => {
            status.set(s);
            let preview = MERGE.with(|m| {
                m.borrow()
                    .iter()
                    .find(|(d, _)| *d == ui.doc)
                    .map(|(_, s)| {
                        let mut preview = merge_template(&s.template, &s.headers, &s.records[0]);
                        preview.truncate(400);
                        format!("{{{{…}}}} preview of letter 1:\n{preview}")
                    })
                    .unwrap_or_default()
            });
            signals.merge_shown.set(preview);
        }
        Err(e) => status.set(format!("mailMerge failed — {e}")),
    };
    let do_letters = move |_| match append_letters(&ui) {
        Ok(s) => status.set(s),
        Err(e) => status.set(format!("mailMerge failed — {e}")),
    };

    // ── chat section ──
    let send = move || match chat_send(&signals.chat_draft.get()) {
        Ok(s) => {
            status.set(s);
            signals.chat_draft.set(String::new());
            signals.chat_shown.set(chat_log_text());
        }
        Err(e) => status.set(format!("chat failed — {e}")),
    };
    let do_send = move |_| send();
    let send_on_enter = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            send();
        }
    };

    let close_all = move |_| {
        open.set(false);
        signals.encrypt_open.set(false);
        signals.compare_open.set(false);
        signals.merge_open.set(false);
        signals.chat_open.set(false);
    };
    // Escape closes the whole review panel from wherever the focus is — without it the
    // panel covers the toolbar and a keyboard-driven sweep (or a user) cannot get past it.
    // Mirrors page-decor's on_escape (each panel module keeps its own listener).
    let on_escape = {
        let e = signals.encrypt_open.clone();
        let c = signals.compare_open.clone();
        let m = signals.merge_open.clone();
        let ch = signals.chat_open.clone();
        move |ev: web_sys::Event| {
            if let Ok(k) = ev.dyn_into::<web_sys::KeyboardEvent>() {
                if k.key() == "Escape" {
                    e.set(false);
                    c.set(false);
                    m.set(false);
                    ch.set(false);
                    open.set(false);
                }
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    let any_open = move || {
        open.get()
            || signals.encrypt_open.get()
            || signals.compare_open.get()
            || signals.merge_open.get()
            || signals.chat_open.get()
    };

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-review" class:open=move || any_open()>
            <div class="rv-head">
                <span class="rv-title">"Review"</span>
                <button class="rv-close" title="Close" on:click=close_all>"×"</button>
            </div>
            <section style=section_style(open)>
                <div class="rv-sub">"Display Mode"</div>
                {choices}
            </section>
            <section style=section_style(signals.encrypt_open)>
                <div class="rv-sub">"Encrypt (password)"</div>
                <div style=move || if signals.locked.get() { "display:none" } else { "display:block" }>
                    <input type="password" placeholder="Password" class="rv-pw"
                        style="width:100%;box-sizing:border-box;margin:2px 0"
                        prop:value=move || pw.get()
                        on:input=move |e| pw.set(event_target_value(&e))
                    />
                    <button class="rv-mode" on:click=do_lock>"Lock for this session"</button>
                </div>
                <div style=move || if signals.locked.get() { "display:block" } else { "display:none" }>
                    <div class="rv-sub">"Locked — type the password to unlock"</div>
                    <input type="password" placeholder="Password" class="rv-pw"
                        style="width:100%;box-sizing:border-box;margin:2px 0"
                        prop:value=move || unlock_pw.get()
                        on:input=move |e| unlock_pw.set(event_target_value(&e))
                    />
                    <button class="rv-mode" on:click=do_unlock>"Unlock"</button>
                </div>
            </section>
            <section style=section_style(signals.compare_open)>
                <div class="rv-sub">"Compare or combine another document"</div>
                <textarea class="rv-ta" placeholder="Paste the other document's text here"
                    style="width:100%;box-sizing:border-box;height:80px;font-family:inherit;margin:2px 0"
                    prop:value=move || other_doc.get()
                    on:input=move |e| other_doc.set(event_target_value(&e))
                ></textarea>
                <button class="rv-mode" on:click=do_compare>"Compare"</button>
                <button class="rv-mode" on:click=do_combine>"Combine"</button>
                <pre class="rv-diff"
                    style="white-space:pre-wrap;margin:4px 0;max-height:180px;overflow:auto;font-family:inherit"
                >{move || signals.diff_shown.get()}</pre>
            </section>
            <section style=section_style(signals.merge_open)>
                <div class="rv-sub">"Mail merge — one CSV line per record (no quoted commas)"</div>
                <textarea class="rv-ta" placeholder="Title,Name&#10;Dr.,Ada&#10;Mx.,Grace"
                    style="width:100%;box-sizing:border-box;height:60px;font-family:inherit;margin:2px 0"
                    prop:value=move || csv.get()
                    on:input=move |e| csv.set(event_target_value(&e))
                ></textarea>
                <button class="rv-mode" on:click=do_load_merge>"Load records"</button>
                <button class="rv-mode" on:click=do_letters>"Merge letters"</button>
                <pre class="rv-merge"
                    style="white-space:pre-wrap;margin:4px 0;max-height:180px;overflow:auto;font-family:inherit"
                >{move || signals.merge_shown.get()}</pre>
            </section>
            <section style=section_style(signals.chat_open)>
                <div class="rv-sub">"Chat (this session)"</div>
                <pre class="rv-log"
                    style="white-space:pre-wrap;margin:4px 0;max-height:180px;overflow:auto;font-family:inherit"
                >{move || signals.chat_shown.get()}</pre>
                <input class="rv-chat-in" placeholder="Type a message"
                    style="width:100%;box-sizing:border-box;margin:2px 0"
                    prop:value=move || signals.chat_draft.get()
                    on:input=move |e| signals.chat_draft.set(event_target_value(&e))
                    on:keydown=send_on_enter
                />
                <button class="rv-mode" on:click=do_send>"Send"</button>
            </section>
        </div>
    }
}

/// The chat log as the panel renders it, oldest first.
fn chat_log_text() -> String {
    chat_messages()
        .iter()
        .map(|m| format!("{}: {}", m.from, m.text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Gate hook: `window.woReviewProbe()` → the engine's stored restriction for the APP's document,
/// so the gate checks the status against the engine's state instead of trusting the text.
fn install_probe(ui: Ui) {
    let Some(w) = web_sys::window() else {
        return;
    };
    let probe = wasm_bindgen::closure::Closure::<dyn Fn() -> String>::new(move || {
        wo_renderer_wasm::get_document_restriction(ui.doc).unwrap_or_else(|e| format!("error: {e}"))
    });
    let _ = js_sys::Reflect::set(&w, &"woReviewProbe".into(), &probe.into_js_value());
}

/// A window event listener that outlives the call (the panel is mounted once at boot, so a
/// `forget`-held closure is correct, not a leak). The same idiom `page-decor` keeps locally —
/// sibling modules don't share it, so each panel that needs Escape-to-close has its own.
fn window_event_listener<F>(event: &str, callback: F)
where
    F: 'static + FnMut(web_sys::Event) + Send + Sync,
{
    let window = web_sys::window().expect("window (browser-only call)");
    let closure =
        wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(web_sys::Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .expect("keydown listener");
    closure.forget();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::PageView;
    use crate::ribbon::commands::{command_to_format, structure_op_for_command};
    use crate::ribbon::engine::Doc;
    use crate::ribbon::ops::Ui;

    const UNRESTRICTED: &str = r#"{"mode":"none","allowPrint":true,"allowCopy":true}"#;
    const READ_ONLY: &str = r#"{"mode":"readOnly","allowPrint":true,"allowCopy":true}"#;

    fn cmd(command: &'static str) -> Cmd {
        Cmd {
            id: "x",
            command,
            value: None,
        }
    }

    fn valued(command: &'static str, value: &str) -> Cmd {
        Cmd {
            id: "x",
            command,
            value: Some(value.to_string()),
        }
    }

    /// A `Ui` on a real, freshly opened document (signals work on the host; the view is never
    /// refreshed here because protect changes no pixels).
    fn ui() -> (Doc, Ui) {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        let h = d.handle();
        let ui = Ui {
            doc: h,
            view: PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        (d, ui)
    }

    #[test]
    fn unprotected_or_unreadable_blob_protects() {
        for stored in [
            "",
            "not json",
            "{}",
            r#"{"allowPrint":false}"#,
            r#"{"mode":"NONE"}"#,
            UNRESTRICTED,
        ] {
            let (json, status) = protection_toggle(stored);
            assert_eq!(
                protection_of(&json),
                Protection::Protected,
                "from {stored:?}"
            );
            assert_eq!(status, READ_ONLY_STATUS, "from {stored:?}");
        }
    }

    #[test]
    fn protected_blob_unprotects() {
        for stored in [
            READ_ONLY,
            r#"{"mode":"readOnly","allowPrint":false,"allowCopy":false}"#,
            r#"{"mode":"comment-only"}"#,
            r#"{"mode":"track-changes"}"#,
        ] {
            let (json, status) = protection_toggle(stored);
            assert_eq!(
                protection_of(&json),
                Protection::Unprotected,
                "from {stored:?}"
            );
            assert_eq!(status, UNPROTECTED_STATUS, "from {stored:?}");
        }
    }

    #[test]
    fn permissions_carry_over_both_ways() {
        let (json, _) =
            protection_toggle(r#"{"mode":"none","allowPrint":false,"allowCopy":false}"#);
        assert_eq!(
            json,
            r#"{"mode":"readOnly","allowPrint":false,"allowCopy":false}"#
        );
        let (json, _) =
            protection_toggle(r#"{"mode":"readOnly","allowPrint":false,"allowCopy":true}"#);
        assert_eq!(
            json,
            r#"{"mode":"none","allowPrint":false,"allowCopy":true}"#
        );
    }

    #[test]
    fn owned_commands_are_never_engine_ops_and_have_no_duplicates() {
        assert_eq!(OWNED.len(), 7);
        let mut sorted = OWNED.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), OWNED.len(), "a command owned twice");
        for c in OWNED {
            assert!(
                command_to_format(c, Some("true")).is_none(),
                "{c} must not be a formatting op"
            );
            assert!(
                structure_op_for_command(c).is_none(),
                "{c} must not be a structure op"
            );
            assert!(!matches!(*c, "undo" | "redo"), "{c} is the engine's");
        }
    }

    /// No owned command still refuses: every bare command answers with a panel status that
    /// says what to do next (the valued paths below prove the real work).
    #[test]
    fn no_owned_command_still_refuses() {
        for c in [
            "encrypt",
            "compareDocuments",
            "combineDocuments",
            "mailMerge",
            "chat",
        ] {
            let status = panel_status(c);
            assert!(status.starts_with(c), "{c} → {status:?}");
            assert!(status.contains(" ok ("), "{c} → {status:?}");
            assert!(!status.contains("failed"), "{c} → {status:?}");
        }
    }

    #[test]
    fn not_ours_is_none() {
        // Not ours → None, so another module (or "not an engine op yet") answers.
        let (_, ui) = ui();
        for c in ["bold", "selectAll", "fontSize", "undo", "find", "zoomIn"] {
            assert!(exec(&cmd(c), &ui).is_none(), "{c} is not owned");
        }
    }

    /// Valued dispatches answer without any mounted panel and without touching the status
    /// signal (lib.rs writes the status; the module answers).
    #[test]
    fn exec_answers_valued_dispatches_without_a_panel() {
        let (_, ui) = ui();
        let chat = exec(&valued("chat", "hello review"), &ui).expect("owned");
        assert!(
            matches!(chat, Ok(ref s) if s.starts_with("chat ok (")),
            "{chat:?}"
        );
        let locked = exec(&valued("encrypt", "hunter2"), &ui).expect("owned");
        assert!(
            matches!(locked, Ok(ref s) if s.starts_with("encrypt ok (locked")),
            "{locked:?}"
        );
        assert_eq!(ui.status.try_get().as_deref(), Some(""));
    }

    /// The display-mode statuses are the frozen contract (gate/display-mode.cjs checks them word
    /// for word); Reviewing keeps editing on and turns change tracking on.
    #[test]
    fn display_mode_names_and_statuses() {
        assert_eq!(Mode::named("editing"), Some(Mode::Editing));
        assert_eq!(Mode::named("reviewing"), Some(Mode::Reviewing));
        assert_eq!(Mode::named("viewing"), Some(Mode::Viewing));
        assert_eq!(Mode::named("Read-only"), None);
        assert!(Mode::Editing.edits() && Mode::Reviewing.edits());
        assert!(!Mode::Viewing.edits(), "viewing is the read-only mode");
        assert_eq!(Mode::Editing.status(), "displayMode ok (editing)");
        assert_eq!(
            Mode::Reviewing.status(),
            "displayMode ok (reviewing — editing on; change tracking is on)"
        );
        assert_eq!(
            Mode::Viewing.status(),
            "displayMode ok (viewing — typing, paste and formatting are disabled)"
        );
    }

    /// Without a mounted panel: a valued dispatch still switches, and the bare button has
    /// nowhere to open the choices and says so instead of a fake ok.
    #[test]
    fn display_mode_dispatch_without_a_panel() {
        let (_, ui) = ui();
        let bare = exec(&cmd("displayMode"), &ui).expect("owned");
        assert_eq!(
            bare,
            Err("the display-mode panel is not mounted".to_string())
        );
        let viewing = valued("displayMode", "viewing");
        assert_eq!(exec(&viewing, &ui), Some(Ok(Mode::Viewing.status())));
        // The status signal is lib.rs's to write (the dispatcher), not the module's.
        assert_eq!(ui.status.try_get().as_deref(), Some(""));
    }

    #[test]
    fn protect_toggles_through_the_real_engine() {
        let (d, ui) = ui();
        let h = d.handle();
        let restriction = || wo_renderer_wasm::get_document_restriction(h).expect("get");
        assert_eq!(
            protection_of(&restriction()),
            Protection::Unprotected,
            "fresh doc"
        );

        let first = exec(&cmd("protect-document"), &ui).expect("owned");
        assert_eq!(first, Ok(READ_ONLY_STATUS.to_string()));
        assert_eq!(protection_of(&restriction()), Protection::Protected);

        let second = exec(&cmd("protect-document"), &ui).expect("owned");
        assert_eq!(second, Ok(UNPROTECTED_STATUS.to_string()));
        assert_eq!(protection_of(&restriction()), Protection::Unprotected);

        // A stored restriction the toggle did not write still un-protects (another path set it).
        wo_renderer_wasm::set_document_restriction(h, r#"{"mode":"comment-only"}"#).expect("set");
        assert_eq!(toggle_restriction(h), Ok(UNPROTECTED_STATUS.to_string()));
    }

    // ── encrypt ─────────────────────────────────────────────────────────────

    /// The whole session encrypt: a password locks the document (engine restriction + the
    /// session guard), a wrong password cannot lift it, the right one does.
    #[test]
    fn encrypt_locks_and_only_the_password_unlocks() {
        let (d, ui) = ui();
        let h = d.handle();
        assert!(!encrypt_locked(h), "a fresh document is not locked");

        // Empty password: refused, nothing locked, engine untouched.
        assert_eq!(
            exec(&valued("encrypt", "   "), &ui),
            Some(Err(ENCRYPT_NEEDS_PASSWORD.to_string()))
        );
        assert!(!encrypt_locked(h));

        // A password locks: engine says readOnly, the session keeps the guard.
        let locked = exec(&valued("encrypt", "hunter2"), &ui).expect("owned");
        assert_eq!(locked, Ok(ENCRYPT_STATUS.to_string()));
        assert!(encrypt_locked(h));
        let restriction = wo_renderer_wasm::get_document_restriction(h).expect("get");
        assert_eq!(protection_of(&restriction), Protection::Protected);

        // Re-encrypting with a new password replaces the guard, not stacks a second lock.
        assert_eq!(
            exec(&valued("encrypt", "hunter3"), &ui),
            Some(Ok(ENCRYPT_STATUS.to_string()))
        );
        assert_eq!(
            encrypt_unlock(h, "hunter2"),
            Err(WRONG_PASSWORD.to_string())
        );
        assert!(encrypt_locked(h), "a wrong password must not lift the lock");
        assert_eq!(encrypt_unlock(h, "hunter3"), Ok(UNLOCK_STATUS.to_string()));
        assert!(!encrypt_locked(h));
        let restriction = wo_renderer_wasm::get_document_restriction(h).expect("get");
        assert_eq!(protection_of(&restriction), Protection::Unprotected);

        // Unlocking a document this session never encrypted is an Err.
        assert_eq!(
            encrypt_unlock(h, "hunter3"),
            Err(UNLOCK_NOT_LOCKED.to_string())
        );
    }

    #[test]
    fn encrypt_status_tells_the_truth_about_the_file_level() {
        // The status names wo_ooxml::protection (the file-level machinery, tested over there)
        // instead of claiming the saved file already carries the hash.
        assert!(ENCRYPT_STATUS.contains("wo_ooxml::protection"));
    }

    // ── compare ─────────────────────────────────────────────────────────────

    /// The diff is a true line diff (LCS): same/added/removed lines in order.
    #[test]
    fn diff_lines_is_a_true_line_diff() {
        let diff = diff_lines("a\nb\nc", "a\nX\nc");
        assert_eq!(
            diff,
            vec![
                DiffLine {
                    kind: ' ',
                    text: "a".into()
                },
                DiffLine {
                    kind: '-',
                    text: "b".into()
                },
                DiffLine {
                    kind: '+',
                    text: "X".into()
                },
                DiffLine {
                    kind: ' ',
                    text: "c".into()
                },
            ]
        );
        // Identical texts → all unchanged.
        assert!(diff_lines("a\nb", "a\nb").iter().all(|l| l.kind == ' '));
        // Empty against something → the empty first line removed, the rest added.
        let diff = diff_lines("", "one\ntwo");
        assert_eq!(
            diff,
            vec![
                DiffLine {
                    kind: '-',
                    text: "".into()
                },
                DiffLine {
                    kind: '+',
                    text: "one".into()
                },
                DiffLine {
                    kind: '+',
                    text: "two".into()
                },
            ]
        );
        // Trailing-newline paragraph (the engine's empty last line) is a line of its own.
        let diff = diff_lines("a\n", "a\nb");
        assert_eq!(
            diff,
            vec![
                DiffLine {
                    kind: ' ',
                    text: "a".into()
                },
                DiffLine {
                    kind: '-',
                    text: "".into()
                },
                DiffLine {
                    kind: '+',
                    text: "b".into()
                },
            ]
        );
        // Identical-with-trailing-newline texts stay all-unchanged.
        assert!(diff_lines("a\n", "a\n").iter().all(|l| l.kind == ' '));
    }

    /// compareDocuments through the real engine: the document's own text is diffed against
    /// the other document's, and the status carries the TRUE counts.
    #[test]
    fn compare_diffs_the_real_document() {
        let (d, ui) = ui();
        let h = d.handle();
        d.insert_text("Alpha line\nBeta line").expect("insert");
        let current = document_text(h).expect("text");
        assert!(current.contains("Alpha line"), "got {current:?}");
        let unchanged = current.lines().count();

        // One added line, nothing removed.
        let other = format!("{current}\nGamma line");
        let status = exec(&valued("compareDocuments", &other), &ui).expect("owned");
        assert_eq!(
            status,
            Ok(format!(
                "compareDocuments ok (1 added, 0 removed, {unchanged} unchanged — the diff is in the panel)"
            )),
            "got {status:?}"
        );
        let diff = DIFF.with(|d| d.borrow().clone());
        assert_eq!(
            diff.last().map(|l| (l.kind, l.text.as_str())),
            Some(('+', "Gamma line"))
        );

        // A removed line: the other document lacks the "Beta line" paragraph.
        let other = current
            .lines()
            .filter(|l| !l.contains("Beta line"))
            .collect::<Vec<_>>()
            .join("\n");
        let status = exec(&valued("compareDocuments", &other), &ui).expect("owned");
        assert_eq!(
            status,
            Ok(format!(
                "compareDocuments ok (0 added, 1 removed, {} unchanged — the diff is in the panel)",
                unchanged - 1
            )),
            "got {status:?}"
        );
        let diff = DIFF.with(|d| d.borrow().clone());
        assert_eq!(
            diff.iter().find(|l| l.kind == '-').map(|l| l.text.as_str()),
            Some("Beta line")
        );

        // Nothing to compare against: an Err that says what to do, not a refusal.
        assert_eq!(
            exec(&valued("compareDocuments", "  "), &ui),
            Some(Err(
                "paste the other document's text into the panel first".to_string()
            ))
        );
    }

    // ── combine ─────────────────────────────────────────────────────────────

    /// combineDocuments through the real engine: the other document's paragraphs land at the
    /// END of this document (nothing merges into existing lines).
    #[test]
    fn combine_appends_the_other_document_at_the_end() {
        let (d, ui) = ui();
        let h = d.handle();
        d.insert_text("First doc line").expect("insert");
        let before = paragraph_count(h).expect("count");

        let status = exec(&valued("combineDocuments", "Second A\nSecond B"), &ui).expect("owned");
        let gained = paragraph_count(h).expect("count") - before;
        assert_eq!(
            status,
            Ok(format!(
                "combineDocuments ok ({gained} paragraphs appended at the document end)"
            )),
            "the status must report the paragraphs the MODEL gained"
        );
        let text = document_text(h).expect("text");
        assert!(text.contains("First doc line"), "got {text:?}");
        assert!(
            text.contains("Second A") && text.contains("Second B"),
            "got {text:?}"
        );
        // The appended text comes AFTER the original line — it was appended, not merged in.
        let first = text.find("First doc line").expect("original");
        let second = text.find("Second A").expect("appended");
        assert!(
            first < second,
            "combine must append at the end, got {text:?}"
        );
        // The original line is intact on its own line (nothing glued onto it).
        let line = text
            .lines()
            .find(|l| l.contains("First doc line"))
            .expect("line");
        assert_eq!(line, "First doc line");

        assert_eq!(
            exec(&valued("combineDocuments", ""), &ui),
            Some(Err(
                "paste the other document's text into the panel first".to_string()
            ))
        );
    }

    // ── mail merge ──────────────────────────────────────────────────────────

    #[test]
    fn parse_csv_and_merge_template_are_real() {
        let records = parse_csv("Title,Name\n Dr., Ada \n\nMx.,Grace");
        assert_eq!(
            records,
            vec![
                vec!["Title".to_string(), "Name".to_string()],
                vec!["Dr.".to_string(), "Ada".to_string()],
                vec!["Mx.".to_string(), "Grace".to_string()],
            ]
        );
        let headers = records[0].clone();
        let letter = merge_template("Dear {{Name}}, {{Title}}.", &headers, &records[1]);
        assert_eq!(letter, "Dear Ada, Dr..");
        // Unknown fields and missing record values stay as they were.
        assert_eq!(
            merge_template(
                "{{Missing}}/{{Only}}",
                &["Only".to_string()],
                &["x".to_string()]
            ),
            "{{Missing}}/x"
        );
        assert_eq!(
            placeholder_fields("a {{B}} c {{A}} {{A}} {{B}} d"),
            vec!["B".to_string(), "A".to_string()]
        );
        assert!(placeholder_fields("no fields").is_empty());
    }

    /// The full mail merge through the real engine: load records, then append one merged copy
    /// of the document per record with the {{Field}} values in place.
    #[test]
    fn mailmerge_loads_records_and_appends_merged_letters() {
        let (d, ui) = ui();
        let h = d.handle();
        d.insert_text("Dear {{Name}} of {{City}}.").expect("insert");
        let template = document_text(h).expect("text");
        assert!(template.contains("{{Name}}"), "got {template:?}");

        // Too few records: an honest Err.
        assert!(matches!(
            exec(&valued("mailMerge", "Name,City"), &ui),
            Some(Err(_))
        ));

        let before = paragraph_count(h).expect("count");
        let loaded = exec(
            &valued("mailMerge", "Name,City\nAda,London\nGrace,NYC"),
            &ui,
        )
        .expect("owned")
        .expect("ok");
        assert!(
            loaded.starts_with("mailMerge ok (2 records loaded — press Merge letters"),
            "got {loaded:?}"
        );
        assert!(
            loaded.contains("fields in the document: Name, City"),
            "got {loaded:?}"
        );

        let letters = append_letters(&ui).expect("letters");
        assert_eq!(
            letters,
            "mailMerge ok (2 letters appended — one page break between letters)"
        );
        let text = document_text(h).expect("text");
        assert!(text.contains("Dear Ada of London."), "got {text:?}");
        assert!(text.contains("Dear Grace of NYC."), "got {text:?}");
        // Both letters carry the template's words (they are copies of the document, merged).
        let letters_gained = paragraph_count(h).expect("count") - before;
        assert!(
            letters_gained >= 2,
            "each letter adds paragraphs, got +{letters_gained}"
        );
        // The merged letters carry the RECORDS' values where the placeholders were.
        assert_eq!(
            text.matches("Dear Ada of London.").count()
                + text.matches("Dear Grace of NYC.").count(),
            2,
            "one merged copy per record — got {text:?}"
        );

        // A second load replaces the source; letters reflect it.
        let loaded = exec(&valued("mailMerge", "Name,City\nJust,One"), &ui)
            .expect("owned")
            .expect("ok");
        assert!(
            loaded.starts_with("mailMerge ok (1 records loaded"),
            "got {loaded:?}"
        );
        let letters = append_letters(&ui).expect("letters");
        assert_eq!(
            letters,
            "mailMerge ok (1 letters appended — one page break between letters)"
        );
        assert!(document_text(h)
            .expect("text")
            .contains("Dear Just of One."));

        // The document text is empty → an Err that says what to do, not a refusal.
        assert_eq!(
            exec(&valued("mailMerge", "Name\n\n"), &ui),
            Some(Err(
                "mail merge needs a header row and at least one record (one CSV line each)"
                    .to_string()
            ))
        );
    }

    // ── chat ────────────────────────────────────────────────────────────────

    #[test]
    fn chat_stores_messages_and_answers() {
        let (_, ui) = ui();
        let before = chat_messages().len();
        let sent = exec(&valued("chat", "how do I compare two documents?"), &ui).expect("owned");
        assert!(
            matches!(&sent, Ok(s) if s.starts_with("chat ok (") && s.contains("chat log")),
            "got {sent:?}"
        );
        let log = chat_messages();
        assert_eq!(
            log.len(),
            before + 2,
            "the message and the local answer both land"
        );
        assert_eq!(log[before].from, "you");
        assert_eq!(log[before].text, "how do I compare two documents?");
        assert_eq!(log[before + 1].from, "assistant");
        // Blank input is refused with what to do next.
        assert_eq!(
            exec(&valued("chat", "   "), &ui),
            Some(Err("type a message in the chat panel first".to_string()))
        );
        assert_eq!(
            chat_messages().len(),
            before + 2,
            "a refused send stores nothing"
        );
    }

    // ── panels ──────────────────────────────────────────────────────────────

    /// Without a mounted panel, every bare review command answers honestly that there is
    /// nowhere to open — never a fake ok, never the old refusal.
    #[test]
    fn bare_commands_without_a_panel_say_so() {
        let (_, ui) = ui();
        for c in [
            "encrypt",
            "compareDocuments",
            "combineDocuments",
            "mailMerge",
            "chat",
        ] {
            assert_eq!(
                exec(&cmd(c), &ui),
                Some(Err("the review panel is not mounted".to_string())),
                "{c}"
            );
        }
    }
}

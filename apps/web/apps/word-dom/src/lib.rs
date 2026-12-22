//! word-dom — the Pivot-1 spike: a `contenteditable` semantic-DOM Word editor whose every edit
//! is a `wo_ooxml_ops::DocOp`. The browser owns layout, caret, selection, IME and scrolling;
//! Rust owns the model. The DOM is a *projection* of the model that is reconciled in place
//! (never re-rendered wholesale), so the caret survives every keystroke — the kill criterion.

mod dom;
pub mod html_paste;

use std::cell::{Cell, RefCell};

use js_sys::Array;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Blob, ClipboardItem, Element, HtmlElement};

use dom::{
    Caret, DomCtx, ModelRange, Target, caret_dom, caret_range, caret_to_model, count_paras,
    get_para, layout_comments, page_layout, reconcile_para, sel_dom, selection_to_model,
};
use wo_ooxml::OoxmlParser;
use wo_ooxml::model::{
    Comment, DocxBlock, DocxBody, DocxParagraph, OoxmlDocument, SectPrGeometry, TextAlignment,
    UnderlineType,
};
use wo_ooxml_ops::list::MAX_LIST_LEVEL;
use wo_ooxml_ops::revision::{revision_spans, tracking};
use wo_ooxml_ops::{
    DocModel, DocOp, ListKind, MarginPreset, Orientation, PageSetup, PaperSize, RunAttrs, WrapMode,
};
use wo_ooxml_ops::{LINK_COLOR, next_comment_id, next_link_id};

use crate::html_paste::rich_or_plain;
use wo_ooxml_ops::paste::paste_ops;

/// Word's indent step for Increase / Decrease indent on a plain paragraph: half an inch.
const INDENT_STEP_TWIPS: i32 = 720;

/// The MIME type of a .docx package — what Save sends the document store.
const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// The parity fixture — a running footer, a field TOC and an anchored comment; see
/// `ribbon-leptos/tests/fixture/make-fixture.py`. Embedded so the spike boots offline.
const FIXTURE_DOCX: &[u8] = include_bytes!("../../ribbon-leptos/tests/fixture/rich-fixture.docx");

/// One history entry: the ops that invert the edit — in the order they were applied — and
/// the selection the edit replaced. Undo applies them back to front, redo front to back;
/// ONE entry is ONE Ctrl+Z even when it holds many ops (Replace all's replacements go into
/// one entry, so Undo takes them all back in one step). Undo also brings the replaced
/// selection back — the letter flow caught the caret landing at the paragraph end after an
/// undo instead of where the undone edit happened.
struct Step {
    inverses: Vec<DocOp>,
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
    /// The word count the status bar shows; refreshed after every op that lands.
    static WORDS: RwSignal<usize> = RwSignal::new(0);
    /// The ORIGINAL upload's package bytes, kept at open (WD-BRIDGE): the carrier the save
    /// merges the freshly serialized minimal package over, so parts the model does not
    /// represent (a `word/charts/chart3.xml` the model re-christens, a theme, media) reach
    /// the saved document instead of vanishing with the minimal one. `None` for a document
    /// never opened from bytes — the save is the minimal package, as before.
    static ORIGINAL_DOCX: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
    /// Zoom percentage — the `.page` scales with `style: zoom`.
    static ZOOM: RwSignal<u32> = RwSignal::new(100);
    /// The open file's name: the document tab, and what Save downloads as.
    static DOC_NAME: RwSignal<String> = RwSignal::new(String::new());
    /// The active ribbon tab.
    static TAB: RwSignal<Tab> = RwSignal::new(Tab::Home);
    /// The ribbon's scroll viewport (the `.ribbon` in the ribbon row): the scroll controls turn
    /// it, and the measure of whether they are needed reads it.
    static RIBBON_VIEWPORT: NodeRef<leptos::html::Div> = NodeRef::new();
    /// The active tab's groups are wider than the ribbon row at the current window width: the
    /// scroll controls at the row's ends show (`.ribbon-row.wide`). Measured from the laid-out
    /// DOM by `refresh_ribbon_wide` — after mount, after every tab switch and window resize.
    static RIBBON_WIDE: RwSignal<bool> = RwSignal::new(false);
    /// The page setup of the body's section (`w:pgSz` + `w:pgMar`, twips) — what the Layout
    /// tab's Margins, Orientation and Size buttons show as pressed. `None` until a document
    /// is open. Refreshed after every op (the Layout tab's own write its inverse).
    static LAYOUT: RwSignal<Option<SectPrGeometry>> = RwSignal::new(None);
    /// The formatting AT the caret: what the Font boxes show, what Bold/Italic/Underline/
    /// Strikethrough and the Paragraph buttons (alignment, Bullets, Numbering) show as pressed
    /// — the Word ribbon's live state. Refreshed on every selection change (the same way the
    /// word count is refreshed after every op).
    static CARET_FMT: RwSignal<CaretFmt> = RwSignal::new(CaretFmt::default());
    /// The colour the Font-colour button applies — Word's split-button "current" colour; the
    /// palette arrow picks another one, the button itself re-applies the current one.
    static FONT_COLOR: RwSignal<&'static str> = RwSignal::new("E00000");
    /// The Font-colour palette is open (a fixed-position strip of swatches).
    static PALETTE: RwSignal<bool> = RwSignal::new(false);
    /// Where the palette sits: the arrow button's box, measured when it opened the palette.
    static PALETTE_POS: RwSignal<(f64, f64)> = RwSignal::new((220.0, 130.0));
    /// The selection the Font boxes remembered when they took the focus: a `<select>` steals
    /// the focus from the document, so its `change` must act on what WAS selected, then hand
    /// the focus back.
    static BOX_SEL: RefCell<Option<ModelRange>> = const { RefCell::new(None) };
    /// The Insert tab's Table size picker is open (a fixed grid of cells under the Table button).
    static PICKER: RwSignal<bool> = RwSignal::new(false);
    /// Where the picker sits: the Table button's box, measured when it opened the picker.
    static PICKER_POS: RwSignal<(f64, f64)> = RwSignal::new((0.0, 0.0));
    /// The picker cell the pointer is over, as `(rows, cols)` from the corner — the cells up to
    /// it light up and the caption names the size; `(0, 0)` when nothing is hovered.
    static PICK: RwSignal<(u32, u32)> = RwSignal::new((0, 0));
    /// Where the caret was when Insert › Picture opened the file chooser: the browser's
    /// dialog takes the window's focus, and the picture must land where the user left the
    /// caret even if the live selection does not survive it.
    static PICTURE_CARET: Cell<Option<Caret>> = const { Cell::new(None) };
    /// The Find and Replace dialog is open (Ctrl+H / Ctrl+F open it, Escape closes it).
    static FIND_OPEN: RwSignal<bool> = RwSignal::new(false);
    /// The dialog's result line — how many matches the search found, how many a Replace all
    /// replaced: visible text, the way Word reports what it did.
    static FIND_COUNT: RwSignal<String> = RwSignal::new(String::new());
    /// The hit the last Find next selected. Replace acts on it when the live selection is
    /// gone — typing into the dialog's boxes takes the browser's selection, and Word keeps
    /// the found item (so does this dialog). Re-checked against the model before use: the
    /// document may have moved since.
    static FIND_SEL: RefCell<Option<FindHit>> = const { RefCell::new(None) };
    /// Review › Comments: the comment margin beside the page is shown (Word's default).
    static COMMENTS_SHOWN: RwSignal<bool> = RwSignal::new(true);
    /// Review › Spell check: the browser marks misspelt words in the document area (on by
    /// default — the `spellcheck` attribute of the page).
    static SPELL_CHECK: RwSignal<bool> = RwSignal::new(true);
    /// Review › Track changes: the switch is the document's `w:trackRevisions` — the saved
    /// file keeps it. Re-read from the body when a document opens; `toggle_track_changes`
    /// writes it into the body (a mode, not an op — Word does not undo it).
    static TRACK_ON: RwSignal<bool> = RwSignal::new(false);
    /// The New comment box is open: a small window beside the selection where the comment is
    /// typed; Post (or Enter) adds it, Discard (or Escape) drops it.
    static COMMENT_EDITOR: RwSignal<bool> = RwSignal::new(false);
    /// The selection the New comment is about — remembered when the box opens, so it
    /// survives the box taking the focus.
    static COMMENT_SEL: RefCell<Option<ModelRange>> = const { RefCell::new(None) };
    /// Where the New comment box sits: the top of the selection it is about (viewport px).
    static COMMENT_POS: RwSignal<f64> = RwSignal::new(150.0);
    /// The Insert › Link dialog is open (Insert tab › Link).
    static LINK_OPEN: RwSignal<bool> = RwSignal::new(false);
    /// What the Link dialog is about — remembered when it opened, so it survives the dialog's
    /// box taking the focus: a range (that text becomes the link), a caret (the address is
    /// inserted as the linked text — Word's rule), or nothing (no caret in the document).
    static LINK_SEL: RefCell<Option<ModelRange>> = const { RefCell::new(None) };
    /// The document-store document that is open: the contents URL it was loaded from
    /// (`?doc=<store>/api/documents/<id>/contents`), which Save PUTs the edited bytes back to.
    /// `None` for a plain file URL, a picked file or the fixture — those download on Save.
    static DOC_STORE_URL: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The document store's bearer token (`?token=`): sent as `Authorization: Bearer` on the
    /// open and on every save; `None` when the store trusts the network.
    static AUTH_TOKEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The run formatting the ribbon reflects at the caret. `font`/`size_pt`/`color` are `None`
/// when the run carries no explicit value ("(default)" in the boxes).
#[derive(Clone, Debug, PartialEq)]
struct CaretFmt {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    font: Option<String>,
    size_pt: Option<f32>,
    color: Option<String>,
    /// The paragraph's alignment at the caret (Left when it says nothing) — which of the
    /// four alignment buttons shows pressed.
    align: TextAlignment,
    /// The paragraph is a bulleted / a numbered list item — Bullets and Numbering pressed.
    bullet: bool,
    number: bool,
    /// The paragraph's style (`w:pStyle`) at the caret; `None` is body text — the document's
    /// default style, which the gallery calls Normal. Which style tile shows pressed.
    style_id: Option<String>,
}

impl Default for CaretFmt {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: None,
            size_pt: None,
            color: None,
            align: TextAlignment::Left,
            bullet: false,
            number: false,
            style_id: None,
        }
    }
}

/// Word's quick-style gallery, the first row: the five styles everybody reaches for, with
/// OOXML's own style ids. Normal is the document's default style, which a paragraph carries
/// as no `w:pStyle` at all — so its tile sets `None`. A style the document does not define
/// still gets set (Word adds the definition when a built-in is used); the page shows it as
/// body text until the document defines it.
const GALLERY: &[(&str, Option<&str>)] = &[
    ("Normal", None),
    ("Heading 1", Some("Heading1")),
    ("Heading 2", Some("Heading2")),
    ("Title", Some("Title")),
    ("Quote", Some("Quote")),
];

/// The font families the family box offers, in the order Word's gallery lists the common ones.
const FONT_CHOICES: &[&str] = &[
    "Calibri",
    "Times New Roman",
    "Liberation Serif",
    "Arial",
    "Liberation Sans",
    "Georgia",
    "Verdana",
    "Courier New",
];

/// Font sizes in points — Word's own size list.
const SIZE_CHOICES: &[u32] = &[8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

/// The Font-colour palette: Word's standard colours.
const COLOR_CHOICES: &[&str] = &[
    "000000", "404040", "C00000", "E00000", "ED7D31", "FFC000", "70AD47", "00B050", "0070C0",
    "7030A0",
];

/// A ribbon tab: what the content row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    File,
    Home,
    Insert,
    Layout,
    Review,
    View,
}

/// Who a new comment is by — the editor has no signed-in user; Word writes the user's name.
const COMMENT_AUTHOR: &str = "Anonymous";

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

/// The paragraph `n` further down than `target` — a cell's paragraph inside the cell, a body
/// paragraph in the body.
fn para_plus(target: Target, n: usize) -> Target {
    match target {
        Target::Body(i) => Target::Body(i + n),
        Target::Cell {
            table,
            row,
            cell,
            para,
        } => Target::Cell {
            table,
            row,
            cell,
            para: para + n,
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

/// Touch every UI signal BEFORE the view mounts: a thread_local signal created lazily inside a
/// reactive owner dies with that owner (the ribbon tab switch panicked with "reactive value
/// already disposed"). Created here — outside any owner — they live for the page's lifetime.
fn init_signals() {
    let _ = status();
    let _ = words();
    let _ = zoom_pct();
    let _ = doc_name();
    let _ = active_tab();
    let _ = RIBBON_VIEWPORT.with(|r| r.get());
    let _ = ribbon_wide();
    let _ = caret_fmt();
    let _ = font_color();
    let _ = palette_open();
    let _ = palette_pos();
    let _ = picker_open();
    let _ = picker_pos();
    let _ = pick();
    let _ = find_open();
    let _ = find_count();
    let _ = layout();
    let _ = comments_shown();
    let _ = spell_check();
    let _ = track_changes_on();
    let _ = comment_editor_open();
    let _ = comment_pos();
    let _ = link_open();
}

/// Apply an op to the model, reconcile the DOM in place, restore the caret. Returns the inverse.
fn apply(op: DocOp) -> Result<DocOp, String> {
    // A page-layout op (its own inverse included) moves no text: the sheets keep their
    // paragraphs and take the section's width, height and margins.
    let page_layout_op = matches!(op, DocOp::SetPageLayout { .. });
    let inverse = BODY.with(|b| {
        let mut b = b.borrow_mut();
        DocModel { body: &mut b }
            .apply(&op)
            .map_err(|e| e.to_string())
    })?;
    DOM.with(|dom| {
        let mut dom = dom.borrow_mut();
        dom.revision += 1;
        // Paragraph count changed (Enter / merge, in body or cell), a block came or went (a
        // table, a picture), or the sheets changed (a page break came, went or moved: the
        // text after it belongs on another page): re-render the page — rare, so a caret
        // restore through the model offset is acceptable here.
        let rendered = dom.rendered_paras;
        let blocks = dom.rendered_blocks;
        let body = BODY.with(|b| b.borrow().clone());
        let layout = page_layout(&body);
        if rendered != count_paras(&body) || blocks != body.blocks.len() || !dom.lays_out(&layout) {
            dom.render_all(&body);
        } else {
            reconcile_para(&mut dom, &body);
            if page_layout_op {
                dom.apply_page_geometry(&body);
            }
        }
        // The comment cards sit beside their paragraphs: a paragraph that moved, grew a
        // comment or lost one moves its card.
        layout_comments(&dom, &body);
    });
    refresh_words();
    refresh_caret_format();
    refresh_layout();
    Ok(inverse)
}

/// The page setup the Layout tab reflects: the body's section as it is now — Word's
/// new-document defaults for a body without a page setup to read.
fn refresh_layout() {
    LAYOUT.with(|l| l.set(BODY.with(|b| b.borrow().page_geometry_tw().unwrap_or_default().into())));
}

fn layout() -> Option<SectPrGeometry> {
    LAYOUT.with(|l| l.get())
}

/// The geometry the Layout tab's buttons read: the body's page setup, Word's new-document
/// defaults when there is none yet.
fn page_setup() -> SectPrGeometry {
    layout().unwrap_or_default()
}

/// The word count the status bar shows: whitespace-separated words over every paragraph of the
/// document — top-level and in table cells, exactly what a person would count.
fn word_count() -> usize {
    let words_in = |p: &wo_ooxml::model::DocxParagraph| {
        p.runs
            .iter()
            .map(|r| r.text.split_whitespace().count())
            .sum::<usize>()
    };
    BODY.with(|b| {
        b.borrow()
            .blocks
            .iter()
            .map(|blk| match blk {
                DocxBlock::Paragraph(p) => words_in(p),
                DocxBlock::Table(t) => t
                    .rows
                    .iter()
                    .flat_map(|r| &r.cells)
                    .map(|c| c.paragraphs.iter().map(&words_in).sum::<usize>())
                    .sum::<usize>(),
                DocxBlock::Image(_) => 0,
            })
            .sum()
    })
}

fn refresh_words() {
    WORDS.with(|w| w.set(word_count()));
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
    record_many(vec![inverse], before);
}

/// One history entry over several ops (`Replace all`): every inverse goes into ONE Step, so
/// Undo takes the whole edit back in one step. The inverses arrive in the order the ops were
/// applied; `history` walks them backwards.
fn record_many(inverses: Vec<DocOp>, before: Option<ModelRange>) {
    UNDO.with(|u| u.borrow_mut().push(Step { inverses, before }));
    REDO.with(|r| r.borrow_mut().clear());
}

/// Undo (`Ctrl+Z`) / redo (`Ctrl+Shift+Z`) — the keyboard and the toolbar share this path. The
/// selection the undone edit replaced comes back; the selection it displaces is remembered for
/// the way back. A Step holds its inverses chronologically: undo applies them last first, redo
/// first first — and the inverses `apply` hands back go into the counter-step the same way.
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
    let mut back: Vec<DocOp> = Vec::new();
    if redo {
        for op in &step.inverses {
            if let Ok(inverse) = apply(op.clone()) {
                back.push(inverse);
            }
        }
        UNDO.with(|u| {
            u.borrow_mut().push(Step {
                inverses: back,
                before: displaced,
            })
        });
    } else {
        for op in step.inverses.iter().rev() {
            if let Ok(inverse) = apply(op.clone()) {
                back.insert(0, inverse);
            }
        }
        REDO.with(|r| {
            r.borrow_mut().push(Step {
                inverses: back,
                before: displaced,
            })
        });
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
    let mut ended_list = false;
    let result = (|| -> Result<DocOp, String> {
        match input_type.as_str() {
            "insertText" => {
                let text = ev.data().unwrap_or_default();
                // One op per character keeps undo granular and mirrors the engine's own path.
                // The offset ADVANCES with each char — inserting every char at the caret the
                // event started with reverses multi-char insertions (the spike's 3rd finding).
                let mut last = None;
                for (offset, ch) in (c.offset..).zip(text.chars()) {
                    last = Some(apply(wrap_op(
                        c.target,
                        DocOp::InsertText {
                            para,
                            char: offset,
                            text: ch.to_string(),
                        },
                    ))?);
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
            "insertParagraph" => {
                // Enter on an empty list item ends the list, as in Word: the paragraph stays
                // and becomes plain. Anywhere else the split carries the list to the new
                // paragraph (SplitParagraph copies the properties), so the next item follows.
                let empty_list_item = c.offset == 0
                    && para_len(c.target) == 0
                    && BODY.with(|b| {
                        get_para(&b.borrow(), c.target)
                            .is_some_and(|p| p.properties.num_id.is_some_and(|n| n != 0))
                    });
                if empty_list_item {
                    ended_list = true;
                    apply(wrap_op(
                        c.target,
                        DocOp::SetListLevel {
                            para,
                            level: 0,
                            num_id: 0,
                        },
                    ))
                } else {
                    apply(wrap_op(
                        c.target,
                        DocOp::SplitParagraph {
                            para,
                            char: c.offset,
                        },
                    ))
                }
            }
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
                    Err(match c.target {
                        Target::Body(_) => "delete at document start".into(),
                        Target::Cell { .. } => "delete at cell start".into(),
                    })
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
                    Err("delete at paragraph end".into())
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
            other => Err(format!("unhandled beforeinput {other}")),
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
                "insertParagraph" if ended_list => (c.target, 0),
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

/// `paste` — the clipboard's `text/html` when it has any (a web page, Word: `paste_rich`,
/// one history entry), else `text/plain` as it is.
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
    let html = dt
        .get_data("text/html")
        .ok()
        .filter(|h| !h.trim().is_empty());
    paste_rich(c, html.as_deref(), &text);
}

/// Paste: the clipboard's HTML read through `wo-html` (`html_paste`) into paragraphs — or,
/// when there is no HTML with text, its plain text — planned by the engine (`paste_ops`) and
/// applied as ONE history entry, so one Ctrl+Z takes the whole paste back, formatting, lists,
/// links and paragraphs alike. One path for the browser's paste event and the ribbon's Paste.
fn paste_rich(c: Caret, html: Option<&str>, text: &str) {
    let paste = rich_or_plain(html, text);
    if paste.paragraphs.is_empty() {
        return;
    }
    let mut c = c;
    match replace_selection(&selection_before(), &c) {
        Ok(Some(at)) => c.offset = at,
        Ok(None) => {}
        Err(e) => {
            set_status(e);
            return;
        }
    }
    // The paragraph at the caret and the document's link relationships: a link to an address
    // the document knows reuses that relationship (a cell's paragraphs paste the same way —
    // `InCell` carries the relationships along).
    let body = BODY.with(|b| b.borrow().clone());
    let dest = get_para(&body, c.target).cloned();
    let rels = body.hyperlink_rels.clone();
    let Some(dest) = dest else { return };
    let plan = match paste_ops(&dest, target_para(c.target), c.offset, &paste, &rels) {
        Ok(plan) => plan,
        Err(e) => {
            set_status(e.to_string());
            return;
        }
    };
    let before = Some(caret_range(c));
    let mut inverses = Vec::with_capacity(plan.ops.len());
    for op in &plan.ops {
        match apply(wrap_op(c.target, op.clone())) {
            Ok(inverse) => inverses.push(inverse),
            Err(e) => {
                // What landed is one history entry too, so Undo takes it back as one step.
                record_many(std::mem::take(&mut inverses), before.clone());
                set_status(e);
                return;
            }
        }
    }
    record_many(inverses, before);
    // The plan's caret is relative to the paragraph at the caret.
    restore_caret(Caret {
        target: para_plus(c.target, plan.caret.0 - target_para(c.target)),
        offset: plan.caret.1,
    });
    set_status("paste");
}

/// Ctrl/⌘+B/I/U and Ctrl/⌘+Z / Shift+Z — the format toggles go through `FormatRun`.
fn on_keydown(ev: web_sys::KeyboardEvent) {
    // Case-insensitive: with Shift held (Ctrl+Shift+Z is redo) or Caps Lock on, the browser
    // reports "Z", and a lowercase-only match left those shortcuts dead.
    let (ctrl, key) = (
        ev.ctrl_key() || ev.meta_key(),
        ev.key().to_ascii_lowercase(),
    );
    if !ctrl {
        return;
    }
    if key == "enter" {
        // Ctrl+Enter is Word's page break, not a paragraph split: the browser must not turn
        // it into `insertParagraph`.
        ev.prevent_default();
        insert_page_break();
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
    run_attr_map(body, target, at, f).unwrap_or(false)
}

/// The run at model offset `at` of `target`, mapped through `f` — the run that carries the
/// caret decides what the ribbon shows (`None` when the paragraph has no runs at all).
fn run_attr_map<T>(
    body: &DocxBody,
    target: Target,
    at: usize,
    f: impl Fn(&wo_ooxml::model::DocxRun) -> T,
) -> Option<T> {
    let p = get_para(body, target)?;
    let mut off = 0usize;
    for r in &p.runs {
        let len = r.text.chars().count();
        if at < off + len || (len == 0 && at == off) {
            return Some(f(r));
        }
        off += len;
    }
    p.runs.last().map(f)
}

/// Open DOCX bytes: parse → model → DOM.
#[wasm_bindgen]
pub fn open_docx(bytes: &[u8]) -> Result<(), JsValue> {
    let doc = OoxmlParser::new()
        .parse(bytes)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    // The document's own styles give a styled paragraph its look (and the gallery tiles
    // theirs); a package without a styles part shows every style as body text.
    dom::index_styles(OoxmlParser::new().parse_docx_styles(bytes).unwrap_or(None));
    let body = doc.docx_body.clone().unwrap_or_default();
    BODY.with(|b| *b.borrow_mut() = body);
    // The carrier (WD-BRIDGE): the save merges over these bytes, so every part the editor
    // model does not represent survives. Cleared on the next open — the carrier is always
    // the document the user actually opened.
    ORIGINAL_DOCX.with(|c| *c.borrow_mut() = Some(bytes.to_vec()));
    UNDO.with(|u| u.borrow_mut().clear());
    REDO.with(|r| r.borrow_mut().clear());
    let body = BODY.with(|b| b.borrow().clone());
    DOM.with(|dom| dom.borrow_mut().render_all(&body));
    refresh_words();
    refresh_layout();
    refresh_track_changes();
    set_status(format!(
        "opened {} blocks",
        BODY.with(|b| b.borrow().blocks.len())
    ));
    Ok(())
}

/// The edited document as DOCX bytes (what Save sends). Public for the native round-trip
/// test, which drives the same open → save path.
///
/// WD-BRIDGE: the freshly serialized minimal package is merged over the ORIGINAL upload's
/// bytes (`open_docx` keeps them), so parts the model does not represent survive the save.
/// A merge error falls back to the minimal package WITH the error named in the save status —
/// never a silent drop.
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
    let minimal = wo_ooxml::OoxmlSerializer::new()
        .serialize(&doc)
        .map_err(|e| e.to_string())?;
    let carrier = ORIGINAL_DOCX.with(|c| c.borrow().clone());
    match carrier {
        None => Ok(minimal),
        Some(original) => match wo_ooxml::merge_package(&original, &minimal) {
            Ok(merged) => Ok(merged),
            Err(e) => {
                set_status(format!("save fell back to the minimal package: {e}"));
                Ok(minimal)
            }
        },
    }
}

/// Save. A document opened from the document store is PUT back to the contents URL it came
/// from — the store's contract (`PUT /api/documents/{id}/contents`, the bearer token on the
/// page when there is one); a `?doc_id=` session goes to the same contract on the page's own
/// origin; anything else downloads a .docx, as before. Kept honest: no store, or a store that
/// refuses, is an honest error — never a fake success.
#[wasm_bindgen]
pub async fn save() -> Result<(), JsValue> {
    let bytes = current_docx().map_err(|e| JsValue::from_str(&e))?;
    let url = DOC_STORE_URL
        .with(|s| s.borrow().clone())
        .or_else(|| doc_id().map(|id| format!("{}/api/documents/{id}/contents", docserver_base())));
    let Some(url) = url else {
        download(&doc_download_name(), &bytes);
        set_status("downloaded");
        return Ok(());
    };
    let token = AUTH_TOKEN.with(|t| t.borrow().clone());
    let resp = fetch(&url, "PUT", Some(&bytes), token.as_deref()).await?;
    if !resp.ok() {
        return Err(JsValue::from_str(&format!(
            "save failed: the document store answered HTTP {}",
            resp.status()
        )));
    }
    set_status(format!(
        "saved to the document store ({} bytes)",
        bytes.len()
    ));
    Ok(())
}

/// What Save downloads as: the open file's name, `.docx` ensured.
fn doc_download_name() -> String {
    let n = DOC_NAME.with(|d| d.get());
    if n.is_empty() {
        "document.docx".to_string()
    } else {
        with_docx(&n)
    }
}

/// `name` with the `.docx` extension ensured.
fn with_docx(name: &str) -> String {
    if name.ends_with(".docx") {
        name.to_string()
    } else {
        format!("{name}.docx")
    }
}

/// The document id of a document-store contents URL — `…/api/documents/<id>/contents`, the
/// store's contract — or `None` for any other URL (a plain file). Only the path counts: a
/// query string or a fragment does not make or break a store URL.
fn store_doc_id(url: &str) -> Option<&str> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let head = path.trim_end_matches('/').strip_suffix("/contents")?;
    let (head, id) = head.rsplit_once('/')?;
    (!id.is_empty() && head.ends_with("/api/documents")).then_some(id)
}

/// What the document tab shows for a `?doc=` URL: the file's name — for a store contents URL
/// the document's id before `/contents`, `.docx` ensured (the tab never reads "contents").
fn doc_url_name(url: &str) -> String {
    match store_doc_id(url) {
        Some(id) => with_docx(id),
        None => url.rsplit('/').next().unwrap_or(url).to_string(),
    }
}

/// One value of the page's query string (`?a=b&c=d`), undecoded — machine values like the
/// store URL and its `token` are written plain. A value a person's link wrote through
/// `encodeURIComponent` (`doc`) is decoded by the caller: `decode_pct`.
fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
        .filter(|v| !v.is_empty())
}

/// Percent-decodes one query value: every `%xx` escape becomes its byte (`%2F` → `/`,
/// `%20` → space), anything else — a lone `%`, an invalid escape, a literal `+` (which
/// `encodeURIComponent` never writes) — is kept as written. The bytes are joined before the
/// text, so a multi-byte UTF-8 name survives (`%C3%A4` → `ä`).
fn decode_pct(value: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if let (true, Some(&h), Some(&l)) = (bytes[i] == b'%', bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex(h), hex(l))
        {
            out.push(h << 4 | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn doc_id() -> Option<String> {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .and_then(|q| query_param(&q, "doc_id").map(str::to_string))
}

fn docserver_base() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default()
}

/// One request to the document store: `method` on `url`, the raw `body` bytes when there are
/// any, the bearer `token` when the page has one. The bytes go as the document's mime type.
async fn fetch(
    url: &str,
    method: &str,
    body: Option<&[u8]>,
    token: Option<&str>,
) -> Result<web_sys::Response, JsValue> {
    let opts = web_sys::RequestInit::new();
    opts.set_method(method);
    if let Some(body) = body {
        opts.set_body(&js_sys::Uint8Array::from(body));
    }
    let req = web_sys::Request::new_with_str_and_init(url, &opts)?;
    let headers = req.headers();
    if body.is_some() {
        headers.set("Content-Type", DOCX_MIME)?;
    }
    if let Some(token) = token {
        headers.set("Authorization", &format!("Bearer {token}"))?;
    }
    web_sys::window()
        .unwrap()
        .fetch_with_request(&req)
        .await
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
    if let Some(doc) = w.document()
        && let Ok(a) = doc.create_element("a")
    {
        let _ = a.set_attribute("href", &url);
        let _ = a.set_attribute("download", name);
        if let Some(h) = a.dyn_ref::<HtmlElement>() {
            h.click();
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
    // A click on a link places the caret and never navigates; Ctrl+click opens the address.
    let cl = Closure::<dyn FnMut(web_sys::MouseEvent)>::wrap(Box::new(on_page_click));
    page.add_event_listener_with_callback("click", cl.as_ref().unchecked_ref())
        .ok();
    cl.forget();
    // Ctrl+H / Ctrl+F and the open dialog's Escape / Enter reach this window-level listener
    // from anywhere — from the page (its own handler bubbles up) as from the dialog's boxes.
    let wk = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::wrap(Box::new(on_window_keydown));
    web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("keydown", wk.as_ref().unchecked_ref())
        .ok();
    wk.forget();
    // The ribbon's live formatting state: Bold shows pressed with the caret inside bold text,
    // the Font boxes show the run's family/size — the document `selectionchange` decides.
    let doc = web_sys::window().unwrap().document().unwrap();
    let sc = Closure::<dyn FnMut(web_sys::Event)>::wrap(Box::new(|_: web_sys::Event| {
        refresh_caret_format();
    }));
    doc.add_event_listener_with_callback("selectionchange", sc.as_ref().unchecked_ref())
        .ok();
    sc.forget();
    // A resized window reflows the page: the comment cards follow their paragraphs, and the
    // ribbon's scroll controls follow the ribbon's width.
    let rz = Closure::<dyn FnMut(web_sys::Event)>::wrap(Box::new(|_: web_sys::Event| {
        relayout_comments();
        refresh_ribbon_wide();
    }));
    web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("resize", rz.as_ref().unchecked_ref())
        .ok();
    rz.forget();
}

// ── Insert: Link ───────────────────────────────────────────────────────────────────────────────

fn link_input() -> Option<web_sys::HtmlInputElement> {
    find_input_element("link-address")
}

/// The link at model offset `offset` of `target`: the range of its text in the paragraph
/// (every run that shares the relationship) and the address. `None` when the text there is
/// not linked.
fn link_at(body: &DocxBody, target: Target, offset: usize) -> Option<((usize, usize), String)> {
    let p = get_para(body, target)?;
    let mut pos = 0usize;
    let mut rid: Option<String> = None;
    for run in &p.runs {
        let len = run.text.chars().count();
        if len > 0 && pos <= offset && offset < pos + len {
            rid = run.hyperlink_rid.clone();
            break;
        }
        pos += len;
    }
    let rid = rid?;
    let (mut start, mut end, mut pos) = (None, None, 0usize);
    for run in &p.runs {
        let len = run.text.chars().count();
        if run.hyperlink_rid.as_deref() == Some(rid.as_str()) {
            if start.is_none() {
                start = Some(pos);
            }
            end = Some(pos + len);
        }
        pos += len;
    }
    let url = wo_ooxml_ops::link_url(body, &rid)
        .unwrap_or_default()
        .to_string();
    Some(((start?, end?), url))
}

/// Insert › Link: the dialog opens for the selection — the live range when there is one; else
/// the link the caret sits in, whose address the box shows to be changed or removed (an empty
/// address takes it off); else the caret itself, where OK inserts the address as the linked
/// text (Word's rule). What the dialog is about is remembered here: its box takes the focus
/// and with it the browser's selection.
fn open_link_dialog() {
    let rng = selection_before();
    let live = matches!(&rng, Some(ModelRange::Within { start, end, .. }) if end > start);
    let body = BODY.with(|b| b.borrow().clone());
    let (sel, prefill) = match rng {
        Some(_) if live => (rng, String::new()),
        _ => match model_caret() {
            Some(c) => match link_at(&body, c.target, c.offset) {
                Some(((start, end), url)) => (
                    Some(ModelRange::Within {
                        target: c.target,
                        start,
                        end,
                    }),
                    url,
                ),
                None => (Some(caret_range(c)), String::new()),
            },
            None => (None, String::new()),
        },
    };
    let text = match &sel {
        Some(ModelRange::Within { target, start, end }) => {
            text_between(*target, *start.min(end), *start.max(end))
        }
        _ => String::new(),
    };
    LINK_SEL.with(|s| *s.borrow_mut() = sel);
    if let Some(input) = link_input() {
        input.set_value(&prefill);
    }
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("link-text"))
    {
        el.set_text_content(Some(&text));
    }
    LINK_OPEN.with(|l| l.set(true));
}

/// OK in the Link dialog: the text it is about becomes a link to the address — one
/// `DocOp::SetLink`, one history step (Word's hyperlink look included), the selection comes
/// back. With the caret alone the address is inserted as the linked text (two ops, one step).
/// An empty address on a link takes the link off; with nothing linked there is nothing to
/// make, and the dialog stays open.
fn apply_link() {
    let address = link_input()
        .map(|i| i.value().trim().to_string())
        .unwrap_or_default();
    let Some(ModelRange::Within { target, start, end }) = LINK_SEL.with(|s| s.borrow().clone())
    else {
        set_status("click in the document first");
        return;
    };
    let (s, e) = (start.min(end), start.max(end));
    let para = target_para(target);
    let body = BODY.with(|b| b.borrow().clone());
    let before = Some(ModelRange::Within {
        target,
        start: s,
        end: e,
    });
    let done = |status: String| {
        LINK_OPEN.with(|l| l.set(false));
        focus_page();
        set_status(status);
    };
    if address.is_empty() {
        if s >= e || link_at(&body, target, s).is_none() {
            set_status("the link needs an address");
            return;
        }
        let op = DocOp::SetLink {
            para,
            start_char: s,
            end_char: e,
            rid: None,
            url: String::new(),
            underline: None,
            color: None,
        };
        match apply(wrap_op(target, op)) {
            Ok(inv) => {
                record(inv, before.clone());
                restore_selection(before);
                done("link removed".to_string());
            }
            Err(e) => set_status(e),
        }
        return;
    }
    let rid = next_link_id(&body);
    let look = (Some(UnderlineType::Single), Some(LINK_COLOR.to_string()));
    if s < e {
        let op = DocOp::SetLink {
            para,
            start_char: s,
            end_char: e,
            rid: Some(rid),
            url: address.clone(),
            underline: look.0,
            color: look.1,
        };
        match apply(wrap_op(target, op)) {
            Ok(inv) => {
                record(inv, before.clone());
                restore_selection(before);
                let text = text_between(target, s, e);
                done(format!("link ok (linked \"{text}\" → {address})"));
            }
            Err(e) => set_status(e),
        }
        return;
    }
    let n = address.chars().count();
    let inserted = apply(wrap_op(
        target,
        DocOp::InsertText {
            para,
            char: s,
            text: address.clone(),
        },
    ));
    let Ok(inv_insert) = inserted else {
        set_status(inserted.unwrap_err());
        return;
    };
    let op = DocOp::SetLink {
        para,
        start_char: s,
        end_char: s + n,
        rid: Some(rid),
        url: address.clone(),
        underline: look.0,
        color: look.1,
    };
    match apply(wrap_op(target, op)) {
        Ok(inv_link) => {
            record_many(vec![inv_insert, inv_link], before);
            restore_caret(Caret {
                target,
                offset: s + n,
            });
            done(format!("link ok (inserted \"{address}\" → {address})"));
        }
        Err(e) => {
            // The address is in the text already: that step stays undoable on its own.
            record(inv_insert, before);
            restore_caret(Caret {
                target,
                offset: s + n,
            });
            done(e);
        }
    }
}

/// Cancel (or Escape) in the Link dialog: nothing changes, the selection comes back.
fn cancel_link() {
    LINK_OPEN.with(|l| l.set(false));
    restore_selection(LINK_SEL.with(|s| s.borrow_mut().take()));
    focus_page();
    set_status("link cancelled");
}

/// A click on a link in the page: a plain click places the caret and nothing else — the
/// editor never navigates away (the selection is the browser's own, set on mousedown);
/// Ctrl+click (⌘ on a Mac) opens the address in a new tab, Word's way to follow a link.
fn on_page_click(ev: web_sys::MouseEvent) {
    let Some(href) = ev
        .target()
        .and_then(|t| t.dyn_into::<Element>().ok())
        .and_then(|e| e.closest("a[href]").ok().flatten())
        .and_then(|a| a.get_attribute("href"))
    else {
        return;
    };
    ev.prevent_default();
    if ev.ctrl_key() || ev.meta_key() {
        // Only an address a browser may open — no script, no data document.
        let opens = web_sys::Url::new(&href).ok().is_some_and(|u| {
            matches!(
                u.protocol().as_str(),
                "http:" | "https:" | "mailto:" | "ftp:"
            )
        });
        if opens && let Some(w) = web_sys::window() {
            w.open_with_url_and_target_and_features(&href, "_blank", "noopener")
                .ok();
        }
    }
}

/// The Insert › Link dialog: Word's small floating window — the Address, the text the link
/// will be about, OK and Cancel. Plain DOM like the Find dialog, always mounted so it can be
/// filled and focused the moment it opens; its box takes the focus, its buttons keep the
/// document's selection.
fn link_dialog() -> AnyView {
    // The box takes the keyboard the moment the dialog shows (the reactive class lands
    // after the click — an effect runs after the render effects), with its content selected
    // so typing replaces the address being edited.
    Effect::new(move |_| {
        if link_open()
            && let Some(input) = link_input()
        {
            input.focus().ok();
            input.select();
        }
    });
    view! {
        <div
            class="link-window"
            role="dialog"
            aria-modal="true"
            aria-label="Insert Hyperlink"
            class:closed=move || !link_open()
            on:mousedown=find_dialog_mousedown
        >
            <div class="find-title">"Insert Hyperlink"</div>
            <div class="find-row">
                <span class="find-lbl">"Address:"</span>
                <input
                    id="link-address"
                    class="find-box"
                    type="text"
                    aria-label="Address"
                    autocomplete="off"
                    placeholder="https://"
                />
            </div>
            <div class="find-row">
                <span class="find-lbl">"Text to display:"</span>
                <span id="link-text"></span>
            </div>
            <div class="find-actions">
                <button
                    id="link-ok"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| apply_link()
                >
                    "OK"
                </button>
                <button
                    id="link-cancel"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| cancel_link()
                >
                    "Cancel"
                </button>
            </div>
        </div>
    }
    .into_any()
}

// ── the application window chrome ───────────────────────────────────────────────────────────────

/// Mousedown anywhere in the chrome (ribbon, tabs, status bar) must not take the document's
/// selection away — the standard editor trick, kept on every chrome element. Exceptions: the
/// zoom slider and the Font boxes, where the browser needs the mouse (and the boxes remember
/// the selection they are about to take the focus from); a click outside the colour palette
/// closes it.
fn chrome_mousedown(ev: web_sys::MouseEvent) {
    let target = ev.target();
    let is_input = target
        .clone()
        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        .is_some();
    let is_select = target
        .clone()
        .and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok())
        .is_some();
    if is_select {
        remember_selection();
    } else if !is_input {
        ev.prevent_default();
    }
    let element = target.and_then(|t| t.dyn_into::<Element>().ok());
    let in_palette = element
        .as_ref()
        .and_then(|e| e.closest(".palette").ok())
        .is_some();
    if !in_palette {
        PALETTE.with(|p| p.set(false));
    }
    let in_picker = element
        .as_ref()
        .and_then(|e| e.closest(".tpick").ok())
        .is_some();
    if !in_picker {
        PICKER.with(|p| p.set(false));
    }
}

fn words() -> usize {
    WORDS.with(|w| w.get())
}

fn zoom_pct() -> u32 {
    ZOOM.with(|z| z.get())
}

fn doc_name() -> String {
    DOC_NAME.with(|d| d.get())
}

fn active_tab() -> Tab {
    TAB.with(|t| t.get())
}

fn ribbon_wide() -> bool {
    RIBBON_WIDE.with(|w| w.get())
}

/// The ribbon's scroll viewport, once it is mounted.
fn ribbon_viewport() -> Option<Element> {
    RIBBON_VIEWPORT
        .with(|r| r.get())
        .and_then(|d| d.dyn_into::<Element>().ok())
}

/// Measure the ribbon: its groups are wider than the row when the viewport's content is wider
/// than the row itself. The row is what the viewport would span without the scroll controls,
/// so the measure does not depend on whether they already show — nothing flip-flops.
fn refresh_ribbon_wide() {
    let Some(vp) = ribbon_viewport() else { return };
    let Some(row) = vp.parent_element() else {
        return;
    };
    let wide = vp.scroll_width() > row.client_width();
    RIBBON_WIDE.with(|w| w.set(wide));
}

/// Turn the ribbon one page left (`dir` < 0) or right (`dir` > 0): a page is the viewport's
/// own width, and the browser stops at the ends.
fn scroll_ribbon(dir: f64) {
    if let Some(vp) = ribbon_viewport() {
        vp.scroll_by_with_x_and_y(dir * vp.client_width() as f64, 0.0);
    }
}

fn caret_fmt() -> CaretFmt {
    CARET_FMT.with(|c| c.get())
}

fn font_color() -> &'static str {
    FONT_COLOR.with(|c| c.get())
}

fn palette_open() -> bool {
    PALETTE.with(|p| p.get())
}

fn palette_pos() -> (f64, f64) {
    PALETTE_POS.with(|p| p.get())
}

fn picker_open() -> bool {
    PICKER.with(|p| p.get())
}

fn picker_pos() -> (f64, f64) {
    PICKER_POS.with(|p| p.get())
}

fn pick() -> (u32, u32) {
    PICK.with(|p| p.get())
}

fn find_open() -> bool {
    FIND_OPEN.with(|f| f.get())
}

fn find_count() -> String {
    FIND_COUNT.with(|c| c.get())
}

fn comments_shown() -> bool {
    COMMENTS_SHOWN.with(|c| c.get())
}

fn spell_check() -> bool {
    SPELL_CHECK.with(|c| c.get())
}

fn comment_editor_open() -> bool {
    COMMENT_EDITOR.with(|c| c.get())
}

fn link_open() -> bool {
    LINK_OPEN.with(|l| l.get())
}

fn comment_pos() -> f64 {
    COMMENT_POS.with(|c| c.get())
}

/// The formatting at the caret, as a `CaretFmt` for the ribbon's live state: the run at the
/// caret (a collapsed caret) or at the selection's start decides what the boxes show.
fn caret_fmt_now() -> Option<CaretFmt> {
    let c = model_caret()?;
    let at = selection_range(&c).map(|(s, _)| s).unwrap_or(c.offset);
    Some(BODY.with(|b| {
        let body = b.borrow();
        let (bullet, number) = match list_kind_at(&body, c.target) {
            Some(kind) => (kind == ListKind::Bullet, kind == ListKind::Number),
            None => (false, false),
        };
        CaretFmt {
            bold: run_attr_at(&body, c.target, at, |r| r.bold),
            italic: run_attr_at(&body, c.target, at, |r| r.italic),
            underline: run_attr_at(&body, c.target, at, |r| r.underline.is_some()),
            strike: run_attr_at(&body, c.target, at, |r| r.strikethrough),
            font: run_attr_map(&body, c.target, at, |r| r.font.clone()).flatten(),
            size_pt: run_attr_map(&body, c.target, at, |r| r.font_size)
                .flatten()
                .map(|half| half as f32 / 2.0),
            color: run_attr_map(&body, c.target, at, |r| r.color.clone()).flatten(),
            align: get_para(&body, c.target)
                .and_then(|p| p.properties.alignment)
                .unwrap_or(TextAlignment::Left),
            bullet,
            number,
            style_id: get_para(&body, c.target).and_then(|p| p.style_id.clone()),
        }
    }))
}

/// The style the gallery shows as current: the caret paragraph's style, where body text —
/// no `w:pStyle`, or one that names the default style "Normal" — reads as the Normal tile.
fn gallery_current() -> Option<&'static str> {
    match caret_fmt().style_id.as_deref() {
        None | Some("Normal") => None,
        Some(other) => GALLERY
            .iter()
            .find(|(_, id)| *id == Some(other))
            .and_then(|(_, id)| *id),
    }
}

/// The list kind of the paragraph at `target` through the document's numbering definitions
/// (a bullet level → Bullet, any counter format → Number); `None` for a plain paragraph, or a
/// list paragraph whose definition the document does not carry (shown without a marker, so no
/// button claims it).
fn list_kind_at(body: &DocxBody, target: Target) -> Option<ListKind> {
    let p = get_para(body, target)?;
    let num_id = p.properties.num_id.filter(|n| *n != 0)?;
    let ilvl = u32::from(p.properties.ilvl.unwrap_or(0));
    let level = body.numbering.as_ref()?.level_for(num_id, ilvl)?;
    match level.num_fmt.as_deref() {
        Some("bullet") => Some(ListKind::Bullet),
        Some("none") | None => None,
        Some(_) => Some(ListKind::Number),
    }
}

/// Re-read the caret's formatting into the ribbon's signals. Runs on every selection change
/// (a real `selectionchange` listener) and after every applied op.
fn refresh_caret_format() {
    let fmt = caret_fmt_now().unwrap_or_default();
    CARET_FMT.with(|c| c.set(fmt));
}

/// Remember the live selection for a Font box: the box takes the focus and the caret with it,
/// but its `change` must still act on what the user had selected.
fn remember_selection() {
    let sel = selection_before();
    BOX_SEL.with(|b| *b.borrow_mut() = sel);
}

/// Give the focus back to the document after a Font box acted on its remembered selection.
fn focus_page() {
    DOM.with(|dom| {
        if let Some(p) = dom.borrow().page.clone()
            && let Some(h) = p.dyn_ref::<HtmlElement>()
        {
            h.focus().ok();
        }
    });
}

/// Apply run attributes over the selection — the shared path of the family box, the size box
/// and the colour button. The live selection wins; what a box remembered when it took the
/// focus is the fallback. After the op the selection comes back and the document the focus.
fn format_selection(attrs: RunAttrs, label: &'static str) {
    let mut rng = selection_before();
    let live = matches!(&rng, Some(dom::ModelRange::Within { start, end, .. }) if end > start);
    if !live {
        rng = BOX_SEL.with(|b| b.borrow().clone());
    }
    let Some(dom::ModelRange::Within { target, start, end }) = rng else {
        set_status("select the text to format first");
        return;
    };
    let (s, e) = (start.min(end), start.max(end));
    if s >= e {
        set_status("select the text to format first");
        return;
    }
    let before = Some(dom::ModelRange::Within {
        target,
        start: s,
        end: e,
    });
    match apply(wrap_op(
        target,
        DocOp::FormatRun {
            para: target_para(target),
            start_char: s,
            end_char: e,
            attrs,
        },
    )) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
            focus_page();
            set_status(label);
        }
        Err(err) => set_status(err),
    }
}

fn set_tab(t: Tab) {
    TAB.with(|a| a.set(t));
    // A popup belongs to the tab it opened on; its button is gone with the tab.
    PALETTE.with(|p| p.set(false));
    PICKER.with(|p| p.set(false));
    COMMENT_EDITOR.with(|c| c.set(false));
}

/// Zoom by a step; 50–250 % like Word's status-bar control.
fn zoom_step(delta: i32) {
    ZOOM.with(|z| z.set((z.get() as i32 + delta).clamp(50, 250) as u32));
}

/// The slider's `input` event: read the percent the user picked.
fn zoom_input(ev: web_sys::Event) {
    let input: web_sys::HtmlInputElement = event_target(&ev);
    if let Ok(v) = input.value().parse::<u32>() {
        ZOOM.with(|z| z.set(v.clamp(50, 250)));
    }
}

/// The family box's `change`: apply the picked family to what was selected.
fn family_change(ev: web_sys::Event) {
    let sel: web_sys::HtmlSelectElement = event_target(&ev);
    let family = sel.value();
    if family.is_empty() {
        return;
    }
    format_selection(
        RunAttrs {
            font: Some(family),
            ..Default::default()
        },
        "font family",
    );
}

/// The size box's `change`: points on the box, half-points in the model.
fn size_change(ev: web_sys::Event) {
    let sel: web_sys::HtmlSelectElement = event_target(&ev);
    let Ok(pt) = sel.value().parse::<f32>() else {
        return;
    };
    format_selection(
        RunAttrs {
            font_size: Some((pt * 2.0).round() as u32),
            ..Default::default()
        },
        "font size",
    );
}

/// The colour button: apply the current palette colour to what was selected.
fn apply_font_color() {
    let hex = font_color();
    format_selection(
        RunAttrs {
            color: Some(hex.to_string()),
            ..Default::default()
        },
        "font colour",
    );
}

/// A palette swatch picked: it becomes the current colour (the button's bar shows it), and it
/// is applied to what was selected right away.
fn pick_color(hex: &'static str) {
    FONT_COLOR.with(|c| c.set(hex));
    PALETTE.with(|p| p.set(false));
    apply_font_color();
}

/// The palette arrow's mousedown: keep the document selection AND the palette open-state to
/// the click (chrome_mousedown would close it before the click toggles it).
fn palette_arrow_mousedown(ev: web_sys::MouseEvent) {
    ev.prevent_default();
    ev.stop_propagation();
    remember_selection();
}

/// Open/close the palette under the arrow button that was clicked.
fn toggle_palette(btn: NodeRef<leptos::html::Button>) {
    let (left, top) = btn
        .get()
        .map(|b| {
            let r = b.get_bounding_client_rect();
            (r.left(), r.bottom())
        })
        .unwrap_or((220.0, 130.0));
    PALETTE_POS.with(|p| p.set((left, top)));
    PALETTE.with(|p| p.set(!p.get()));
}

/// Paragraph alignment through `SetParagraphProps` — a real paragraph property that the
/// reconcile re-renders (`text-align`).
fn set_alignment(a: TextAlignment) {
    let Some(c) = model_caret() else { return };
    let mut props = BODY
        .with(|b| get_para(&b.borrow(), c.target).map(|p| p.properties.clone()))
        .unwrap_or_default();
    props.alignment = Some(a);
    let before = selection_before();
    match apply(wrap_op(
        c.target,
        DocOp::SetParagraphProps {
            para: target_para(c.target),
            props,
        },
    )) {
        Ok(inv) => {
            record(inv, before);
            set_status("align");
        }
        Err(e) => set_status(e),
    }
}

/// Bullets / Numbering, Word's toggle: on a list item of that kind the list comes off; on
/// anything else the paragraph becomes an item of that kind — at its list level when it already
/// is an item (the kind changes, the depth stays), at level 0 otherwise. The definition comes
/// from the engine (`SetList` finds the document's or creates one); Undo restores the exact
/// previous `(numId, ilvl)`.
fn set_list(kind: ListKind) {
    let Some(c) = model_caret() else { return };
    let props = BODY.with(|b| get_para(&b.borrow(), c.target).map(|p| p.properties.clone()));
    let Some(props) = props else { return };
    let current = BODY.with(|b| list_kind_at(&b.borrow(), c.target));
    let same = current == Some(kind);
    let level = props.ilvl.unwrap_or(0).min(MAX_LIST_LEVEL);
    let op = if same {
        // The paragraph is already that kind of list: the button takes the list off.
        DocOp::SetListLevel {
            para: target_para(c.target),
            level: 0,
            num_id: 0,
        }
    } else {
        DocOp::SetList {
            para: target_para(c.target),
            list: kind,
            level,
        }
    };
    let before = selection_before();
    match apply(wrap_op(c.target, op)) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
            set_status(if same { "list off" } else { "list" });
        }
        Err(e) => set_status(e),
    }
}

/// List off: the paragraph is plain again — `numId 0`, OOXML's "no numbering" — so no marker
/// and no list indent; the text keeps its place as a normal paragraph. Undo brings the list back.
fn list_off() {
    let Some(c) = model_caret() else { return };
    let is_list = BODY.with(|b| {
        get_para(&b.borrow(), c.target).is_some_and(|p| p.properties.num_id.is_some_and(|n| n != 0))
    });
    if !is_list {
        set_status("not a list paragraph");
        return;
    }
    let before = selection_before();
    match apply(wrap_op(
        c.target,
        DocOp::SetListLevel {
            para: target_para(c.target),
            level: 0,
            num_id: 0,
        },
    )) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
            set_status("list off");
        }
        Err(e) => set_status(e),
    }
}

/// The Styles gallery: the paragraph at the caret takes the picked style through
/// `SetParagraphStyle` — one op, so Undo gives the previous style back. `None` is Normal, the
/// document's default style. The paragraph keeps its own alignment, indents and list; what
/// changes is the style it names, and with it the look the document's styles give it.
fn set_style(style_id: Option<&str>) {
    let Some(c) = model_caret() else { return };
    let before = selection_before();
    let name = GALLERY
        .iter()
        .find(|(_, id)| *id == style_id)
        .map(|(name, _)| *name)
        .unwrap_or("style");
    match apply(wrap_op(
        c.target,
        DocOp::SetParagraphStyle {
            para: target_para(c.target),
            style_id: style_id.map(str::to_string),
        },
    )) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
            set_status(name);
        }
        Err(e) => set_status(e),
    }
}

/// Word's Increase / Decrease indent: on a list item one level deeper or shallower (the
/// marker's look and the indent follow the level; level 0 is as shallow as a list goes), on a
/// plain paragraph half an inch of left indent more or less (never below zero).
fn indent(delta: i32) {
    let Some(c) = model_caret() else { return };
    let props = BODY.with(|b| get_para(&b.borrow(), c.target).map(|p| p.properties.clone()));
    let Some(mut props) = props else { return };
    let para = target_para(c.target);
    let op = if let Some(num_id) = props.num_id.filter(|n| *n != 0) {
        let level = props.ilvl.unwrap_or(0);
        let next = if delta > 0 {
            level.saturating_add(1).min(MAX_LIST_LEVEL)
        } else {
            level.saturating_sub(1)
        };
        if next == level {
            set_status(if delta > 0 {
                "deepest list level"
            } else {
                "first list level"
            });
            return;
        }
        props.ilvl = Some(next);
        DocOp::SetListLevel {
            para,
            level: next,
            num_id,
        }
    } else {
        let left = (props.indent_left.unwrap_or(0) + delta * INDENT_STEP_TWIPS).max(0);
        if left == props.indent_left.unwrap_or(0) {
            set_status("no indent");
            return;
        }
        props.indent_left = (left > 0).then_some(left);
        DocOp::SetParagraphProps { para, props }
    };
    let before = selection_before();
    match apply(wrap_op(c.target, op)) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
            set_status("indent");
        }
        Err(e) => set_status(e),
    }
}

/// Insert › Table: a `rows` × `cols` table at the caret through `InsertTable` — one op, so
/// Undo takes the whole table away. Word puts the table where the caret is: after the
/// paragraph, which splits at the caret when the caret is inside its text; inside a cell, after
/// that cell's table (a table cannot nest in the model). The caret lands in the new table's
/// first cell. A table that would close the document gets an empty paragraph after it — Word
/// always keeps one, the way out of the table.
fn insert_table(rows: u32, cols: u32) {
    let Some(c) = model_caret() else {
        return;
    };
    let (mut after, before) = match c.target {
        Target::Body(block) => {
            if c.offset > 0 && c.offset < para_len(c.target) {
                match apply(wrap_op(
                    c.target,
                    DocOp::SplitParagraph {
                        para: block,
                        char: c.offset,
                    },
                )) {
                    Ok(inv) => record(inv, Some(caret_range(c))),
                    Err(e) => {
                        set_status(e);
                        return;
                    }
                }
            }
            (
                block,
                Some(caret_range(Caret {
                    target: Target::Body(block),
                    offset: c.offset,
                })),
            )
        }
        Target::Cell { table, .. } => (table, Some(caret_range(c))),
    };
    // Word's rule: a table is never the document's last block.
    let closes_document = BODY.with(|b| b.borrow().blocks.len() == after + 1);
    match apply(DocOp::InsertTable {
        after_para: after,
        rows,
        cols,
    }) {
        Ok(inv) => {
            record(inv, before);
            after += 1;
            if closes_document {
                match apply(DocOp::InsertParagraph {
                    after,
                    para: DocxParagraph::default(),
                }) {
                    Ok(inv) => record(inv, None),
                    Err(e) => set_status(e),
                }
            }
            restore_caret(Caret {
                target: Target::Cell {
                    table: after,
                    row: 0,
                    cell: 0,
                    para: 0,
                },
                offset: 0,
            });
            focus_page();
            set_status(format!("table {rows} x {cols}"));
        }
        Err(e) => set_status(e),
    }
}

/// Copy the selected text to the clipboard; `cut` also deletes it from the document (one op,
/// undoable like any edit). The copied text is the model's text — what the selection spans.
fn copy_selection(cut: bool) {
    let before = selection_before();
    let text = match &before {
        Some(dom::ModelRange::Within { target, start, end }) if end > start => {
            let chars: Vec<char> = paragraph_text(*target).chars().collect();
            let (s, e) = ((*start).min(chars.len()), (*end).min(chars.len()));
            chars[s..e].iter().collect::<String>()
        }
        _ => String::new(),
    };
    if text.is_empty() {
        return;
    }
    if cut
        && let Some(dom::ModelRange::Within { target, start, end }) = &before
        && let Ok(inv) = apply(wrap_op(
            *target,
            DocOp::DeleteText {
                para: target_para(*target),
                start_char: *start,
                end_char: *end,
            },
        ))
    {
        record(inv, before.clone());
        restore_caret(Caret {
            target: *target,
            offset: *start,
        });
    }
    let Some(cb) = web_sys::window().map(|w| w.navigator().clipboard()) else {
        set_status("clipboard unavailable");
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let _ = wasm_bindgen_futures::JsFuture::from(cb.write_text(&text)).await;
    });
}

/// Paste from the clipboard through the same op path as the browser's paste event: the
/// HTML the async clipboard hands over when there is any (read first: a second `read` after
/// `read_text` asks the user again in Chrome), else the text.
fn paste_clipboard() {
    let Some(cb) = web_sys::window().map(|w| w.navigator().clipboard()) else {
        set_status("clipboard unavailable");
        return;
    };
    // The caret is read before the first `await`: the promise resolves after the click.
    let caret = model_caret();
    wasm_bindgen_futures::spawn_local(async move {
        let html = match wasm_bindgen_futures::JsFuture::from(cb.read()).await {
            Ok(items) => read_html_item(items).await,
            Err(_) => None,
        };
        let text = match wasm_bindgen_futures::JsFuture::from(cb.read_text()).await {
            Ok(v) => v.as_string().unwrap_or_default(),
            Err(e) => {
                set_status(e.as_string().unwrap_or_else(|| "paste: failed".into()));
                return;
            }
        };
        if let Some(c) = caret {
            paste_rich(c, html.as_deref(), &text.replace('\r', ""));
        }
    });
}

/// The `text/html` of the first item the async clipboard read, when it carries any.
async fn read_html_item(items: JsValue) -> Option<String> {
    let item = items
        .dyn_into::<Array>()
        .ok()?
        .get(0)
        .dyn_into::<ClipboardItem>()
        .ok()?;
    let has_html = item
        .types()
        .iter()
        .any(|t| t.as_string().as_deref() == Some("text/html"));
    if !has_html {
        return None;
    }
    let blob = wasm_bindgen_futures::JsFuture::from(item.get_type("text/html"))
        .await
        .ok()?
        .dyn_into::<Blob>()
        .ok()?;
    let text = wasm_bindgen_futures::JsFuture::from(blob.text())
        .await
        .ok()?;
    text.as_string()
}

/// The hidden `<input type=file>`'s change: open the picked .docx the same way a `?doc=` boot
/// does, and show its name in the document tab. The picked file is not in the document store,
/// so Save downloads it again.
fn open_file_chosen(ev: web_sys::Event) {
    let input: web_sys::HtmlInputElement = event_target(&ev);
    let Some(file) = input.files().and_then(|f| f.get(0)) else {
        return;
    };
    let name = file.name();
    wasm_bindgen_futures::spawn_local(async move {
        let buf = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await;
        match buf {
            Ok(buf) => {
                let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                if open_docx(&bytes).is_ok() {
                    DOC_NAME.with(|d| d.set(name));
                    DOC_STORE_URL.with(|s| *s.borrow_mut() = None);
                }
            }
            Err(e) => set_status(e.as_string().unwrap_or_else(|| "open: failed".into())),
        }
    });
}

// ── Layout › Margins, Orientation, Size ────────────────────────────────────────────────────────

/// One choice of the Layout tab: the page setup the choice makes of the current one is
/// written as ONE op, so Undo and Redo turn the page back and forth like any other edit.
/// The chrome never took the focus, so the caret stays; the page follows in place — its
/// width, height and margins come from the section the op wrote.
fn set_page_layout(setup: PageSetup) {
    let next = setup.apply(page_setup());
    match apply(DocOp::SetPageLayout { geometry: next }) {
        Ok(inv) => {
            record(inv, None);
            set_status(match setup {
                PageSetup::Margins(MarginPreset::Normal) => "margins: normal",
                PageSetup::Margins(MarginPreset::Wide) => "margins: wide",
                PageSetup::Orientation(Orientation::Portrait) => "orientation: portrait",
                PageSetup::Orientation(Orientation::Landscape) => "orientation: landscape",
                PageSetup::Size(PaperSize::A4) => "size: A4",
                PageSetup::Size(PaperSize::Letter) => "size: Letter",
            });
        }
        Err(e) => set_status(e),
    }
}

// ── Insert › Picture ────────────────────────────────────────────────────────────────────────────

/// EMU per CSS pixel (96 dpi): the size a picture's own header carries, in the units the
/// engine stores extents in.
const EMU_PER_PX: u32 = 9525;

/// The pixel size a picture's own header carries — what the page shows it at (9525 EMU to
/// the pixel): a PNG's IHDR, a JPEG's SOF marker, a GIF's logical screen, a BMP's DIB header.
/// `None` for bytes that are no picture of these kinds.
fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |b: &[u8]| u32::from(b[0]) << 8 | u32::from(b[1]);
    let be32 = |b: &[u8]| {
        u32::from(b[0]) << 24 | u32::from(b[1]) << 16 | u32::from(b[2]) << 8 | u32::from(b[3])
    };
    let le16 = |b: &[u8]| u32::from(b[1]) << 8 | u32::from(b[0]);
    match bytes {
        // PNG: the signature, then the IHDR chunk — its data is width and height, big-endian.
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..]
            if bytes.get(12..16) == Some(b"IHDR") && bytes.len() >= 24 =>
        {
            Some((be32(&bytes[16..20]), be32(&bytes[20..24])))
        }
        // JPEG: the markers after SOI; a SOF marker's segment carries height then width.
        [0xff, 0xd8, ..] => jpeg_size(bytes, be16),
        // GIF: the logical screen descriptor, little-endian.
        [b'G', b'I', b'F', ..] if bytes.len() >= 10 => {
            Some((le16(&bytes[6..8]), le16(&bytes[8..10])))
        }
        // BMP: the DIB header's width and height (the height may be negative: top-down).
        [b'B', b'M', ..] if bytes.len() >= 26 => Some((
            i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs(),
            i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs(),
        )),
        _ => None,
    }
}

/// A JPEG's pixel size from its SOF marker (`C0`–`CF` except `C4`, `C8`, `CC`, which are not
/// SOF): after the marker and its 2-byte length come precision, height, width.
fn jpeg_size(bytes: &[u8], be16: impl Fn(&[u8]) -> u32) -> Option<(u32, u32)> {
    let sof = |m: u8| (0xc0..=0xcf).contains(&m) && !matches!(m, 0xc4 | 0xc8 | 0xcc);
    let mut i = 2;
    while i + 1 < bytes.len() {
        if bytes[i] != 0xff {
            return None;
        }
        // Fill bytes and standalone markers (RSTn, SOI, EOI, TEM) carry no length.
        let m = bytes[i + 1];
        if m == 0xff {
            i += 1;
            continue;
        }
        if m == 0x00 || m == 0x01 || m == 0xd8 || (0xd0..=0xd7).contains(&m) {
            i += 2;
            continue;
        }
        let seg = bytes.get(i + 2..i + 4)?;
        let len = be16(seg) as usize;
        if sof(m) {
            // precision, then HEIGHT, then WIDTH — the picture is reported (width, height).
            let seg = bytes.get(i + 5..i + 9)?;
            return Some((be16(&seg[2..4]), be16(&seg[0..2])));
        }
        i += 2 + len;
    }
    None
}

/// The Picture button: open the file chooser (the hidden `<input type=file>`), remembering
/// where the caret is so the picture lands there even if the dialog takes the focus.
fn picture_pick(input: NodeRef<leptos::html::Input>) {
    PICTURE_CARET.with(|p| p.set(model_caret()));
    if let Some(input) = input.get() {
        input.click();
    }
}

/// The Picture input's `change`: read the chosen file's bytes and insert it at the caret.
fn picture_chosen(ev: web_sys::Event) {
    let input: web_sys::HtmlInputElement = event_target(&ev);
    let Some(file) = input.files().and_then(|f| f.get(0)) else {
        return;
    };
    // The same picture may be chosen again later: an input keeps its value otherwise and
    // would fire no change.
    input.set_value("");
    let name = file.name();
    wasm_bindgen_futures::spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
            Ok(buf) => insert_picture(js_sys::Uint8Array::new(&buf).to_vec(), &name),
            Err(e) => set_status(e.as_string().unwrap_or_else(|| "picture: failed".into())),
        }
    });
}

/// Insert › Picture: the chosen picture lands where the caret is, through `InsertImage`, at
/// the size its own header carries — one op, so Undo takes the whole picture away. The engine
/// inserts a picture as a block after a paragraph, so a caret inside a line splits the line
/// first (its own step, like Enter) and the picture sits between the halves; at the start of
/// a line it goes before the line (after the block before — before the document's first block
/// there is no place, so there it goes after); inside a table cell, after that table (a
/// picture cannot nest in the model). A paragraph follows the picture — the one already
/// there, or an empty one appended (Word always leaves a paragraph to type in) — and the
/// caret lands in it, right after the picture.
fn insert_picture(bytes: Vec<u8>, name: &str) {
    let Some(c) = model_caret().or_else(|| PICTURE_CARET.with(|p| p.get())) else {
        set_status("caret not in the document");
        return;
    };
    let Some((w_px, h_px)) = image_size(&bytes) else {
        set_status(format!("{name}: not a picture the editor reads"));
        return;
    };
    let (Some(width_emu), Some(height_emu)) =
        (w_px.checked_mul(EMU_PER_PX), h_px.checked_mul(EMU_PER_PX))
    else {
        set_status(format!("{name}: too large"));
        return;
    };
    if width_emu == 0 || height_emu == 0 {
        set_status(format!("{name}: a picture of no size"));
        return;
    }
    let (after, before) = match c.target {
        Target::Body(block) if c.offset > 0 && c.offset < para_len(c.target) => {
            // Inside the line: it splits, the picture between the halves.
            match apply(wrap_op(
                c.target,
                DocOp::SplitParagraph {
                    para: block,
                    char: c.offset,
                },
            )) {
                Ok(inv) => record(inv, Some(caret_range(c))),
                Err(e) => {
                    set_status(e);
                    return;
                }
            }
            (
                block,
                Some(caret_range(Caret {
                    target: Target::Body(block),
                    offset: c.offset,
                })),
            )
        }
        Target::Body(block) if c.offset == 0 && block > 0 => {
            // At the start of a line: before it.
            (block - 1, Some(caret_range(c)))
        }
        Target::Body(block) => (block, Some(caret_range(c))),
        Target::Cell { table, .. } => (table, Some(caret_range(c))),
    };
    let picture = after + 1;
    let op = DocOp::InsertImage {
        after_para: after,
        bytes,
        width_emu,
        height_emu,
        wrap: WrapMode::Inline,
    };
    match apply(op) {
        Ok(inv) => {
            record(inv, before);
            let caret_block = picture + 1;
            // A paragraph after the picture to type in: the next block when it is one, else
            // an empty one appended (the picture closed the document, or a table follows).
            let needs_para = BODY.with(|b| {
                !matches!(
                    b.borrow().blocks.get(caret_block),
                    Some(DocxBlock::Paragraph(_))
                )
            });
            if needs_para {
                match apply(DocOp::InsertParagraph {
                    after: picture,
                    para: DocxParagraph::default(),
                }) {
                    Ok(inv) => record(inv, None),
                    Err(e) => set_status(e),
                }
            }
            restore_caret(Caret {
                target: Target::Body(caret_block),
                offset: 0,
            });
            focus_page();
            set_status(format!("{name}: {w_px} × {h_px} px"));
        }
        Err(e) => set_status(e),
    }
}

/// Insert › Page break, and Ctrl+Enter: Word's page break at the caret, through
/// `InsertPageBreak` — one op, so Undo takes it back and the text that moved to the new page
/// returns. The text after the caret — the rest of the paragraph, else the next block —
/// starts on a new page; at the start of a paragraph an empty paragraph holding the break
/// stays behind on the current page. The caret lands at the start of that text. A break at
/// the very end of the document gets an empty paragraph after it (Word always leaves one to
/// type in), where the caret lands — its own step in the history, like a picture's.
fn insert_page_break() {
    let Some(c) = model_caret() else {
        return;
    };
    if matches!(c.target, Target::Cell { .. }) {
        // A page is a body thing: no page break inside a table cell (Word's rule too).
        set_status("a page break cannot go inside a table cell");
        focus_page();
        return;
    }
    let before = selection_before();
    let para = target_para(c.target);
    let at_end = c.offset == para_len(c.target);
    let last = BODY.with(|b| b.borrow().blocks.len() == para + 1);
    match apply(DocOp::InsertPageBreak {
        para,
        char: c.offset,
    }) {
        Ok(inv) => {
            record(inv, before);
            // Where the text after the break starts: the paragraph after the break when that
            // is a paragraph, else the first paragraph block after it (past a table or a
            // picture).
            let next = BODY.with(|b| {
                let blocks = &b.borrow().blocks;
                (para + 1..blocks.len()).find(|i| matches!(blocks[*i], DocxBlock::Paragraph(_)))
            });
            let caret_block = next.unwrap_or(para + 1);
            if at_end && last {
                // The break ends the document: a paragraph to type in, on the new page.
                let following = BODY.with(|b| {
                    get_para(&b.borrow(), Target::Body(para)).map(|p| DocxParagraph {
                        style_id: p.style_id.clone(),
                        properties: p.properties.clone(),
                        ..Default::default()
                    })
                });
                if let Some(new_para) = following {
                    match apply(DocOp::InsertParagraph {
                        after: para,
                        para: new_para,
                    }) {
                        Ok(inv) => record(
                            inv,
                            Some(caret_range(Caret {
                                target: Target::Body(para),
                                offset: c.offset,
                            })),
                        ),
                        Err(e) => set_status(e),
                    }
                }
            }
            restore_caret(Caret {
                target: Target::Body(caret_block),
                offset: 0,
            });
            focus_page();
            set_status("page break");
        }
        Err(e) => set_status(e),
    }
}

// ── Find and Replace (Ctrl+H) ───────────────────────────────────────────────────────────────────
// No engine change: the search walks the model exactly as `wo_model()` shows it — body blocks
// in order, a table's cells' paragraphs through their `InCell` targets — and every replacement
// is the existing selection path (`DeleteText` over the selected range, then `InsertText` for
// the new text), recorded as ONE history entry so one Ctrl+Z takes Replace all back.

/// One find hit: the paragraph it is in (a body block or a cell paragraph, as the ops address
/// them) and its char range.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FindHit {
    target: Target,
    start: usize,
    end: usize,
}

/// Every paragraph a search walks, in document order: the body's blocks, and — for a table —
/// each cell's paragraphs. `wo_model()` lists the same order.
fn doc_paragraphs() -> Vec<Target> {
    BODY.with(|b| {
        let body = b.borrow();
        let mut targets = Vec::new();
        for (i, blk) in body.blocks.iter().enumerate() {
            match blk {
                DocxBlock::Paragraph(_) => targets.push(Target::Body(i)),
                DocxBlock::Table(t) => {
                    for (row, r) in t.rows.iter().enumerate() {
                        for (cell, c) in r.cells.iter().enumerate() {
                            for para in 0..c.paragraphs.len() {
                                targets.push(Target::Cell {
                                    table: i,
                                    row,
                                    cell,
                                    para,
                                });
                            }
                        }
                    }
                }
                DocxBlock::Image(_) => {}
            }
        }
        targets
    })
}

/// Case-insensitive char equality — ASCII case folds, other letters compare as themselves.
fn chars_eq_ci(a: char, b: char) -> bool {
    a == b || a.eq_ignore_ascii_case(&b)
}

/// Every non-overlapping occurrence of `needle`, in document order, the way Word's search
/// reports them (a hit consumes its chars — "aa" finds two in "aaa").
fn find_hits(needle: &str) -> Vec<FindHit> {
    let mut hits = Vec::new();
    if needle.is_empty() {
        return hits;
    }
    let nd: Vec<char> = needle.chars().collect();
    for target in doc_paragraphs() {
        let text: Vec<char> = paragraph_text(target).chars().collect();
        let mut i = 0usize;
        while i + nd.len() <= text.len() {
            if (0..nd.len()).all(|k| chars_eq_ci(text[i + k], nd[k])) {
                hits.push(FindHit {
                    target,
                    start: i,
                    end: i + nd.len(),
                });
                i += nd.len();
            } else {
                i += 1;
            }
        }
    }
    hits
}

/// The text between two model offsets of a paragraph.
fn text_between(target: Target, start: usize, end: usize) -> String {
    BODY.with(|b| match get_para(&b.borrow(), target) {
        Some(p) => p
            .runs
            .iter()
            .flat_map(|r| r.text.chars())
            .skip(start)
            .take(end.saturating_sub(start))
            .collect(),
        None => String::new(),
    })
}

/// Is the range `start..end` of `target` a hit of `needle`? Replace must not splice a
/// selection the search did not pick.
fn is_hit_text(target: Target, start: usize, end: usize, needle: &str) -> bool {
    let text = text_between(target, start, end);
    text.chars().count() == needle.chars().count()
        && text
            .chars()
            .zip(needle.chars())
            .all(|(a, b)| chars_eq_ci(a, b))
}

/// The hit Find next must select: the first one at or after the caret — which sits at the END
/// of the hit a previous Find next selected — wrapping around at the document's end.
fn next_hit(hits: &[FindHit]) -> Option<FindHit> {
    let first = hits.first().copied()?;
    let Some(c) = model_caret() else {
        return Some(first);
    };
    let paras = doc_paragraphs();
    let order = |t: Target| paras.iter().position(|p| *p == t).unwrap_or(usize::MAX);
    let (caret_para, caret_off) = (order(c.target), c.offset);
    hits.iter()
        .copied()
        .find(|h| {
            let hit_para = order(h.target);
            hit_para > caret_para || (hit_para == caret_para && h.start >= caret_off)
        })
        .or(Some(first))
}

/// What one of the dialog's boxes says — read straight from the DOM: the fields are the
/// user's, not app state.
fn find_input_element(id: &str) -> Option<web_sys::HtmlInputElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(id)?
        .dyn_into()
        .ok()
}

fn find_what() -> String {
    find_input_element("find-what")
        .map(|i| i.value())
        .unwrap_or_default()
}

fn replace_with() -> String {
    find_input_element("replace-with")
        .map(|i| i.value())
        .unwrap_or_default()
}

/// Ctrl+H / Ctrl+F: the dialog opens and the Find what field takes the keyboard, like every
/// dialog's first field.
fn open_find_dialog() {
    FIND_OPEN.with(|f| f.set(true));
    if let Some(input) = find_input_element("find-what") {
        input.focus().ok();
    }
}

/// Escape: the dialog closes and the keyboard goes back to the document.
fn close_find_dialog() {
    FIND_OPEN.with(|f| f.set(false));
    focus_page();
}

/// Find next: the next occurrence of the search text becomes the selection, and the count
/// line says how many the document holds.
fn find_next() {
    let needle = find_what();
    if needle.is_empty() {
        FIND_COUNT.with(|c| c.set("Type what to find.".to_string()));
        return;
    }
    let hits = find_hits(&needle);
    let n = hits.len();
    let Some(hit) = next_hit(&hits) else {
        FIND_SEL.with(|s| *s.borrow_mut() = None);
        FIND_COUNT.with(|c| c.set(format!("0 matches for \"{needle}\"")));
        set_status("no matches");
        return;
    };
    let page = DOM.with(|dom| dom.borrow().page.clone());
    if let Some(page) = page {
        sel_dom(&page, hit.target, hit.start, hit.end);
    }
    FIND_SEL.with(|s| *s.borrow_mut() = Some(hit));
    FIND_COUNT.with(|c| c.set(format!("{n} {}", if n == 1 { "match" } else { "matches" })));
    set_status("find next");
}

/// The selection-path replacement both Replace commands share: `DeleteText` over the range,
/// then `InsertText` for the new text — the same two ops typing over a selection runs, with
/// their inverses collected so ONE history entry can hold the whole edit.
fn apply_replace_span(
    target: Target,
    start: usize,
    end: usize,
    repl: &str,
    inverses: &mut Vec<DocOp>,
) -> Result<(), String> {
    if end > start {
        let inverse = apply(wrap_op(
            target,
            DocOp::DeleteText {
                para: target_para(target),
                start_char: start,
                end_char: end,
            },
        ))?;
        inverses.push(inverse);
    }
    if !repl.is_empty() {
        let inverse = apply(wrap_op(
            target,
            DocOp::InsertText {
                para: target_para(target),
                char: start,
                text: repl.to_string(),
            },
        ))?;
        inverses.push(inverse);
    }
    Ok(())
}

/// Replace: the found occurrence becomes the replacement text — delete + insert in one undo
/// step — and the next occurrence is selected, as Word's Replace does. The occurrence it
/// acts on is the live selection when that still reads as the search text, else the hit the
/// last Find next selected (typing in the boxes takes the browser's selection), else Replace
/// first finds one.
fn replace_once() {
    let needle = find_what();
    let repl = replace_with();
    if needle.is_empty() {
        FIND_COUNT.with(|c| c.set("Type what to find.".to_string()));
        return;
    }
    let before = selection_before();
    let found = match before.clone() {
        Some(ModelRange::Within { target, start, end })
            if end > start && is_hit_text(target, start, end, &needle) =>
        {
            Some(FindHit { target, start, end })
        }
        _ => FIND_SEL.with(|s| *s.borrow()),
    };
    let Some(hit) = found.filter(|h| is_hit_text(h.target, h.start, h.end, &needle)) else {
        find_next();
        return;
    };
    let mut inverses = Vec::new();
    match apply_replace_span(hit.target, hit.start, hit.end, &repl, &mut inverses) {
        Ok(()) => {
            record_many(inverses, before);
            restore_caret(Caret {
                target: hit.target,
                offset: hit.start + repl.chars().count(),
            });
            find_next();
            set_status("replaced");
        }
        Err(e) => set_status(e),
    }
}

/// Replace all: every occurrence — in body paragraphs as in table cells — becomes the
/// replacement text in ONE undo step, and the count line reports how many were replaced.
fn replace_all() {
    let needle = find_what();
    let repl = replace_with();
    if needle.is_empty() {
        FIND_COUNT.with(|c| c.set("Type what to find.".to_string()));
        return;
    }
    let hits = find_hits(&needle);
    if hits.is_empty() {
        FIND_COUNT.with(|c| c.set(format!("0 matches for \"{needle}\"")));
        set_status("no matches");
        return;
    }
    let before = selection_before();
    let mut inverses: Vec<DocOp> = Vec::new();
    // Last hit first: a replacement shifts only the offsets after it, so the ranges found on
    // the original text stay put until their turn. The inverses come out in the order the
    // ops were applied — which is what a Step stores, because undo walks them backwards.
    for hit in hits.iter().rev() {
        if let Err(e) = apply_replace_span(hit.target, hit.start, hit.end, &repl, &mut inverses) {
            set_status(e);
            return;
        }
    }
    record_many(inverses, before);
    let last = hits[hits.len() - 1];
    restore_caret(Caret {
        target: last.target,
        offset: last.start + repl.chars().count(),
    });
    focus_page();
    let n = hits.len();
    FIND_COUNT.with(|c| c.set(format!("{n} replaced")));
    set_status(format!("replaced {n}"));
}

/// Window-level keys: Ctrl+H / Ctrl+F open Find and Replace from anywhere (the document's own
/// key handler only sees keys typed into the page, and the browser's Ctrl+F find bar must not
/// open); with the dialog open, Escape closes it and Enter finds next.
fn on_window_keydown(ev: web_sys::KeyboardEvent) {
    let (ctrl, key) = (
        ev.ctrl_key() || ev.meta_key(),
        ev.key().to_ascii_lowercase(),
    );
    if ctrl && (key == "f" || key == "h") {
        ev.prevent_default();
        open_find_dialog();
        return;
    }
    if ctrl && ev.alt_key() && key == "m" {
        ev.prevent_default();
        new_comment();
        return;
    }
    if comment_editor_open() && key == "escape" {
        ev.prevent_default();
        discard_comment();
        return;
    }
    // Enter on a focused dialog button is that button's click — do not find or apply as well.
    let on_button = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlButtonElement>().ok())
        .is_some();
    if link_open() {
        match key.as_str() {
            "escape" => {
                ev.prevent_default();
                cancel_link();
            }
            "enter" if !on_button => {
                ev.prevent_default();
                apply_link();
            }
            _ => {}
        }
        return;
    }
    if !find_open() {
        return;
    }
    match key.as_str() {
        "escape" => {
            ev.prevent_default();
            close_find_dialog();
        }
        "enter" if !on_button => {
            ev.prevent_default();
            find_next();
        }
        _ => {}
    }
}

/// Mousedown on the dialog must not take the document's selection away — the ribbon trick —
/// except on its text boxes, which take the focus to be typed into.
fn find_dialog_mousedown(ev: web_sys::MouseEvent) {
    let is_input = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        .is_some();
    if !is_input {
        ev.prevent_default();
    }
}

/// The Find and Replace dialog: Word's small floating window over the page — Find what,
/// Replace with, the count line, and the three commands. Plain DOM, no library; the boxes are
/// real inputs that take the focus, the buttons keep the document's selection with
/// `prevent_default` on mousedown, exactly like the ribbon's.
fn find_dialog() -> AnyView {
    view! {
        <div
            class="find-window"
            role="dialog"
            aria-modal="true"
            aria-label="Find and Replace"
            class:closed=move || !find_open()
            on:mousedown=find_dialog_mousedown
        >
            <div class="find-title">Find and Replace</div>
            <div class="find-row">
                <span class="find-lbl">Find what:</span>
                <input
                    id="find-what"
                    class="find-box"
                    type="text"
                    aria-label="Find what"
                    autocomplete="off"
                />
            </div>
            <div class="find-row">
                <span class="find-lbl">Replace with:</span>
                <input
                    id="replace-with"
                    class="find-box"
                    type="text"
                    aria-label="Replace with"
                    autocomplete="off"
                />
            </div>
            <div id="find-count">{move || find_count()}</div>
            <div class="find-actions">
                <button
                    id="find-next"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| find_next()
                >
                    Find next
                </button>
                <button
                    id="replace-once"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| replace_once()
                >
                    Replace
                </button>
                <button
                    id="replace-all"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| replace_all()
                >
                    Replace all
                </button>
                <button
                    id="find-close"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| close_find_dialog()
                >
                    Close
                </button>
            </div>
        </div>
    }
    .into_any()
}

// ── Review: comments in the margin, New comment, Spell check ─────────────────────────────────

/// Review › Comments: show / hide the comment margin. Showing it lays the cards out again
/// (a hidden margin measures no card, so the stacking waited for this).
fn toggle_comments() {
    let shown = !comments_shown();
    COMMENTS_SHOWN.with(|c| c.set(shown));
    set_status(if shown {
        "comments shown"
    } else {
        "comments hidden"
    });
    if shown {
        relayout_comments();
    }
}

/// Review › Spell check: the page's `spellcheck` attribute on or off — the browser marks
/// misspelt words in the document area while it is on.
fn toggle_spell_check() {
    let on = !spell_check();
    SPELL_CHECK.with(|c| c.set(on));
    set_status(if on {
        "spell check on"
    } else {
        "spell check off"
    });
}

/// The Track changes switch as it is now (the document's `w:trackRevisions`).
fn track_changes_on() -> bool {
    TRACK_ON.with(|c| c.get())
}

/// The switch follows the document: an opened file that carries `w:trackRevisions` shows it on.
fn refresh_track_changes() {
    let on = BODY.with(|b| tracking(&b.borrow()));
    TRACK_ON.with(|c| c.set(on));
}

/// Review › Track changes: the switch writes the document's `w:trackRevisions` (typed and
/// verbatim, so the saved file keeps it). It is a mode, not an op — Word does not undo it;
/// while it is on, every `InsertText` lands as an insertion and every `DeleteText` as a
/// deletion, each undoable on its own.
fn toggle_track_changes() {
    let on = !track_changes_on();
    BODY.with(|b| {
        let mut b = b.borrow_mut();
        DocModel { body: &mut b }.set_track_changes(on);
    });
    TRACK_ON.with(|c| c.set(on));
    set_status(if on { "tracking on" } else { "tracking off" });
}

/// Review › Accept / Reject: resolve EVERY tracked change of the document — Accept keeps an
/// insertion's text plain and takes a deletion away with its text, Reject the opposite. Both
/// are ordinary undoable ops: the inverses go into ONE history step, so Undo takes the whole
/// resolution back.
fn resolve_all_changes(reject: bool) {
    let before = selection_before();
    let mut inverses: Vec<DocOp> = Vec::new();
    loop {
        // Re-scan after every op: resolving a span frees it, so the ids the rest of the
        // document carries never go stale.
        let span = BODY
            .with(|b| revision_spans(&b.borrow()))
            .into_iter()
            .next();
        let Some(span) = span else {
            break;
        };
        let inner = if reject {
            DocOp::RejectRevision {
                para: span.para,
                id: span.revision.id.clone().unwrap_or_default(),
            }
        } else {
            DocOp::AcceptRevision {
                para: span.para,
                id: span.revision.id.clone().unwrap_or_default(),
            }
        };
        let op = match span.cell {
            Some((table, row, cell)) => DocOp::InCell {
                table,
                row,
                cell,
                op: Box::new(inner),
            },
            None => inner,
        };
        match apply(op) {
            Ok(inverse) => inverses.push(inverse),
            Err(e) => {
                set_status(e);
                break;
            }
        }
    }
    if inverses.is_empty() {
        set_status("no tracked changes");
        return;
    }
    record_many(inverses, before);
    focus_page();
    set_status(if reject {
        "changes rejected"
    } else {
        "changes accepted"
    });
}

/// Lay the comment cards out beside the page as it is now (after a resize, or when the
/// margin is shown again).
fn relayout_comments() {
    let body = BODY.with(|b| b.borrow().clone());
    DOM.with(|dom| {
        let dom = dom.borrow();
        if dom.page.is_some() {
            layout_comments(&dom, &body);
        }
    });
}

/// The New comment box's text box (always mounted, hidden while closed).
fn comment_input() -> Option<web_sys::HtmlInputElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("comment-text")?
        .dyn_into()
        .ok()
}

/// The top of the live selection in the viewport — where the New comment box opens; the
/// top of the page's first line when there is nothing to measure.
fn selection_top() -> Option<f64> {
    let sel = web_sys::window()?.get_selection().ok().flatten()?;
    if sel.range_count() == 0 {
        return None;
    }
    let r = sel.get_range_at(0).ok()?;
    let rect = r.get_bounding_client_rect();
    match rect.height() > 0.0 {
        true => Some(rect.top()),
        false => None,
    }
}

/// Review › New comment (Ctrl+Alt+M): the comment is about the selection — the live one,
/// else the one the button remembered when it was pressed. Without a selected range there
/// is nothing to anchor the comment to. The box opens beside the selection, ready to type.
fn new_comment() {
    let mut rng = selection_before();
    let live = matches!(&rng, Some(dom::ModelRange::Within { start, end, .. }) if end > start);
    if !live {
        rng = COMMENT_SEL.with(|c| c.borrow().clone());
    }
    let Some(dom::ModelRange::Within { target, start, end }) = rng else {
        set_status("select the text to comment on first");
        return;
    };
    let (s, e) = (start.min(end), start.max(end));
    if s >= e {
        set_status("select the text to comment on first");
        return;
    }
    COMMENT_SEL.with(|c| {
        *c.borrow_mut() = Some(dom::ModelRange::Within {
            target,
            start: s,
            end: e,
        })
    });
    let viewport = web_sys::window()
        .and_then(|w| w.inner_height().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(900.0);
    let top = selection_top()
        .unwrap_or(150.0)
        .clamp(120.0, (viewport - 170.0).max(120.0));
    COMMENT_POS.with(|p| p.set(top));
    COMMENT_EDITOR.with(|c| c.set(true));
    if let Some(input) = comment_input() {
        input.set_value("");
        input.focus().ok();
    }
}

/// ISO-8601 now, as `w:date` of a comment carries it.
fn now_iso() -> String {
    String::from(js_sys::Date::new_0().to_iso_string())
}

/// Post the typed comment: one `DocOp::AddComment` fences the remembered selection with the
/// comment's range markers and lists the entry for `word/comments.xml` — one history step,
/// so Undo takes the whole comment back. The selection comes back, the margin shows the new
/// card (shown again if it was hidden), and the document has the focus.
fn post_comment() {
    let text = comment_input()
        .map(|i| i.value().trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        set_status("type the comment first");
        return;
    }
    let before = COMMENT_SEL.with(|c| c.borrow().clone());
    let Some(dom::ModelRange::Within { target, start, end }) = before.clone() else {
        set_status("select the text to comment on first");
        close_comment_editor();
        return;
    };
    let (s, e) = (start.min(end), start.max(end));
    let comment = Comment {
        id: next_comment_id(&BODY.with(|b| b.borrow().clone())),
        author: COMMENT_AUTHOR.to_string(),
        date: now_iso(),
        text,
        resolved: false,
        parent_id: None,
    };
    let id = comment.id.clone();
    match apply(wrap_op(
        target,
        DocOp::AddComment {
            para: target_para(target),
            start_char: s,
            end_char: e,
            comment,
        },
    )) {
        Ok(inv) => {
            record(inv, before.clone());
            restore_selection(before);
            set_status(format!("comment {id} added"));
        }
        Err(e) => set_status(e),
    }
    close_comment_editor();
    // The user just wrote it: the margin shows it, even if it was hidden.
    COMMENTS_SHOWN.with(|c| c.set(true));
    relayout_comments();
    focus_page();
}

/// Drop the comment being typed: the box closes, the selection comes back.
fn discard_comment() {
    close_comment_editor();
    restore_selection(COMMENT_SEL.with(|c| c.borrow().clone()));
    focus_page();
    set_status("comment discarded");
}

fn close_comment_editor() {
    COMMENT_EDITOR.with(|c| c.set(false));
    if let Some(input) = comment_input() {
        input.set_value("");
    }
}

/// The New comment box's keys: Enter posts, Escape discards.
fn comment_keydown(ev: web_sys::KeyboardEvent) {
    match ev.key().as_str() {
        "Enter" => {
            ev.prevent_default();
            post_comment();
        }
        "Escape" => {
            ev.prevent_default();
            discard_comment();
        }
        _ => {}
    }
}

/// Mousedown on the New comment box must not take the document's selection away, except on
/// its text box, which takes the focus to be typed into.
fn comment_editor_mousedown(ev: web_sys::MouseEvent) {
    let is_input = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        .is_some();
    if !is_input {
        ev.prevent_default();
    }
}

/// The New comment box: Word's small window beside the selection — the text, Post, Discard.
/// Plain DOM like the Find dialog; always mounted so it focuses synchronously when it opens.
fn comment_editor() -> AnyView {
    // The box takes the keyboard the moment it shows: the class that opens it is a reactive
    // update that lands after the click, so the focus follows it (an effect runs after the
    // render effects — a hidden input cannot take the focus).
    Effect::new(move |_| {
        if comment_editor_open()
            && let Some(input) = comment_input()
        {
            input.focus().ok();
        }
    });
    view! {
        <div
            class="comment-editor"
            role="dialog"
            aria-label="New comment"
            class:closed=move || !comment_editor_open()
            style=move || format!("top: {:.0}px;", comment_pos())
            on:mousedown=comment_editor_mousedown
        >
            <div class="ce-title">"New comment"</div>
            <input
                id="comment-text"
                class="ce-box"
                type="text"
                placeholder="Type your comment"
                aria-label="Comment text"
                autocomplete="off"
                on:keydown=comment_keydown
            />
            <div class="ce-actions">
                <button
                    id="comment-post"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| post_comment()
                >
                    "Post"
                </button>
                <button
                    id="comment-discard"
                    class="find-btn"
                    on:mousedown=|ev: web_sys::MouseEvent| ev.prevent_default()
                    on:click=move |_| discard_comment()
                >
                    "Discard"
                </button>
            </div>
        </div>
    }
    .into_any()
}

// ── inline-SVG icons: 16×16 paths, stroke currentColor, rendered 18 px ──────────────────────────

const ICON_DOC: &[&str] = &["M3.5 1.5h6l3 3v10h-9z", "M9.5 1.5v3h3"];
const ICON_UNDO: &[&str] = &[
    "M2.5 6.5h7a3.7 3.7 0 0 1 0 7.4H7",
    "M5.6 3.4 2.5 6.5l3.1 3.1",
];
const ICON_REDO: &[&str] = &[
    "M13.5 6.5h-7a3.7 3.7 0 0 0 0 7.4H9",
    "M10.4 3.4l3.1 3.1-3.1 3.1",
];
const ICON_SAVE: &[&str] = &[
    "M2.5 2.5h9.2l1.8 1.8v9.2h-11z",
    "M5 2.5V6h6V2.5",
    "M5 13.5V9.5h6v4",
];
const ICON_OPEN: &[&str] = &["M2 13.5V4a.5.5 0 0 1 .5-.5h3.6l1.6 2h6.4a.5.5 0 0 1 .5.5v7.5z"];
const ICON_CUT: &[&str] = &[
    "M5.8 9.2 11.5 2",
    "M10.2 9.2 4.5 2",
    "M4.5 13.5a1.9 1.9 0 1 0 0-3.8 1.9 1.9 0 0 0 0 3.8z",
    "M11.5 13.5a1.9 1.9 0 1 0 0-3.8 1.9 1.9 0 0 0 0 3.8z",
];
const ICON_COPY: &[&str] = &[
    "M10.5 6.5v-3a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h3",
    "M5.5 5.5h7a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1z",
];
const ICON_PASTE: &[&str] = &[
    "M4 4h-.5A1.5 1.5 0 0 0 2 5.5v8A1.5 1.5 0 0 0 3.5 15h9a1.5 1.5 0 0 0 1.5-1.5v-8A1.5 1.5 0 0 0 12.5 4H12",
    "M6 2h4a1 1 0 0 1 1 1v1.5H5V3a1 1 0 0 1 1-1z",
];
const ICON_BOLD: &[&str] = &[
    "M5 2.5h4a3 3 0 0 1 0 6H5z",
    "M5 8.5h4.7a3.1 3.1 0 0 1 0 6.2H5z",
];
const ICON_ITALIC: &[&str] = &["M6.5 2.5h5.5", "M9.8 2.5 6.3 13.5", "M3.5 13.5h5.5"];
const ICON_UNDERLINE: &[&str] = &["M4.5 2v5.5a3.5 3.5 0 0 0 7 0V2", "M3.2 14h9.6"];
const ICON_STRIKE: &[&str] = &[
    "M10.8 4.6A2.8 2.8 0 0 0 8 2.8c-1.6 0-2.9 1-2.9 2.3 0 3.2 5.9 1.5 5.9 4.9 0 1.4-1.3 2.4-3 2.4a3 3 0 0 1-3-1.9",
    "M2 8h12",
];
const ICON_ALIGN_LEFT: &[&str] = &["M2 4.5h12", "M2 8h8", "M2 11.5h12"];
const ICON_ALIGN_CENTER: &[&str] = &["M2 4.5h12", "M4 8h8", "M2 11.5h12"];
const ICON_ALIGN_RIGHT: &[&str] = &["M2 4.5h12", "M6 8h8", "M2 11.5h12"];
const ICON_ALIGN_JUSTIFY: &[&str] = &["M2 3.5h12", "M2 7h12", "M2 10.5h12", "M2 14h12"];
const ICON_BULLETS: &[&str] = &[
    "M4 4a1 1 0 1 1-2 0 1 1 0 0 1 2 0z",
    "M4 8a1 1 0 1 1-2 0 1 1 0 0 1 2 0z",
    "M4 12a1 1 0 1 1-2 0 1 1 0 0 1 2 0z",
    "M6.5 4h7.5",
    "M6.5 8h7.5",
    "M6.5 12h7.5",
];
const ICON_NUMBERING: &[&str] = &[
    "M1.8 4.3 3.4 3v5",
    "M1.8 8h3.2",
    "M1.8 10.2c0-1.7 3-1.7 3 0 0 1.2-3 2-3 3.8h3",
    "M7 5h7",
    "M7 11h7",
];
const ICON_INDENT_INCREASE: &[&str] = &[
    "M2.5 3v10",
    "M5.5 4h5",
    "M5.5 8h5",
    "M5.5 12h5",
    "M11.5 5.5 14 8l-2.5 2.5",
    "M11 8h3",
];
const ICON_INDENT_DECREASE: &[&str] = &[
    "M2.5 3v10",
    "M5.5 4h5",
    "M5.5 8h5",
    "M5.5 12h5",
    "M14 5.5 11.5 8l2.5 2.5",
    "M11.5 8h3",
];
const ICON_NO_LIST: &[&str] = &[
    "M4 4.5a1 1 0 1 1-2 0 1 1 0 0 1 2 0z",
    "M4 11.5a1 1 0 1 1-2 0 1 1 0 0 1 2 0z",
    "M6.5 4.5h7.5",
    "M6.5 11.5h7.5",
    "M1.5 14.5 14.5 1.5",
];
const ICON_ZOOM_OUT: &[&str] = &[
    "M7 11.5A4.5 4.5 0 1 0 7 2.5a4.5 4.5 0 0 0 0 9z",
    "M10.5 10.5 14 14",
    "M4.8 7h4.4",
];
const ICON_ZOOM_IN: &[&str] = &[
    "M7 11.5A4.5 4.5 0 1 0 7 2.5a4.5 4.5 0 0 0 0 9z",
    "M10.5 10.5 14 14",
    "M4.8 7h4.4",
    "M7 4.8v4.4",
];
const ICON_PALETTE_ARROW: &[&str] = &["M4.5 6.5 8 10l3.5-3.5"];
const ICON_CHEVRON_LEFT: &[&str] = &["M10 3.5 5.5 8l4.5 4.5"];
const ICON_CHEVRON_RIGHT: &[&str] = &["M6 3.5 10.5 8 6 12.5"];
const ICON_STYLE_NORMAL: &[&str] = &["M2.5 4h11", "M2.5 8h11", "M2.5 12h7"];
const ICON_STYLE_H1: &[&str] = &["M3 12.5v-9", "M8 12.5v-9", "M3 8h5", "M10.5 5.5 12 4.5v8"];
const ICON_STYLE_H2: &[&str] = &[
    "M3 12.5v-9",
    "M8 12.5v-9",
    "M3 8h5",
    "M10.3 5.3c.3-1 2.7-1.2 2.7.2 0 1.2-2.7 2.3-2.7 4.5h2.9",
];
const ICON_STYLE_TITLE: &[&str] = &["M4 4.5h8", "M2.5 8.5h11", "M5 12.5h6"];
const ICON_STYLE_QUOTE: &[&str] = &[
    "M7 11V8.5C7 6.5 6 5 4 4.5",
    "M13 11V8.5c0-2-1-3.5-3-4",
    "M3 13.5h10",
];
const ICON_TABLE: &[&str] = &[
    "M2.5 2.5h11v11h-11z",
    "M2.5 6.5h11",
    "M2.5 10.5h11",
    "M6.5 2.5v11",
    "M10.5 2.5v11",
];
const ICON_PICTURE: &[&str] = &[
    "M2.5 3.5h11v9h-11z",
    "M2.5 10.5 6 7l3 3 2-2 2.5 2.5",
    "M11 5.75v.01",
];
/// Two pages one above the other, the rule between them dashed: a page break.
// Layout: a page with its text block (the gap is the margin), the two orientations, the two
// papers (a sheet of lines; a sheet with a stamp corner).
const ICON_MARGIN_NORMAL: &[&str] = &["M2.5 2.5h11v11h-11z", "M5 5h6v6H5z"];
const ICON_MARGIN_WIDE: &[&str] = &["M2.5 2.5h11v11h-11z", "M6 6h4v4H6z"];
const ICON_PORTRAIT: &[&str] = &["M4.5 1.5h7v13h-7z"];
const ICON_LANDSCAPE: &[&str] = &["M1.5 4.5h13v7h-13z"];
const ICON_A4: &[&str] = &["M4.5 1.5h7v13h-7z", "M6 5h4", "M6 7.5h4", "M6 10h2.5"];
const ICON_LETTER: &[&str] = &["M4.5 1.5h7v13h-7z", "M8.5 4h2v2h-2z", "M6 9h4", "M6 11.5h3"];
const ICON_COMMENTS: &[&str] = &["M2.5 3.5h11v7h-6l-3 3v-3h-2z"];
const ICON_NEW_COMMENT: &[&str] = &["M2.5 3.5h11v7h-6l-3 3v-3h-2z", "M8 5.5v3", "M6.5 7h3"];
const ICON_SPELL_CHECK: &[&str] = &["M2 4h7", "M2 8h5", "M2 12h6", "M9.5 11.5l2 2 3.5-4"];
// Track changes: a page whose lines are struck through (marked-up text); Accept a tick,
// Reject a cross.
const ICON_TRACK_CHANGES: &[&str] = &[
    "M3.5 1.5h6l3 3v10h-9z",
    "M5 6.5h4",
    "M5 9h6",
    "M10.2 5.2 6.5 9l-1.5 1.5",
];
const ICON_ACCEPT: &[&str] = &["M2.5 8.5l3.5 3.5L13.5 4.5"];
const ICON_REJECT: &[&str] = &["M3.5 3.5l9 9", "M12.5 3.5l-9 9"];
const ICON_LINK: &[&str] = &[
    "M6.5 9.5l3-3",
    "M7.5 4.5l1-1a2.6 2.6 0 0 1 3.7 3.7l-1 1",
    "M8.5 11.5l-1 1a2.6 2.6 0 0 1-3.7-3.7l1-1",
];
const ICON_PAGE_BREAK: &[&str] = &[
    "M3.5 1.5h9v3.5h-9z",
    "M1 8h2.2",
    "M5.2 8h2.2",
    "M9.4 8h2.2",
    "M13.6 8H15",
    "M3.5 11h9v3.5h-9z",
];

fn svg_icon(paths: &[&str]) -> AnyView {
    view! {
        <svg
            class="icon"
            viewBox="0 0 16 16"
            width="18"
            height="18"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
        >
            {paths.iter().map(|d| view! { <path d=*d /> }).collect::<Vec<_>>()}
        </svg>
    }
    .into_any()
}

/// A ribbon command: an icon over a label a person understands (also the accessible name).
fn rbtn(
    name: &'static str,
    icon: &[&'static str],
    on_click: impl FnMut(web_sys::MouseEvent) + 'static,
) -> AnyView {
    view! {
        <button class="rbtn" aria-label=name title=name on:click=on_click>
            {svg_icon(icon)}
            <span class="lbl">{name}</span>
        </button>
    }
    .into_any()
}

/// An icon-only ribbon command (the icon IS the meaning); the accessible name and the tooltip
/// say it in words.
fn rbtn_icon(
    name: &'static str,
    icon: &[&'static str],
    on_click: impl FnMut(web_sys::MouseEvent) + 'static,
) -> AnyView {
    view! {
        <button class="rbtn icon-only" aria-label=name title=name on:click=on_click>
            {svg_icon(icon)}
        </button>
    }
    .into_any()
}

/// A ribbon command with live state (Bold, Italic, Underline, Strikethrough): the icon over
/// the label, plus `aria-pressed` and a pressed face fed from the formatting AT the caret —
/// the way the Word ribbon shows what the selection already carries.
fn rbtn_toggle(
    name: &'static str,
    icon: &'static [&'static str],
    pressed: impl Fn() -> bool + Send + Copy + 'static,
    on_click: impl FnMut(web_sys::MouseEvent) + 'static,
) -> AnyView {
    view! {
        <button
            class="rbtn"
            class:pressed=move || pressed()
            aria-pressed=move || pressed().to_string()
            aria-label=name
            title=name
            on:click=on_click
        >
            {svg_icon(icon)}
            <span class="lbl">{name}</span>
        </button>
    }
    .into_any()
}

/// An icon-only ribbon command with live state (the alignment buttons, which Word draws as
/// icons in a row): `aria-pressed` and a pressed face fed from the paragraph AT the caret.
fn rbtn_toggle_icon(
    name: &'static str,
    icon: &'static [&'static str],
    pressed: impl Fn() -> bool + Send + Copy + 'static,
    on_click: impl FnMut(web_sys::MouseEvent) + 'static,
) -> AnyView {
    view! {
        <button
            class="rbtn icon-only"
            class:pressed=move || pressed()
            aria-pressed=move || pressed().to_string()
            aria-label=name
            title=name
            on:click=on_click
        >
            {svg_icon(icon)}
        </button>
    }
    .into_any()
}

/// A ribbon switch (Review › Comments, Spell check): a command that is on or off — `role="switch"`
/// with `aria-checked`, the pressed face while it is on, like Word's show/hide toggles.
fn rbtn_switch(
    name: &'static str,
    icon: &'static [&'static str],
    on: impl Fn() -> bool + Send + Copy + 'static,
    on_click: impl FnMut(web_sys::MouseEvent) + 'static,
) -> AnyView {
    view! {
        <button
            class="rbtn switch"
            class:pressed=move || on()
            role="switch"
            aria-checked=move || on().to_string()
            aria-label=name
            title=name
            on:click=on_click
        >
            {svg_icon(icon)}
            <span class="lbl">{name}</span>
        </button>
    }
    .into_any()
}

/// The font family box: a real `<select>` whose value IS the family at the caret. Takes the
/// focus when used (so the browser can open the list), remembers the selection, and hands
/// the focus back to the document after the change lands.
fn family_box() -> AnyView {
    let mut choices: Vec<&str> = vec![""];
    choices.extend(FONT_CHOICES.iter().copied());
    view! {
        <select
            class="font-family"
            aria-label="Font family"
            title="Font family"
            prop:value=move || caret_fmt().font.unwrap_or_default()
            on:mousedown=|_| remember_selection()
            on:focus=|_| remember_selection()
            on:change=family_change
        >
            {choices
                .iter()
                .map(|f| {
                    view! {
                        <option value=*f>{if f.is_empty() { "(default)" } else { *f }}</option>
                    }
                })
                .collect::<Vec<_>>()}
        </select>
    }
    .into_any()
}

/// The font size box: a real `<select>` of Word's size list, showing the size at the caret.
fn size_box() -> AnyView {
    let size_value = move || {
        caret_fmt()
            .size_pt
            .map(|pt| {
                if pt.fract() == 0.0 {
                    format!("{}", pt as u32)
                } else {
                    format!("{pt}")
                }
            })
            .unwrap_or_default()
    };
    view! {
        <select
            class="font-size"
            aria-label="Font size"
            title="Font size"
            prop:value=size_value
            on:mousedown=|_| remember_selection()
            on:focus=|_| remember_selection()
            on:change=size_change
        >
            <option value="">"(default)"</option>
            {SIZE_CHOICES
                .iter()
                .map(|s| view! { <option value=s.to_string()>{s.to_string()}</option> })
                .collect::<Vec<_>>()}
        </select>
    }
    .into_any()
}

/// The family and size boxes stacked, as OnlyOffice stacks them in one ribbon row.
fn font_boxes() -> AnyView {
    view! {
        <div class="font-boxes">
            {family_box()}
            {size_box()}
        </div>
    }
    .into_any()
}

/// The Font-colour button: an "A" over a bar that shows the colour it applies — the current
/// palette colour, like Word's split button (the palette arrow picks another one).
fn color_button() -> AnyView {
    view! {
        <button
            class="rbtn icon-only"
            aria-label="Font colour"
            title="Font colour"
            on:click=|_| apply_font_color()
        >
            <svg
                class="icon"
                viewBox="0 0 16 16"
                width="18"
                height="18"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d="M4.5 10.5 8 3l3.5 7.5" />
                <path d="M5.7 8h4.6" />
                <path
                    d="M3 13.5h10"
                    stroke-width="2.5"
                    stroke=move || format!("#{}", font_color())
                />
            </svg>
        </button>
    }
    .into_any()
}

/// The palette arrow beside the colour button: opens the strip of standard colours.
fn palette_arrow(btn: NodeRef<leptos::html::Button>) -> AnyView {
    view! {
        <button
            class="rbtn icon-only"
            aria-label="More font colours"
            title="More font colours"
            node_ref=btn
            on:mousedown=palette_arrow_mousedown
            on:click=move |_| toggle_palette(btn)
        >
            {svg_icon(ICON_PALETTE_ARROW)}
        </button>
    }
    .into_any()
}

/// The strip of standard colours, fixed under the arrow that opened it. Swatches are plain
/// divs (role=option in a listbox): they are choices in a popup, not ribbon buttons.
fn color_palette() -> AnyView {
    let pos = move || palette_pos();
    view! {
        {move || {
            palette_open().then(|| {
                view! {
                    <div
                        class="palette"
                        role="listbox"
                        aria-label="Font colour palette"
                        style:left=move || format!("{}px", pos().0 - 30.0)
                        style:top=move || format!("{}px", pos().1 + 2.0)
                    >
                        {COLOR_CHOICES
                            .iter()
                            .map(|h| {
                                view! {
                                    <div
                                        class="swatch"
                                        role="option"
                                        aria-label=*h
                                        title=*h
                                        style:background-color=format!("#{h}")
                                        on:click=move |_| pick_color(h)
                                    ></div>
                                }
                            })
                            .collect::<Vec<_>>()}
                    </div>
                }
                    .into_any()
            })
        }}
    }
    .into_any()
}

/// The Insert tab's Table button: opens the size picker under itself. Its mousedown keeps the
/// document selection (like every ribbon element) and keeps the open-state to the click.
fn table_button(btn: NodeRef<leptos::html::Button>) -> AnyView {
    view! {
        <button
            class="rbtn"
            aria-label="Table"
            title="Table"
            node_ref=btn
            on:mousedown=table_button_mousedown
            on:click=move |_| toggle_picker(btn)
        >
            {svg_icon(ICON_TABLE)}
            <span class="lbl">Table</span>
        </button>
    }
    .into_any()
}

fn table_button_mousedown(ev: web_sys::MouseEvent) {
    ev.prevent_default();
    ev.stop_propagation();
}

/// Open/close the size picker under the Table button that was clicked.
fn toggle_picker(btn: NodeRef<leptos::html::Button>) {
    let (left, top) = btn
        .get()
        .map(|b| {
            let r = b.get_bounding_client_rect();
            (r.left(), r.bottom())
        })
        .unwrap_or((0.0, 0.0));
    PICKER_POS.with(|p| p.set((left, top)));
    PICKER.with(|p| p.set(!p.get()));
}

/// The picker's grid size, each way: Word's 10 × 10.
const PICK_MAX: u32 = 10;

/// One cell of the size picker: `(r + 1) × (c + 1)` from the corner. Lit while the pointer is
/// over it or a cell further from the corner; a click inserts that size.
fn pick_cell(r: u32, c: u32) -> AnyView {
    let label = format!("{} × {} table", r + 1, c + 1);
    view! {
        <div
            class="tcell"
            class:lit=move || {
                let (pr, pc) = pick();
                pr > r && pc > c
            }
            role="gridcell"
            aria-rowindex=r + 1
            aria-colindex=c + 1
            aria-label=label
            on:mouseover=move |_| PICK.with(|p| p.set((r + 1, c + 1)))
            on:click=move |_| {
                PICKER.with(|p| p.set(false));
                insert_table(r + 1, c + 1);
            }
        ></div>
    }
    .into_any()
}

fn pick_row(r: u32) -> AnyView {
    view! {
        <div class="trow" role="row">
            {(0..PICK_MAX).map(|c| pick_cell(r, c)).collect::<Vec<_>>()}
        </div>
    }
    .into_any()
}

/// The Table size picker — Word's own: a grid of cells fixed under the Table button, the cells
/// up to the pointer lit, the caption naming the size, a click inserting it.
fn table_picker() -> AnyView {
    let pos = move || picker_pos();
    view! {
        {move || {
            picker_open().then(|| {
                view! {
                    <div
                        class="tpick"
                        role="grid"
                        aria-label="Table size"
                        style:left=move || format!("{}px", pos().0)
                        style:top=move || format!("{}px", pos().1 + 2.0)
                    >
                        {(0..PICK_MAX).map(pick_row).collect::<Vec<_>>()}
                        <div class="tcap">
                            {move || {
                                let (r, c) = pick();
                                if r > 0 { format!("{r} × {c} Table") } else { "Table size".to_string() }
                            }}
                        </div>
                    </div>
                }
                .into_any()
            })
        }}
    }
    .into_any()
}

/// A ribbon group: commands, with the caption underneath — the model users know.
fn group(name: &'static str, buttons: impl IntoView) -> AnyView {
    view! {
        <div class="group" role="group" aria-label=name>
            <div class="btns">{buttons}</div>
            <div class="caption">{name}</div>
        </div>
    }
    .into_any()
}

/// One tile of the Styles gallery: a small icon and the style's name, in the look the
/// document's own styles give it (weight, slant, colour); the pressed face marks the style at
/// the caret, like Word's gallery.
fn style_tile(
    name: &'static str,
    style_id: Option<&'static str>,
    icon: &'static [&'static str],
) -> AnyView {
    let current = move || gallery_current() == style_id;
    let look = move || {
        style_id
            .and_then(dom::style_look)
            .map(|chain| tile_css(&chain.run_properties))
            .unwrap_or_default()
    };
    view! {
        <button
            class="stile"
            class:pressed=current
            aria-pressed=move || current().to_string()
            aria-label=name
            title=name
            on:click=move |_| set_style(style_id)
        >
            {svg_icon(icon)}
            <span class="lbl" style=look>{name}</span>
        </button>
    }
    .into_any()
}

/// A tile shows the style's weight, slant and colour, not its size (a tile is a label, not
/// the paragraph): 18 pt on a 20 px tile would only hide the name.
fn tile_css(run: &wo_ooxml::model::DocxRunProperties) -> String {
    let mut css = String::new();
    match run.bold {
        Some(true) => css.push_str("font-weight:bold;"),
        Some(false) => css.push_str("font-weight:normal;"),
        None => {}
    }
    match run.italic {
        Some(true) => css.push_str("font-style:italic;"),
        Some(false) => css.push_str("font-style:normal;"),
        None => {}
    }
    if let Some(c) = &run.color {
        css.push_str(&format!("color:#{c};"));
    }
    css
}

/// The Styles gallery: Normal, Heading 1, Heading 2, Title, Quote — a 3 × 2 grid of tiles
/// so the row of five fits beside the Paragraph group at 1280 px.
fn styles_gallery() -> AnyView {
    const ICONS: [&[&str]; 5] = [
        ICON_STYLE_NORMAL,
        ICON_STYLE_H1,
        ICON_STYLE_H2,
        ICON_STYLE_TITLE,
        ICON_STYLE_QUOTE,
    ];
    view! {
        <div class="stiles">
            {GALLERY
                .iter()
                .zip(ICONS)
                .map(|((name, id), icon)| style_tile(name, *id, icon))
                .collect::<Vec<_>>()}
        </div>
    }
    .into_any()
}

/// The zoom slider — the one input the zoom control is built around.
fn zoom_slider() -> AnyView {
    view! {
        <input
            type="range"
            min="50"
            max="250"
            step="10"
            class="zoom-slider"
            aria-label="Zoom level"
            title="Zoom level"
            value=move || zoom_pct().to_string()
            on:input=zoom_input
        />
    }
    .into_any()
}

/// A hidden file input behind a ribbon button: what the Open button picks a .docx with, and
/// what the Picture button picks a picture with (`accept` says what the chooser offers).
fn hidden_file_input(
    input: NodeRef<leptos::html::Input>,
    accept: &'static str,
    on_change: impl Fn(web_sys::Event) + 'static,
) -> AnyView {
    view! {
        <input type="file" accept=accept style="display:none" node_ref=input on:change=on_change />
    }
    .into_any()
}

/// A ribbon tab.
fn ribbon_tab(this: Tab, label: &'static str) -> AnyView {
    let selected = move || active_tab() == this;
    view! {
        <div
            class="tab"
            class:selected=selected
            role="tab"
            tabindex="0"
            aria-selected=move || selected().to_string()
            on:click=move |_| set_tab(this)
            on:keydown=move |ev: web_sys::KeyboardEvent| {
                if ev.key() == "Enter" || ev.key() == " " {
                    set_tab(this);
                }
            }
        >
            {label}
        </div>
    }
    .into_any()
}

/// A ribbon scroll control: the chevron at one end of the ribbon row, OUTSIDE the clipped
/// content so it never scrolls away; one click turns the viewport by a page. The controls
/// show only while the groups are wider than the row (`.ribbon-row.wide`, from
/// `ribbon_wide`); the accessible name and the tooltip say which way.
fn ribbon_scroll(name: &'static str, icon: &'static [&'static str], dir: f64) -> AnyView {
    let class = if dir < 0.0 {
        "rbtn ribbon-scroll first"
    } else {
        "rbtn ribbon-scroll last"
    };
    view! {
        <button class=class aria-label=name title=name on:click=move |_| scroll_ribbon(dir)>
            {svg_icon(icon)}
        </button>
    }
    .into_any()
}

/// The Review tab: the comment margin (Comments), New comment, and the spell check of the
/// document area.
fn review_panel() -> AnyView {
    view! {
        <div class="panel" id="panel-review" role="tabpanel" aria-label="Review">
            {group(
                "Tracking",
                view! {
                    {rbtn_switch(
                        "Track changes",
                        ICON_TRACK_CHANGES,
                        track_changes_on,
                        move |_| toggle_track_changes(),
                    )}
                },
            )}
            {group(
                "Changes",
                view! {
                    {rbtn("Accept", ICON_ACCEPT, move |_| resolve_all_changes(false))}
                    {rbtn("Reject", ICON_REJECT, move |_| resolve_all_changes(true))}
                },
            )}
            {group(
                "Show",
                view! {
                    {rbtn_switch("Comments", ICON_COMMENTS, comments_shown, move |_| toggle_comments())}
                },
            )}
            {group(
                "New",
                view! {
                    {rbtn("New comment", ICON_NEW_COMMENT, move |_| new_comment())}
                },
            )}
            {group(
                "Proofing",
                view! {
                    {rbtn_switch("Spell check", ICON_SPELL_CHECK, spell_check, move |_| toggle_spell_check())}
                },
            )}
        </div>
    }
    .into_any()
}

#[component]
fn PageDom() -> impl IntoView {
    let page = NodeRef::<leptos::html::Div>::new();
    let margin = NodeRef::<leptos::html::Div>::new();
    let ribbon_vp = RIBBON_VIEWPORT.with(|r| *r);
    let open_input = NodeRef::<leptos::html::Input>::new();
    let open_pick = move |_| {
        if let Some(input) = open_input.get() {
            input.click();
        }
    };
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
            // The comment margin is the page's sibling: laid out once the page is rendered.
            if let Some(m) = margin.get()
                && let Ok(m) = m.dyn_into::<Element>()
            {
                DOM.with(|dom| dom.borrow_mut().margin = Some(m));
            }
            relayout_comments();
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
    // The ribbon's scroll controls follow the active tab's own groups (Home is the wide one).
    // The view's update below builds the new panel and may land after this effect runs, so the
    // measure waits a tick; the window's own resize listener re-measures as well.
    Effect::new(move |_| {
        let _ = active_tab();
        leptos::task::spawn_local(async {
            leptos::task::tick().await;
            refresh_ribbon_wide();
        });
    });
    view! {
        // The chrome must not take the selection away from the page (standard editor trick).
        <header on:mousedown=chrome_mousedown>
            // Row 1 — the document tab: the open file's name, above the ribbon.
            <div class="doctabs">
                <div class="doc-tab" title=doc_name>
                    {svg_icon(ICON_DOC)}
                    <span>{move || doc_name()}</span>
                </div>
            </div>
            // Row 2 — ribbon tabs, with the document-level quick commands at the right end.
            <div class="tabstrip">
                <div class="tabs" role="tablist">
                    {ribbon_tab(Tab::File, "File")}
                    {ribbon_tab(Tab::Home, "Home")}
                    {ribbon_tab(Tab::Insert, "Insert")}
                    {ribbon_tab(Tab::Layout, "Layout")}
                    {ribbon_tab(Tab::Review, "Review")}
                    {ribbon_tab(Tab::View, "View")}
                </div>
                <div class="quick">
                    {rbtn("Undo", ICON_UNDO, move |_| history(false))}
                    {rbtn("Redo", ICON_REDO, move |_| history(true))}
                    {rbtn("Save", ICON_SAVE, move |_| { save_async(); })}
                </div>
            </div>
            // Row 3 — the ribbon content: the active tab's groups, in a viewport that scrolls
            // sideways when the window is narrower than the groups (the side-by-side demo's
            // 640 px frame). A scroll control at each end turns the viewport by a page; they
            // sit outside the clipped content so they never scroll away, and show only while
            // the groups are wider than the row. A tab that showed nothing would not exist.
            <div class="ribbon-row" class:wide=move || ribbon_wide()>
                {ribbon_scroll("Scroll ribbon left", ICON_CHEVRON_LEFT, -1.0)}
                <div class="ribbon" node_ref=ribbon_vp>
                    {move || match active_tab() {
                    Tab::File => {
                        view! {
                            <div class="panel file" id="panel-file" role="tabpanel" aria-label="File">
                                {rbtn("Save", ICON_SAVE, move |_| { save_async(); })}
                                {rbtn("Open", ICON_OPEN, open_pick)}
                                {hidden_file_input(open_input, ".docx", open_file_chosen)}
                            </div>
                        }
                            .into_any()
                    }
                    Tab::Home => {
                        let palette_btn = NodeRef::<leptos::html::Button>::new();
                        view! {
                            <div class="panel" id="panel-home" role="tabpanel" aria-label="Home">
                                {group(
                                    "Clipboard",
                                    view! {
                                        {rbtn("Cut", ICON_CUT, move |_| copy_selection(true))}
                                        {rbtn("Copy", ICON_COPY, move |_| copy_selection(false))}
                                        {rbtn("Paste", ICON_PASTE, move |_| paste_clipboard())}
                                    },
                                )}
                                {group(
                                    "Font",
                                    view! {
                                        {font_boxes()}
                                        {color_button()}
                                        {palette_arrow(palette_btn)}
                                        {rbtn_toggle(
                                            "Bold",
                                            ICON_BOLD,
                                            || caret_fmt().bold,
                                            move |_| {
                                                toggle_format(|r| r.bold, |b| RunAttrs { bold: Some(b), ..Default::default() })
                                            },
                                        )}
                                        {rbtn_toggle(
                                            "Italic",
                                            ICON_ITALIC,
                                            || caret_fmt().italic,
                                            move |_| {
                                                toggle_format(|r| r.italic, |i| RunAttrs { italic: Some(i), ..Default::default() })
                                            },
                                        )}
                                        {rbtn_toggle(
                                            "Underline",
                                            ICON_UNDERLINE,
                                            || caret_fmt().underline,
                                            move |_| {
                                                toggle_format(
                                                    |r| r.underline.is_some(),
                                                    |u| {
                                                        RunAttrs {
                                                            underline: u.then_some(wo_ooxml::model::UnderlineType::Single),
                                                            ..Default::default()
                                                        }
                                                    },
                                                )
                                            },
                                        )}
                                        {rbtn_toggle(
                                            "Strikethrough",
                                            ICON_STRIKE,
                                            || caret_fmt().strike,
                                            move |_| {
                                                toggle_format(
                                                    |r| r.strikethrough,
                                                    |s| RunAttrs { strikethrough: Some(s), ..Default::default() },
                                                )
                                            },
                                        )}
                                        {color_palette()}
                                    },
                                )}
                                {group(
                                    "Paragraph",
                                    view! {
                                        {rbtn_toggle_icon("Align left", ICON_ALIGN_LEFT, || caret_fmt().align == TextAlignment::Left, move |_| set_alignment(TextAlignment::Left))}
                                        {rbtn_toggle_icon("Align centre", ICON_ALIGN_CENTER, || caret_fmt().align == TextAlignment::Center, move |_| set_alignment(TextAlignment::Center))}
                                        {rbtn_toggle_icon("Align right", ICON_ALIGN_RIGHT, || caret_fmt().align == TextAlignment::Right, move |_| set_alignment(TextAlignment::Right))}
                                        {rbtn_toggle_icon("Justify", ICON_ALIGN_JUSTIFY, || caret_fmt().align == TextAlignment::Both, move |_| set_alignment(TextAlignment::Both))}
                                        // Bullets, Numbering and the indents as icons, as Word's ribbon
                                        // shows the whole Paragraph group (the name is the tooltip): the row
                                        // must still hold the Styles gallery at 1280 px.
                                        {rbtn_toggle_icon("Bullets", ICON_BULLETS, || caret_fmt().bullet, move |_| set_list(ListKind::Bullet))}
                                        {rbtn_toggle_icon("Numbering", ICON_NUMBERING, || caret_fmt().number, move |_| set_list(ListKind::Number))}
                                        {rbtn_icon("No list", ICON_NO_LIST, move |_| list_off())}
                                        {rbtn_icon("Increase indent", ICON_INDENT_INCREASE, move |_| indent(1))}
                                        {rbtn_icon("Decrease indent", ICON_INDENT_DECREASE, move |_| indent(-1))}
                                    },
                                )}
                                {group("Styles", styles_gallery())}
                            </div>
                        }
                            .into_any()
                    }
                    Tab::Insert => {
                        let table_btn = NodeRef::<leptos::html::Button>::new();
                        let picture_input = NodeRef::<leptos::html::Input>::new();
                        view! {
                            <div class="panel" id="panel-insert" role="tabpanel" aria-label="Insert">
                                {group(
                                    "Tables",
                                    view! {
                                        {table_button(table_btn)}
                                        {table_picker()}
                                    },
                                )}
                                {group(
                                    "Illustrations",
                                    view! {
                                        {rbtn("Picture", ICON_PICTURE, move |_| picture_pick(picture_input))}
                                        {hidden_file_input(picture_input, "image/*", picture_chosen)}
                                    },
                                )}
                                {group(
                                    "Links",
                                    view! {
                                        {rbtn("Link", ICON_LINK, move |_| open_link_dialog())}
                                    },
                                )}
                                {group(
                                    "Pages",
                                    view! {
                                        {rbtn("Page break", ICON_PAGE_BREAK, move |_| insert_page_break())}
                                    },
                                )}
                            </div>
                        }
                        .into_any()
                    }
                    Tab::Layout => {
                        view! {
                            <div class="panel" id="panel-layout" role="tabpanel" aria-label="Layout">
                                {group(
                                    "Margins",
                                    view! {
                                        {rbtn_toggle(
                                            "Normal",
                                            ICON_MARGIN_NORMAL,
                                            || MarginPreset::of(&page_setup()) == Some(MarginPreset::Normal),
                                            move |_| set_page_layout(PageSetup::Margins(MarginPreset::Normal)),
                                        )}
                                        {rbtn_toggle(
                                            "Wide",
                                            ICON_MARGIN_WIDE,
                                            || MarginPreset::of(&page_setup()) == Some(MarginPreset::Wide),
                                            move |_| set_page_layout(PageSetup::Margins(MarginPreset::Wide)),
                                        )}
                                    },
                                )}
                                {group(
                                    "Orientation",
                                    view! {
                                        {rbtn_toggle(
                                            "Portrait",
                                            ICON_PORTRAIT,
                                            || Orientation::of(&page_setup()) == Orientation::Portrait,
                                            move |_| set_page_layout(PageSetup::Orientation(Orientation::Portrait)),
                                        )}
                                        {rbtn_toggle(
                                            "Landscape",
                                            ICON_LANDSCAPE,
                                            || Orientation::of(&page_setup()) == Orientation::Landscape,
                                            move |_| set_page_layout(PageSetup::Orientation(Orientation::Landscape)),
                                        )}
                                    },
                                )}
                                {group(
                                    "Size",
                                    view! {
                                        {rbtn_toggle(
                                            "A4",
                                            ICON_A4,
                                            || PaperSize::of(&page_setup()) == Some(PaperSize::A4),
                                            move |_| set_page_layout(PageSetup::Size(PaperSize::A4)),
                                        )}
                                        {rbtn_toggle(
                                            "Letter",
                                            ICON_LETTER,
                                            || PaperSize::of(&page_setup()) == Some(PaperSize::Letter),
                                            move |_| set_page_layout(PageSetup::Size(PaperSize::Letter)),
                                        )}
                                    },
                                )}
                            </div>
                        }
                        .into_any()
                    }
                    Tab::Review => review_panel(),
                    Tab::View => {
                        view! {
                            <div class="panel" id="panel-view" role="tabpanel" aria-label="View">
                                {group(
                                    "Zoom",
                                    view! {
                                        {rbtn_icon("Zoom out", ICON_ZOOM_OUT, move |_| zoom_step(-10))}
                                        {zoom_slider()}
                                        {rbtn_icon("Zoom in", ICON_ZOOM_IN, move |_| zoom_step(10))}
                                    },
                                )}
                            </div>
                        }
                            .into_any()
                    }
                }}
                </div>
                {ribbon_scroll("Scroll ribbon right", ICON_CHEVRON_RIGHT, 1.0)}
            </div>
        </header>
        <div id="pages">
            // THE page: a contenteditable div. `on:beforeinput` is the editing path; the
            // browser's own mutation is always cancelled (`prevent_default` in the handler).
            // The zoom control scales it (style: zoom), as in every office window. The
            // browser's spell marking follows Review › Spell check.
            <div
                class="page"
                contenteditable="true"
                spellcheck=move || spell_check().to_string()
                style:zoom=move || format!("{}%", zoom_pct())
                node_ref=page
            ></div>
            // The comment margin beside the page (outside the editable page, so its text is
            // never document text): one card per comment, built by Rust from the model.
            <div
                class="comments-margin"
                id="comments-margin"
                aria-label="Comments"
                class:hidden=move || !comments_shown()
                node_ref=margin
            ></div>
        </div>
        // The status bar: what the document is now — its word count — and the zoom control.
        <div id="statusbar" on:mousedown=chrome_mousedown>
            <span id="status">{move || status()}</span>
            <span class="spacer"></span>
            <span id="word-count">{move || format!("{} words", words())}</span>
            <span class="vsep"></span>
            <div class="zoomctl">
                <button aria-label="Zoom out" title="Zoom out" on:click=move |_| zoom_step(-10)>
                    {svg_icon(ICON_ZOOM_OUT)}
                </button>
                <span id="zoom-value">{move || format!("{} %", zoom_pct())}</span>
                <button aria-label="Zoom in" title="Zoom in" on:click=move |_| zoom_step(10)>
                    {svg_icon(ICON_ZOOM_IN)}
                </button>
            </div>
        </div>
        // The Find and Replace dialog (Ctrl+H): a floating window over the page, closed by
        // default (`.closed` = display:none).
        {find_dialog()}
        // The New comment box (Review › New comment), closed by default.
        {comment_editor()}
        // The Insert › Link dialog, closed by default.
        {link_dialog()}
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
    init_signals();
    // `?doc=<url>` loads a document by URL — a plain file, or a document in the document store
    // (`…/api/documents/<id>/contents`, which Save writes back to); otherwise the embedded
    // fixture. `?token=` is the store's bearer token.
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    // A link a person followed percent-encodes the path (`?doc=` + encodeURIComponent('/demo/
    // files/letter.docx')): decode the `doc` value before naming or fetching it — the document
    // tab reads the real file name, and the fetch resolves the real path. `token` stays plain.
    let doc_url = query_param(&query, "doc").map(decode_pct);
    AUTH_TOKEN.with(|t| *t.borrow_mut() = query_param(&query, "token").map(str::to_string));
    DOC_STORE_URL.with(|s| {
        *s.borrow_mut() = doc_url
            .as_deref()
            .filter(|u| store_doc_id(u).is_some())
            .map(str::to_string)
    });
    // The document tab shows what actually opened: the ?doc= document's name, or the embedded
    // fixture's name when the editor boots without a document.
    let name = doc_url
        .as_deref()
        .map(doc_url_name)
        .unwrap_or_else(|| "rich-fixture.docx".to_string());
    DOC_NAME.with(|d| d.set(name));
    let token = AUTH_TOKEN.with(|t| t.borrow().clone());
    match doc_url {
        Some(url) => {
            let url = url.to_string();
            wasm_bindgen_futures::spawn_local(async move {
                match fetch_bytes(&url, token.as_deref()).await {
                    Ok(bytes) => {
                        if let Err(e) = open_docx(&bytes) {
                            set_status(format!(
                                "load failed: {}",
                                e.as_string().unwrap_or_default()
                            ));
                        }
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

/// The bytes behind `url` — a document the store serves, with the page's bearer token when it
/// has one. A store that answers with an error is reported, not opened as garbage.
async fn fetch_bytes(url: &str, token: Option<&str>) -> Result<Vec<u8>, JsValue> {
    let resp = fetch(url, "GET", None, token).await?;
    if !resp.ok() {
        return Err(JsValue::from_str(&format!(
            "load failed: the document store answered HTTP {}",
            resp.status()
        )));
    }
    let buf = wasm_bindgen_futures::JsFuture::from(resp.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

#[cfg(test)]
mod tests {
    use super::{decode_pct, doc_url_name, image_size, query_param, store_doc_id, with_docx};

    #[test]
    fn a_store_contents_url_names_its_document() {
        let store = "http://127.0.0.1:8086/api/documents/letter.docx/contents";
        assert_eq!(store_doc_id(store), Some("letter.docx"));
        assert_eq!(doc_url_name(store), "letter.docx");
        // The query string and a fragment are not part of the path; a trailing slash is tolerated.
        assert_eq!(
            store_doc_id(&format!("{store}?token=abc")),
            Some("letter.docx")
        );
        assert_eq!(store_doc_id(&format!("{store}/#x")), Some("letter.docx"));
        // An id without the extension still names a .docx.
        let bare = "https://docs.example.com/api/documents/3f9c/contents";
        assert_eq!(store_doc_id(bare), Some("3f9c"));
        assert_eq!(doc_url_name(bare), "3f9c.docx");
    }

    #[test]
    fn a_plain_file_url_is_not_a_store_document() {
        for url in [
            "letter.docx",
            "http://127.0.0.1:8086/letter.docx",
            // The document's metadata, not its contents.
            "http://127.0.0.1:8086/api/documents/letter.docx",
            // Another contract: the WOPI host's files.
            "http://127.0.0.1:8086/wopi/files/f/contents",
            "http://127.0.0.1:8086/files/letter.docx/contents",
            // No document id.
            "http://127.0.0.1:8086/api/documents//contents",
            "http://127.0.0.1:8086/api/documents/letter.docx/contents.xml",
        ] {
            assert_eq!(store_doc_id(url), None, "{url}");
        }
        assert_eq!(
            doc_url_name("http://127.0.0.1:8086/docs/letter.docx"),
            "letter.docx"
        );
        assert_eq!(with_docx("notes"), "notes.docx");
        assert_eq!(with_docx("letter.docx"), "letter.docx");
    }

    #[test]
    fn query_values_are_read_by_key() {
        let q = "?doc=http://h/api/documents/a.docx/contents&token=t0k&empty";
        assert_eq!(
            query_param(q, "doc"),
            Some("http://h/api/documents/a.docx/contents")
        );
        assert_eq!(query_param(q, "token"), Some("t0k"));
        // A key without a value, an empty value and a missing key read as absent; `doc` never
        // matches `doc_id`.
        assert_eq!(query_param(q, "empty"), None);
        assert_eq!(query_param(q, "missing"), None);
        assert_eq!(query_param("?doc_id=x&token=", "doc"), None);
        assert_eq!(query_param("?token=", "token"), None);
        assert_eq!(query_param("doc=a.docx", "doc"), Some("a.docx"));
    }

    #[test]
    fn a_percent_encoded_doc_value_names_the_real_file() {
        // The demo comparison page sends `?doc=` + encodeURIComponent('/demo/files/letter.docx').
        // The tab must read the file's name, not the escapes — the value is decoded before
        // doc_url_name names it.
        let doc = query_param("?doc=%2Fletter.docx", "doc").map(decode_pct);
        assert_eq!(doc.as_deref(), Some("/letter.docx"));
        assert_eq!(
            doc.as_deref().map(doc_url_name).as_deref(),
            Some("letter.docx")
        );
        // The decoded value is what the editor fetches: a plain root-relative path, escapes
        // gone, so the request resolves against the page's origin like any other file URL.
        assert!(!doc.as_deref().unwrap_or_default().contains('%'));
        // Decoded before store_doc_id too, so a percent-encoded contents URL still names its
        // document id (Save writes back to the right document).
        let store = query_param(
            "?doc=http%3A%2F%2F127.0.0.1%3A8086%2Fapi%2Fdocuments%2Fletter.docx%2Fcontents",
            "doc",
        )
        .map(decode_pct);
        assert_eq!(store.as_deref().and_then(store_doc_id), Some("letter.docx"));
        // `token` is a machine value: it is never decoded.
        assert_eq!(query_param("?token=a%2Fb", "token"), Some("a%2Fb"));
        // Plain values and broken escapes survive byte for byte.
        assert_eq!(decode_pct("letter.docx"), "letter.docx");
        assert_eq!(decode_pct("a%20b"), "a b");
        assert_eq!(decode_pct("%2letter.docx"), "%2letter.docx");
        assert_eq!(decode_pct("%zz"), "%zz");
        assert_eq!(decode_pct("100%"), "100%");
    }

    #[test]
    fn a_png_reports_its_ihdr_size() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&120u32.to_be_bytes());
        png.extend_from_slice(&80u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        assert_eq!(image_size(&png), Some((120, 80)));
        // Truncated before the height: no size.
        assert_eq!(image_size(&png[..20]), None);
        // Not an IHDR where it must be.
        let mut other = png.clone();
        other[12] = b'X';
        assert_eq!(image_size(&other), None);
    }

    #[test]
    fn a_jpeg_reports_its_sof_size() {
        // SOI, an APP0 segment (length 6), then SOF0: length 15, precision 8, height 60, width 40.
        let jpeg = [
            0xff, 0xd8, // SOI
            0xff, 0xe0, 0x00, 0x06, b'J', b'F', b'I', b'F', // APP0 "JFIF"
            0xff, 0xc0, 0x00, 0x0f, 0x08, 0x00, 0x3c, 0x00, 0x28, // SOF0: 60 high, 40 wide
            0x01, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xd9,
        ];
        assert_eq!(image_size(&jpeg), Some((40, 60)));
        // A DHT (C4) is not a SOF marker: the scan goes on to the SOF2 (C2) after it.
        let with_table = [
            0xff, 0xd8, // SOI
            0xff, 0xc4, 0x00, 0x04, 0x00, 0x00, // DHT (not a SOF), length 4
            0xff, 0xc2, 0x00, 0x0f, 0x08, 0x00, 0x64, 0x00, 0xc8, // SOF2: 100 high, 200 wide
        ];
        assert_eq!(image_size(&with_table), Some((200, 100)));
        // Truncated inside the table segment: no size.
        assert_eq!(
            image_size(&[0xff, 0xd8, 0xff, 0xc4, 0x00, 0x04, 0x00, 0x00]),
            None
        );
    }

    #[test]
    fn gif_and_bmp_report_their_size_and_other_bytes_none() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&30u16.to_le_bytes());
        gif.extend_from_slice(&20u16.to_le_bytes());
        gif.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(image_size(&gif), Some((30, 20)));
        let mut bmp = b"BM".to_vec();
        bmp.extend_from_slice(&[0; 16]);
        bmp.extend_from_slice(&50i32.to_le_bytes());
        bmp.extend_from_slice(&(-40i32).to_le_bytes()); // top-down
        bmp.extend_from_slice(&[0; 4]);
        assert_eq!(image_size(&bmp), Some((50, 40)));
        assert_eq!(image_size(b"not a picture at all, really not one"), None);
        assert_eq!(image_size(&[]), None);
    }
}

/// The Find and Replace machinery, driven natively on the model: the search's document walk
/// (body blocks, then a table's cells' paragraphs) and the one-history-entry group a Replace
/// all records — one Ctrl+Z takes every replacement back.
#[cfg(test)]
mod find_replace_tests {
    use super::*;
    use wo_ooxml::model::{DocxRun, DocxTable, DocxTableCell, DocxTableRow};

    /// A body of `paras` plus one table whose single cell holds `cell` — the shape the
    /// search walks (body blocks in order, then the cell's paragraphs through their
    /// `InCell` target).
    fn body(paras: &[&str], cell: &str) -> DocxBody {
        let mut b = DocxBody::new();
        for p in paras {
            b.blocks.push(DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: p.to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }));
        }
        b.blocks.push(DocxBlock::Table(DocxTable {
            rows: vec![DocxTableRow {
                cells: vec![DocxTableCell {
                    paragraphs: vec![DocxParagraph {
                        runs: vec![DocxRun {
                            text: cell.to_string(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                height: None,
                is_header: false,
            }],
            ..Default::default()
        }));
        b
    }

    #[test]
    fn find_walks_body_and_table_cells_in_document_order() {
        BODY.with(|b| *b.borrow_mut() = body(&["one DOCX two", "plain"], "cell DOCX"));
        let hits = find_hits("docx"); // the search folds ASCII case
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].target, Target::Body(0));
        assert_eq!((hits[0].start, hits[0].end), (4, 8));
        assert_eq!(
            hits[1].target,
            Target::Cell {
                table: 2,
                row: 0,
                cell: 0,
                para: 0
            }
        );
        assert_eq!((hits[1].start, hits[1].end), (5, 9));
        assert_eq!(text_between(hits[1].target, 5, 9), "DOCX");
        // A hit must look like one, and a lookalike range must not pass for another needle.
        assert!(is_hit_text(hits[0].target, 4, 8, "docx"));
        assert!(!is_hit_text(hits[0].target, 4, 8, "DOCS"));
        assert!(!is_hit_text(hits[0].target, 4, 7, "docx"));
        // Nothing to find → no hits, and an empty needle never searches.
        assert!(find_hits("nowhere in this document").is_empty());
        assert!(find_hits("").is_empty());
    }

    #[test]
    fn a_replace_all_is_one_undo_step() {
        BODY.with(|b| *b.borrow_mut() = body(&["DOCX one DOCX"], "DOCX cell"));
        // The Replace-all path, exactly as `replace_all` runs it: last hit first, every
        // replacement's delete + insert inverses collected — in application order — into
        // ONE history entry.
        let hits = find_hits("DOCX");
        assert_eq!(hits.len(), 3);
        let mut inverses = Vec::new();
        for hit in hits.iter().rev() {
            apply_replace_span(hit.target, hit.start, hit.end, "WDGX", &mut inverses)
                .expect("every replacement lands");
        }
        record_many(inverses, None);
        assert_eq!(find_hits("docx").len(), 0);
        assert_eq!(find_hits("WDGX").len(), 3);
        // ONE Ctrl+Z takes all of it back — in the body and in the table cell alike.
        history(false);
        assert!(find_hits("WDGX").is_empty());
        assert_eq!(find_hits("docx").len(), 3);
        UNDO.with(|u| assert!(u.borrow().is_empty()));
        REDO.with(|r| assert_eq!(r.borrow().len(), 1));
        // …and redo puts them all back, still as one step.
        history(true);
        assert_eq!(find_hits("WDGX").len(), 3);
        // Two more undos were never recorded: the redo step undoes whole, the next is a no-op.
        history(false);
        history(false);
        assert_eq!(find_hits("docx").len(), 3);
    }

    #[test]
    fn a_single_replace_is_one_undo_step_of_delete_and_insert() {
        BODY.with(|b| *b.borrow_mut() = body(&["alpha beta"], "untouched"));
        // Delete the word, insert its replacement — the ops `replace_once` applies.
        let mut inverses = Vec::new();
        apply_replace_span(Target::Body(0), 6, 10, "gamma", &mut inverses).expect("lands");
        assert_eq!(inverses.len(), 2); // the delete's inverse and the insert's
        record_many(inverses, None);
        assert_eq!(paragraph_text(Target::Body(0)), "alpha gamma");
        assert_eq!(
            paragraph_text(Target::Cell {
                table: 1,
                row: 0,
                cell: 0,
                para: 0
            }),
            "untouched"
        );
        history(false);
        assert_eq!(paragraph_text(Target::Body(0)), "alpha beta");
    }
}

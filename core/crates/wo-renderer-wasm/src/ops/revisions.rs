//! Revisions — engine ops of the revisions family (`crate::ops`).
//!
//! Scope: tracked changes. [`toggle-track-changes`] flips `DocxBody.settings.track_changes`
//! (`w:trackRevisions`, round-trips through word/settings.xml); while it is on, the typing
//! paths in `lib.rs` mark instead of executing: a typed char / pasted range gets an
//! `Insertion` span ([`RevisionMarker`] Start/End marker runs — `w:ins`), a deleted char or
//! selection gets a `Deletion` span (`w:del`, the text STAYS in the model — accept applies the
//! removal, reject keeps the text), and a paragraph boundary that a Backspace-at-start /
//! Delete-at-end / Enter kills or creates gets [`DocxParagraphProperties::paragraph_mark_revision`].
//! Adjacent same-kind spans splice into one, as Word merges consecutive edits. `accept` /
//! `reject` resolve a span: accept keeps an insertion and applies a deletion, reject is the
//! mirror; `value` names a revision id, blank means the change at the caret (a selection
//! overlaps it). `next-change` / `previous-change` move the caret to the next revision start
//! (text spans; paragraph-mark revisions are resolved by the accept/reject ops but not
//! navigated — `ponytail:` add mark navigation if a real document needs it). Never edit
//! `lib.rs` beyond the prewired hooks — call its `pub(crate)` helpers through [`OpCtx`];
//! `lib.rs` stores the body, clears a consumed selection and re-lays out after you return.
//! Contract: a missing value, a bare caret or an unknown id is an `Err` whose text does NOT
//! start with the op name; unit tests live in `revisions_tests`.
use super::OpCtx;
use crate::{flat_paragraphs, paragraph_at_mut, split_run_at, BlockPath, CursorPos};
use wo_ooxml::model::{
    DocxBody, DocxParagraph, DocxRevision, DocxRun, RevisionKind, RevisionMarker,
};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "toggle-track-changes",
    "accept-change",
    "reject-change",
    "accept-all-changes",
    "reject-all-changes",
    "next-change",
    "previous-change",
];

/// The author a new revision carries (the comments family's `DEFAULT_AUTHOR`).
pub const AUTHOR: &str = "Current User";

/// Is change tracking on?
pub(crate) fn tracking(body: &DocxBody) -> bool {
    body.settings
        .as_ref()
        .and_then(|s| s.track_changes)
        .unwrap_or(false)
}

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "toggle-track-changes" => toggle(ctx),
        "accept-change" => resolve(ctx, value.trim(), true, false),
        "reject-change" => resolve(ctx, value.trim(), false, false),
        "accept-all-changes" => resolve(ctx, "", true, true),
        "reject-all-changes" => resolve(ctx, "", false, true),
        "next-change" => goto(ctx, true),
        "previous-change" => goto(ctx, false),
        _ => Err(format!("unknown op for the revisions family: `{op}`")),
    }
}

/// Flip `w:trackRevisions`. The typed field must win at serialize time, so the verbatim
/// settings XML (which the serializer prefers when present) is dropped with the flip.
fn toggle(ctx: &mut OpCtx) -> Result<(), String> {
    let on = !tracking(ctx.body);
    let settings = ctx.body.settings.get_or_insert_with(Default::default);
    settings.track_changes = Some(on);
    settings.raw_xml = None;
    Ok(())
}

/// Resolve changes: accept or reject, one (the id in `value`, or the one at the caret) or all.
fn resolve(ctx: &mut OpCtx, value: &str, accept: bool, all: bool) -> Result<(), String> {
    let spans = walk_spans(ctx.body);
    let marks = para_marks(ctx.body);
    if spans.is_empty() && marks.is_empty() {
        return Err("there are no tracked changes".into());
    }
    if all {
        resolve_all(ctx.body, accept);
        return Ok(());
    }
    // By id: a span or a paragraph mark whose revision carries it.
    if !value.is_empty() {
        if let Some(span) = spans.iter().find(|s| s.rev.id.as_deref() == Some(value)) {
            let span = span.clone();
            resolve_span(ctx.body, &span, accept);
            return Ok(());
        }
        if let Some((pi, _)) = marks.iter().find(|(_, r)| r.id.as_deref() == Some(value)) {
            resolve_mark(ctx.body, *pi, accept);
            return Ok(());
        }
        return Err(format!("there is no change `{value}`"));
    }
    // At the caret (a selection overlaps it).
    let (sp, sc, ep, ec) = ctx
        .ranged
        .map(|a| crate::selection_bounds(a, ctx.cursor))
        .unwrap_or((
            ctx.cursor.para,
            ctx.cursor.char_idx,
            ctx.cursor.para,
            ctx.cursor.char_idx,
        ));
    if let Some(span) = spans.iter().find(|s| s.overlaps(sp, sc, ep, ec)) {
        let span = span.clone();
        resolve_span(ctx.body, &span, accept);
        return Ok(());
    }
    // A paragraph-mark change sits at the caret when the caret is at that paragraph's end.
    if let Some(&(pi, _)) = marks
        .iter()
        .find(|&&(pi, _)| pi == ctx.cursor.para && para_len(ctx.body, pi) == ctx.cursor.char_idx)
    {
        resolve_mark(ctx.body, pi, accept);
        return Ok(());
    }
    Err("there is no change at the caret".into())
}

/// Every change, applied in reverse document order (earlier positions stay valid).
fn resolve_all(body: &mut DocxBody, accept: bool) {
    while let Some(span) = walk_spans(body).into_iter().next() {
        resolve_span(body, &span, accept);
    }
    for pi in (0..flat_paragraphs(body).len()).rev() {
        if para_marks(body).iter().any(|&(p, _)| p == pi) {
            resolve_mark(body, pi, accept);
        }
    }
}

/// Move the caret to the next (or previous) revision start.
fn goto(ctx: &mut OpCtx, forward: bool) -> Result<(), String> {
    let spans = walk_spans(ctx.body);
    if spans.is_empty() {
        return Err("there are no tracked changes".into());
    }
    let caret = (ctx.cursor.para, ctx.cursor.char_idx);
    let target = if forward {
        spans.iter().find(|s| s.start > caret)
    } else {
        spans.iter().rev().find(|s| s.start < caret)
    };
    let Some(span) = target else {
        return Err(if forward {
            "there is no further change".into()
        } else {
            "there is no previous change".into()
        });
    };
    let (pi, ch) = span.start;
    crate::set_cursor(
        ctx.doc_handle,
        cursor_pos_at(ctx.doc_handle, ctx.body, pi, ch),
    );
    crate::clear_anchor(ctx.doc_handle);
    Ok(())
}

// ── The tracked-editing hooks `lib.rs` calls (typing while tracking is on) ──────────────

/// A selection deleted while tracking: the text is marked deleted, not removed (paragraph
/// boundaries inside the range get a deleted paragraph mark). Returns the collapsed caret
/// (the selection start) — or `None` when tracking is off / there is no selection, and the
/// caller's normal delete path runs.
pub(crate) fn tracked_selection_delete(doc_handle: u32, body: &mut DocxBody) -> Option<CursorPos> {
    if !tracking(body) || !crate::selection_active(doc_handle) {
        return None;
    }
    let cursor = crate::get_cursor(doc_handle);
    let anchor = crate::get_anchor(doc_handle)?;
    let (sp, sc, ep, ec) = crate::selection_bounds(anchor, cursor);
    let flat = flat_paragraphs(body);
    let last = ep.min(flat.len().saturating_sub(1));
    for pi in sp..=last {
        let (cs, ce) = if pi == sp && pi == last {
            (sc, ec)
        } else if pi == sp {
            (sc, usize::MAX)
        } else if pi == last {
            (0, ec)
        } else {
            (0, usize::MAX)
        };
        mark_range(body, pi, cs, ce, RevisionKind::Deletion);
        // The boundary `pi|pi+1` is inside the selection for every pi < last; the last one
        // only when the selection reaches the paragraph's end.
        if pi < last || (pi == last && ec >= para_len(body, pi)) {
            mark_paragraph(body, pi, RevisionKind::Deletion);
        }
    }
    crate::clear_anchor(doc_handle);
    Some(CursorPos {
        para: sp,
        char_idx: sc,
        ..cursor
    })
}

/// A char deleted while tracking: `[range]` is marked deleted instead of removed. `None`
/// when tracking is off (the caller's normal delete runs); `Some(caret)` — the caret after
/// the tracked delete: unchanged (the text was live and is now marked), or JUMPED past a
/// deletion span the range is already inside (Word walks over struck-through text instead
/// of re-deleting it — `forward` picks the jump side: the Delete key jumps right).
pub(crate) fn tracked_char_delete(
    body: &mut DocxBody,
    path: Option<BlockPath>,
    range: (usize, usize),
    caret: CursorPos,
    forward: bool,
) -> Option<CursorPos> {
    if !tracking(body) {
        return None;
    }
    let flat = flat_paragraphs(body);
    let Some(pi) = flat_index(&flat, path) else {
        return Some(caret);
    };
    if let Some(span) = covering_span(body, pi, range.0, range.1, RevisionKind::Deletion) {
        let (jp, jc) = if forward { span.end } else { span.start };
        return Some(CursorPos {
            para: jp,
            char_idx: jc,
            ..caret
        });
    }
    mark_range(body, pi, range.0, range.1, RevisionKind::Deletion);
    Some(caret)
}

/// A paragraph boundary deleted while tracking (Backspace at a paragraph start deletes the
/// PREVIOUS paragraph's end mark; Delete at a paragraph end deletes the paragraph's own).
/// `false` when tracking is off. `at_start` = the Backspace form.
pub(crate) fn tracked_para_mark_delete(
    body: &mut DocxBody,
    path: Option<BlockPath>,
    at_start: bool,
) -> bool {
    if !tracking(body) {
        return false;
    }
    let flat = flat_paragraphs(body);
    let Some(pi) = flat_index(&flat, path) else {
        return true;
    };
    let target = if at_start {
        pi.checked_sub(1)
    } else {
        Some(pi)
    };
    if let Some(t) = target {
        // A mark between a paragraph and a table (or two cells) has no paragraph to merge
        // with on accept — the flag is skipped rather than lied about.
        if same_container(flat.get(pi), flat.get(t)) {
            mark_paragraph(body, t, RevisionKind::Deletion);
        }
    }
    true
}

/// A char inserted while tracking: `[range]` is wrapped in an insertion span — unless one
/// already covers it (the char went into a run inside an open insertion: Word extends the
/// revision instead of nesting a new one). No-op when tracking is off.
pub(crate) fn tracked_char_insert(
    body: &mut DocxBody,
    path: Option<BlockPath>,
    range: (usize, usize),
) {
    if !tracking(body) {
        return;
    }
    let flat = flat_paragraphs(body);
    if let Some(pi) = flat_index(&flat, path) {
        mark_range(body, pi, range.0, range.1, RevisionKind::Insertion);
    }
}

/// A whole typed/pasted range inserted while tracking: every paragraph slice between the
/// start and end cursors is wrapped in an insertion span. No-op when tracking is off.
pub(crate) fn tracked_text_inserted(body: &mut DocxBody, start: CursorPos, end: CursorPos) {
    if !tracking(body) {
        return;
    }
    for pi in start.para..=end.para.min(flat_paragraphs(body).len().saturating_sub(1)) {
        let len = para_len(body, pi);
        let cs = if pi == start.para { start.char_idx } else { 0 };
        let ce = if pi == end.para { end.char_idx } else { len };
        if cs < ce {
            mark_range(body, pi, cs, ce, RevisionKind::Insertion);
        }
    }
}

/// A paragraph split while tracking (Enter / a newline in pasted text): the first half's end
/// mark is new, so it is marked inserted. No-op when tracking is off.
pub(crate) fn tracked_paragraph_split(body: &mut DocxBody, path: Option<BlockPath>) {
    if !tracking(body) {
        return;
    }
    let flat = flat_paragraphs(body);
    if let Some(pi) = flat_index(&flat, path) {
        mark_paragraph(body, pi, RevisionKind::Insertion);
    }
}

// ── The span machinery ────────────────────────────────────────────────────────────────

/// One revision span, located in flat-paragraph/char space: `[start, end)` per paragraph
/// covered (`paras`), the marker runs to remove, and the revision metadata.
#[derive(Clone, Debug)]
pub(crate) struct Span {
    pub rev: DocxRevision,
    /// First text position `(flat para, char)`.
    pub start: (usize, usize),
    /// Just past the last text position.
    pub end: (usize, usize),
    /// `(flat para, char start, char end)` per paragraph covered.
    pub paras: Vec<(usize, usize, usize)>,
    /// `(flat para, run index)` of the Start markers to remove.
    pub start_runs: Vec<(usize, usize)>,
    /// `(flat para, run index)` of the End markers to remove.
    pub end_runs: Vec<(usize, usize)>,
}

impl Span {
    /// Does the span overlap `[sp, sc]..=[ep, ec]`?
    /// Does the span touch `[sp, sc]..[ep, ec]`? (Closed boundaries: a bare caret at a
    /// span's edge is ON the change, as in Word.)
    fn overlaps(&self, sp: usize, sc: usize, ep: usize, ec: usize) -> bool {
        self.paras.iter().any(|&(pi, cs, ce)| {
            if pi < sp || pi > ep {
                return false;
            }
            let (s, e) = (
                if pi == sp { cs.max(sc) } else { cs },
                if pi == ep { ce.min(ec) } else { ce },
            );
            s <= e
        })
    }
}

/// Every revision span in document order. A Start never closed by an End runs to the end of
/// its paragraph (the parser's tolerance for truncated documents).
pub(crate) fn walk_spans(body: &DocxBody) -> Vec<Span> {
    let flat = flat_paragraphs(body);
    let mut open: Vec<Span> = Vec::new();
    let mut out: Vec<Span> = Vec::new();
    for (pi, &path) in flat.iter().enumerate() {
        let Some(para) = crate::paragraph_at(body, path) else {
            continue;
        };
        let mut pos = 0usize;
        let para_len = para.runs.iter().map(|r| r.text.chars().count()).sum();
        for (ri, run) in para.runs.iter().enumerate() {
            match &run.revision {
                Some(RevisionMarker::Start(rev)) => open.push(Span {
                    rev: rev.clone(),
                    start: (pi, pos),
                    end: (pi, pos),
                    paras: vec![(pi, pos, para_len)],
                    start_runs: vec![(pi, ri)],
                    end_runs: Vec::new(),
                }),
                Some(RevisionMarker::End(kind)) => {
                    if let Some(k) = open.iter().rposition(|s| s.rev.kind == *kind) {
                        let mut span = open.remove(k);
                        span.end = (pi, pos);
                        match span.paras.last_mut() {
                            Some(last) if last.0 == pi => last.2 = pos,
                            _ => span.paras.push((pi, 0, pos)),
                        }
                        span.end_runs.push((pi, ri));
                        out.push(span);
                    }
                }
                _ => {}
            }
            pos += run.text.chars().count();
        }
        // A span still open at the paragraph's end runs on into the next paragraph (and an
        // unclosed one to the end of its last paragraph).
        for span in open.iter_mut() {
            match span.paras.last_mut() {
                Some(last) if last.0 == pi => last.2 = para_len,
                _ => span.paras.push((pi, 0, para_len)),
            }
            span.end = (pi, para_len);
        }
    }
    out.extend(open);
    out.sort_by_key(|s| (s.start, s.end));
    out
}

/// Paragraphs whose end mark is a revision: `(flat index, revision)`.
pub(crate) fn para_marks(body: &DocxBody) -> Vec<(usize, DocxRevision)> {
    flat_paragraphs(body)
        .iter()
        .enumerate()
        .filter_map(|(pi, &path)| {
            crate::paragraph_at(body, path)
                .and_then(|p| p.properties.paragraph_mark_revision.clone())
                .map(|r| (pi, r))
        })
        .collect()
}

/// Resolve one span: remove its markers; accept keeps what an Insertion added and applies
/// what a Deletion removed, reject is the mirror.
fn resolve_span(body: &mut DocxBody, span: &Span, accept: bool) {
    let remove_text = match span.rev.kind {
        RevisionKind::Insertion | RevisionKind::MoveTo => !accept,
        RevisionKind::Deletion | RevisionKind::MoveFrom => accept,
    };
    // Markers first (their run indices are valid now); text positions never shift — the
    // markers are zero-width.
    for &(pi, ri) in span.start_runs.iter().chain(&span.end_runs).rev() {
        if let Some(p) = flat_paragraphs(body)
            .get(pi)
            .and_then(|&p| paragraph_at_mut(body, p))
        {
            if p.runs.get(ri).is_some_and(|r| r.revision.is_some()) {
                p.runs.remove(ri);
            }
        }
    }
    if remove_text {
        let flat = flat_paragraphs(body);
        for &(pi, cs, ce) in span.paras.iter().rev() {
            if let Some(p) = flat.get(pi).and_then(|&p| paragraph_at_mut(body, p)) {
                crate::delete_range_in_para(p, cs, ce);
            }
        }
    }
}

/// Resolve one paragraph-mark revision: a deleted mark merges the paragraph with its next on
/// accept (an inserted one merges on reject — the mirror); the other side just drops the flag.
fn resolve_mark(body: &mut DocxBody, pi: usize, accept: bool) {
    let flat = flat_paragraphs(body);
    let Some(&path) = flat.get(pi) else {
        return;
    };
    let Some(rev) =
        crate::paragraph_at(body, path).and_then(|p| p.properties.paragraph_mark_revision.clone())
    else {
        return;
    };
    let remove_mark = match rev.kind {
        RevisionKind::Insertion | RevisionKind::MoveTo => !accept, // reject an inserted mark
        RevisionKind::Deletion | RevisionKind::MoveFrom => accept, // accept a deleted mark
    };
    if let Some(p) = paragraph_at_mut(body, path) {
        p.properties.paragraph_mark_revision = None;
    }
    if remove_mark {
        merge_with_next(body, pi);
    }
}

/// The runs of the paragraph at `path`, taken (the paragraph keeps none).
fn take_runs(body: &mut DocxBody, path: BlockPath) -> Option<Vec<DocxRun>> {
    paragraph_at_mut(body, path).map(|p| std::mem::take(&mut p.runs))
}

/// Merge paragraph `pi` with the next flat paragraph (extend runs, drop the next block/para).
/// Nothing happens when they live in different containers (paragraph / table / cell).
fn merge_with_next(body: &mut DocxBody, pi: usize) {
    let flat = flat_paragraphs(body);
    let (Some(&a), Some(&b)) = (flat.get(pi), flat.get(pi + 1)) else {
        return;
    };
    if !same_container(flat.get(pi), flat.get(pi + 1)) {
        return;
    }
    let runs = take_runs(body, b);
    if let Some(p) = paragraph_at_mut(body, a) {
        if let Some(runs) = runs {
            let keep: Vec<DocxRun> = runs.into_iter().filter(|r| !r.text.is_empty()).collect();
            p.runs.extend(keep);
        }
        if p.runs.is_empty() {
            p.runs.push(DocxRun::default());
        }
    }
    match b {
        BlockPath::BodyBlock(bi) => {
            body.blocks.remove(bi);
        }
        BlockPath::TableCell {
            table,
            row,
            cell,
            para,
        } => {
            if let Some(cell) = crate::table_at_mut(body, table)
                .and_then(|t| t.rows.get_mut(row))
                .and_then(|r| r.cells.get_mut(cell))
            {
                cell.paragraphs.remove(para);
            }
        }
    }
}

/// The same-kind span that covers `[cs, ce)` of flat paragraph `pi` (nothing when the range
/// sits outside every span of that kind — positions are document-ordered, so the tuple
/// comparison covers multi-paragraph spans too).
fn covering_span(
    body: &DocxBody,
    pi: usize,
    cs: usize,
    ce: usize,
    kind: RevisionKind,
) -> Option<Span> {
    walk_spans(body)
        .into_iter()
        .find(|s| s.rev.kind == kind && s.start <= (pi, cs) && (pi, ce) <= s.end)
}

/// Wrap `[cs, ce)` of flat paragraph `pi` in a revision span, splicing it into an adjacent
/// same-kind span (Word merges consecutive edits into one revision). A range a same-kind
/// span already covers is left alone (the caller's covered check).
fn mark_range(body: &mut DocxBody, pi: usize, cs: usize, ce: usize, kind: RevisionKind) {
    if covering_span(body, pi, cs, ce, kind).is_some() {
        return;
    }
    let rev = DocxRevision {
        kind,
        id: Some(next_id(body).to_string()),
        author: Some(AUTHOR.into()),
        date: Some(now_iso()),
    };
    let flat = flat_paragraphs(body);
    let Some(&path) = flat.get(pi) else {
        return;
    };
    let Some(para) = paragraph_at_mut(body, path) else {
        return;
    };
    // Start with past=true lands it AFTER the zero-width runs at its offset (an existing
    // same-kind End there forms the splice pair); End with past=false lands BEFORE them (an
    // existing same-kind Start there is the other half of the pair).
    put_marker(para, cs, true, RevisionMarker::Start(rev));
    put_marker(para, ce, false, RevisionMarker::End(kind));
    splice_adjacent(para, kind);
}

/// Mark flat paragraph `pi`'s end mark as revised (its existing flag, if any, is replaced —
/// one boundary carries one revision).
fn mark_paragraph(body: &mut DocxBody, pi: usize, kind: RevisionKind) {
    if flat_paragraphs(body)
        .get(pi)
        .and_then(|&p| crate::paragraph_at(body, p))
        .and_then(|p| p.properties.paragraph_mark_revision.as_ref())
        .is_some_and(|r| r.kind == kind)
    {
        return; // already marked the same way
    }
    let id = next_id(body).to_string();
    if let Some(p) = flat_paragraphs(body)
        .get(pi)
        .and_then(|&p| paragraph_at_mut(body, p))
    {
        p.properties.paragraph_mark_revision = Some(DocxRevision {
            kind,
            id: Some(id),
            author: Some(AUTHOR.into()),
            date: Some(now_iso()),
        });
    }
}

/// A fresh revision id: one past the highest any Start marker or paragraph mark knows.
fn next_id(body: &DocxBody) -> u32 {
    let mut max = 0;
    for path in flat_paragraphs(body) {
        if let Some(para) = crate::paragraph_at(body, path) {
            for run in &para.runs {
                if let Some(RevisionMarker::Start(rev)) = &run.revision {
                    if let Some(id) = rev.id.as_deref().and_then(|i| i.parse::<u32>().ok()) {
                        max = max.max(id);
                    }
                }
            }
            if let Some(rev) = &para.properties.paragraph_mark_revision {
                if let Some(id) = rev.id.as_deref().and_then(|i| i.parse::<u32>().ok()) {
                    max = max.max(id);
                }
            }
        }
    }
    max + 1
}

/// Insert a revision marker run at char offset `off` (a `past` boundary lands past the
/// zero-width runs already at the offset, after a Start placed there).
fn put_marker(para: &mut DocxParagraph, off: usize, past: bool, marker: RevisionMarker) {
    let i = split_run_at(para, off, past);
    para.runs.insert(
        i,
        DocxRun {
            revision: Some(marker),
            ..Default::default()
        },
    );
}

/// Splice this span into an adjacent same-kind one: an `End(k)` immediately followed by a
/// `Start(k)` is one revision split in two — drop the inner boundary pair. (A span merges
/// with the one before it — its End precedes our Start — and with the one after it, whose
/// Start follows our End; Word merges consecutive edits the same way.)
fn splice_adjacent(para: &mut DocxParagraph, kind: RevisionKind) {
    let is_end = |r: &DocxRun| matches!(&r.revision, Some(RevisionMarker::End(k)) if *k == kind);
    for i in 0..para.runs.len().saturating_sub(1) {
        if is_end(&para.runs[i]) && is_start_kind(&para.runs[i + 1], kind) {
            para.runs.remove(i);
            para.runs.remove(i);
            // The removal may expose another adjacency (a three-way merge).
            splice_adjacent(para, kind);
            return;
        }
    }
}

/// Is this run a Start marker of `kind`?
fn is_start_kind(run: &DocxRun, kind: RevisionKind) -> bool {
    matches!(&run.revision, Some(RevisionMarker::Start(r)) if r.kind == kind)
}

/// The flat index of `path`, if it is in `flat`.
fn flat_index(flat: &[BlockPath], path: Option<BlockPath>) -> Option<usize> {
    flat.iter().position(|p| Some(*p) == path)
}

/// Do two flat paths live in the same container (same body / same table cell)?
fn same_container(a: Option<&BlockPath>, b: Option<&BlockPath>) -> bool {
    match (a, b) {
        (Some(BlockPath::BodyBlock(_)), Some(BlockPath::BodyBlock(_))) => true,
        (
            Some(BlockPath::TableCell {
                table: t1,
                row: r1,
                cell: c1,
                ..
            }),
            Some(BlockPath::TableCell {
                table: t2,
                row: r2,
                cell: c2,
                ..
            }),
        ) => (t1, r1, c1) == (t2, r2, c2),
        _ => false,
    }
}

/// The text char length of flat paragraph `pi`.
fn para_len(body: &DocxBody, pi: usize) -> usize {
    flat_paragraphs(body)
        .get(pi)
        .and_then(|&p| crate::paragraph_at(body, p))
        .map(|p| p.runs.iter().map(|r| r.text.chars().count()).sum())
        .unwrap_or(0)
}

/// The full `CursorPos` at flat paragraph `pi`, char `ch`, from the cached layout (page, line,
/// x, y — the caret is only right with them). Fallback: the flat position alone.
fn cursor_pos_at(doc_handle: u32, body: &DocxBody, pi: usize, ch: usize) -> CursorPos {
    let flat = flat_paragraphs(body);
    let fallback = CursorPos {
        para: pi,
        char_idx: ch,
        ..Default::default()
    };
    let Some(&path) = flat.get(pi) else {
        return fallback;
    };
    let Ok(store) = crate::LAYOUT_STORE
        .get_or_init(|| std::sync::Mutex::new(Default::default()))
        .lock()
    else {
        return fallback;
    };
    for (page_idx, page) in store.get(&doc_handle).into_iter().flatten().enumerate() {
        for para in &page.paragraphs {
            if para.path != path {
                continue;
            }
            let mut acc = 0usize;
            for (li, line) in para.lines.iter().enumerate() {
                let len = line.chars.len();
                if ch >= acc && ch <= acc + len {
                    return CursorPos {
                        page: page_idx as u32,
                        para: pi,
                        line: li,
                        char_idx: ch,
                        x: line
                            .chars
                            .get(ch - acc)
                            .map(|c| c.x)
                            .unwrap_or(line.x + line.width),
                        y: line.y,
                    };
                }
                acc += len;
            }
        }
    }
    fallback
}

/// Now as an ISO-8601 UTC timestamp (`w:date`).
fn now_iso() -> String {
    #[cfg(target_arch = "wasm32")]
    let secs = (js_sys::Date::now() / 1000.0) as i64;
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    epoch_to_iso(secs)
}

/// Seconds since the epoch as `YYYY-MM-DDTHH:MM:SSZ` (the civil-from-days algorithm).
fn epoch_to_iso(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

#[cfg(test)]
mod revisions_tests {
    //! Unit tests of the revisions family engine ops.

    use super::*;
    use wo_ooxml::model::{DocxBlock, DocxParagraph, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A leaked body whose paragraphs carry the given texts.
    fn body(texts: &[&str]) -> &'static mut DocxBody {
        Box::leak(Box::new(DocxBody {
            blocks: texts
                .iter()
                .map(|t| {
                    DocxBlock::Paragraph(DocxParagraph {
                        runs: vec![DocxRun {
                            text: (*t).into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })
                })
                .collect(),
            ..Default::default()
        }))
    }

    /// The op context over `body`: the caret at `(para, char)`, a selection to `to`.
    fn ctx(
        b: &'static mut DocxBody,
        para: usize,
        char: usize,
        to: Option<usize>,
    ) -> OpCtx<'static> {
        let at = |para: usize, char: usize| CursorPos {
            para,
            char_idx: char,
            ..Default::default()
        };
        OpCtx {
            doc_handle: u32::MAX,
            body: b,
            cursor: at(para, char),
            ranged: to.map(|t| at(para, t)),
        }
    }

    /// The runs of the first paragraph as `text` or `ins:N` / `del:N` markers.
    fn marks(b: &DocxBody, pi: usize) -> Vec<String> {
        let flat = flat_paragraphs(b);
        let para = crate::paragraph_at(b, flat[pi]).unwrap();
        para.runs
            .iter()
            .map(|r| match &r.revision {
                Some(RevisionMarker::Start(rev)) => {
                    format!("{}:{}", rev.kind.as_str(), rev.id.as_deref().unwrap_or("?"))
                }
                Some(RevisionMarker::End(kind)) => format!("/{}", kind.as_str()),
                None => r.text.clone(),
            })
            .collect()
    }

    fn mark_flags(b: &DocxBody) -> Vec<Option<String>> {
        flat_paragraphs(b)
            .iter()
            .map(|&p| {
                crate::paragraph_at(b, p)
                    .unwrap()
                    .properties
                    .paragraph_mark_revision
                    .as_ref()
                    .map(|r| format!("{}:{}", r.kind.as_str(), r.id.as_deref().unwrap_or("?")))
            })
            .collect()
    }

    fn text_of(b: &DocxBody, pi: usize) -> String {
        let flat = flat_paragraphs(b);
        crate::paragraph_at(b, flat[pi])
            .unwrap()
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect()
    }

    #[test]
    fn the_toggle_flips_the_setting_and_only_the_setting() {
        let mut c = ctx(body(&["abc"]), 0, 0, None);
        assert!(!tracking(c.body));
        apply("toggle-track-changes", "", &mut c).expect("on");
        assert_eq!(
            c.body.settings.as_ref().and_then(|s| s.track_changes),
            Some(true)
        );
        apply("toggle-track-changes", "", &mut c).expect("off");
        assert_eq!(
            c.body.settings.as_ref().and_then(|s| s.track_changes),
            Some(false)
        );
        // A raw settings.xml (which the serializer prefers) is dropped with the flip so the
        // typed field serializes.
        c.body.settings.as_mut().unwrap().raw_xml = Some("<w:settings/>".into());
        apply("toggle-track-changes", "", &mut c).expect("on again");
        assert!(c.body.settings.as_ref().unwrap().raw_xml.is_none());
    }

    #[test]
    fn a_tracked_insertion_wraps_and_extends() {
        // The real flow: the char lands in the runs FIRST (insert_char_into_runs), then the
        // range is wrapped.
        let b = body(&["abc"]);
        let mut c = ctx(b, 0, 3, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        let runs = |c: &OpCtx| match &c.body.blocks[0] {
            DocxBlock::Paragraph(p) => p.runs.clone(),
            _ => panic!("paragraph"),
        };
        let path = Some(BlockPath::BodyBlock(0));
        let wrap = |c: &mut OpCtx, r: &mut Vec<DocxRun>, (a, z): (usize, usize)| {
            let _ = r;
            tracked_char_insert(c.body, path, (a, z));
        };
        let _ = wrap;
        // "d" at 3, then "e" at 4: the second char goes into the run INSIDE the span, so the
        // covered check leaves it — ONE span covers "de".
        let mut r = runs(&c);
        crate::insert_char_into_runs(&mut r, 3, 'd');
        set_runs(&mut c, r);
        tracked_char_insert(c.body, path, (3, 4));
        assert_eq!(
            marks(c.body, 0),
            vec!["abc", "ins:1", "d", "/ins"],
            "char 1"
        );
        let mut r = runs(&c);
        crate::insert_char_into_runs(&mut r, 4, 'e');
        set_runs(&mut c, r);
        tracked_char_insert(c.body, path, (4, 5));
        assert_eq!(
            marks(c.body, 0),
            vec!["abc", "ins:1", "de", "/ins"],
            "two chars, ONE span (the covered check extended it)"
        );
        let spans = walk_spans(c.body);
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end), ((0, 3), (0, 5)));
        assert_eq!(spans[0].rev.kind, RevisionKind::Insertion);
        assert_eq!(spans[0].rev.author.as_deref(), Some(AUTHOR));
        // A far-away insertion gets its own span (no second toggle: the same body is
        // already tracking).
        let mut c2 = ctx(c.body, 0, 1, None);
        let mut r = runs(&c2);
        crate::insert_char_into_runs(&mut r, 1, 'Z');
        set_runs(&mut c2, r);
        tracked_char_insert(c2.body, path, (1, 2));
        assert_eq!(
            marks(c2.body, 0),
            vec!["a", "ins:2", "Z", "/ins", "bc", "ins:1", "de", "/ins"]
        );
    }

    /// Replace paragraph 0's runs (the test's stand-in for the typing path).
    fn set_runs(c: &mut OpCtx, r: Vec<DocxRun>) {
        if let Some(p) = paragraph_at_mut(c.body, BlockPath::BodyBlock(0)) {
            p.runs = r;
        }
    }

    #[test]
    fn a_tracked_deletion_marks_instead_of_removing() {
        let b = body(&["abcdef"]);
        let mut c = ctx(b, 0, 4, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        let path = Some(BlockPath::BodyBlock(0));
        let caret = |ch: usize| CursorPos {
            para: 0,
            char_idx: ch,
            ..Default::default()
        };
        // Backspace over "d": marked, caret stays.
        let after = tracked_char_delete(c.body, path, (3, 4), caret(4), false).expect("tracked");
        assert_eq!(after.char_idx, 4);
        assert_eq!(marks(c.body, 0), vec!["abc", "del:1", "d", "/del", "ef"]);
        assert_eq!(text_of(c.body, 0), "abcdef", "the text STAYS");
        // Backspace over it AGAIN: the range is covered — the caret jumps LEFT over the span
        // (Word walks over struck-through text).
        let after = tracked_char_delete(c.body, path, (3, 4), caret(4), false).expect("tracked");
        assert_eq!(after.char_idx, 3, "jumped over the deleted text");
        // A forward delete of the live char LEFT of the span splices: one span covers "cd".
        let after = tracked_char_delete(c.body, path, (2, 3), caret(2), true).expect("tracked");
        assert_eq!(after.char_idx, 2);
        assert_eq!(
            marks(c.body, 0),
            vec!["ab", "del:2", "c", "d", "/del", "ef"],
            "spliced (the Start of the new span, the End of the old one)"
        );
        // Off: the normal delete path runs (None).
        let c2 = ctx(body(&["abcdef"]), 0, 4, None);
        assert!(tracked_char_delete(c2.body, path, (3, 4), caret(4), false).is_none());
    }

    #[test]
    fn a_tracked_selection_delete_marks_text_and_marks() {
        // A tracked selection delete = per-paragraph Deletion spans + the paragraph marks the
        // selection's boundaries kill (the `tracked_selection_delete` composition, driven
        // directly: the store-backed cursor needs a live engine document).
        let b = body(&["abc", "def", "ghi"]);
        let mut c = ctx(b, 0, 1, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        let b = c.body;
        mark_range(b, 0, 1, 3, RevisionKind::Deletion);
        mark_range(b, 1, 0, 2, RevisionKind::Deletion);
        mark_paragraph(b, 0, RevisionKind::Deletion);
        assert_eq!(marks(b, 0), vec!["a", "del:1", "bc", "/del"]);
        assert_eq!(marks(b, 1), vec!["del:2", "de", "/del", "f"]);
        assert_eq!(mark_flags(b), vec![Some("del:3".into()), None, None]);
        // Accept-all: the deletions apply — the paragraphs merge.
        let mut c3 = ctx(b, 0, 0, None);
        apply("accept-all-changes", "", &mut c3).expect("accept");
        assert_eq!(flat_paragraphs(c3.body).len(), 2, "paras 0 and 1 merged");
        assert_eq!(text_of(c3.body, 0), "af");
        assert_eq!(
            marks(c3.body, 0),
            vec!["a", "f"],
            "runs stay split; text concatenates"
        );
        assert_eq!(mark_flags(c3.body), vec![None, None]);
    }

    #[test]
    fn accept_and_reject_are_mirrors() {
        // "ab" + a tracked insertion of "X" at 1, then a tracked deletion of "b".
        let b = body(&["ab"]);
        let mut c = ctx(b, 0, 2, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        let path = Some(BlockPath::BodyBlock(0));
        // Type "X" at 1 (the real order: the char lands, then the range is wrapped).
        let mut r = match &c.body.blocks[0] {
            DocxBlock::Paragraph(p) => p.runs.clone(),
            _ => panic!("paragraph"),
        };
        crate::insert_char_into_runs(&mut r, 1, 'X');
        set_runs(&mut c, r);
        tracked_char_insert(c.body, path, (1, 2));
        assert_eq!(marks(c.body, 0), vec!["a", "ins:1", "X", "/ins", "b"]);
        // Reject the insertion by id: the X and its markers go.
        apply("reject-change", "1", &mut c).expect("reject ins");
        assert_eq!(marks(c.body, 0), vec!["a", "b"]);
        assert_eq!(text_of(c.body, 0), "ab");
        // A deletion on "b": accept applies it, reject keeps it.
        tracked_char_delete(
            c.body,
            path,
            (1, 2),
            CursorPos {
                para: 0,
                char_idx: 2,
                ..Default::default()
            },
            false,
        )
        .expect("tracked");
        assert_eq!(marks(c.body, 0), vec!["a", "del:1", "b", "/del"]);
        let mut c2 = ctx(c.body, 0, 1, None);
        apply("reject-change", "", &mut c2).expect("reject del at caret");
        assert_eq!(marks(c2.body, 0), vec!["a", "b"], "reject keeps the text");
        tracked_char_delete(
            c2.body,
            path,
            (1, 2),
            CursorPos {
                para: 0,
                char_idx: 2,
                ..Default::default()
            },
            false,
        )
        .expect("tracked");
        let mut c3 = ctx(c2.body, 0, 2, None);
        apply("accept-change", "", &mut c3).expect("accept del at caret");
        assert_eq!(marks(c3.body, 0), vec!["a"]);
        assert_eq!(text_of(c3.body, 0), "a");
    }

    #[test]
    fn refuse_honestly_without_changes() {
        for op in [
            "accept-change",
            "reject-change",
            "accept-all-changes",
            "reject-all-changes",
        ] {
            let mut c = ctx(body(&["abc"]), 0, 1, None);
            let e = apply(op, "", &mut c).expect_err("nothing tracked");
            assert_eq!(e, "there are no tracked changes");
            assert!(!e.starts_with(op), "{op}: {e}");
        }
        let mut c = ctx(body(&["abc"]), 0, 1, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        tracked_char_insert(c.body, Some(BlockPath::BodyBlock(0)), (1, 2));
        let e = apply("accept-change", "9", &mut c).expect_err("unknown id");
        assert_eq!(e, "there is no change `9`");
        let e = apply("next-change", "", &mut c).expect_err("no further");
        assert_eq!(e, "there is no further change");
        let mut c2 = ctx(c.body, 0, 0, None);
        let e = apply("previous-change", "", &mut c2).expect_err("no previous");
        assert_eq!(e, "there is no previous change");
        let mut c3 = ctx(c2.body, 0, 5, None);
        let e = apply("accept-change", "", &mut c3).expect_err("past the end");
        assert_eq!(e, "there is no change at the caret");
        assert!(apply("accept-annotation", "x", &mut c3)
            .unwrap_err()
            .contains("unknown op"));
    }

    #[test]
    fn next_and_previous_walk_the_changes() {
        let b = body(&["abc def ghi"]);
        let mut c = ctx(b, 0, 0, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        tracked_char_insert(c.body, Some(BlockPath::BodyBlock(0)), (4, 7)); // the "def" range
        tracked_char_insert(c.body, Some(BlockPath::BodyBlock(0)), (0, 3)); // the "abc" range
        let spans = walk_spans(c.body);
        assert_eq!(spans.len(), 2);
        // No layout cached → the flat fallback position; the cursor store for u32::MAX is
        // absent, so the op reads it back as default. Only the Ok/Err flow is tested here.
        assert!(apply("next-change", "", &mut c).is_ok());
    }

    #[test]
    fn the_span_serializes_as_word_writes_it() {
        let b = body(&["abcdef"]);
        let mut c = ctx(b, 0, 3, None);
        apply("toggle-track-changes", "", &mut c).expect("on");
        tracked_char_delete(
            c.body,
            Some(BlockPath::BodyBlock(0)),
            (3, 4),
            CursorPos {
                para: 0,
                char_idx: 3,
                ..Default::default()
            },
            false,
        )
        .expect("tracked");
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(c.body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut document = String::new();
        use std::io::Read;
        zip.by_name("word/document.xml")
            .expect("document")
            .read_to_string(&mut document)
            .expect("utf-8");
        assert!(
            document.contains("<w:del w:id=\"1\" w:author=\"Current User\" w:date=\""),
            "{document}"
        );
        assert!(document.contains("<w:delText"), "{document}");
        let mut settings = String::new();
        zip.by_name("word/settings.xml")
            .expect("settings")
            .read_to_string(&mut settings)
            .expect("utf-8");
        assert!(
            settings.contains("<w:trackRevisions w:val=\"true\"/>"),
            "{settings}"
        );
    }

    #[test]
    fn a_loaded_revision_span_walks_and_resolves() {
        // A span synthesized the way the parser would: Start/End markers around "cd".
        let b = body(&["abcdef"]);
        let mut c = ctx(b, 0, 0, None);
        {
            let para = match &mut c.body.blocks[0] {
                DocxBlock::Paragraph(p) => p,
                _ => panic!(),
            };
            let rev = DocxRevision {
                kind: RevisionKind::Insertion,
                id: Some("7".into()),
                author: Some("Someone".into()),
                date: Some("2026-01-01T00:00:00Z".into()),
            };
            let i = split_run_at(para, 2, false);
            para.runs.insert(
                i,
                DocxRun {
                    revision: Some(RevisionMarker::Start(rev)),
                    ..Default::default()
                },
            );
            let j = split_run_at(para, 4, true);
            para.runs.insert(
                j,
                DocxRun {
                    revision: Some(RevisionMarker::End(RevisionKind::Insertion)),
                    ..Default::default()
                },
            );
        }
        assert_eq!(marks(c.body, 0), vec!["ab", "ins:7", "cd", "/ins", "ef"]);
        let spans = walk_spans(c.body);
        assert_eq!((spans[0].start, spans[0].end), ((0, 2), (0, 4)));
        assert_eq!(spans[0].rev.author.as_deref(), Some("Someone"));
        // Reject by id: the inserted text goes.
        let mut c2 = ctx(c.body, 0, 0, None);
        apply("reject-change", "7", &mut c2).expect("reject");
        assert_eq!(marks(c2.body, 0), vec!["ab", "ef"]);
        assert_eq!(text_of(c2.body, 0), "abef");
    }

    /// A span never closed runs to the end of its paragraph (parser tolerance).
    #[test]
    fn an_unclosed_start_runs_to_the_paragraph_end() {
        let b = body(&["abc"]);
        let mut c = ctx(b, 0, 0, None);
        {
            let para = match &mut c.body.blocks[0] {
                DocxBlock::Paragraph(p) => p,
                _ => panic!(),
            };
            para.runs.insert(
                0,
                DocxRun {
                    revision: Some(RevisionMarker::Start(DocxRevision {
                        kind: RevisionKind::Deletion,
                        id: Some("1".into()),
                        author: None,
                        date: None,
                    })),
                    ..Default::default()
                },
            );
        }
        let spans = walk_spans(c.body);
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end), ((0, 0), (0, 3)));
        let mut c2 = ctx(c.body, 0, 1, None);
        apply("accept-change", "", &mut c2).expect("accept");
        assert_eq!(text_of(c2.body, 0), "");
    }

    #[test]
    fn the_iso_stamp_is_a_utc_timestamp() {
        assert_eq!(epoch_to_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            epoch_to_iso(951_782_400),
            "2000-02-29T00:00:00Z",
            "leap day"
        );
        assert!(now_iso().ends_with('Z'), "a stamp on the host too");
    }
}

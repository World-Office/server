//! Track changes for DOCX document mutation — Review › Track changes, Accept and Reject.
//!
//! The switch is the document's `w:trackRevisions` ([`DocxBody::settings`], written by
//! [`DocModel::set_track_changes`]). While it is on, [`DocOp::InsertText`] lands as an
//! insertion (`w:ins`: the text between a [`RevisionMarker::Start`] and its `End`, with the
//! author and id) and [`DocOp::DeleteText`] as a deletion (`w:del`: the text STAYS in the
//! model between the markers — the serializer writes it as `w:delText`). Text that is
//! already inside a revision is left alone by a tracked delete: Accept and Reject resolve it.
//! Every op returns the exact inverse, so Undo takes a typed letter back without touching the
//! insertion it joined, and Accept / Reject are ordinary undoable ops.

use super::comment::split_runs_at;
use super::ops::{DocModel, DocOp, DocOpError};
use wo_ooxml::model::{
    DocxBlock, DocxBody, DocxParagraph, DocxRevision, DocxRun, RevisionKind, RevisionMarker,
};

/// The author a revision minted here carries — the editor's own name (its comments use the
/// same one). The engine has no clock, so `w:date` is left to the producer.
pub const REVISION_AUTHOR: &str = "Anonymous";

/// Is change tracking on? The document's `w:trackRevisions` switch (`Some(true)`); absent
/// and `Some(false)` both read as off, Word's default.
pub fn tracking(body: &DocxBody) -> bool {
    body.settings.as_ref().and_then(|s| s.track_changes) == Some(true)
}

/// The id a new revision takes: one more than the highest numeric `w:id` the document's
/// revisions carry — the Start markers of its spans and its paragraph-mark revisions. Word
/// starts at 1.
pub fn next_revision_id(body: &DocxBody) -> u32 {
    let mut used: Vec<u32> = Vec::new();
    for block in &body.blocks {
        match block {
            DocxBlock::Paragraph(p) => collect_revision_ids(p, &mut used),
            DocxBlock::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        for p in &cell.paragraphs {
                            collect_revision_ids(p, &mut used);
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {}
        }
    }
    (used.into_iter().max().unwrap_or(0) + 1).max(1)
}

fn collect_revision_ids(p: &DocxParagraph, used: &mut Vec<u32>) {
    for run in &p.runs {
        if let Some(RevisionMarker::Start(rev)) = &run.revision {
            if let Ok(n) = rev.id.as_deref().unwrap_or_default().parse::<u32>() {
                used.push(n);
            }
        }
    }
    if let Some(rev) = &p.properties.paragraph_mark_revision {
        if let Ok(n) = rev.id.as_deref().unwrap_or_default().parse::<u32>() {
            used.push(n);
        }
    }
}

/// One revision span of the document, located: `cell` is `Some((table, row, column))` for a
/// span in a table cell's paragraph `para`, `None` for body paragraph `para` (the block
/// index); `revision` is its metadata and `[start, end)` the characters it covers.
#[derive(Debug, Clone, PartialEq)]
pub struct RevisionSpan {
    pub cell: Option<(usize, usize, usize)>,
    pub para: usize,
    pub revision: DocxRevision,
    pub start: usize,
    pub end: usize,
}

/// Every revision span of the document, in document order (body paragraphs, then each
/// table's cells). What Accept all / Reject all walk.
pub fn revision_spans(body: &DocxBody) -> Vec<RevisionSpan> {
    let mut out = Vec::new();
    for (i, block) in body.blocks.iter().enumerate() {
        match block {
            DocxBlock::Paragraph(p) => {
                out.extend(spans_in(&p.runs).into_iter().map(|s| RevisionSpan {
                    cell: None,
                    para: i,
                    revision: s.revision,
                    start: s.start,
                    end: s.end,
                }));
            }
            DocxBlock::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        for (pi, p) in cell.paragraphs.iter().enumerate() {
                            out.extend(spans_in(&p.runs).into_iter().map(|s| RevisionSpan {
                                cell: Some((i, r, c)),
                                para: pi,
                                revision: s.revision,
                                start: s.start,
                                end: s.end,
                            }));
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {}
        }
    }
    out
}

/// A span of one paragraph: its revision, the characters `[start, end)` it covers and the
/// run indices of its markers (`end_idx` `None` for a Start no End closes — a truncated
/// document; the span runs to the paragraph's end).
struct Span {
    revision: DocxRevision,
    start: usize,
    end: usize,
    start_idx: usize,
    end_idx: Option<usize>,
}

/// The revision spans of a run list, in document order: a Start marker opens one, the next
/// End of the same kind closes it (spans nest — an insertion typed inside an insertion).
fn spans_in(runs: &[DocxRun]) -> Vec<Span> {
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut pos = 0usize;
    let mut out = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        match &run.revision {
            Some(RevisionMarker::Start(_)) => open.push((i, pos)),
            Some(RevisionMarker::End(kind)) => {
                if let Some(k) = open.iter().rposition(|(j, _)| {
                    matches!(
                        &runs[*j].revision,
                        Some(RevisionMarker::Start(r)) if r.kind == *kind
                    )
                }) {
                    let (j, start) = open.remove(k);
                    let Some(RevisionMarker::Start(rev)) = &runs[j].revision else {
                        continue;
                    };
                    out.push(Span {
                        revision: rev.clone(),
                        start,
                        end: pos,
                        start_idx: j,
                        end_idx: Some(i),
                    });
                }
            }
            _ => {}
        }
        pos += run.text.chars().count();
    }
    for (j, start) in open {
        let Some(RevisionMarker::Start(rev)) = &runs[j].revision else {
            continue;
        };
        out.push(Span {
            revision: rev.clone(),
            start,
            end: pos,
            start_idx: j,
            end_idx: None,
        });
    }
    out.sort_by_key(|s| s.start_idx);
    out
}

/// The span the character `[offset, offset + 1)` of a paragraph is in — the innermost one
/// when spans nest: its revision and the characters it covers.
pub fn span_at(runs: &[DocxRun], offset: usize) -> Option<(DocxRevision, usize, usize)> {
    spans_in(runs)
        .into_iter()
        .filter(|s| s.start <= offset && offset < s.end)
        .min_by_key(|s| s.end - s.start)
        .map(|s| (s.revision, s.start, s.end))
}

/// The spans overlapping `[start, end)` of a paragraph, innermost first (their revision and
/// range) — the ones a delete over already-tracked text resolves, inner before outer so the
/// outer finds what is left of the nested one.
pub fn spans_overlapping(
    runs: &[DocxRun],
    start: usize,
    end: usize,
) -> Vec<(DocxRevision, usize, usize)> {
    let mut found: Vec<(DocxRevision, usize, usize)> = spans_in(runs)
        .into_iter()
        .filter(|s| s.start < end && start < s.end)
        .map(|s| (s.revision, s.start, s.end))
        .collect();
    found.sort_by_key(|(_, s, e)| e - s);
    found
}

/// How many characters of `[start, end)` are plain text — outside every revision span. A
/// tracked delete needs at least one (text already tracked is Accept's and Reject's to
/// resolve, not a delete's).
pub fn untracked_chars(runs: &[DocxRun], start: usize, end: usize) -> usize {
    let mut depth = 0usize;
    let mut pos = 0usize;
    let mut n = 0usize;
    for run in runs {
        match &run.revision {
            Some(RevisionMarker::Start(_)) => depth += 1,
            Some(RevisionMarker::End(_)) => depth = depth.saturating_sub(1),
            _ => {}
        }
        let len = run.text.chars().count();
        if depth == 0 {
            n += len
                .min(end.saturating_sub(pos))
                .saturating_sub(start.saturating_sub(pos));
        }
        pos += len;
    }
    n
}

/// Where an insertion at `char` lands: a point strictly inside a deletion span (struck-through
/// text) moves to that span's end — typed text follows the deletion, it never joins it. A
/// point at a span's edge, or anywhere else, is as given.
pub fn insertion_point(runs: &[DocxRun], char: usize) -> usize {
    spans_in(runs)
        .into_iter()
        .filter(|s| s.revision.kind == RevisionKind::Deletion && s.start < char && char < s.end)
        .map(|s| s.end)
        .min()
        .unwrap_or(char)
}

/// The revision spans open over the LAST run of `runs` — outermost first. A paragraph split
/// inside them must close them at the cut and reopen them after it ([`DocModel::apply_split_paragraph`]).
pub(crate) fn open_revisions(runs: &[DocxRun]) -> Vec<DocxRevision> {
    let mut open: Vec<DocxRevision> = Vec::new();
    for run in runs {
        match &run.revision {
            Some(RevisionMarker::Start(rev)) => open.push(rev.clone()),
            Some(RevisionMarker::End(kind)) => {
                if let Some(k) = open.iter().rposition(|r| r.kind == *kind) {
                    open.truncate(k);
                }
            }
            _ => {}
        }
    }
    open
}

/// After a merge, a span the split had closed at the cut and reopened after it
/// ([`DocModel::apply_split_paragraph`]) is one span again: an `End` directly followed by a
/// `Start` of the revision it closed is one boundary too many — the pair goes.
pub(crate) fn splice_reopened(runs: &mut Vec<DocxRun>) {
    let mut open: Vec<DocxRevision> = Vec::new();
    let mut cuts = Vec::new();
    for i in 0..runs.len().saturating_sub(1) {
        match &runs[i].revision {
            Some(RevisionMarker::Start(rev)) => open.push(rev.clone()),
            Some(RevisionMarker::End(kind)) => {
                let closed = open
                    .iter()
                    .rposition(|r| r.kind == *kind)
                    .map(|k| open.remove(k));
                if let Some(closed) = closed {
                    let next = matches!(
                        &runs[i + 1].revision,
                        Some(RevisionMarker::Start(rev)) if rev.kind == *kind && rev.id == closed.id
                    );
                    if next {
                        cuts.push(i);
                    }
                }
            }
            _ => {}
        }
    }
    for i in cuts.into_iter().rev() {
        runs.drain(i..=i + 1);
    }
}

/// Where in `runs` an insertion at char offset `at` goes: before a span opening at or after
/// `at`, else before the first text run that starts at or after `at`, else at the end. The
/// markers already at `at` — the End of a span closing there, a comment anchor — stay before
/// it, so the new run is a sibling of a span that ends at `at` and never lands inside the
/// span opening there. (Call [`split_runs_at`] first, so no run straddles `at`.)
fn insertion_index(runs: &[DocxRun], at: usize) -> usize {
    let mut pos = 0usize;
    for (i, run) in runs.iter().enumerate() {
        if matches!(&run.revision, Some(RevisionMarker::Start(_))) && pos >= at {
            return i;
        }
        let len = run.text.chars().count();
        if len > 0 && pos >= at {
            return i;
        }
        pos += len;
    }
    runs.len()
}

/// A marker run: no text, one revision marker — the shape the parser reads `w:ins` /
/// `w:del` into.
fn marker(revision: RevisionMarker) -> DocxRun {
    DocxRun {
        text: String::new(),
        revision: Some(revision),
        ..Default::default()
    }
}

/// A text run carrying `text` with the formatting of the plain run nearest `idx` — the one
/// before it, as the plain insert lands into the run it follows; else the one after. Only
/// the formatting and the link carry over: a marker of its own (an anchor, a field, a
/// bookmark, a picture, a revision) never does.
fn text_run_like(runs: &[DocxRun], idx: usize, text: String) -> DocxRun {
    let near = runs[..idx.min(runs.len())]
        .iter()
        .rev()
        .chain(runs[idx.min(runs.len())..].iter())
        .find(|r| !is_marker_run(r));
    let mut run = match near {
        Some(r) => r.clone(),
        None => DocxRun::default(),
    };
    run.text = text;
    run.revision = None;
    run.comment_anchor = None;
    run.field = None;
    run.bookmark = None;
    run.sdt = None;
    run.math = None;
    run.drawing = None;
    run.pict = None;
    run.alternate_content = None;
    run.footnote_rid = None;
    run.image_rid = None;
    run.image_width_emu = None;
    run.image_height_emu = None;
    run
}

fn is_marker_run(run: &DocxRun) -> bool {
    run.revision.is_some()
        || run.comment_anchor.is_some()
        || run.field.is_some()
        || run.bookmark.is_some()
        || run.sdt.is_some()
        || run.math.is_some()
        || run.drawing.is_some()
        || run.pict.is_some()
        || run.alternate_content.is_some()
        || run.footnote_rid.is_some()
        || run.image_rid.is_some()
}

/// The paragraph at block `para`, mutable.
fn paragraph_mut(body: &mut DocxBody, para: usize) -> Result<&mut DocxParagraph, DocOpError> {
    match body.blocks.get_mut(para) {
        Some(DocxBlock::Paragraph(p)) => Ok(p),
        Some(DocxBlock::Table(_)) => Err(DocOpError::OutOfRange(format!(
            "block {para} is a table, not a paragraph"
        ))),
        Some(DocxBlock::Image(_)) => Err(DocOpError::Invalid(
            "Cannot operate on an image block".to_string(),
        )),
        None => Err(DocOpError::OutOfRange(format!("paragraph {para}"))),
    }
}

/// The paragraph at block `para`, as the text ops address it.
fn paragraph_len(body: &DocxBody, para: usize) -> Result<usize, DocOpError> {
    match body.blocks.get(para) {
        Some(DocxBlock::Paragraph(p)) => Ok(p.runs.iter().map(|r| r.text.chars().count()).sum()),
        Some(DocxBlock::Table(_)) => Err(DocOpError::OutOfRange(format!(
            "block {para} is a table, not a paragraph"
        ))),
        Some(DocxBlock::Image(_)) => Err(DocOpError::Invalid(
            "Cannot operate on an image block".to_string(),
        )),
        None => Err(DocOpError::OutOfRange(format!("paragraph {para}"))),
    }
}

/// True for the kinds whose text is NOT in the original document — an insertion, a move's
/// destination. Accept keeps them, reject takes them away.
fn is_addition(kind: RevisionKind) -> bool {
    matches!(kind, RevisionKind::Insertion | RevisionKind::MoveTo)
}

/// A revision minted for a change made now.
fn minted(kind: RevisionKind, id: u32) -> DocxRevision {
    DocxRevision {
        kind,
        id: Some(id.to_string()),
        author: Some(REVISION_AUTHOR.to_string()),
        date: None,
    }
}

impl<'a> DocModel<'a> {
    /// Is change tracking on? See [`tracking`].
    pub fn track_changes(&self) -> bool {
        tracking(self.body)
    }

    /// Review › Track changes: on or off. The switch lives in the document's settings —
    /// typed and verbatim, so the saved file keeps it (`w:trackRevisions`). Not a
    /// [`DocOp`]: Word does not undo a mode change, and neither does this.
    pub fn set_track_changes(&mut self, on: bool) {
        self.body
            .settings
            .get_or_insert_with(Default::default)
            .set_track_changes(on);
    }

    /// [`DocOp::InsertText`] while tracking is on: the text lands as an insertion — a run
    /// with the formatting of the run it follows, between a `Start(Insertion)` and an `End`
    /// marker of a new revision. A point inside a deletion moves to the deletion's end
    /// ([`insertion_point`]). Every letter is its own span, so the inverse names exactly
    /// that span: [`DocOp::RejectRevision`].
    pub fn revision_apply_insert_text(
        &mut self,
        para: usize,
        char: usize,
        text: String,
    ) -> Result<DocOp, DocOpError> {
        let total = paragraph_len(self.body, para)?;
        if char > total {
            return Err(DocOpError::OutOfRange(format!(
                "char index {char} in paragraph {para} (total: {total})"
            )));
        }
        let id = next_revision_id(self.body);
        let revision = minted(RevisionKind::Insertion, id);
        let paragraph = paragraph_mut(self.body, para)?;
        let at = insertion_point(&paragraph.runs, char);
        split_runs_at(&mut paragraph.runs, at);
        let idx = insertion_index(&paragraph.runs, at);
        let run = text_run_like(&paragraph.runs, idx, text);
        let kind = revision.kind;
        paragraph.runs.splice(
            idx..idx,
            [
                marker(RevisionMarker::Start(revision)),
                run,
                marker(RevisionMarker::End(kind)),
            ],
        );
        Ok(DocOp::RejectRevision {
            para,
            id: id.to_string(),
        })
    }

    /// [`DocOp::DeleteText`] while tracking is on: the plain text of `[start_char, end_char)`
    /// becomes a deletion — it stays, between a `Start(Deletion)` before its first run and an
    /// `End` after its last (whatever sits between, an insertion included, goes with it, as
    /// Word's struck-through range shows everything it covers). Text already inside a revision
    /// is left alone; a range without any plain character is an error — Accept and Reject
    /// resolve tracked text, a delete does not delete it twice. The inverse is
    /// [`DocOp::RejectRevision`] on the new span.
    pub fn revision_apply_delete_text(
        &mut self,
        para: usize,
        start_char: usize,
        end_char: usize,
    ) -> Result<DocOp, DocOpError> {
        if start_char >= end_char {
            return Err(DocOpError::Invalid(format!(
                "start_char ({start_char}) must be < end_char ({end_char})"
            )));
        }
        let id = next_revision_id(self.body);
        let paragraph = paragraph_mut(self.body, para)?;
        let total: usize = paragraph.runs.iter().map(|r| r.text.chars().count()).sum();
        if end_char > total {
            return Err(DocOpError::OutOfRange(format!(
                "end_char index {end_char} in paragraph {para} (total: {total})"
            )));
        }
        split_runs_at(&mut paragraph.runs, start_char);
        split_runs_at(&mut paragraph.runs, end_char);
        let mut depth = 0usize;
        let mut pos = 0usize;
        let mut first = None;
        let mut last = None;
        for (i, run) in paragraph.runs.iter().enumerate() {
            match &run.revision {
                Some(RevisionMarker::Start(_)) => depth += 1,
                Some(RevisionMarker::End(_)) => depth = depth.saturating_sub(1),
                _ => {}
            }
            let len = run.text.chars().count();
            if len > 0 && depth == 0 && pos >= start_char && pos + len <= end_char {
                first.get_or_insert(i);
                last = Some(i);
            }
            pos += len;
        }
        let first = first.ok_or_else(|| {
            DocOpError::Invalid(format!(
                "nothing untracked to delete in [{start_char}, {end_char}) of paragraph {para}"
            ))
        })?;
        let last = last.unwrap_or(first);
        let revision = minted(RevisionKind::Deletion, id);
        let kind = revision.kind;
        paragraph
            .runs
            .insert(last + 1, marker(RevisionMarker::End(kind)));
        paragraph
            .runs
            .insert(first, marker(RevisionMarker::Start(revision)));
        Ok(DocOp::RejectRevision {
            para,
            id: id.to_string(),
        })
    }

    /// [`DocOp::AcceptRevision`]: an insertion loses its markers (its text stays, plain), a
    /// deletion goes with its text. The inverse brings exactly that back: a
    /// [`DocOp::WrapRevision`] of the range the insertion covered, an
    /// [`DocOp::InsertRevision`] of the runs the deletion held.
    pub fn revision_apply_accept(&mut self, para: usize, id: &str) -> Result<DocOp, DocOpError> {
        self.resolve(para, id, true)
    }

    /// [`DocOp::RejectRevision`]: an insertion goes with its text, a deletion loses its
    /// markers (its text comes back, plain). The inverse mirrors Accept's.
    pub fn revision_apply_reject(&mut self, para: usize, id: &str) -> Result<DocOp, DocOpError> {
        self.resolve(para, id, false)
    }

    fn resolve(&mut self, para: usize, id: &str, accept: bool) -> Result<DocOp, DocOpError> {
        let paragraph = paragraph_mut(self.body, para)?;
        let spans = spans_in(&paragraph.runs);
        let ours: Vec<&Span> = spans
            .iter()
            .filter(|s| s.revision.id.as_deref() == Some(id))
            .collect();
        let Some(first) = ours.first() else {
            return Err(DocOpError::Invalid(format!(
                "revision {id} is not in paragraph {para}"
            )));
        };
        let revision = first.revision.clone();
        let remove_text = is_addition(revision.kind) != accept;
        let runs = &mut paragraph.runs;
        if remove_text {
            // Each span's content — its own markers excluded, a nested span's included —
            // from the last span back (the indices hold); the runs come back in document
            // order.
            let mut removed: Vec<DocxRun> = Vec::new();
            for s in ours.iter().rev() {
                let to = s.end_idx.unwrap_or(runs.len());
                removed.splice(0..0, runs.drain(s.start_idx + 1..to));
                if s.end_idx.is_some() {
                    // Its End marker now sits right behind its Start.
                    runs.remove(s.start_idx + 1);
                }
                runs.remove(s.start_idx);
            }
            Ok(DocOp::InsertRevision {
                para,
                char: first.start,
                revision,
                runs: removed,
            })
        } else {
            let mut idx: Vec<usize> = ours
                .iter()
                .flat_map(|s| std::iter::once(s.start_idx).chain(s.end_idx))
                .collect();
            idx.sort_unstable();
            for i in idx.into_iter().rev() {
                runs.remove(i);
            }
            Ok(DocOp::WrapRevision {
                para,
                start_char: first.start,
                end_char: ours[ours.len() - 1].end,
                revision,
            })
        }
    }

    /// [`DocOp::WrapRevision`]: the text at `[start_char, end_char)` — what an insertion
    /// kept through Accept, a deletion through Reject — is a span of `revision` again: the
    /// Start goes before its first run, the End after its last. An id the document already
    /// uses (or none) takes a free one. The inverse is the op that unwraps it:
    /// [`DocOp::AcceptRevision`] for an insertion, [`DocOp::RejectRevision`] for a deletion.
    pub fn revision_apply_wrap(
        &mut self,
        para: usize,
        start_char: usize,
        end_char: usize,
        mut revision: DocxRevision,
    ) -> Result<DocOp, DocOpError> {
        if start_char > end_char {
            return Err(DocOpError::Invalid(format!(
                "start_char ({start_char}) must be <= end_char ({end_char})"
            )));
        }
        let total = paragraph_len(self.body, para)?;
        if end_char > total {
            return Err(DocOpError::OutOfRange(format!(
                "end_char index {end_char} in paragraph {para} (total: {total})"
            )));
        }
        if revision.id.as_deref().is_none_or(|id| id.is_empty()) || id_taken(self.body, &revision) {
            revision.id = Some(next_revision_id(self.body).to_string());
        }
        let paragraph = paragraph_mut(self.body, para)?;
        split_runs_at(&mut paragraph.runs, start_char);
        split_runs_at(&mut paragraph.runs, end_char);
        let at_end = insertion_index(&paragraph.runs, end_char);
        paragraph
            .runs
            .insert(at_end, marker(RevisionMarker::End(revision.kind)));
        let at_start = insertion_index(&paragraph.runs, start_char);
        paragraph
            .runs
            .insert(at_start, marker(RevisionMarker::Start(revision.clone())));
        let id = revision.id.clone().unwrap_or_default();
        Ok(if is_addition(revision.kind) {
            DocOp::AcceptRevision { para, id }
        } else {
            DocOp::RejectRevision { para, id }
        })
    }

    /// [`DocOp::InsertRevision`]: `runs` land at `char` inside a span of `revision` — the
    /// runs an Accept took away with their deletion, a Reject with their insertion. The id
    /// rule is [`Self::revision_apply_wrap`]'s. The inverse is the op that takes the span away
    /// with its text: [`DocOp::RejectRevision`] for an insertion,
    /// [`DocOp::AcceptRevision`] for a deletion.
    pub fn revision_apply_insert(
        &mut self,
        para: usize,
        char: usize,
        mut revision: DocxRevision,
        runs: Vec<DocxRun>,
    ) -> Result<DocOp, DocOpError> {
        if runs.is_empty() {
            return Err(DocOpError::Invalid(
                "a revision needs at least one run".to_string(),
            ));
        }
        let total = paragraph_len(self.body, para)?;
        if char > total {
            return Err(DocOpError::OutOfRange(format!(
                "char index {char} in paragraph {para} (total: {total})"
            )));
        }
        if revision.id.as_deref().is_none_or(|id| id.is_empty()) || id_taken(self.body, &revision) {
            revision.id = Some(next_revision_id(self.body).to_string());
        }
        let paragraph = paragraph_mut(self.body, para)?;
        split_runs_at(&mut paragraph.runs, char);
        let idx = insertion_index(&paragraph.runs, char);
        let kind = revision.kind;
        let mut content = Vec::with_capacity(runs.len() + 2);
        content.push(marker(RevisionMarker::Start(revision.clone())));
        content.extend(runs);
        content.push(marker(RevisionMarker::End(kind)));
        paragraph.runs.splice(idx..idx, content);
        let id = revision.id.clone().unwrap_or_default();
        Ok(if is_addition(kind) {
            DocOp::RejectRevision { para, id }
        } else {
            DocOp::AcceptRevision { para, id }
        })
    }
}

/// Does any revision of the document already carry this id? (A span the ops restore must
/// not share an id with a live one: Accept and Reject find their span by it.)
fn id_taken(body: &DocxBody, revision: &DocxRevision) -> bool {
    let mut used: Vec<u32> = Vec::new();
    for block in &body.blocks {
        match block {
            DocxBlock::Paragraph(p) => collect_revision_ids(p, &mut used),
            DocxBlock::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        for p in &cell.paragraphs {
                            collect_revision_ids(p, &mut used);
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {}
        }
    }
    revision
        .id
        .as_deref()
        .and_then(|id| id.parse::<u32>().ok())
        .is_some_and(|n| used.contains(&n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{DocModel, DocOp, DocOpError};
    use wo_ooxml::model::{DocxBody, DocxParagraph};

    /// The paragraph as a person reads it — every run's text, tracked or not.
    fn text(runs: &[DocxRun]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// The paragraph's shape: each run's text, and the revision markers around it by kind
    /// and id — `>ins 1`, `<ins` … — so a test can see exactly where the spans sit.
    fn shape(runs: &[DocxRun]) -> Vec<String> {
        runs.iter()
            .map(|r| match &r.revision {
                Some(RevisionMarker::Start(rev)) => {
                    format!(">{} {}", kind(rev.kind), rev.id.as_deref().unwrap_or("?"))
                }
                Some(RevisionMarker::End(k)) => format!("<{}", kind(*k)),
                None => r.text.clone(),
            })
            .collect()
    }

    fn kind(kind: RevisionKind) -> &'static str {
        match kind {
            RevisionKind::Insertion => "ins",
            RevisionKind::Deletion => "del",
            RevisionKind::MoveFrom => "from",
            RevisionKind::MoveTo => "to",
        }
    }

    fn para(text: &str) -> DocxParagraph {
        DocxParagraph {
            runs: vec![DocxRun {
                text: text.into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn body_of(paras: &[&str]) -> DocxBody {
        let mut body = DocxBody::new();
        for p in paras {
            body.push_paragraph(para(p));
        }
        body
    }

    /// A body with tracking on, and its paragraph `0`'s runs after `ops` ran.
    fn tracked(body: &mut DocxBody, ops: &[DocOp]) -> Vec<DocxRun> {
        let mut model = DocModel { body };
        model.set_track_changes(true);
        assert!(model.track_changes());
        for op in ops {
            model.apply(op).unwrap();
        }
        match &model.body.blocks[0] {
            DocxBlock::Paragraph(p) => p.runs.clone(),
            _ => panic!("expected a paragraph"),
        }
    }

    fn runs_of(body: &DocxBody, para: usize) -> Vec<DocxRun> {
        match &body.blocks[para] {
            DocxBlock::Paragraph(p) => p.runs.clone(),
            _ => panic!("expected a paragraph"),
        }
    }

    fn ins(para: usize, char: usize, text: &str) -> DocOp {
        DocOp::InsertText {
            para,
            char,
            text: text.into(),
        }
    }

    fn del(para: usize, start_char: usize, end_char: usize) -> DocOp {
        DocOp::DeleteText {
            para,
            start_char,
            end_char,
        }
    }

    #[test]
    fn the_switch_is_the_documents_and_off_by_default() {
        let mut body = body_of(&["plain"]);
        let mut model = DocModel { body: &mut body };
        assert!(!model.track_changes());
        model.set_track_changes(true);
        assert!(model.track_changes());
        assert_eq!(
            model.body.settings.as_ref().and_then(|s| s.track_changes),
            Some(true)
        );
        model.set_track_changes(false);
        assert!(!model.track_changes());
        // Off: Word writes nothing, and so does the model.
        assert_ne!(
            model.body.settings.as_ref().and_then(|s| s.track_changes),
            Some(true)
        );
    }

    #[test]
    fn a_typed_letter_is_an_insertion_with_an_author_and_its_own_id() {
        let mut body = body_of(&["ac"]);
        let runs = tracked(&mut body, &[ins(0, 1, "b")]);
        assert_eq!(
            shape(&runs),
            ["a", ">ins 1", "b", "<ins", "c"],
            "the letter lands between the plain halves, in its own span"
        );
        assert_eq!(text(&runs), "abc");
        assert_eq!(
            runs[1].revision,
            Some(RevisionMarker::Start(DocxRevision {
                kind: RevisionKind::Insertion,
                id: Some("1".into()),
                author: Some(REVISION_AUTHOR.into()),
                date: None,
            }))
        );
        assert_eq!(next_revision_id(&body), 2);
        // The letter takes the formatting of the run it follows.
        let mut styled = body_of(&["ac"]);
        if let DocxBlock::Paragraph(p) = &mut styled.blocks[0] {
            p.runs[0].bold = true;
        }
        let runs = tracked(&mut styled, &[ins(0, 1, "b")]);
        assert!(
            runs.iter().filter(|r| !r.text.is_empty()).all(|r| r.bold),
            "{runs:?}"
        );
    }

    #[test]
    fn typing_on_makes_sibling_spans_and_undo_takes_one_letter_back() {
        let mut body = body_of(&[""]);
        let runs = tracked(&mut body, &[ins(0, 0, "h"), ins(0, 1, "i")]);
        assert_eq!(
            shape(&runs),
            ["", ">ins 1", "h", "<ins", ">ins 2", "i", "<ins"]
        );
        // Undo the second letter only: its inverse names its own span.
        let mut model = DocModel { body: &mut body };
        let back = model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "2".into(),
            })
            .unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["", ">ins 1", "h", "<ins"]);
        assert_eq!(text(&runs_of(model.body, 0)), "h");
        // Redo: the letter comes back as the same insertion.
        model.apply(&back).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["", ">ins 1", "h", "<ins", ">ins 2", "i", "<ins"]
        );
    }

    #[test]
    fn typing_inside_an_insertion_nests_and_at_its_edges_does_not() {
        // At the end of a span: a sibling after it. Strictly inside: nested. At its start: before.
        let mut body = body_of(&[""]);
        let runs = tracked(
            &mut body,
            &[
                ins(0, 0, "ab"),
                ins(0, 2, "c"),
                ins(0, 1, "X"),
                ins(0, 0, "s"),
            ],
        );
        assert_eq!(
            shape(&runs),
            [
                "", ">ins 4", "s", "<ins", ">ins 1", "a", ">ins 3", "X", "<ins", "b", "<ins",
                ">ins 2", "c", "<ins",
            ]
        );
    }

    #[test]
    fn an_insertion_point_inside_a_deletion_moves_after_it() {
        let mut body = body_of(&["abcd"]);
        let runs = tracked(&mut body, &[del(0, 1, 3), ins(0, 2, "X")]);
        assert_eq!(
            shape(&runs),
            ["a", ">del 1", "bc", "<del", ">ins 2", "X", "<ins", "d"],
            "the letter follows the struck-through text, it never joins it"
        );
        // At the deletion's edges the point is as given: before it, or right after it.
        let mut body = body_of(&["abcd"]);
        let runs = tracked(&mut body, &[del(0, 1, 3), ins(0, 1, "X")]);
        assert_eq!(
            shape(&runs),
            ["a", ">ins 2", "X", "<ins", ">del 1", "bc", "<del", "d"]
        );
        assert_eq!(insertion_point(&runs_of(&body, 0), 1), 1);
        assert_eq!(insertion_point(&runs_of(&body, 0), 4), 4);
    }

    #[test]
    fn a_tracked_delete_keeps_the_text_in_a_deletion_span_and_reject_brings_it_back() {
        let mut body = body_of(&["abcd"]);
        let runs = tracked(&mut body, &[del(0, 1, 3)]);
        assert_eq!(shape(&runs), ["a", ">del 1", "bc", "<del", "d"]);
        assert_eq!(text(&runs), "abcd", "the text stays, struck through");
        let mut model = DocModel { body: &mut body };
        let back = model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "1".into(),
            })
            .unwrap();
        let plain = runs_of(model.body, 0);
        assert_eq!(
            shape(&plain),
            ["a", "bc", "d"],
            "the markers go, the text stays"
        );
        assert_eq!(text(&plain), "abcd");
        assert_eq!(
            back,
            DocOp::WrapRevision {
                para: 0,
                start_char: 1,
                end_char: 3,
                revision: DocxRevision {
                    kind: RevisionKind::Deletion,
                    id: Some("1".into()),
                    author: Some(REVISION_AUTHOR.into()),
                    date: None
                }
            }
        );
        // Redo wraps the same range again.
        model.apply(&back).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">del 1", "bc", "<del", "d"]
        );
    }

    #[test]
    fn a_tracked_delete_over_many_runs_is_one_span_and_keeps_their_formatting() {
        let mut body = body_of(&["abcdef"]);
        if let DocxBlock::Paragraph(p) = &mut body.blocks[0] {
            let run = p.runs.remove(0);
            p.runs = vec![
                DocxRun {
                    text: "ab".into(),
                    bold: true,
                    ..run.clone()
                },
                DocxRun {
                    text: "cd".into(),
                    ..run.clone()
                },
                DocxRun {
                    text: "ef".into(),
                    italic: true,
                    ..run.clone()
                },
            ];
        }
        let runs = tracked(&mut body, &[del(0, 1, 5)]);
        assert_eq!(shape(&runs), ["a", ">del 1", "b", "cd", "e", "<del", "f"]);
        assert!(runs[2].bold && !runs[2].italic);
        assert!(!runs[3].bold && !runs[3].italic);
        assert!(!runs[4].bold && runs[4].italic);
    }

    #[test]
    fn a_tracked_delete_leaves_tracked_text_alone_and_refuses_a_range_without_plain_text() {
        let mut body = body_of(&["abcd"]);
        tracked(&mut body, &[del(0, 0, 2), ins(0, 4, "e")]);
        let mut model = DocModel { body: &mut body };
        // Already struck through: nothing to delete.
        let err = model.apply(&del(0, 0, 2)).unwrap_err();
        assert!(matches!(err, DocOpError::Invalid(_)), "{err}");
        assert!(err.to_string().contains("nothing untracked"), "{err}");
        // An insertion neither.
        assert!(model.apply(&del(0, 4, 5)).is_err());
        // Mixed: the plain part becomes a deletion around the tracked part.
        model.apply(&del(0, 0, 4)).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            [">del 1", "ab", "<del", ">del 3", "cd", "<del", ">ins 2", "e", "<ins"]
        );
        assert_eq!(untracked_chars(&runs_of(model.body, 0), 0, 5), 0);
    }

    #[test]
    fn accept_keeps_an_insertion_and_removes_a_deletion_with_exact_inverses() {
        let mut body = body_of(&["abcd"]);
        tracked(&mut body, &[ins(0, 4, "e"), del(0, 1, 3)]);
        let mut model = DocModel { body: &mut body };
        // Accept the insertion: the markers go, "e" stays plain.
        let back = model
            .apply(&DocOp::AcceptRevision {
                para: 0,
                id: "1".into(),
            })
            .unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">del 2", "bc", "<del", "d", "e"]
        );
        assert_eq!(
            back,
            DocOp::WrapRevision {
                para: 0,
                start_char: 4,
                end_char: 5,
                revision: DocxRevision {
                    kind: RevisionKind::Insertion,
                    id: Some("1".into()),
                    author: Some(REVISION_AUTHOR.into()),
                    date: None
                }
            }
        );
        // Undo: wrapped again, exactly as it was.
        let again = model.apply(&back).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">del 2", "bc", "<del", "d", ">ins 1", "e", "<ins"]
        );
        assert_eq!(
            again,
            DocOp::AcceptRevision {
                para: 0,
                id: "1".into()
            }
        );
        // Accept the deletion: "bc" go with their markers.
        let back = model
            .apply(&DocOp::AcceptRevision {
                para: 0,
                id: "2".into(),
            })
            .unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", "d", ">ins 1", "e", "<ins"]
        );
        assert_eq!(text(&runs_of(model.body, 0)), "ade");
        assert!(
            matches!(&back, DocOp::InsertRevision { char: 1, revision: DocxRevision { kind: RevisionKind::Deletion, .. }, ref runs, .. } if runs.len() == 1 && runs[0].text == "bc"),
            "{back:?}"
        );
        // Undo: the deletion is back where it was.
        model.apply(&back).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">del 2", "bc", "<del", "d", ">ins 1", "e", "<ins"]
        );
    }

    #[test]
    fn reject_takes_an_insertion_away_and_restores_a_deletion() {
        let mut body = body_of(&["abcd"]);
        tracked(&mut body, &[ins(0, 4, "e"), del(0, 1, 3)]);
        let mut model = DocModel { body: &mut body };
        // Reject the deletion: "bc" are plain again.
        let back = model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "2".into(),
            })
            .unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", "bc", "d", ">ins 1", "e", "<ins"]
        );
        assert_eq!(text(&runs_of(model.body, 0)), "abcde");
        assert!(
            matches!(
                &back,
                DocOp::WrapRevision {
                    start_char: 1,
                    end_char: 3,
                    revision: DocxRevision {
                        kind: RevisionKind::Deletion,
                        ..
                    },
                    ..
                }
            ),
            "{back:?}"
        );
        // Reject the insertion: "e" goes with its markers.
        let back = model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "1".into(),
            })
            .unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["a", "bc", "d"]);
        assert!(
            matches!(&back, DocOp::InsertRevision { char: 4, revision: DocxRevision { kind: RevisionKind::Insertion, .. }, ref runs, .. } if runs.len() == 1 && runs[0].text == "e"),
            "{back:?}"
        );
        model.apply(&back).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", "bc", "d", ">ins 1", "e", "<ins"]
        );
        assert_eq!(text(&runs_of(model.body, 0)), "abcde");
    }

    #[test]
    fn the_helpers_locate_spans_for_an_editor() {
        let mut body = body_of(&["abcd"]);
        tracked(&mut body, &[ins(0, 0, "X"), del(0, 2, 3)]);
        let runs = runs_of(&body, 0);
        assert_eq!(
            shape(&runs),
            [">ins 1", "X", "<ins", "a", ">del 2", "b", "<del", "cd"]
        );
        assert_eq!(
            span_at(&runs, 0).map(|(r, s, e)| (r.kind, s, e)),
            Some((RevisionKind::Insertion, 0, 1))
        );
        assert_eq!(span_at(&runs, 1), None, "'a' is plain");
        assert_eq!(span_at(&runs, 3), None, "'c' is plain");
        assert_eq!(
            span_at(&runs, 2).map(|(r, s, e)| (r.kind, s, e)),
            Some((RevisionKind::Deletion, 2, 3))
        );
        let overlapping: Vec<_> = spans_overlapping(&runs, 0, 3)
            .into_iter()
            .map(|(r, s, e)| (r.kind, s, e))
            .collect();
        assert_eq!(
            overlapping,
            [
                (RevisionKind::Insertion, 0, 1),
                (RevisionKind::Deletion, 2, 3)
            ]
        );
        assert_eq!(spans_overlapping(&runs, 1, 2), vec![]);
        // Plain characters of a range: the tracked "X" and the struck-through "b" are not
        // plain — "a" and "c" are.
        assert_eq!(untracked_chars(&runs, 0, 4), 2);
        assert_eq!(untracked_chars(&runs, 2, 3), 0);
        assert_eq!(untracked_chars(&runs, 1, 4), 2);
    }

    #[test]
    fn accept_and_reject_report_an_unknown_id_and_a_non_paragraph() {
        let mut body = body_of(&["ab"]);
        let mut model = DocModel { body: &mut body };
        let err = model
            .apply(&DocOp::AcceptRevision {
                para: 0,
                id: "7".into(),
            })
            .unwrap_err();
        assert!(matches!(err, DocOpError::Invalid(_)), "{err}");
        assert!(model
            .apply(&DocOp::RejectRevision {
                para: 3,
                id: "1".into()
            })
            .is_err());
        assert!(model.apply(&ins(9, 0, "x")).is_err());
        assert!(model.apply(&del(0, 0, 9)).is_err());
    }

    #[test]
    fn a_nested_insertion_resolves_on_its_own_and_with_its_outer_span() {
        let mut body = body_of(&[""]);
        tracked(&mut body, &[ins(0, 0, "ab"), ins(0, 1, "X")]);
        assert_eq!(
            shape(&runs_of(&body, 0)),
            ["", ">ins 1", "a", ">ins 2", "X", "<ins", "b", "<ins"]
        );
        assert_eq!(
            span_at(&runs_of(&body, 0), 1).map(|(r, s, e)| (r.id, s, e)),
            Some((Some("2".into()), 1, 2)),
            "the innermost span owns the nested letter"
        );
        assert_eq!(
            span_at(&runs_of(&body, 0), 0).map(|(r, _, _)| r.id),
            Some(Some("1".into()))
        );
        assert_eq!(
            span_at(&runs_of(&body, 0), 2).map(|(r, _, _)| r.id),
            Some(Some("1".into()))
        );
        let mut model = DocModel { body: &mut body };
        // Reject the inner: "X" goes, "ab" stay inserted.
        model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "2".into(),
            })
            .unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["", ">ins 1", "a", "b", "<ins"]
        );
        // Reject the outer: everything between its markers goes, nested or not.
        tracked(&mut body, &[ins(0, 2, "Y")]);
        assert_eq!(
            shape(&runs_of(&body, 0)),
            ["", ">ins 1", "a", "b", "<ins", ">ins 2", "Y", "<ins"]
        );
        let mut model = DocModel { body: &mut body };
        model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "1".into(),
            })
            .unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["", ">ins 2", "Y", "<ins"]);
        assert_eq!(text(&runs_of(model.body, 0)), "Y");
        assert_eq!(
            next_revision_id(model.body),
            3,
            "a rejected span's id is not reused while the document moves on"
        );
    }

    #[test]
    fn restoring_a_span_whose_id_a_new_change_took_gets_a_free_one() {
        let mut body = body_of(&["ab"]);
        tracked(&mut body, &[del(0, 0, 1), ins(0, 2, "c")]);
        assert_eq!(
            shape(&runs_of(&body, 0)),
            [">del 1", "a", "<del", "b", ">ins 2", "c", "<ins"]
        );
        let mut model = DocModel { body: &mut body };
        // Reject the insertion: "c" goes, and the inverse would bring back span 2…
        let back = model
            .apply(&DocOp::RejectRevision {
                para: 0,
                id: "2".into(),
            })
            .unwrap();
        assert!(
            matches!(&back, DocOp::InsertRevision { revision: DocxRevision { id: Some(id), .. }, .. } if id == "2")
        );
        // …but meanwhile a typed letter — the highest live id being 1 — takes id 2.
        model.apply(&ins(0, 2, "d")).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            [">del 1", "a", "<del", "b", ">ins 2", "d", "<ins"]
        );
        // The restoration mints another id instead of sharing: Accept and Reject find their
        // span by id.
        model.apply(&back).unwrap();
        let runs = runs_of(model.body, 0);
        assert_eq!(
            shape(&runs),
            [">del 1", "a", "<del", "b", ">ins 3", "c", "<ins", ">ins 2", "d", "<ins"]
        );
        let ids: Vec<String> = spans_in(&runs)
            .into_iter()
            .map(|s| s.revision.id.clone().unwrap())
            .collect();
        assert_eq!(ids, ["1", "3", "2"], "no two live spans share an id");
    }

    #[test]
    fn wrap_and_insert_revision_validate_their_range() {
        let mut body = body_of(&["ab"]);
        let mut model = DocModel { body: &mut body };
        let rev = DocxRevision {
            kind: RevisionKind::Insertion,
            id: None,
            author: None,
            date: None,
        };
        assert!(model
            .apply(&DocOp::WrapRevision {
                para: 0,
                start_char: 1,
                end_char: 3,
                revision: rev.clone()
            })
            .is_err());
        assert!(model
            .apply(&DocOp::InsertRevision {
                para: 0,
                char: 1,
                revision: rev.clone(),
                runs: vec![]
            })
            .is_err());
        assert!(model
            .apply(&DocOp::InsertRevision {
                para: 0,
                char: 3,
                revision: rev.clone(),
                runs: vec![DocxRun::default()]
            })
            .is_err());
        // No id, or none worth keeping: the span gets one.
        let back = model
            .apply(&DocOp::WrapRevision {
                para: 0,
                start_char: 0,
                end_char: 1,
                revision: rev.clone(),
            })
            .unwrap();
        assert_eq!(
            back,
            DocOp::AcceptRevision {
                para: 0,
                id: "1".into()
            }
        );
        assert_eq!(shape(&runs_of(model.body, 0)), [">ins 1", "a", "<ins", "b"]);
        let back = model
            .apply(&DocOp::InsertRevision {
                para: 0,
                char: 2,
                revision: DocxRevision {
                    kind: RevisionKind::Deletion,
                    id: None,
                    author: None,
                    date: None,
                },
                runs: vec![DocxRun {
                    text: "c".into(),
                    ..Default::default()
                }],
            })
            .unwrap();
        assert_eq!(
            back,
            DocOp::AcceptRevision {
                para: 0,
                id: "2".into()
            }
        );
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            [">ins 1", "a", "<ins", "b", ">del 2", "c", "<del"]
        );
    }

    /// A body of the paragraphs, then a one-cell table whose cell holds `cell`.
    fn body_with_cell(paras: &[&str], cell: &str) -> DocxBody {
        let mut body = body_of(paras);
        let mut table = wo_ooxml::model::DocxTable::default();
        table.rows.push(wo_ooxml::model::DocxTableRow {
            cells: vec![wo_ooxml::model::DocxTableCell {
                paragraphs: vec![para(cell)],
                ..Default::default()
            }],
            height: None,
            is_header: false,
        });
        body.blocks.push(DocxBlock::Table(table));
        body
    }

    #[test]
    fn the_document_lists_its_spans_in_order_body_then_cells() {
        let mut body = body_with_cell(&["one", "two"], "cell");
        let mut model = DocModel { body: &mut body };
        model.set_track_changes(true);
        model.apply(&ins(0, 0, "X")).unwrap();
        model.apply(&del(1, 0, 1)).unwrap();
        let table = model.body.blocks.len() - 1;
        model
            .apply(&DocOp::InCell {
                table,
                row: 0,
                cell: 0,
                op: Box::new(ins(0, 0, "Y")),
            })
            .unwrap();
        let spans = revision_spans(model.body);
        let located: Vec<_> = spans
            .iter()
            .map(|s| {
                (
                    s.cell,
                    s.para,
                    s.revision.kind,
                    s.start,
                    s.end,
                    s.revision.id.clone(),
                )
            })
            .collect();
        assert_eq!(
            located,
            vec![
                (None, 0, RevisionKind::Insertion, 0, 1, Some("1".into())),
                (None, 1, RevisionKind::Deletion, 0, 1, Some("2".into())),
                (
                    Some((table, 0, 0)),
                    0,
                    RevisionKind::Insertion,
                    0,
                    1,
                    Some("3".into())
                ),
            ]
        );
    }

    #[test]
    fn a_cell_sees_the_switch_and_never_reuses_the_bodys_ids() {
        let mut body = body_with_cell(&["ab"], "cd");
        let mut model = DocModel { body: &mut body };
        model.set_track_changes(true);
        // Body first: id 1. The cell's own paragraph has no revisions, so on its own it
        // would mint 1 again — the document's ids stay unique.
        model.apply(&ins(0, 0, "X")).unwrap();
        let inv = model
            .apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(ins(0, 0, "Y")),
            })
            .unwrap();
        assert!(
            matches!(&inv, DocOp::InCell { op, .. } if matches!(&**op, DocOp::RejectRevision { id, .. } if id == "2")),
            "the inverse names the id the span ended up with: {inv:?}"
        );
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            [">ins 1", "X", "<ins", "ab"]
        );
        let DocxBlock::Table(t) = &model.body.blocks[1] else {
            panic!()
        };
        assert_eq!(
            shape(&t.rows[0].cells[0].paragraphs[0].runs),
            [">ins 2", "Y", "<ins", "cd"]
        );
        // The cell's ops resolve through InCell like any paragraph op.
        model.apply(&inv).unwrap();
        let DocxBlock::Table(t) = &model.body.blocks[1] else {
            panic!()
        };
        assert_eq!(shape(&t.rows[0].cells[0].paragraphs[0].runs), ["cd"]);
    }

    #[test]
    fn enter_inside_a_tracked_insertion_keeps_both_paragraphs_balanced() {
        let mut body = body_of(&["ab"]);
        tracked(&mut body, &[ins(0, 1, "XY")]);
        assert_eq!(
            shape(&runs_of(&body, 0)),
            ["a", ">ins 1", "XY", "<ins", "b"]
        );
        let mut model = DocModel { body: &mut body };
        let back = model
            .apply(&DocOp::SplitParagraph { para: 0, char: 2 })
            .unwrap();
        assert_eq!(back, DocOp::MergeWithPrevious { para: 1 });
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">ins 1", "X", "<ins"],
            "closed at the cut"
        );
        assert_eq!(
            shape(&runs_of(model.body, 1)),
            [">ins 1", "Y", "<ins", "b"],
            "reopened after it"
        );
        // Undo: one paragraph again, its span whole.
        model.apply(&back).unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">ins 1", "X", "Y", "<ins", "b"]
        );
        assert_eq!(text(&runs_of(model.body, 0)), "aXYb");
        assert_eq!(model.body.blocks.len(), 1);
        // At the span's very start the markers move with the text that follows, and nothing
        // is left open in the first half.
        let mut body = body_of(&["ab"]);
        tracked(&mut body, &[ins(0, 1, "XY")]);
        let mut model = DocModel { body: &mut body };
        model
            .apply(&DocOp::SplitParagraph { para: 0, char: 1 })
            .unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["a", ""]);
        assert_eq!(
            shape(&runs_of(model.body, 1)),
            [">ins 1", "XY", "<ins", "b"]
        );
        // Nested spans at the cut: closed innermost first, reopened outermost first.
        let mut body = body_of(&["ab"]);
        tracked(&mut body, &[ins(0, 1, "XY"), ins(0, 2, "Z")]);
        assert_eq!(
            shape(&runs_of(&body, 0)),
            ["a", ">ins 1", "X", ">ins 2", "Z", "<ins", "Y", "<ins", "b"]
        );
        let mut model = DocModel { body: &mut body };
        model
            .apply(&DocOp::SplitParagraph { para: 0, char: 2 })
            .unwrap();
        assert_eq!(
            shape(&runs_of(model.body, 0)),
            ["a", ">ins 1", "X", "", "<ins"]
        );
        assert_eq!(
            shape(&runs_of(model.body, 1)),
            [">ins 1", ">ins 2", "Z", "<ins", "Y", "<ins", "b"]
        );
    }

    #[test]
    fn a_page_break_is_never_tracked_and_its_removal_is_real() {
        let mut body = body_of(&["ab"]);
        let mut model = DocModel { body: &mut body };
        model.set_track_changes(true);
        let back = model
            .apply(&DocOp::InsertPageBreak { para: 0, char: 1 })
            .unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["a\u{c}"]);
        assert_eq!(text(&runs_of(model.body, 1)), "b");
        model.apply(&back).unwrap();
        // The plain insert lands in the run, so the halves rejoin as one.
        assert_eq!(shape(&runs_of(model.body, 0)), ["ab"]);
        assert_eq!(model.body.blocks.len(), 1);
    }

    #[test]
    fn with_tracking_off_the_text_ops_are_unchanged() {
        let mut body = body_of(&["ab"]);
        let mut model = DocModel { body: &mut body };
        model.set_track_changes(true);
        model.set_track_changes(false);
        model.apply(&ins(0, 1, "X")).unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["aXb"]);
        model.apply(&del(0, 1, 2)).unwrap();
        assert_eq!(shape(&runs_of(model.body, 0)), ["ab"]);
    }
}

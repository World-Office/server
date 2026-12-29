//! Notes — engine ops of the notes family (`crate::ops`): `insert-footnote` and `insert-endnote`.
//!
//! A footnote is what OOXML makes of it: a reference run in the body (`DocxRun::footnote_rid`,
//! which wo-ooxml re-emits as `<w:footnoteReference w:id="N"/>`) plus the note itself in
//! `DocxBody::footnotes_raw` — the VERBATIM `word/footnotes.xml` part. The model does not parse
//! that part, so the op keeps it as a template: a `<w:footnote>` goes in right before
//! `</w:footnotes>`, and a document without a part gets Word's own (the `separator` and
//! `continuationSeparator` footnotes, ids −1 and 0) with the note. `value` is the note's text
//! (empty = Word's fresh, empty note: the `<w:footnoteRef/>` mark and nothing after it).
//!
//! The reference lands at the caret, or right after the selected text (Word's rule), and takes
//! the number of its position among the document's references (1, 2, 3 …). The references the
//! ops created are renumbered in document order, like Word and the React reference's
//! auto-numbering; ones a parsed document carried keep their (empty) text — see below. The
//! layout engine draws no mark of its own for a `footnote_rid` run, so the run carries its
//! number as superscript text: what Word renders for the reference.
//!
//! An endnote has no model — no `DocxRun::endnote_rid`, no `endnotes_raw` — so `insert-endnote`
//! lands the reference MARK Word shows and nothing else: a superscript run with the endnote's
//! number (lowercase roman, Word's default), tagged with Word's `EndnoteReference` character
//! style on the verbatim `rPr` so the op can count its own (and Word's) marks. A display mark:
//! no part, no note text (a `value` is refused, not dropped). The host's status says so.
//!
//! Add op NAMES here (and nowhere else). Never edit `lib.rs`'s arms — call its `pub(crate)`
//! helpers (`paragraph_at_mut`, `split_run_at`, `advance_cursor`, …) through [`OpCtx`]; `lib.rs`
//! stores the body, clears a consumed selection and re-lays out after you return.
//! Contract: a missing paragraph / malformed part is an `Err` whose text does NOT start with the
//! op name; unit tests live in [`notes_tests`] (inline — this family's file).
use super::OpCtx;
use crate::{
    advance_cursor, flat_paragraphs, paragraph_at_mut, selection_bounds, split_run_at, BlockPath,
};
use wo_ooxml::model::{DocxBlock, DocxBody, DocxParagraph, DocxRun, VerticalAlignment};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &["insert-footnote", "insert-endnote"];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-footnote" => insert_footnote(value.trim(), ctx),
        "insert-endnote" => insert_endnote(value.trim(), ctx),
        _ => Err(format!("unknown op for the notes family: `{op}`")),
    }
}

// ── the pieces ──────────────────────────────────────────────────────────────────────────

/// Where a reference lands: right after the selected text when there is a selection (Word's
/// rule), else at the caret — `(flat paragraph, char offset)`.
fn insertion_point(ctx: &OpCtx) -> (usize, usize) {
    match ctx.ranged {
        Some(anchor) => {
            let (_, _, ep, ec) = selection_bounds(anchor, ctx.cursor);
            (ep, ec)
        }
        None => (ctx.cursor.para, ctx.cursor.char_idx),
    }
}

/// The body's paragraphs in layout order — an honest `Err` when the insertion
/// point's paragraph does not exist.
fn paragraphs_at(body: &DocxBody, at: (usize, usize)) -> Result<Vec<BlockPath>, String> {
    let flat = flat_paragraphs(body);
    if flat.get(at.0).is_some() {
        Ok(flat)
    } else {
        Err("there is no paragraph at the caret".into())
    }
}

/// Renumber the marks the ops created — those that carry a number text — in document order
/// (the body's paragraphs flat, then the header's and the footer's), counting EVERY mark
/// including the ones a parsed document carries (which have no text and are left alone: the
/// number is the layout's business there, not this op's). Answers `(marks before `at`, how
/// much the renumbering moved `at`)` — a mark before the insertion point that grows from one
/// digit to two shifts the offset the reference goes in at.
fn renumber(
    body: &mut DocxBody,
    flat: &[BlockPath],
    is_mark: impl Fn(&DocxRun) -> bool,
    number: impl Fn(usize) -> String,
    at: (usize, usize),
) -> (usize, isize) {
    let mut n = 0usize;
    let mut before = 0usize;
    let mut shift = 0isize;
    let mut visit = |pi: usize, runs: &mut [DocxRun]| {
        let mut off = 0usize;
        for run in runs {
            let len = run.text.chars().count();
            if is_mark(run) {
                n += 1;
                let precedes = pi < at.0 || (pi == at.0 && off + len <= at.1);
                // The new reference takes the slot at `at`: what follows it is one further on.
                let new_number = if precedes { n } else { n + 1 };
                if !run.text.is_empty() {
                    let new = number(new_number);
                    if run.text != new {
                        if precedes {
                            shift += new.chars().count() as isize - len as isize;
                        }
                        run.text = new;
                    }
                }
                if precedes {
                    before += 1;
                }
            }
            off += len;
        }
    };
    for (pi, path) in flat.iter().enumerate() {
        if let Some(para) = paragraph_at_mut(body, *path) {
            visit(pi, &mut para.runs);
        }
    }
    // Header and footer paragraphs follow the body's; nothing is ever inserted after them.
    for hf in [body.header.as_mut(), body.footer.as_mut()]
        .into_iter()
        .flatten()
    {
        for block in &mut hf.blocks {
            if let DocxBlock::Paragraph(DocxParagraph { runs, .. }) = block {
                visit(usize::MAX, runs);
            }
        }
    }
    (before, shift)
}

/// Put `run` into flat paragraph `at.0` at `at.1` (moved by `shift`), splitting the run that
/// holds the offset inside — where typed text would go, before any zero-width marker there.
/// Answers where the caret belongs: right past the run.
fn place(
    body: &mut DocxBody,
    flat: &[BlockPath],
    at: (usize, usize),
    shift: isize,
    run: DocxRun,
) -> (usize, usize) {
    let off = (at.1 as isize + shift).max(0) as usize;
    // The run's own length: an endnote's "iii" moves the caret three on.
    let len = run.text.chars().count();
    if let Some(para) = flat.get(at.0).and_then(|p| paragraph_at_mut(body, *p)) {
        let i = split_run_at(para, off, false);
        para.runs.insert(i, run);
    }
    (at.0, off + len)
}

// ── footnotes ───────────────────────────────────────────────────────────────────────────

/// The `<w:footnotes>` part as Word writes it for a new document, up to the notes: the two
/// separator footnotes (ids −1 and 0) every footnotes part carries.
const FOOTNOTES_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:footnotes xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\n\
<w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" \
w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"2\"/></w:rPr><w:separator/></w:r></w:p>\
</w:footnote>\n\
<w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:pPr><w:spacing w:after=\"0\" \
w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:sz w:val=\"2\"/></w:rPr>\
<w:continuationSeparator/></w:r></w:p></w:footnote>\n";

/// A footnote at the caret: the reference run (its number as superscript text, `footnote_rid`)
/// plus the note in the part. The id is one past the highest anywhere — the references in the
/// document and the `<w:footnote>` elements of the part — so a note never collides.
fn insert_footnote(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let at = insertion_point(ctx);
    let flat = paragraphs_at(ctx.body, at)?;
    let id = next_footnote_id(ctx.body);
    // The part first: a malformed one refuses before anything else moved.
    add_footnote(ctx.body, id, text)?;
    let (before, shift) = renumber(
        ctx.body,
        &flat,
        |run| run.footnote_rid.is_some(),
        |n| n.to_string(),
        at,
    );
    let run = DocxRun {
        text: (before + 1).to_string(),
        vertical_alignment: Some(VerticalAlignment::Superscript),
        footnote_rid: Some(id.to_string()),
        ..Default::default()
    };
    let (para, char_idx) = place(ctx.body, &flat, at, shift, run);
    advance_cursor(ctx.doc_handle, para, char_idx);
    Ok(())
}

/// The next footnote id: one past the highest `footnote_rid` in the document (header and
/// footer included) and the highest `<w:footnote w:id>` in the part — 1 for a fresh document.
fn next_footnote_id(body: &DocxBody) -> i64 {
    let numeric = |s: &str| s.parse::<i64>().ok().unwrap_or(0);
    let mut max = 0i64;
    for path in flat_paragraphs(body) {
        if let Some(para) = crate::paragraph_at(body, path) {
            max = max.max(
                para.runs
                    .iter()
                    .filter_map(|r| r.footnote_rid.as_deref().map(numeric))
                    .max()
                    .unwrap_or(0),
            );
        }
    }
    for hf in [body.header.as_ref(), body.footer.as_ref()]
        .into_iter()
        .flatten()
    {
        for para in hf.blocks.iter().filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        }) {
            max = max.max(
                para.runs
                    .iter()
                    .filter_map(|r| r.footnote_rid.as_deref().map(numeric))
                    .max()
                    .unwrap_or(0),
            );
        }
    }
    for id in footnote_ids_in(body.footnotes_raw.as_deref().unwrap_or("")) {
        max = max.max(id);
    }
    max + 1
}

/// The `w:id` of every `<w:footnote …>` element in the verbatim part (`<w:footnoteReference>`
/// and friends are not elements of the part; only a `<w:footnote` followed by a space, `>` or
/// a newline counts).
fn footnote_ids_in(raw: &str) -> Vec<i64> {
    const TAG: &str = "<w:footnote";
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(i) = rest.find(TAG) {
        let after = &rest[i + TAG.len()..];
        rest = after;
        match after.as_bytes().first() {
            Some(b' ') | Some(b'>') | Some(b'\n') | Some(b'\r') | Some(b'\t') => {}
            _ => continue,
        }
        let tag = after.split('>').next().unwrap_or(after);
        if let Some(id) = tag
            .split("w:id=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .and_then(|s| s.parse::<i64>().ok())
        {
            out.push(id);
        }
    }
    out
}

/// The note `id` in the part: the template with it when the document has no part yet, else
/// right before the part's closing tag. A part without `</w:footnotes>` is refused.
fn add_footnote(body: &mut DocxBody, id: i64, text: &str) -> Result<(), String> {
    let note = footnote_xml(id, text);
    match body.footnotes_raw.as_mut() {
        None => {
            body.footnotes_raw = Some(format!("{FOOTNOTES_HEAD}{note}\n</w:footnotes>"));
            Ok(())
        }
        Some(raw) => {
            let at = raw.rfind("</w:footnotes>").ok_or_else(|| {
                "the document's footnotes part has no closing </w:footnotes> — the note cannot be added".to_string()
            })?;
            raw.insert_str(at, &note);
            Ok(())
        }
    }
}

/// Word's shape for a note: a tight paragraph whose first run is the `<w:footnoteRef/>` mark
/// (Word renders the note's number there) in superscript, then the text — nothing after the
/// mark for an empty note.
fn footnote_xml(id: i64, text: &str) -> String {
    let mut xml = format!(
        "<w:footnote w:id=\"{id}\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" \
         w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>\
         <w:footnoteRef/></w:r>"
    );
    if !text.is_empty() {
        xml.push_str("<w:r><w:t xml:space=\"preserve\">");
        xml.push_str(&escape_xml(text));
        xml.push_str("</w:t></w:r>");
    }
    xml.push_str("</w:p></w:footnote>");
    xml
}

/// The five characters an XML text cannot carry raw.
fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

// ── endnotes ────────────────────────────────────────────────────────────────────────────

/// Word's own tag for an endnote reference run — the `EndnoteReference` character style — on
/// the verbatim `rPr`, which the typed model has no endnote marker to replace. The superscript
/// rides in the same `rPr`: a verbatim one is emitted as is, in place of the typed properties.
const ENDNOTE_RPR: &str =
    "<w:rPr><w:rStyle w:val=\"EndnoteReference\"/><w:vertAlign w:val=\"superscript\"/></w:rPr>";

/// An endnote mark this engine (or Word) wrote: the `EndnoteReference` style on its `rPr`.
fn is_endnote_mark(run: &DocxRun) -> bool {
    run.raw_rpr
        .as_deref()
        .is_some_and(|r| r.contains("w:val=\"EndnoteReference\""))
}

/// An endnote at the caret: the reference mark only (a display mark — see the module docs).
/// A note text cannot be kept, so one is refused rather than dropped.
fn insert_endnote(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if !text.is_empty() {
        return Err(
            "the engine has no endnotes part — an endnote is a display mark here and cannot keep a note text".into(),
        );
    }
    let at = insertion_point(ctx);
    let flat = paragraphs_at(ctx.body, at)?;
    let (before, shift) = renumber(ctx.body, &flat, is_endnote_mark, roman, at);
    let run = DocxRun {
        text: roman(before + 1),
        vertical_alignment: Some(VerticalAlignment::Superscript),
        raw_rpr: Some(ENDNOTE_RPR.into()),
        ..Default::default()
    };
    let (para, char_idx) = place(ctx.body, &flat, at, shift, run);
    advance_cursor(ctx.doc_handle, para, char_idx);
    Ok(())
}

/// `n` as a lowercase Roman numeral (i, ii, iii, iv …) — Word's default endnote numbering.
fn roman(n: usize) -> String {
    const DIGITS: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut n = n;
    let mut out = String::new();
    for (value, digits) in DIGITS {
        while n >= value {
            out.push_str(digits);
            n -= value;
        }
    }
    out
}

#[cfg(test)]
mod notes_tests {
    //! Unit tests of the notes family engine ops.

    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::{OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A body with one paragraph carrying `text`, the op context's caret at `char_idx`. Every
    /// context gets its own handle: the cursor store is global and the tests run in parallel.
    fn ctx_with(text: &'static str, char_idx: usize) -> OpCtx<'static> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(HANDLE);
        let handle = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        OpCtx {
            doc_handle: handle,
            body: Box::leak(Box::new(DocxBody {
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: text.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })],
                ..Default::default()
            })),
            cursor: CursorPos {
                para: 0,
                char_idx,
                ..Default::default()
            },
            ranged: None,
        }
    }

    /// Where the per-context handles start (above every real document handle).
    const HANDLE: u32 = 0x4E0E_0001;

    /// The first block as a paragraph.
    fn para(body: &DocxBody) -> &DocxParagraph {
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("first block is a paragraph"),
        }
    }

    /// The first block as a paragraph, to edit.
    fn para_mut(body: &mut DocxBody) -> &mut DocxParagraph {
        match &mut body.blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("first block is a paragraph"),
        }
    }

    /// `(text, footnote_rid, superscript)` of every run, in order.
    fn runs(body: &DocxBody) -> Vec<(String, Option<String>, bool)> {
        para(body)
            .runs
            .iter()
            .map(|r| {
                (
                    r.text.clone(),
                    r.footnote_rid.clone(),
                    r.vertical_alignment == Some(VerticalAlignment::Superscript),
                )
            })
            .collect()
    }

    /// The notes of the part: the `<w:footnote w:id="N">` elements in order (the two
    /// separators excluded).
    fn notes(raw: &str) -> Vec<String> {
        raw.split("<w:footnote ")
            .skip(1)
            .filter(|c| !c.starts_with("w:type="))
            .map(|c| {
                format!(
                    "<w:footnote {}",
                    c.split("</w:footnote>").next().unwrap_or(c)
                )
            })
            .collect()
    }

    #[test]
    fn a_footnote_lands_at_the_caret() {
        let mut ctx = ctx_with("abc def", 3);
        apply("insert-footnote", "", &mut ctx).expect("insert");
        assert_eq!(
            runs(ctx.body),
            vec![
                ("abc".into(), None, false),
                ("1".into(), Some("1".into()), true),
                (" def".into(), None, false),
            ]
        );
        let raw = ctx
            .body
            .footnotes_raw
            .as_deref()
            .expect("the part is written");
        assert!(raw.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"));
        assert!(
            raw.contains("<w:footnote w:type=\"separator\" w:id=\"-1\">"),
            "{raw}"
        );
        assert!(
            raw.contains("<w:footnote w:type=\"continuationSeparator\" w:id=\"0\">"),
            "{raw}"
        );
        assert!(raw.trim_end().ends_with("</w:footnotes>"), "{raw}");
        // An empty note is Word's fresh note: the mark and nothing after it.
        assert_eq!(
            notes(raw),
            vec![
                "<w:footnote w:id=\"1\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteRef/></w:r></w:p>"
            ]
        );
        // The caret sits right past the reference: typing continues after it.
        let caret = crate::get_cursor(ctx.doc_handle);
        assert_eq!((caret.para, caret.char_idx), (0, 4));
    }

    #[test]
    fn the_note_text_lands_in_the_part_escaped() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-footnote", "  See Smith & <co>  ", &mut ctx).expect("insert");
        let raw = ctx.body.footnotes_raw.as_deref().expect("the part");
        assert!(
            raw.contains("<w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\">See Smith &amp; &lt;co&gt;</w:t></w:r>"),
            "{raw}"
        );
        assert_eq!(runs(ctx.body)[1].0, "1", "the number, not the text");
    }

    #[test]
    fn a_selection_puts_the_reference_after_it() {
        let mut ctx = ctx_with("abc def", 4);
        // Selected backwards: the anchor at the end of "def", the caret at its start.
        ctx.ranged = Some(CursorPos {
            para: 0,
            char_idx: 7,
            ..Default::default()
        });
        apply("insert-footnote", "", &mut ctx).expect("insert");
        assert_eq!(
            runs(ctx.body),
            vec![
                ("abc def".into(), None, false),
                ("1".into(), Some("1".into()), true),
            ]
        );
        let caret = crate::get_cursor(ctx.doc_handle);
        assert_eq!((caret.para, caret.char_idx), (0, 8));
    }

    #[test]
    fn the_number_follows_the_document_order() {
        let mut ctx = ctx_with("abc def", 7);
        apply("insert-footnote", "", &mut ctx).expect("insert");
        // A second one at the start of the line: it is number 1, the first becomes 2.
        ctx.cursor.char_idx = 0;
        apply("insert-footnote", "", &mut ctx).expect("insert");
        assert_eq!(
            runs(ctx.body),
            vec![
                ("1".into(), Some("2".into()), true),
                ("abc def".into(), None, false),
                ("2".into(), Some("1".into()), true),
            ]
        );
        let raw = ctx.body.footnotes_raw.as_deref().expect("the part");
        assert!(raw.contains("<w:footnote w:id=\"1\">"), "{raw}");
        assert!(raw.contains("<w:footnote w:id=\"2\">"), "{raw}");
        assert_eq!(notes(raw).len(), 2, "two notes in the part");
        // The caret is past the new reference at the line start.
        let caret = crate::get_cursor(ctx.doc_handle);
        assert_eq!((caret.para, caret.char_idx), (0, 1));
    }

    #[test]
    fn parsed_references_count_and_stay_untouched() {
        // The shape the parser makes of a Word reference: the id, no text.
        let mut ctx = ctx_with("", 0);
        para_mut(ctx.body).runs = vec![
            DocxRun {
                footnote_rid: Some("5".into()),
                ..Default::default()
            },
            DocxRun {
                text: "abc".into(),
                ..Default::default()
            },
        ];
        ctx.cursor.char_idx = 3;
        apply("insert-footnote", "", &mut ctx).expect("insert");
        assert_eq!(
            runs(ctx.body),
            vec![
                ("".into(), Some("5".into()), false),
                ("abc".into(), None, false),
                ("2".into(), Some("6".into()), true),
            ],
            "number 2 (the parsed one is first), id one past the highest"
        );
        let raw = ctx.body.footnotes_raw.as_deref().expect("the part");
        assert!(raw.contains("<w:footnote w:id=\"6\">"), "{raw}");
    }

    #[test]
    fn an_existing_part_gains_the_note() {
        let mut ctx = ctx_with("abc", 3);
        ctx.body.footnotes_raw = Some(format!(
            "{FOOTNOTES_HEAD}<w:footnote w:id=\"3\"><w:p><w:r><w:t>Old</w:t></w:r></w:p></w:footnote>\n</w:footnotes>"
        ));
        apply("insert-footnote", "New", &mut ctx).expect("insert");
        let raw = ctx.body.footnotes_raw.as_deref().expect("the part");
        let old = raw
            .find("<w:footnote w:id=\"3\">")
            .expect("the old note stays");
        let new = raw.find("<w:footnote w:id=\"4\">").expect("the new note");
        let close = raw.rfind("</w:footnotes>").expect("the closing tag");
        assert!(
            old < new && new < close,
            "the note goes in before the close: {raw}"
        );
        assert!(
            raw.contains("<w:t xml:space=\"preserve\">New</w:t>"),
            "{raw}"
        );
        assert_eq!(runs(ctx.body)[1].1.as_deref(), Some("4"));
    }

    #[test]
    fn a_malformed_part_refuses_before_anything_moves() {
        let mut ctx = ctx_with("abc", 3);
        ctx.body.footnotes_raw = Some("<w:footnotes><w:footnote w:id=\"1\">".into());
        let e = apply("insert-footnote", "", &mut ctx).expect_err("refused");
        assert!(e.contains("no closing"), "{e}");
        assert!(!e.starts_with("insert-footnote"), "{e}");
        assert_eq!(runs(ctx.body).len(), 1, "no reference landed");
    }

    #[test]
    fn no_paragraph_is_refused() {
        let mut ctx = ctx_with("abc", 0);
        ctx.cursor.para = 9;
        let e = apply("insert-footnote", "", &mut ctx).expect_err("refused");
        assert_eq!(e, "there is no paragraph at the caret");
        let e = apply("insert-endnote", "", &mut ctx).expect_err("refused");
        assert_eq!(e, "there is no paragraph at the caret");
        assert!(ctx.body.footnotes_raw.is_none(), "no part was written");
    }

    #[test]
    fn the_footnote_serializes_as_ooxml() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-footnote", "Note", &mut ctx).expect("insert");
        let parts = serialized(ctx.body);
        let doc = &parts["word/document.xml"];
        assert!(
            doc.contains("<w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteReference w:id=\"1\"/><w:t xml:space=\"preserve\">1</w:t></w:r>"),
            "{doc}"
        );
        let footnotes = &parts["word/footnotes.xml"];
        assert!(footnotes.contains("<w:footnote w:id=\"1\">"), "{footnotes}");
        assert!(footnotes.contains("<w:footnoteRef/>"), "{footnotes}");
        assert!(
            footnotes.contains("<w:t xml:space=\"preserve\">Note</w:t>"),
            "{footnotes}"
        );
        assert!(
            parts["[Content_Types].xml"].contains("PartName=\"/word/footnotes.xml\""),
            "the content type override"
        );
        assert!(
            parts["word/_rels/document.xml.rels"]
                .contains("relationships/footnotes\" Target=\"footnotes.xml\""),
            "the relationship"
        );
    }

    #[test]
    fn an_endnote_is_a_display_mark() {
        let mut ctx = ctx_with("abc def", 7);
        apply("insert-endnote", "", &mut ctx).expect("insert");
        assert_eq!(
            runs(ctx.body),
            vec![("abc def".into(), None, false), ("i".into(), None, true),]
        );
        let mark = &para(ctx.body).runs[1];
        assert!(
            is_endnote_mark(mark),
            "tagged with Word's style: {:?}",
            mark.raw_rpr
        );
        assert_eq!(mark.raw_rpr.as_deref(), Some(ENDNOTE_RPR));
        assert!(ctx.body.footnotes_raw.is_none(), "no part for an endnote");
        let caret = crate::get_cursor(ctx.doc_handle);
        assert_eq!((caret.para, caret.char_idx), (0, 8));
        // A second one before it: i, the first becomes ii.
        ctx.cursor.char_idx = 0;
        apply("insert-endnote", "", &mut ctx).expect("insert");
        assert_eq!(
            runs(ctx.body),
            vec![
                ("i".into(), None, true),
                ("abc def".into(), None, false),
                ("ii".into(), None, true),
            ]
        );
        // It serializes as a superscript run carrying Word's style and the number.
        let doc = serialized(ctx.body)["word/document.xml"].clone();
        assert!(
            doc.contains(&format!(
                "<w:r>{ENDNOTE_RPR}<w:t xml:space=\"preserve\">ii</w:t></w:r>"
            )),
            "{doc}"
        );
        assert!(!doc.contains("endnoteReference"), "no endnote model: {doc}");
    }

    #[test]
    fn the_caret_moves_past_a_multi_char_mark() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-endnote", "", &mut ctx).expect("insert");
        ctx.cursor.char_idx = 4;
        apply("insert-endnote", "", &mut ctx).expect("insert");
        // (The caret is at 6: the second mark is two chars.)
        ctx.cursor.char_idx = 6;
        apply("insert-endnote", "", &mut ctx).expect("insert");
        assert_eq!(runs(ctx.body)[3].0, "iii");
        let caret = crate::get_cursor(ctx.doc_handle);
        assert_eq!(
            (caret.para, caret.char_idx),
            (0, 9),
            "past the three-char mark"
        );
    }

    #[test]
    fn an_endnote_refuses_a_note_text() {
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-endnote", "text", &mut ctx).expect_err("refused");
        assert!(e.contains("no endnotes part"), "{e}");
        assert!(!e.starts_with("insert-endnote"), "{e}");
        assert_eq!(runs(ctx.body).len(), 1, "nothing landed");
    }

    #[test]
    fn word_endnote_references_count() {
        // The shape the parser makes of Word's reference: the style on the rPr, no text.
        let mut ctx = ctx_with("abc", 3);
        para_mut(ctx.body).runs.insert(
            0,
            DocxRun {
                raw_rpr: Some("<w:rPr><w:rStyle w:val=\"EndnoteReference\"/></w:rPr>".into()),
                ..Default::default()
            },
        );
        ctx.cursor.char_idx = 3;
        apply("insert-endnote", "", &mut ctx).expect("insert");
        assert_eq!(runs(ctx.body)[2].0, "ii", "Word's reference is the first");
    }

    #[test]
    fn the_helpers() {
        assert_eq!(roman(1), "i");
        assert_eq!(roman(4), "iv");
        assert_eq!(roman(9), "ix");
        assert_eq!(roman(14), "xiv");
        assert_eq!(roman(40), "xl");
        assert_eq!(roman(1994), "mcmxciv");
        assert_eq!(footnote_ids_in("<w:footnotes><w:footnote w:type=\"separator\" w:id=\"-1\"/><w:footnote w:id=\"2\"><w:r><w:footnoteReference w:id=\"2\"/></w:r></w:footnote><w:footnote\n w:id=\"7\"/></w:footnotes>"), vec![-1, 2, 7]);
        assert!(footnote_ids_in("").is_empty());
        assert_eq!(
            escape_xml("a&b<c>\"d\"'e'"),
            "a&amp;b&lt;c&gt;&quot;d&quot;&apos;e&apos;"
        );
        // The part ids feed the next id: 7 here, never a collision.
        let mut ctx = ctx_with("abc", 3);
        ctx.body.footnotes_raw = Some(format!(
            "{FOOTNOTES_HEAD}<w:footnote w:id=\"7\"><w:p/></w:footnote>\n</w:footnotes>"
        ));
        apply("insert-footnote", "", &mut ctx).expect("insert");
        assert_eq!(runs(ctx.body)[1].1.as_deref(), Some("8"));
    }

    /// The docx bytes of `body`, unzipped by part name.
    fn serialized(body: &DocxBody) -> std::collections::BTreeMap<String, String> {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut out = std::collections::BTreeMap::new();
        for i in 0..zip.len() {
            use std::io::Read;
            let mut file = zip.by_index(i).expect("entry");
            let mut s = String::new();
            file.read_to_string(&mut s).expect("utf-8");
            out.insert(file.name().unwrap().into_owned(), s);
        }
        out
    }
}

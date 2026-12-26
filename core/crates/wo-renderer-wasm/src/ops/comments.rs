//! Comments — engine ops of the comments family (`crate::ops`).
//!
//! Scope: anchored ranges (`CommentAnchor` Start/End marker runs — the serializer hoists them
//! to `<w:commentRangeStart>` / `<w:commentRangeEnd>` + `<w:commentReference>`, zero-width in
//! the layout) and the `DocxBody.comments` catalogue (`word/comments.xml`, `resolved` lives in
//! `word/commentsExtended.xml` as `w15:done`). `insert-comment` puts a comment on the
//! selection (Word's *New Comment*: the React panel refuses a bare caret — there is nothing to
//! anchor); `resolve-comment` toggles a thread's resolved flag; `delete-comment` removes the
//! thread with its anchors. Both take a comment id — or none, which means "the comment at the
//! caret / overlapping the selection" (Word's Review ▸ Delete / Resolve act on the comment the
//! cursor sits in). Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its
//! `pub(crate)` helpers (`flat_paragraphs`, `paragraph_at_mut`, `split_run_at`, …) through
//! [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out after you
//! return. Contract: a missing value, a bare caret or an unknown id is an `Err` whose text does
//! NOT start with the op name; unit tests live in [`comments_tests`].
use super::OpCtx;
use crate::{
    flat_paragraphs, paragraph_at, paragraph_at_mut, selection_bounds, split_run_at, BlockPath,
    CursorPos,
};
use wo_ooxml::model::{Comment, CommentAnchor, DocxBlock, DocxBody, DocxParagraph, DocxRun};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &["insert-comment", "delete-comment", "resolve-comment"];

/// The author a new comment carries (the React panel's `DEFAULT_AUTHOR`).
pub const AUTHOR: &str = "Current User";

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-comment" => insert_comment(value, ctx),
        "delete-comment" => delete_comment(value, ctx),
        "resolve-comment" => resolve_comment(value, ctx),
        _ => Err(format!("unknown op for the comments family: `{op}`")),
    }
}

/// A comment with `value` as its text, anchored to the selection: Start / End marker runs at
/// the range boundaries (a run splits where a boundary falls inside it, as for bookmarks) and
/// the catalogue entry. The selection must be real — a bare caret has nothing to comment on.
fn insert_comment(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    // The value is the plain text (the old contract) or a JSON object
    // `{text, author?}` — the panel's Author field (@-mention class). An author
    // not given keeps the session identity (`AUTHOR`).
    let (text, author) = match value.trim().parse::<serde_json::Value>() {
        Ok(serde_json::Value::Object(map)) => {
            let text = map
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let author = map
                .get("author")
                .and_then(|a| a.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            (text, author)
        }
        _ => (value.trim().to_string(), None),
    };
    if text.is_empty() {
        return Err("type the comment text".into());
    }
    let Some(anchor) = ctx.ranged else {
        return Err("select the text to comment first".into());
    };
    let (sp, sc, ep, ec) = selection_bounds(anchor, ctx.cursor);
    let id = next_comment_id(ctx.body);
    let flat = flat_paragraphs(ctx.body);
    // Start first, then End: the End lands past the zero-width runs already at its offset, so
    // a Start placed there later never sits inside this range.
    put_marker(ctx.body, &flat, sp, sc, CommentAnchor::Start(id.clone()));
    put_marker(ctx.body, &flat, ep, ec, CommentAnchor::End(id.clone()));
    // The tracks as the parser reads them back (the End marker serializes end + reference).
    ctx.body.comment_anchors.push((id.clone(), "start".into()));
    ctx.body.comment_anchors.push((id.clone(), "end".into()));
    ctx.body
        .comment_anchors
        .push((id.clone(), "reference".into()));
    ctx.body.comments.push(Comment {
        id,
        author: author.unwrap_or_else(|| AUTHOR.into()),
        date: now_iso(),
        text,
        resolved: false,
        parent_id: None,
    });
    Ok(())
}

/// Remove the thread(s) `value` names — or the ones at the caret: the catalogue entries (with
/// their replies), the anchor tracks and every marker run of the id.
fn delete_comment(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    for id in target_ids(value, ctx)? {
        ctx.body
            .comments
            .retain(|c| c.id != id && c.parent_id.as_deref() != Some(id.as_str()));
        ctx.body.comment_anchors.retain(|(cid, _)| *cid != id);
        for para in all_paragraphs_mut(ctx.body) {
            para.runs.retain(|r| !marks_comment(&r.comment_anchor, &id));
            if para.runs.is_empty() {
                para.runs.push(DocxRun::default());
            }
        }
    }
    Ok(())
}

/// Toggle the resolved flag of the thread(s) `value` names — or the ones at the caret (the
/// React panel's Resolve / Unresolve is one toggle).
fn resolve_comment(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    for id in target_ids(value, ctx)? {
        if let Some(c) = ctx.body.comments.iter_mut().find(|c| c.id == id) {
            c.resolved = !c.resolved;
        }
    }
    Ok(())
}

/// The ids an op acts on: the one in `value` (which must exist), or — blank — the comments
/// whose anchored range holds the caret or overlaps the selection (there must be one).
fn target_ids(value: &str, ctx: &OpCtx) -> Result<Vec<String>, String> {
    let id = value.trim();
    if !id.is_empty() {
        return if ctx.body.comments.iter().any(|c| c.id == id) {
            Ok(vec![id.to_string()])
        } else {
            Err(format!("there is no comment `{id}`"))
        };
    }
    let ids = comments_at(ctx.body, ctx.cursor, ctx.ranged);
    if ids.is_empty() {
        Err("there is no comment at the caret".into())
    } else {
        Ok(ids)
    }
}

/// The comments whose anchored range holds the caret — or overlaps `[sp, sc]..=[ep, ec]` — in
/// document order: the marker runs are walked with the char offset they sit at; a Start opens
/// a range the matching End (or a lone Reference) closes. A Start never closed runs to the
/// end of its paragraph.
fn comments_at(body: &DocxBody, cursor: CursorPos, ranged: Option<CursorPos>) -> Vec<String> {
    let (sp, sc, ep, ec) = ranged.map(|a| selection_bounds(a, cursor)).unwrap_or((
        cursor.para,
        cursor.char_idx,
        cursor.para,
        cursor.char_idx,
    ));
    let mut open: Vec<(String, usize, usize)> = Vec::new(); // (id, para, char)
    let mut hits: Vec<String> = Vec::new();
    for (pi, path) in flat_paragraphs(body).iter().enumerate() {
        let Some(para) = paragraph_at(body, *path) else {
            continue;
        };
        let mut pos = 0usize;
        for run in &para.runs {
            match &run.comment_anchor {
                Some(CommentAnchor::Start(id)) => open.push((id.clone(), pi, pos)),
                Some(CommentAnchor::End(id)) | Some(CommentAnchor::Reference(id)) => {
                    if let Some(k) = open.iter().rposition(|(i, _, _)| i == id) {
                        let (_, start_pi, start_pos) = open.remove(k);
                        if (start_pi, start_pos) <= (ep, ec) && (sp, sc) <= (pi, pos) {
                            hits.push(id.clone());
                        }
                    }
                }
                None => {}
            }
            pos += run.text.chars().count();
        }
    }
    for (id, start_pi, start_pos) in open {
        if (start_pi, start_pos) <= (ep, ec) && (sp, sc) <= (start_pi, usize::MAX) {
            hits.push(id);
        }
    }
    hits
}

/// Does `anchor` mark the comment `id`?
fn marks_comment(anchor: &Option<CommentAnchor>, id: &str) -> bool {
    matches!(
        anchor,
        Some(CommentAnchor::Start(a)) | Some(CommentAnchor::End(a)) | Some(CommentAnchor::Reference(a))
            if a == id
    )
}

/// The next free numeric comment id: one past the highest the catalogue knows (the first is 1,
/// like a bookmark's id).
fn next_comment_id(body: &DocxBody) -> String {
    (body
        .comments
        .iter()
        .filter_map(|c| c.id.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1)
    .to_string()
}

/// Put a comment marker run into flat paragraph `pi` at char offset `off`, splitting the run
/// that holds the offset inside it (OOXML markers live between runs). An End lands past the
/// zero-width runs already at its offset — after a Start placed there.
fn put_marker(
    body: &mut DocxBody,
    flat: &[BlockPath],
    pi: usize,
    off: usize,
    anchor: CommentAnchor,
) {
    let Some(para) = flat.get(pi).and_then(|p| paragraph_at_mut(body, *p)) else {
        return;
    };
    let i = split_run_at(para, off, matches!(anchor, CommentAnchor::End(_)));
    para.runs.insert(
        i,
        DocxRun {
            comment_anchor: Some(anchor),
            ..Default::default()
        },
    );
}

/// Every paragraph of the body blocks, tables' cells included.
fn all_paragraphs_mut(body: &mut DocxBody) -> impl Iterator<Item = &mut DocxParagraph> {
    body.blocks.iter_mut().flat_map(|b| match b {
        DocxBlock::Paragraph(p) => vec![p],
        DocxBlock::Table(t) => t
            .rows
            .iter_mut()
            .flat_map(|r| r.cells.iter_mut())
            .flat_map(|c| c.paragraphs.iter_mut())
            .collect(),
        DocxBlock::Image(_) => Vec::new(),
    })
}

/// Now as an ISO-8601 UTC timestamp (`w:date`): the JS clock under wasm, the system clock on
/// the host.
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
mod comments_tests {
    //! Unit tests of the comments family engine ops.

    use super::*;
    use wo_ooxml::model::{OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A leaked body with one paragraph carrying `text`.
    fn body<'a>(text: &str) -> &'a mut DocxBody {
        Box::leak(Box::new(DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            ..Default::default()
        }))
    }

    /// The op context over `body`: the caret at `char_idx`, a selection `[char_idx, to)` when
    /// `to` is given.
    fn ctx<'a>(body: &'a mut DocxBody, char_idx: usize, to: Option<usize>) -> OpCtx<'a> {
        let at = |char_idx| CursorPos {
            para: 0,
            char_idx,
            ..Default::default()
        };
        OpCtx {
            doc_handle: u32::MAX,
            body,
            cursor: at(char_idx),
            ranged: to.map(at),
        }
    }

    fn para(body: &DocxBody) -> &DocxParagraph {
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("first block is a paragraph"),
        }
    }

    fn para_mut(body: &mut DocxBody) -> &mut DocxParagraph {
        match &mut body.blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("first block is a paragraph"),
        }
    }

    /// The first paragraph's runs as `text` or `start:N` / `end:N` / `ref:N` markers.
    fn marks(body: &DocxBody) -> Vec<String> {
        para(body)
            .runs
            .iter()
            .map(|r| match &r.comment_anchor {
                Some(CommentAnchor::Start(id)) => format!("start:{id}"),
                Some(CommentAnchor::End(id)) => format!("end:{id}"),
                Some(CommentAnchor::Reference(id)) => format!("ref:{id}"),
                None => r.text.clone(),
            })
            .collect()
    }

    #[test]
    fn a_blank_text_is_refused_and_a_bare_caret_too() {
        let mut c = ctx(body("abc def"), 4, Some(7));
        let e = apply("insert-comment", "   ", &mut c).expect_err("blank is refused");
        assert!(e.contains("type the comment"), "{e}");
        let mut c = ctx(body("abc def"), 4, None);
        let e = apply("insert-comment", "note", &mut c).expect_err("a bare caret is refused");
        assert_eq!(e, "select the text to comment first");
        assert!(c.body.comments.is_empty(), "nothing landed");
        assert_eq!(marks(c.body), vec!["abc def"], "{:?}", marks(c.body));
    }

    #[test]
    fn the_comment_anchors_the_selection() {
        let mut c = ctx(body("abc def"), 4, Some(7));
        apply("insert-comment", "  check this  ", &mut c).expect("insert");
        assert_eq!(
            marks(c.body),
            vec!["abc ", "start:1", "def", "end:1"],
            "{:?}",
            marks(c.body)
        );
        assert_eq!(c.body.comments.len(), 1);
        let first = &c.body.comments[0];
        assert_eq!(
            (
                first.id.as_str(),
                first.author.as_str(),
                first.text.as_str()
            ),
            ("1", AUTHOR, "check this")
        );
        assert!(!first.resolved, "a new thread is open");
        assert!(
            first.date.ends_with('Z') && first.date.contains('T'),
            "{}",
            first.date
        );
        assert_eq!(
            c.body.comment_anchors,
            vec![
                ("1".into(), "start".into()),
                ("1".into(), "end".into()),
                ("1".into(), "reference".into())
            ]
        );
        // The markers are zero-width: the paragraph's text is unchanged.
        let text: String = para(c.body).runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text, "abc def");
        // Whole-word ranges nest: the next comment gets the next id, its markers inside.
        let mut c = ctx(body("abc def"), 0, Some(7));
        apply("insert-comment", "outer", &mut c).expect("insert");
        apply("insert-comment", "inner", &mut c).expect("insert");
        assert_eq!(
            marks(c.body),
            vec!["start:2", "start:1", "abc def", "end:1", "end:2"],
            "{:?}",
            marks(c.body)
        );
        assert_eq!(
            c.body
                .comments
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["1", "2"]
        );
    }

    #[test]
    fn the_comment_serializes_as_word_writes_it() {
        let mut c = ctx(body("abc def"), 4, Some(7));
        apply("insert-comment", "check <this>", &mut c).expect("insert");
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
        let mut read = |name: &str| -> String {
            use std::io::Read;
            let mut s = String::new();
            zip.by_name(name)
                .expect(name)
                .read_to_string(&mut s)
                .expect("utf-8");
            s
        };
        let document = read("word/document.xml");
        assert!(
            document.contains(
                "<w:commentRangeStart w:id=\"1\"/><w:r><w:t xml:space=\"preserve\">def</w:t></w:r>\
                 <w:commentRangeEnd w:id=\"1\"/><w:r><w:commentReference w:id=\"1\"/></w:r>"
            ),
            "{document}"
        );
        let comments = read("word/comments.xml");
        assert!(
            comments.contains("<w:comment w:id=\"1\" w:author=\"Current User\" w:date=\""),
            "{comments}"
        );
        assert!(
            comments.contains("<w:t>check &lt;this&gt;</w:t>"),
            "{comments}"
        );
        let ext = read("word/commentsExtended.xml");
        assert!(
            ext.contains("<w15:commentEx w15:paraId=\"1\" w15:done=\"0\"/>"),
            "{ext}"
        );
        apply("resolve-comment", "1", &mut c).expect("resolve");
        let doc = OoxmlDocument {
            docx_body: Some(c.body.clone()),
            ..doc
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut ext = String::new();
        use std::io::Read;
        zip.by_name("word/commentsExtended.xml")
            .expect("ext")
            .read_to_string(&mut ext)
            .expect("utf-8");
        assert!(ext.contains("w15:done=\"1\""), "{ext}");
    }

    #[test]
    fn resolve_toggles_by_id_and_at_the_caret() {
        let b = body("abc def");
        let mut c = ctx(b, 0, Some(7));
        apply("insert-comment", "first", &mut c).expect("insert");
        apply("insert-comment", "second", &mut c).expect("insert");
        // By id.
        apply("resolve-comment", "1", &mut c).expect("resolve");
        let flags = |b: &DocxBody| b.comments.iter().map(|c| c.resolved).collect::<Vec<_>>();
        assert_eq!(flags(c.body), vec![true, false]);
        // Blank value: the comments at the caret (offset 3 lies inside both ranges).
        let mut caret = ctx(c.body, 3, None);
        apply("resolve-comment", "", &mut caret).expect("resolve at caret");
        assert_eq!(flags(caret.body), vec![false, true], "both threads toggled");
        // A selection reaching into a range targets it (both threads span [0, 7)); one wholly
        // past every range does not.
        let mut edge = ctx(caret.body, 6, Some(8));
        apply("resolve-comment", "", &mut edge).expect("overlapping selection");
        assert_eq!(
            flags(edge.body),
            vec![true, false],
            "both threads toggled again"
        );
        let mut past = ctx(edge.body, 8, Some(11));
        let e = apply("delete-comment", "", &mut past).expect_err("past the end");
        assert_eq!(e, "there is no comment at the caret");
        assert_eq!(flags(past.body), vec![true, false], "nothing deleted");
        let e = apply("resolve-comment", "9", &mut past).expect_err("unknown id");
        assert_eq!(e, "there is no comment `9`");
        assert!(!e.starts_with("resolve-comment"));
    }

    #[test]
    fn delete_removes_the_thread_and_its_anchors() {
        let b = body("abc def");
        let mut c = ctx(b, 0, Some(7));
        apply("insert-comment", "first", &mut c).expect("insert");
        apply("insert-comment", "second", &mut c).expect("insert");
        apply("delete-comment", "2", &mut c).expect("delete");
        assert_eq!(
            marks(c.body),
            vec!["start:1", "abc def", "end:1"],
            "{:?}",
            marks(c.body)
        );
        assert_eq!(
            c.body
                .comments
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>(),
            vec!["first"]
        );
        assert_eq!(
            c.body.comment_anchors.len(),
            3,
            "only the first thread's tracks remain"
        );
        // Blank value: the comment at the caret.
        let mut caret = ctx(c.body, 2, None);
        apply("delete-comment", "", &mut caret).expect("delete at caret");
        assert_eq!(
            marks(caret.body),
            vec!["abc def"],
            "{:?}",
            marks(caret.body)
        );
        assert!(caret.body.comments.is_empty());
        assert!(caret.body.comment_anchors.is_empty());
        let e = apply("delete-comment", "", &mut caret).expect_err("nothing left");
        assert_eq!(e, "there is no comment at the caret");
        let e = apply("delete-comment", "1", &mut caret).expect_err("gone");
        assert_eq!(e, "there is no comment `1`");
    }

    #[test]
    fn a_reply_goes_with_its_parent_and_a_marker_only_paragraph_keeps_a_run() {
        let b = body("abc def ghi");
        let mut c = ctx(b, 4, Some(7));
        apply("insert-comment", "on def", &mut c).expect("insert");
        c.body.comments.push(Comment {
            id: "2".into(),
            author: AUTHOR.into(),
            date: String::new(),
            text: "a reply".into(),
            resolved: false,
            parent_id: Some("1".into()),
        });
        // A selection touching the range's edge [7, 9) overlaps it.
        let mut sel = ctx(c.body, 7, Some(9));
        apply("delete-comment", "", &mut sel).expect("delete");
        assert!(
            sel.body.comments.is_empty(),
            "the reply went with its parent"
        );
        // The split runs stay split; only the markers are gone.
        assert_eq!(
            marks(sel.body),
            vec!["abc ", "def", " ghi"],
            "{:?}",
            marks(sel.body)
        );
        // A selection wholly after the range leaves it alone.
        let b = body("abc def ghi");
        let mut c = ctx(b, 4, Some(7));
        apply("insert-comment", "on def", &mut c).expect("insert");
        let mut after = ctx(c.body, 8, Some(11));
        let e = apply("delete-comment", "", &mut after).expect_err("no overlap");
        assert_eq!(e, "there is no comment at the caret");
        assert_eq!(
            marks(after.body),
            vec!["abc ", "start:1", "def", "end:1", " ghi"],
            "{:?}",
            marks(after.body)
        );
        // A paragraph reduced to its markers alone keeps an (empty) run.
        let mut bare = ctx(body("x"), 0, Some(1));
        apply("insert-comment", "all", &mut bare).expect("insert");
        for r in para_mut(bare.body).runs.iter_mut() {
            r.text.clear();
        }
        apply("delete-comment", "1", &mut bare).expect("delete");
        assert_eq!(para(bare.body).runs.len(), 1, "one empty run");
        assert!(para(bare.body).runs[0].comment_anchor.is_none());
    }

    /// Every op refuses a blank value on a body with nothing to act on (the family contract
    /// `ops::mod`'s `stubs_answer_honestly` relies on) and an unknown op name is refused.
    #[test]
    fn honest_errs_never_start_with_the_op_name() {
        for op in OPS {
            let mut c = ctx(body("abc"), 0, None);
            let e = apply(op, "", &mut c).expect_err("nothing to do");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(!e.contains(" ok "), "{op}: {e}");
        }
        let mut c = ctx(body("abc"), 0, None);
        let e = apply("insert-annotation", "x", &mut c).expect_err("unknown op");
        assert!(e.contains("unknown op"), "{e}");
    }

    #[test]
    fn the_iso_stamp_is_a_utc_timestamp() {
        assert_eq!(epoch_to_iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            epoch_to_iso(951_782_400),
            "2000-02-29T00:00:00Z",
            "leap day"
        );
        assert_eq!(epoch_to_iso(1_767_225_599), "2025-12-31T23:59:59Z");
        assert_eq!(epoch_to_iso(1_767_225_600), "2026-01-01T00:00:00Z");
        assert!(now_iso().ends_with('Z'), "a stamp on the host too");
    }
}

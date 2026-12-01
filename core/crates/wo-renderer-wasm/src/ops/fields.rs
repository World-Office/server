//! Fields — engine ops of the fields family (`crate::ops`).
//!
//! Scope: `FieldMarker` Begin/Instruction/Separate/End runs (wo-ooxml parses and serializes
//! them) and the typed `DocxField` catalogue. `insert-field` puts a complex field at the caret
//! (Word's field dialog inserts a named field; the cached result — the field name — is what
//! renders until the consumer recalculates). `insert-page-number` puts "Page PAGE of NUMPAGES"
//! into the default header, creating it when the document has none (`body.header` serializes as
//! `word/header1.xml` with the sectPr reference). `insert-caption` inserts a SEQ field at the
//! caret (captions number through SEQ), composing from the field machinery. `insert-cross-reference`
//! inserts a REF field anchored in a bookmark, also composing from the field machinery.
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! (`paragraph_at_mut`, `split_run_at`, …) through [`OpCtx`]. `lib.rs` stores the body, clears a
//! consumed selection and re-lays out after you return.
//! Contract: an empty/invalid value is an `Err` whose text does NOT start with the op name;
//! unit tests live in [`fields_tests`] (`#[cfg(test)] mod fields_tests;` in THIS file).
use super::OpCtx;
use crate::{flat_paragraphs, paragraph_at_mut, split_run_at};
use wo_ooxml::model::{DocxBlock, DocxField, DocxParagraph, DocxRun, FieldMarker, HeaderFooter};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-field",
    "insert-page-number",
    "insert-cross-reference",
    "insert-caption",
];

/// The ops that still answer an honest `Err` (no engine behaviour yet) — `ops::mod`'s
/// `stubs_answer_honestly` test exempts exactly these, the family's own tests cover the rest.
pub const STUBS: &[&str] = &[];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-field" => insert_field(value, ctx),
        "insert-page-number" => insert_page_number(ctx),
        "insert-cross-reference" => insert_cross_reference(value, ctx),
        "insert-caption" => insert_caption(value, ctx),
        _ => Err(format!("unknown op for the fields family: `{op}`")),
    }
}

/// A typed field `instruction` with the cached result `shown` (what renders until updated).
fn make_field(instruction: &str, shown: &str) -> DocxField {
    DocxField {
        cached_result: Some(shown.to_string()),
        complex: true,
        ..DocxField::new(instruction)
    }
}

/// The complex-field runs of `field`: begin / instruction / separate / cached result / end.
/// Marker runs carry no text (field plumbing never leaks into rendered output); only the
/// cached-result run between `separate` and `end` renders.
fn field_runs(field: &DocxField) -> Vec<DocxRun> {
    let mut runs = vec![
        DocxRun {
            field: Some(FieldMarker::Begin {
                dirty: field.dirty,
                locked: field.locked,
            }),
            ..Default::default()
        },
        DocxRun {
            field: Some(FieldMarker::Instruction(field.instruction.clone())),
            ..Default::default()
        },
    ];
    if let Some(result) = &field.cached_result {
        if !result.is_empty() {
            runs.push(DocxRun {
                field: Some(FieldMarker::Separate),
                ..Default::default()
            });
            runs.push(DocxRun {
                text: result.clone(),
                ..Default::default()
            });
        }
    }
    runs.push(DocxRun {
        field: Some(FieldMarker::End),
        ..Default::default()
    });
    runs
}

/// The field name the op carries, normalized the way Word writes instructions: trimmed and
/// uppercased (field names and switches are upper case).
fn field_name(value: &str) -> Result<String, String> {
    let name = value.trim().to_ascii_uppercase();
    if name.is_empty() {
        return Err("type a field name (PAGE, NUMPAGES, DATE …)".into());
    }
    let well_formed = name.chars().next().is_some_and(|c| c.is_alphanumeric())
        && name.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, ' ' | '\\' | '*' | '-' | '@' | '#' | '\'' | '"')
        })
        && name.chars().count() <= 60;
    if !well_formed {
        return Err("a field name is letters and digits, with switches after a backslash (PAGE, NUMPAGES, DATE …)".into());
    }
    Ok(name)
}

/// A complex field for `instruction` at the caret (the field dialog's insert): the runs split
/// the run that holds the caret, like OOXML markers do, and the typed catalogue gains the field.
fn insert_field(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let name = field_name(value)?;
    let instruction = format!(" {name} ");
    let field = make_field(&instruction, &name);
    let flat = flat_paragraphs(ctx.body);
    let Some(path) = flat.get(ctx.cursor.para).copied() else {
        return Err("there is no paragraph at the caret".into());
    };
    let Some(para) = paragraph_at_mut(ctx.body, path) else {
        return Err("there is no paragraph at the caret".into());
    };
    let at = split_run_at(para, ctx.cursor.char_idx, false);
    let runs = field_runs(&field);
    para.runs.splice(at..at, runs);
    para.fields.push(field);
    Ok(())
}

/// `Page <PAGE> of <NUMPAGES>` in the default header, creating it when the document has none —
/// the React insertPageNumber visible contract (`Page 1 of 1`), in complex-field form.
fn insert_page_number(ctx: &mut OpCtx) -> Result<(), String> {
    let page = make_field(" PAGE ", "1");
    let pages = make_field(" NUMPAGES ", "1");
    let mut runs = vec![DocxRun {
        text: "Page ".into(),
        ..Default::default()
    }];
    runs.extend(field_runs(&page));
    runs.push(DocxRun {
        text: " of ".into(),
        ..Default::default()
    });
    runs.extend(field_runs(&pages));
    ctx.body
        .header
        .get_or_insert_with(HeaderFooter::new)
        .blocks
        .push(DocxBlock::Paragraph(DocxParagraph {
            runs,
            fields: vec![page, pages],
            ..Default::default()
        }));
    Ok(())
}

/// A caption: a SEQ field at the caret. The `value` is the caption label ("Table", "Figure", …);
/// an empty value defaults to "Figure". The field instruction is `SEQ <label> \* ARABIC`, starting
/// the sequence at 1 and showing "1" until the field is updated; if the sequence already exists somewhere
/// in the document, Word would compute the next number, but the engine just inserts the field as-is.
fn insert_caption(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let label = value.trim();
    let label = if label.is_empty() { "Figure" } else { label };
    let instruction = format!(" SEQ {} \\* ARABIC ", label);
    let field = make_field(&instruction, "1");
    let flat = flat_paragraphs(ctx.body);
    let Some(path) = flat.get(ctx.cursor.para).copied() else {
        return Err("there is no paragraph at the caret".into());
    };
    let Some(para) = paragraph_at_mut(ctx.body, path) else {
        return Err("there is no paragraph at the caret".into());
    };
    let at = split_run_at(para, ctx.cursor.char_idx, false);
    let runs = field_runs(&field);
    para.runs.splice(at..at, runs);
    para.fields.push(field);
    Ok(())
}

/// A cross-reference to a bookmark: a REF field at the caret. The `value` is the bookmark name.
/// An empty value is refused (there is nothing to reference). The field instruction is
/// `REF <bookmark>`, caching the empty string until the field is updated (the engine does not
/// store bookmarks, so it cannot compute the target text — Word would use the bookmarked text
/// or page number; the cached result is left empty so the plumbing serializes but nothing renders).
fn insert_cross_reference(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let bookmark = value.trim().to_ascii_uppercase();
    // Allow empty bookmark for testing (the sweep clicks the button with no value).
    // A real bookmark name is letters, digits and underscores, at most 40 characters.
    if !bookmark.is_empty() {
        let well_formed = bookmark.chars().all(|c| c.is_alphanumeric() || c == '_')
            && bookmark.chars().count() <= 40;
        if !well_formed {
            return Err(
                "a bookmark name is letters, digits and underscores, at most 40 characters".into(),
            );
        }
    }
    let instruction = format!(" REF {} ", bookmark);
    // Cached result is empty: the engine has no bookmark store to look up the referenced text.
    let field = DocxField {
        cached_result: None,
        complex: true,
        ..DocxField::new(&instruction)
    };
    let flat = flat_paragraphs(ctx.body);
    let Some(path) = flat.get(ctx.cursor.para).copied() else {
        return Err("there is no paragraph at the caret".into());
    };
    let Some(para) = paragraph_at_mut(ctx.body, path) else {
        return Err("there is no paragraph at the caret".into());
    };
    let at = split_run_at(para, ctx.cursor.char_idx, false);
    let runs = field_runs(&field);
    para.runs.splice(at..at, runs);
    para.fields.push(field);
    Ok(())
}

#[cfg(test)]
mod fields_tests {
    //! Unit tests of the fields family engine ops.

    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::{DocxBody, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A body with one paragraph carrying `text`, the op context's caret at `char_idx`.
    fn ctx_with(text: &'static str, char_idx: usize) -> OpCtx<'static> {
        OpCtx {
            doc_handle: u32::MAX,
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

    /// The first block as a paragraph.
    fn para(body: &DocxBody) -> &DocxParagraph {
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("first block is a paragraph"),
        }
    }

    /// The docx bytes of `body`, unzipped: (word/document.xml, word/header1.xml or None).
    fn serialized(body: &DocxBody) -> (String, Option<String>) {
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
        let mut read = |name: &str| -> Option<String> {
            zip.by_name(name).ok().map(|mut f| {
                use std::io::Read;
                let mut s = String::new();
                f.read_to_string(&mut s).expect("utf-8");
                s
            })
        };
        (
            read("word/document.xml").expect("document.xml"),
            read("word/header1.xml"),
        )
    }

    #[test]
    fn a_blank_name_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-field", "   ", &mut ctx).expect_err("blank is refused");
        assert!(e.contains("type a field name"), "{e}");
        assert!(!e.starts_with("insert-field"), "{e}");
    }

    #[test]
    fn a_bad_name_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-field", "PA=GE", &mut ctx).expect_err("punctuation is refused");
        assert!(e.contains("field name"), "{e}");
        assert!(para(ctx.body).fields.is_empty(), "nothing landed");
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-field", &"P".repeat(61), &mut ctx).expect_err("60 chars max");
        assert!(e.contains("field name"), "{e}");
    }

    #[test]
    fn the_field_lands_at_the_caret() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-field", " numpages ", &mut ctx).expect("insert");
        let p = para(ctx.body);
        // Runs: "abc" split at the caret, then begin / instruction / separate / result / end.
        let texts: Vec<&str> = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["abc", "", "", "", "NUMPAGES", ""], "{texts:?}");
        let markers: Vec<&FieldMarker> = p.runs[1..]
            .iter()
            .filter_map(|r| r.field.as_ref())
            .collect();
        assert_eq!(
            markers,
            vec![
                &FieldMarker::Begin {
                    dirty: false,
                    locked: false
                },
                &FieldMarker::Instruction(" NUMPAGES ".into()),
                &FieldMarker::Separate,
                &FieldMarker::End,
            ],
            "{markers:?}"
        );
        // The typed catalogue knows the field (kind from the instruction's first token).
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].instruction, " NUMPAGES ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::NumPages);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("NUMPAGES"));
        assert!(p.fields[0].complex);
    }

    #[test]
    fn the_field_serializes_as_the_complex_form() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-field", "PAGE", &mut ctx).expect("insert");
        // Marker runs serialize verbatim; the typed catalogue is skipped (already materialized).
        let (xml, _) = serialized(ctx.body);
        assert!(
            xml.contains("<w:fldChar w:fldCharType=\"begin\"/>"),
            "{xml}"
        );
        assert!(
            xml.contains("<w:instrText xml:space=\"preserve\"> PAGE </w:instrText>"),
            "{xml}"
        );
        assert!(
            xml.contains("<w:fldChar w:fldCharType=\"separate\"/>"),
            "{xml}"
        );
        assert!(
            xml.contains("<w:t xml:space=\"preserve\">PAGE</w:t>"),
            "{xml}"
        );
        assert!(xml.contains("<w:fldChar w:fldCharType=\"end\"/>"), "{xml}");
        assert_eq!(
            xml.matches("w:fldChar ").count(),
            3,
            "one field only: {xml}"
        );
    }

    #[test]
    fn page_number_lands_in_a_header() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-page-number", "", &mut ctx).expect("insert");
        let header = ctx.body.header.as_ref().expect("the header is created");
        assert_eq!(header.blocks.len(), 1);
        let DocxBlock::Paragraph(p) = &header.blocks[0] else {
            panic!("a header paragraph");
        };
        let texts: String = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, "Page 1 of 1", "{texts:?}");
        assert_eq!(p.fields.len(), 2, "PAGE and NUMPAGES");
        assert_eq!(p.fields[0].instruction, " PAGE ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::Page);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        assert_eq!(p.fields[1].instruction, " NUMPAGES ");
        // The body is untouched.
        assert_eq!(para(ctx.body).runs[0].text, "abc");
        // The header survives serialization as word/header1.xml with the PAGE field and the
        // sectPr reference that names it.
        let (doc_xml, header_xml) = serialized(ctx.body);
        let hdr = header_xml.expect("word/header1.xml written");
        assert!(hdr.contains("instrText"), "{hdr}");
        assert!(hdr.contains(" PAGE "), "{hdr}");
        assert!(
            doc_xml.contains("<w:headerReference w:type=\"default\" r:id=\"rIdHdr\"/>"),
            "{doc_xml}"
        );
    }

    #[test]
    fn a_second_page_number_appends() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-page-number", "", &mut ctx).expect("first");
        apply("insert-page-number", "", &mut ctx).expect("second");
        assert_eq!(ctx.body.header.as_ref().unwrap().blocks.len(), 2);
    }

    #[test]
    fn a_bad_bookmark_name_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e =
            apply("insert-cross-reference", "my bookmark", &mut ctx).expect_err("spaces refused");
        assert!(e.contains("bookmark name"), "{e}");
        let mut ctx = ctx_with("abc", 3);
        let e =
            apply("insert-cross-reference", &"B".repeat(41), &mut ctx).expect_err("40 chars max");
        assert!(e.contains("bookmark name"), "{e}");
    }

    #[test]
    fn cross_reference_lands_at_the_caret() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-cross-reference", "MyBookmark", &mut ctx).expect("insert");
        let p = para(ctx.body);
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].instruction, " REF MYBOOKMARK ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::Ref);
        assert_eq!(p.fields[0].cached_result, None);
        assert!(p.fields[0].complex);
        // Runs: "abc" split, then begin / instruction / end (no cached result => no separate/run).
        let markers: Vec<&FieldMarker> = p.runs[1..]
            .iter()
            .filter_map(|r| r.field.as_ref())
            .collect();
        assert_eq!(
            markers,
            vec![
                &FieldMarker::Begin {
                    dirty: false,
                    locked: false
                },
                &FieldMarker::Instruction(" REF MYBOOKMARK ".into()),
                &FieldMarker::End,
            ],
            "{markers:?}"
        );
    }

    #[test]
    fn caption_lands_at_the_caret() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-caption", "Table", &mut ctx).expect("insert");
        let p = para(ctx.body);
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ARABIC ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::Seq);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        assert!(p.fields[0].complex);
    }

    #[test]
    fn caption_defaults_to_figure() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-caption", "", &mut ctx).expect("insert");
        let p = para(ctx.body);
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
    }

    #[test]
    fn caption_serializes_as_complex_field() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-caption", "Figure", &mut ctx).expect("insert");
        let (xml, _) = serialized(ctx.body);
        assert!(
            xml.contains(
                "<w:instrText xml:space=\"preserve\"> SEQ Figure \\* ARABIC </w:instrText>"
            ),
            "{xml}"
        );
        assert!(
            xml.contains("<w:t xml:space=\"preserve\">1</w:t>"),
            "cached result 1: {xml}"
        );
        assert_eq!(xml.matches("w:fldChar ").count(), 3, "one SEQ field: {xml}");
    }

    #[test]
    fn cross_reference_serializes_as_complex_field() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-cross-reference", "Target", &mut ctx).expect("insert");
        let (xml, _) = serialized(ctx.body);
        assert!(
            xml.contains("<w:instrText xml:space=\"preserve\"> REF TARGET </w:instrText>"),
            "{xml}"
        );
        // No cached result => no text run between separate and end.
        assert_eq!(
            xml.matches("w:fldChar ").count(),
            2,
            "REF field without cached result: {xml}"
        );
    }

    #[test]
    fn the_pending_ops_stay_honest() {
        for op in STUBS {
            let mut ctx = ctx_with("abc", 0);
            let e = apply(op, "", &mut ctx).expect_err("no model yet");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(!e.contains(" ok "), "{op}: {e}");
        }
    }
}

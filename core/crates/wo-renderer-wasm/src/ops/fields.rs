//! Fields — engine ops of the fields family (`crate::ops`).
//!
//! Scope: `FieldMarker` Begin/Instruction/Separate/End runs (wo-ooxml parses and serializes
//! them) and the typed `DocxField` catalogue. `insert-field` puts a complex field at the caret
//! (Word's field dialog inserts a named field; the cached result — the field name — is what
//! renders until the consumer recalculates). `insert-page-number` puts "Page PAGE of NUMPAGES"
//! into the default header, creating it when the document has none (`body.header` serializes as
//! `word/header1.xml` with the sectPr reference). `insert-caption` lands a caption paragraph
//! after the caret's block — label, `SEQ` field numbered by the table-of-figures engine
//! (`toc::number_captions`), text: "Figure 1: Results". `insert-cross-reference` lands a
//! `REF` field at the caret whose cached result is the target bookmark's text (what renders
//! until a consumer updates it); a name no bookmark carries is refused. Bookmarks are made by
//! `insert-bookmark` (lib.rs, selection-aware) — it existed before this family touched it.
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! (`paragraph_at_mut`, `split_run_at`, …) through [`OpCtx`]. `lib.rs` stores the body, clears a
//! consumed selection and re-lays out after you return.
//! Contract: an empty/invalid value is an `Err` whose text does NOT start with the op name;
//! unit tests live in [`fields_tests`] (`#[cfg(test)] mod fields_tests;` in THIS file).
use super::OpCtx;
use crate::{flat_paragraphs, paragraph_at_mut, split_run_at};
use wo_ooxml::model::{
    BookmarkMarker, DocxBlock, DocxBody, DocxField, DocxParagraph, DocxRun, FieldMarker,
    HeaderFooter,
};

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

/// A caption: a new paragraph after the caret's block — the label, a `SEQ <label>` field
/// whose cached result is the caption's number, a separator and the text — exactly Word's
/// own caption line ("Figure 1: Results"). `value` is the panel's plain string
/// `<label>: <text>` / `<text>` (label defaults to `Figure`), or the caption dialog's JSON
/// `{label?, text?, numbering?, includeChapter?, chapterStyle?, separator?, excludeLabel?}`:
/// `numbering` is the SEQ ` \* ` format (ARABIC / alphabetic / ALPHABETIC / roman / ROMAN,
/// default ARABIC), `separator` is the text between the number and the caption text
/// (default `": "`), `excludeLabel` drops the visible label run, and `includeChapter` +
/// `chapterStyle` compose Word's chapter-numbered ` SEQ <label> \r <n> \* <fmt> ` form —
/// `n` is the 1-based position of the caret's block among the document's `chapterStyle`
/// paragraphs, and a style that resolves to nothing is an honest Err rather than a field
/// that renders nothing. The number is computed by the table-of-figures engine
/// (`toc::number_captions`), so every earlier caption of the same label stays numbered.
fn insert_caption(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let value = value.trim();
    // The dialog's structured form — taken ONLY when the whole value is a JSON object, so a
    // plain caption text that happens to start with `{` stays text (the panel's string form
    // keeps working byte-for-byte).
    let spec = parse_caption_spec(value);
    let (label, text, instruction, separator, exclude_label) = match &spec {
        Some(spec) => {
            let label = spec.label.as_deref().unwrap_or("Figure").trim();
            if label.is_empty() {
                return Err("the caption label must not be empty".into());
            }
            let text = spec.text.as_deref().unwrap_or_default().trim();
            if text.is_empty() {
                return Err("type the caption text (or \"Table: the text\" for another label)"
                    .into());
            }
            let fmt = spec.numbering.as_deref().unwrap_or("ARABIC");
            if !matches!(
                fmt,
                "ARABIC" | "alphabetic" | "ALPHABETIC" | "roman" | "ROMAN"
            ) {
                return Err(format!(
                    "`{fmt}` is not a caption numbering (ARABIC, alphabetic, ALPHABETIC, roman, ROMAN)"
                ));
            }
            // The chapter-numbered form: ` SEQ <label> \r <n> \* <fmt> ` — n counts the
            // document's `chapterStyle` paragraphs up to (and including) the caret's block.
            let instruction = if spec.include_chapter.unwrap_or(false) {
                let style = spec.chapter_style.as_deref().unwrap_or_default().trim();
                if style.is_empty() {
                    return Err(
                        "pick the chapter style to number by (\"Chapter starts with style\")"
                            .into(),
                    );
                }
                let block = ctx.cursor.para.min(ctx.body.blocks.len().saturating_sub(1));
                let n = chapter_number(ctx.body, block, style);
                match n {
                    Some(n) => format!(" SEQ {label} \\r {n} \\* {fmt} "),
                    None => {
                        return Err(format!(
                            "cannot resolve the chapter number — no `{style}` paragraph at or above the caret"
                        ))
                    }
                }
            } else {
                format!(" SEQ {label} \\* {fmt} ")
            };
            (
                label.to_string(),
                text.to_string(),
                instruction,
                spec.separator
                    .clone()
                    .unwrap_or_else(|| DEFAULT_CAPTION_SEPARATOR.into()),
                spec.exclude_label.unwrap_or(false),
            )
        }
        // The panel's plain `Label: text` / `text` string — today's shape, untouched.
        None => {
            let (label, text) = match value.split_once(':') {
                // "Table: Prices" — a label (one word) before the colon; the rest is the text.
                Some((l, t))
                    if !l.is_empty() && !l.contains(char::is_whitespace) && !t.trim().is_empty() =>
                {
                    (l, t.trim())
                }
                // "Note: a thing: with colons" is text that happens to contain a colon — all of it is the text.
                Some(_) => ("Figure", value),
                _ if !value.is_empty() => ("Figure", value),
                _ => {
                    return Err(
                        "type the caption text (or \"Table: the text\" for another label)".into()
                    )
                }
            };
            (
                label.to_string(),
                text.to_string(),
                format!(" SEQ {label} \\* ARABIC "),
                DEFAULT_CAPTION_SEPARATOR.into(),
                false,
            )
        }
    };
    let block = ctx.cursor.para.min(ctx.body.blocks.len().saturating_sub(1));
    let field = make_field(&instruction, "");
    let mut runs = Vec::new();
    if !exclude_label {
        runs.push(DocxRun {
            text: format!("{label} "),
            ..Default::default()
        });
    }
    runs.extend(field_runs(&field));
    runs.push(DocxRun {
        text: format!("{separator}{text}"),
        ..Default::default()
    });
    ctx.body.blocks.insert(
        block + 1,
        DocxBlock::Paragraph(DocxParagraph {
            runs,
            fields: vec![field],
            ..Default::default()
        }),
    );
    super::toc::number_captions(ctx.body, &label);
    Ok(())
}

/// The text between a caption's number and its text — today's plain-path shape, the dialog's
/// prefill and the JSON default (Word's own "Figure 1: Results" colon).
const DEFAULT_CAPTION_SEPARATOR: &str = ": ";

/// The caption dialog's structured value, when `value` IS one: a JSON object carrying any of
/// `label` / `text` / `numbering` / `includeChapter` / `chapterStyle` / `separator` /
/// `excludeLabel` (unknown keys ignored). Anything else — including a plain string that
/// merely starts with `{` — is `None` and the plain parse takes it.
fn parse_caption_spec(value: &str) -> Option<CaptionSpec> {
    let v: serde_json::Value = serde_json::from_str(value).ok()?;
    let o = v.as_object()?;
    let str_of = |k: &str| o.get(k).and_then(|x| x.as_str()).map(Into::into);
    Some(CaptionSpec {
        label: str_of("label"),
        text: str_of("text"),
        numbering: str_of("numbering"),
        include_chapter: o.get("includeChapter").and_then(|x| x.as_bool()),
        chapter_style: str_of("chapterStyle"),
        separator: str_of("separator"),
        exclude_label: o.get("excludeLabel").and_then(|x| x.as_bool()),
    })
}

/// The caption dialog's fields (see [`parse_caption_spec`] for the wire keys).
struct CaptionSpec {
    label: Option<String>,
    text: Option<String>,
    numbering: Option<String>,
    include_chapter: Option<bool>,
    chapter_style: Option<String>,
    separator: Option<String>,
    exclude_label: Option<bool>,
}

/// Word's chapter number for a caption inserted at `block`: the 1-based count of the
/// document's `style` paragraphs up to and including that block. `None` when the style
/// resolves to nothing — a ` \r ` of 0 would render a caption numbered 0.
fn chapter_number(body: &DocxBody, block: usize, style: &str) -> Option<usize> {
    let mut n = 0usize;
    for (bi, b) in body.blocks.iter().enumerate() {
        if bi > block {
            break;
        }
        let DocxBlock::Paragraph(p) = b else { continue };
        if p.style_id
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(style))
        {
            n += 1;
        }
    }
    (n > 0).then_some(n)
}

/// A cross-reference to a bookmark: a `REF <bookmark> \h` field at the caret whose cached
/// result is the bookmark's text (what renders until a consumer updates it). `value` is the
/// bookmark's name; blank is refused, and so is a name no bookmark in this document carries —
/// a reference to nothing would render nothing and pretend to work. Bookmarks are made by
/// `insert-bookmark` (lib.rs, selection-aware); this reads what it writes.
fn insert_cross_reference(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let name = value.trim();
    if name.is_empty() {
        return Err("name the bookmark to reference (Insert > Bookmark creates one)".into());
    }
    let target = bookmark_text(ctx.body, name);
    let Some(shown) = target else {
        return Err(format!(
            "no bookmark named `{name}` in this document — Insert > Bookmark creates one"
        ));
    };
    let field = make_field(&format!(" REF {name} \\h "), &shown);
    super::toc::insert_field_at_caret(ctx, field, super::toc::FieldResult::Text(&shown), false)
}

/// The text between a bookmark's Start and End markers (runs in flow order), or `None` when
/// no bookmark of that name exists. Reads the model the parser fills
/// (`collect_bookmarks`) and `insert-bookmark` writes.
fn bookmark_text(body: &DocxBody, name: &str) -> Option<String> {
    let mut open = false;
    let mut text = String::new();
    for para in body.paragraphs() {
        for run in &para.runs {
            match &run.bookmark {
                Some(BookmarkMarker::Start(b)) if b.name.as_deref() == Some(name) => open = true,
                Some(BookmarkMarker::End(_)) if open => return Some(text),
                _ => {}
            }
            if open {
                text.push_str(&run.text);
            }
        }
    }
    open.then_some(text)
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
    /// What the painter draws: every laid-out line's text, in flow order — the honest "does
    /// the user see it" check (only a field's cached result renders, plumbing never does).
    fn rendered(body: &DocxBody) -> String {
        crate::LayoutEngine::new()
            .layout_document(body, "A4", "portrait", 72.0)
            .iter()
            .flat_map(|p| {
                p.paragraphs.iter().flat_map(|para| {
                    para.lines
                        .iter()
                        .map(|l| l.chars.iter().map(|c| c.ch).collect::<String>())
                })
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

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

    /// A REF to a name no bookmark carries is refused — honestly, by name — and lands nothing.
    #[test]
    fn a_cross_reference_to_no_bookmark_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e =
            apply("insert-cross-reference", "my bookmark", &mut ctx).expect_err("no such bookmark");
        assert!(!e.starts_with("insert-cross-reference"), "{e}");
        assert!(e.contains("no bookmark named `my bookmark`"), "{e}");
        assert!(para(ctx.body).runs.len() == 1, "nothing landed");
        let e = apply("insert-cross-reference", "", &mut ctx).expect_err("blank");
        assert!(e.contains("name the bookmark"), "{e}");
    }

    /// insert-bookmark wraps the caret's word in Start/End markers, registers it on the body,
    /// and a cross-reference to it lands a REF field whose cached result is that word — what
    /// renders, and what a consumer updates.
    #[test]
    fn a_bookmark_anchors_a_cross_reference() {
        // The real `insert-bookmark` op (lib.rs) wraps the SELECTION — anchor in `ranged`
        // (char 4) to the cursor (char 7) spans "two"; its markers go through the shared
        // `insert_marker`. A caret alone makes a point bookmark, honestly empty.
        let mut ctx = ctx_with("one two three", 7);
        ctx.ranged = Some(CursorPos {
            char_idx: 4,
            ..ctx.cursor
        });
        crate::insert_bookmark(ctx.body, ctx.ranged, ctx.cursor, "target").expect("bookmark");
        assert_eq!(ctx.body.bookmarks.len(), 1);
        assert_eq!(ctx.body.bookmarks[0].name.as_deref(), Some("target"));
        let xml = serialized(ctx.body).0;
        assert!(
            xml.contains("<w:bookmarkStart") && xml.contains("w:name=\"target\""),
            "{xml}"
        );
        apply("insert-cross-reference", "target", &mut ctx).expect("ref");
        let p = para(ctx.body);
        let r = p
            .fields
            .iter()
            .find(|f| f.instruction.trim_start().starts_with("REF"))
            .expect("a REF field");
        assert_eq!(r.instruction, " REF target \\h ");
        assert_eq!(r.cached_result.as_deref(), Some("two"));
        let rendered: String = rendered(ctx.body);
        assert!(rendered.contains("two"), "{rendered}");
        // A duplicate name is refused; a malformed one too; both without landing anything.
        assert_eq!(ctx.body.bookmarks.len(), 1);
        let e = crate::insert_bookmark(ctx.body, None, ctx.cursor, "target").expect_err("dup");
        assert!(e.contains("already exists"), "{e}");
        let e = crate::insert_bookmark(ctx.body, None, ctx.cursor, "1bad").expect_err("malformed");
        assert!(e.contains("starts with a letter"), "{e}");
        assert_eq!(ctx.body.bookmarks.len(), 1);
    }

    /// A caption is its own paragraph after the caret's block: "Figure " + a SEQ field whose
    /// cached result is the caption's number + ": text". The user's text is kept — a bare SEQ
    /// field that renders only "1" is not a caption.
    #[test]
    fn a_caption_is_a_numbered_paragraph_after_the_caret() {
        let mut ctx = ctx_with("abc", 1);
        apply("insert-caption", "Results", &mut ctx).expect("caption");
        assert_eq!(ctx.body.blocks.len(), 2, "the caret paragraph is untouched");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::Seq);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Figure 1: Results"), "{shown}");
        // A second caption of the same label is number 2; a different label restarts at 1.
        apply("insert-caption", "More", &mut ctx).expect("caption 2");
        // The caret stays on its paragraph: each new caption lands right after it, so the
        // newest is always blocks[1] and the earlier ones move down.
        let DocxBlock::Paragraph(p2) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p2.fields[0].cached_result.as_deref(),
            Some("1"),
            "numbering follows document order: the newest sits above"
        );
        let DocxBlock::Paragraph(p1) = &ctx.body.blocks[2] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p1.fields[0].cached_result.as_deref(),
            Some("2"),
            "the older caption is renumbered"
        );
        apply("insert-caption", "Table: Prices", &mut ctx).expect("table");
        let DocxBlock::Paragraph(p3) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p3.fields[0].instruction, " SEQ Table \\* ARABIC ");
        assert_eq!(
            p3.fields[0].cached_result.as_deref(),
            Some("1"),
            "a new label starts at 1"
        );
        let DocxBlock::Paragraph(p1) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p1.fields[0].cached_result.as_deref(),
            Some("2"),
            "Figure numbering is untouched by a Table caption"
        );
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Table 1: Prices"), "{shown}");
        // Blank is refused, by name; nothing lands.
        let n = ctx.body.blocks.len();
        let e = apply("insert-caption", "   ", &mut ctx).expect_err("blank");
        assert!(!e.starts_with("insert-caption"), "{e}");
        assert!(e.contains("type the caption text"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);
    }

    /// The caption and the bookmarked REF serialize as the complex form — round-tripped, the
    /// markers in place, the user's text kept.
    #[test]
    fn caption_and_bookmark_serialize() {
        let mut ctx = ctx_with("abc", 1);
        crate::insert_bookmark(ctx.body, None, ctx.cursor, "bm").expect("bookmark");
        apply("insert-caption", "Figure: Overview", &mut ctx).expect("caption");
        let xml = serialized(ctx.body).0;
        assert!(
            xml.contains(
                "<w:instrText xml:space=\"preserve\"> SEQ Figure \\* ARABIC </w:instrText>"
            ),
            "{xml}"
        );
        assert!(xml.contains(": Overview"), "{xml}");
        assert!(
            xml.contains("<w:bookmarkStart") && xml.contains("<w:bookmarkEnd"),
            "{xml}"
        );
        assert_eq!(xml.matches("w:fldChar ").count(), 3, "one field: {xml}");
    }

    /// The caption dialog's structured JSON: label / text / numbering / separator /
    /// excludeLabel compose the same caption paragraph the panel's plain string does, with
    /// the ` \* ` format the dialog picked, the chosen separator and no label run when the
    /// label is excluded. The plain path's tests above are the regression baseline.
    #[test]
    fn a_json_caption_carries_the_dialog_spec() {
        let mut ctx = ctx_with("abc", 1);
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Prices"}"#,
            &mut ctx,
        )
        .expect("caption");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ARABIC ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Table 1: Prices"), "{shown}");

        // numbering → the ` \* ` switch, and number_captions spells it: the newest roman
        // caption is "i" (document order), the earlier ARABIC one renumbers to "2".
        apply(
            "insert-caption",
            r#"{"text":"Prices","numbering":"roman"}"#,
            &mut ctx,
        )
        .expect("roman");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* roman ");
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("i"),
            "the newest caption is number 1, in roman"
        );
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[2] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("1"),
            "another label's numbering is untouched (Figure ≠ Table)"
        );
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Figure i: Prices"), "{shown}");

        // The separator is the text between the number and the text (verbatim); an
        // excluded label leaves no "Table " run behind.
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Costs","numbering":"ROMAN","separator":". ","excludeLabel":true}"#,
            &mut ctx,
        )
        .expect("excluded");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ROMAN ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("I"));
        let texts: Vec<&str> = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert!(
            !texts.iter().any(|t| t.starts_with("Table ")),
            "no label run: {texts:?}"
        );
        assert!(texts.contains(&". Costs"), "{texts:?}");
        // The older caption OF THE SAME LABEL renumbers up: document order wins.
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("2"),
            "the older Table caption is renumbered"
        );
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("I. Costs"), "{shown}");
    }

    /// A chapter-numbered caption: `includeChapter` + `chapterStyle` compose
    /// ` SEQ <label> \r <n> ` — n is the caret block's 1-based position among the
    /// document's `chapterStyle` paragraphs (style ids case-insensitively). A style that
    /// resolves to nothing is an honest Err — nothing lands.
    #[test]
    fn a_chapter_caption_composes_the_r_switch_from_the_document_styles() {
        let body = Box::leak(Box::new(DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "Intro".into(),
                        ..Default::default()
                    }],
                    style_id: Some("Heading1".into()),
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "abc".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "Next".into(),
                        ..Default::default()
                    }],
                    style_id: Some("heading1".into()),
                    ..Default::default()
                }),
            ],
            ..Default::default()
        }));
        let mut ctx = OpCtx {
            doc_handle: u32::MAX,
            body,
            cursor: CursorPos {
                para: 2,
                char_idx: 0,
                ..Default::default()
            },
            ranged: None,
        };
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Prices","includeChapter":true,"chapterStyle":"Heading1"}"#,
            &mut ctx,
        )
        .expect("chapter caption");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\r 2 \\* ARABIC ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("2"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Table 2: Prices"), "{shown}");
        // The instruction round-trips (the complex form, `\r` switch included).
        let xml = serialized(ctx.body).0;
        assert!(
            xml.contains("<w:instrText xml:space=\"preserve\"> SEQ Table \\r 2 \\* ARABIC </w:instrText>"),
            "{xml}"
        );

        // An unresolvable chapter style is refused by name; nothing lands.
        let n = ctx.body.blocks.len();
        let e = apply(
            "insert-caption",
            r#"{"text":"Prices","includeChapter":true,"chapterStyle":"Caption"}"#,
            &mut ctx,
        )
        .expect_err("no such style");
        assert!(!e.starts_with("insert-caption"), "{e}");
        assert!(e.contains("cannot resolve the chapter number"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);
        // Without includeChapter the style is irrelevant (the plain numbered form) — the
        // label defaults apply like any other JSON caption.
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Costs","chapterStyle":"Caption"}"#,
            &mut ctx,
        )
        .expect("no chapter switch");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ARABIC ");
    }

    /// The dialog's honest refusals: an unknown numbering format, a blank caption text, an
    /// empty label — each by name, nothing landed. A value that merely OPENS with `{` (or
    /// is any other JSON shape) is not a spec: the plain parse takes it.
    #[test]
    fn a_json_caption_refuses_what_it_cannot_spell() {
        let mut ctx = ctx_with("abc", 1);
        let n = ctx.body.blocks.len();
        let e = apply(
            "insert-caption",
            r#"{"text":"Prices","numbering":"bogus"}"#,
            &mut ctx,
        )
        .expect_err("numbering");
        assert!(!e.starts_with("insert-caption"), "{e}");
        assert!(e.contains("is not a caption numbering"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);
        let e = apply("insert-caption", r#"{"label":"Table"}"#, &mut ctx)
            .expect_err("no text");
        assert!(e.contains("type the caption text"), "{e}");
        let e = apply(
            "insert-caption",
            r#"{"label":"  ","text":"x"}"#,
            &mut ctx,
        )
        .expect_err("blank label");
        assert!(e.contains("label must not be empty"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);

        // `{oops` is a caption text that starts with a brace — the plain shape, untouched.
        apply("insert-caption", "{oops", &mut ctx).expect("text");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Figure 1: {oops"), "{shown}");
        // Any other JSON shape is no spec either (an array parses, but is not an object).
        apply("insert-caption", "[1,2]", &mut ctx).expect("array");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
    }

    fn the_pending_ops_stay_honest() {
        for op in STUBS {
            let mut ctx = ctx_with("abc", 0);
            let e = apply(op, "", &mut ctx).expect_err("no model yet");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(!e.contains(" ok "), "{op}: {e}");
        }
    }
}

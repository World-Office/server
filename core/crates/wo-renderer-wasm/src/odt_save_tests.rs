//! Tests for ODT-DEFAULT-SAVE: the canonical save path emits ODT.
//!
//! `serialize_document_to_odt` (the engine's `Doc::to_odt` half) serializes
//! the current `DocxBody` through `odt_bridge::docx_body_to_odf` (the save
//! half of the ODT bridge) and wo-odf's `OdfSerializer` into real ODT bytes.
//! DOCX stays the alternative: `serialize_document` (`Doc::to_docx`) is
//! untouched and still yields a DOCX package.
//!
//! Round-trip faithful (the O3 criterion): open ODT -> edit -> save ODT ->
//! re-open preserves content. The fixtures are real packages on both sides
//! (a DOCX built by OoxmlSerializer, an ODT built by OdfSerializer).
//! Registered via `#[cfg(test)] mod odt_save_tests;`.

use super::*;
use wo_odf::model::{OdfContent, OdfTextContent};
use wo_ooxml::model::{DocxBlock, DocxParagraph, DocxRun};

/// A populated in-engine document: build a real DOCX package (serializer),
/// open it through the public `create_document`, return its handle. Three
/// paragraphs, the middle one bold — enough of the run vocabulary for the
/// save fidelity check.
fn populated_doc() -> u32 {
    let para = |text: &str, bold: bool| {
        DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: text.to_string(),
                bold,
                ..DocxRun::default()
            }],
            ..DocxParagraph::default()
        })
    };
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties {
            title: Some("Canonical ODT save".to_string()),
            creator: Some("world-office".to_string()),
            ..CoreProperties::default()
        },
        relationships: Vec::new(),
        docx_body: Some(DocxBody {
            blocks: vec![
                para("First paragraph", false),
                para("Second (bold) paragraph", true),
                para("Third paragraph", false),
            ],
            ..DocxBody::default()
        }),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc)
        .expect("serialize DOCX fixture");
    create_document(&bytes, "docx").expect("open the populated docx")
}

/// Paragraph texts of an OdfDocument's Text content, in block order.
fn odf_paragraph_texts(doc: &wo_odf::model::OdfDocument) -> Vec<String> {
    let OdfContent::Text { content, .. } = &doc.content else {
        return Vec::new();
    };
    content
        .iter()
        .filter_map(|item| match item {
            OdfTextContent::Paragraph(p) => Some(p.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn to_odt_yields_odt_bytes_that_reparse_to_the_same_paragraphs() {
    let handle = populated_doc();
    let odt = serialize_document_to_odt(handle).expect("to_odt");
    assert!(!odt.is_empty(), "the ODT save produced bytes");
    assert!(
        wo_odf::is_odf_file(&odt),
        "the canonical save IS an ODT package (mimetype first entry)"
    );

    // Re-parse with wo-odf: the same paragraph count, same texts.
    let odf = wo_odf::OdfParser::new()
        .parse(&odt)
        .expect("the saved ODT re-parses");
    let texts = odf_paragraph_texts(&odf);
    assert_eq!(
        texts,
        vec![
            "First paragraph".to_string(),
            "Second (bold) paragraph".to_string(),
            "Third paragraph".to_string(),
        ],
        "open ODT -> save ODT preserves the paragraphs verbatim"
    );
    assert_eq!(odf.metadata.title.as_deref(), Some("Canonical ODT save"));
}

#[test]
fn to_odt_keeps_run_formatting_through_the_bridge() {
    let handle = populated_doc();
    let odt = serialize_document_to_odt(handle).expect("to_odt");
    let odf = wo_odf::OdfParser::new().parse(&odt).expect("re-parse");
    let OdfContent::Text { content, .. } = &odf.content else {
        panic!("text content");
    };
    let mut bold_flags = Vec::new();
    for item in content {
        if let OdfTextContent::Paragraph(p) = item {
            bold_flags.push(p.spans.iter().map(|s| s.bold).find(|b| *b).unwrap_or(false));
        }
    }
    assert_eq!(
        bold_flags,
        vec![false, true, false],
        "the bold run survives the ODT save (span formatting intact)"
    );
}

#[test]
fn to_docx_still_works_as_the_alternative_export() {
    let handle = populated_doc();
    let docx = serialize_document(handle).expect("to_docx");
    assert!(
        !docx.is_empty() && !wo_odf::is_odf_file(&docx),
        "the DOCX alternative export still yields a DOCX package"
    );
    // And it still re-parses through the DOCX parser.
    let reparsed = OoxmlParser::new().parse(&docx).expect("docx re-parses");
    let body = reparsed.docx_body.expect("docx body");
    assert_eq!(body.blocks.len(), 3, "the alternative keeps the content");
}

#[test]
fn odt_round_trip_open_edit_save_reopen_preserves_content() {
    // open ODT -> "edit" (the model changes) -> save ODT -> re-open.
    let handle = populated_doc();

    // Edit through the engine's own op path: caret to the end of the first
    // paragraph, then insert.
    set_cursor(
        handle,
        CursorPos {
            page: 0,
            para: 0,
            line: 0,
            char_idx: "First paragraph".chars().count(),
            x: 0.0,
            y: 0.0,
        },
    );
    insert_text(handle, " appended", "A4", "portrait", 72.0).expect("edit");

    let odt = serialize_document_to_odt(handle).expect("save ODT");
    assert!(wo_odf::is_odf_file(&odt));

    // Re-open the saved ODT through the standard open arm.
    let reopened = create_document(&odt, "odt").expect("re-open the saved ODT");
    let body = extract_body(reopened).expect("model");
    let texts: Vec<String> = body
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(p.runs.iter().map(|r| r.text.clone()).collect()),
            _ => None,
        })
        .collect();
    assert_eq!(
        texts,
        vec![
            "First paragraph appended".to_string(),
            "Second (bold) paragraph".to_string(),
            "Third paragraph".to_string(),
        ],
        "open ODT -> edit -> save ODT -> re-open preserves the content"
    );
}

#[test]
fn to_odt_on_an_unknown_handle_is_an_honest_error() {
    assert!(serialize_document_to_odt(987_654).is_err());
}

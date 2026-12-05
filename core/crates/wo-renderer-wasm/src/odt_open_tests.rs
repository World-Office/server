//! Tests for ENGINE-ODT-OPEN: `create_document` / `create_model` open ODT
//! directly (the ODT-standard directive — ODT is the standard format, DOCX the
//! alternative). The "odt" arm parses ODT bytes -> `OdfDocument` (wo-odf) ->
//! `DocxBody` via wo-x2t's `odf_bridge::odf_to_docx_body`, producing the SAME
//! model the docx arm produces. The fixtures here are real ODT files (a ZIP
//! with mimetype + content.xml) serialized by wo-odf's `OdfSerializer`.
//! Registered via `#[cfg(test)] mod odt_open_tests;`.

use super::*;
use wo_odf::model::OdfMetadata;
use wo_x2t::odf_bridge::docx_body_to_odf;

/// A real ODT fixture: three paragraphs (first one bold), serialized to ODT
/// bytes through the DocxBody -> OdfDocument bridge + OdfSerializer.
fn real_odt_bytes() -> Vec<u8> {
    let para = |text: &str, bold: bool| DocxBlock::Paragraph(DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            bold,
            ..Default::default()
        }],
        ..Default::default()
    });
    let body = DocxBody {
        blocks: vec![
            para("First ODT paragraph", true),
            para("Second ODT paragraph", false),
            para("Third ODT paragraph", false),
        ],
        ..Default::default()
    };
    let odf = docx_body_to_odf(&body, OdfMetadata::default());
    wo_odf::OdfSerializer::new()
        .serialize(&odf)
        .expect("serialize ODT fixture")
}

fn paragraphs(body: &DocxBody) -> Vec<&DocxParagraph> {
    body.blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[test]
fn create_document_opens_a_real_odt_and_yields_the_source_paragraphs() {
    let bytes = real_odt_bytes();
    assert!(
        wo_odf::is_odf_file(&bytes),
        "fixture must be a real ODT (ZIP with ODF mimetype)"
    );

    let h = create_document(&bytes, "odt").expect("create_document must accept odt");

    // The same DocxBody model the docx arm produces: paragraph count matches
    // the source ODT, texts and run formatting survive the bridge.
    let opened = extract_body(h).expect("handle registered in the model store");
    let paras = paragraphs(&opened);
    assert_eq!(paras.len(), 3, "paragraph count must match the source ODT");
    assert_eq!(paras[0].runs[0].text, "First ODT paragraph");
    assert_eq!(paras[1].runs[0].text, "Second ODT paragraph");
    assert_eq!(paras[2].runs[0].text, "Third ODT paragraph");
    assert!(paras[0].runs[0].bold, "bold run formatting must survive");
    assert!(!paras[1].runs[0].bold);
}

#[test]
fn create_model_dispatches_odt_to_the_same_arm() {
    let bytes = real_odt_bytes();
    let h = create_model(&bytes, "odt").expect("create_model must accept odt");
    let opened = extract_body(h).unwrap();
    assert_eq!(paragraphs(&opened).len(), 3);
}

#[test]
fn odt_opened_document_lays_out_and_saves_like_a_docx_one() {
    let bytes = real_odt_bytes();
    let h = create_document(&bytes, "odt").unwrap();

    // The renderer rasterizes it identically: layout succeeds over the bridged body.
    let layout = relayout(h, "A4", "portrait", 72.0).expect("layout odt model");
    assert!(!layout.is_empty());

    // DOC_STORE holds a DOCX package (the engine's internal container), so the
    // merge-based save path works: serialize_document emits a parseable DOCX
    // carrying the same paragraphs.
    let saved = serialize_document(h).expect("serialize odt-opened document");
    let doc = OoxmlParser::new().parse(&saved).expect("saved bytes are a DOCX");
    let body = doc.docx_body.expect("DOCX body present");
    let paras = paragraphs(&body);
    assert_eq!(paras.len(), 3);
    assert_eq!(paras[0].runs[0].text, "First ODT paragraph");
}

#[test]
fn odt_arm_still_rejects_non_odt_bytes_and_other_formats() {
    // Garbage bytes labeled "odt" (no ZIP magic) must fail to parse...
    assert!(create_document(&[0x50], "odt").is_err());
    // ...and the format dispatch still rejects formats without an arm.
    assert!(create_document(&[], "docx").is_err());
    let err = create_document(&[0x50], "rtf").unwrap_err();
    assert!(err.contains("Unsupported format"), "got: {err}");
}

#[test]
fn docx_arm_untouched_odt_is_added_not_swapped() {
    // DOCX stays the alternative and must keep working exactly as before.
    const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
    let h = create_document(BLANK, "docx").expect("docx arm must keep working");
    let opened = extract_body(h).unwrap();
    assert!(!opened.blocks.is_empty());
    // And an unknown format still errors identically.
    assert!(create_document(BLANK, "xls").is_err());
}

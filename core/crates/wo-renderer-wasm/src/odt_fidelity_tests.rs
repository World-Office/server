//! ODT-FIDELITY end-to-end: the properties the user feels must survive the
//! REAL save/open pair — `create_document` (docx fixture) ->
//! `serialize_document_to_odt` (the canonical save: `odt_bridge::
//! docx_body_to_odf` + wo-odf's `OdfSerializer`) -> `create_document` (odt,
//! the sniffed open path: `OdfParser` + `odt_bridge::odf_to_docx_body`) ->
//! `create_model` (the layout the user sees).
//!
//! Every assertion here reads the REOPENED MODEL, not the XML — a property
//! that is in the package but not in the model is still lost, as far as the
//! user is concerned. The per-property wo-odf-level measurement lives in
//! wo-odf's roundtrip::fidelity_tests; this file is the end-to-end form of
//! the same claim.

use super::*;
use wo_ooxml::model::{LineSpacingRule, Relationship, TextAlignment, VerticalAlignment};

/// The document the probe edits: every measured property set the way the
/// editor ops set them.
fn fidelity_body() -> DocxBody {
    let run = |text: &str| DocxRun {
        text: text.to_string(),
        ..DocxRun::default()
    };
    DocxBody {
        blocks: vec![
            // 0: the kitchen-sink paragraph — every paragraph-level property
            // the model carries.
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Normal".to_string()),
                properties: DocxParagraphProperties {
                    alignment: Some(TextAlignment::Center),
                    indent_left: Some(720),
                    indent_first_line: Some(360),
                    spacing_before: Some(240),
                    spacing_after: Some(120),
                    spacing_line: Some(360),
                    spacing_line_rule: Some(LineSpacingRule::Auto),
                    keep_next: true,
                    keep_lines: true,
                    widow_control: Some(true),
                    page_break_before: true,
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("kitchen sink")],
                ..DocxParagraph::default()
            }),
            // 1: Heading1 — the outline-level carrier.
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Heading1".to_string()),
                runs: vec![run("chapter")],
                ..DocxParagraph::default()
            }),
            // 2-4: an ordered list (numId 2) with a nested second level.
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    num_id: Some(2),
                    ilvl: Some(0),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("first")],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    num_id: Some(2),
                    ilvl: Some(1),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("nested")],
                ..DocxParagraph::default()
            }),
            // 5: an unordered list (numId 1).
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    num_id: Some(1),
                    ilvl: Some(0),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("bullet")],
                ..DocxParagraph::default()
            }),
            // 6: the run battery — font size, sub, super, hyperlink
            // (external URL + tooltip), hyperlink anchor.
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        text: "big".to_string(),
                        font_size: Some(28),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "low".to_string(),
                        vertical_alignment: Some(VerticalAlignment::Subscript),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "high".to_string(),
                        vertical_alignment: Some(VerticalAlignment::Superscript),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "docs".to_string(),
                        hyperlink_rid: Some("rIdH1".to_string()),
                        hyperlink_tooltip: Some("read the docs".to_string()),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "inside".to_string(),
                        hyperlink_anchor: Some("bookmark1".to_string()),
                        ..DocxRun::default()
                    },
                ],
                ..DocxParagraph::default()
            }),
        ],
        // The external hyperlink's relationship (as the links op writes it).
        hyperlink_rels: vec![Relationship {
            id: "rIdH1".to_string(),
            rel_type:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                    .to_string(),
            target: "https://example.com/docs".to_string(),
            target_mode: Some("External".to_string()),
        }],
        ..DocxBody::default()
    }
}

/// Open a populated model through the REAL docx open path and save it as
/// ODT with the REAL save entry point.
fn save_fidelity_doc_as_odt() -> Vec<u8> {
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties {
            title: Some("ODT fidelity probe".to_string()),
            ..CoreProperties::default()
        },
        relationships: Vec::new(),
        docx_body: Some(fidelity_body()),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc)
        .expect("serialize the docx fixture");
    let handle = create_document(&bytes, "docx").expect("open the fixture");
    serialize_document_to_odt(handle).expect("save as ODT")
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
fn odt_save_open_preserves_paragraph_direct_formatting() {
    let odt = save_fidelity_doc_as_odt();
    assert!(
        wo_odf::is_odf_file(&odt),
        "the canonical save must be a real ODT"
    );
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let paras = paragraphs(&body);
    assert!(!paras.is_empty(), "paragraphs must survive");

    let sink = paras
        .iter()
        .find(|p| p.runs.iter().any(|r| r.text == "kitchen sink"))
        .expect("the kitchen-sink paragraph must survive");
    let props = &sink.properties;
    assert_eq!(
        props.alignment,
        Some(TextAlignment::Center),
        "ODT fidelity [text-align]: lost on save->open"
    );
    assert_eq!(
        props.indent_left,
        Some(720),
        "ODT fidelity [indent-left]: lost on save->open"
    );
    assert_eq!(
        props.indent_first_line,
        Some(360),
        "ODT fidelity [indent-first-line]: lost on save->open"
    );
    assert_eq!(
        props.spacing_before,
        Some(240),
        "ODT fidelity [spacing-before]: lost on save->open"
    );
    assert_eq!(
        props.spacing_after,
        Some(120),
        "ODT fidelity [spacing-after]: lost on save->open"
    );
    assert_eq!(
        (props.spacing_line, props.spacing_line_rule),
        (Some(360), Some(LineSpacingRule::Auto)),
        "ODT fidelity [line-spacing + rule]: lost on save->open"
    );
    assert!(
        props.keep_next,
        "ODT fidelity [keep-next]: lost on save->open"
    );
    assert!(
        props.keep_lines,
        "ODT fidelity [keep-lines]: lost on save->open"
    );
    assert_eq!(
        props.widow_control,
        Some(true),
        "ODT fidelity [widow-control]: lost on save->open"
    );
    assert!(
        props.page_break_before,
        "ODT fidelity [page-break-before]: lost on save->open"
    );
}

#[test]
fn odt_save_open_preserves_heading_outline_level() {
    let odt = save_fidelity_doc_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let paras = paragraphs(&body);
    let heading = paras
        .iter()
        .find(|p| p.runs.iter().any(|r| r.text == "chapter"))
        .expect("the heading paragraph must survive");
    assert_eq!(
        heading.style_id.as_deref(),
        Some("Heading1"),
        "ODT fidelity [outline-level]: the heading level must come back as Heading1"
    );
}

#[test]
fn odt_save_open_preserves_list_numbering_and_levels() {
    let odt = save_fidelity_doc_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let find = |text: &str| {
        paragraphs(&body)
            .into_iter()
            .find(|p| p.runs.iter().any(|r| r.text == text))
            .unwrap_or_else(|| panic!("ODT fidelity [list]: '{text}' item lost on save->open"))
    };
    let first = find("first");
    assert_eq!(
        (first.properties.num_id, first.properties.ilvl),
        (Some(2), Some(0)),
        "ODT fidelity [numId/ilvl ordered]: lost on save->open"
    );
    let nested = find("nested");
    assert_eq!(
        (nested.properties.num_id, nested.properties.ilvl),
        (Some(2), Some(1)),
        "ODT fidelity [ilvl nested]: lost on save->open"
    );
    let bullet = find("bullet");
    assert_eq!(
        bullet.properties.num_id,
        Some(1),
        "ODT fidelity [numId unordered]: lost on save->open"
    );
}

#[test]
fn odt_save_open_preserves_run_extended_properties_and_links() {
    let odt = save_fidelity_doc_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let battery = paragraphs(&body)
        .into_iter()
        .find(|p| p.runs.iter().any(|r| r.text == "big"))
        .expect("the run battery paragraph must survive");
    let run_of = |text: &str| {
        battery
            .runs
            .iter()
            .find(|r| r.text == text)
            .unwrap_or_else(|| panic!("ODT fidelity [run]: '{text}' lost on save->open"))
    };
    assert_eq!(
        run_of("big").font_size,
        Some(28),
        "ODT fidelity [font-size]: lost on save->open"
    );
    assert_eq!(
        run_of("low").vertical_alignment,
        Some(VerticalAlignment::Subscript),
        "ODT fidelity [subscript]: lost on save->open"
    );
    assert_eq!(
        run_of("high").vertical_alignment,
        Some(VerticalAlignment::Superscript),
        "ODT fidelity [superscript]: lost on save->open"
    );
    let docs = run_of("docs");
    let rid = docs
        .hyperlink_rid
        .as_ref()
        .expect("ODT fidelity [hyperlink address]: the external link lost its relationship id");
    let rel = body
        .hyperlink_rels
        .iter()
        .find(|r| &r.id == rid)
        .expect("ODT fidelity [hyperlink address]: the link relationship must be registered");
    assert_eq!(
        rel.target, "https://example.com/docs",
        "ODT fidelity [hyperlink address]: the URL must survive"
    );
    assert_eq!(
        docs.hyperlink_tooltip.as_deref(),
        Some("read the docs"),
        "ODT fidelity [hyperlink tooltip]: lost on save->open"
    );
    assert_eq!(
        run_of("inside").hyperlink_anchor.as_deref(),
        Some("bookmark1"),
        "ODT fidelity [hyperlink anchor]: lost on save->open"
    );
}

/// The layout path (create_model) must accept the saved package too — the
/// user renders what the model carries.
#[test]
fn odt_save_layout_path_opens_the_saved_package() {
    let odt = save_fidelity_doc_as_odt();
    let model = create_model(&odt, "odt").expect("the layout path must open the saved ODT");
    assert!(model > 0, "layout model handle must be registered");
}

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
use wo_ooxml::model::{
    DocxField, FieldMarker, HeaderFooter, LineSpacingRule, Relationship, TextAlignment,
    UnderlineType, VerticalAlignment,
};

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
            // 1b: the applyHeading1-relevel shape — the paragraph the
            // heading op produced after H1 then H3: outline level 3, no
            // Heading style id (apply_para_formatting only writes
            // outline_level).
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    outline_level: Some(3),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("relevelled")],
                ..DocxParagraph::default()
            }),
            // 1c-1d: the justify verbs the alignment op writes.
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    alignment: Some(TextAlignment::Right),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("right aligned")],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    alignment: Some(TextAlignment::Both),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("justified")],
                ..DocxParagraph::default()
            }),
            // 1e-1f: the indent/outdent shapes — the structure op writes
            // them as list nesting (num_id 1 + ilvl), not as margins.
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    num_id: Some(1),
                    ilvl: Some(1),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("indented")],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    num_id: Some(1),
                    ilvl: Some(0),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("outdented")],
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
        // 7: the running header — insert-page-number's exact shape:
        // "Page " + PAGE field (cached "1") + " of " + NUMPAGES field
        // (cached "1"), in complex-field runs.
        header: Some(HeaderFooter {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: header_page_field_runs(),
                fields: vec![page_field(" PAGE "), page_field(" NUMPAGES ")],
                ..DocxParagraph::default()
            })],
            style_id: None,
        }),
        // 8: the running footer — insert-header-footer's edit-footer shape.
        footer: Some(HeaderFooter {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![run("WO RT footer text")],
                ..DocxParagraph::default()
            })],
            style_id: None,
        }),
        ..DocxBody::default()
    }
}

/// The complex-field runs of one field: Begin / Instruction / Separate /
/// cached result / End — what `ops::fields::field_runs` writes.
fn header_page_field_runs() -> Vec<DocxRun> {
    let mut runs = vec![DocxRun {
        text: "Page ".to_string(),
        ..DocxRun::default()
    }];
    runs.extend(field_runs(" PAGE ", "1"));
    runs.push(DocxRun {
        text: " of ".to_string(),
        ..DocxRun::default()
    });
    runs.extend(field_runs(" NUMPAGES ", "1"));
    runs
}

/// One complex field's runs for the fixture.
fn field_runs(instruction: &str, cached: &str) -> Vec<DocxRun> {
    vec![
        DocxRun {
            field: Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            ..DocxRun::default()
        },
        DocxRun {
            field: Some(FieldMarker::Instruction(instruction.to_string())),
            ..DocxRun::default()
        },
        DocxRun {
            field: Some(FieldMarker::Separate),
            ..DocxRun::default()
        },
        DocxRun {
            text: cached.to_string(),
            ..DocxRun::default()
        },
        DocxRun {
            field: Some(FieldMarker::End),
            ..DocxRun::default()
        },
    ]
}

/// One typed catalogue entry for the fixture's fields.
fn page_field(instruction: &str) -> DocxField {
    DocxField {
        cached_result: Some("1".to_string()),
        complex: true,
        ..DocxField::new(instruction)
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

/// One package entry's text (content.xml / styles.xml needles).
fn zip_entry(bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).expect("ODT package must be a ZIP");
    let mut s = String::new();
    archive
        .by_name(name)
        .unwrap_or_else(|e| panic!("ODT package missing {name}: {e}"))
        .read_to_string(&mut s)
        .expect("entry text");
    s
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
fn odt_save_open_preserves_heading_relevel() {
    // applyHeading1-relevel: H1 then H3 on the same paragraph. The model
    // shape after the ops is outline_level 3 with NO heading style id (the
    // heading op writes only the outline level), so the save must level
    // off that field directly — the old +1 turned the level-1 pass into an
    // h2 and the relevel into an h4 that reopened without any level.
    let odt = save_fidelity_doc_as_odt();
    assert!(
        zip_entry(&odt, "content.xml").contains("text:outline-level=\"3\""),
        "ODT fidelity [heading-relevel]: the relevelled paragraph must save as text:h level 3"
    );
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let paras = paragraphs(&body);
    let level3 = paras
        .iter()
        .find(|p| p.runs.iter().any(|r| r.text == "relevelled"))
        .expect("ODT fidelity [heading-relevel]: the relevelled paragraph must survive");
    assert_eq!(
        level3.properties.outline_level,
        Some(3),
        "ODT fidelity [heading-relevel]: reopened outline_level must be 3"
    );
    assert_eq!(
        level3.style_id.as_deref(),
        Some("Heading3"),
        "ODT fidelity [heading-relevel]: the heading style must come back as Heading3"
    );
    // The relevelled paragraph itself must no longer claim the pre-relevel
    // level 1 (the probe's notSurvive) — the fixture's separate chapter
    // Heading1 legitimately keeps its level 1.
    assert_ne!(
        level3.properties.outline_level, Some(1),
        "ODT fidelity [heading-relevel]: the pre-relevel outline level 1 must be gone from the relevelled paragraph"
    );
}

#[test]
fn odt_save_open_preserves_justify_verbs() {
    // justifyRight / justifyFull ride the same text-align carrier the
    // centered kitchen-sink paragraph uses; both verbs must come back.
    let odt = save_fidelity_doc_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let find = |text: &str| {
        paragraphs(&body)
            .into_iter()
            .find(|p| p.runs.iter().any(|r| r.text == text))
            .unwrap_or_else(|| panic!("ODT fidelity [justify]: '{text}' paragraph lost"))
    };
    assert_eq!(
        find("right aligned").properties.alignment,
        Some(TextAlignment::Right),
        "ODT fidelity [justify-right]: lost on save->open"
    );
    assert_eq!(
        find("justified").properties.alignment,
        Some(TextAlignment::Both),
        "ODT fidelity [justify-full]: lost on save->open"
    );
}

#[test]
fn odt_save_open_preserves_indent_and_outdent_levels() {
    // The indent/outdent ops write list nesting (num_id 1 + ilvl), so the
    // save carries the level through the list item's nesting and the open
    // restores it: indented = ilvl 1, outdented = back to 0.
    let odt = save_fidelity_doc_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let find = |text: &str| {
        paragraphs(&body)
            .into_iter()
            .find(|p| p.runs.iter().any(|r| r.text == text))
            .unwrap_or_else(|| panic!("ODT fidelity [indent]: '{text}' paragraph lost"))
    };
    let indented = find("indented");
    assert_eq!(
        (indented.properties.num_id, indented.properties.ilvl),
        (Some(1), Some(1)),
        "ODT fidelity [indent]: the indented paragraph must come back at list level 1"
    );
    let outdented = find("outdented");
    assert_eq!(
        outdented.properties.ilvl,
        Some(0),
        "ODT fidelity [outdent]: the outdented paragraph must be back at level 0"
    );
}

#[test]
fn odt_save_open_preserves_running_header_footer_and_page_fields() {
    // insertHeaderFooter / insertPageNumber: the furniture must reach the
    // package as a real master page (style:header / style:footer with
    // text:page-number / text:page-count) and come back into
    // body.header / body.footer — the model slots the probe reads.
    let odt = save_fidelity_doc_as_odt();
    let styles = zip_entry(&odt, "styles.xml");
    assert!(
        styles.contains("<office:master-styles>")
            && styles.contains("<style:header>")
            && styles.contains("<style:footer>"),
        "ODT fidelity [header/footer]: the package must carry a master page with header/footer"
    );
    assert!(
        styles.contains("<text:page-number") && styles.contains("<text:page-count>"),
        "ODT fidelity [page-number]: the header's page fields must be real text:page-number/page-count elements"
    );
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");

    let header = body
        .header
        .as_ref()
        .expect("ODT fidelity [header]: the running header must come back");
    let header_p = header.blocks.iter().find_map(|b| match b {
        DocxBlock::Paragraph(p) => Some(p),
        _ => None,
    });
    let Some(header_p) = header_p else {
        panic!("ODT fidelity [header]: the header must carry a paragraph");
    };
    let instructions: Vec<&str> = header_p
        .runs
        .iter()
        .filter_map(|r| r.field.as_ref())
        .filter_map(|f| match f {
            FieldMarker::Instruction(i) => Some(i.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        instructions.iter().any(|i| i.trim() == "PAGE"),
        "ODT fidelity [page-number]: the PAGE instruction must survive, got {instructions:?}"
    );
    assert!(
        instructions.iter().any(|i| i.trim() == "NUMPAGES"),
        "ODT fidelity [page-number]: the NUMPAGES instruction must survive, got {instructions:?}"
    );
    // The cached results render — they must survive too.
    let cached: Vec<&str> = header_p
        .runs
        .iter()
        .filter(|r| r.field.is_none() && !r.text.is_empty())
        .map(|r| r.text.as_str())
        .collect();
    assert!(
        cached.contains(&"Page ") && cached.contains(&" of ") && cached.contains(&"1"),
        "ODT fidelity [page-number]: the field's cached result must survive, got {cached:?}"
    );
    assert_eq!(
        header_p.fields.len(),
        2,
        "ODT fidelity [page-number]: the typed field catalogue must be rebuilt"
    );

    let footer = body
        .footer
        .as_ref()
        .expect("ODT fidelity [footer]: the running footer must come back");
    let footer_text: String = footer
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => {
                Some(p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        footer_text.trim(),
        "WO RT footer text",
        "ODT fidelity [footer]: the footer text must survive, got {footer_text:?}"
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

// ── CLASS B: the nine attributes the round-trip census measured as
//    "persisted-save-xml" (in the package, lost on the way back) ────────────

/// The CLASS B probe document: exactly the states the nine census rows
/// (`bold`, `italic`, `underline`, `strikeThrough`, `applyHeading1/2/3`,
/// `applyHeading2-styled-run`, `insertOrderedList`) plant in the model.
fn class_b_body() -> DocxBody {
    let run = |text: &str| DocxRun {
        text: text.to_string(),
        ..DocxRun::default()
    };
    DocxBody {
        blocks: vec![
            // bold / italic / underline / strikeThrough: four marked runs in
            // one plain paragraph, one attribute each.
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        text: "brave".to_string(),
                        bold: true,
                        ..run("brave")
                    },
                    DocxRun {
                        text: "slant".to_string(),
                        italic: true,
                        ..run("slant")
                    },
                    DocxRun {
                        text: "line".to_string(),
                        underline: Some(UnderlineType::Single),
                        ..run("line")
                    },
                    DocxRun {
                        text: "struck".to_string(),
                        strikethrough: true,
                        ..run("struck")
                    },
                ],
                ..DocxParagraph::default()
            }),
            // applyHeading1/2/3: the style-gallery cards set style_id.
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Heading1".to_string()),
                runs: vec![run("h1 text")],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Heading2".to_string()),
                runs: vec![run("h2 text")],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Heading3".to_string()),
                runs: vec![run("h3 text")],
                ..DocxParagraph::default()
            }),
            // applyHeading2-styled-run: the heading carries a run with its
            // own character formatting (the census applies H2 to a block
            // that already holds a styled span).
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Heading2".to_string()),
                runs: vec![
                    DocxRun {
                        text: "loud".to_string(),
                        bold: true,
                        color: Some("CC0000".to_string()),
                        ..run("loud")
                    },
                    DocxRun {
                        text: "calm".to_string(),
                        italic: true,
                        ..run("calm")
                    },
                ],
                ..DocxParagraph::default()
            }),
            // insertOrderedList: the ordered list op plants numId 2.
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    num_id: Some(2),
                    ilvl: Some(0),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("step one")],
                ..DocxParagraph::default()
            }),
        ],
        ..DocxBody::default()
    }
}

fn save_class_b_as_odt() -> Vec<u8> {
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties::default(),
        relationships: Vec::new(),
        docx_body: Some(class_b_body()),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc)
        .expect("serialize the class-b docx fixture");
    let handle = create_document(&bytes, "docx").expect("open the fixture");
    serialize_document_to_odt(handle).expect("save as ODT")
}

/// One CLASS B attribute: save -> reopen, then find the run carrying
/// `text` and check it with `check`.
fn reopened_run_of(text: &str) -> DocxRun {
    let odt = save_class_b_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    paragraphs(&body)
        .into_iter()
        .flat_map(|p| p.runs.iter().cloned())
        .find(|r| r.text == text)
        .unwrap_or_else(|| panic!("CLASS B: run '{text}' lost entirely on save->open"))
}

#[test]
fn class_b_bold_survives_save_open() {
    let run = reopened_run_of("brave");
    assert!(run.bold, "ODT fidelity [bold]: lost on save->open");
    assert!(
        !run.italic && run.underline.is_none() && !run.strikethrough,
        "ODT fidelity [bold]: neighbours must stay clean"
    );
}

#[test]
fn class_b_italic_survives_save_open() {
    let run = reopened_run_of("slant");
    assert!(run.italic, "ODT fidelity [italic]: lost on save->open");
    assert!(
        !run.bold && run.underline.is_none() && !run.strikethrough,
        "ODT fidelity [italic]: neighbours must stay clean"
    );
}

#[test]
fn class_b_underline_survives_save_open() {
    let run = reopened_run_of("line");
    assert_eq!(
        run.underline,
        Some(UnderlineType::Single),
        "ODT fidelity [underline]: lost on save->open"
    );
    assert!(
        !run.bold && !run.italic && !run.strikethrough,
        "ODT fidelity [underline]: neighbours must stay clean"
    );
}

#[test]
fn class_b_strike_survives_save_open() {
    let run = reopened_run_of("struck");
    assert!(
        run.strikethrough,
        "ODT fidelity [strikeThrough]: lost on save->open"
    );
    assert!(
        !run.bold && !run.italic && run.underline.is_none(),
        "ODT fidelity [strikeThrough]: neighbours must stay clean"
    );
}

/// applyHeadingN: the reopened paragraph must carry the HeadingN style.
fn reopened_heading(text: &str) -> DocxParagraph {
    let odt = save_class_b_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    paragraphs(&body)
        .into_iter()
        .find(|p| p.runs.iter().any(|r| r.text == text))
        .cloned()
        .unwrap_or_else(|| panic!("CLASS B: heading '{text}' lost entirely on save->open"))
}

#[test]
fn class_b_apply_heading1_survives_save_open() {
    let para = reopened_heading("h1 text");
    assert_eq!(
        para.style_id.as_deref(),
        Some("Heading1"),
        "ODT fidelity [applyHeading1]: lost on save->open"
    );
}

#[test]
fn class_b_apply_heading2_survives_save_open() {
    let para = reopened_heading("h2 text");
    assert_eq!(
        para.style_id.as_deref(),
        Some("Heading2"),
        "ODT fidelity [applyHeading2]: lost on save->open"
    );
}

#[test]
fn class_b_apply_heading3_survives_save_open() {
    let para = reopened_heading("h3 text");
    assert_eq!(
        para.style_id.as_deref(),
        Some("Heading3"),
        "ODT fidelity [applyHeading3]: lost on save->open"
    );
}

/// applyHeading2-styled-run: the heading's runs must come back WITH their
/// own character formatting — a heading that flattens its styled runs into
/// one plain bold string is data loss the user sees immediately.
#[test]
fn class_b_apply_heading2_styled_run_survives_save_open() {
    let para = reopened_heading("loud");
    assert_eq!(
        para.style_id.as_deref(),
        Some("Heading2"),
        "ODT fidelity [applyHeading2-styled-run]: the heading level lost on save->open"
    );
    let loud = para
        .runs
        .iter()
        .find(|r| r.text == "loud")
        .expect("the styled run must survive as its own run");
    assert!(
        loud.bold,
        "ODT fidelity [applyHeading2-styled-run]: bold lost on save->open"
    );
    assert_eq!(
        loud.color.as_deref(),
        Some("CC0000"),
        "ODT fidelity [applyHeading2-styled-run]: color lost on save->open"
    );
    let calm = para
        .runs
        .iter()
        .find(|r| r.text == "calm")
        .expect("the second styled run must survive as its own run");
    assert!(
        calm.italic,
        "ODT fidelity [applyHeading2-styled-run]: italic lost on save->open"
    );
}

#[test]
fn class_b_insert_ordered_list_survives_save_open() {
    let odt = save_class_b_as_odt();
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let step = paragraphs(&body)
        .into_iter()
        .find(|p| p.runs.iter().any(|r| r.text == "step one"))
        .expect("CLASS B: the ordered list item lost entirely on save->open");
    assert_eq!(
        step.properties.num_id,
        Some(2),
        "ODT fidelity [insertOrderedList]: the ordered numbering lost on save->open"
    );
}

// ── X6-PAGE: the page geometry (raw_sect_pr) rides the ODT lane both ways ──
//
// The docx lane keeps every page.* mutation (raw_sect_pr persists through
// set_page_geometry_tw / set_cols_tw); the measured ODT drop register's 23-row
// page bucket lost exactly `raw_sect_pr` on save→reload. These tests prove the
// leg: the verbatim `w:` sectPr children ride the page layout (fo: attributes
// for ODF readers + foreign `w:` elements for the exact shape), and the open
// half rebuilds `raw_sect_pr` byte-for-byte.

/// Save a one-paragraph body with the given raw sectPr as ODT (the real save
/// path: create_document(docx) → serialize_document_to_odt).
fn save_sect_pr_as_odt(raw_sect_pr: Option<String>) -> Vec<u8> {
    let body = DocxBody {
        blocks: vec![DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "page".to_string(),
                ..DocxRun::default()
            }],
            ..DocxParagraph::default()
        })],
        raw_sect_pr,
        ..DocxBody::default()
    };
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties::default(),
        relationships: Vec::new(),
        docx_body: Some(body),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc)
        .expect("serialize the docx fixture");
    let handle = create_document(&bytes, "docx").expect("open the fixture");
    serialize_document_to_odt(handle).expect("save as ODT")
}

/// The representative page-geometry shapes, spelled exactly the way the
/// editor's own ops write them (set_page_geometry_tw / set_cols_tw surgery on
/// the boot fixture's sectPr — `w:type` and `w:docGrid` ride along).
fn representative_sect_prs() -> Vec<(&'static str, String)> {
    let pg_sz = |w: i32, h: i32, orient: &str| {
        format!(r#"<w:pgSz w:w="{w}" w:h="{h}" w:orient="{orient}"/>"#)
    };
    let pg_mar = |top: i32, right: i32, bottom: i32, left: i32| {
        format!(
            r#"<w:pgMar w:top="{top}" w:right="{right}" w:bottom="{bottom}" w:left="{left}" w:header="720" w:footer="720" w:gutter="0"/>"#
        )
    };
    let wrap = |inner: String| {
        format!("<w:sectPr><w:type w:val=\"nextPage\"/>{inner}<w:docGrid w:linePitch=\"360\"/></w:sectPr>")
    };
    vec![
        (
            "us-letter",
            wrap(format!(
                "{}{}{}",
                pg_sz(12240, 15840, "portrait"),
                pg_mar(1440, 1440, 1440, 1440),
                r#"<w:cols w:space="720"/>"#
            )),
        ),
        (
            "a3",
            wrap(format!(
                "{}{}{}",
                pg_sz(16838, 23811, "portrait"),
                pg_mar(1440, 1440, 1440, 1440),
                r#"<w:cols w:space="720"/>"#
            )),
        ),
        (
            "landscape",
            wrap(format!(
                "{}{}{}",
                pg_sz(15840, 12240, "landscape"),
                pg_mar(1440, 1440, 1440, 1440),
                r#"<w:cols w:space="720"/>"#
            )),
        ),
        (
            "custom-margins",
            wrap(format!(
                "{}{}{}",
                pg_sz(12240, 15840, "portrait"),
                pg_mar(1080, 999, 720, 1234),
                r#"<w:cols w:space="720"/>"#
            )),
        ),
        (
            "two-column",
            wrap(format!(
                "{}{}{}",
                pg_sz(12240, 15840, "portrait"),
                pg_mar(1440, 1440, 1440, 1440),
                r#"<w:cols w:num="2" w:space="720"/>"#
            )),
        ),
        (
            "a4",
            wrap(format!(
                "{}{}{}",
                pg_sz(11906, 16838, "portrait"),
                pg_mar(1440, 1440, 1440, 1440),
                r#"<w:cols w:space="720"/>"#
            )),
        ),
    ]
}

#[test]
fn page_geometry_raw_sect_pr_survives_save_open_exactly() {
    for (row, raw) in representative_sect_prs() {
        let odt = save_sect_pr_as_odt(Some(raw.clone()));
        let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
        let body = extract_body(handle).expect("model registered");
        assert_eq!(
            body.raw_sect_pr.as_deref(),
            Some(raw.as_str()),
            "PAGE[{row}]: raw_sect_pr lost its exact shape through the ODT save/reboot (pre-save vs reloaded)"
        );
    }
}

#[test]
fn page_geometry_gutter_and_paper_src_survive_save_open_exactly() {
    // The Margins dialog's gutter field and the Size dialog's paper source
    // ride w:pgMar/@w:gutter and w:paperSrc — same surgery, same exactness.
    let raw = "<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\" w:orient=\"portrait\"/>\
<w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"666\" w:footer=\"777\" w:gutter=\"88\"/>\
<w:paperSrc w:val=\"7\"/><w:cols w:space=\"720\"/></w:sectPr>";
    let odt = save_sect_pr_as_odt(Some(raw.to_string()));
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    assert_eq!(body.raw_sect_pr.as_deref(), Some(raw));
}

#[test]
fn page_geometry_none_stays_none_through_save_open() {
    // A body with no stated sectPr must not GAIN one on the round trip —
    // null == null is as exact as string equality.
    let odt = save_sect_pr_as_odt(None);
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    assert!(
        body.raw_sect_pr.is_none(),
        "PAGE[none]: a sectPr-less body must stay sectPr-less (got {:?})",
        body.raw_sect_pr
    );
}

#[test]
fn saved_odt_styles_xml_carries_the_page_layout() {
    // Positive lane checks: the package really states the geometry (fo: cm
    // attributes a reader renders) AND the verbatim w: children (the exact
    // shape the reader rebuilds).
    let raw = representative_sect_prs()
        .into_iter()
        .find(|(n, _)| *n == "us-letter")
        .unwrap()
        .1;
    let odt = save_sect_pr_as_odt(Some(raw));
    let styles = zip_entry(&odt, "styles.xml");
    assert!(
        styles.contains(r#"fo:page-width="21.5900cm""#),
        "PAGE: styles.xml must state fo:page-width (2.54cm per inch)"
    );
    assert!(
        styles.contains(r#"fo:page-height="27.9400cm""#),
        "PAGE: styles.xml must state fo:page-height"
    );
    assert!(
        styles.contains(r#"fo:margin-top="2.5400cm""#),
        "PAGE: styles.xml must state fo:margin-top"
    );
    assert!(
        styles.contains(r#"style:print-orientation="portrait""#),
        "PAGE: styles.xml must state the orientation"
    );
    assert!(
        styles.contains(r#"<w:pgSz w:w="12240" w:h="15840" w:orient="portrait"/>"#),
        "PAGE: styles.xml must carry the verbatim w:pgSz"
    );
    assert!(
        styles.contains(r#"<w:docGrid w:linePitch="360"/>"#),
        "PAGE: styles.xml must carry the verbatim w:docGrid"
    );
}

#[test]
fn foreign_odt_geometry_synthesizes_the_canonical_sect_pr() {
    // A foreign ODT states its page setup ONLY as fo: attributes — the open
    // half synthesizes the canonical fragment the editor itself writes, and
    // the twips↔cm conversion is exact (1440 twips = 2.54 cm).
    let layout = wo_odf::model::OdfPageLayout {
        name: "Mpm1".to_string(),
        page_width: Some("21.5900cm".to_string()),
        page_height: Some("27.9400cm".to_string()),
        margin_top: Some("1.2700cm".to_string()),
        margin_bottom: Some("2.0000cm".to_string()),
        margin_left: Some("1.0000cm".to_string()),
        margin_right: Some("3.3300cm".to_string()),
        orientation: Some("portrait".to_string()),
        header: None,
        footer: None,
        sect_children: Vec::new(),
    };
    let doc = wo_odf::model::OdfDocument {
        doc_type: wo_odf::model::OdfType::Text,
        version: "1.2".to_string(),
        metadata: wo_odf::model::OdfMetadata::default(),
        content: wo_odf::model::OdfContent::Text {
            content: Vec::new(),
            page_layouts: vec![layout],
            sections: vec![],
        },
        manifest: vec![],
        fonts: vec![],
        styles: vec![],
        automatic_cell_styles: vec![],
    };
    let body = odt_bridge::odf_to_docx_body(&doc);
    assert_eq!(
        body.raw_sect_pr.as_deref(),
        Some(
            r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840" w:orient="portrait"/><w:pgMar w:top="720" w:right="1888" w:bottom="1134" w:left="567" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#
        ),
        "PAGE[foreign]: the fo:-only layout must synthesize the canonical sectPr with exact twips"
    );
}

#[test]
fn cm_twips_conversion_is_lossless_across_the_twip_range() {
    // Every twip value a page geometry can carry must survive the cm string:
    // 1440 twips = 1 in = 2.54 cm, four decimals, round-trip exact.
    for tw in [
        1i32, 88, 360, 567, 720, 1134, 11906, 12240, 15840, 16838, 23811, 65535,
    ] {
        let cm = wo_odf::model::cm_of_twips(tw);
        assert_eq!(
            wo_odf::model::twips_of_length(&cm),
            Some(tw),
            "PAGE[cm]: {tw} twips did not survive the ODF length {cm}"
        );
    }
    assert_eq!(
        wo_odf::model::twips_of_length("1in"),
        Some(1440),
        "PAGE[cm]: 1in must be 1440 twips"
    );
    assert_eq!(
        wo_odf::model::twips_of_length("2.54cm"),
        Some(1440),
        "PAGE[cm]: 2.54cm must be 1440 twips"
    );
}

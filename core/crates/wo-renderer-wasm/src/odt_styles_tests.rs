//! X6-STYLES: the 19-row run/paragraph-formatting bucket of the measured ODT
//! drop register (wo-test-harness knowledge/ODT-PLANE.md §4) — every class the
//! census-odt probe lost must survive the REAL save/open pair with its run
//! structure intact.
//!
//! THE FINDING, verbatim: "the probe's styled runs lose
//! blocks[N].runs[M].bold/italic/underline/color/font_size/highlight → null
//! on ODT reboot". The mechanism (probe replicated on the rich fixture): the
//! styled-span SAVE path dropped comment-anchor runs, complex-field marker
//! runs and formatted empty runs — shifting every run index, so the registered
//! paths read null against a differently-shaped paragraph — and the
//! line-spacing carrier only accepted a stated lineRule. These tests pin the
//! whole class: run markers, run formatting AND paragraph formatting through
//! `serialize_document_to_odt` -> the sniffed odt open -> the model.

use super::*;
use wo_ooxml::model::{
    CommentAnchor, DocxBorder, DocxParagraphBorders, FieldMarker, LineSpacingRule, OoxmlDocument,
    OoxmlFormat, UnderlineType,
};
use wo_ooxml::OoxmlSerializer;

/// One border side exactly as the borders op writes it (`w:pBdr` box).
fn border_side() -> DocxBorder {
    DocxBorder {
        style: "single".into(),
        size: Some(8),
        color: Some("000000".into()),
        space: Some(1),
    }
}

/// The probe document: a commented styled paragraph (the comment runs are
/// marker runs AROUND the styled text), a TOC-shaped complex field (marker
/// runs + a styled cached result), and the paragraph-formatting kitchen sink
/// written the way the shading/borders/line-spacing ops write them —
/// `w:line` WITHOUT a `w:lineRule` included.
fn styles_body() -> DocxBody {
    let run = |text: &str| DocxRun {
        text: text.to_string(),
        ..DocxRun::default()
    };
    DocxBody {
        blocks: vec![
            // 0: comment-anchored styled run — the census's block[0] shape
            // (runs[1] is THE registered bold/color/… path).
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        comment_anchor: Some(CommentAnchor::Start("7".to_string())),
                        ..run("")
                    },
                    DocxRun {
                        text: "alpha beta gamma".to_string(),
                        bold: true,
                        italic: true,
                        underline: Some(UnderlineType::Single),
                        color: Some("000000".to_string()),
                        highlight: Some("FFFF00".to_string()),
                        font_size: Some(28),
                        font: Some("Georgia".to_string()),
                        ..run("alpha beta gamma")
                    },
                    DocxRun {
                        comment_anchor: Some(CommentAnchor::End("7".to_string())),
                        ..run("")
                    },
                    DocxRun {
                        comment_anchor: Some(CommentAnchor::Reference("7".to_string())),
                        ..run("")
                    },
                ],
                ..DocxParagraph::default()
            }),
            // 1: a complex field the ODF field vocabulary cannot spell —
            // the marker run sequence + the styled cached result (the
            // census's block[1]: runs[3] is THE registered path).
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        field: Some(FieldMarker::Begin {
                            dirty: false,
                            locked: false,
                        }),
                        ..run("")
                    },
                    DocxRun {
                        field: Some(FieldMarker::Instruction(
                            " TOC \\o \"1-3\" \\h ".to_string(),
                        )),
                        ..run("")
                    },
                    DocxRun {
                        field: Some(FieldMarker::Separate),
                        ..run("")
                    },
                    DocxRun {
                        text: "First chapter".to_string(),
                        bold: true,
                        ..run("First chapter")
                    },
                    DocxRun {
                        field: Some(FieldMarker::End),
                        ..run("")
                    },
                ],
                ..DocxParagraph::default()
            }),
            // 2: paragraph formatting — shading + box borders + 1.5 line
            // spacing (360 240ths, NO rule: the line-spacing dialog's op).
            DocxBlock::Paragraph(DocxParagraph {
                style_id: Some("Heading2".to_string()),
                properties: DocxParagraphProperties {
                    shading: Some("D9D9D9".to_string()),
                    borders: Some(DocxParagraphBorders {
                        top: Some(border_side()),
                        right: Some(border_side()),
                        bottom: Some(border_side()),
                        left: Some(border_side()),
                    }),
                    spacing_line: Some(360),
                    spacing_line_rule: None,
                    ..DocxParagraphProperties::default()
                },
                runs: vec![run("shaded, bordered, spaced")],
                ..DocxParagraph::default()
            }),
        ],
        ..DocxBody::default()
    }
}

/// The REAL save: the docx fixture through `create_document`'s docx arm ->
/// `serialize_document_to_odt` (the canonical ODT save).
fn save_styles_doc_as_odt() -> Vec<u8> {
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: Default::default(),
        relationships: Vec::new(),
        docx_body: Some(styles_body()),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc)
        .expect("serialize the docx fixture");
    let handle = create_document(&bytes, "docx").expect("open the fixture");
    serialize_document_to_odt(handle).expect("save as ODT")
}

#[test]
fn odt_save_open_keeps_the_run_sequence_and_every_registered_styling_path() {
    let odt = save_styles_doc_as_odt();
    assert!(
        wo_odf::is_odf_file(&odt),
        "the canonical save must be a real ODT"
    );
    let handle = create_document(&odt, "odt").expect("the saved ODT must re-open");
    let body = extract_body(handle).expect("model registered");
    let paras = body
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(paras.len(), 3, "every paragraph survives, in order");

    // Block 0: the run sequence keeps its indices — the comment marker
    // runs are back at 0/2/3, the styled run at 1 (THE registered path).
    let b0 = &paras[0].runs;
    assert_eq!(b0.len(), 4, "the commented paragraph keeps all four runs");
    assert_eq!(
        b0[0].comment_anchor,
        Some(CommentAnchor::Start("7".to_string())),
        "runs[0]: the comment range start is back"
    );
    assert_eq!(
        b0[2].comment_anchor,
        Some(CommentAnchor::End("7".to_string())),
        "runs[2]: the comment range end is back"
    );
    assert_eq!(
        b0[3].comment_anchor,
        Some(CommentAnchor::Reference("7".to_string())),
        "runs[3]: the comment reference is back"
    );
    let styled = &b0[1];
    assert_eq!(
        styled.text, "alpha beta gamma",
        "runs[1]: the styled run's text"
    );
    assert!(styled.bold, "blocks[0].runs[1].bold: lost on save->open");
    assert!(
        styled.italic,
        "blocks[0].runs[1].italic: lost on save->open"
    );
    assert_eq!(
        styled.underline,
        Some(UnderlineType::Single),
        "blocks[0].runs[1].underline: lost on save->open"
    );
    assert_eq!(
        styled.color.as_deref(),
        Some("000000"),
        "blocks[0].runs[1].color: lost on save->open"
    );
    assert_eq!(
        styled.highlight.as_deref(),
        Some("FFFF00"),
        "blocks[0].runs[1].highlight: lost on save->open"
    );
    assert_eq!(
        styled.font_size,
        Some(28),
        "blocks[0].runs[1].font_size: lost on save->open"
    );
    assert_eq!(
        styled.font.as_deref(),
        Some("Georgia"),
        "blocks[0].runs[1].font: lost on save->open"
    );

    // Block 1: the complex field keeps its five-marker run shape and the
    // styled cached result sits at runs[3] (THE registered path).
    let b1 = &paras[1].runs;
    assert_eq!(b1.len(), 5, "the complex field keeps its run-for-run shape");
    assert_eq!(
        b1[0].field,
        Some(FieldMarker::Begin {
            dirty: false,
            locked: false
        }),
        "runs[0]: field begin is back"
    );
    assert_eq!(
        b1[1].field,
        Some(FieldMarker::Instruction(
            " TOC \\o \"1-3\" \\h ".to_string()
        )),
        "runs[1]: the instruction chunk is back verbatim"
    );
    assert_eq!(
        b1[2].field,
        Some(FieldMarker::Separate),
        "runs[2]: separate is back"
    );
    assert!(
        b1[3].bold,
        "blocks[1].runs[3].bold (the cached result): lost on save->open"
    );
    assert_eq!(
        b1[3].text, "First chapter",
        "runs[3]: the cached result text"
    );
    assert_eq!(
        b1[4].field,
        Some(FieldMarker::End),
        "runs[4]: field end is back"
    );

    // Block 2: paragraph formatting — shading, box borders, 1.5 spacing.
    let props = &paras[2].properties;
    assert_eq!(
        props.shading.as_deref(),
        Some("D9D9D9"),
        "blocks[2].properties.shading: lost on save->open"
    );
    let borders = props
        .borders
        .as_ref()
        .expect("blocks[2].properties.borders: lost on save->open");
    for (name, side) in [
        ("bottom", borders.bottom.as_ref()),
        ("left", borders.left.as_ref()),
        ("right", borders.right.as_ref()),
        ("top", borders.top.as_ref()),
    ] {
        let side = side.unwrap_or_else(|| panic!("borders.{name}: lost on save->open"));
        assert_eq!(
            side.color.as_deref(),
            Some("000000"),
            "borders.{name}.color"
        );
        assert_eq!(side.size, Some(8), "borders.{name}.size (w:sz eighths)");
        assert_eq!(side.space, Some(1), "borders.{name}.space");
        assert_eq!(side.style, "single", "borders.{name}.style");
    }
    assert_eq!(
        props.spacing_line,
        Some(360),
        "blocks[2].properties.spacing_line: lost on save->open (w:line with no lineRule)"
    );
}

#[test]
fn odt_save_open_marks_paragraph_props_when_only_the_fill_or_border_changes() {
    // A paragraph whose ONLY direct formatting is a shading fill (or a
    // border) must still mint its carrier — is_empty guards the mint.
    let mut body = styles_body();
    if let Some(DocxBlock::Paragraph(p)) = body.blocks.get_mut(2) {
        p.properties.spacing_line = None;
    }
    if let Some(DocxBlock::Paragraph(p)) = body.blocks.first_mut() {
        for r in p.runs.iter_mut() {
            *r = DocxRun {
                text: r.text.clone(),
                comment_anchor: r.comment_anchor.clone(),
                ..DocxRun::default()
            };
        }
    }
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: Default::default(),
        relationships: Vec::new(),
        docx_body: Some(body),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new().serialize(&doc).expect("docx");
    let h = create_document(&bytes, "docx").expect("open");
    let odt = serialize_document_to_odt(h).expect("odt");
    let h2 = create_document(&odt, "odt").expect("reopen");
    let body2 = extract_body(h2).expect("model");
    let paras = body2
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        paras[2].properties.shading.as_deref(),
        Some("D9D9D9"),
        "a shading-only carrier must survive"
    );
    assert!(
        paras[2].properties.borders.is_some(),
        "a borders-only carrier must survive"
    );
    assert_eq!(
        paras[2].properties.spacing_line, None,
        "no stated spacing stays unstated"
    );
}

#[test]
fn odt_line_spacing_rule_round_trips_both_ways() {
    // A STATED rule keeps its rule; the default (None) reads Auto.
    let mut body = styles_body();
    if let Some(DocxBlock::Paragraph(p)) = body.blocks.get_mut(2) {
        p.properties.shading = None;
        p.properties.borders = None;
        p.properties.spacing_line = Some(240);
        p.properties.spacing_line_rule = Some(LineSpacingRule::Exact);
    }
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: Default::default(),
        relationships: Vec::new(),
        docx_body: Some(body),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new().serialize(&doc).expect("docx");
    let h = create_document(&bytes, "docx").expect("open");
    let odt = serialize_document_to_odt(h).expect("odt");
    let h2 = create_document(&odt, "odt").expect("reopen");
    let body2 = extract_body(h2).expect("model");
    let Some(DocxBlock::Paragraph(p)) = body2.blocks.get(2) else {
        panic!("the formatted paragraph survives");
    };
    assert_eq!(
        p.properties.spacing_line,
        Some(240),
        "Exact twips round-trip"
    );
    assert_eq!(
        p.properties.spacing_line_rule,
        Some(LineSpacingRule::Exact),
        "a stated lineRule rides the carrier"
    );
}

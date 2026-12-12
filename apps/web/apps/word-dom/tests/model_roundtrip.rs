//! The spike's model-level self-check: the same `DocOp` path the `beforeinput` handler drives,
//! run natively against the fixture. This is the anti-Goodhart test: it asserts on the
//! DOCUMENT (text at the right path, unknown structures intact, a real re-parse), never on a
//! status string.
//!
//! The DOM half (caret stability, IME, paste) can only be proven in a browser — that is the
//! human dogfood card, not a unit test.

use wo_ooxml::model::{DocxBlock, OoxmlDocument, OoxmlFormat};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};
use wo_ooxml_ops::{DocModel, DocOp, RunAttrs};

const FIXTURE_DOCX: &[u8] = include_bytes!("../../ribbon-leptos/tests/fixture/rich-fixture.docx");

fn text_of(body: &wo_ooxml::model::DocxBody, block: usize) -> String {
    match &body.blocks[block] {
        DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.as_str()).collect(),
        DocxBlock::Table(_) => String::new(),
        DocxBlock::Image(_) => String::new(),
    }
}

/// The exact sequence the editor performs: open, type, Enter, Backspace across the end,
/// bold, undo, serialize, reopen.
#[test]
fn type_enter_backspace_bold_undo_and_round_trip() {
    let doc = OoxmlParser::new()
        .parse(FIXTURE_DOCX)
        .expect("fixture parses");
    let mut body = doc.docx_body.clone().expect("fixture has a body");
    let footer_before = body.footer.clone();
    let comments_before = body.comments.clone();
    assert!(!text_of(&body, 0).is_empty(), "paragraph 0 has text");

    // 1. Type "Hello " at the end of paragraph 0 (the DOM caret maps to this offset).
    let len0 = text_of(&body, 0).chars().count();
    let mut undo: Vec<DocOp> = Vec::new();
    let inv = DocModel { body: &mut body }
        .apply(&DocOp::InsertText {
            para: 0,
            char: len0,
            text: "Hello world".into(),
        })
        .unwrap();
    undo.push(inv);
    assert!(text_of(&body, 0).ends_with("Hello world"));

    // 2. Enter in the middle of what we typed → a new paragraph 1 with the tail.
    let split_at = len0 + 6;
    let inv = DocModel { body: &mut body }
        .apply(&DocOp::SplitParagraph {
            para: 0,
            char: split_at,
        })
        .unwrap();
    undo.push(inv);
    assert_eq!(
        text_of(&body, 0),
        format!(
            "{}Hello ",
            text_of(&body, 0)
                .trim_end_matches("world")
                .trim_end_matches("Hello ")
        )
    );
    assert_eq!(text_of(&body, 1), "world");

    // 3. Backspace at the start of paragraph 1 → merge back.
    let inv = DocModel { body: &mut body }
        .apply(&DocOp::MergeWithPrevious { para: 1 })
        .unwrap();
    undo.push(inv);
    assert!(text_of(&body, 0).ends_with("Hello world"));
    assert_eq!(
        body.blocks.len(),
        doc.docx_body.as_ref().unwrap().blocks.len(),
        "merge restores the block count"
    );

    // 4. Bold the typed word.
    let inv = DocModel { body: &mut body }
        .apply(&DocOp::FormatRun {
            para: 0,
            start_char: len0,
            end_char: len0 + 11,
            attrs: RunAttrs {
                bold: Some(true),
                ..Default::default()
            },
        })
        .unwrap();
    undo.push(inv);
    let bold_chars: usize = match &body.blocks[0] {
        DocxBlock::Paragraph(p) => p
            .runs
            .iter()
            .filter(|r| r.bold)
            .map(|r| r.text.chars().count())
            .sum(),
        _ => 0,
    };
    assert_eq!(bold_chars, 11, "exactly the typed word is bold");

    // 5. Undo everything in reverse (the editor's Ctrl+Z path: apply the inverse).
    for op in undo.into_iter().rev() {
        DocModel { body: &mut body }.apply(&op).unwrap();
    }
    assert_eq!(
        text_of(&body, 0),
        text_of(doc.docx_body.as_ref().unwrap(), 0),
        "undo restores the text"
    );
    let bold_chars: usize = match &body.blocks[0] {
        DocxBlock::Paragraph(p) => p.runs.iter().filter(|r| r.bold).count(),
        _ => 0,
    };
    assert_eq!(bold_chars, 0, "undo restores the formatting");

    // 6. Round trip: what Save sends is what Load reads back, with the fixture's furniture intact.
    let out = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".into(),
        content_types: vec![],
        main_part: Some("word/document.xml".into()),
        shared_strings: vec![],
        part_count: 0,
        core_properties: Default::default(),
        relationships: vec![],
        docx_body: Some(body.clone()),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new().serialize(&out).expect("serializes");
    let reopened = OoxmlParser::new().parse(&bytes).expect("re-parses");
    let body2 = reopened.docx_body.unwrap();
    assert_eq!(text_of(&body2, 0), text_of(&body, 0));
    assert_eq!(
        body2.comments.len(),
        comments_before.len(),
        "comments survive"
    );
    assert!(
        body2.footer.is_some() == footer_before.is_some(),
        "footer survives"
    );
}

/// Table cell editing round-trips through DOCX serialize → re-parse.
#[test]
fn table_cell_edit_bold_split_undo_and_round_trip() {
    use wo_ooxml::model::{
        DocxBody, DocxParagraph, DocxRun, DocxTable, DocxTableCell, DocxTableProperties,
        DocxTableRow,
    };

    let cell = |t: &str| DocxTableCell {
        paragraphs: vec![DocxParagraph {
            runs: vec![DocxRun {
                text: t.into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        column_span: 1,
        row_span: 1,
        width: None,
        shading: None,
        raw_tc_pr: None,
    };
    let mut body = DocxBody::new();
    body.push_paragraph(DocxParagraph {
        runs: vec![DocxRun {
            text: "Before table".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    body.blocks.push(DocxBlock::Table(DocxTable {
        rows: vec![
            DocxTableRow {
                cells: vec![cell("cell r0c0"), cell("cell r0c1")],
                height: None,
                is_header: false,
            },
            DocxTableRow {
                cells: vec![cell("cell r1c0"), cell("cell r1c1")],
                height: None,
                is_header: false,
            },
        ],
        properties: DocxTableProperties::default(),
        raw_tbl_pr: None,
        raw_tbl_grid: None,
    }));

    // Insert, split, bold inside cell (0, 1).
    DocModel { body: &mut body }
        .apply(&DocOp::InCell {
            table: 1,
            row: 0,
            cell: 1,
            op: Box::new(DocOp::InsertText {
                para: 0,
                char: 9,
                text: " edited".into(),
            }),
        })
        .unwrap();
    let inv_bold = DocModel { body: &mut body }
        .apply(&DocOp::InCell {
            table: 1,
            row: 0,
            cell: 1,
            op: Box::new(DocOp::FormatRun {
                para: 0,
                start_char: 10,
                end_char: 16,
                attrs: RunAttrs {
                    bold: Some(true),
                    ..Default::default()
                },
            }),
        })
        .unwrap();
    DocModel { body: &mut body }
        .apply(&DocOp::InCell {
            table: 1,
            row: 0,
            cell: 1,
            op: Box::new(DocOp::SplitParagraph { para: 0, char: 9 }),
        })
        .unwrap();

    // Serialize → re-parse: edited cell text and two cell paragraphs survive DOCX round-trip.
    let out = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".into(),
        content_types: vec![],
        main_part: Some("word/document.xml".into()),
        shared_strings: vec![],
        part_count: 0,
        core_properties: Default::default(),
        relationships: vec![],
        docx_body: Some(body.clone()),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new().serialize(&out).expect("serializes");
    let reopened = OoxmlParser::new().parse(&bytes).expect("re-parses");
    let body2 = reopened.docx_body.unwrap();
    let DocxBlock::Table(t2) = &body2.blocks[1] else {
        panic!("expected table at block 1 after re-parse");
    };
    let paras: Vec<String> = t2.rows[0].cells[1]
        .paragraphs
        .iter()
        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect())
        .collect();
    assert_eq!(paras, vec!["cell r0c1", " edited"]);
    assert!(
        t2.rows[0].cells[1].paragraphs[1]
            .runs
            .iter()
            .any(|r| r.bold && r.text.contains("edited")),
        "bold inside table cell survives DOCX round-trip"
    );

    // Undo merge + bold works cleanly on the in-memory model.
    DocModel { body: &mut body }
        .apply(&DocOp::InCell {
            table: 1,
            row: 0,
            cell: 1,
            op: Box::new(DocOp::MergeWithPrevious { para: 1 }),
        })
        .unwrap();
    DocModel { body: &mut body }.apply(&inv_bold).unwrap();
    let DocxBlock::Table(t) = &body.blocks[1] else {
        panic!("expected table");
    };
    assert_eq!(t.rows[0].cells[1].paragraphs.len(), 1);
    assert!(!t.rows[0].cells[1].paragraphs[0].runs.iter().any(|r| r.bold));
}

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

/// Insert › Table: the engine's `InsertTable` lands a Word grid after the caret's paragraph,
/// typing lands in its first cell through the same `InCell` path the editor drives, the file
/// Save writes carries the grid (tblGrid, three rows, nine cells, borders), and Undo removes it.
#[test]
fn insert_table_types_in_first_cell_and_round_trips() {
    use std::io::{Cursor, Read};

    let doc = OoxmlParser::new()
        .parse(FIXTURE_DOCX)
        .expect("fixture parses");
    let mut body = doc.docx_body.clone().expect("fixture has a body");
    let blocks_before = body.blocks.len();

    // 1. Insert a 3 × 3 table after paragraph 0 — what the ribbon's Table picker does.
    let undo_insert = DocModel { body: &mut body }
        .apply(&DocOp::InsertTable {
            after_para: 0,
            rows: 3,
            cols: 3,
        })
        .unwrap();
    assert_eq!(undo_insert, DocOp::DeleteTable { table: 1 });
    assert_eq!(body.blocks.len(), blocks_before + 1);
    let DocxBlock::Table(t) = &body.blocks[1] else {
        panic!("expected the new table at block 1");
    };
    assert_eq!(t.rows.len(), 3);
    assert!(t.rows.iter().all(|r| r.cells.len() == 3));
    assert!(
        t.rows
            .iter()
            .flat_map(|r| &r.cells)
            .all(|c| c.paragraphs.len() == 1
                && c.paragraphs[0].runs.iter().all(|r| r.text.is_empty())),
        "every cell is one empty paragraph"
    );
    assert_eq!(
        text_of(&body, 0),
        text_of(doc.docx_body.as_ref().unwrap(), 0)
    );

    // 2. Type into the first cell, the way a keystroke there does.
    DocModel { body: &mut body }
        .apply(&DocOp::InCell {
            table: 1,
            row: 0,
            cell: 0,
            op: Box::new(DocOp::InsertText {
                para: 0,
                char: 0,
                text: "Cell one".into(),
            }),
        })
        .unwrap();

    // 3. The file: Word's table — a grid of three columns sharing the text width, single
    //    borders, three rows of three cells, the typed text in the first one.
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
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).expect("a zip package");
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .expect("document.xml")
        .read_to_string(&mut xml)
        .unwrap();
    let typed_at = xml.find("Cell one").expect("the typed cell is in the file");
    let tbl = xml[..typed_at]
        .rfind("<w:tbl>")
        .expect("the table around the typed cell");
    let ours = &xml[tbl..xml[tbl..].find("</w:tbl>").unwrap() + tbl + "</w:tbl>".len()];
    assert!(
        ours.contains(
            "<w:tblPr><w:tblW w:w=\"8306\" w:type=\"dxa\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:color=\"auto\" w:space=\"0\"/>"
        ),
        "the table is as wide as the text and bordered: {ours}"
    );
    assert!(ours.contains("<w:insideV w:val=\"single\""), "{ours}");
    assert!(
        ours.contains("<w:tblGrid><w:gridCol w:w=\"2768\"/><w:gridCol w:w=\"2768\"/><w:gridCol w:w=\"2770\"/></w:tblGrid>"),
        "three grid columns share the width: {ours}"
    );
    assert_eq!(ours.matches("<w:tr>").count(), 3);
    assert_eq!(ours.matches("<w:tc>").count(), 9);
    // Each row: two cells a grid column wide, the last one the remainder.
    assert_eq!(
        ours.matches("<w:tcPr><w:tcW w:w=\"2768\" w:type=\"dxa\"/></w:tcPr>")
            .count(),
        6,
        "{ours}"
    );
    assert_eq!(
        ours.matches("<w:tcPr><w:tcW w:w=\"2770\" w:type=\"dxa\"/></w:tcPr>")
            .count(),
        3,
        "{ours}"
    );
    assert!(ours.contains("<w:t xml:space=\"preserve\">Cell one</w:t>"));
    assert_eq!(
        ours.matches("<w:r></w:r>").count(),
        8,
        "the other cells stay empty"
    );

    // 4. Re-open: the grid, its borders and the typed cell come back.
    let reopened = OoxmlParser::new().parse(&bytes).expect("re-parses");
    let body2 = reopened.docx_body.unwrap();
    assert_eq!(body2.blocks.len(), blocks_before + 1);
    let DocxBlock::Table(t2) = &body2.blocks[1] else {
        panic!("expected the table at block 1 after re-parse");
    };
    assert_eq!(t2.rows.len(), 3);
    assert_eq!(
        t2.rows[0].cells[0].paragraphs[0]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect::<String>(),
        "Cell one"
    );
    assert_eq!(
        t2.raw_tbl_grid
            .as_deref()
            .map(|g| g.matches("<w:gridCol").count()),
        Some(3)
    );
    assert!(t2.raw_tbl_pr.as_deref().unwrap().contains("<w:tblBorders>"));

    // 5. Undo: the document is exactly what it was.
    DocModel { body: &mut body }.apply(&undo_insert).unwrap();
    assert_eq!(body.blocks.len(), blocks_before);
    assert_eq!(
        text_of(&body, 0),
        text_of(doc.docx_body.as_ref().unwrap(), 0)
    );
}

/// Insert › Picture's model path: a PNG inserted after paragraph 0 at its own pixel size (the
/// IHDR's 120 × 80, 9525 EMU to the pixel) is an image block with the file's bytes; the file
/// Save writes carries the picture as Word does — a drawing inside a paragraph, the bytes as a
/// media part, a relationship the blip embeds — and re-opening it gives the picture back at
/// the same size; Undo takes the picture out again.
#[test]
fn insert_picture_lands_after_the_paragraph_and_round_trips() {
    use std::io::{Cursor, Read};

    use wo_ooxml_ops::WrapMode;

    let doc = OoxmlParser::new()
        .parse(FIXTURE_DOCX)
        .expect("fixture parses");
    let mut body = doc.docx_body.clone().expect("fixture has a body");
    let blocks_before = body.blocks.len();
    let media_before: Vec<String> = body.media.iter().map(|m| m.name.clone()).collect();

    // A PNG's signature and IHDR — enough for the package to carry it as image/png.
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png.extend_from_slice(b"\x00\x00\x00\x0dIHDR");
    png.extend_from_slice(&120u32.to_be_bytes());
    png.extend_from_slice(&80u32.to_be_bytes());
    png.extend_from_slice(&[8, 2, 0, 0, 0]);

    // 1. The picture after paragraph 0, at the size its header carries.
    let undo_insert = DocModel { body: &mut body }
        .apply(&DocOp::InsertImage {
            after_para: 0,
            bytes: png.clone(),
            width_emu: 120 * 9525,
            height_emu: 80 * 9525,
            wrap: WrapMode::Inline,
        })
        .unwrap();
    assert_eq!(undo_insert, DocOp::DeleteParagraph { para: 1 });
    assert_eq!(body.blocks.len(), blocks_before + 1);
    let DocxBlock::Image(img) = &body.blocks[1] else {
        panic!("expected the picture at block 1");
    };
    assert_eq!(img.bytes, png);
    assert_eq!((img.width_emu, img.height_emu), (120 * 9525, 80 * 9525));
    assert_eq!(img.wrap_mode, "inline");

    // 2. Save: the picture is a paragraph with a drawing, its bytes a media part, a relationship.
    let saved = OoxmlSerializer::new()
        .serialize(&OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: vec![],
            main_part: Some("word/document.xml".into()),
            shared_strings: vec![],
            part_count: 0,
            core_properties: Default::default(),
            relationships: vec![],
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        })
        .expect("serializes");
    let mut archive = zip::ZipArchive::new(Cursor::new(&saved)).expect("a zip package");
    let mut names: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
        .collect();
    names.sort();
    let media: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("word/media/") && !media_before.iter().any(|m| **n == *m))
        .collect();
    assert_eq!(media.len(), 1, "one new media part: {names:?}");
    assert!(media[0].ends_with(".png"), "{}", media[0]);
    let mut part = Vec::new();
    archive
        .by_name(media[0])
        .unwrap()
        .read_to_end(&mut part)
        .unwrap();
    assert_eq!(part, png, "the bytes come back byte for byte");
    let mut document_xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document_xml)
        .unwrap();
    assert!(
        document_xml.contains("<w:p><w:r><w:drawing><wp:inline"),
        "the drawing is inside a paragraph: {document_xml}"
    );
    assert!(document_xml.contains("<wp:extent cx=\"1143000\" cy=\"762000\"/>"));
    let rid = document_xml
        .split("<a:blip r:embed=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the blip embeds a relationship");
    let mut rels = String::new();
    archive
        .by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    let target = media[0].trim_start_matches("word/");
    assert!(
        rels.contains(&format!(
            "<Relationship Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{target}\"/>"
        )),
        "{rels}"
    );
    drop(archive);

    // 3. Re-open: the picture is a paragraph whose run embeds the part, at the same size.
    let reopened = OoxmlParser::new().parse(&saved).expect("re-parses");
    let body2 = reopened.docx_body.unwrap();
    assert_eq!(body2.blocks.len(), blocks_before + 1);
    let DocxBlock::Paragraph(p2) = &body2.blocks[1] else {
        panic!("expected the picture paragraph at block 1 after re-parse");
    };
    let run = p2
        .runs
        .iter()
        .find(|r| r.image_rid.is_some())
        .expect("an image run");
    assert_eq!(run.image_rid.as_deref(), Some(rid));
    assert_eq!(run.image_width_emu, Some(120 * 9525));
    assert_eq!(run.image_height_emu, Some(80 * 9525));
    assert!(
        body2
            .media
            .iter()
            .any(|m| m.name == *media[0] && m.bytes == png)
    );

    // 4. Undo: the document is exactly what it was.
    DocModel { body: &mut body }
        .apply(&undo_insert)
        .expect("the inverse takes the picture out");
    assert_eq!(body.blocks.len(), blocks_before);
    assert_eq!(
        text_of(&body, 0),
        text_of(doc.docx_body.as_ref().unwrap(), 0)
    );
}

/// The save-bridge regression the gate's `comments` flow caught on the merged tree (WD-GATE):
/// the fixture carries `word/comments.xml` with two comments; the session adds a third through
/// the editor's own `DocOp::AddComment`; `current_docx` serializes the minimal package and
/// merges it over the original carrier (`wo_ooxml::merge_package`). The merge kept the carrier's
/// `comments.xml` over the edited one, so the new comment vanished on save and the reopened
/// document showed two comments. The comments parts are model-owned: the saved package carries
/// the session's three, and the rest of the carrier still rides.
#[test]
fn a_comment_added_in_the_session_survives_the_save_bridge() {
    use std::io::{Cursor, Read};
    use wo_ooxml::model::Comment;

    let doc = OoxmlParser::new()
        .parse(FIXTURE_DOCX)
        .expect("fixture parses");
    let mut body = doc.docx_body.clone().expect("fixture has a body");
    let before = body.comments.len();
    assert!(before >= 2, "the fixture carries comments: {before}");

    // The editor's Review › New comment: one AddComment fences the selection and lists the entry.
    let end = text_of(&body, 4).chars().count();
    let id = wo_ooxml_ops::next_comment_id(&body);
    DocModel { body: &mut body }
        .apply(&DocOp::AddComment {
            para: 4,
            start_char: 0,
            end_char: end,
            comment: Comment {
                id: id.clone(),
                author: "Gate".into(),
                date: "2026-12-22T00:00:00Z".into(),
                text: "Check this list.".into(),
                resolved: false,
                parent_id: None,
            },
        })
        .expect("the comment lands");
    assert_eq!(body.comments.len(), before + 1);

    // `current_docx`: the minimal serialization merged over the original carrier.
    let out = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".into(),
        content_types: vec![],
        main_part: Some("word/document.xml".into()),
        shared_strings: vec![],
        part_count: 0,
        core_properties: Default::default(),
        relationships: vec![],
        docx_body: Some(body),
        xlsx_workbook: None,
    };
    let minimal = OoxmlSerializer::new().serialize(&out).expect("serializes");
    let saved = wo_ooxml::merge_package(FIXTURE_DOCX, &minimal).expect("the bridge merges");

    let part = |name: &str| -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(saved.as_slice())).expect("saved zip");
        let mut s = String::new();
        zip.by_name(name)
            .unwrap_or_else(|e| panic!("{name} rides the saved package: {e}"))
            .read_to_string(&mut s)
            .expect("read");
        s
    };
    let comments_xml = part("word/comments.xml");
    assert!(
        comments_xml.contains("Check this list."),
        "the session's comment must reach the saved comments part: {comments_xml}"
    );
    assert!(
        comments_xml.contains("Rewrite this opening."),
        "the fixture's own comments ride too: {comments_xml}"
    );
    assert!(
        part("word/commentsExtended.xml").contains(&format!("w15:paraId=\"{id}\"")),
        "the extended twin is the model's as well"
    );

    // What Load reads back: three comments, the new one anchored where it was posted.
    let reopened = OoxmlParser::new().parse(&saved).expect("re-parses");
    let body2 = reopened.docx_body.expect("saved body");
    assert_eq!(body2.comments.len(), before + 1, "the new comment survives the save");
    assert!(body2.comments.iter().any(|c| c.id == id && c.text == "Check this list."));
    let document_xml = part("word/document.xml");
    for marker in [
        format!("<w:commentRangeStart w:id=\"{id}\"/>"),
        format!("<w:commentRangeEnd w:id=\"{id}\"/>"),
        format!("<w:commentReference w:id=\"{id}\"/>"),
    ] {
        assert!(document_xml.contains(&marker), "anchored in the saved document: {marker}");
    }
    // The carrier's unmodeled parts still ride the merge.
    let zip = zip::ZipArchive::new(Cursor::new(saved.as_slice())).expect("saved zip");
    let names: Vec<String> = zip.file_names().map(String::from).collect();
    let original = zip::ZipArchive::new(Cursor::new(FIXTURE_DOCX)).expect("fixture zip");
    for name in original.file_names() {
        assert!(names.iter().any(|n| n == name), "{name} must ride the saved package");
    }
}

/// The second save-bridge regression the gate caught on the merged tree (WD-GATE, the `track`
/// flow): the fixture carries `word/settings.xml` with the Track changes switch off; Review ›
/// Track changes writes `w:trackRevisions` into the model's settings (typed and into the raw
/// capture) and the serializer emits the part — but the merge kept the carrier's part, so the
/// saved file said the switch was off and the reopened document lost it. The settings part is
/// model-owned: the switch reaches the saved file, and the carrier's other settings ride along
/// (the raw capture is the carrier's part plus the edit).
#[test]
fn a_track_changes_switch_survives_the_save_bridge() {
    use std::io::{Cursor, Read};

    let doc = OoxmlParser::new()
        .parse(FIXTURE_DOCX)
        .expect("fixture parses");
    let mut body = doc.docx_body.clone().expect("fixture has a body");
    assert!(
        !wo_ooxml_ops::DocModel { body: &mut body }.track_changes(),
        "the fixture's switch is off"
    );

    // The editor's Review › Track changes.
    wo_ooxml_ops::DocModel { body: &mut body }.set_track_changes(true);
    assert!(wo_ooxml_ops::DocModel { body: &mut body }.track_changes());

    // `current_docx`: the minimal serialization merged over the original carrier.
    let out = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".into(),
        content_types: vec![],
        main_part: Some("word/document.xml".into()),
        shared_strings: vec![],
        part_count: 0,
        core_properties: Default::default(),
        relationships: vec![],
        docx_body: Some(body),
        xlsx_workbook: None,
    };
    let minimal = OoxmlSerializer::new().serialize(&out).expect("serializes");
    let saved = wo_ooxml::merge_package(FIXTURE_DOCX, &minimal).expect("the bridge merges");

    let part = |bytes: &[u8], name: &str| -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
        let mut s = String::new();
        zip.by_name(name)
            .unwrap_or_else(|e| panic!("{name} rides the package: {e}"))
            .read_to_string(&mut s)
            .expect("read");
        s
    };
    let settings = part(&saved, "word/settings.xml");
    assert!(
        settings.contains("trackRevisions"),
        "the switch must reach the saved settings part: {settings}"
    );
    assert!(
        settings.contains("<w:defaultTabStop"),
        "the carrier's own settings ride along with the edit: {settings}"
    );
    assert!(
        !part(FIXTURE_DOCX, "word/settings.xml").contains("trackRevisions"),
        "the carrier's part alone does not carry the switch (so this is the merge's doing)"
    );

    // What Load reads back: the switch is on.
    let reopened = OoxmlParser::new().parse(&saved).expect("re-parses");
    let body2 = reopened.docx_body.expect("saved body");
    assert!(
        wo_ooxml_ops::DocModel { body: &mut body2.clone() }.track_changes(),
        "the reopened document has Track changes on"
    );
}

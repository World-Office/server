//! OOXML DOCX serializer.
//!
//! Serializes an `OoxmlDocument` into a valid DOCX file (ZIP of XML files).

/// DOCX serializer — converts an `OoxmlDocument` into a valid DOCX ZIP.
pub struct OoxmlSerializer;

// Part writers grouped by OOXML part (OOXML-PARTS-SPLIT): document.xml,
// styles.xml, numbering.xml, settings.xml, headers/footers, comments,
// themes, presentation, worksheets, charts, and the package plumbing.
mod parts;

pub(crate) fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}
impl Default for OoxmlSerializer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "congruence_tests.rs"]
mod congruence_tests;

// P2-04: style-chain resolution tests (docDefaults / basedOn / latentStyles).

#[cfg(test)]
#[cfg(test)]
#[path = "tests.rs"]
mod parts_split_regression;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    use wo_common::units;

    fn make_minimal_doc() -> OoxmlDocument {
        OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                settings: None,
                footnotes_raw: None,
                media: vec![],
                image_rels: vec![],
                hyperlink_rels: vec![],
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
                raw_sect_pr: None,
                header: None,
                footer: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    raw_flds: Vec::new(),
                    fields: Vec::new(),
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    runs: vec![DocxRun {
                        footnote_rid: None,
                        image_rid: None,
                        image_width_emu: None,
                        image_height_emu: None,
                        text: "Hello World".to_string(),
                        bold: false,
                        italic: false,
                        underline: None,
                        strikethrough: false,
                        double_strikethrough: false,
                        font: None,
                        font_size: None,
                        font_size_cs: None,
                        color: None,
                        highlight: None,
                        vertical_alignment: None,
                        small_caps: false,
                        all_caps: false,
                        raw_rpr: None,
                        drawing: None,
                        hyperlink_rid: None,
                        comment_anchor: None,
                        field: None,
                        revision: None,
                        hyperlink_anchor: None,
                        hyperlink_tooltip: None,
                        bookmark: None,
                        sdt: None,
                        pict: None,
                        alternate_content: None,
                        math: None,
                    }],
                    raw_ppr: None,
                    section_properties: None,
                })],
            }),
        }
    }

    fn zip_entry_names(data: &[u8]) -> Vec<String> {
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        (0..archive.len())
            .filter_map(|i| {
                archive
                    .by_index(i)
                    .ok()
                    .and_then(|f| f.name().ok().map(|n| n.into_owned()))
            })
            .collect()
    }

    fn read_zip_entry(data: &[u8], name: &str) -> String {
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut file = archive.by_name(name).unwrap();
        let mut contents = String::new();
        std::io::Read::read_to_string(&mut file, &mut contents).unwrap();
        contents
    }

    #[test]
    fn test_serialize_pagebreak_run_roundtrip() {
        // A \u{c} run (page-break marker from html -> docx) must serialize as
        // the canonical <w:br w:type="page"/> — raw control chars are invalid
        // XML — and parse back to a \u{c} run.
        let mut doc = make_minimal_doc();
        if let Some(body) = doc.docx_body.as_mut() {
            body.blocks.insert(
                0,
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "\u{c}".to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            );
        }
        let bytes = OoxmlSerializer::new().serialize(&doc).unwrap();
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");
        assert!(doc_xml.contains("<w:br w:type=\"page\"/>"), "{doc_xml}");
        assert!(!doc_xml.contains('\u{c}'), "raw control char in XML");
        let parsed = crate::OoxmlParser::new().parse(&bytes).unwrap();
        let para = match &parsed.docx_body.as_ref().unwrap().blocks[0] {
            DocxBlock::Paragraph(p) => p,
            other => panic!("expected paragraph, got {other:?}"),
        };
        assert_eq!(extract_run_text_joined(&para.runs), "\u{c}");
    }

    fn extract_run_text_joined(runs: &[DocxRun]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn test_serialize_minimal_document() {
        let doc = make_minimal_doc();
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        // Verify it's a valid ZIP
        assert!(bytes.len() > 4);
        assert_eq!(bytes[0], 0x50); // PK header
        assert_eq!(bytes[1], 0x4B);

        // Check required entries
        let entries = zip_entry_names(&bytes);
        assert!(entries.iter().any(|x| x == "[Content_Types].xml"));
        assert!(entries.iter().any(|x| x == "_rels/.rels"));
        assert!(entries.iter().any(|x| x == "word/document.xml"));
        assert!(entries.iter().any(|x| x == "word/_rels/document.xml.rels"));
        assert!(entries.iter().any(|x| x == "word/styles.xml"));
        assert!(entries.iter().any(|x| x == "docProps/core.xml"));

        // Verify document content
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");
        assert!(doc_xml.contains("Hello World"));
        assert!(doc_xml.contains("<w:p>"));
        assert!(doc_xml.contains("<w:r>"));
        assert!(doc_xml.contains("<w:t"));
    }

    #[test]
    fn test_serialize_formatted_paragraph() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                settings: None,
                footnotes_raw: None,
                media: vec![],
                image_rels: vec![],
                hyperlink_rels: vec![],
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
                raw_sect_pr: None,
                header: None,
                footer: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    raw_flds: Vec::new(),
                    fields: Vec::new(),
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    runs: vec![
                        DocxRun {
                            footnote_rid: None,
                            image_rid: None,
                            image_width_emu: None,
                            image_height_emu: None,
                            text: "Bold".to_string(),
                            bold: true,
                            italic: false,
                            underline: None,
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: None,
                            font_size_cs: None,
                            color: None,
                            highlight: None,
                            vertical_alignment: None,
                            small_caps: false,
                            all_caps: false,
                            raw_rpr: None,
                            drawing: None,
                            hyperlink_rid: None,
                            comment_anchor: None,
                            field: None,
                            revision: None,
                            hyperlink_anchor: None,
                            hyperlink_tooltip: None,
                            bookmark: None,
                            sdt: None,
                            pict: None,
                            alternate_content: None,
                            math: None,
                        },
                        DocxRun {
                            footnote_rid: None,
                            image_rid: None,
                            image_width_emu: None,
                            image_height_emu: None,
                            text: "Italic".to_string(),
                            bold: false,
                            italic: true,
                            underline: None,
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: None,
                            font_size_cs: None,
                            color: None,
                            highlight: None,
                            vertical_alignment: None,
                            small_caps: false,
                            all_caps: false,
                            raw_rpr: None,
                            drawing: None,
                            hyperlink_rid: None,
                            comment_anchor: None,
                            field: None,
                            revision: None,
                            hyperlink_anchor: None,
                            hyperlink_tooltip: None,
                            bookmark: None,
                            sdt: None,
                            pict: None,
                            alternate_content: None,
                            math: None,
                        },
                        DocxRun {
                            footnote_rid: None,
                            image_rid: None,
                            image_width_emu: None,
                            image_height_emu: None,
                            text: "Underline".to_string(),
                            bold: false,
                            italic: false,
                            underline: Some(UnderlineType::Single),
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: None,
                            font_size_cs: None,
                            color: None,
                            highlight: None,
                            vertical_alignment: None,
                            small_caps: false,
                            all_caps: false,
                            raw_rpr: None,
                            drawing: None,
                            hyperlink_rid: None,
                            comment_anchor: None,
                            field: None,
                            revision: None,
                            hyperlink_anchor: None,
                            hyperlink_tooltip: None,
                            bookmark: None,
                            sdt: None,
                            pict: None,
                            alternate_content: None,
                            math: None,
                        },
                    ],
                    raw_ppr: None,
                    section_properties: None,
                })],
            }),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");

        assert!(doc_xml.contains("<w:b/>"));
        assert!(doc_xml.contains("<w:i/>"));
        assert!(doc_xml.contains("<w:u w:val=\"single\"/>"));
        assert!(doc_xml.contains("Bold"));
        assert!(doc_xml.contains("Italic"));
        assert!(doc_xml.contains("Underline"));
    }

    #[test]
    fn test_serialize_multiple_paragraphs() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                settings: None,
                footnotes_raw: None,
                media: vec![],
                image_rels: vec![],
                hyperlink_rels: vec![],
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
                raw_sect_pr: None,
                header: None,
                footer: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        raw_flds: Vec::new(),
                        fields: Vec::new(),
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        runs: vec![DocxRun {
                            footnote_rid: None,
                            image_rid: None,
                            image_width_emu: None,
                            image_height_emu: None,
                            text: "First".to_string(),
                            bold: false,
                            italic: false,
                            underline: None,
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: None,
                            font_size_cs: None,
                            color: None,
                            highlight: None,
                            vertical_alignment: None,
                            small_caps: false,
                            all_caps: false,
                            raw_rpr: None,
                            drawing: None,
                            hyperlink_rid: None,
                            comment_anchor: None,
                            field: None,
                            revision: None,
                            hyperlink_anchor: None,
                            hyperlink_tooltip: None,
                            bookmark: None,
                            sdt: None,
                            pict: None,
                            alternate_content: None,
                            math: None,
                        }],
                        raw_ppr: None,
                        section_properties: None,
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        raw_flds: Vec::new(),
                        fields: Vec::new(),
                        style_id: None,
                        properties: DocxParagraphProperties {
                            alignment: Some(TextAlignment::Center),
                            ..Default::default()
                        },
                        runs: vec![DocxRun {
                            footnote_rid: None,
                            image_rid: None,
                            image_width_emu: None,
                            image_height_emu: None,
                            text: "Second".to_string(),
                            bold: false,
                            italic: false,
                            underline: None,
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: None,
                            font_size_cs: None,
                            color: None,
                            highlight: None,
                            vertical_alignment: None,
                            small_caps: false,
                            all_caps: false,
                            raw_rpr: None,
                            drawing: None,
                            hyperlink_rid: None,
                            comment_anchor: None,
                            field: None,
                            revision: None,
                            hyperlink_anchor: None,
                            hyperlink_tooltip: None,
                            bookmark: None,
                            sdt: None,
                            pict: None,
                            alternate_content: None,
                            math: None,
                        }],
                        raw_ppr: None,
                        section_properties: None,
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        raw_flds: Vec::new(),
                        fields: Vec::new(),
                        style_id: None,
                        properties: DocxParagraphProperties {
                            alignment: Some(TextAlignment::Right),
                            ..Default::default()
                        },
                        runs: vec![DocxRun {
                            footnote_rid: None,
                            image_rid: None,
                            image_width_emu: None,
                            image_height_emu: None,
                            text: "Third".to_string(),
                            bold: false,
                            italic: false,
                            underline: None,
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: None,
                            font_size_cs: None,
                            color: None,
                            highlight: None,
                            vertical_alignment: None,
                            small_caps: false,
                            all_caps: false,
                            raw_rpr: None,
                            drawing: None,
                            hyperlink_rid: None,
                            comment_anchor: None,
                            field: None,
                            revision: None,
                            hyperlink_anchor: None,
                            hyperlink_tooltip: None,
                            bookmark: None,
                            sdt: None,
                            pict: None,
                            alternate_content: None,
                            math: None,
                        }],
                        raw_ppr: None,
                        section_properties: None,
                    }),
                ],
            }),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");

        assert!(doc_xml.contains("First"));
        assert!(doc_xml.contains("Second"));
        assert!(doc_xml.contains("Third"));
        assert!(doc_xml.contains("w:val=\"center\""));
        assert!(doc_xml.contains("w:val=\"right\""));
        // Should have 3 <w:p> elements
        assert_eq!(doc_xml.matches("<w:p>").count(), 3);
    }

    #[test]
    fn test_serialize_with_table() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                settings: None,
                footnotes_raw: None,
                media: vec![],
                image_rels: vec![],
                hyperlink_rels: vec![],
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
                raw_sect_pr: None,
                header: None,
                footer: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
                blocks: vec![DocxBlock::Table(DocxTable {
                    rows: vec![
                        DocxTableRow {
                            cells: vec![
                                DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        raw_flds: Vec::new(),
                                        fields: Vec::new(),
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        runs: vec![DocxRun {
                                            footnote_rid: None,
                                            image_rid: None,
                                            image_width_emu: None,
                                            image_height_emu: None,
                                            text: "A1".to_string(),
                                            bold: true,
                                            italic: false,
                                            underline: None,
                                            strikethrough: false,
                                            double_strikethrough: false,
                                            font: None,
                                            font_size: None,
                                            font_size_cs: None,
                                            color: None,
                                            highlight: None,
                                            vertical_alignment: None,
                                            small_caps: false,
                                            all_caps: false,
                                            raw_rpr: None,
                                            drawing: None,
                                            hyperlink_rid: None,
                                            comment_anchor: None,
                                            field: None,
                                            revision: None,
                                            hyperlink_anchor: None,
                                            hyperlink_tooltip: None,
                                            bookmark: None,
                                            sdt: None,
                                            pict: None,
                                            alternate_content: None,
                                            math: None,
                                        }],
                                        raw_ppr: None,
                                        section_properties: None,
                                    }],
                                    column_span: 1,
                                    row_span: 1,
                                    width: None,
                                    shading: None,
                                    raw_tc_pr: None,
                                },
                                DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        raw_flds: Vec::new(),
                                        fields: Vec::new(),
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        runs: vec![DocxRun {
                                            footnote_rid: None,
                                            image_rid: None,
                                            image_width_emu: None,
                                            image_height_emu: None,
                                            text: "B1".to_string(),
                                            bold: true,
                                            italic: false,
                                            underline: None,
                                            strikethrough: false,
                                            double_strikethrough: false,
                                            font: None,
                                            font_size: None,
                                            font_size_cs: None,
                                            color: None,
                                            highlight: None,
                                            vertical_alignment: None,
                                            small_caps: false,
                                            all_caps: false,
                                            raw_rpr: None,
                                            drawing: None,
                                            hyperlink_rid: None,
                                            comment_anchor: None,
                                            field: None,
                                            revision: None,
                                            hyperlink_anchor: None,
                                            hyperlink_tooltip: None,
                                            bookmark: None,
                                            sdt: None,
                                            pict: None,
                                            alternate_content: None,
                                            math: None,
                                        }],
                                        raw_ppr: None,
                                        section_properties: None,
                                    }],
                                    column_span: 1,
                                    row_span: 1,
                                    width: None,
                                    shading: None,
                                    raw_tc_pr: None,
                                },
                            ],
                            height: None,
                            is_header: true,
                        },
                        DocxTableRow {
                            cells: vec![
                                DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        raw_flds: Vec::new(),
                                        fields: Vec::new(),
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        runs: vec![DocxRun {
                                            footnote_rid: None,
                                            image_rid: None,
                                            image_width_emu: None,
                                            image_height_emu: None,
                                            text: "A2".to_string(),
                                            bold: false,
                                            italic: false,
                                            underline: None,
                                            strikethrough: false,
                                            double_strikethrough: false,
                                            font: None,
                                            font_size: None,
                                            font_size_cs: None,
                                            color: None,
                                            highlight: None,
                                            vertical_alignment: None,
                                            small_caps: false,
                                            all_caps: false,
                                            raw_rpr: None,
                                            drawing: None,
                                            hyperlink_rid: None,
                                            comment_anchor: None,
                                            field: None,
                                            revision: None,
                                            hyperlink_anchor: None,
                                            hyperlink_tooltip: None,
                                            bookmark: None,
                                            sdt: None,
                                            pict: None,
                                            alternate_content: None,
                                            math: None,
                                        }],
                                        raw_ppr: None,
                                        section_properties: None,
                                    }],
                                    column_span: 1,
                                    row_span: 1,
                                    width: None,
                                    shading: None,
                                    raw_tc_pr: None,
                                },
                                DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        raw_flds: Vec::new(),
                                        fields: Vec::new(),
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        runs: vec![DocxRun {
                                            footnote_rid: None,
                                            image_rid: None,
                                            image_width_emu: None,
                                            image_height_emu: None,
                                            text: "B2".to_string(),
                                            bold: false,
                                            italic: false,
                                            underline: None,
                                            strikethrough: false,
                                            double_strikethrough: false,
                                            font: None,
                                            font_size: None,
                                            font_size_cs: None,
                                            color: None,
                                            highlight: None,
                                            vertical_alignment: None,
                                            small_caps: false,
                                            all_caps: false,
                                            raw_rpr: None,
                                            drawing: None,
                                            hyperlink_rid: None,
                                            comment_anchor: None,
                                            field: None,
                                            revision: None,
                                            hyperlink_anchor: None,
                                            hyperlink_tooltip: None,
                                            bookmark: None,
                                            sdt: None,
                                            pict: None,
                                            alternate_content: None,
                                            math: None,
                                        }],
                                        raw_ppr: None,
                                        section_properties: None,
                                    }],
                                    column_span: 1,
                                    row_span: 1,
                                    width: None,
                                    shading: None,
                                    raw_tc_pr: None,
                                },
                            ],
                            height: None,
                            is_header: false,
                        },
                    ],
                    properties: DocxTableProperties::default(),
                    raw_tbl_pr: None,
                    raw_tbl_grid: None,
                })],
            }),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");

        assert!(doc_xml.contains("<w:tbl>"));
        assert!(doc_xml.contains("<w:tr>"));
        assert!(doc_xml.contains("<w:tc>"));
        assert!(doc_xml.contains("A1"));
        assert!(doc_xml.contains("B1"));
        assert!(doc_xml.contains("A2"));
        assert!(doc_xml.contains("B2"));
    }

    #[test]
    fn test_serialize_empty_document() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            docx_body: None,
            xlsx_workbook: None,
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        // Should still be a valid ZIP with all required parts
        assert_eq!(bytes[0], 0x50);
        assert_eq!(bytes[1], 0x4B);

        let entries = zip_entry_names(&bytes);
        assert!(entries.iter().any(|x| x == "[Content_Types].xml"));
        assert!(entries.iter().any(|x| x == "word/document.xml"));

        // Document should have an empty body
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");
        assert!(doc_xml.contains("<w:body>"));
        assert!(doc_xml.contains("<w:document"));
    }

    #[test]
    fn test_roundtrip_through_zip() {
        let doc = make_minimal_doc();
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        // Verify the output can be read back as a ZIP and parsed by OoxmlParser
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        assert!(archive.by_name("[Content_Types].xml").is_ok());
        assert!(archive.by_name("word/document.xml").is_ok());

        // Read document.xml and verify it's valid XML with expected content
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut doc_content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut doc_content).unwrap();
        assert!(doc_content.contains("Hello World"));
        assert!(doc_content.contains("xmlns:w="));
    }

    #[test]
    fn test_content_types_present() {
        let doc = make_minimal_doc();
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        let ct = read_zip_entry(&bytes, "[Content_Types].xml");
        assert!(ct.contains("application/vnd.openxmlformats-package.relationships+xml"));
        assert!(ct.contains("application/xml"));
        assert!(ct.contains("wordprocessingml.document.main+xml"));
        assert!(ct.contains("wordprocessingml.styles+xml"));
    }

    #[test]
    fn test_rels_present() {
        let doc = make_minimal_doc();
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        let rels = read_zip_entry(&bytes, "_rels/.rels");
        assert!(rels.contains("officeDocument"));
        assert!(rels.contains("word/document.xml"));

        let doc_rels = read_zip_entry(&bytes, "word/_rels/document.xml.rels");
        assert!(doc_rels.contains("styles"));
    }

    #[test]
    fn test_escape_xml() {
        assert_eq!(escape_xml("a&b"), "a&amp;b");
        assert_eq!(escape_xml("a<b"), "a&lt;b");
        assert_eq!(escape_xml("a>b"), "a&gt;b");
        assert_eq!(escape_xml("a\"b"), "a&quot;b");
        assert_eq!(escape_xml("a'b"), "a&apos;b");
        assert_eq!(escape_xml("plain"), "plain");
    }

    // --- PPTX serializer tests ---

    fn make_single_slide_presentation() -> PptxPresentation {
        PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Slide1".to_string(),
                notes: None,
                layout_id: None,
                master_id: None,
                background: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                shapes: vec![SlideShape::TextBox(TextBoxShape {
                    id: "2".to_string(),
                    bounds: Bounds {
                        x: 100,
                        y: 100,
                        cx: 5000000,
                        cy: 500000,
                    },
                    text_body: TextBody {
                        paragraphs: vec![DocxParagraph {
                            raw_flds: Vec::new(),
                            fields: Vec::new(),
                            style_id: None,
                            properties: DocxParagraphProperties::default(),
                            runs: vec![DocxRun {
                                footnote_rid: None,
                                image_rid: None,
                                image_width_emu: None,
                                image_height_emu: None,
                                text: "Hello PPTX".to_string(),
                                ..DocxRun::default()
                            }],
                            raw_ppr: None,
                            section_properties: None,
                        }],
                    },
                    fill: None,
                    effect: None,
                })],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        }
    }

    #[test]
    fn test_serialize_minimal_pptx() {
        let pres = make_single_slide_presentation();
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();

        assert!(bytes.len() > 4);
        assert_eq!(bytes[0], 0x50);
        assert_eq!(bytes[1], 0x4B);

        let entries = zip_entry_names(&bytes);
        assert!(entries.iter().any(|x| x == "[Content_Types].xml"));
        assert!(entries.iter().any(|x| x == "_rels/.rels"));
        assert!(entries.iter().any(|x| x == "ppt/presentation.xml"));
        assert!(entries
            .iter()
            .any(|x| x == "ppt/_rels/presentation.xml.rels"));
        assert!(entries.iter().any(|x| x == "ppt/slides/slide1.xml"));
        assert!(entries.iter().any(|x| x == "docProps/core.xml"));

        let slide_xml = read_zip_entry(&bytes, "ppt/slides/slide1.xml");
        assert!(slide_xml.contains("Hello PPTX"));
        assert!(slide_xml.contains("<p:sp>"));
        assert!(slide_xml.contains("<p:txBody>"));
        assert!(slide_xml.contains("<a:t>"));
        assert!(slide_xml.contains("<p:sld"));
    }

    #[test]
    fn test_serialize_pptx_multiple_slides() {
        let pres = PptxPresentation {
            slide_size: SlideSize::widescreen(),
            slides: vec![
                Slide {
                    id: 256,
                    name: "Slide1".to_string(),
                    layout_id: None,
                    master_id: None,
                    notes: None,
                    background: None,
                    transition: None,
                    animations: vec![],
                    timing_raw: None,
                    shapes: vec![SlideShape::TextBox(TextBoxShape {
                        id: "2".to_string(),
                        bounds: Bounds {
                            x: 0,
                            y: 0,
                            cx: 10 * units::IN_TO_EMU,
                            cy: 15 * units::IN_TO_EMU / 2,
                        },
                        text_body: TextBody {
                            paragraphs: vec![DocxParagraph {
                                raw_flds: Vec::new(),
                                fields: Vec::new(),
                                style_id: None,
                                properties: DocxParagraphProperties::default(),
                                runs: vec![DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "Slide One".to_string(),
                                    ..DocxRun::default()
                                }],
                                raw_ppr: None,
                                section_properties: None,
                            }],
                        },
                        fill: None,
                        effect: None,
                    })],
                },
                Slide {
                    id: 257,
                    name: "Slide2".to_string(),
                    layout_id: None,
                    master_id: None,
                    notes: None,
                    background: None,
                    transition: None,
                    animations: vec![],
                    timing_raw: None,
                    shapes: vec![SlideShape::TextBox(TextBoxShape {
                        id: "3".to_string(),
                        bounds: Bounds {
                            x: 0,
                            y: 0,
                            cx: 10 * units::IN_TO_EMU,
                            cy: 15 * units::IN_TO_EMU / 2,
                        },
                        text_body: TextBody {
                            paragraphs: vec![DocxParagraph {
                                raw_flds: Vec::new(),
                                fields: Vec::new(),
                                style_id: None,
                                properties: DocxParagraphProperties::default(),
                                runs: vec![DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "Slide Two".to_string(),
                                    ..DocxRun::default()
                                }],
                                raw_ppr: None,
                                section_properties: None,
                            }],
                        },
                        fill: None,
                        effect: None,
                    })],
                },
            ],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();

        let entries = zip_entry_names(&bytes);
        assert!(entries.iter().any(|x| x == "ppt/slides/slide1.xml"));
        assert!(entries.iter().any(|x| x == "ppt/slides/slide2.xml"));

        let slide1 = read_zip_entry(&bytes, "ppt/slides/slide1.xml");
        let slide2 = read_zip_entry(&bytes, "ppt/slides/slide2.xml");
        assert!(slide1.contains("Slide One"));
        assert!(slide2.contains("Slide Two"));

        let pres_xml = read_zip_entry(&bytes, "ppt/presentation.xml");
        assert!(pres_xml.contains("rId1"));
        assert!(pres_xml.contains("rId2"));

        let pres_rels = read_zip_entry(&bytes, "ppt/_rels/presentation.xml.rels");
        assert!(pres_rels.contains("slides/slide1.xml"));
        assert!(pres_rels.contains("slides/slide2.xml"));
    }

    #[test]
    fn test_serialize_pptx_slide_size() {
        // Standard 4:3
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            ..PptxPresentation {
                slides: vec![Slide {
                    id: 256,
                    name: "S1".to_string(),
                    layout_id: None,
                    master_id: None,
                    notes: None,
                    background: None,
                    transition: None,
                    animations: vec![],
                    timing_raw: None,
                    shapes: vec![],
                }],
                slide_masters: Vec::new(),
                theme: None,
                core_properties: CoreProperties::default(),
                slide_size: SlideSize::standard(),
            }
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();
        let pres_xml = read_zip_entry(&bytes, "ppt/presentation.xml");
        assert!(pres_xml.contains("cx=\"9144000\""));
        assert!(pres_xml.contains("cy=\"6858000\""));

        // Widescreen 16:9
        let pres_ws = PptxPresentation {
            slide_size: SlideSize::widescreen(),
            ..PptxPresentation {
                slides: vec![Slide {
                    id: 256,
                    name: "S1".to_string(),
                    layout_id: None,
                    master_id: None,
                    notes: None,
                    background: None,
                    transition: None,
                    animations: vec![],
                    timing_raw: None,
                    shapes: vec![],
                }],
                slide_masters: Vec::new(),
                theme: None,
                core_properties: CoreProperties::default(),
                slide_size: SlideSize::widescreen(),
            }
        };
        let bytes = ser.serialize_pptx(&pres_ws).unwrap();
        let pres_xml = read_zip_entry(&bytes, "ppt/presentation.xml");
        assert!(pres_xml.contains("cx=\"12192000\""));
        assert!(pres_xml.contains("cy=\"6858000\""));
    }

    #[test]
    fn test_serialize_pptx_placeholder() {
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Slide1".to_string(),
                notes: None,
                layout_id: None,
                master_id: None,
                background: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                shapes: vec![SlideShape::Placeholder(PlaceholderShape {
                    id: "3".to_string(),
                    bounds: Bounds {
                        x: 100,
                        y: 100,
                        cx: 5000000,
                        cy: 500000,
                    },
                    placeholder_type: "title".to_string(),
                    text_body: Some(TextBody {
                        paragraphs: vec![DocxParagraph {
                            raw_flds: Vec::new(),
                            fields: Vec::new(),
                            style_id: None,
                            properties: DocxParagraphProperties::default(),
                            runs: vec![DocxRun {
                                footnote_rid: None,
                                image_rid: None,
                                image_width_emu: None,
                                image_height_emu: None,
                                text: "Title Placeholder".to_string(),
                                ..DocxRun::default()
                            }],
                            raw_ppr: None,
                            section_properties: None,
                        }],
                    }),
                    fill: None,
                    effect: None,
                })],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();
        let slide_xml = read_zip_entry(&bytes, "ppt/slides/slide1.xml");

        assert!(slide_xml.contains("<p:ph type=\"title\"/>"));
        assert!(slide_xml.contains("Title Placeholder"));
        assert!(slide_xml.contains("<a:t>"));
    }

    #[test]
    fn test_serialize_pptx_picture() {
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Slide1".to_string(),
                notes: None,
                layout_id: None,
                master_id: None,
                background: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                shapes: vec![SlideShape::Picture(PictureShape {
                    id: "4".to_string(),
                    bounds: Bounds {
                        x: 500000,
                        y: 500000,
                        cx: 2000000,
                        cy: 1500000,
                    },
                    name: "Photo.png".to_string(),
                    image_extension: "png".to_string(),
                    image_data: vec![],
                    effect: None,
                })],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();
        let slide_xml = read_zip_entry(&bytes, "ppt/slides/slide1.xml");

        assert!(slide_xml.contains("<p:pic>"));
        assert!(slide_xml.contains("Photo.png"));
        assert!(slide_xml.contains("<p:blipFill/>"));
    }

    #[test]
    fn test_serialize_pptx_formatted_text() {
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Slide1".to_string(),
                notes: None,
                layout_id: None,
                master_id: None,
                background: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                shapes: vec![SlideShape::TextBox(TextBoxShape {
                    id: "2".to_string(),
                    bounds: Bounds {
                        x: 100,
                        y: 100,
                        cx: 5000000,
                        cy: 500000,
                    },
                    text_body: TextBody {
                        paragraphs: vec![DocxParagraph {
                            raw_flds: Vec::new(),
                            fields: Vec::new(),
                            style_id: None,
                            properties: DocxParagraphProperties::default(),
                            runs: vec![
                                DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "Bold ".to_string(),
                                    bold: true,
                                    italic: false,
                                    underline: None,
                                    strikethrough: false,
                                    double_strikethrough: false,
                                    font: Some("Arial".to_string()),
                                    font_size: Some(24),
                                    font_size_cs: None,
                                    color: Some("FF0000".to_string()),
                                    highlight: None,
                                    vertical_alignment: None,
                                    small_caps: false,
                                    all_caps: false,
                                    raw_rpr: None,
                                    drawing: None,
                                    hyperlink_rid: None,
                                    comment_anchor: None,
                                    field: None,
                                    revision: None,
                                    hyperlink_anchor: None,
                                    hyperlink_tooltip: None,
                                    bookmark: None,
                                    sdt: None,
                                    pict: None,
                                    alternate_content: None,
                                    math: None,
                                },
                                DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "Italic".to_string(),
                                    bold: false,
                                    italic: true,
                                    underline: Some(UnderlineType::Single),
                                    ..DocxRun::default()
                                },
                                DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "Underline ".to_string(),
                                    bold: false,
                                    italic: false,
                                    underline: Some(UnderlineType::Single),
                                    ..DocxRun::default()
                                },
                                DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "Strikethrough".to_string(),
                                    bold: false,
                                    italic: false,
                                    underline: None,
                                    strikethrough: true,
                                    ..DocxRun::default()
                                },
                                DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "\n".to_string(),
                                    ..DocxRun::default()
                                },
                                DocxRun {
                                    footnote_rid: None,
                                    image_rid: None,
                                    image_width_emu: None,
                                    image_height_emu: None,
                                    text: "New line".to_string(),
                                    ..DocxRun::default()
                                },
                            ],
                            raw_ppr: None,
                            section_properties: None,
                        }],
                    },
                    fill: None,
                    effect: None,
                })],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();
        let slide_xml = read_zip_entry(&bytes, "ppt/slides/slide1.xml");

        assert!(slide_xml.contains("b=\"1\""));
        assert!(slide_xml.contains("i=\"1\""));
        assert!(slide_xml.contains("u=\"sng\""));
        assert!(slide_xml.contains("Arial"));
        assert!(slide_xml.contains("<a:br/>"));
        assert!(slide_xml.contains("Bold"));
        assert!(slide_xml.contains("Italic"));
        assert!(slide_xml.contains("New line"));
    }

    #[test]
    fn test_serialize_pptx_core_properties() {
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Slide1".to_string(),
                notes: None,
                layout_id: None,
                master_id: None,
                background: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                shapes: vec![],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties {
                title: Some("PPTX Test".to_string()),
                creator: Some("Author".to_string()),
                subject: Some("Test".to_string()),
                ..CoreProperties::default()
            },
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();
        let core = read_zip_entry(&bytes, "docProps/core.xml");

        assert!(core.contains("PPTX Test"));
        assert!(core.contains("Author"));
        assert!(core.contains("Test"));
    }

    #[test]
    fn test_serialize_pptx_content_types() {
        let pres = make_single_slide_presentation();
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();

        let ct = read_zip_entry(&bytes, "[Content_Types].xml");
        assert!(ct.contains("presentationml.presentation.main+xml"));
        assert!(ct.contains("presentationml.slide+xml"));
        assert!(ct.contains("/ppt/presentation.xml"));
        assert!(ct.contains("/ppt/slides/slide1.xml"));
    }

    #[test]
    fn test_serialize_pptx_transition_and_animation() {
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Animated".to_string(),
                layout_id: None,
                master_id: None,
                notes: None,
                background: None,
                transition: Some(SlideTransition {
                    effect: TransitionEffect::Fade,
                    duration: 0.5,
                    advance_mode: AdvanceMode::Timed,
                    advance_timing: 3.0,
                }),
                animations: vec![
                    AnimationData {
                        id: "1".to_string(),
                        effect: "fadeIn".to_string(),
                        category: "entrance".to_string(),
                        target: "2".to_string(),
                        start: "onClick".to_string(),
                        duration: 0.5,
                        delay: 0.0,
                    },
                    AnimationData {
                        id: "2".to_string(),
                        effect: "flyOut".to_string(),
                        category: "exit".to_string(),
                        target: "2".to_string(),
                        start: "afterPrevious".to_string(),
                        duration: 0.3,
                        delay: 1.0,
                    },
                ],
                timing_raw: None,
                shapes: vec![SlideShape::TextBox(TextBoxShape {
                    id: "2".to_string(),
                    bounds: Bounds {
                        x: 100,
                        y: 100,
                        cx: 5000000,
                        cy: 500000,
                    },
                    text_body: TextBody {
                        paragraphs: vec![DocxParagraph {
                            raw_flds: Vec::new(),
                            fields: Vec::new(),
                            style_id: None,
                            properties: DocxParagraphProperties::default(),
                            runs: vec![DocxRun {
                                footnote_rid: None,
                                image_rid: None,
                                image_width_emu: None,
                                image_height_emu: None,
                                text: "Animated".to_string(),
                                ..DocxRun::default()
                            }],
                            raw_ppr: None,
                            section_properties: None,
                        }],
                    },
                    fill: None,
                    effect: None,
                })],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();

        let slide_xml = read_zip_entry(&bytes, "ppt/slides/slide1.xml");
        // Must contain transition with fade effect, dur, advClick, advTm
        assert!(slide_xml.contains("<p:transition"));
        assert!(slide_xml.contains("dur=\"500\""));
        // advClick="0" because advance_mode is Timed
        assert!(slide_xml.contains("advClick=\"0\""));
        assert!(slide_xml.contains("advTm=\"3000\""));
        assert!(slide_xml.contains("<p:fade/>"));

        // Must contain timing with two animations
        assert!(slide_xml.contains("<p:timing>"));
        // First anim: onClick
        assert!(slide_xml.contains(r#"<p:cond evt="onClick" delay="0"/>"#));
        // Second anim: afterPrevious → evt="onBegin" with delay
        assert!(slide_xml.contains(r#"<p:cond evt="onBegin" delay="1000"/>"#));
        assert!(slide_xml.contains(r#"<p:effect ref="2" filter="fadeIn"/>"#));
        assert!(slide_xml.contains(r#"<p:effect ref="2" filter="flyOut"/>"#));
    }

    #[test]
    fn test_serialize_pptx_empty_slide() {
        let pres = PptxPresentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 256,
                name: "Empty".to_string(),
                notes: None,
                layout_id: None,
                master_id: None,
                background: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                shapes: vec![],
            }],
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();

        let slide_xml = read_zip_entry(&bytes, "ppt/slides/slide1.xml");
        assert!(slide_xml.contains("<p:spTree>"));
        assert!(slide_xml.contains("</p:spTree>"));
        assert!(slide_xml.contains("<p:sld"));
        assert!(slide_xml.contains("</p:sld>"));
    }

    #[test]
    fn test_serialize_pptx_with_theme() {
        let theme = Theme {
            name: "Office Theme".to_string(),
            color_scheme: ColorScheme {
                name: "Default".to_string(),
                colors: vec![
                    ThemeColor {
                        name: "dark1".to_string(),
                        color: "000000".to_string(),
                    },
                    ThemeColor {
                        name: "light1".to_string(),
                        color: "FFFFFF".to_string(),
                    },
                    ThemeColor {
                        name: "dark2".to_string(),
                        color: "44546A".to_string(),
                    },
                    ThemeColor {
                        name: "light2".to_string(),
                        color: "E7E6E6".to_string(),
                    },
                    ThemeColor {
                        name: "accent1".to_string(),
                        color: "4472C4".to_string(),
                    },
                    ThemeColor {
                        name: "accent2".to_string(),
                        color: "ED7D31".to_string(),
                    },
                    ThemeColor {
                        name: "accent3".to_string(),
                        color: "A5A5A5".to_string(),
                    },
                    ThemeColor {
                        name: "accent4".to_string(),
                        color: "FFC000".to_string(),
                    },
                    ThemeColor {
                        name: "accent5".to_string(),
                        color: "5B9BD5".to_string(),
                    },
                    ThemeColor {
                        name: "accent6".to_string(),
                        color: "70AD47".to_string(),
                    },
                    ThemeColor {
                        name: "hlink".to_string(),
                        color: "0563C1".to_string(),
                    },
                    ThemeColor {
                        name: "folHlink".to_string(),
                        color: "954F72".to_string(),
                    },
                ],
            },
            font_scheme: FontScheme {
                name: "Default".to_string(),
                major_font: ThemeFont {
                    latin: Some("Calibri Light".to_string()),
                    east_asian: None,
                    complex_script: None,
                },
                minor_font: ThemeFont {
                    latin: Some("Calibri".to_string()),
                    east_asian: None,
                    complex_script: None,
                },
            },
            format_scheme: None,
        };
        let pres = PptxPresentation {
            slide_size: SlideSize::widescreen(),
            slides: vec![Slide {
                id: 256,
                name: "Slide 1".to_string(),
                transition: None,
                animations: vec![],
                timing_raw: None,
                background: None,
                shapes: vec![],
                layout_id: None,
                master_id: None,
                notes: None,
            }],
            slide_masters: Vec::new(),
            theme: Some(theme),
            core_properties: CoreProperties::default(),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize_pptx(&pres).unwrap();

        let entries = zip_entry_names(&bytes);
        assert!(entries.iter().any(|x| x == "ppt/theme/theme1.xml"));
        let theme_xml = read_zip_entry(&bytes, "ppt/theme/theme1.xml");
        assert!(theme_xml.contains("Office Theme"));
        assert!(theme_xml.contains("clrScheme"));
        assert!(theme_xml.contains("fontScheme"));
        assert!(theme_xml.contains("a:accent1"));
        assert!(theme_xml.contains("4472C4"));
        assert!(theme_xml.contains("Calibri Light"));
    }

    #[test]
    fn test_serialize_with_core_properties() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties {
                title: Some("Test Document".to_string()),
                creator: Some("Test Author".to_string()),
                subject: Some("Testing".to_string()),
                description: Some("A test document".to_string()),
                keywords: Some("test docx".to_string()),
                language: Some("en-US".to_string()),
                last_modified_by: Some("Another Author".to_string()),
                created: Some("2026-04-16T00:00:00Z".to_string()),
                modified: Some("2026-04-16T12:00:00Z".to_string()),
                category: Some("test".to_string()),
                revision: Some("1".to_string()),
            },
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                settings: None,
                footnotes_raw: None,
                media: vec![],
                image_rels: vec![],
                hyperlink_rels: vec![],
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
                raw_sect_pr: None,
                header: None,
                footer: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    raw_flds: Vec::new(),
                    fields: Vec::new(),
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    runs: vec![DocxRun {
                        footnote_rid: None,
                        image_rid: None,
                        image_width_emu: None,
                        image_height_emu: None,
                        text: "Content".to_string(),
                        bold: false,
                        italic: false,
                        underline: None,
                        strikethrough: false,
                        double_strikethrough: false,
                        font: None,
                        font_size: None,
                        font_size_cs: None,
                        color: None,
                        highlight: None,
                        vertical_alignment: None,
                        small_caps: false,
                        all_caps: false,
                        raw_rpr: None,
                        drawing: None,
                        hyperlink_rid: None,
                        comment_anchor: None,
                        field: None,
                        revision: None,
                        hyperlink_anchor: None,
                        hyperlink_tooltip: None,
                        bookmark: None,
                        sdt: None,
                        pict: None,
                        alternate_content: None,
                        math: None,
                    }],
                    raw_ppr: None,
                    section_properties: None,
                })],
            }),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        let core = read_zip_entry(&bytes, "docProps/core.xml");
        assert!(core.contains("Test Document"));
        assert!(core.contains("Test Author"));
        assert!(core.contains("Testing"));
        assert!(core.contains("A test document"));
        assert!(core.contains("test docx"));
        assert!(core.contains("en-US"));
        assert!(core.contains("Another Author"));
        assert!(core.contains("2026-04-16"));
        assert!(core.contains("test"));
    }

    #[test]
    fn test_serialize_empty_body() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                settings: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
                blocks: vec![],
                raw_sect_pr: None,
                header: None,
                footer: None,
                footnotes_raw: None,
                media: vec![],
                image_rels: vec![],
                hyperlink_rels: vec![],
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
            }),
        };
        let ser = OoxmlSerializer::new();
        let bytes = ser.serialize(&doc).unwrap();

        let doc_xml = read_zip_entry(&bytes, "word/document.xml");
        assert!(doc_xml.contains("<w:body>"));
        assert!(!doc_xml.contains("<w:p>"));
        assert!(!doc_xml.contains("<w:tbl>"));
    }

    // -----------------------------------------------------------------------
    // DOCXF — same writer, forms-aware content type
    // -----------------------------------------------------------------------

    /// `serialize_docxf` emits the identical package with the forms-aware
    /// main-part content type; the plain DOCX register is untouched.
    #[test]
    fn test_serialize_docxf_emits_forms_aware_content_type() {
        let doc = make_minimal_doc();
        let ser = OoxmlSerializer::new();

        let docx = ser.serialize(&doc).unwrap();
        let docxf = ser.serialize_docxf(&doc).unwrap();

        let docx_ct = read_zip_entry(&docx, "[Content_Types].xml");
        let docxf_ct = read_zip_entry(&docxf, "[Content_Types].xml");
        assert!(docx_ct.contains(crate::parser::DOCX_MAIN_CONTENT_TYPE));
        assert!(docxf_ct.contains(crate::parser::DOCXF_MAIN_CONTENT_TYPE));
        assert!(
            !docxf_ct.contains(crate::parser::DOCX_MAIN_CONTENT_TYPE),
            "docxf package must not carry the plain main content type"
        );
        // Same part inventory — only the content-type register differs.
        assert_eq!(zip_entry_names(&docx), zip_entry_names(&docxf));
    }

    /// Reader accepts writer output: the `.docxf` bytes parse back through
    /// the same DOCX reader, and normalize byte-cleanly to plain DOCX.
    #[test]
    fn test_docxf_writer_output_roundtrips_through_reader() {
        let doc = make_minimal_doc();
        let ser = OoxmlSerializer::new();
        let docxf = ser.serialize_docxf(&doc).unwrap();

        assert!(
            crate::parser::is_docxf_package(&docxf),
            "writer output is a docxf form package"
        );
        let parsed = crate::parser::OoxmlParser::new().parse(&docxf).unwrap();
        assert_eq!(parsed.format, OoxmlFormat::Docx);

        let docx = crate::parser::docxf_to_docx(&docxf).unwrap();
        assert!(!crate::parser::is_docxf_package(&docx));
        let reparsed = crate::parser::OoxmlParser::new().parse(&docx).unwrap();
        assert_eq!(reparsed.format, OoxmlFormat::Docx);
    }

    fn read_zip_entry_bytes(data: &[u8], name: &str) -> Vec<u8> {
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut file = archive.by_name(name).unwrap();
        let mut contents = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut contents).unwrap();
        contents
    }

    fn text_paragraph(text: &str) -> DocxBlock {
        DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: text.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        })
    }

    const PNG_SIGNATURE: [u8; 11] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];

    /// An image block (`InsertImage`'s) is written the way Word writes a picture: a paragraph
    /// whose one run carries the `w:drawing`, the bytes as a `word/media` part, a relationship
    /// the `a:blip` embeds, and the content type — numbered after the parts the document
    /// already has, so nothing collides. Parsing the file back gives the picture as a paragraph
    /// whose run embeds the part at the same size.
    #[test]
    fn test_serialize_image_block_as_a_picture_round_trips() {
        let mut doc = make_minimal_doc();
        {
            let body = doc.docx_body.as_mut().unwrap();
            body.media.push(MediaPart {
                name: "word/media/image1.png".to_string(),
                bytes: vec![9, 9, 9],
            });
            body.image_rels.push(Relationship {
                id: "rIdImg1".to_string(),
                rel_type:
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
                        .to_string(),
                target: "media/image1.png".to_string(),
                target_mode: None,
            });
            body.blocks.insert(1, text_paragraph("Before"));
            body.blocks.insert(
                2,
                DocxBlock::Image(DocxImage {
                    bytes: PNG_SIGNATURE.to_vec(),
                    width_emu: 120 * 9525,
                    height_emu: 80 * 9525,
                    wrap_mode: "inline".to_string(),
                    float: None,
                }),
            );
            body.blocks.push(text_paragraph("After"));
        }
        let bytes = OoxmlSerializer::new().serialize(&doc).unwrap();

        let names = zip_entry_names(&bytes);
        assert!(
            names.iter().any(|n| n == "word/media/image1.png"),
            "{names:?}"
        );
        assert!(
            names.iter().any(|n| n == "word/media/image2.png"),
            "{names:?}"
        );
        assert_eq!(
            read_zip_entry_bytes(&bytes, "word/media/image2.png"),
            PNG_SIGNATURE
        );

        let doc_xml = read_zip_entry(&bytes, "word/document.xml");
        assert!(
            doc_xml.contains(
                "<w:p><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"1143000\" cy=\"762000\"/>"
            ),
            "{doc_xml}"
        );
        assert!(
            doc_xml.contains("<a:blip r:embed=\"rIdImg2\"/>"),
            "{doc_xml}"
        );
        assert!(
            doc_xml.contains("<a:ext cx=\"1143000\" cy=\"762000\"/>"),
            "{doc_xml}"
        );
        // The picture sits between its neighbours, as a paragraph of its own.
        let before = doc_xml.find("Before").unwrap();
        let blip = doc_xml.find("<a:blip").unwrap();
        let after = doc_xml.find("After").unwrap();
        assert!(before < blip && blip < after, "{doc_xml}");
        assert_eq!(
            doc_xml.matches("<a:blip").count(),
            1,
            "the parsed part's drawing is not re-written"
        );

        let rels = read_zip_entry(&bytes, "word/_rels/document.xml.rels");
        assert!(
            rels.contains(
                "<Relationship Id=\"rIdImg2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/image2.png\"/>"
            ),
            "{rels}"
        );
        assert!(rels.contains("<Relationship Id=\"rIdImg1\""), "{rels}");
        let types = read_zip_entry(&bytes, "[Content_Types].xml");
        assert!(
            types.contains("<Default Extension=\"png\" ContentType=\"image/png\"/>"),
            "{types}"
        );

        // The file reads back: the picture is a paragraph whose run embeds the part, at its size.
        let parsed = crate::OoxmlParser::new().parse(&bytes).unwrap();
        let body = parsed.docx_body.unwrap();
        assert_eq!(body.blocks.len(), 4, "{:?}", body.blocks.len());
        match &body.blocks[2] {
            DocxBlock::Paragraph(p) => {
                let run = p
                    .runs
                    .iter()
                    .find(|r| r.image_rid.is_some())
                    .expect("an image run");
                assert_eq!(run.image_rid.as_deref(), Some("rIdImg2"));
                assert_eq!(run.image_width_emu, Some(120 * 9525));
                assert_eq!(run.image_height_emu, Some(80 * 9525));
                assert!(run
                    .drawing
                    .as_deref()
                    .unwrap()
                    .contains("<a:blip r:embed=\"rIdImg2\"/>"));
            }
            other => panic!("expected the picture paragraph, got {other:?}"),
        }
        let part = body
            .media
            .iter()
            .find(|m| m.name == "word/media/image2.png")
            .unwrap();
        assert_eq!(part.bytes, PNG_SIGNATURE);
        assert!(body
            .image_rels
            .iter()
            .any(|r| r.id == "rIdImg2" && r.target == "media/image2.png"));
    }

    /// A floating image block anchors: its position, its wrap mode, and `behindDoc` for a
    /// picture behind the text.
    #[test]
    fn test_serialize_floating_image_block_anchors_with_its_wrap() {
        let mut doc = make_minimal_doc();
        {
            let body = doc.docx_body.as_mut().unwrap();
            body.blocks.insert(
                0,
                DocxBlock::Image(DocxImage {
                    bytes: PNG_SIGNATURE.to_vec(),
                    width_emu: 9525,
                    height_emu: 2 * 9525,
                    wrap_mode: "behind".to_string(),
                    float: Some(DocxImageFloat {
                        align: "right".to_string(),
                        offset_x: 0,
                        offset_y: 1440,
                    }),
                }),
            );
        }
        let bytes = OoxmlSerializer::new().serialize(&doc).unwrap();
        let doc_xml = read_zip_entry(&bytes, "word/document.xml");
        assert!(doc_xml.contains("<wp:anchor "), "{doc_xml}");
        assert!(doc_xml.contains("behindDoc=\"1\""), "{doc_xml}");
        assert!(
            doc_xml.contains(
                "<wp:positionH relativeFrom=\"page\"><wp:align>right</wp:align></wp:positionH>"
            ),
            "{doc_xml}"
        );
        assert!(doc_xml.contains("<wp:positionV relativeFrom=\"page\"><wp:posOffset>1440</wp:posOffset></wp:positionV>"), "{doc_xml}");
        assert!(doc_xml.contains("<wp:wrapNone/>"), "{doc_xml}");
        assert!(
            doc_xml.contains("<wp:extent cx=\"9525\" cy=\"19050\"/>"),
            "{doc_xml}"
        );
        assert!(
            doc_xml.contains("<a:blip r:embed=\"rIdImg1\"/>"),
            "{doc_xml}"
        );
        assert!(zip_entry_names(&bytes)
            .iter()
            .any(|n| n == "word/media/image1.png"));
    }
}

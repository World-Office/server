//! OdfDocument -> DocxBody bridge for the engine's ODT open path (O2).
//!
//! ODT is the standard document format (2026-12-06 directive); the engine's
//! internal model stays [`DocxBody`] (the renderer rasterizes it). This module
//! is the direct, order-preserving I/O boundary for the OPEN path:
//! `ODT bytes -> OdfDocument (wo-odf) -> DocxBody`, without any lossy
//! via-txt/html hop. Every `OdfTextContent` variant maps onto a `DocxBlock`:
//!
//! - `OdfTextContent::Paragraph` -> `DocxBlock::Paragraph` (spans -> runs,
//!   preserving bold/italic/underline/strike/font/color)
//! - `OdfTextContent::Heading`   -> `DocxBlock::Paragraph` (HeadingN style)
//! - `OdfTextContent::List`      -> numbered paragraphs (numId 1=unordered,
//!   2=ordered, ilvl from the nesting level)
//! - `OdfTextContent::Table`     -> `DocxBlock::Table`
//! - `OdfTextContent::Image`     -> `DocxBlock::Image` (inline, EMU sizes)
//!
//! The canonical bidirectional bridge (also `docx_body_to_odf`, for the
//! export/conversion direction) lives in wo-x2t's `odf_bridge`; the renderer
//! cannot depend on wo-x2t (its crate tree does not resolve in the editors'
//! standalone trunk workspaces), so the open-path half is mirrored here and
//! kept mapping-for-mapping identical to it.

use wo_odf::model::{
    OdfContent, OdfDocument, OdfListItem, OdfListType, OdfTextContent, TextSpan,
};
use wo_ooxml::model::{
    DocxBlock, DocxBody, DocxImage, DocxParagraph, DocxParagraphProperties, DocxRun, DocxTable,
    UnderlineType,
};

/// One EMU per cm (1 in = 914400 EMU = 2.54 cm).
const EMU_PER_CM: f64 = 360_000.0;

/// Convert an [`OdfDocument`] (text) into the editor-model [`DocxBody`],
/// preserving block order and run formatting.
pub fn odf_to_docx_body(doc: &OdfDocument) -> DocxBody {
    let OdfContent::Text { content, .. } = &doc.content else {
        return DocxBody::default();
    };

    let mut blocks: Vec<DocxBlock> = Vec::new();
    for item in content {
        match item {
            OdfTextContent::Heading(h) => {
                // Headings keep their level via the HeadingN style; the run
                // is bold so the level stays visible in viewers (same
                // convention as the ODT -> DOCX converter).
                blocks.push(DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some(format!("Heading{}", h.level)),
                    runs: vec![DocxRun {
                        text: h.text.clone(),
                        bold: true,
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }));
            }
            OdfTextContent::Paragraph(p) => {
                let runs = spans_to_runs(&p.spans, p.text.as_str());
                if runs.is_empty() {
                    continue;
                }
                blocks.push(DocxBlock::Paragraph(DocxParagraph {
                    style_id: p.style_name.clone(),
                    runs,
                    ..DocxParagraph::default()
                }));
            }
            OdfTextContent::List(list) => {
                let num_id = match list.list_type {
                    OdfListType::Ordered => 2u32,
                    OdfListType::Unordered => 1u32,
                };
                push_list_items(&list.items, &mut blocks, num_id);
            }
            OdfTextContent::Table(table) => {
                let rows: Vec<wo_ooxml::model::DocxTableRow> = table
                    .rows
                    .iter()
                    .map(|row| wo_ooxml::model::DocxTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|cell| wo_ooxml::model::DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    runs: vec![DocxRun {
                                        text: cell.text.clone(),
                                        ..DocxRun::default()
                                    }],
                                    ..DocxParagraph::default()
                                }],
                                column_span: cell.col_span,
                                row_span: cell.row_span,
                                ..wo_ooxml::model::DocxTableCell::default()
                            })
                            .collect(),
                        height: None,
                        is_header: false,
                    })
                    .collect();
                blocks.push(DocxBlock::Table(DocxTable {
                    rows,
                    ..DocxTable::default()
                }));
            }
            OdfTextContent::Image(img) => {
                blocks.push(DocxBlock::Image(DocxImage {
                    bytes: img.data.clone().unwrap_or_default(),
                    width_emu: parse_length_emu(img.width.as_deref()),
                    height_emu: parse_length_emu(img.height.as_deref()),
                    wrap_mode: "inline".to_string(),
                    float: None,
                }));
            }
        }
    }

    DocxBody {
        blocks,
        ..DocxBody::default()
    }
}

/// ODF spans -> DOCX runs. A span-less paragraph falls back to its plain
/// `text` (LibreOffice writes text directly in text:p). `#RRGGBB` comes back
/// as the bare DOCX `RRGGBB`.
fn spans_to_runs(spans: &[TextSpan], fallback_text: &str) -> Vec<DocxRun> {
    if spans.is_empty() {
        if fallback_text.is_empty() {
            return Vec::new();
        }
        return vec![DocxRun {
            text: fallback_text.to_string(),
            ..DocxRun::default()
        }];
    }
    spans
        .iter()
        .map(|span| DocxRun {
            text: span.text.clone(),
            bold: span.bold,
            italic: span.italic,
            underline: if span.underline {
                Some(UnderlineType::Single)
            } else {
                None
            },
            strikethrough: span.strike,
            font: span.font.clone(),
            color: span
                .color
                .as_deref()
                .map(|c| c.trim_start_matches('#').to_string()),
            ..DocxRun::default()
        })
        .collect()
}

/// Runs of a list item: the item's first paragraph's spans (or plain text).
fn list_item_runs(li: &OdfListItem) -> Vec<DocxRun> {
    for item in &li.content {
        if let OdfTextContent::Paragraph(p) = item {
            let runs = spans_to_runs(&p.spans, &p.text);
            if !runs.is_empty() {
                return runs;
            }
        }
    }
    Vec::new()
}

/// Flatten an ODF list tree into numbered paragraphs. Nested lists arrive
/// both as a list-item's content list and (with their items' own
/// nesting_level) at deeper depths; items carry the level to restore w:ilvl.
fn push_list_items(items: &[OdfListItem], blocks: &mut Vec<DocxBlock>, num_id: u32) {
    for li in items {
        for item in &li.content {
            match item {
                OdfTextContent::Paragraph(p) => {
                    let runs = spans_to_runs(&p.spans, &p.text);
                    if runs.is_empty() {
                        continue;
                    }
                    blocks.push(DocxBlock::Paragraph(DocxParagraph {
                        properties: DocxParagraphProperties {
                            num_id: Some(num_id),
                            ilvl: Some(li.nesting_level.min(u8::MAX as u32) as u8),
                            ..DocxParagraphProperties::default()
                        },
                        runs,
                        ..DocxParagraph::default()
                    }));
                }
                OdfTextContent::List(nested) => {
                    push_list_items(&nested.items, blocks, num_id);
                }
                _ => {}
            }
        }
    }
}

/// Parse an ODF length ("2.54cm", "1in", "10pt", "96px", "25.4mm") into EMU.
fn parse_length_emu(value: Option<&str>) -> u32 {
    let Some(s) = value else { return 0 };
    let trimmed = s.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    let Ok(number) = trimmed[..split].trim().parse::<f64>() else {
        return 0;
    };
    let emu = match trimmed[split..].trim().to_ascii_lowercase().as_str() {
        "cm" => number * EMU_PER_CM,
        "mm" => number * EMU_PER_CM / 10.0,
        "in" | "\"" => number * 914_400.0,
        "pt" => number * 12_700.0,
        "pc" => number * 152_400.0,
        "px" => number * 9_525.0,
        "emu" => number,
        _ => number * EMU_PER_CM,
    };
    emu.max(0.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_odf::model::{
        CellType, OdfList, OdfImage, OdfListType, OdfTable, TableCell, TableRow, TextHeading,
        TextParagraph,
    };

    fn span(text: &str) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            style_name: None,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: None,
            color: None,
        }
    }

    fn para(text: &str, spans: Vec<TextSpan>) -> OdfTextContent {
        OdfTextContent::Paragraph(TextParagraph {
            text: text.to_string(),
            style_name: None,
            spans,
        })
    }

    fn list_item(text: &str, level: u32) -> OdfListItem {
        OdfListItem {
            content: vec![para(text, Vec::new())],
            nesting_level: level,
        }
    }

    #[test]
    fn paragraphs_spans_and_fallback_text_map_in_order() {
        let doc = OdfDocument {
            doc_type: wo_odf::model::OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: vec![
                    para("plain", Vec::new()),
                    para(
                        "",
                        vec![
                            TextSpan {
                                bold: true,
                                italic: true,
                                underline: true,
                                strike: true,
                                font: Some("Arial".to_string()),
                                color: Some("#FF0000".to_string()),
                                ..span("rich")
                            },
                            span("tail"),
                        ],
                    ),
                ],
                page_layouts: Vec::new(),
                sections: Vec::new(),
            },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: Vec::new(),
        };

        let body = odf_to_docx_body(&doc);
        assert_eq!(body.blocks.len(), 2);
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(p.runs[0].text, "plain");
        let DocxBlock::Paragraph(p) = &body.blocks[1] else {
            panic!("expected paragraph");
        };
        assert_eq!(p.runs.len(), 2);
        let r = &p.runs[0];
        assert!(r.bold && r.italic && r.strikethrough);
        assert_eq!(r.underline, Some(UnderlineType::Single));
        assert_eq!(r.font.as_deref(), Some("Arial"));
        assert_eq!(r.color.as_deref(), Some("FF0000"));
    }

    #[test]
    fn headings_lists_and_tables_map_onto_the_matching_blocks() {
        let doc = OdfDocument {
            doc_type: wo_odf::model::OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: vec![
                    OdfTextContent::Heading(TextHeading {
                        text: "Title".to_string(),
                        level: 2,
                        style_name: None,
                    }),
                    OdfTextContent::List(OdfList {
                        list_style_name: None,
                        list_type: OdfListType::Ordered,
                        continue_numbering: false,
                        start_value: None,
                        items: vec![
                            list_item("outer", 0),
                            list_item("inner", 1),
                        ],
                    }),
                    OdfTextContent::Table(OdfTable {
                        name: Some("T".to_string()),
                        num_columns: 2,
                        rows: vec![TableRow {
                            cells: vec![
                                TableCell {
                                    text: "a".to_string(),
                                    row_span: 1,
                                    col_span: 2,
                                    cell_type: CellType::String,
                                    value: None,
                                },
                                TableCell {
                                    text: "b".to_string(),
                                    row_span: 1,
                                    col_span: 1,
                                    cell_type: CellType::String,
                                    value: None,
                                },
                            ],
                        }],
                    }),
                ],
                page_layouts: Vec::new(),
                sections: Vec::new(),
            },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: Vec::new(),
        };

        let body = odf_to_docx_body(&doc);
        assert_eq!(body.blocks.len(), 4); // heading + 2 list items + table
        let DocxBlock::Paragraph(h) = &body.blocks[0] else {
            panic!("expected heading paragraph");
        };
        assert_eq!(h.style_id.as_deref(), Some("Heading2"));
        assert!(h.runs[0].bold);
        let DocxBlock::Paragraph(i0) = &body.blocks[1] else {
            panic!("expected list paragraph");
        };
        assert_eq!(i0.properties.num_id, Some(2)); // ordered
        assert_eq!(i0.properties.ilvl, Some(0));
        let DocxBlock::Paragraph(i1) = &body.blocks[2] else {
            panic!("expected nested list paragraph");
        };
        assert_eq!(i1.properties.ilvl, Some(1));
        let DocxBlock::Table(t) = &body.blocks[3] else {
            panic!("expected table");
        };
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0].cells[0].paragraphs[0].runs[0].text, "a");
        assert_eq!(t.rows[0].cells[0].column_span, 2);
    }

    #[test]
    fn image_lengths_parse_to_emu_and_non_text_content_yields_an_empty_body() {
        assert_eq!(parse_length_emu(Some("2cm")), 720_000);
        assert_eq!(parse_length_emu(Some("96px")), 914_400);
        assert_eq!(parse_length_emu(Some("1in")), 914_400);
        assert_eq!(parse_length_emu(Some("10pt")), 127_000);
        assert_eq!(parse_length_emu(Some("25.4mm")), 914_400);
        assert_eq!(parse_length_emu(None), 0);
        assert_eq!(parse_length_emu(Some("bogus")), 0);

        let img = OdfTextContent::Image(OdfImage {
            href: "Pictures/x.png".to_string(),
            name: None,
            alt_text: None,
            width: Some("2cm".to_string()),
            height: Some("1in".to_string()),
            data: Some(vec![1, 2, 3]),
            content_type: Some("image/png".to_string()),
        });
        let doc = OdfDocument {
            doc_type: wo_odf::model::OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: vec![img],
                page_layouts: Vec::new(),
                sections: Vec::new(),
            },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: Vec::new(),
        };
        let body = odf_to_docx_body(&doc);
        let DocxBlock::Image(image) = &body.blocks[0] else {
            panic!("expected image");
        };
        assert_eq!(image.bytes, vec![1, 2, 3]);
        assert_eq!(image.width_emu, 720_000);
        assert_eq!(image.height_emu, 914_400);
        assert_eq!(image.wrap_mode, "inline");

        // A spreadsheet/ODS (or generic) document is not ODT content.
        let mut ods = doc.clone();
        ods.content = OdfContent::Generic;
        assert!(odf_to_docx_body(&ods).blocks.is_empty());
    }
}

//! DjVu converters (DjVu -> TXT/DOCX).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.



use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;


use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::TxtSerializer;

use wo_djvu::DjvuParser;

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph,
    DocxParagraphProperties, DocxRun, OoxmlDocument, OoxmlFormat,
};
use wo_ooxml::OoxmlSerializer;




/// Converts DjVu → plain text (metadata only — DjVu is scanned images with no text layer).
pub struct DjvuToTxtConverter;

impl FormatConverter for DjvuToTxtConverter {
    fn source_format(&self) -> &str {
        "djvu"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = DjvuParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut lines = Vec::new();
        lines.push("DjVu Document".to_string());
        lines.push(format!(
            "Title: {}",
            doc.title.as_deref().unwrap_or("(none)")
        ));
        lines.push(format!("Pages: {}", doc.page_count));
        lines.push(format!("Version: {}", doc.version));
        lines.push(format!("Subtype: {}", doc.subtype));

        let txt_doc = TxtDocument {
            lines,
            encoding: Encoding::Utf8,
            had_bom: false,
        };

        TxtSerializer::with_options(SerializeOptions::unix())
            .serialize(&txt_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts DjVu → DOCX (minimal — DjVu is scanned images with no text layer).
pub struct DjvuToDocxConverter;

impl FormatConverter for DjvuToDocxConverter {
    fn source_format(&self) -> &str {
        "djvu"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = DjvuParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = djvu_to_ooxml(&doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert a DjVu document to an OOXML DOCX document (metadata-only).
fn djvu_to_ooxml(djvu_doc: &wo_djvu::model::DjvuDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    // Title line
    if let Some(title) = &djvu_doc.title {
        if !title.is_empty() {
            paragraphs.push(DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: title.clone(),
                    bold: true,
                    italic: false,
                    underline: None,
                    strikethrough: false,
                    double_strikethrough: false,
                    font: None,
                    font_size: Some(36),
                    font_size_cs: None,
                    color: None,
                    highlight: None,
                    vertical_alignment: None,
                    small_caps: false,
                    all_caps: false,
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
    }

    // Metadata line
    paragraphs.push(DocxParagraph {
        style_id: None,
        properties: DocxParagraphProperties::default(),
        section_properties: None,
        runs: vec![DocxRun {
            text: format!(
                "DjVu Document — {} pages, version {}, subtype {}",
                djvu_doc.page_count, djvu_doc.version, djvu_doc.subtype
            ),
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
            ..Default::default()
        }],
        ..Default::default()
    });

    OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: vec![],
        main_part: Some("word/document.xml".to_string()),
        shared_strings: vec![],
        part_count: 1,
        core_properties: CoreProperties {
            title: djvu_doc.title.clone(),
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

// ── DOCX → XPS ──────────────────────────────────────────────────────

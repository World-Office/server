//! HWP converters (HWP -> TXT/DOCX).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.



use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;


use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::TxtSerializer;

use wo_hwp::HwpParser;

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph,
    DocxParagraphProperties, DocxRun, OoxmlDocument, OoxmlFormat, UnderlineType,
};
use wo_ooxml::OoxmlSerializer;




/// Converts HWP → plain text.
pub struct HwpToTxtConverter;

impl FormatConverter for HwpToTxtConverter {
    fn source_format(&self) -> &str {
        "hwp"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = HwpParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut lines = Vec::new();

        // Title from doc_info
        if let Some(doc_info) = &doc.doc_info {
            if let Some(title) = &doc_info.title {
                if !title.is_empty() {
                    lines.push(format!("# {}", title));
                    lines.push(String::new());
                }
            }
        }

        for para in &doc.paragraphs {
            lines.push(para.text.clone());
        }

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

/// Converts HWP → DOCX.
pub struct HwpToDocxConverter;

impl FormatConverter for HwpToDocxConverter {
    fn source_format(&self) -> &str {
        "hwp"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = HwpParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = hwp_to_ooxml(&doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert an HWP document to an OOXML DOCX document.
fn hwp_to_ooxml(hwp_doc: &wo_hwp::model::HwpDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    // Title from doc_info
    if let Some(doc_info) = &hwp_doc.doc_info {
        if let Some(title) = &doc_info.title {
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
    }

    for para in &hwp_doc.paragraphs {
        paragraphs.push(DocxParagraph {
            style_id: None,
            properties: DocxParagraphProperties::default(),
            section_properties: None,
            runs: vec![DocxRun {
                text: para.text.clone(),
                bold: para.bold,
                italic: para.italic,
                underline: if para.underline {
                    Some(UnderlineType::Single)
                } else {
                    None
                },
                strikethrough: false,
                double_strikethrough: false,
                font: para.font_name.clone(),
                font_size: para.font_size.map(|f| f as u32),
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

    OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: vec![],
        main_part: Some("word/document.xml".to_string()),
        shared_strings: vec![],
        part_count: 1,
        core_properties: CoreProperties {
            title: hwp_doc
                .doc_info
                .as_ref()
                .and_then(|di| di.title.clone())
                .or(hwp_doc.metadata.title.clone()),
            creator: hwp_doc
                .doc_info
                .as_ref()
                .and_then(|di| di.author.clone())
                .or(hwp_doc.metadata.author.clone()),
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

// ── DjVu → DOCX ─────────────────────────────────────────────────────

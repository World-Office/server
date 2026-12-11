//! ODT family converters (ODT <-> TXT/HTML/DOCX).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;

use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{HtmlBody, HtmlDocument, HtmlHead};
use wo_html::{HtmlParser, HtmlSerializer};
use wo_odf::OdfParser;

use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::{TxtParser, TxtSerializer};

use wo_odf::model::OdfMetadata;
use wo_odf::OdfSerializer;
use wo_ooxml::model::{CoreProperties, OoxmlDocument, OoxmlFormat};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

/// Converts ODT → plain text.
pub struct OdtToTxtConverter;

impl FormatConverter for OdtToTxtConverter {
    fn source_format(&self) -> &str {
        "odt"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OdfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let lines = odf_content_to_text_lines(&doc.content);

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

/// Converts ODT → HTML.
pub struct OdtToHtmlConverter;

impl FormatConverter for OdtToHtmlConverter {
    fn source_format(&self) -> &str {
        "odt"
    }

    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OdfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let html_doc = HtmlDocument {
            doc_type: Some("html".into()),
            html_attributes: Vec::new(),
            head: HtmlHead {
                title: doc.metadata.title.clone(),
                meta: Vec::new(),
                styles: Vec::new(),
                links: Vec::new(),
            },
            body: HtmlBody {
                elements: odf_content_to_html_blocks(&doc.content),
            },
        };

        let html_string = HtmlSerializer::new().serialize(&html_doc);
        Ok(html_string.into_bytes())
    }
}

/// Converts plain text → ODT.
pub struct TxtToOdtConverter;

impl FormatConverter for TxtToOdtConverter {
    fn source_format(&self) -> &str {
        "txt"
    }

    fn target_format(&self) -> &str {
        "odt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let txt_doc = TxtParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let odf_doc = txt_to_odf(&txt_doc);

        OdfSerializer::new()
            .serialize(&odf_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts HTML → ODT.
pub struct HtmlToOdtConverter;

impl FormatConverter for HtmlToOdtConverter {
    fn source_format(&self) -> &str {
        "html"
    }

    fn target_format(&self) -> &str {
        "odt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let html_doc = HtmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let odf_doc = html_to_odf(&html_doc);

        OdfSerializer::new()
            .serialize(&odf_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts DOCX → ODT (cross-format).
pub struct DocxToOdtConverter;

impl FormatConverter for DocxToOdtConverter {
    fn source_format(&self) -> &str {
        "docx"
    }

    fn target_format(&self) -> &str {
        "odt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        // STANDARD export path: docx bytes -> DocxBody -> OdfDocument -> ODT
        // bytes via the direct bridge (no lossy via-txt/html hop).
        let doc = OoxmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;
        let body = doc
            .docx_body
            .as_ref()
            .ok_or_else(|| ConversionError::Parse("docx document has no body".to_string()))?;

        let meta = OdfMetadata {
            title: doc.core_properties.title.clone(),
            creator: doc.core_properties.creator.clone(),
            subject: doc.core_properties.subject.clone(),
            description: doc.core_properties.description.clone(),
            keywords: doc.core_properties.keywords.clone(),
            language: doc.core_properties.language.clone(),
            ..Default::default()
        };
        let odf_doc = crate::odf_bridge::docx_body_to_odf(body, meta);

        OdfSerializer::new()
            .serialize(&odf_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── ODT → DOCX ──────────────────────────────────────────────────────

/// Converts ODT → DOCX (cross-format).
pub struct OdtToDocxConverter;

impl FormatConverter for OdtToDocxConverter {
    fn source_format(&self) -> &str {
        "odt"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        // ALTERNATIVE export path: odt bytes -> OdfDocument -> DocxBody via
        // the direct bridge, so both directions share one model mapping.
        let doc = OdfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let body = crate::odf_bridge::odf_to_docx_body(&doc);
        let ooxml_doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties {
                title: doc.metadata.title.clone(),
                creator: doc.metadata.creator.clone(),
                subject: doc.metadata.subject.clone(),
                description: doc.metadata.description.clone(),
                keywords: doc.metadata.keywords.clone(),
                language: doc.metadata.language.clone(),
                ..Default::default()
            },
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(body),
        };

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── RTF → DOCX ──────────────────────────────────────────────────────

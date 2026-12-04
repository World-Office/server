//! RTF family converters (RTF <-> TXT/HTML/DOCX).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;


use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{
    HtmlBody, HtmlDocument, HtmlHead,
};
use wo_html::{HtmlParser, HtmlSerializer};

use wo_rtf::model::{RtfBlock, RtfDocument, RtfFont, RtfInline};
use wo_rtf::{RtfParser, RtfSerializer};
use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::{TxtParser, TxtSerializer};


use wo_ooxml::OoxmlSerializer;




/// Converts RTF → plain text.
pub struct RtfToTxtConverter;

impl FormatConverter for RtfToTxtConverter {
    fn source_format(&self) -> &str {
        "rtf"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let rtf_doc = RtfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let lines = rtf_blocks_to_text_lines(&rtf_doc.body);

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

/// Converts RTF → HTML.
pub struct RtfToHtmlConverter;

impl FormatConverter for RtfToHtmlConverter {
    fn source_format(&self) -> &str {
        "rtf"
    }

    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let rtf_doc = RtfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let html_doc = HtmlDocument {
            doc_type: Some("html".into()),
            html_attributes: Vec::new(),
            head: HtmlHead {
                title: rtf_doc.info.as_ref().and_then(|info| info.title.clone()),
                meta: Vec::new(),
                styles: Vec::new(),
                links: Vec::new(),
            },
            body: HtmlBody {
                elements: rtf_blocks_to_html_blocks(&rtf_doc.body),
            },
        };

        let html_string = HtmlSerializer::new().serialize(&html_doc);
        Ok(html_string.into_bytes())
    }
}

/// Converts plain text → RTF.
pub struct TxtToRtfConverter;

impl FormatConverter for TxtToRtfConverter {
    fn source_format(&self) -> &str {
        "txt"
    }

    fn target_format(&self) -> &str {
        "rtf"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let txt_doc = TxtParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let body: Vec<RtfBlock> = txt_doc
            .lines
            .iter()
            .map(|line| RtfBlock::Paragraph {
                content: vec![RtfInline::Text { text: line.clone() }],
                alignment: None,
                indent_left: None,
                indent_first: None,
            })
            .collect();

        let rtf_doc = RtfDocument {
            version: 1,
            ansi_codepage: Some(1252),
            fonts: vec![RtfFont {
                index: 0,
                name: "Calibri".into(),
                alt_name: None,
                charset: None,
            }],
            colors: vec![],
            body,
            info: None,
        };

        let rtf_string = RtfSerializer::new().serialize(&rtf_doc);
        Ok(rtf_string.into_bytes())
    }
}

/// Converts HTML → RTF.
pub struct HtmlToRtfConverter;

impl FormatConverter for HtmlToRtfConverter {
    fn source_format(&self) -> &str {
        "html"
    }

    fn target_format(&self) -> &str {
        "rtf"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let html_doc = HtmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let body = html_blocks_to_rtf_blocks(&html_doc.body.elements);

        let rtf_doc = RtfDocument {
            version: 1,
            ansi_codepage: Some(1252),
            fonts: vec![RtfFont {
                index: 0,
                name: "Calibri".into(),
                alt_name: None,
                charset: None,
            }],
            colors: vec![],
            body,
            info: html_doc.head.title.map(|title| wo_rtf::model::RtfInfo {
                title: Some(title),
                ..Default::default()
            }),
        };

        let rtf_string = RtfSerializer::new().serialize(&rtf_doc);
        Ok(rtf_string.into_bytes())
    }
}

/// Converts RTF → DOCX (cross-format).
pub struct RtfToDocxConverter;

impl FormatConverter for RtfToDocxConverter {
    fn source_format(&self) -> &str {
        "rtf"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let rtf_doc = RtfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = rtf_to_ooxml(&rtf_doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── HTML → FB2 helpers ──────────────────────────────────────────────

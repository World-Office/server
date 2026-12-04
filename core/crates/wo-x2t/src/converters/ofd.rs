//! OFD converters (OFD -> TXT/HTML/DOCX).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.



use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{
    BlockElement, HtmlBody, HtmlDocument, HtmlHead, InlineElement,
};
use wo_html::HtmlSerializer;

use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::TxtSerializer;

use wo_ofd::OfdParser;

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph,
    DocxParagraphProperties, DocxRun, OoxmlDocument, OoxmlFormat,
};
use wo_ooxml::OoxmlSerializer;




/// Converts OFD → plain text.
pub struct OfdToTxtConverter;

impl FormatConverter for OfdToTxtConverter {
    fn source_format(&self) -> &str {
        "ofd"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OfdParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut lines = Vec::new();

        for page in &doc.pages {
            lines.push(format!("Page {}:", page.index + 1));
            for text_obj in &page.text_content {
                if !text_obj.text.is_empty() {
                    lines.push(text_obj.text.clone());
                }
            }
            lines.push(String::new());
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

/// Converts OFD → HTML.
pub struct OfdToHtmlConverter;

impl FormatConverter for OfdToHtmlConverter {
    fn source_format(&self) -> &str {
        "ofd"
    }

    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OfdParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut elements: Vec<BlockElement> = Vec::new();

        for page in &doc.pages {
            let mut page_inlines: Vec<InlineElement> = Vec::new();
            for text_obj in &page.text_content {
                if text_obj.text.is_empty() {
                    continue;
                }
                let inline: InlineElement = if text_obj.bold && text_obj.italic {
                    InlineElement::Bold {
                        content: vec![InlineElement::Italic {
                            content: vec![InlineElement::Text {
                                text: text_obj.text.clone(),
                                style: None,
                            }],
                        }],
                    }
                } else if text_obj.bold {
                    InlineElement::Bold {
                        content: vec![InlineElement::Text {
                            text: text_obj.text.clone(),
                            style: None,
                        }],
                    }
                } else if text_obj.italic {
                    InlineElement::Italic {
                        content: vec![InlineElement::Text {
                            text: text_obj.text.clone(),
                            style: None,
                        }],
                    }
                } else {
                    InlineElement::Text {
                        text: text_obj.text.clone(),
                        style: None,
                    }
                };
                page_inlines.push(inline);
            }
            if !page_inlines.is_empty() {
                elements.push(BlockElement::Div {
                    elements: vec![BlockElement::Paragraph {
                        content: page_inlines,
                        id: None,
                        dir: None,
                        align: None,
                        background: None,
                        borders: None,

                        writing_mode: None,
                    }],
                    id: None,
                    class: None,
                });
            }
        }

        let html_doc = HtmlDocument {
            doc_type: Some("html".into()),
            html_attributes: Vec::new(),
            head: HtmlHead {
                title: doc.doc_body.as_ref().and_then(|b| b.title.clone()),
                meta: Vec::new(),
                styles: Vec::new(),
                links: Vec::new(),
            },
            body: HtmlBody { elements },
        };

        let html_string = HtmlSerializer::new().serialize(&html_doc);
        Ok(html_string.into_bytes())
    }
}

/// Converts OFD → DOCX.
pub struct OfdToDocxConverter;

impl FormatConverter for OfdToDocxConverter {
    fn source_format(&self) -> &str {
        "ofd"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OfdParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = ofd_to_ooxml(&doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert an OFD document to an OOXML DOCX document.
fn ofd_to_ooxml(ofd_doc: &wo_ofd::model::OfdDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    for page in &ofd_doc.pages {
        for text_obj in &page.text_content {
            if text_obj.text.is_empty() {
                continue;
            }
            paragraphs.push(DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: text_obj.text.clone(),
                    bold: text_obj.bold,
                    italic: text_obj.italic,
                    underline: None,
                    strikethrough: false,
                    double_strikethrough: false,
                    font: None,
                    font_size: text_obj.font_size.map(|f| f as u32),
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

    OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: vec![],
        main_part: Some("word/document.xml".to_string()),
        shared_strings: vec![],
        part_count: 1,
        core_properties: CoreProperties {
            title: ofd_doc.doc_body.as_ref().and_then(|b| b.title.clone()),
            creator: ofd_doc.doc_body.as_ref().and_then(|b| b.author.clone()),
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

// ── HWP → DOCX ──────────────────────────────────────────────────────

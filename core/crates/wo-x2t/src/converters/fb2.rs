//! FB2 family converters (FB2 -> TXT/DOCX, TXT/HTML -> FB2).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;

use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::HtmlParser;

use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::{TxtParser, TxtSerializer};

use wo_fb2::model::{
    Body, ContentElement, DocumentInfo, Fb2Document, Formatting, Section, TextStyle, TitleInfo,
};
use wo_fb2::{Fb2Parser, Fb2Serializer};

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph, DocxParagraphProperties, DocxRun, OoxmlDocument,
    OoxmlFormat,
};
use wo_ooxml::OoxmlSerializer;

/// Converts FB2 → plain text.
pub struct Fb2ToTxtConverter;

impl FormatConverter for Fb2ToTxtConverter {
    fn source_format(&self) -> &str {
        "fb2"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = Fb2Parser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut lines = Vec::new();

        // Book title
        if let Some(title_info) = &doc.title_info {
            if let Some(book_title) = &title_info.book_title {
                lines.push(format!("# {}", book_title));
                lines.push(String::new());
            }
        }

        for body in &doc.bodies {
            fb2_body_to_lines(body, &mut lines);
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

/// Converts plain text → FB2.
pub struct TxtToFb2Converter;

impl FormatConverter for TxtToFb2Converter {
    fn source_format(&self) -> &str {
        "txt"
    }

    fn target_format(&self) -> &str {
        "fb2"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let txt_doc = TxtParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let book_title = txt_doc
            .lines
            .iter()
            .find(|l| !l.is_empty())
            .cloned()
            .unwrap_or_else(|| "Untitled".to_string());

        let elements: Vec<ContentElement> = txt_doc
            .lines
            .iter()
            .filter(|l| !l.is_empty())
            .map(|line| ContentElement::Paragraph {
                style: None,
                id: None,
                content: vec![Formatting {
                    text: line.clone(),
                    style: TextStyle::None,
                    href: None,
                    title: None,
                }],
            })
            .collect();

        let fb2_doc = Fb2Document {
            xmlns: Some("http://www.gribuser.ru/xml/fictionbook/2.0".to_string()),
            title_info: Some(TitleInfo {
                book_title: Some(book_title),
                lang: Some("en".to_string()),
                ..Default::default()
            }),
            document_info: Some(DocumentInfo {
                id: Some(format!(
                    "wo-txt-fb2-{:x}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis()
                )),
                program_used: Some("World-Office".to_string()),
                ..Default::default()
            }),
            publish_info: None,
            src_title_info: None,
            custom_info: vec![],
            bodies: vec![Body {
                name: None,
                lang: None,
                sections: vec![Section {
                    id: None,
                    title: vec![],
                    elements,
                    sections: vec![],
                }],
                images: vec![],
            }],
            binaries: vec![],
        };

        let xml = Fb2Serializer::new()
            .serialize(&fb2_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))?;
        Ok(xml.into_bytes())
    }
}

// ── HTML → FB2 ─────────────────────────────────────────────────────

/// Converts HTML → FB2.
pub struct HtmlToFb2Converter;

impl FormatConverter for HtmlToFb2Converter {
    fn source_format(&self) -> &str {
        "html"
    }

    fn target_format(&self) -> &str {
        "fb2"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let html_doc = HtmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let book_title = html_doc
            .head
            .title
            .clone()
            .unwrap_or_else(|| "Untitled".to_string());

        let elements = html_elements_to_fb2(&html_doc.body.elements);

        let fb2_doc = Fb2Document {
            xmlns: Some("http://www.gribuser.ru/xml/fictionbook/2.0".to_string()),
            title_info: Some(TitleInfo {
                book_title: Some(book_title),
                lang: Some("en".to_string()),
                ..Default::default()
            }),
            document_info: Some(DocumentInfo {
                id: Some(format!(
                    "wo-html-fb2-{:x}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis()
                )),
                program_used: Some("World-Office".to_string()),
                ..Default::default()
            }),
            publish_info: None,
            src_title_info: None,
            custom_info: vec![],
            bodies: vec![Body {
                name: None,
                lang: None,
                sections: vec![Section {
                    id: None,
                    title: vec![],
                    elements,
                    sections: vec![],
                }],
                images: vec![],
            }],
            binaries: vec![],
        };

        let xml = Fb2Serializer::new()
            .serialize(&fb2_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))?;
        Ok(xml.into_bytes())
    }
}

// ── DOCX → ODT ──────────────────────────────────────────────────────

/// Converts FB2 → DOCX.
pub struct Fb2ToDocxConverter;

impl FormatConverter for Fb2ToDocxConverter {
    fn source_format(&self) -> &str {
        "fb2"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let fb2_doc = Fb2Parser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = fb2_to_ooxml(&fb2_doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert an FB2 document to an OOXML DOCX document.
pub(crate) fn fb2_to_ooxml(fb2_doc: &Fb2Document) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    // Book title from title_info
    if let Some(title_info) = &fb2_doc.title_info {
        if let Some(book_title) = &title_info.book_title {
            paragraphs.push(DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: book_title.clone(),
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

    // Extract body content
    for body in &fb2_doc.bodies {
        fb2_body_to_docx_paragraphs(body, &mut paragraphs);
    }

    // Build creator string from authors
    let creator = fb2_doc
        .title_info
        .as_ref()
        .and_then(|ti| ti.authors.first())
        .and_then(|author| {
            let parts: Vec<&str> = [&author.first_name, &author.middle_name, &author.last_name]
                .iter()
                .filter_map(|s| s.as_deref())
                .collect();
            if parts.is_empty() {
                author.full_name.clone()
            } else {
                Some(parts.join(" "))
            }
        });

    let language = fb2_doc.title_info.as_ref().and_then(|ti| ti.lang.clone());

    OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: vec![],
        main_part: Some("word/document.xml".to_string()),
        shared_strings: vec![],
        part_count: 1,
        core_properties: CoreProperties {
            title: fb2_doc
                .title_info
                .as_ref()
                .and_then(|ti| ti.book_title.clone()),
            creator,
            language,
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

/// Convert FB2 body content to DOCX paragraphs.
fn fb2_body_to_docx_paragraphs(body: &Body, paragraphs: &mut Vec<DocxParagraph>) {
    for section in &body.sections {
        fb2_section_to_docx_paragraphs(section, paragraphs);
    }
}

/// Recursively convert FB2 sections to DOCX paragraphs.
pub(crate) fn fb2_section_to_docx_paragraphs(
    section: &Section,
    paragraphs: &mut Vec<DocxParagraph>,
) {
    // Section title
    if !section.title.is_empty() {
        let title_text: String = section
            .title
            .iter()
            .map(|te| {
                if te.text.is_empty() {
                    te.formatting.iter().map(|f| f.text.as_str()).collect()
                } else {
                    te.text.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let title_text = title_text.trim().to_string();
        if !title_text.is_empty() {
            paragraphs.push(DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: title_text,
                    bold: true,
                    italic: false,
                    underline: None,
                    strikethrough: false,
                    double_strikethrough: false,
                    font: None,
                    font_size: Some(28),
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

    for element in &section.elements {
        match element {
            ContentElement::Paragraph { content, .. } => {
                let runs = fb2_formatting_to_docx_runs(content);
                if !runs.is_empty() {
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs,
                        ..Default::default()
                    });
                }
            }
            ContentElement::EmptyLine => {
                paragraphs.push(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![],
                    ..Default::default()
                });
            }
            ContentElement::Subtitle { content } => {
                let runs = fb2_formatting_to_docx_runs(content);
                if !runs.is_empty() {
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs,
                        ..Default::default()
                    });
                }
            }
            ContentElement::Cite {
                paragraphs: cite_paras,
                ..
            } => {
                for para in cite_paras {
                    let runs = fb2_formatting_to_docx_runs(para);
                    if !runs.is_empty() {
                        paragraphs.push(DocxParagraph {
                            style_id: None,
                            properties: DocxParagraphProperties {
                                indent_left: Some(720),
                                ..Default::default()
                            },
                            section_properties: None,
                            runs,
                            ..Default::default()
                        });
                    }
                }
            }
            ContentElement::TextAuthor { content } => {
                let runs = fb2_formatting_to_docx_runs(content);
                if !runs.is_empty() {
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties {
                            indent_left: Some(720),
                            ..Default::default()
                        },
                        section_properties: None,
                        runs,
                        ..Default::default()
                    });
                }
            }
            ContentElement::Date { value, .. } => {
                paragraphs.push(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: value.clone(),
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
            }
            ContentElement::Image { alt, .. } => {
                if let Some(alt_text) = alt {
                    if !alt_text.is_empty() {
                        paragraphs.push(DocxParagraph {
                            style_id: None,
                            properties: DocxParagraphProperties::default(),
                            section_properties: None,
                            runs: vec![DocxRun {
                                text: format!("[image: {}]", alt_text),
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
                    }
                }
            }
            ContentElement::Poem {
                title: poem_title,
                stanzas,
                ..
            } => {
                if !poem_title.is_empty() {
                    let title_text: String = poem_title.iter().map(|te| te.text.as_str()).collect();
                    if !title_text.trim().is_empty() {
                        paragraphs.push(DocxParagraph {
                            style_id: None,
                            properties: DocxParagraphProperties {
                                indent_left: Some(720),
                                ..Default::default()
                            },
                            section_properties: None,
                            runs: vec![DocxRun {
                                text: title_text.trim().to_string(),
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
                                ..Default::default()
                            }],
                            ..Default::default()
                        });
                    }
                }
                for stanza in stanzas {
                    for stanza_line in &stanza.lines {
                        let text: String = stanza_line.iter().map(|f| f.text.as_str()).collect();
                        if !text.trim().is_empty() {
                            paragraphs.push(DocxParagraph {
                                style_id: None,
                                properties: DocxParagraphProperties {
                                    indent_left: Some(1080),
                                    ..Default::default()
                                },
                                section_properties: None,
                                runs: vec![DocxRun {
                                    text,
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
                        }
                    }
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![],
                        ..Default::default()
                    });
                }
            }
        }
    }

    for nested in &section.sections {
        fb2_section_to_docx_paragraphs(nested, paragraphs);
    }
}

/// Convert FB2 formatting items to DOCX runs.
pub(crate) fn fb2_formatting_to_docx_runs(formattings: &[Formatting]) -> Vec<DocxRun> {
    let mut runs = Vec::new();
    for fmt in formattings {
        if fmt.text.is_empty() {
            continue;
        }
        let bold = matches!(fmt.style, TextStyle::Strong);
        let italic = matches!(fmt.style, TextStyle::Emphasis);
        let strikethrough = matches!(fmt.style, TextStyle::Strikethrough);
        let vertical_alignment = match fmt.style {
            TextStyle::Subscript => Some(wo_ooxml::model::VerticalAlignment::Subscript),
            TextStyle::Superscript => Some(wo_ooxml::model::VerticalAlignment::Superscript),
            _ => None,
        };

        runs.push(DocxRun {
            text: fmt.text.clone(),
            bold,
            italic,
            underline: None,
            strikethrough,
            double_strikethrough: false,
            font: if fmt.style == TextStyle::Code {
                Some("Courier New".to_string())
            } else {
                None
            },
            font_size: None,
            font_size_cs: None,
            color: None,
            highlight: None,
            vertical_alignment,
            small_caps: false,
            all_caps: false,
            ..Default::default()
        });
    }
    runs
}

// ── DOCX → EPUB ──────────────────────────────────────────────────────

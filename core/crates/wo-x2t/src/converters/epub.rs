//! EPUB family converters (EPUB <-> TXT/HTML/DOCX, TXT/HTML/DOCX -> EPUB).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;


use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{
    BlockElement, HtmlBody, HtmlDocument, HtmlHead, InlineElement,
};
use wo_html::{HtmlParser, HtmlSerializer};

use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::{TxtParser, TxtSerializer};

use wo_epub::model::{Chapter as EpubChapter, EpubDocument, EpubMetadata, TocEntry};
use wo_epub::{EpubParser, EpubSerializer};

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph,
    DocxParagraphProperties, DocxRun, OoxmlDocument, OoxmlFormat,
};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};




/// Converts EPUB → plain text.
pub struct EpubToTxtConverter;

impl FormatConverter for EpubToTxtConverter {
    fn source_format(&self) -> &str {
        "epub"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = EpubParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut lines = Vec::new();

        for chapter in &doc.chapters {
            if !chapter.title.is_empty() {
                lines.push(format!("## {}", chapter.title));
            }
            let clean = strip_html_tags(&chapter.content);
            for line in clean.lines() {
                lines.push(line.to_string());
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

/// Converts EPUB → HTML.
pub struct EpubToHtmlConverter;

impl FormatConverter for EpubToHtmlConverter {
    fn source_format(&self) -> &str {
        "epub"
    }

    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = EpubParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut elements: Vec<BlockElement> = Vec::new();

        // Book title as <h1>
        if let Some(title) = &doc.metadata.title {
            elements.push(BlockElement::Heading {
                level: 1,
                content: vec![InlineElement::Text {
                    text: title.clone(),
                    style: None,
                }],
                id: None,
            });
        }

        for chapter in &doc.chapters {
            if !chapter.title.is_empty() {
                elements.push(BlockElement::Heading {
                    level: 2,
                    content: vec![InlineElement::Text {
                        text: chapter.title.clone(),
                        style: None,
                    }],
                    id: None,
                });
            }
            let clean = strip_html_tags(&chapter.content);
            for line in clean.lines() {
                if !line.is_empty() {
                    elements.push(BlockElement::Paragraph {
                        content: vec![InlineElement::Text {
                            text: line.to_string(),
                            style: None,
                        }],
                        id: None,
                        dir: None,
                        align: None,
                        background: None,
                        borders: None,

                        writing_mode: None,
                    });
                }
            }
        }

        let html_doc = HtmlDocument {
            doc_type: Some("html".into()),
            html_attributes: Vec::new(),
            head: HtmlHead {
                title: doc.metadata.title.clone(),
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

/// Converts plain text → EPUB.
pub struct TxtToEpubConverter;

impl FormatConverter for TxtToEpubConverter {
    fn source_format(&self) -> &str {
        "txt"
    }

    fn target_format(&self) -> &str {
        "epub"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let txt_doc = TxtParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let chapters_data = txt_to_epub_chapters(&txt_doc);

        let book_title = chapters_data
            .first()
            .map(|(t, _)| t.as_str())
            .unwrap_or("Untitled");

        let chapters: Vec<EpubChapter> = chapters_data
            .iter()
            .enumerate()
            .map(|(i, (ch_title, lines))| {
                let href = format!("chapter{}.xhtml", i + 1);
                let body_html = lines
                    .iter()
                    .map(|l| format!("<p>{}</p>", escape_xhtml_text(l)))
                    .collect::<Vec<_>>()
                    .join("\n");
                let content = build_xhtml_content(ch_title, &body_html);
                EpubChapter {
                    title: ch_title.clone(),
                    content,
                    href,
                }
            })
            .collect();

        let spine: Vec<String> = (1..=chapters.len())
            .map(|i| format!("chapter{}", i))
            .collect();

        let toc: Vec<TocEntry> = chapters_data
            .iter()
            .enumerate()
            .map(|(i, (ch_title, _))| TocEntry {
                title: ch_title.clone(),
                href: Some(format!("chapter{}.xhtml", i + 1)),
                level: 1,
                children: Vec::new(),
                play_order: Some(i as u32 + 1),
            })
            .collect();

        let epub_doc = EpubDocument {
            version: "3.0".to_string(),
            metadata: EpubMetadata {
                title: Some(book_title.to_string()),
                language: Some("en".to_string()),
                identifier: Some(format!("urn:uuid:wo-x2t-{:016x}", book_title.len() as u64)),
                unique_identifier: Some("uid".to_string()),
                ..Default::default()
            },
            manifest: Vec::new(),
            spine,
            toc,
            chapters,
            cover_image: None,
            cover_image_type: None,
        };

        EpubSerializer::new()
            .serialize(&epub_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts HTML → EPUB.
pub struct HtmlToEpubConverter;

impl FormatConverter for HtmlToEpubConverter {
    fn source_format(&self) -> &str {
        "html"
    }

    fn target_format(&self) -> &str {
        "epub"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let html_doc = HtmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let book_title = html_doc.head.title.as_deref().unwrap_or("Untitled");

        let chapters_data = html_to_epub_chapters(&html_doc.body.elements);

        let chapters: Vec<EpubChapter> = chapters_data
            .iter()
            .enumerate()
            .map(|(i, (ch_title, elements))| {
                let href = format!("chapter{}.xhtml", i + 1);
                let body_html = elements
                    .iter()
                    .map(block_element_to_xhtml)
                    .collect::<Vec<_>>()
                    .join("\n");
                let content = build_xhtml_content(ch_title, &body_html);
                EpubChapter {
                    title: ch_title.clone(),
                    content,
                    href,
                }
            })
            .collect();

        let spine: Vec<String> = (1..=chapters.len())
            .map(|i| format!("chapter{}", i))
            .collect();

        let toc: Vec<TocEntry> = chapters_data
            .iter()
            .enumerate()
            .map(|(i, (ch_title, _))| TocEntry {
                title: ch_title.clone(),
                href: Some(format!("chapter{}.xhtml", i + 1)),
                level: 1,
                children: Vec::new(),
                play_order: Some(i as u32 + 1),
            })
            .collect();

        let epub_doc = EpubDocument {
            version: "3.0".to_string(),
            metadata: EpubMetadata {
                title: Some(book_title.to_string()),
                language: Some("en".to_string()),
                identifier: Some(format!("urn:uuid:wo-x2t-{:016x}", book_title.len() as u64)),
                unique_identifier: Some("uid".to_string()),
                ..Default::default()
            },
            manifest: Vec::new(),
            spine,
            toc,
            chapters,
            cover_image: None,
            cover_image_type: None,
        };

        EpubSerializer::new()
            .serialize(&epub_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── TXT → FB2 ──────────────────────────────────────────────────────

/// Converts EPUB → DOCX.
pub struct EpubToDocxConverter;

impl FormatConverter for EpubToDocxConverter {
    fn source_format(&self) -> &str {
        "epub"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let epub_doc = EpubParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = epub_to_ooxml(&epub_doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert an EPUB document to an OOXML DOCX document.
pub(crate) fn epub_to_ooxml(epub_doc: &EpubDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    // Book title as a large heading
    if let Some(title) = &epub_doc.metadata.title {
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

    for chapter in &epub_doc.chapters {
        // Chapter title as a subheading
        if !chapter.title.is_empty() {
            paragraphs.push(DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: chapter.title.clone(),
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

        // Chapter content as plain text paragraphs
        let clean = strip_html_tags(&chapter.content);
        for line in clean.lines() {
            if !line.is_empty() {
                paragraphs.push(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: line.to_string(),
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
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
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
            title: epub_doc.metadata.title.clone(),
            creator: epub_doc.metadata.creator.first().cloned(),
            language: epub_doc.metadata.language.clone(),
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

// ── FB2 → DOCX ──────────────────────────────────────────────────────

/// Converts DOCX → EPUB.
pub struct DocxToEpubConverter;

impl FormatConverter for DocxToEpubConverter {
    fn source_format(&self) -> &str {
        "docx"
    }

    fn target_format(&self) -> &str {
        "epub"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OoxmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let epub_doc = docx_to_epub(&doc);

        EpubSerializer::new()
            .serialize(&epub_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert an OOXML DOCX document to an EPUB document.
pub(crate) fn docx_to_epub(doc: &OoxmlDocument) -> EpubDocument {
    let book_title = doc
        .core_properties
        .title
        .clone()
        .unwrap_or_else(|| "Untitled".to_string());

    let body = match &doc.docx_body {
        Some(b) => b,
        None => {
            let chapters = vec![EpubChapter {
                title: book_title.clone(),
                content: build_xhtml_content(&book_title, "<p/>"),
                href: "chapter1.xhtml".to_string(),
            }];
            return EpubDocument {
                version: "3.0".to_string(),
                metadata: EpubMetadata {
                    title: Some(book_title.clone()),
                    language: Some("en".to_string()),
                    identifier: Some("urn:uuid:wo-x2t-docx-epub".to_string()),
                    unique_identifier: Some("uid".to_string()),
                    ..Default::default()
                },
                manifest: Vec::new(),
                spine: vec!["chapter1".to_string()],
                toc: vec![TocEntry {
                    title: book_title.clone(),
                    href: Some("chapter1.xhtml".to_string()),
                    level: 1,
                    children: Vec::new(),
                    play_order: Some(1),
                }],
                chapters,
                cover_image: None,
                cover_image_type: None,
            };
        }
    };

    let chapters_data = docx_body_to_epub_chapters(body);

    let chapters: Vec<EpubChapter> = chapters_data
        .iter()
        .enumerate()
        .map(|(i, (ch_title, lines))| {
            let href = format!("chapter{}.xhtml", i + 1);
            let body_html = lines
                .iter()
                .map(|l| format!("<p>{}</p>", escape_xhtml_text(l)))
                .collect::<Vec<_>>()
                .join("\n");
            let content = build_xhtml_content(ch_title, &body_html);
            EpubChapter {
                title: ch_title.clone(),
                content,
                href,
            }
        })
        .collect();

    let spine: Vec<String> = (1..=chapters.len())
        .map(|i| format!("chapter{}", i))
        .collect();

    let toc: Vec<TocEntry> = chapters_data
        .iter()
        .enumerate()
        .map(|(i, (ch_title, _))| TocEntry {
            title: ch_title.clone(),
            href: Some(format!("chapter{}.xhtml", i + 1)),
            level: 1,
            children: Vec::new(),
            play_order: Some(i as u32 + 1),
        })
        .collect();

    EpubDocument {
        version: "3.0".to_string(),
        metadata: EpubMetadata {
            title: Some(book_title),
            language: doc
                .core_properties
                .language
                .clone()
                .or(Some("en".to_string())),
            identifier: Some(format!(
                "urn:uuid:wo-x2t-docx-epub-{:016x}",
                doc.core_properties
                    .title
                    .as_deref()
                    .unwrap_or("untitled")
                    .len() as u64
            )),
            unique_identifier: Some("uid".to_string()),
            creator: doc
                .core_properties
                .creator
                .as_ref()
                .map(|c| vec![c.clone()])
                .unwrap_or_default(),
            ..Default::default()
        },
        manifest: Vec::new(),
        spine,
        toc,
        chapters,
        cover_image: None,
        cover_image_type: None,
    }
}

/// Split DOCX body into chapters for EPUB conversion.
pub(crate) fn docx_body_to_epub_chapters(body: &DocxBody) -> Vec<(String, Vec<String>)> {
    let has_headings = body.paragraphs().iter().any(|p| {
        p.style_id
            .as_deref()
            .is_some_and(|s| s.starts_with("Heading"))
    });

    if has_headings {
        let mut chapters = Vec::new();
        let mut current_title: Option<String> = None;
        let mut current_lines: Vec<String> = Vec::new();

        for para in body.paragraphs() {
            if para
                .style_id
                .as_deref()
                .is_some_and(|s| s.starts_with("Heading"))
            {
                let title = current_title
                    .take()
                    .unwrap_or_else(|| "Untitled".to_string());
                if !current_lines.is_empty() || chapters.is_empty() {
                    chapters.push((title, std::mem::take(&mut current_lines)));
                }
                current_title = Some(extract_docx_run_text(&para.runs));
            } else {
                let text = extract_docx_run_text(&para.runs);
                if !text.is_empty() {
                    current_lines.push(text);
                }
            }
        }

        let title = current_title.unwrap_or_else(|| "Untitled".to_string());
        chapters.push((title, current_lines));
        chapters
    } else {
        let title = body
            .paragraphs()
            .first()
            .map(|p| extract_docx_run_text(&p.runs))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Untitled".to_string());

        let lines: Vec<String> = body
            .paragraphs()
            .iter()
            .map(|p| extract_docx_run_text(&p.runs))
            .filter(|t| !t.is_empty())
            .collect();

        vec![(title, lines)]
    }
}

// ── XPS → DOCX ──────────────────────────────────────────────────────

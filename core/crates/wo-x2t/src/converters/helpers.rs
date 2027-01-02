//! Shared helper functions, consts and support types for the converters.
//!
//! Split out of `converters.rs` (pure code motion). Items are `pub(crate)` so
//! the per-format sibling modules can use them; nothing here is part of the
//! crate's public API.

use super::*;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{
    BlockElement, HtmlBody, HtmlDocument, HtmlHead, InlineElement, ListItem, ParagraphBorder,
    ParagraphBorders, TableCell, TableRow,
};
use wo_odf::OdfParser;

use wo_rtf::model::{RtfBlock, RtfDocument, RtfInline};
use wo_txt::parser::TxtDocument;

use wo_fb2::model::{ContentElement, Formatting, TextStyle};
use wo_xps::model::{XpsGlyphs, XpsMetadata, XpsPage, XpsPageContent};

use base64::Engine;
use wo_odf::model::{
    CellType, OdfContent, OdfDocument, OdfList, OdfListItem, OdfListType, OdfMetadata, OdfTable,
    OdfTextContent, OdfType, SpreadsheetCell as OdfSpreadsheetCell,
    SpreadsheetRow as OdfSpreadsheetRow, TableCell as OdfTableCell, TableRow as OdfTableRow,
    TextHeading, TextParagraph, TextSpan,
    TextSpanMath,
};
use wo_ooxml::model::{
    Bounds, ConnectorShape, ConnectorShapeType, CoreProperties, DocxBody, DocxBorder, DocxField,
    DocxParagraph, DocxParagraphBorders, DocxParagraphProperties, DocxRun, DocxTable,
    DocxTableCell, DocxTableRow, Fill, HeaderFooter, MediaPart, OoxmlDocument, OoxmlFormat,
    PictureShape, Relationship, SlideShape, SlideSize, TextAlignment, TextBody as OoxmlTextBody,
    TextBoxShape, TransitionEffect, UnderlineType, VerticalAlignment,
};
use wo_ooxml::model::{Comment, CommentAnchor};

use wo_formula::ast::{a1_to_col, CellErr, CellValue, FormulaError};
use wo_formula::eval::Sheet as FormulaSheet;

use crate::presentation_model::{
    PptxExtraPart, WoImageData, WoShapeData, WoSlide, WoSlideBackground,
};

/// Convert HTML block elements to FB2 content elements.
pub(crate) fn html_elements_to_fb2(elements: &[BlockElement]) -> Vec<ContentElement> {
    let mut result = Vec::new();
    for elem in elements {
        match elem {
            BlockElement::Heading { content, .. } => {
                let text = extract_inline_text(content);
                if !text.is_empty() {
                    result.push(ContentElement::Paragraph {
                        style: None,
                        id: None,
                        content: vec![Formatting {
                            text,
                            style: TextStyle::Strong,
                            href: None,
                            title: None,
                        }],
                    });
                }
            }
            BlockElement::Paragraph { content, .. } => {
                let formatting = inline_elements_to_formatting(content);
                if !formatting.is_empty() {
                    result.push(ContentElement::Paragraph {
                        style: None,
                        id: None,
                        content: formatting,
                    });
                }
            }
            BlockElement::Div { elements, .. } => {
                result.extend(html_elements_to_fb2(elements));
            }
            BlockElement::Blockquote { elements, .. } => {
                result.extend(html_elements_to_fb2(elements));
            }
            BlockElement::Pre { content, .. } => {
                if !content.is_empty() {
                    result.push(ContentElement::Paragraph {
                        style: None,
                        id: None,
                        content: vec![Formatting {
                            text: content.clone(),
                            style: TextStyle::Code,
                            href: None,
                            title: None,
                        }],
                    });
                }
            }
            BlockElement::UnorderedList { items, .. } | BlockElement::OrderedList { items, .. } => {
                for item in items {
                    let formatting = inline_elements_to_formatting(&item.content);
                    if !formatting.is_empty() {
                        result.push(ContentElement::Paragraph {
                            style: None,
                            id: None,
                            content: formatting,
                        });
                    }
                }
            }
            BlockElement::Table { rows, .. } => {
                for row in rows {
                    for cell in &row.cells {
                        let formatting = inline_elements_to_formatting(&cell.content);
                        if !formatting.is_empty() {
                            result.push(ContentElement::Paragraph {
                                style: None,
                                id: None,
                                content: formatting,
                            });
                        }
                    }
                }
            }
            BlockElement::HorizontalRule => {
                result.push(ContentElement::EmptyLine);
            }
            BlockElement::RawHtml { .. } => {}
        }
    }
    result
}

/// Convert HTML inline elements to FB2 formatting items.
pub(crate) fn inline_elements_to_formatting(elements: &[InlineElement]) -> Vec<Formatting> {
    let mut result = Vec::new();
    for elem in elements {
        match elem {
            // RES1: FB2 has no content-control model — degrade to the
            // visible content, mirroring the comment channel.
            InlineElement::ContentControl { content, .. } => {
                result.extend(inline_elements_to_formatting(content));
            }
            // F-102: FB2 has no comment model — degrade to the visible text.
            InlineElement::Comment { content, .. } => {
                for f in inline_elements_to_formatting(content) {
                    result.push(f);
                }
            }
            InlineElement::Text { text, .. } => {
                if !text.is_empty() {
                    result.push(Formatting {
                        text: text.clone(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    });
                }
            }
            InlineElement::Bold { content } => {
                for f in inline_elements_to_formatting(content) {
                    result.push(Formatting {
                        text: f.text,
                        style: TextStyle::Strong,
                        href: f.href,
                        title: f.title,
                    });
                }
            }
            InlineElement::Italic { content } => {
                for f in inline_elements_to_formatting(content) {
                    result.push(Formatting {
                        text: f.text,
                        style: TextStyle::Emphasis,
                        href: f.href,
                        title: f.title,
                    });
                }
            }
            InlineElement::Strikethrough { content } => {
                for f in inline_elements_to_formatting(content) {
                    result.push(Formatting {
                        text: f.text,
                        style: TextStyle::Strikethrough,
                        href: f.href,
                        title: f.title,
                    });
                }
            }
            InlineElement::Underline { content } => {
                result.extend(inline_elements_to_formatting(content));
            }
            InlineElement::Subscript { content } => {
                for f in inline_elements_to_formatting(content) {
                    result.push(Formatting {
                        text: f.text,
                        style: TextStyle::Subscript,
                        href: f.href,
                        title: f.title,
                    });
                }
            }
            InlineElement::Superscript { content } => {
                for f in inline_elements_to_formatting(content) {
                    result.push(Formatting {
                        text: f.text,
                        style: TextStyle::Superscript,
                        href: f.href,
                        title: f.title,
                    });
                }
            }
            InlineElement::Code { content } => {
                if !content.is_empty() {
                    result.push(Formatting {
                        text: content.clone(),
                        style: TextStyle::Code,
                        href: None,
                        title: None,
                    });
                }
            }
            InlineElement::Link {
                href,
                title,
                content,
            } => {
                let text = extract_inline_text(content);
                if !text.is_empty() {
                    result.push(Formatting {
                        text,
                        style: TextStyle::None,
                        href: Some(href.clone()),
                        title: title.clone(),
                    });
                }
            }
            InlineElement::Image { alt, .. } => {
                if let Some(alt_text) = alt {
                    if !alt_text.is_empty() {
                        result.push(Formatting {
                            text: alt_text.clone(),
                            style: TextStyle::None,
                            href: None,
                            title: None,
                        });
                    }
                }
            }
            InlineElement::LineBreak => {}
            InlineElement::Field { .. } => {}
        }
    }
    result
}

/// Extract plain text from a list of inline elements.
pub(crate) fn extract_inline_text(elements: &[InlineElement]) -> String {
    let mut result = String::new();
    for elem in elements {
        match elem {
            InlineElement::Text { text, .. } => result.push_str(text),
            InlineElement::Bold { content }
            | InlineElement::Italic { content }
            | InlineElement::Underline { content }
            | InlineElement::Strikethrough { content }
            | InlineElement::Subscript { content }
            | InlineElement::Superscript { content } => {
                result.push_str(&extract_inline_text(content));
            }
            InlineElement::Code { content } => result.push_str(content),
            InlineElement::Comment {
                content,
                comment,
                replies,
                ..
            } => {
                result.push_str(&extract_inline_text(content));
                result.push_str(comment);
                for r in replies {
                    result.push_str(&r.text);
                }
            }
            // RES1: plain-text extraction keeps the inner content.
            InlineElement::ContentControl { content, .. } => {
                result.push_str(&extract_inline_text(content));
            }
            InlineElement::Link { content, .. } => {
                result.push_str(&extract_inline_text(content));
            }
            InlineElement::Image { alt, .. } => {
                if let Some(t) = alt {
                    result.push_str(t);
                }
            }
            InlineElement::LineBreak => result.push(' '),
            InlineElement::Field { .. } => {}
        }
    }
    result
}

// ── RTF helpers ──────────────────────────────────────────────────────

/// Extract plain text from a list of RTF inline elements.
pub(crate) fn extract_rtf_text(inlines: &[RtfInline]) -> String {
    let mut result = String::new();
    for inline in inlines {
        match inline {
            RtfInline::Text { text } => result.push_str(text),
            RtfInline::Bold { content }
            | RtfInline::Italic { content }
            | RtfInline::Underline { content }
            | RtfInline::Strikethrough { content }
            | RtfInline::Superscript { content }
            | RtfInline::Subscript { content }
            | RtfInline::Font { content, .. }
            | RtfInline::FontSize { content, .. }
            | RtfInline::Color { content, .. } => {
                result.push_str(&extract_rtf_text(content));
            }
            RtfInline::LineBreak => result.push('\n'),
            RtfInline::PageBreak => result.push_str("\n\n"),
            RtfInline::Tab => result.push('\t'),
        }
    }
    result
}

/// Convert RTF blocks to plain text lines.
pub(crate) fn rtf_blocks_to_text_lines(blocks: &[RtfBlock]) -> Vec<String> {
    let mut lines = Vec::new();
    for block in blocks {
        match block {
            RtfBlock::Paragraph { content, .. } => {
                let text = extract_rtf_text(content);
                // A paragraph may contain LineBreaks, split those into separate lines
                for part in text.split('\n') {
                    lines.push(part.to_string());
                }
            }
            RtfBlock::Table { rows } => {
                for row in rows {
                    let cells: Vec<String> = row
                        .cells
                        .iter()
                        .map(|c| extract_rtf_text(&c.content))
                        .collect();
                    lines.push(cells.join("\t"));
                }
            }
        }
    }
    lines
}

/// Convert RTF inline elements to HTML inline elements.
pub(crate) fn rtf_to_html_inlines(inlines: &[RtfInline]) -> Vec<InlineElement> {
    let mut result = Vec::new();
    for inline in inlines {
        match inline {
            RtfInline::Text { text } => {
                result.push(InlineElement::Text {
                    text: text.clone(),
                    style: None,
                });
            }
            RtfInline::Bold { content } => {
                let inner = rtf_to_html_inlines(content);
                if !inner.is_empty() {
                    result.push(InlineElement::Bold { content: inner });
                }
            }
            RtfInline::Italic { content } => {
                let inner = rtf_to_html_inlines(content);
                if !inner.is_empty() {
                    result.push(InlineElement::Italic { content: inner });
                }
            }
            RtfInline::Underline { content } => {
                let inner = rtf_to_html_inlines(content);
                if !inner.is_empty() {
                    result.push(InlineElement::Underline { content: inner });
                }
            }
            RtfInline::Strikethrough { content } => {
                let inner = rtf_to_html_inlines(content);
                if !inner.is_empty() {
                    result.push(InlineElement::Strikethrough { content: inner });
                }
            }
            RtfInline::Superscript { content } => {
                let inner = rtf_to_html_inlines(content);
                if !inner.is_empty() {
                    result.push(InlineElement::Superscript { content: inner });
                }
            }
            RtfInline::Subscript { content } => {
                let inner = rtf_to_html_inlines(content);
                if !inner.is_empty() {
                    result.push(InlineElement::Subscript { content: inner });
                }
            }
            RtfInline::Font { content, .. }
            | RtfInline::FontSize { content, .. }
            | RtfInline::Color { content, .. } => {
                // Drop font/size/color info, preserve nested content
                result.extend(rtf_to_html_inlines(content));
            }
            RtfInline::LineBreak => {
                result.push(InlineElement::LineBreak);
            }
            RtfInline::PageBreak => {
                // Page breaks have no direct HTML equivalent; skip
            }
            RtfInline::Tab => {
                // Tabs have no direct HTML equivalent; skip
            }
        }
    }
    result
}

/// Convert RTF block elements to HTML block elements.
pub(crate) fn rtf_blocks_to_html_blocks(blocks: &[RtfBlock]) -> Vec<BlockElement> {
    let mut result = Vec::new();
    for block in blocks {
        match block {
            RtfBlock::Paragraph { content, .. } => {
                let inlines = rtf_to_html_inlines(content);
                result.push(BlockElement::Paragraph {
                    content: inlines,
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                });
            }
            RtfBlock::Table { rows } => {
                let html_rows: Vec<TableRow> = rows
                    .iter()
                    .map(|row| TableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|cell| TableCell {
                                content: rtf_to_html_inlines(&cell.content),
                                colspan: 1,
                                rowspan: 1,
                            })
                            .collect(),
                        is_header: false,
                    })
                    .collect();
                result.push(BlockElement::Table {
                    rows: html_rows,
                    id: None,
                });
            }
        }
    }
    result
}

/// Convert HTML inline elements to RTF inline elements, preserving formatting.
pub(crate) fn html_inlines_to_rtf_inlines(inlines: &[InlineElement]) -> Vec<RtfInline> {
    let mut result = Vec::new();
    for inline in inlines {
        match inline {
            // RES1: RTF has no content-control model — flatten to the
            // inner text, mirroring the comment channel.
            InlineElement::ContentControl { content, .. } => {
                let inner = html_inlines_to_rtf_inlines(content);
                let text = inner
                    .iter()
                    .map(|r| match r {
                        RtfInline::Text { text } => text.clone(),
                        _ => String::new(),
                    })
                    .collect::<String>();
                if !text.is_empty() {
                    result.push(RtfInline::Text { text });
                }
            }
            // F-102: RTF has no comment model — degrade to the visible text.
            InlineElement::Comment { content, .. } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Text {
                        text: inner
                            .iter()
                            .map(|r| match r {
                                RtfInline::Text { text } => text.clone(),
                                _ => String::new(),
                            })
                            .collect::<String>(),
                    });
                }
            }
            InlineElement::Text { text, .. } => {
                if !text.is_empty() {
                    result.push(RtfInline::Text { text: text.clone() });
                }
            }
            InlineElement::Bold { content } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Bold { content: inner });
                }
            }
            InlineElement::Italic { content } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Italic { content: inner });
                }
            }
            InlineElement::Underline { content } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Underline { content: inner });
                }
            }
            InlineElement::Strikethrough { content } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Strikethrough { content: inner });
                }
            }
            InlineElement::Superscript { content } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Superscript { content: inner });
                }
            }
            InlineElement::Subscript { content } => {
                let inner = html_inlines_to_rtf_inlines(content);
                if !inner.is_empty() {
                    result.push(RtfInline::Subscript { content: inner });
                }
            }
            InlineElement::Link { content, .. } => {
                result.extend(html_inlines_to_rtf_inlines(content));
            }
            InlineElement::Code { content } => {
                if !content.is_empty() {
                    result.push(RtfInline::Text {
                        text: content.clone(),
                    });
                }
            }
            InlineElement::Image { alt, .. } => {
                if let Some(alt_text) = alt {
                    if !alt_text.is_empty() {
                        result.push(RtfInline::Text {
                            text: alt_text.clone(),
                        });
                    }
                }
            }
            InlineElement::LineBreak => {
                result.push(RtfInline::LineBreak);
            }
            InlineElement::Field { .. } => {}
        }
    }
    result
}

/// Convert HTML block elements to RTF block elements.
pub(crate) fn html_blocks_to_rtf_blocks(elements: &[BlockElement]) -> Vec<RtfBlock> {
    let mut result = Vec::new();
    for element in elements {
        match element {
            BlockElement::Heading { level, content, .. } => {
                // Map heading levels to font sizes (in half-points):
                // h1=32 (16pt), h2=28 (14pt), h3=24 (12pt), h4=22 (11pt), h5=20 (10pt), h6=18 (9pt)
                let half_points = match level {
                    1 => 32,
                    2 => 28,
                    3 => 24,
                    4 => 22,
                    5 => 20,
                    _ => 18,
                };
                let inlines = html_inlines_to_rtf_inlines(content);
                if !inlines.is_empty() {
                    result.push(RtfBlock::Paragraph {
                        content: vec![RtfInline::FontSize {
                            half_points,
                            content: inlines,
                        }],
                        alignment: None,
                        indent_left: None,
                        indent_first: None,
                    });
                }
            }
            BlockElement::Paragraph { content, .. } => {
                let inlines = html_inlines_to_rtf_inlines(content);
                if !inlines.is_empty() {
                    result.push(RtfBlock::Paragraph {
                        content: inlines,
                        alignment: None,
                        indent_left: None,
                        indent_first: None,
                    });
                }
            }
            BlockElement::Div { elements, .. } | BlockElement::Blockquote { elements, .. } => {
                result.extend(html_blocks_to_rtf_blocks(elements));
            }
            BlockElement::UnorderedList { items, .. } => {
                for item in items {
                    let inlines = html_inlines_to_rtf_inlines(&item.content);
                    let mut content = vec![RtfInline::Text {
                        text: "\\bullet ".to_string(),
                    }];
                    content.extend(inlines);
                    result.push(RtfBlock::Paragraph {
                        content,
                        alignment: None,
                        indent_left: Some(720),
                        indent_first: Some(-360),
                    });
                }
            }
            BlockElement::OrderedList { items, start, .. } => {
                for (i, item) in items.iter().enumerate() {
                    let num = start.unwrap_or(1) + i as u32;
                    let inlines = html_inlines_to_rtf_inlines(&item.content);
                    let mut content = vec![RtfInline::Text {
                        text: format!("{}\\tab ", num),
                    }];
                    content.extend(inlines);
                    result.push(RtfBlock::Paragraph {
                        content,
                        alignment: None,
                        indent_left: Some(720),
                        indent_first: Some(-360),
                    });
                }
            }
            BlockElement::Table { rows, .. } => {
                for row in rows {
                    let cells: Vec<wo_rtf::model::RtfTableCell> = row
                        .cells
                        .iter()
                        .map(|c| wo_rtf::model::RtfTableCell {
                            content: html_inlines_to_rtf_inlines(&c.content),
                            width: None,
                        })
                        .collect();
                    result.push(RtfBlock::Table {
                        rows: vec![wo_rtf::model::RtfTableRow { cells }],
                    });
                }
            }
            BlockElement::Pre { content, .. } => {
                for line in content.lines() {
                    result.push(RtfBlock::Paragraph {
                        content: vec![RtfInline::Text {
                            text: line.to_string(),
                        }],
                        alignment: None,
                        indent_left: Some(360),
                        indent_first: None,
                    });
                }
            }
            BlockElement::HorizontalRule => {
                result.push(RtfBlock::Paragraph {
                    content: vec![RtfInline::Text {
                        text: "\\emdash\\emdash\\emdash".to_string(),
                    }],
                    alignment: Some(wo_rtf::model::RtfAlignment::Center),
                    indent_left: None,
                    indent_first: None,
                });
            }
            BlockElement::RawHtml { content, .. } => {
                if !content.trim().is_empty() {
                    result.push(RtfBlock::Paragraph {
                        content: vec![RtfInline::Text {
                            text: content.trim().to_string(),
                        }],
                        alignment: None,
                        indent_left: None,
                        indent_first: None,
                    });
                }
            }
        }
    }
    result
}

// ── HTML helpers ─────────────────────────────────────────────────────

/// Extract plain text from HTML inline elements.
pub(crate) fn extract_html_text(inlines: &[InlineElement]) -> String {
    let mut result = String::new();
    for inline in inlines {
        match inline {
            InlineElement::Text { text, .. } => result.push_str(text),
            InlineElement::Bold { content }
            | InlineElement::Italic { content }
            | InlineElement::Underline { content }
            | InlineElement::Strikethrough { content }
            | InlineElement::Subscript { content }
            | InlineElement::Superscript { content }
            | InlineElement::Link { content, .. } => {
                result.push_str(&extract_html_text(content));
            }
            InlineElement::Code { content } => result.push_str(content),
            InlineElement::Image { alt, .. } => {
                if let Some(alt_text) = alt {
                    result.push_str(alt_text);
                }
            }
            InlineElement::LineBreak => result.push('\n'),
            // RES1: plain-text extraction keeps the inner content.
            InlineElement::ContentControl { content, .. } => {
                result.push_str(&extract_html_text(content));
            }
            InlineElement::Comment {
                content,
                comment,
                replies,
                ..
            } => {
                result.push_str(&extract_html_text(content));
                result.push_str(comment);
                for r in replies {
                    result.push_str(&r.text);
                }
            }
            InlineElement::Field { .. } => {}
        }
    }
    result
}

/// Convert HTML block elements to plain text lines.
pub(crate) fn html_blocks_to_lines(elements: &[BlockElement]) -> Vec<String> {
    let mut lines = Vec::new();
    for element in elements {
        match element {
            BlockElement::Heading { level, content, .. } => {
                let text = extract_html_text(content);
                let prefix = "#".repeat(*level as usize);
                lines.push(format!("{} {}", prefix, text));
            }
            BlockElement::Paragraph { content, .. } => {
                let text = extract_html_text(content);
                // Paragraphs may contain LineBreaks
                for part in text.split('\n') {
                    lines.push(part.to_string());
                }
            }
            BlockElement::Div { elements, .. } | BlockElement::Blockquote { elements, .. } => {
                lines.extend(html_blocks_to_lines(elements));
            }
            BlockElement::UnorderedList { items, .. } => {
                for item in items {
                    let text = extract_html_text(&item.content);
                    lines.push(format!("- {}", text));
                }
            }
            BlockElement::OrderedList { items, .. } => {
                for (i, item) in items.iter().enumerate() {
                    let text = extract_html_text(&item.content);
                    lines.push(format!("{}. {}", i + 1, text));
                }
            }
            BlockElement::Table { rows, .. } => {
                for row in rows {
                    let cells: Vec<String> = row
                        .cells
                        .iter()
                        .map(|c| extract_html_text(&c.content))
                        .collect();
                    lines.push(cells.join("\t"));
                }
            }
            BlockElement::Pre { content, .. } => {
                for line in content.lines() {
                    lines.push(line.to_string());
                }
            }
            BlockElement::HorizontalRule => {
                lines.push("---".to_string());
            }
            BlockElement::RawHtml { content, .. } => {
                if !content.trim().is_empty() {
                    lines.push(content.trim().to_string());
                }
            }
        }
    }
    lines
}

// ── TO helpers ──────────────────────────────────────────────────────

/// Convert a TXT document to an OOXML DOCX document.
pub(crate) fn txt_to_ooxml(txt_doc: &TxtDocument) -> OoxmlDocument {
    let paragraphs: Vec<DocxParagraph> = txt_doc
        .lines
        .iter()
        .map(|line| DocxParagraph {
            style_id: None,
            properties: DocxParagraphProperties::default(),
            section_properties: None,
            runs: vec![DocxRun {
                text: line.clone(),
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
        })
        .collect();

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
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

/// Convert an HTML document to an OOXML DOCX document.
pub(crate) fn html_to_ooxml(html_doc: &HtmlDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();
    let mut tables: Vec<DocxTable> = Vec::new();
    let mut header: Option<HeaderFooter> = None;
    let mut footer: Option<HeaderFooter> = None;
    let mut media: Vec<MediaPart> = Vec::new();
    let mut image_rels: Vec<Relationship> = Vec::new();
    // F-102: comment entries collected while converting inline content.
    let mut comments: Vec<Comment> = Vec::new();

    // Page furniture (editor dialect): a leading <header> (parsed as
    // Div{class:"header"}) and/or trailing <footer> (Div{class:"footer"})
    // become real header/footer parts instead of body flow.
    let elements = &html_doc.body.elements;
    let (start, end) = furniture_spans(elements);
    if let Some(i) = start {
        header = Some(elements_to_hf(&elements[i]));
    }
    if let Some(i) = end {
        footer = Some(elements_to_hf(&elements[i]));
    }
    let flow: Vec<&BlockElement> = elements
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != start && Some(*i) != end)
        .map(|(_, e)| e)
        .collect();

    for element in flow {
        match element {
            BlockElement::Heading { level, content, .. } => {
                // Style-based (Heading{n}): the docx -> html direction maps
                // pStyle Heading{n} back to <h{n}>, so headings survive a
                // save round-trip with their level intact.
                let inlines =
                    html_inlines_to_docx_runs(content, &mut media, &mut image_rels, &mut comments);
                paragraphs.push(DocxParagraph {
                    style_id: Some(format!("Heading{level}")),
                    properties: DocxParagraphProperties {
                        // ODT-FIDELITY: <h{n}> IS outline level n. The fresh
                        // editor reads w:outlineLvl on open; the pStyle alone
                        // is not enough, so the level must be carried as the
                        // direct property too.
                        outline_level: Some(*level as u32),
                        ..Default::default()
                    },
                    section_properties: None,
                    runs: inlines,
                    ..Default::default()
                });
            }
            BlockElement::Paragraph {
                content,
                dir,
                align,
                background,
                borders,
                ..
            } => {
                // RES1: `writing_mode` is intentionally dropped here — the
                // wo-ooxml paragraph model has no w:textDirection field, so
                // vertical text direction is pass-through-only (HTML keeps
                // it, DOCX output cannot represent it).
                let runs =
                    html_inlines_to_docx_runs(content, &mut media, &mut image_rels, &mut comments);
                // Page-number fields -> real fields in the docx (a fldSimple
                // with an empty result run each, re-played verbatim by the
                // OOXML serializer; PAGE fields round-trip natively). EVERY
                // field inline carries: insertPageNumber's header line is
                // "Page PAGE of NUMPAGES" — one paragraph, two fields — and
                // taking only the first silently dropped the NUMPAGES half
                // (X13-REGRESS, the walk's insertPageNumber leg).
                let field_instrs: Vec<String> = content
                    .iter()
                    .filter_map(|i| match i {
                        InlineElement::Field { instr } => Some(instr.trim().to_string()),
                        _ => None,
                    })
                    .collect();
                if !field_instrs.is_empty() {
                    // Fields engine: carry each field both verbatim (serializer
                    // re-emits it) and typed (converters read instruction +
                    // kind without re-scraping XML).
                    let fields: Vec<DocxField> = field_instrs
                        .iter()
                        .map(|instr| {
                            let mut field = DocxField::new(instr.clone());
                            field.complex = false;
                            field
                        })
                        .collect();
                    let flds: Vec<String> = field_instrs
                        .iter()
                        .map(|instr| {
                            format!(
                                r#"<w:fldSimple w:instr=" {instr} "><w:r><w:t xml:space="preserve"></w:t></w:r></w:fldSimple>"#
                            )
                        })
                        .collect();
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties {
                            bidi: dir.as_deref() == Some("rtl"),
                            alignment: align.as_deref().and_then(|a| match a {
                                "left" => Some(TextAlignment::Left),
                                "center" => Some(TextAlignment::Center),
                                "right" => Some(TextAlignment::Right),
                                "justify" | "both" => Some(TextAlignment::Both),
                                _ => None,
                            }),
                            ..Default::default()
                        },
                        section_properties: None,
                        runs,
                        fields,
                        raw_flds: flds,
                        ..Default::default()
                    });
                } else if !runs.is_empty() {
                    // F-041: direction: rtl on the block -> w:bidi in DOCX
                    // F-040: background-color -> w:shd, border-* -> w:pBdr
                    // LEDGER2: text-align -> w:jc
                    let alignment = align.as_deref().and_then(|a| match a {
                        "left" => Some(TextAlignment::Left),
                        "center" => Some(TextAlignment::Center),
                        "right" => Some(TextAlignment::Right),
                        "justify" | "both" => Some(TextAlignment::Both),
                        _ => None,
                    });
                    let properties = DocxParagraphProperties {
                        bidi: dir.as_deref() == Some("rtl"),
                        alignment,
                        shading: background.clone(),
                        borders: borders.as_ref().map(|b| DocxParagraphBorders {
                            top: b.top.as_ref().map(html_border_to_docx),
                            bottom: b.bottom.as_ref().map(html_border_to_docx),
                            left: b.left.as_ref().map(html_border_to_docx),
                            right: b.right.as_ref().map(html_border_to_docx),
                        }),
                        ..Default::default()
                    };
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties,
                        section_properties: None,
                        runs,
                        ..Default::default()
                    });
                }
            }
            BlockElement::UnorderedList { items, style, .. } => {
                // LEDGER2: real numPr lists (numId 1 = bullet) instead of
                // literal "• text" paragraphs — survives the round trip and
                // opens as a proper list in Word.
                // C2-2: <ol>/<ul> inline margin-left/text-indent -> w:ind.
                let ind = list_style_to_ind(style.as_deref());
                // X13-REGRESS (indent leg): the odt->html flatten's level
                // spelling (margin-left: {30*level}px) recovers w:ilvl.
                let style_level = list_level_from_margin_style(style.as_deref());
                for item in items {
                    // ILVL-NESTING: a leading U+E000 depth sentinel (written
                    // by flatten_nested_list_markup for nested markup) is
                    // read back into w:ilvl; flat items stay at level 0.
                    let (ilvl_depth, content) = split_ilvl_marker(&item.content);
                    let runs = html_inlines_to_docx_runs(
                        &content,
                        &mut media,
                        &mut image_rels,
                        &mut comments,
                    );
                    if runs.is_empty() {
                        continue;
                    }
                    let props = DocxParagraphProperties {
                        num_id: Some(num_id_for_css(style.as_deref(), false)),
                        ilvl: Some(
                            u8::try_from(ilvl_depth.max(style_level as usize)).unwrap_or(u8::MAX),
                        ),
                        ..Default::default()
                    };
                    let props = apply_indent(props, &ind);
                    paragraphs.push(DocxParagraph {
                        style_id: Some("ListParagraph".to_string()),
                        properties: props,
                        section_properties: None,
                        runs,
                        ..Default::default()
                    });
                }
            }
            BlockElement::OrderedList {
                items,
                start,
                style,
                ..
            } => {
                // C2-3: <ol start="N"> becomes w:startValue on the FIRST
                // list paragraph (Word restarts numbering at N there).
                // C2-2: <ol>/<ul> inline margin-left/text-indent -> w:ind.
                let list_start = start.filter(|v| *v != 1);
                let ind = list_style_to_ind(style.as_deref());
                // X13-REGRESS (indent leg): the odt->html flatten's level
                // spelling (margin-left: {30*level}px) recovers w:ilvl.
                let style_level = list_level_from_margin_style(style.as_deref());
                for (idx, item) in items.iter().enumerate() {
                    // ILVL-NESTING: a leading U+E000 depth sentinel (written
                    // by flatten_nested_list_markup for nested markup) is
                    // read back into w:ilvl; flat items stay at level 0.
                    let (ilvl_depth, content) = split_ilvl_marker(&item.content);
                    let runs = html_inlines_to_docx_runs(
                        &content,
                        &mut media,
                        &mut image_rels,
                        &mut comments,
                    );
                    if runs.is_empty() {
                        continue;
                    }
                    let props = DocxParagraphProperties {
                        num_id: Some(num_id_for_css(style.as_deref(), true)),
                        ilvl: Some(
                            u8::try_from(ilvl_depth.max(style_level as usize)).unwrap_or(u8::MAX),
                        ),
                        start_value: if idx == 0 { list_start } else { None },
                        ..Default::default()
                    };
                    let props = apply_indent(props, &ind);
                    paragraphs.push(DocxParagraph {
                        style_id: Some("ListParagraph".to_string()),
                        properties: props,
                        section_properties: None,
                        runs,
                        ..Default::default()
                    });
                }
            }
            BlockElement::Table { rows, .. } => {
                let docx_rows: Vec<DocxTableRow> = rows
                    .iter()
                    .map(|row| DocxTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|cell| {
                                let text = extract_html_text(&cell.content);
                                DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        section_properties: None,
                                        runs: vec![DocxRun {
                                            text,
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
                                    }],
                                    column_span: cell.colspan,
                                    row_span: cell.rowspan,
                                    width: None,
                                    shading: None,
                                    ..Default::default()
                                }
                            })
                            .collect(),
                        height: None,
                        is_header: row.is_header,
                    })
                    .collect();
                tables.push(DocxTable {
                    rows: docx_rows,
                    properties: Default::default(),
                    ..Default::default()
                });
            }
            BlockElement::HorizontalRule => {
                // T-006: persist <hr> as a border-only paragraph (OO convention:
                // w:pBdr all four sides, no text). The docx->html reader maps
                // that shape back to <hr/> — roundtrip probe insertHR. (Before
                // this, saving injected a 24-char ── garbage run.)
                let side = DocxBorder {
                    style: "single".to_string(),
                    size: Some(8),
                    color: Some("auto".to_string()),
                    space: Some(1),
                };
                paragraphs.push(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties {
                        borders: Some(DocxParagraphBorders {
                            top: Some(side.clone()),
                            bottom: Some(side.clone()),
                            left: Some(side.clone()),
                            right: Some(side),
                        }),
                        ..Default::default()
                    },
                    section_properties: None,
                    runs: vec![],
                    ..Default::default()
                });
            }
            BlockElement::Pre { content, .. } => {
                for line in content.lines() {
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
            BlockElement::Div { elements, .. } => {
                let sub_doc = HtmlDocument {
                    doc_type: None,
                    html_attributes: vec![],
                    head: HtmlHead::default(),
                    body: HtmlBody {
                        elements: elements.clone(),
                    },
                };
                let sub = html_to_ooxml(&sub_doc);
                if let Some(body) = &sub.docx_body {
                    paragraphs.extend(body.paragraphs().into_iter().cloned());
                    tables.extend(body.tables().into_iter().cloned());
                }
            }
            BlockElement::Blockquote { elements, .. } => {
                // F-051: <blockquote> -> DOCX Quote style (Word convention),
                // so a save round trip keeps the quote distinct from body text.
                let sub_doc = HtmlDocument {
                    doc_type: None,
                    html_attributes: vec![],
                    head: HtmlHead::default(),
                    body: HtmlBody {
                        elements: elements.clone(),
                    },
                };
                let sub = html_to_ooxml(&sub_doc);
                if let Some(body) = &sub.docx_body {
                    for mut para in body.paragraphs().into_iter().cloned() {
                        para.style_id = Some("Quote".to_string());
                        paragraphs.push(para);
                    }
                    tables.extend(body.tables().into_iter().cloned());
                }
            }
            BlockElement::RawHtml { content, .. } => {
                if !content.trim().is_empty() {
                    paragraphs.push(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: content.trim().to_string(),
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
    }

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
            blocks: DocxBody::from_parts(paragraphs, tables).blocks,
            raw_sect_pr: None,
            header,
            footer,
            media,
            image_rels,
            hyperlink_rels: Vec::new(),
            comments,
            comment_anchors: Vec::new(),
            footnotes_raw: None,
            numbering: None,
            bookmarks: Vec::new(),
            sdt_wraps: Vec::new(),
            unmanaged_parts: Vec::new(),
            shapes: Vec::new(),
            charts: Vec::new(),
        }),
    }
}

/// Indices of the leading `<header>` and trailing `<footer>` furniture
/// elements (wo-html parses them as Div{class:"header"/"footer"}).
pub(crate) fn furniture_spans(elements: &[BlockElement]) -> (Option<usize>, Option<usize>) {
    let is_hf = |e: &BlockElement, want: &str| matches!(e, BlockElement::Div { class: Some(c), .. } if c == want);
    let start = elements.first().filter(|e| is_hf(e, "header")).map(|_| 0);
    let end = if elements.len() > start.map(|s| s + 1).unwrap_or(0) {
        elements
            .last()
            .filter(|e| is_hf(e, "footer"))
            .map(|_| elements.len() - 1)
    } else {
        None
    };
    (start, end)
}

/// Convert a furniture element's children into HeaderFooter blocks by
/// reusing the flow converter on a synthetic document holding just them.
pub(crate) fn elements_to_hf(element: &BlockElement) -> HeaderFooter {
    let inner: Vec<BlockElement> = match element {
        BlockElement::Div { elements, .. } => elements.clone(),
        _ => vec![element.clone()],
    };
    let tmp = HtmlDocument {
        doc_type: Some("html".into()),
        html_attributes: Vec::new(),
        head: HtmlHead::default(),
        body: HtmlBody { elements: inner },
    };
    let doc = html_to_ooxml(&tmp);
    let body = doc.docx_body.unwrap_or_default();
    HeaderFooter {
        blocks: body.blocks,
        style_id: None,
    }
}

/// Convert HTML inline elements to DOCX runs.
/// Decode a `data:image/...;base64,` URL into (bytes, file extension).
/// Returns None for non-base64 or non-image payloads.
pub(crate) fn decode_data_image(src: &str) -> Option<(Vec<u8>, &'static str)> {
    let rest = src.strip_prefix("data:")?;
    let (meta, b64) = rest.split_once(',')?;
    if !meta.to_ascii_lowercase().contains("base64") {
        return None;
    }
    let mime = meta.split(';').next()?.to_ascii_lowercase();
    let ext = match mime.as_str() {
        "image/jpeg" => "jpeg",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        "image/png" => "png",
        _ => return None,
    };
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .ok()
        .map(|bytes| (bytes, ext))
}

/// Natural (width, height) in pixels for PNG and JPEG; None otherwise.
pub(crate) fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG: 8-byte signature, IHDR at offset 16 (big-endian w/h at 16..24).
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w.max(1), h.max(1)));
    }
    // JPEG: scan markers for a SOF0..SOF15 frame header.
    if bytes.len() > 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2;
        while i + 9 <= bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker) {
                let h = u16::from_be_bytes(bytes[i + 5..i + 7].try_into().ok()?) as u32;
                let w = u16::from_be_bytes(bytes[i + 7..i + 9].try_into().ok()?) as u32;
                return Some((w.max(1), h.max(1)));
            }
            let seg_len = u16::from_be_bytes(bytes.get(i + 2..i + 4)?.try_into().ok()?) as usize;
            i += 2 + seg_len;
        }
    }
    None
}

/// F-040: convert HTML paragraph border (CSS) to OOXML border.
/// CSS `1pt solid #000000` -> w:sz=8 (eighths of a point), w:val=single.
/// LEDGER2: span style CSS -> run property fields. Maps font-family,
/// font-size (pt/px), color (#hex/named), background-color (highlight) and
/// vertical-align (super/sub). Anything else is ignored — the style string
/// is never a parser error source.
/// (font-family, font-size, color, highlight, vertical-align)
pub(crate) type CssRunProps = (
    Option<String>,
    Option<u32>,
    Option<String>,
    Option<String>,
    Option<VerticalAlignment>,
);
pub(crate) fn css_to_run_props(style: &Option<String>) -> CssRunProps {
    let mut font = None;
    let mut size: Option<u32> = None;
    let mut color = None;
    let mut highlight = None;
    let mut vert = None;
    let Some(css) = style else {
        return (font, size, color, highlight, vert);
    };
    for decl in css.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        let prop = prop.trim().to_ascii_lowercase();
        let val = val.trim();
        if val.is_empty() {
            continue;
        }
        match prop.as_str() {
            "font-family" => {
                font = Some(
                    val.split(',')
                        .next()
                        .unwrap_or(val)
                        .trim_matches('"')
                        .to_string(),
                )
            }
            "font-size" => {
                // half-points: pt*2, px*1.5
                if let Some(pt) = val
                    .strip_suffix("pt")
                    .and_then(|n| n.trim().parse::<f64>().ok())
                {
                    size = Some((pt * 2.0).round() as u32);
                } else if let Some(px) = val
                    .strip_suffix("px")
                    .and_then(|n| n.trim().parse::<f64>().ok())
                {
                    size = Some((px * 1.5).round() as u32);
                }
            }
            "color" => {
                let v = val.strip_prefix('#').unwrap_or(val);
                if v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit()) {
                    color = Some(v.to_ascii_uppercase());
                }
            }
            "background-color" => highlight = Some(val.to_string()),
            "vertical-align" => {
                vert = match val {
                    "super" | "superscript" | "top" | "text-top" => {
                        Some(VerticalAlignment::Superscript)
                    }
                    "sub" | "subscript" | "bottom" | "text-bottom" => {
                        Some(VerticalAlignment::Subscript)
                    }
                    _ => None,
                };
            }
            _ => {}
        }
    }
    (font, size, color, highlight, vert)
}

pub(crate) fn html_border_to_docx(b: &ParagraphBorder) -> DocxBorder {
    // CSS border-width "1pt" -> OOXML w:sz in eighths of a point
    let size = b
        .width
        .trim()
        .trim_end_matches("pt")
        .parse::<u32>()
        .ok()
        .map(|n| n * 8);
    // CSS border-style "solid" -> OOXML "single"; others pass through
    let style = match b.style.as_str() {
        "solid" => "single",
        s => s,
    };
    DocxBorder {
        style: style.to_string(),
        size,
        color: Some(b.color.clone()),
        space: None,
    }
}

/// F-040: convert OOXML paragraph border to HTML (CSS).
/// w:sz=8 (eighths of a point) -> CSS "1pt"; w:val=single -> "solid".
pub(crate) fn docx_border_to_html(b: &DocxBorder) -> ParagraphBorder {
    let width = format!("{}pt", b.size.unwrap_or(8) / 8);
    let style = match b.style.as_str() {
        "single" => "solid",
        s => s,
    };
    ParagraphBorder {
        width,
        style: style.to_string(),
        color: b.color.clone().unwrap_or_else(|| "#000000".to_string()),
    }
}

/// C2-2: list indent carried in <ol>/<ul> inline style, split into
/// w:ind fields (twips; 1px @96dpi = 15 twips).
pub(crate) struct ListInd {
    left: Option<i32>,
    first: Option<i32>,
    hanging: Option<i32>,
}

/// X13-REGRESS (indent leg): the odt->html flatten spells a level>0 list
/// group's depth as the C2-2 margin-left scale — EXACTLY
/// `margin-left: {30 * level}px` (odf_content_to_html_blocks). Recover that
/// one spelling as the list level so a level>0 list crosses the html hop as
/// w:ilvl and not merely as an indent: the roundtrip walk's indent probe
/// pins the LEVEL in the fresh editor model (`"ilvl":1`), which no w:ind can
/// express. A margin-left that is not the writer's scale (a foreign
/// html indent, C2-2's own 75px case) stays a plain indent — level 0.
pub(crate) fn list_level_from_margin_style(style: Option<&str>) -> u32 {
    let Some(style) = style else {
        return 0;
    };
    for decl in style.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        if prop.trim() != "margin-left" {
            continue;
        }
        let Ok(px) = val.trim().trim_end_matches("px").trim().parse::<i32>() else {
            return 0;
        };
        if px <= 0 || px % 30 != 0 {
            return 0;
        }
        return ((px / 30) as u32).min(8);
    }
    0
}

pub(crate) fn list_style_to_ind(style: Option<&str>) -> ListInd {
    let mut ind = ListInd {
        left: None,
        first: None,
        hanging: None,
    };
    let Some(style) = style else {
        return ind;
    };
    let px_of = |v: &str| -> Option<i32> {
        let n = v.trim().trim_end_matches("px").trim().parse::<f32>().ok()?;
        Some((n * 15.0).round() as i32)
    };
    for decl in style.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        match prop.trim() {
            "margin-left" => ind.left = px_of(val),
            "text-indent" => {
                if let Some(tw) = px_of(val) {
                    if tw >= 0 {
                        ind.first = Some(tw);
                    } else {
                        ind.hanging = Some(-tw);
                    }
                }
            }
            _ => {}
        }
    }
    ind
}

pub(crate) fn apply_indent(
    mut props: DocxParagraphProperties,
    ind: &ListInd,
) -> DocxParagraphProperties {
    if let Some(l) = ind.left {
        props.indent_left = Some(l);
    }
    if let Some(f) = ind.first {
        props.indent_first_line = Some(f);
    }
    if let Some(h) = ind.hanging {
        props.indent_hanging = Some(h);
    }
    props
}

// C2-2b: css list-style-type <-> numId registry (kept in sync with
// wo-ooxml build_numbering_xml): 1 disc/•, 2 decimal, 3 lower-alpha,
// 4 lower-roman, 5 upper-alpha, 6 upper-roman, 7 circle, 8 square.
pub(crate) fn css_list_style_type(style: Option<&str>) -> Option<String> {
    let style = style?;
    for decl in style.split(';') {
        let (prop, val) = decl.split_once(':')?;
        if prop.trim().eq_ignore_ascii_case("list-style-type") {
            return Some(val.trim().to_ascii_lowercase());
        }
    }
    None
}

pub(crate) fn num_id_for_css(style: Option<&str>, default_ordered: bool) -> u32 {
    let css = css_list_style_type(style).unwrap_or_else(|| {
        if default_ordered {
            "decimal".to_string()
        } else {
            "disc".to_string()
        }
    });
    match css.as_str() {
        "disc" => 1,
        "circle" => 7,
        "square" => 8,
        "decimal" => 2,
        "lower-alpha" | "lower-latin" => 3,
        "lower-roman" => 4,
        "upper-alpha" | "upper-latin" => 5,
        "upper-roman" => 6,
        _ => {
            if default_ordered {
                2
            } else {
                1
            }
        }
    }
}

/// Reverse: known numId -> css list-style-type (+ whether it renders as an
/// ordered list). Unknown ids fall back to the old style-name heuristic.
pub(crate) fn css_for_num_id(num_id: Option<u32>) -> Option<(&'static str, bool)> {
    match num_id {
        Some(1) => Some(("disc", false)),
        Some(2) => Some(("decimal", true)),
        Some(3) => Some(("lower-alpha", true)),
        Some(4) => Some(("lower-roman", true)),
        Some(5) => Some(("upper-alpha", true)),
        Some(6) => Some(("upper-roman", true)),
        Some(7) => Some(("circle", false)),
        Some(8) => Some(("square", false)),
        _ => None,
    }
}

/// P2-05: a foreign numbering definition's `w:numFmt` (typed DocxNumLevel)
/// -> css list-style-type + ordered flag, so numIds outside the fixed
/// 1..8 registry still render as the right list kind/style. `None` means
/// "unknown format — let the registry/heuristic decide". Bullet formats
/// pick the css marker from the lvlText glyph where it is one of ours.
pub(crate) fn css_for_num_fmt(
    num_fmt: Option<&str>,
    lvl_text: Option<&str>,
) -> Option<(Option<&'static str>, bool)> {
    match num_fmt? {
        "bullet" => {
            let css = match lvl_text {
                Some("\u{25E6}") => "circle",
                Some("\u{25AA}") => "square",
                _ => "disc",
            };
            Some((Some(css), false))
        }
        "none" => Some((Some("none"), false)),
        "decimal" => Some((Some("decimal"), true)),
        "lowerLetter" => Some((Some("lower-alpha"), true)),
        "upperLetter" => Some((Some("upper-alpha"), true)),
        "lowerRoman" => Some((Some("lower-roman"), true)),
        "upperRoman" => Some((Some("upper-roman"), true)),
        // Counting formats without a css equivalent still order the list.
        "ordinal"
        | "cardinalText"
        | "ordinalText"
        | "hex"
        | "chicago"
        | "decimalZero"
        | "decimalEnclosedCircle"
        | "decimalEnclosedFullstop"
        | "decimalEnclosedParen"
        | "arabicFullStop"
        | "aiueo"
        | "iroha"
        | "koreanDigital"
        | "japaneseCounting" => Some((None, true)),
        _ => None,
    }
}

/// C2-2b: fold a known w:numFmt (via css list-style-type) into the list's
/// inline style attr alongside any indent declarations.
pub(crate) fn merge_list_style(base: Option<String>, style_type: Option<&str>) -> Option<String> {
    let Some(css) = style_type else {
        return base;
    };
    let mut parts = Vec::new();
    parts.push(format!("list-style-type:{}", css));
    if let Some(b) = base {
        parts.push(b);
    }
    Some(parts.join(";"))
}

/// C2-2 reverse: w:ind left/hanging/firstLine -> <ol>/<ul> inline style.
pub(crate) fn list_ind_to_style(props: &DocxParagraphProperties) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(l) = props.indent_left {
        parts.push(format!(
            "margin-left:{}px",
            (l as f32 / 15.0).round() as i32
        ));
    }
    if let Some(f) = props.indent_first_line {
        parts.push(format!(
            "text-indent:{}px",
            (f as f32 / 15.0).round() as i32
        ));
    }
    if let Some(h) = props.indent_hanging {
        parts.push(format!(
            "text-indent:-{}px",
            (h as f32 / 15.0).round() as i32
        ));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(";"))
    }
}

pub(crate) fn html_inlines_to_docx_runs(
    inlines: &[InlineElement],
    media: &mut Vec<MediaPart>,
    image_rels: &mut Vec<Relationship>,
    comments: &mut Vec<Comment>,
) -> Vec<DocxRun> {
    let mut runs = Vec::new();
    for inline in inlines {
        match inline {
            // RES1: DOCX (wo-ooxml) has no structured document tag
            // (SDT) support — emit the inner runs plainly; the
            // content-control chrome is dropped but the text survives.
            InlineElement::ContentControl { content, .. } => {
                runs.extend(html_inlines_to_docx_runs(
                    content, media, image_rels, comments,
                ));
            }
            // F-102: a comment thread fences its content between a
            // commentRangeStart and a commentRangeEnd+reference pair and
            // registers the entry (plus replies) in the comments part.
            InlineElement::Comment {
                content,
                author,
                comment,
                id,
                resolved,
                replies,
            } => {
                let cid = match id {
                    Some(existing) => existing.clone(),
                    None => (comments.len() + 1).to_string(),
                };
                comments.push(Comment {
                    id: cid.clone(),
                    author: author.clone(),
                    date: String::new(),
                    text: comment.clone(),
                    resolved: *resolved,
                    parent_id: None,
                });
                for (n, reply) in replies.iter().enumerate() {
                    comments.push(Comment {
                        id: format!("{cid}r{n}"),
                        author: reply.author.clone(),
                        date: String::new(),
                        text: reply.text.clone(),
                        resolved: false,
                        parent_id: Some(cid.clone()),
                    });
                }
                runs.push(DocxRun {
                    comment_anchor: Some(CommentAnchor::Start(cid.clone())),
                    ..DocxRun::default()
                });
                runs.extend(html_inlines_to_docx_runs(
                    content, media, image_rels, comments,
                ));
                runs.push(DocxRun {
                    comment_anchor: Some(CommentAnchor::End(cid)),
                    ..DocxRun::default()
                });
            }
            InlineElement::Image {
                src,
                alt,
                width,
                height,
                ..
            } => {
                // Embedded data-URL images become real word/media parts + a
                // run drawing, so a save round-trip preserves the picture.
                if let Some((bytes, ext)) = decode_data_image(src) {
                    let n = media.len() + 1;
                    let rid = format!("rIdImg{n}");
                    let name = format!("word/media/image{n}.{ext}");
                    // Explicit width/height (from a previously saved docx's
                    // wp:extent) win over the image's native pixels so a
                    // scaled picture stays scaled through the round trip.
                    let (native_w, native_h) = image_dimensions(&bytes).unwrap_or((480, 320));
                    let w_px = width.unwrap_or(native_w);
                    let h_px = height.unwrap_or(native_h);
                    let (cx, cy) = (w_px * 9525, h_px * 9525); // EMU @96dpi
                    let drawing = format!(
                        r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{n}" name="Image{n}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{n}" name="Image{n}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#
                    );
                    media.push(MediaPart {
                        name: name.clone(),
                        bytes,
                    });
                    image_rels.push(Relationship {
                        id: rid,
                        rel_type:
                            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
                                .into(),
                        target: name
                            .trim_start_matches("word/")
                            .to_string(),
                        target_mode: None,
                    });
                    runs.push(DocxRun {
                        drawing: Some(drawing),
                        ..Default::default()
                    });
                } else if let Some(alt) = alt {
                    // Non-data image (external URL): honest degradation to
                    // alt text rather than a silent drop.
                    runs.push(DocxRun {
                        text: format!("[{}]", alt.trim()),
                        italic: true,
                        ..Default::default()
                    });
                }
            }
            // Page-number field: emits no text run — the paragraph arm
            // turns it into a verbatim w:fldSimple PAGE so the docx carries
            // a real page field (insert-page-number round-trip probe).
            InlineElement::Field { .. } => {}
            InlineElement::Text { text, style } => {
                if !text.is_empty() {
                    // LEDGER2: span style CSS -> run properties so
                    // font/size/color/highlight survive html -> docx.
                    let (font, font_size, color, highlight, vert) = css_to_run_props(style);
                    runs.push(DocxRun {
                        text: text.clone(),
                        bold: false,
                        italic: false,
                        underline: None,
                        strikethrough: false,
                        double_strikethrough: false,
                        font,
                        font_size,
                        font_size_cs: None,
                        color,
                        highlight,
                        vertical_alignment: vert,
                        small_caps: false,
                        all_caps: false,
                        ..Default::default()
                    });
                }
            }
            InlineElement::Bold { content } => {
                // LEDGER2: recurse so nested styled spans keep their
                // font/size/color/highlight props (old code flattened via
                // extract_html_text and lost them).
                for mut r in html_inlines_to_docx_runs(content, media, image_rels, comments) {
                    r.bold = true;
                    runs.push(r);
                }
            }
            InlineElement::Italic { content } => {
                for mut r in html_inlines_to_docx_runs(content, media, image_rels, comments) {
                    r.italic = true;
                    runs.push(r);
                }
            }
            InlineElement::Underline { content } => {
                for mut r in html_inlines_to_docx_runs(content, media, image_rels, comments) {
                    r.underline = Some(UnderlineType::Single);
                    runs.push(r);
                }
            }
            InlineElement::Strikethrough { content } => {
                for mut r in html_inlines_to_docx_runs(content, media, image_rels, comments) {
                    r.strikethrough = true;
                    runs.push(r);
                }
            }
            InlineElement::Link { content, href, .. } => {
                let mut inner = html_inlines_to_docx_runs(content, media, image_rels, comments);
                if !inner.is_empty() {
                    match href.strip_prefix('#') {
                        // P2-06: fragment link — internal w:hyperlink
                        // w:anchor targeting a bookmark; no relationship.
                        Some(anchor) if !anchor.is_empty() => {
                            for r in &mut inner {
                                r.hyperlink_anchor = Some(anchor.to_string());
                            }
                            runs.extend(inner);
                        }
                        // LEDGER2: real hyperlink — one relationship, runs
                        // tagged with hyperlink_rid; the serializer regroups
                        // consecutive tagged runs into a single
                        // <w:hyperlink> wrapper.
                        _ => {
                            let rid = format!("rIdLnk{}", image_rels.len() + 1);
                            image_rels.push(Relationship {
                                id: rid.clone(),
                                rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink".to_string(),
                                target: href.clone(),
                                target_mode: Some("External".to_string()),
                            });
                            for r in &mut inner {
                                r.hyperlink_rid = Some(rid.clone());
                            }
                            runs.extend(inner);
                        }
                    }
                }
            }
            InlineElement::Code { content } => {
                if !content.is_empty() {
                    runs.push(DocxRun {
                        text: content.clone(),
                        bold: false,
                        italic: false,
                        underline: None,
                        strikethrough: false,
                        double_strikethrough: false,
                        font: Some("Courier New".to_string()),
                        font_size: None,
                        font_size_cs: None,
                        color: None,
                        highlight: None,
                        vertical_alignment: None,
                        small_caps: false,
                        all_caps: false,
                        ..Default::default()
                    });
                }
            }
            InlineElement::LineBreak => {
                if let Some(last) = runs.last_mut() {
                    last.text.push('\n');
                }
            }
            InlineElement::Superscript { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    runs.push(DocxRun {
                        text,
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
                        vertical_alignment: Some(VerticalAlignment::Superscript),
                        small_caps: false,
                        all_caps: false,
                        ..Default::default()
                    });
                }
            }
            InlineElement::Subscript { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    runs.push(DocxRun {
                        text,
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
                        vertical_alignment: Some(wo_ooxml::model::VerticalAlignment::Subscript),
                        small_caps: false,
                        all_caps: false,
                        ..Default::default()
                    });
                }
            }
        }
    }
    runs
}

/// Convert a TXT document to an ODF ODT document.
pub(crate) fn txt_to_odf(txt_doc: &TxtDocument) -> OdfDocument {
    let content: Vec<OdfTextContent> = txt_doc
        .lines
        .iter()
        .map(|line| {
            OdfTextContent::Paragraph(TextParagraph {
                text: line.clone(),
                style_name: None,
                spans: vec![],
            })
        })
        .collect();

    OdfDocument {
        doc_type: OdfType::Text,
        version: "1.2".to_string(),
        metadata: OdfMetadata::default(),
        content: OdfContent::Text {
            content,
            page_layouts: vec![],
            sections: vec![],
        },
        manifest: vec![],
        fonts: vec![],
        styles: vec![],
        automatic_cell_styles: vec![],
    }
}

/// Convert an HTML document to an ODF ODT document.
pub(crate) fn html_to_odf(html_doc: &HtmlDocument) -> OdfDocument {
    let content = html_blocks_to_odf_content(&html_doc.body.elements);

    OdfDocument {
        doc_type: OdfType::Text,
        version: "1.2".to_string(),
        metadata: OdfMetadata::default(),
        content: OdfContent::Text {
            content,
            page_layouts: vec![],
            sections: vec![],
        },
        manifest: vec![],
        fonts: vec![],
        styles: vec![],
        automatic_cell_styles: vec![],
    }
}

/// Convert HTML block elements to ODF text content.
pub(crate) fn html_blocks_to_odf_content(elements: &[BlockElement]) -> Vec<OdfTextContent> {
    let mut result = Vec::new();
    for element in elements {
        match element {
            BlockElement::Heading { level, content, .. } => {
                let text = extract_html_text(content);
                // Styled inlines inside a heading ride along as spans — a
                // bold run in an H2 must not flatten to plain text.
                let spans = html_inlines_to_odf_spans(content);
                result.push(OdfTextContent::Heading(TextHeading {
                    text,
                    level: *level as u32,
                    style_name: None,
                    spans,
                }));
            }
            BlockElement::Paragraph { content, .. } => {
                let text = extract_html_text(content);
                let spans = html_inlines_to_odf_spans(content);
                result.push(OdfTextContent::Paragraph(TextParagraph {
                    text,
                    style_name: None,
                    spans,
                }));
            }
            BlockElement::UnorderedList { items, .. } => {
                let list_items: Vec<OdfListItem> = items
                    .iter()
                    .map(|item| OdfListItem {
                        content: item
                            .content
                            .iter()
                            .map(|inline| {
                                OdfTextContent::Paragraph(TextParagraph {
                                    text: extract_html_text(std::slice::from_ref(inline)),
                                    style_name: None,
                                    spans: vec![],
                                })
                            })
                            .collect(),
                        nesting_level: 0,
                    })
                    .collect();
                result.push(OdfTextContent::List(OdfList {
                    list_style_name: None,
                    items: list_items,
                    list_type: OdfListType::Unordered,
                    continue_numbering: false,
                    start_value: None,
                }));
            }
            BlockElement::OrderedList { items, .. } => {
                let list_items: Vec<OdfListItem> = items
                    .iter()
                    .map(|item| OdfListItem {
                        content: item
                            .content
                            .iter()
                            .map(|inline| {
                                OdfTextContent::Paragraph(TextParagraph {
                                    text: extract_html_text(std::slice::from_ref(inline)),
                                    style_name: None,
                                    spans: vec![],
                                })
                            })
                            .collect(),
                        nesting_level: 0,
                    })
                    .collect();
                result.push(OdfTextContent::List(OdfList {
                    list_style_name: None,
                    items: list_items,
                    list_type: OdfListType::Ordered,
                    continue_numbering: false,
                    start_value: None,
                }));
            }
            BlockElement::Table { rows, .. } => {
                let odf_rows: Vec<OdfTableRow> = rows
                    .iter()
                    .map(|row| OdfTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|cell| OdfTableCell {
                                text: extract_html_text(&cell.content),
                                row_span: cell.rowspan,
                                col_span: cell.colspan,
                                cell_type: CellType::String,
                                value: None,
                            })
                            .collect(),
                    })
                    .collect();
                let num_columns = rows.first().map(|r| r.cells.len()).unwrap_or(0);
                result.push(OdfTextContent::Table(OdfTable {
                    name: None,
                    rows: odf_rows,
                    num_columns,
                }));
            }
            BlockElement::HorizontalRule => {
                result.push(OdfTextContent::Paragraph(TextParagraph {
                    text: "\u{2500}".repeat(24),
                    style_name: None,
                    spans: vec![],
                }));
            }
            BlockElement::Pre { content, .. } => {
                for line in content.lines() {
                    result.push(OdfTextContent::Paragraph(TextParagraph {
                        text: line.to_string(),
                        style_name: None,
                        spans: vec![],
                    }));
                }
            }
            BlockElement::Div { elements, .. } | BlockElement::Blockquote { elements, .. } => {
                result.extend(html_blocks_to_odf_content(elements));
            }
            BlockElement::RawHtml { content, .. } => {
                if !content.trim().is_empty() {
                    result.push(OdfTextContent::Paragraph(TextParagraph {
                        text: content.trim().to_string(),
                        style_name: None,
                        spans: vec![],
                    }));
                }
            }
        }
    }
    result
}

/// Convert HTML inline elements to ODF text spans.
pub(crate) fn html_inlines_to_odf_spans(inlines: &[InlineElement]) -> Vec<TextSpan> {
    let mut spans = Vec::new();
    for inline in inlines {
        match inline {
            // RES1: ODF span list has no content-control model —
            // degrade to the visible spans, mirroring the comment channel.
            InlineElement::ContentControl { content, .. } => {
                spans.extend(html_inlines_to_odf_spans(content));
            }
            // F-102: ODF span list has no comment model here — degrade to
            // the visible text (ODT comment wiring is a named register gap).
            InlineElement::Comment { content, .. } => {
                spans.extend(html_inlines_to_odf_spans(content));
            }
            InlineElement::Text { text, .. } => {
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text: text.clone(),
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Bold { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text,
                        style_name: None,
                        bold: true,
                        italic: false,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Italic { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text,
                        style_name: None,
                        bold: false,
                        italic: true,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Underline { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text,
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: true,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Strikethrough { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text,
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: true,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Link { content, href, .. } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text: format!("{} ({})", text, href),
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: true,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Code { content } => {
                if !content.is_empty() {
                    spans.push(TextSpan {
                        text: content.clone(),
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Image { alt, .. } => {
                if let Some(alt_text) = alt {
                    if !alt_text.is_empty() {
                        spans.push(TextSpan {
                            text: alt_text.clone(),
                            style_name: None,
                            bold: false,
                            italic: false,
                            underline: false,
                            strike: false,
                            font: None,
                            color: None,
                            field: None,

                            marker: None,
                            math: None,
                        });
                    }
                }
            }
            InlineElement::LineBreak => {
                if let Some(last) = spans.last_mut() {
                    last.text.push('\n');
                }
            }
            InlineElement::Superscript { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text,
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Subscript { content } => {
                let text = extract_html_text(content);
                if !text.is_empty() {
                    spans.push(TextSpan {
                        text,
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,

                        marker: None,
                        math: None,
                    });
                }
            }
            InlineElement::Field { .. } => {}
        }
    }
    spans
}

// ── OOXML (DOCX) "from" helpers ─────────────────────────────────────

/// Extract plain text from DOCX runs.
pub(crate) fn extract_docx_run_text(runs: &[DocxRun]) -> String {
    let mut result = String::new();
    for run in runs {
        for ch in run.text.chars() {
            if ch == '\x0C' {
                // form feed → paragraph break
                result.push('\n');
            } else {
                result.push(ch);
            }
        }
    }
    result
}

/// Convert an OOXML document body to plain text lines.
pub(crate) fn docx_body_to_text_lines(doc: &OoxmlDocument) -> Vec<String> {
    let mut lines = Vec::new();

    let body = match &doc.docx_body {
        Some(b) => b,
        None => return lines,
    };

    for para in body.paragraphs() {
        let text = extract_docx_run_text(&para.runs);
        // A paragraph may contain newlines (from <w:br/>), split those
        for part in text.split('\n') {
            lines.push(part.to_string());
        }
    }

    for table in body.tables() {
        for row in &table.rows {
            let cells: Vec<String> = row
                .cells
                .iter()
                .map(|c| {
                    c.paragraphs
                        .iter()
                        .map(|p| extract_docx_run_text(&p.runs))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            lines.push(cells.join("\t"));
        }
    }

    lines
}

/// Convert DOCX runs to HTML inline elements.
/// Resolve a run's image rId to a data-URI src through the body's image rels
/// + media parts (targets are relative to word/, e.g. "media/image1.png").
pub(crate) fn docx_image_src(body: &DocxBody, rid: &str) -> Option<String> {
    let target = body
        .image_rels
        .iter()
        .find(|r| r.id == rid)?
        .target
        .trim_start_matches('/')
        .trim_start_matches("word/")
        .to_string();
    let part = body
        .media
        .iter()
        .find(|m| m.name == format!("word/{target}") || m.name.ends_with(&target))?;
    let ext = part.name.rsplit('.').next().unwrap_or("png");
    let mime = match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => "image/png",
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&part.bytes);
    Some(format!("data:{mime};base64,{b64}"))
}

pub(crate) fn docx_runs_to_html_inlines(body: &DocxBody, runs: &[DocxRun]) -> Vec<InlineElement> {
    let mut result = Vec::new();
    // F-102: reconstruct comment spans. Between a Start(id) marker and its
    // End(id) marker the emitted inlines are wrapped in an
    // InlineElement::Comment whose thread metadata comes from body.comments
    // (top entry) + child entries with parent_id == id (replies).
    let mut open_comment: Option<String> = None;
    let mut comment_buffer: Vec<InlineElement> = Vec::new();
    // LEDGER2: hyperlink grouping state (see close_link below).
    let mut link_open: Option<String> = None;
    let mut link_buffer: Vec<InlineElement> = Vec::new();
    for run in runs {
        match &run.comment_anchor {
            Some(CommentAnchor::Start(id)) => {
                open_comment = Some(id.clone());
                comment_buffer.clear();
                continue;
            }
            Some(CommentAnchor::End(id)) => {
                if open_comment.as_deref() == Some(id.as_str()) {
                    let author = body
                        .comments
                        .iter()
                        .find(|c| c.id == *id)
                        .map(|c| c.author.clone())
                        .unwrap_or_default();
                    let text = body
                        .comments
                        .iter()
                        .find(|c| c.id == *id)
                        .map(|c| c.text.clone())
                        .unwrap_or_default();
                    let resolved = body
                        .comments
                        .iter()
                        .find(|c| c.id == *id)
                        .map(|c| c.resolved)
                        .unwrap_or(false);
                    let replies: Vec<wo_html::model::CommentReply> = body
                        .comments
                        .iter()
                        .filter(|c| c.parent_id.as_deref() == Some(id.as_str()))
                        .map(|c| wo_html::model::CommentReply {
                            author: c.author.clone(),
                            text: c.text.clone(),
                        })
                        .collect();
                    let content = std::mem::take(&mut comment_buffer);
                    result.push(InlineElement::Comment {
                        content,
                        author,
                        comment: text,
                        id: Some(id.clone()),
                        resolved,
                        replies,
                    });
                }
                open_comment = None;
                continue;
            }
            Some(CommentAnchor::Reference(_)) | None => {}
        }
        // Inline image runs carry no text — emit before the empty-text skip.
        if let Some(rid) = &run.image_rid {
            if let Some(src) = docx_image_src(body, rid) {
                // wp:extent (EMU) -> CSS px so scaled images keep their size.
                let width = run
                    .image_width_emu
                    .map(|e| e / wo_common::units::EMU_PER_PX as u32);
                let height = run
                    .image_height_emu
                    .map(|e| e / wo_common::units::EMU_PER_PX as u32);
                result.push(InlineElement::Image {
                    src,
                    alt: None,
                    title: None,
                    width,
                    height,
                });
                continue;
            }
        }
        let text = run.text.clone();
        if text.is_empty() {
            continue;
        }

        // LEDGER2 true gaps: run styling (font/size/color/highlight) and
        // vertAlign survive the round trip — style rides the span style
        // channel, sup/sub via the dedicated InlineElement wrappers.
        let mut style_parts: Vec<String> = Vec::new();
        if let Some(f) = &run.font {
            style_parts.push(format!("font-family: {}", f));
        }
        if let Some(sz) = run.font_size {
            style_parts.push(format!("font-size: {}pt", sz / 2));
        }
        if let Some(c) = &run.color {
            style_parts.push(format!("color: #{}", c));
        }
        if let Some(h) = &run.highlight {
            style_parts.push(format!("background-color: {}", h));
        }
        let style = if style_parts.is_empty() {
            None
        } else {
            Some(style_parts.join("; "))
        };
        let styled = || InlineElement::Text {
            text: text.clone(),
            style: style.clone(),
        };

        let element: InlineElement = if run.bold && run.italic {
            InlineElement::Bold {
                content: vec![InlineElement::Italic {
                    content: vec![styled()],
                }],
            }
        } else if run.bold {
            InlineElement::Bold {
                content: vec![styled()],
            }
        } else if run.italic {
            InlineElement::Italic {
                content: vec![styled()],
            }
        } else if run.strikethrough {
            InlineElement::Strikethrough {
                content: vec![styled()],
            }
        } else if run.underline.is_some() {
            InlineElement::Underline {
                content: vec![styled()],
            }
        } else {
            styled()
        };
        let element = match run.vertical_alignment {
            Some(VerticalAlignment::Superscript) => InlineElement::Superscript {
                content: vec![element],
            },
            Some(VerticalAlignment::Subscript) => InlineElement::Subscript {
                content: vec![element],
            },
            _ => element,
        };

        // LEDGER2: runs tagged with a hyperlink r:id group into one
        // InlineElement::Link (href resolved through body.hyperlink_rels).
        // P2-06: runs tagged with a w:anchor (internal bookmark link) group
        // the same way, keyed on "#name" — no relationship involved.
        let link_key = run
            .hyperlink_rid
            .clone()
            .or_else(|| run.hyperlink_anchor.as_ref().map(|a| format!("#{}", a)));
        if let Some(key) = link_key {
            match link_open.as_deref() {
                Some(open) if open == key => link_buffer.push(element),
                Some(_) | None => {
                    close_link(&mut link_open, &mut link_buffer, &mut result, body);
                    link_open = Some(key);
                    link_buffer = vec![element];
                }
            }
        } else {
            close_link(&mut link_open, &mut link_buffer, &mut result, body);
            if open_comment.is_some() {
                comment_buffer.push(element);
            } else {
                result.push(element);
            }
        }
    }
    close_link(&mut link_open, &mut link_buffer, &mut result, body);
    result
}

/// Flush an open hyperlink group into `result` as an InlineElement::Link.
pub(crate) fn close_link(
    link_open: &mut Option<String>,
    link_buffer: &mut Vec<InlineElement>,
    result: &mut Vec<InlineElement>,
    body: &DocxBody,
) {
    if let Some(rid) = link_open.take() {
        // P2-06: "#name" keys are internal bookmark links — the href IS the
        // fragment; r:id keys resolve through body.hyperlink_rels.
        let href = match rid.strip_prefix('#') {
            Some(anchor) => format!("#{}", anchor),
            None => body
                .hyperlink_rels
                .iter()
                .find(|r| r.id == rid)
                .map(|r| r.target.clone())
                .unwrap_or_default(),
        };
        if !link_buffer.is_empty() {
            let content = std::mem::take(link_buffer);
            result.push(InlineElement::Link {
                href,
                title: None,
                content,
            });
        }
    }
}

/// Convert an OOXML document body to HTML block elements.
pub(crate) fn docx_body_to_html_blocks(doc: &OoxmlDocument) -> Vec<BlockElement> {
    let mut result = Vec::new();

    let body = match &doc.docx_body {
        Some(b) => b,
        None => return result,
    };

    for para in body.paragraphs() {
        // LEDGER2: list paragraphs (numPr) group into consecutive <ul>/<ol>
        // blocks — numbered when the style says ListNumber, else bulleted.
        if para.properties.num_id.is_some() {
            // P2-05: resolve numId through the typed numbering part first —
            // a foreign document carries its own abstractNum/numFmt
            // definitions (lowerLetter, upperRoman, ordinal, ...), which the
            // fixed numId 1..8 registry below cannot know about.
            let ilvl = para.properties.ilvl.unwrap_or(0) as u32;
            let numbering_match = doc
                .docx_body
                .as_ref()
                .and_then(|b| b.numbering.as_ref())
                .and_then(|n| n.level_for(para.properties.num_id.unwrap_or(0), ilvl))
                .and_then(|lvl| css_for_num_fmt(lvl.num_fmt.as_deref(), lvl.lvl_text.as_deref()));
            // Known numIds (1..8) keep their css list-style-type + ordered
            // flag; hand-authored docx falls back to the ListNumber style
            // heuristic (pre C2-2b convention).
            let (style_type, known_ordered) = match numbering_match {
                Some((css, ord)) => (css, Some(ord)),
                None => match css_for_num_id(para.properties.num_id) {
                    Some((css, ord)) => (Some(css), Some(ord)),
                    None => (None, None),
                },
            };
            let ordered = known_ordered.unwrap_or_else(|| {
                para.style_id
                    .as_deref()
                    .map(|s| s.contains("ListNumber"))
                    .unwrap_or(false)
            });
            // Don't restate the browser/Word default (decimal for ordered,
            // disc for unordered) — canonical output stays style-free.
            let style_type = match (style_type, known_ordered) {
                (Some("decimal"), Some(true)) => None,
                (Some("disc"), Some(false)) => None,
                (Some(css), _) => Some(css),
                (None, _) => None,
            };
            let ilvl = ilvl as usize;
            let mut inlines = docx_runs_to_html_inlines(body, &para.runs);
            if ilvl > 0 {
                // ILVL-NESTING: the wo-html AST models <li> content as inline
                // runs only, so the nesting depth cannot ride the list blocks
                // themselves. Prefix items deeper than level 0 with a
                // private-use depth sentinel (one U+E000 per level); the
                // docx->html emitter (nest_list_markup) turns the flat
                // serialized list into real nested <ol>/<ul> markup and
                // strips the sentinels. Flat projections (ilvl 0 only) never
                // carry the sentinel and stay byte-identical.
                inlines.insert(
                    0,
                    InlineElement::Text {
                        text: ilvl_marks(ilvl),
                        style: None,
                    },
                );
            }
            let item = ListItem { content: inlines };
            // ILVL-NESTING: deep levels still land in the same flat list
            // block here, but each item now carries its ilvl sentinel so the
            // emitter can re-nest the markup (the AST itself stays flat).
            if let Some(BlockElement::OrderedList { items, .. }) = result
                .last_mut()
                .filter(|b| matches!(b, BlockElement::OrderedList { .. }) && ordered)
            {
                items.push(item);
                continue;
            }
            if let Some(BlockElement::UnorderedList { items, .. }) = result
                .last_mut()
                .filter(|b| matches!(b, BlockElement::UnorderedList { .. }) && !ordered)
            {
                items.push(item);
                continue;
            }
            if ordered {
                // C2-3: the group's first paragraph carries w:startValue ->
                // <ol start="N"> (mid-list restarts stay merged; ceiling).
                // C2-2: w:ind on the first paragraph -> <ol> inline style;
                // C2-2b: known numId -> list-style-type.
                result.push(BlockElement::OrderedList {
                    items: vec![item],
                    id: None,
                    start: para.properties.start_value,
                    style: merge_list_style(list_ind_to_style(&para.properties), style_type),
                });
            } else {
                result.push(BlockElement::UnorderedList {
                    items: vec![item],
                    id: None,
                    style: merge_list_style(list_ind_to_style(&para.properties), style_type),
                });
            }
            continue;
        }

        // T-006: an empty paragraph whose border set is all four sides is the
        // persisted horizontal rule (<hr/> emitted by html->docx as a
        // border-only paragraph, OO convention).
        let is_hr = para.runs.is_empty()
            && para.properties.borders.as_ref().is_some_and(|b| {
                b.top.is_some() && b.bottom.is_some() && b.left.is_some() && b.right.is_some()
            });
        if is_hr {
            result.push(BlockElement::HorizontalRule);
            continue;
        }

        // Check for heading style
        let is_heading = para
            .style_id
            .as_deref()
            .is_some_and(|s| s.starts_with("Heading"));

        let level = para
            .style_id
            .as_deref()
            .and_then(|s| s.strip_prefix("Heading"))
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(1);

        let inlines = docx_runs_to_html_inlines(body, &para.runs);

        // A field (PAGE, NUMPAGES, TOC, ...) becomes the editor's page-number
        // dialect marker so the field survives docx -> html -> flatHtml
        // (insert-page-number round-trip probe). P2-03 fields engine: prefer
        // the typed DocxField list; the verbatim-XML scrape stays as the
        // fallback for documents parsed before the typed model existed.
        let mut inlines = inlines;
        let field_instr = para.fields.iter().find_map(|field| {
            let instr = field.instruction.trim();
            (!instr.is_empty()).then(|| instr.to_string())
        });
        let field_instr = field_instr.or_else(|| {
            if !para.raw_flds.is_empty() {
                para.raw_flds.iter().find_map(|raw| {
                    let lo = raw.find("instr=")?;
                    let start = raw[lo..].find('"').map(|j| lo + j + 1)?;
                    let end = raw[start..].find('"')?;
                    let v = raw[start..start + end].trim();
                    if v.is_empty() {
                        None
                    } else {
                        Some(v.to_string())
                    }
                })
            } else {
                None
            }
        });
        if let Some(instr) = field_instr {
            inlines.insert(0, InlineElement::Field { instr });
            // P2-03 fields engine: a non-complex (w:fldSimple) field's cached
            // result has no sibling runs in the model (the verbatim subtree
            // is re-emitted by the serializer instead), so render the cached
            // text right after the marker — same shape as complex fields,
            // whose result runs follow the span as plain text.
            if let Some(cached) = para
                .fields
                .iter()
                .find(|f| !f.complex)
                .and_then(|f| f.cached_result.clone())
            {
                inlines.insert(
                    1,
                    InlineElement::Text {
                        text: cached,
                        style: None,
                    },
                );
            }
        }

        // F-040: map paragraph shading and borders to HTML
        let background = para.properties.shading.clone();
        let borders = para.properties.borders.as_ref().map(|b| ParagraphBorders {
            top: b.top.as_ref().map(docx_border_to_html),
            bottom: b.bottom.as_ref().map(docx_border_to_html),
            left: b.left.as_ref().map(docx_border_to_html),
            right: b.right.as_ref().map(docx_border_to_html),
        });

        let align = para
            .properties
            .alignment
            .map(|a| match a {
                TextAlignment::Left => "left",
                TextAlignment::Center => "center",
                TextAlignment::Right => "right",
                TextAlignment::Both => "justify",
            })
            .map(String::from);

        let is_quote = para.style_id.as_deref() == Some("Quote");
        if is_heading {
            result.push(BlockElement::Heading {
                level: level as u8,
                content: inlines,
                id: None,
            });
        } else if is_quote {
            // F-051: Quote-styled paragraph -> <blockquote>
            result.push(BlockElement::Blockquote {
                elements: vec![BlockElement::Paragraph {
                    content: inlines,
                    id: None,
                    dir: None,
                    align: align.clone(),
                    background: background.clone(),
                    borders: borders.clone(),

                    writing_mode: None,
                }],
                id: None,
            });
        } else if para.properties.bidi {
            // F-041: RTL paragraph -> direction on the HTML block (the editor
            // save path re-imports this via html -> docx w:bidi)
            result.push(BlockElement::Paragraph {
                content: inlines,
                id: None,
                dir: Some("rtl".to_string()),
                align: align.clone(),
                background: background.clone(),
                borders: borders.clone(),

                writing_mode: None,
            });
        } else {
            result.push(BlockElement::Paragraph {
                content: inlines,
                id: None,
                dir: None,
                align,
                background,
                borders,

                writing_mode: None,
            });
        }
    }

    for table in body.tables() {
        let html_rows: Vec<TableRow> = table
            .rows
            .iter()
            .map(|row| TableRow {
                cells: row
                    .cells
                    .iter()
                    .map(|cell| {
                        let inlines: Vec<InlineElement> = cell
                            .paragraphs
                            .iter()
                            .flat_map(|p| docx_runs_to_html_inlines(body, &p.runs))
                            .collect();
                        TableCell {
                            content: inlines,
                            colspan: cell.column_span,
                            rowspan: cell.row_span,
                        }
                    })
                    .collect(),
                is_header: row.is_header,
            })
            .collect();
        result.push(BlockElement::Table {
            rows: html_rows,
            id: None,
        });
    }

    result
}

// ── ODF (ODT) "from" helpers ─────────────────────────────────────────

/// Convert an OOXML document to an ODF document (DOCX → ODT).
/// Lossy docx->odf flattening (paragraphs/tables split apart, spans limited
/// to b/i/u). Superseded as the ODT export path by the direct
/// `odf_bridge::docx_body_to_odf`; kept for the txt/html hops' unit tests.
#[allow(dead_code)]
pub(crate) fn docx_to_odf(doc: &OoxmlDocument) -> OdfDocument {
    let mut content: Vec<OdfTextContent> = Vec::new();

    if let Some(body) = &doc.docx_body {
        for para in body.paragraphs() {
            let is_heading = para
                .style_id
                .as_deref()
                .is_some_and(|s| s.starts_with("Heading"));

            let level = para
                .style_id
                .as_deref()
                .and_then(|s| s.strip_prefix("Heading"))
                .and_then(|n| n.parse::<u32>().ok())
                .unwrap_or(1);

            if is_heading {
                let text = extract_docx_run_text(&para.runs);
                content.push(OdfTextContent::Heading(TextHeading {
                    text,
                    level,
                    style_name: None,
                    spans: vec![],
                }));
            } else {
                let text = extract_docx_run_text(&para.runs);
                let spans = docx_runs_to_odf_spans(&para.runs);
                content.push(OdfTextContent::Paragraph(TextParagraph {
                    text,
                    style_name: None,
                    spans,
                }));
            }
        }

        for table in body.tables() {
            let odf_rows: Vec<OdfTableRow> = table
                .rows
                .iter()
                .map(|row| OdfTableRow {
                    cells: row
                        .cells
                        .iter()
                        .map(|c| {
                            let text = c
                                .paragraphs
                                .iter()
                                .map(|p| extract_docx_run_text(&p.runs))
                                .collect::<Vec<_>>()
                                .join(" ");
                            OdfTableCell {
                                text,
                                row_span: c.row_span,
                                col_span: c.column_span,
                                cell_type: CellType::String,
                                value: None,
                            }
                        })
                        .collect(),
                })
                .collect();
            let num_columns = table.rows.first().map(|r| r.cells.len()).unwrap_or(0);
            content.push(OdfTextContent::Table(OdfTable {
                name: None,
                rows: odf_rows,
                num_columns,
            }));
        }
    }

    OdfDocument {
        doc_type: OdfType::Text,
        version: "1.2".to_string(),
        metadata: OdfMetadata {
            title: doc.core_properties.title.clone(),
            creator: doc.core_properties.creator.clone(),
            subject: doc.core_properties.subject.clone(),
            description: doc.core_properties.description.clone(),
            keywords: doc.core_properties.keywords.clone(),
            language: doc.core_properties.language.clone(),
            ..Default::default()
        },
        content: OdfContent::Text {
            content,
            page_layouts: vec![],
            sections: vec![],
        },
        manifest: vec![],
        fonts: vec![],
        styles: vec![],
        automatic_cell_styles: vec![],
    }
}

/// Convert DOCX runs to ODF text spans (full fidelity: bold, italic,
/// underline, strike, font, color). Colors are stored ODF-style with a
/// leading '#' (DOCX w:color carries the bare "RRGGBB"). Text is sanitized
/// to XML 1.0-legal characters (Word page breaks 0x0C become spaces).
pub(crate) fn docx_runs_to_odf_spans(runs: &[DocxRun]) -> Vec<TextSpan> {
    let mut spans = Vec::new();
    for run in runs {
        // A math run maps onto a `math:math` span — the OMML verbatim rides
        // the WoOmml annotation byte-exact (the same mapping the renderer's
        // odt_bridge applies, so the conversion service keeps equations
        // through docx -> odt exactly like the editor's canonical save).
        if let Some(math) = &run.math {
            spans.push(TextSpan {
                text: math.linear_text.clone(),
                style_name: None,
                bold: false,
                italic: false,
                underline: false,
                strike: false,
                font: None,
                color: None,
                field: None,
                marker: None,
                math: Some(TextSpanMath {
                    verbatim: math.verbatim.clone(),
                    linear_text: math.linear_text.clone(),
                    display: math.display,
                }),
            });
            continue;
        }
        if run.text.is_empty() {
            continue;
        }
        spans.push(TextSpan {
            text: crate::odf_bridge::sanitize_xml_text(&run.text),
            style_name: None,
            bold: run.bold,
            italic: run.italic,
            underline: run.underline.is_some(),
            strike: run.strikethrough,
            font: run.font.clone(),
            color: run.color.as_deref().map(|c| format!("#{}", c)),
            field: None,

            marker: None,
            math: None,
        });
    }
    spans
}

/// Lossy odf->ooxml flattening. Superseded as the DOCX export path by the
/// direct `odf_bridge::odf_to_docx_body`; kept for its unit tests.
#[allow(dead_code)]
pub(crate) fn odf_to_ooxml(doc: &OdfDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();
    let mut tables: Vec<DocxTable> = Vec::new();

    if let OdfContent::Text { content, .. } = &doc.content {
        for item in content {
            match item {
                OdfTextContent::Heading(h) => {
                    let font_size = 36u32 - (h.level.saturating_sub(1)) * 4;
                    let font_size = font_size.max(18);
                    paragraphs.push(DocxParagraph {
                        style_id: Some(format!("Heading{}", h.level)),
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: h.text.clone(),
                            bold: true,
                            italic: false,
                            underline: None,
                            strikethrough: false,
                            double_strikethrough: false,
                            font: None,
                            font_size: Some(font_size),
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
                OdfTextContent::Paragraph(p) => {
                    if p.spans.is_empty() {
                        if !p.text.is_empty() {
                            paragraphs.push(DocxParagraph {
                                style_id: None,
                                properties: DocxParagraphProperties::default(),
                                section_properties: None,
                                runs: vec![DocxRun {
                                    text: p.text.clone(),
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
                    } else {
                        let runs: Vec<DocxRun> = p
                            .spans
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
                            })
                            .collect();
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
                }
                OdfTextContent::List(list) => {
                    for (i, list_item) in list.items.iter().enumerate() {
                        for sub_item in &list_item.content {
                            if let OdfTextContent::Paragraph(p) = sub_item {
                                let prefix = match list.list_type {
                                    OdfListType::Ordered => {
                                        format!("{}. ", i + 1)
                                    }
                                    OdfListType::Unordered => "\u{2022} ".to_string(),
                                };
                                paragraphs.push(DocxParagraph {
                                    style_id: None,
                                    properties: DocxParagraphProperties {
                                        indent_left: Some(720),
                                        ..Default::default()
                                    },
                                    section_properties: None,
                                    runs: vec![DocxRun {
                                        text: format!("{}{}", prefix, p.text),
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
                }
                OdfTextContent::Table(table) => {
                    let docx_rows: Vec<DocxTableRow> = table
                        .rows
                        .iter()
                        .map(|row| DocxTableRow {
                            cells: row
                                .cells
                                .iter()
                                .map(|c| DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        section_properties: None,
                                        runs: vec![DocxRun {
                                            text: c.text.clone(),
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
                                    }],
                                    column_span: c.col_span,
                                    row_span: c.row_span,
                                    width: None,
                                    shading: None,
                                    ..Default::default()
                                })
                                .collect(),
                            height: None,
                            is_header: false,
                        })
                        .collect();
                    tables.push(DocxTable {
                        rows: docx_rows,
                        properties: Default::default(),
                        ..Default::default()
                    });
                }
                OdfTextContent::Image(_) => {
                    // Images are not supported in cross-format conversion; skip
                }
                OdfTextContent::Object(_) => {
                    // Embedded objects (charts) have no DOCX paragraph carrier in this leg; skip
                }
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
        docx_body: Some(DocxBody::from_parts(paragraphs, tables)),
    }
}

/// Convert an RTF document to an OOXML document (RTF → DOCX).
pub(crate) fn rtf_to_ooxml(rtf_doc: &RtfDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    for block in &rtf_doc.body {
        match block {
            RtfBlock::Paragraph { content, .. } => {
                let runs = rtf_inlines_to_docx_runs(content);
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
            RtfBlock::Table { rows } => {
                let _docx_rows: Vec<DocxTableRow> = rows
                    .iter()
                    .map(|row| DocxTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|c| {
                                let runs = rtf_inlines_to_docx_runs(&c.content);
                                DocxTableCell {
                                    paragraphs: if runs.is_empty() {
                                        vec![]
                                    } else {
                                        vec![DocxParagraph {
                                            style_id: None,
                                            properties: DocxParagraphProperties::default(),
                                            section_properties: None,
                                            runs,
                                            ..Default::default()
                                        }]
                                    },
                                    column_span: 1,
                                    row_span: 1,
                                    width: c.width.map(|w| w as i32),
                                    shading: None,
                                    ..Default::default()
                                }
                            })
                            .collect(),
                        height: None,
                        is_header: false,
                    })
                    .collect();
                paragraphs.push(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![],
                    ..Default::default()
                });
                // Tables are collected separately
            }
        }
    }

    // Collect tables from RTF body
    let tables: Vec<DocxTable> = rtf_doc
        .body
        .iter()
        .filter_map(|block| {
            if let RtfBlock::Table { rows } = block {
                let docx_rows: Vec<DocxTableRow> = rows
                    .iter()
                    .map(|row| DocxTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|c| {
                                let runs = rtf_inlines_to_docx_runs(&c.content);
                                DocxTableCell {
                                    paragraphs: vec![DocxParagraph {
                                        style_id: None,
                                        properties: DocxParagraphProperties::default(),
                                        section_properties: None,
                                        runs,
                                        ..Default::default()
                                    }],
                                    column_span: 1,
                                    row_span: 1,
                                    width: c.width.map(|w| w as i32),
                                    shading: None,
                                    ..Default::default()
                                }
                            })
                            .collect(),
                        height: None,
                        is_header: false,
                    })
                    .collect();
                Some(DocxTable {
                    rows: docx_rows,
                    properties: Default::default(),
                    ..Default::default()
                })
            } else {
                None
            }
        })
        .collect();

    // Remove empty paragraphs that were added for table placeholders
    paragraphs.retain(|p| !p.runs.is_empty());

    OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: vec![],
        main_part: Some("word/document.xml".to_string()),
        shared_strings: vec![],
        part_count: 1,
        core_properties: CoreProperties {
            title: rtf_doc.info.as_ref().and_then(|info| info.title.clone()),
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, tables)),
    }
}

/// Convert RTF inline elements to DOCX runs.
pub(crate) fn rtf_inlines_to_docx_runs(inlines: &[RtfInline]) -> Vec<DocxRun> {
    let mut runs = Vec::new();
    for inline in inlines {
        match inline {
            RtfInline::Text { text } => {
                if !text.is_empty() {
                    runs.push(DocxRun {
                        text: text.clone(),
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
                    });
                }
            }
            RtfInline::Bold { content } => {
                for mut run in rtf_inlines_to_docx_runs(content) {
                    run.bold = true;
                    runs.push(run);
                }
            }
            RtfInline::Italic { content } => {
                for mut run in rtf_inlines_to_docx_runs(content) {
                    run.italic = true;
                    runs.push(run);
                }
            }
            RtfInline::Underline { content } => {
                for mut run in rtf_inlines_to_docx_runs(content) {
                    run.underline = Some(UnderlineType::Single);
                    runs.push(run);
                }
            }
            RtfInline::Strikethrough { content } => {
                for mut run in rtf_inlines_to_docx_runs(content) {
                    run.strikethrough = true;
                    runs.push(run);
                }
            }
            RtfInline::Superscript { content } => {
                for mut run in rtf_inlines_to_docx_runs(content) {
                    run.vertical_alignment = Some(wo_ooxml::model::VerticalAlignment::Superscript);
                    runs.push(run);
                }
            }
            RtfInline::Subscript { content } => {
                for mut run in rtf_inlines_to_docx_runs(content) {
                    run.vertical_alignment = Some(wo_ooxml::model::VerticalAlignment::Subscript);
                    runs.push(run);
                }
            }
            RtfInline::Font { content, .. } => {
                runs.extend(rtf_inlines_to_docx_runs(content));
            }
            RtfInline::FontSize { content, .. } => {
                runs.extend(rtf_inlines_to_docx_runs(content));
            }
            RtfInline::Color { content, .. } => {
                runs.extend(rtf_inlines_to_docx_runs(content));
            }
            RtfInline::LineBreak => {
                if let Some(last) = runs.last_mut() {
                    last.text.push('\n');
                }
            }
            RtfInline::PageBreak | RtfInline::Tab => {}
        }
    }
    runs
}

// ── ODF (ODT) "from" helpers (existing) ──────────────────────────────

/// Convert ODF content to plain text lines.
pub(crate) fn odf_content_to_text_lines(content: &OdfContent) -> Vec<String> {
    let mut lines = Vec::new();

    let text_items = match content {
        OdfContent::Text { content, .. } => content,
        _ => return lines,
    };

    for item in text_items {
        match item {
            OdfTextContent::Heading(h) => {
                let prefix = "#".repeat(h.level as usize);
                lines.push(format!("{} {}", prefix, h.text));
            }
            OdfTextContent::Paragraph(p) => {
                if !p.text.is_empty() {
                    lines.push(p.text.clone());
                }
            }
            OdfTextContent::List(list) => {
                for list_item in &list.items {
                    for sub_item in &list_item.content {
                        if let OdfTextContent::Paragraph(p) = sub_item {
                            let prefix = match list.list_type {
                                wo_odf::model::OdfListType::Ordered => {
                                    format!("{}. ", lines.len())
                                }
                                wo_odf::model::OdfListType::Unordered => "- ".to_string(),
                            };
                            lines.push(format!("{}{}", prefix, p.text));
                        }
                    }
                }
            }
            OdfTextContent::Table(table) => {
                for row in &table.rows {
                    let cells: Vec<String> = row.cells.iter().map(|c| c.text.clone()).collect();
                    lines.push(cells.join("\t"));
                }
            }
            OdfTextContent::Image(_) => {
                // Images have no text representation; skip
            }
            OdfTextContent::Object(_) => {
                // Embedded objects have no plain-text representation; skip
            }
        }
    }

    lines
}

/// Convert ODF content to HTML block elements. `styles` is the document's
/// style table: span character formatting, hyperlinks and paragraph
/// alignment resolve through it (ODT-FIDELITY — the saved package is the
/// truth the converter chain must carry, not a plain-text shadow of it).
pub(crate) fn odf_content_to_html_blocks(
    content: &OdfContent,
    styles: &[wo_odf::model::OdfStyle],
) -> Vec<BlockElement> {
    let mut result = Vec::new();

    let text_items = match content {
        OdfContent::Text { content, .. } => content,
        _ => return result,
    };

    for item in text_items {
        match item {
            OdfTextContent::Heading(h) => {
                result.push(BlockElement::Heading {
                    level: h.level as u8,
                    content: odf_span_inlines(&h.text, &h.spans, styles),
                    id: None,
                });
            }
            OdfTextContent::Paragraph(p) => {
                // ODT-FIDELITY: the paragraph carrier's fo:text-align becomes
                // the HTML align attr; the html->docx leg maps it back onto
                // w:jc (center/right/justify — left is the default and is
                // emitted as no align at all).
                let align =
                    wo_odf::styling::paragraph_direct_from_styles(styles, p.style_name.as_deref())
                        .and_then(|d| d.text_align)
                        .and_then(|v| match v.as_str() {
                            "center" => Some("center".to_string()),
                            "end" | "right" => Some("right".to_string()),
                            "justify" => Some("justify".to_string()),
                            _ => None,
                        });
                let inlines = odf_paragraph_to_inlines(p, styles);
                result.push(BlockElement::Paragraph {
                    content: inlines,
                    id: None,
                    dir: None,
                    align,
                    background: None,
                    borders: None,

                    writing_mode: None,
                });
            }
            OdfTextContent::List(list) => {
                // ODT-FIDELITY: the wo-html list model is flat (ListItem has
                // no nested-list field), so ODF's nested text:list markup —
                // exactly what the ODT writer emits for a level-n item — is
                // flattened IN ORDER instead of dropped (the old code lost
                // the nested items' text entirely: <li></li> and an empty
                // body downstream). Consecutive same-level items group into
                // one list block; level>0 blocks carry their indent as the
                // C2-2 margin-left style, which the html->docx leg maps onto
                // w:ind. The list LEVEL itself (w:ilvl) cannot cross this
                // leg today — declared in the roundtrip ledger
                // (indent/outdent).
                let mut collected: Vec<(u32, wo_html::model::ListItem)> = Vec::new();
                collect_odf_list_items(list, 0, styles, &mut collected);

                // Group consecutive same-level items into one list block.
                let mut groups: Vec<(u32, Vec<wo_html::model::ListItem>)> = Vec::new();
                for (lvl, item) in collected {
                    match groups.last_mut() {
                        Some((l, v)) if *l == lvl => v.push(item),
                        _ => groups.push((lvl, vec![item])),
                    }
                }

                for (group_idx, (level, run_items)) in groups.iter().enumerate() {
                    let style = (*level > 0).then(|| format!("margin-left: {}px", 30 * level));
                    let start = if group_idx == 0 {
                        list.start_value
                    } else {
                        None
                    };
                    match list.list_type {
                        wo_odf::model::OdfListType::Ordered => {
                            result.push(BlockElement::OrderedList {
                                items: run_items.clone(),
                                id: None,
                                start,
                                style,
                            });
                        }
                        wo_odf::model::OdfListType::Unordered => {
                            result.push(BlockElement::UnorderedList {
                                items: run_items.clone(),
                                id: None,
                                style,
                            });
                        }
                    }
                }
            }
            OdfTextContent::Table(table) => {
                let html_rows: Vec<TableRow> = table
                    .rows
                    .iter()
                    .map(|row| TableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|c| TableCell {
                                content: vec![InlineElement::Text {
                                    text: c.text.clone(),
                                    style: None,
                                }],
                                colspan: c.col_span,
                                rowspan: c.row_span,
                            })
                            .collect(),
                        is_header: false,
                    })
                    .collect();
                result.push(BlockElement::Table {
                    rows: html_rows,
                    id: None,
                });
            }
            OdfTextContent::Image(_) => {
                // Images have no HTML representation in this simple converter; skip
            }
            OdfTextContent::Object(_) => {
                // Embedded objects have no HTML representation in this simple converter; skip
            }
        }
    }

    result
}

/// Convert an ODF paragraph (with spans) to HTML inline elements. `styles`
/// is the document style table (link carriers and text-position resolve
/// through it).
pub(crate) fn odf_paragraph_to_inlines(
    p: &wo_odf::model::TextParagraph,
    styles: &[wo_odf::model::OdfStyle],
) -> Vec<InlineElement> {
    odf_span_inlines(&p.text, &p.spans, styles)
}

/// ODT-FIDELITY: project an ODF text run's resolved character formatting
/// onto the wo-html inline tree. The saved package's markers are the truth —
/// bold/italic/underline/strike resolve onto the span struct, `text:span`
/// character styles carry text-position (sub/sup) and link-family carriers
/// carry hyperlinks — and the html->docx leg maps every one of these
/// variants back onto a real run property, so a marker that survives the
/// ODT package also survives the converter chain instead of dying as a
/// plain-text shadow.
fn odf_span_inlines(
    text: &str,
    spans: &[wo_odf::model::TextSpan],
    styles: &[wo_odf::model::OdfStyle],
) -> Vec<InlineElement> {
    if spans.is_empty() {
        // No spans — emit as single text element
        if text.is_empty() {
            return Vec::new();
        }
        return vec![InlineElement::Text {
            text: text.to_string(),
            style: None,
        }];
    }

    let mut inlines = Vec::new();
    for span in spans {
        // A field span (text:page-number / text:page-count in a running
        // header/footer) IS the content — it carries no character style and
        // may have no cached text, so it must not fall through the empty
        // -text skip below.
        if let Some(field) = &span.field {
            let instr = match field {
                wo_odf::model::TextSpanField::PageNumber => "PAGE",
                wo_odf::model::TextSpanField::PageCount => "NUMPAGES",
            };
            inlines.push(InlineElement::Field {
                instr: instr.to_string(),
            });
            continue;
        }
        if span.text.is_empty() {
            continue;
        }
        let mut node = InlineElement::Text {
            text: span.text.clone(),
            style: None,
        };
        if span.underline {
            node = InlineElement::Underline {
                content: vec![node],
            };
        }
        if span.strike {
            node = InlineElement::Strikethrough {
                content: vec![node],
            };
        }
        // style:text-position shapes the writer emits: "-33% 33%" sub,
        // "33% 80%" super (percentages) — also accept the literal keyword.
        if let Some(name) = span.style_name.as_deref() {
            if let Some(pos) =
                wo_odf::styling::resolve_prop(styles, name, wo_odf::styling::keys::TEXT_POSITION)
            {
                let p = pos.trim();
                let starts_numeric = p
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit() || c == '+');
                if p.starts_with('-') || p.starts_with("sub") {
                    node = InlineElement::Subscript {
                        content: vec![node],
                    };
                } else if p.starts_with("super") || starts_numeric {
                    node = InlineElement::Superscript {
                        content: vec![node],
                    };
                }
            }
        }
        if span.italic {
            node = InlineElement::Italic {
                content: vec![node],
            };
        }
        if span.bold {
            node = InlineElement::Bold {
                content: vec![node],
            };
        }
        if let Some((href, tooltip)) =
            wo_odf::styling::link_direct_from_styles(styles, span.style_name.as_deref())
        {
            node = InlineElement::Link {
                href,
                title: tooltip,
                content: vec![node],
            };
        }
        inlines.push(node);
    }
    inlines
}

/// Flatten an ODF list (including the nested `text:list` items the parser
/// keeps inside a list-item's content) into ordered (level, item) pairs so
/// no item's text is lost at the projection.
fn collect_odf_list_items(
    list: &wo_odf::model::OdfList,
    base_level: u32,
    styles: &[wo_odf::model::OdfStyle],
    out: &mut Vec<(u32, wo_html::model::ListItem)>,
) {
    for li in &list.items {
        let level = li.nesting_level.max(base_level);
        for content in &li.content {
            match content {
                OdfTextContent::Paragraph(p) => {
                    out.push((
                        level,
                        wo_html::model::ListItem {
                            content: odf_paragraph_to_inlines(p, styles),
                        },
                    ));
                }
                OdfTextContent::Heading(h) => {
                    out.push((
                        level,
                        wo_html::model::ListItem {
                            content: odf_span_inlines(&h.text, &h.spans, styles),
                        },
                    ));
                }
                OdfTextContent::List(nested) => {
                    collect_odf_list_items(nested, level, styles, out);
                }
                _ => {}
            }
        }
    }
}

// ── EPUB helpers ─────────────────────────────────────────────────────

/// Escape text for safe inclusion in XHTML content.
pub(crate) fn escape_xhtml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Build a full XHTML document string for an EPUB chapter.
pub(crate) fn build_xhtml_content(title: &str, body_html: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
         <head><title>{}</title></head>\n\
         <body>\n{}\n</body>\n\
         </html>",
        escape_xhtml_text(title),
        body_html
    )
}

/// Split a TXT document into chapters for EPUB conversion.
///
/// If lines start with `## `, those become chapter headings.
/// Otherwise, all content goes into a single chapter.
pub(crate) fn txt_to_epub_chapters(txt_doc: &TxtDocument) -> Vec<(String, Vec<String>)> {
    let has_headings = txt_doc.lines.iter().any(|l| l.starts_with("## "));

    if has_headings {
        let mut chapters = Vec::new();
        let mut current_title: Option<String> = None;
        let mut current_lines: Vec<String> = Vec::new();

        for line in &txt_doc.lines {
            if let Some(heading) = line.strip_prefix("## ") {
                let title = current_title
                    .take()
                    .unwrap_or_else(|| "Untitled".to_string());
                if !current_lines.is_empty() || chapters.is_empty() {
                    chapters.push((title, std::mem::take(&mut current_lines)));
                }
                current_title = Some(heading.to_string());
            } else {
                current_lines.push(line.clone());
            }
        }
        let title = current_title.unwrap_or_else(|| "Untitled".to_string());
        chapters.push((title, current_lines));
        chapters
    } else {
        let title = txt_doc
            .lines
            .first()
            .filter(|l| !l.is_empty())
            .map(|s| s.as_str())
            .unwrap_or("Untitled")
            .to_string();
        vec![(title, txt_doc.lines.clone())]
    }
}

/// Split HTML body elements into chapters for EPUB conversion.
///
/// Each `<h1>` or `<h2>` starts a new chapter.
/// If no headings exist, all content goes into one chapter.
pub(crate) fn html_to_epub_chapters(elements: &[BlockElement]) -> Vec<(String, Vec<BlockElement>)> {
    let has_headings = elements
        .iter()
        .any(|e| matches!(e, BlockElement::Heading { level: 1 | 2, .. }));

    if has_headings {
        let mut chapters = Vec::new();
        let mut current_title = String::new();
        let mut current_elements: Vec<BlockElement> = Vec::new();

        for element in elements {
            if let BlockElement::Heading {
                level: 1 | 2,
                content,
                ..
            } = element
            {
                if !current_elements.is_empty() || !chapters.is_empty() {
                    chapters.push((
                        std::mem::take(&mut current_title),
                        std::mem::take(&mut current_elements),
                    ));
                }
                current_title = extract_html_text(content);
            } else {
                current_elements.push(element.clone());
            }
        }
        if current_title.is_empty() {
            current_title = "Untitled".to_string();
        }
        chapters.push((current_title, current_elements));
        chapters
    } else {
        let title = elements
            .first()
            .and_then(|e| match e {
                BlockElement::Paragraph { content, .. } => {
                    let text = extract_html_text(content);
                    if text.is_empty() {
                        None
                    } else {
                        Some(text)
                    }
                }
                BlockElement::Heading { content, .. } => {
                    let text = extract_html_text(content);
                    if text.is_empty() {
                        None
                    } else {
                        Some(text)
                    }
                }
                _ => None,
            })
            .unwrap_or_else(|| "Untitled".to_string());

        vec![(title, elements.to_vec())]
    }
}

/// Convert an HTML block element to an XHTML string fragment.
pub(crate) fn block_element_to_xhtml(element: &BlockElement) -> String {
    match element {
        BlockElement::Heading { level, content, .. } => {
            let text = extract_html_text(content);
            format!("<h{}>{}</h{}>", level, escape_xhtml_text(&text), level)
        }
        BlockElement::Paragraph { content, .. } => {
            let text = extract_html_text(content);
            format!("<p>{}</p>", escape_xhtml_text(&text))
        }
        BlockElement::UnorderedList { items, .. } => {
            let items_html: Vec<String> = items
                .iter()
                .map(|item| {
                    let text = extract_html_text(&item.content);
                    format!("<li>{}</li>", escape_xhtml_text(&text))
                })
                .collect();
            format!("<ul>\n{}\n</ul>", items_html.join("\n"))
        }
        BlockElement::OrderedList { items, .. } => {
            let items_html: Vec<String> = items
                .iter()
                .map(|item| {
                    let text = extract_html_text(&item.content);
                    format!("<li>{}</li>", escape_xhtml_text(&text))
                })
                .collect();
            format!("<ol>\n{}\n</ol>", items_html.join("\n"))
        }
        BlockElement::Pre { content, .. } => {
            format!("<pre>{}</pre>", escape_xhtml_text(content))
        }
        BlockElement::HorizontalRule => "<hr/>".to_string(),
        BlockElement::Div { elements, .. } => {
            let inner: Vec<String> = elements.iter().map(block_element_to_xhtml).collect();
            inner.join("\n")
        }
        BlockElement::Blockquote { elements, .. } => {
            let inner: Vec<String> = elements.iter().map(block_element_to_xhtml).collect();
            format!("<blockquote>\n{}\n</blockquote>", inner.join("\n"))
        }
        BlockElement::Table { rows, .. } => {
            let rows_html: Vec<String> = rows
                .iter()
                .map(|row| {
                    let cells_html: Vec<String> = row
                        .cells
                        .iter()
                        .map(|cell| {
                            let text = extract_html_text(&cell.content);
                            format!("<td>{}</td>", escape_xhtml_text(&text))
                        })
                        .collect();
                    format!("<tr>{}</tr>", cells_html.join(""))
                })
                .collect();
            format!("<table>\n{}\n</table>", rows_html.join("\n"))
        }
        BlockElement::RawHtml { content, .. } => content.clone(),
    }
}

/// Strip HTML tags from a string, producing plain text.
pub(crate) fn strip_html_tags(html: &str) -> String {
    let mut result = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(ch),
            _ => {}
        }
    }
    // Collapse excessive whitespace left by removed tags
    let trimmed: String = result
        .lines()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join("\n");
    trimmed
}

// ── FB2 helpers ──────────────────────────────────────────────────────

use wo_fb2::model::{Body as Fb2Body, Section as Fb2Section};

/// Recursively convert FB2 body content to plain text lines.
pub(crate) fn fb2_body_to_lines(body: &Fb2Body, lines: &mut Vec<String>) {
    for section in &body.sections {
        fb2_section_to_lines(section, lines);
    }
}

/// Recursively convert an FB2 section to plain text lines.
pub(crate) fn fb2_section_to_lines(section: &Fb2Section, lines: &mut Vec<String>) {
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
        if !title_text.trim().is_empty() {
            lines.push(format!("## {}", title_text.trim()));
            lines.push(String::new());
        }
    }

    for element in &section.elements {
        match element {
            ContentElement::Paragraph { content, .. } => {
                let text: String = content.iter().map(|f| f.text.as_str()).collect();
                lines.push(text);
            }
            ContentElement::EmptyLine => {
                lines.push(String::new());
            }
            ContentElement::Subtitle { content } => {
                let text: String = content.iter().map(|f| f.text.as_str()).collect();
                if !text.trim().is_empty() {
                    lines.push(format!("### {}", text.trim()));
                }
            }
            ContentElement::Cite {
                paragraphs,
                text_author,
                ..
            } => {
                for para in paragraphs {
                    let text: String = para.iter().map(|f| f.text.as_str()).collect();
                    lines.push(format!("> {}", text));
                }
                if let Some(author) = text_author {
                    lines.push(format!("  -- {}", author));
                }
                lines.push(String::new());
            }
            ContentElement::TextAuthor { content } => {
                let text: String = content.iter().map(|f| f.text.as_str()).collect();
                if !text.trim().is_empty() {
                    lines.push(format!("  -- {}", text.trim()));
                }
            }
            ContentElement::Date { value, .. } => {
                lines.push(value.clone());
            }
            ContentElement::Image { alt, .. } => {
                if let Some(alt_text) = alt {
                    if !alt_text.is_empty() {
                        lines.push(format!("[image: {}]", alt_text));
                    }
                }
            }
            ContentElement::Poem { title, stanzas, .. } => {
                if !title.is_empty() {
                    let title_text: String = title.iter().map(|te| te.text.as_str()).collect();
                    if !title_text.trim().is_empty() {
                        lines.push(format!("*{}*", title_text.trim()));
                    }
                }
                for stanza in stanzas {
                    for stanza_line in &stanza.lines {
                        let text: String = stanza_line.iter().map(|f| f.text.as_str()).collect();
                        lines.push(format!("  {}", text));
                    }
                    lines.push(String::new());
                }
            }
        }
    }

    // Recurse into nested sections
    for nested in &section.sections {
        fb2_section_to_lines(nested, lines);
    }
}

// ── EPUB → DOCX ──────────────────────────────────────────────────────

/// Convert an OOXML DOCX document to an XPS document.
pub(crate) fn docx_to_xps(doc: &OoxmlDocument) -> wo_xps::model::XpsDocument {
    const PAGE_WIDTH: f64 = 612.0;
    const PAGE_HEIGHT: f64 = 792.0;
    const TOP_MARGIN: f64 = 72.0;
    const BOTTOM_MARGIN: f64 = 72.0;
    const LINE_HEIGHT: f64 = 18.0;

    // Collect all lines from the DOCX body
    let mut lines: Vec<String> = Vec::new();
    if let Some(body) = &doc.docx_body {
        for para in body.paragraphs() {
            let text = extract_docx_run_text(&para.runs);
            if !text.is_empty() {
                for line in text.split('\n') {
                    if !line.is_empty() {
                        lines.push(line.to_string());
                    }
                }
            }
        }
    }

    // Split lines into pages
    let mut pages: Vec<XpsPage> = Vec::new();
    let mut current_glyphs: Vec<XpsGlyphs> = Vec::new();
    let mut current_y = TOP_MARGIN;
    let mut page_idx: u32 = 0;

    for line_text in &lines {
        if current_y + LINE_HEIGHT > PAGE_HEIGHT - BOTTOM_MARGIN {
            // Flush current page
            pages.push(XpsPage {
                index: page_idx,
                width: PAGE_WIDTH,
                height: PAGE_HEIGHT,
                content: XpsPageContent {
                    glyphs: std::mem::take(&mut current_glyphs),
                    paths: vec![],
                },
            });
            page_idx += 1;
            current_y = TOP_MARGIN;
        }

        current_glyphs.push(XpsGlyphs {
            text: line_text.clone(),
            font_uri: "/Documents/1/Resources/Fonts/Arial.ttf".to_string(),
            font_size: 12.0,
            origin_x: 72.0,
            origin_y: current_y,
            fill: Some("#FF000000".to_string()),
            is_unicode: true,
        });
        current_y += LINE_HEIGHT;
    }

    // Flush last page
    pages.push(XpsPage {
        index: page_idx,
        width: PAGE_WIDTH,
        height: PAGE_HEIGHT,
        content: XpsPageContent {
            glyphs: current_glyphs,
            paths: vec![],
        },
    });

    if pages.is_empty() {
        pages.push(XpsPage {
            index: 0,
            width: PAGE_WIDTH,
            height: PAGE_HEIGHT,
            content: XpsPageContent {
                glyphs: vec![],
                paths: vec![],
            },
        });
    }

    let page_count = pages.len() as u32;

    wo_xps::model::XpsDocument {
        page_count,
        pages,
        fonts: vec![],
        images: vec![],
        relationships: vec![],
        metadata: XpsMetadata {
            title: doc.core_properties.title.clone(),
            author: doc.core_properties.creator.clone(),
            subject: doc.core_properties.subject.clone(),
            ..Default::default()
        },
    }
}

// ── Presentation format converters (WoPresentation ↔ PPTX) ──────────
//
// These converters bridge the frontend JSON presentation format
// with the OOXML PPTX format via the wo-ooxml PptxPresentation model.

/// Canvas logical width used by the frontend (all slide sizes).
pub(crate) const CANVAS_WIDTH: f64 = 960.0;

/// Canvas logical heights by slide size name.
pub(crate) fn canvas_height(slide_size: &str) -> f64 {
    match slide_size {
        "standard" => 720.0,
        _ => 540.0, // widescreen / default
    }
}

/// Convert a frontend pixel coordinate to OOXML EMU.
pub(crate) fn px_to_emu(px: f64, canvas_dim: f64, slide_dim: i64) -> i64 {
    (px * slide_dim as f64 / canvas_dim) as i64
}

/// Convert OOXML EMU back to frontend pixel coordinate.
pub(crate) fn emu_to_px(emu: i64, canvas_dim: f64, slide_dim: i64) -> f64 {
    if slide_dim == 0 {
        return 0.0;
    }
    emu as f64 * canvas_dim / slide_dim as f64
}

/// Parse a data URL of the form `data:image/png;base64,<data>`.
pub(crate) fn parse_data_url(url: &str) -> (String, Vec<u8>) {
    if let Some(rest) = url.strip_prefix("data:") {
        if let Some(comma_pos) = rest.find(',') {
            let header = &rest[..comma_pos];
            let b64_data = &rest[comma_pos + 1..];
            // Determine extension from MIME type
            let ext = if header.contains("png") {
                "png"
            } else if header.contains("jpeg") || header.contains("jpg") {
                "jpg"
            } else if header.contains("gif") {
                "gif"
            } else if header.contains("bmp") {
                "bmp"
            } else if header.contains("webp") {
                "webp"
            } else {
                "png" // fallback
            };
            let decoded =
                base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64_data)
                    .unwrap_or_default();
            return (ext.to_string(), decoded);
        }
    }
    ("png".to_string(), Vec::new())
}

/// Encode raw image data into a data URL.
pub(crate) fn encode_data_url(ext: &str, data: &[u8]) -> String {
    let mime = match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        _ => "image/png",
    };
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, data);
    format!("data:{};base64,{}", mime, b64)
}

/// Convert a frontend WoShapeData to an OOXML SlideShape.
pub(crate) fn wo_shape_to_slide_shape(
    shape: &WoShapeData,
    slide_size: &SlideSize,
    slide_size_name: &str,
) -> SlideShape {
    let cw = CANVAS_WIDTH;
    let ch = canvas_height(slide_size_name);

    let bounds = Bounds {
        x: px_to_emu(shape.x, cw, slide_size.cx),
        y: px_to_emu(shape.y, ch, slide_size.cy),
        cx: px_to_emu(shape.width, cw, slide_size.cx),
        cy: px_to_emu(shape.height, ch, slide_size.cy),
    };

    match shape.shape_type.as_str() {
        "image" => {
            // Build PictureShape from imageData
            let (image_extension, image_data) = shape
                .image_data
                .as_ref()
                .map(|img| parse_data_url(&img.src))
                .unwrap_or_else(|| ("png".to_string(), Vec::new()));

            SlideShape::Picture(PictureShape {
                id: shape.id.clone(),
                bounds,
                name: shape
                    .image_data
                    .as_ref()
                    .and_then(|img| img.alt.clone())
                    .unwrap_or_else(|| "Image".to_string()),
                image_extension,
                image_data,
                effect: None,
            })
        }
        "line" | "arrow" | "connector" => {
            let ctype = ConnectorShapeType::Straight;
            SlideShape::Connector(ConnectorShape {
                id: shape.id.clone(),
                bounds,
                connector_type: ctype,
                line_width: shape.stroke_width.map(|w| px_to_emu(w, cw, slide_size.cx)),
                has_start_arrow: shape.shape_type == "arrow",
                has_end_arrow: shape.shape_type == "arrow" || shape.shape_type == "line",
                fill: shape
                    .fill_color
                    .as_ref()
                    .map(|c| Fill::Solid(c.trim_start_matches('#').to_string())),
                effect: None,
            })
        }
        _ => {
            // TextBox or rectangle/ellipse/etc.
            let text_body = if let Some(ref text) = shape.text {
                OoxmlTextBody {
                    paragraphs: vec![DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: text.clone(),
                            font_size: shape.font_size.map(|fs| (fs * 100.0) as u32),
                            color: shape
                                .font_color
                                .as_ref()
                                .map(|fc| fc.trim_start_matches('#').to_string()),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }],
                }
            } else {
                OoxmlTextBody {
                    paragraphs: vec![DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![],
                        ..Default::default()
                    }],
                }
            };

            let fill = shape
                .fill_color
                .as_ref()
                .map(|c| Fill::Solid(c.trim_start_matches('#').to_string()));

            SlideShape::TextBox(TextBoxShape {
                id: shape.id.clone(),
                bounds,
                text_body,
                fill,
                effect: None,
            })
        }
    }
}

/// Convert an OOXML SlideShape back to a frontend WoShapeData.
pub(crate) fn slide_shape_to_wo_shape(
    shape: &SlideShape,
    slide_size: &SlideSize,
    slide_size_name: &str,
) -> WoShapeData {
    let cw = CANVAS_WIDTH;
    let ch = canvas_height(slide_size_name);

    let (
        id,
        bounds,
        shape_type,
        fill_color,
        text,
        font_size,
        font_color,
        stroke_width,
        _has_arrow_start,
        _has_arrow_end,
        image_data,
    ) = match shape {
        SlideShape::TextBox(tb) => {
            let (txt, fs, fc) = extract_text_info(&tb.text_body);
            (
                tb.id.clone(),
                tb.bounds,
                "textbox".to_string(),
                tb.fill.as_ref().and_then(|f| match f {
                    Fill::Solid(c) => Some(format!("#{}", c)),
                    _ => None,
                }),
                txt,
                fs,
                fc,
                None,
                false,
                false,
                None,
            )
        }
        SlideShape::Picture(pic) => {
            let img_data = if pic.image_data.is_empty() {
                None
            } else {
                Some(WoImageData {
                    src: encode_data_url(&pic.image_extension, &pic.image_data),
                    alt: Some(pic.name.clone()),
                })
            };
            (
                pic.id.clone(),
                pic.bounds,
                "image".to_string(),
                None,
                None,
                None,
                None,
                None,
                false,
                false,
                img_data,
            )
        }
        SlideShape::Placeholder(ph) => {
            let (txt, fs, fc) = ph
                .text_body
                .as_ref()
                .map(extract_text_info)
                .unwrap_or((None, None, None));
            (
                ph.id.clone(),
                ph.bounds,
                "textbox".to_string(),
                ph.fill.as_ref().and_then(|f| match f {
                    Fill::Solid(c) => Some(format!("#{}", c)),
                    _ => None,
                }),
                txt,
                fs,
                fc,
                None,
                false,
                false,
                None,
            )
        }
        SlideShape::Connector(conn) => {
            let stype = if conn.has_start_arrow && conn.has_end_arrow {
                "arrow"
            } else {
                "connector"
            };
            let sw = conn.line_width.map(|w| emu_to_px(w, cw, slide_size.cx));
            (
                conn.id.clone(),
                conn.bounds,
                stype.to_string(),
                conn.fill.as_ref().and_then(|f| match f {
                    Fill::Solid(c) => Some(format!("#{}", c)),
                    _ => None,
                }),
                None,
                None,
                None,
                sw,
                conn.has_start_arrow,
                conn.has_end_arrow,
                None,
            )
        }
        SlideShape::Table(table) => {
            // Tables are exported as textbox for now — minimal lossy conversion
            (
                table.id.clone(),
                table.bounds,
                "textbox".to_string(),
                None,
                Some(format!(
                    "<table> {} cols, {} rows",
                    table.columns.len(),
                    table.rows.len()
                )),
                None,
                None,
                None,
                false,
                false,
                None,
            )
        }
        SlideShape::Chart(chart) => (
            chart.id.clone(),
            chart.bounds,
            "chart".to_string(),
            None,
            Some(format!("[Chart: {}]", chart.chart_type)),
            None,
            None,
            None,
            false,
            false,
            None,
        ),
        SlideShape::SmartArt(smart) => {
            // SmartArt is exported as a placeholder shape
            (
                smart.id.clone(),
                smart.bounds,
                "smartart".to_string(),
                None,
                Some("[SmartArt]".to_string()),
                None,
                None,
                None,
                false,
                false,
                None,
            )
        }
    };

    WoShapeData {
        id,
        shape_type,
        x: emu_to_px(bounds.x, cw, slide_size.cx),
        y: emu_to_px(bounds.y, ch, slide_size.cy),
        width: emu_to_px(bounds.cx, cw, slide_size.cx),
        height: emu_to_px(bounds.cy, ch, slide_size.cy),
        rotation: 0.0,
        z_index: 0,
        fill_color,
        stroke_color: None,
        stroke_width,
        text,
        font_size,
        font_color,
        image_data,
        group_id: None,
        connector: None,
        chart: None,
        gradient_fill: None,
        shadow: None,
    }
}

/// Extract text info from an OOXML TextBody.
pub(crate) fn extract_text_info(
    tb: &OoxmlTextBody,
) -> (Option<String>, Option<f64>, Option<String>) {
    let mut text_parts: Vec<&str> = Vec::new();
    let mut font_size: Option<f64> = None;
    let mut font_color: Option<String> = None;

    for para in &tb.paragraphs {
        for run in &para.runs {
            if !run.text.is_empty() {
                text_parts.push(&run.text);
            }
            if font_size.is_none() {
                font_size = run.font_size.map(|s| s as f64 / 100.0);
            }
            if font_color.is_none() {
                font_color = run.color.as_ref().map(|c| format!("#{}", c));
            }
        }
    }

    let text = if text_parts.is_empty() {
        None
    } else {
        Some(text_parts.join(""))
    };

    (text, font_size, font_color)
}

/// Map frontend transition effect string to OOXML TransitionEffect.
pub(crate) fn wo_transition_to_ooxml(effect: &str) -> TransitionEffect {
    match effect {
        "fade" => TransitionEffect::Fade,
        "push" => TransitionEffect::Push,
        "wipe" => TransitionEffect::Wipe,
        "split" => TransitionEffect::Split,
        "reveal" => TransitionEffect::Reveal,
        "zoom" => TransitionEffect::Zoom,
        "morph" => TransitionEffect::Morph,
        "dissolve" => TransitionEffect::Dissolve,
        "wheel" => TransitionEffect::Wheel,
        "random" => TransitionEffect::Random,
        _ => TransitionEffect::Fade,
    }
}

/// Map OOXML TransitionEffect back to frontend string.
pub(crate) fn ooxml_transition_to_wo(effect: &TransitionEffect) -> String {
    match effect {
        TransitionEffect::None => String::new(),
        TransitionEffect::Fade => "fade".to_string(),
        TransitionEffect::Push => "push".to_string(),
        TransitionEffect::Wipe => "wipe".to_string(),
        TransitionEffect::Split => "split".to_string(),
        TransitionEffect::Reveal => "reveal".to_string(),
        TransitionEffect::Zoom => "zoom".to_string(),
        TransitionEffect::Morph => "morph".to_string(),
        TransitionEffect::Dissolve => "dissolve".to_string(),
        TransitionEffect::Wheel => "wheel".to_string(),
        TransitionEffect::Random => "random".to_string(),
        _ => "fade".to_string(),
    }
}

/// Minimal HTML escaping for text content.
pub(crate) fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ── ODP Conversion Helpers ─────────────────────────────────────────

pub(crate) fn wo_slide_to_odp_slide(
    ws: &WoSlide,
    slide_idx: usize,
    is_widescreen: bool,
) -> OdpPresentationSlide {
    let shapes: Vec<OdpShape> = ws
        .shapes
        .iter()
        .enumerate()
        .map(|(shape_idx, s)| wo_shape_to_odp_shape(s, slide_idx, shape_idx, is_widescreen))
        .collect();

    let transition = ws.transition_effect.as_ref().map(|eff| OdpTransition {
        type_name: Some(eff.clone()),
        duration: ws
            .transition_duration
            .map(|d| format!("{}ms", (d * 1000.0) as u32)),
        direction: None,
        speed: None,
    });

    OdpPresentationSlide {
        name: Some(if ws.title.is_empty() {
            format!("Slide {}", slide_idx + 1)
        } else {
            ws.title.clone()
        }),
        text_content: String::new(),
        notes: ws.notes.clone(),
        shapes,
        transition,
        slide_layout: if ws.layout.is_empty() {
            Some("blank".to_string())
        } else {
            Some(ws.layout.clone())
        },
        background: ws.background.as_ref().map(|bg| OdpSlideBackground {
            fill_color: bg.color.clone(),
        }),
        master_page: ws.master_id.clone(),
    }
}

pub(crate) fn wo_shape_to_odp_shape(
    s: &WoShapeData,
    slide_idx: usize,
    shape_idx: usize,
    is_widescreen: bool,
) -> OdpShape {
    let shape_type = match s.shape_type.as_str() {
        "rect" => OdpShapeType::Rect,
        "ellipse" => OdpShapeType::Ellipse,
        "line" | "arrow" => OdpShapeType::Line,
        "connector" => OdpShapeType::Connector,
        "image" => OdpShapeType::Image,
        "textbox" => OdpShapeType::TextBox,
        _ => OdpShapeType::Rect,
    };

    let image_ref = s.image_data.as_ref().map(|img| {
        let (raw_data, ext) = data_url_to_bytes(&img.src);
        OdpImageRef {
            href: format!("Pictures/slide{}_{}.{}", slide_idx + 1, shape_idx + 1, ext),
            name: img.alt.clone(),
            data: raw_data,
            content_type: Some(match ext.as_str() {
                "png" => "image/png".to_string(),
                "jpg" | "jpeg" => "image/jpeg".to_string(),
                "gif" => "image/gif".to_string(),
                "svg" => "image/svg+xml".to_string(),
                _ => "application/octet-stream".to_string(),
            }),
        }
    });

    OdpShape {
        id: Some(s.id.clone()),
        shape_type,
        x: px_to_cm_x(s.x),
        y: px_to_cm_y(s.y, is_widescreen),
        width: px_to_cm_w(s.width),
        height: px_to_cm_h(s.height, is_widescreen),
        z_index: Some(s.z_index),
        rotation: if s.rotation != 0.0 {
            Some(format!("rotate({})", s.rotation))
        } else {
            None
        },
        fill_color: s.fill_color.clone(),
        stroke_color: s.stroke_color.clone(),
        stroke_width: s.stroke_width.map(|w| format!("{}pt", w)),
        text_content: s.text.clone(),
        image_ref,
        style_name: None,
    }
}

pub(crate) fn odf_slide_to_wo_slide(slide: &OdpPresentationSlide, is_widescreen: bool) -> WoSlide {
    let shapes: Vec<WoShapeData> = slide
        .shapes
        .iter()
        .map(|s| odp_shape_to_wo_shape(s, is_widescreen))
        .collect();

    let (transition_effect, transition_duration) =
        slide.transition.as_ref().map_or((None, None), |t| {
            let eff = t.type_name.clone();
            let dur = t.duration.as_ref().and_then(|d| {
                d.trim_end_matches("ms")
                    .parse::<f64>()
                    .ok()
                    .map(|ms| ms / 1000.0)
            });
            (eff, dur)
        });

    WoSlide {
        id: slide.name.clone().unwrap_or_default(),
        title: slide.name.clone().unwrap_or_default(),
        layout: slide
            .slide_layout
            .clone()
            .unwrap_or_else(|| "blank".to_string()),
        notes: slide.notes.clone(),
        transition_effect,
        transition_duration,
        transition_sound_enabled: None,
        advance_mode: None,
        advance_timing: None,
        animations: Vec::new(),
        shapes,
        background: slide.background.as_ref().map(|bg| WoSlideBackground {
            background_type: "solid".to_string(),
            color: bg.fill_color.clone(),
        }),
        master_id: slide.master_page.clone(),
    }
}

pub(crate) fn odp_shape_to_wo_shape(s: &OdpShape, is_widescreen: bool) -> WoShapeData {
    let shape_type = match s.shape_type {
        OdpShapeType::Rect => "rect".to_string(),
        OdpShapeType::Ellipse => "ellipse".to_string(),
        OdpShapeType::Line => "line".to_string(),
        OdpShapeType::Connector => "connector".to_string(),
        OdpShapeType::Image => "image".to_string(),
        OdpShapeType::TextBox => "textbox".to_string(),
        OdpShapeType::CustomShape => "rect".to_string(),
    };

    let rotation = s.rotation.as_ref().map_or(0.0, |r| {
        if r.starts_with("rotate(") {
            r.trim_start_matches("rotate(")
                .trim_end_matches(')')
                .parse::<f64>()
                .unwrap_or(0.0)
        } else {
            0.0
        }
    });

    let image_data = s.image_ref.as_ref().map(|img| {
        let data_url = img.data.as_ref().map_or_else(String::new, |raw| {
            bytes_to_data_url(raw, img.content_type.as_deref().unwrap_or("image/png"))
        });
        WoImageData {
            src: data_url,
            alt: img.name.clone(),
        }
    });

    WoShapeData {
        id: s.id.clone().unwrap_or_default(),
        shape_type,
        x: cm_str_to_px_x(&s.x),
        y: cm_str_to_px_y(&s.y, is_widescreen),
        width: cm_str_to_px_w(&s.width),
        height: cm_str_to_px_h(&s.height, is_widescreen),
        rotation,
        z_index: s.z_index.unwrap_or(0),
        fill_color: s.fill_color.clone(),
        stroke_color: s.stroke_color.clone(),
        stroke_width: s
            .stroke_width
            .as_ref()
            .and_then(|w| w.trim_end_matches("pt").parse::<f64>().ok()),
        text: s.text_content.clone(),
        font_size: None,
        font_color: None,
        image_data,
        group_id: None,
        connector: None,
        chart: None,
        gradient_fill: None,
        shadow: None,
    }
}

// ── Coordinate Helpers ────────────────────────────────────────────
// ODP standard slide: 25.4cm × 19.05cm (4:3) or 25.4cm × 14.2875cm (16:9)
// Frontend canvas: 960×720 (standard 4:3) or 960×540 (widescreen 16:9)

pub(crate) const PX_TO_CM_X: f64 = 25.4 / 960.0;
pub(crate) const PX_TO_CM_H_4_3: f64 = 19.05 / 720.0;
pub(crate) const PX_TO_CM_H_16_9: f64 = 14.2875 / 540.0;

pub(crate) fn px_to_cm_x(px: f64) -> String {
    format!("{:.4}cm", px * PX_TO_CM_X)
}
pub(crate) fn px_to_cm_y(px: f64, ws: bool) -> String {
    if ws {
        format!("{:.4}cm", px * PX_TO_CM_H_16_9)
    } else {
        format!("{:.4}cm", px * PX_TO_CM_H_4_3)
    }
}
pub(crate) fn px_to_cm_w(px: f64) -> String {
    px_to_cm_x(px)
}
pub(crate) fn px_to_cm_h(px: f64, ws: bool) -> String {
    px_to_cm_y(px, ws)
}

pub(crate) fn parse_cm(s: &str) -> f64 {
    s.trim_end_matches("cm").trim().parse().unwrap_or(0.0)
}

pub(crate) fn cm_str_to_px_x(cm_str: &str) -> f64 {
    parse_cm(cm_str) / PX_TO_CM_X
}
pub(crate) fn cm_str_to_px_y(cm_str: &str, ws: bool) -> f64 {
    let cm = parse_cm(cm_str);
    if ws {
        cm / PX_TO_CM_H_16_9
    } else {
        cm / PX_TO_CM_H_4_3
    }
}
pub(crate) fn cm_str_to_px_w(cm_str: &str) -> f64 {
    cm_str_to_px_x(cm_str)
}
pub(crate) fn cm_str_to_px_h(cm_str: &str, ws: bool) -> f64 {
    cm_str_to_px_y(cm_str, ws)
}

// ── Image Data URL Helpers ──────────────────────────────────────────

pub(crate) fn data_url_to_bytes(data_url: &str) -> (Option<Vec<u8>>, String) {
    // Format: data:image/png;base64,iVBOR...
    if let Some(rest) = data_url.strip_prefix("data:") {
        let parts: Vec<&str> = rest.splitn(2, ',').collect();
        if parts.len() == 2 {
            let mime = parts[0].split(';').next().unwrap_or("image/png");
            let ext = match mime {
                "image/png" => "png",
                "image/jpeg" | "image/jpg" => "jpg",
                "image/gif" => "gif",
                "image/svg+xml" => "svg",
                "image/webp" => "webp",
                _ => "png",
            };
            if let Ok(decoded) =
                base64::Engine::decode(&base64::engine::general_purpose::STANDARD, parts[1])
            {
                return (Some(decoded), ext.to_string());
            }
        }
    }
    (None, "png".to_string())
}

pub(crate) fn bytes_to_data_url(data: &[u8], content_type: &str) -> String {
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, data);
    format!("data:{};base64,{}", content_type, b64)
}

// ── XLSX Spreadsheet Format Converters (XLSX ↔ WoSpreadsheet) ─────

use crate::spreadsheet_model::{WoCell, WoRow, WoSheet, WoSpreadsheet, XlsxExtraPart};
use wo_odf::model::{
    OdpImageRef, OdpShape, OdpShapeType, OdpSlideBackground, OdpTransition,
    PresentationSlide as OdpPresentationSlide,
};

/// The 9 ZIP parts `OoxmlSerializer::serialize_xlsx` regenerates. Everything
/// ELSE in a source XLSX (charts, pivot tables/caches, media, drawings,
/// comments, VML, externalLinks, definedNames, customXml, docProps/app.xml)
/// is invisible to the wo-sheet model, so those parts travel byte-faithfully
/// through the WoSpreadsheet JSON as `extra_parts` (F-200/206/207).
/// ContentType namecap loaded from [Content_Types].xml of the source, so the
/// round-trip can re-declare overrides without losing them.
pub(crate) fn collect_xlsx_extra_parts(data: &[u8]) -> Vec<XlsxExtraPart> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    // Path prefix matching the 9 core parts the serializer rewrites.
    let is_core = |name: &str| {
        name == "[Content_Types].xml"
            || name == "_rels/.rels"
            || name == "xl/workbook.xml"
            || name == "xl/_rels/workbook.xml.rels"
            || (name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml"))
            || name == "xl/sharedStrings.xml"
            || name == "xl/styles.xml"
            || name == "xl/theme/theme1.xml"
            || name == "docProps/core.xml"
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(data)) else {
        return Vec::new();
    };
    let mut parts: Vec<XlsxExtraPart> = Vec::new();
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        let Some(name) = entry.name().ok().map(|n| n.into_owned()) else {
            continue;
        };
        if entry.is_dir() || is_core(&name) {
            continue;
        }
        let mut bytes = Vec::new();
        if std::io::Read::read_to_end(&mut entry, &mut bytes).is_err() {
            continue;
        }
        parts.push(XlsxExtraPart {
            content_type: None,
            name,
            data_base64: b64.encode(&bytes),
        });
    }
    parts
}

/// Parse workbook-level relationships (`workbook.bin.rels`) mapping
/// rId → target path.
pub(crate) fn parse_xlsb_rels(xml: &[u8]) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    let text = String::from_utf8_lossy(xml);
    // Minimal, dependency-free scan: every Relationship element carries Id + Target.
    for m in text.match_indices("<Relationship") {
        let tag = &text[m.0..];
        let end = tag.find('>').unwrap_or(tag.len());
        let tag = &tag[..end];
        let id = attr(tag, "Id");
        let tgt = attr(tag, "Target");
        if let (Some(id), Some(tgt)) = (id, tgt) {
            out.insert(id, tgt);
        }
    }
    out
}

pub(crate) fn attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{}=\"", name);
    let i = tag.find(&needle)?;
    let rest = &tag[i + needle.len()..];
    let j = rest.find('"')?;
    Some(rest[..j].to_string())
}

/// Map one XLSB cell to the WoCell frontend shape (1-based row in r).
pub(crate) fn xlsb_cell_to_wo(c: &wo_msbinary::XlsbCell) -> WoCell {
    let (t, v) = match &c.value {
        wo_msbinary::XlsbCellValue::Text(s) | wo_msbinary::XlsbCellValue::CachedString(s) => {
            ("s", s.clone())
        }
        wo_msbinary::XlsbCellValue::Number(n) => ("n", format_number_wo(*n)),
        wo_msbinary::XlsbCellValue::Bool(b) => (
            "b",
            if *b {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            },
        ),
        wo_msbinary::XlsbCellValue::Err(code) => ("e", format!("#Err(0x{code:02X})")),
        wo_msbinary::XlsbCellValue::Blank => ("n", String::new()),
    };
    let row1 = c.row + 1;
    WoCell {
        r: ods_cell_ref(row1, c.col),
        t: t.to_string(),
        v,
        s: None,
        f: None,
    }
}

/// Map one BIFF8 cell to the WoCell frontend shape.
pub(crate) fn cell_to_wo(c: &wo_msbinary::Biff8Cell) -> WoCell {
    use wo_msbinary::Biff8CellValue;
    let (t, v) = match &c.value {
        Biff8CellValue::Text(s) => ("s", s.clone()),
        Biff8CellValue::Number(n) => ("n", format_number_wo(*n)),
        Biff8CellValue::Bool(b) => (
            "b",
            if *b {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            },
        ),
        Biff8CellValue::Err(code) => ("e", format!("#Err(0x{code:02X})")),
        Biff8CellValue::Empty => ("n", String::new()),
        Biff8CellValue::CachedString(s) => ("s", s.clone()),
    };
    // BIFF8 rows are 0-based; the frontend bridge is 1-based.
    let row1 = c.row + 1;
    WoCell {
        r: ods_cell_ref(row1, c.col),
        t: t.to_string(),
        v,
        s: None,
        f: None,
    }
}

/// Format a numeric value the way the JSON bridge expects (no trailing .0).
pub(crate) fn format_number_wo(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Convert a 0-based column index to an Excel-style column letter (A, B, ..., Z, AA, AB, ...).
pub(crate) fn ods_col_to_letter(col: u32) -> String {
    let mut result = String::new();
    let mut n = col;
    loop {
        result.insert(0, char::from_u32(b'A' as u32 + (n % 26)).unwrap());
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    result
}

/// Convert 0-based column and 1-based row to an Excel-style cell reference (e.g., "A1").
pub(crate) fn ods_cell_ref(row: u32, col: u32) -> String {
    format!("{}{}", ods_col_to_letter(col), row)
}

impl FormatConverter for OdsToWoSpreadsheetConverter {
    fn source_format(&self) -> &str {
        "ods"
    }
    fn target_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OdfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        // Verify this is actually a spreadsheet
        if !matches!(doc.doc_type, OdfType::Spreadsheet) {
            return Err(ConversionError::Parse(format!(
                "Not an ODS file: got {}",
                doc.doc_type
            )));
        }

        let sheets_data = match &doc.content {
            OdfContent::Spreadsheet { sheets } => sheets,
            _ => {
                return Err(ConversionError::Parse(
                    "ODS file has no spreadsheet content".to_string(),
                ));
            }
        };

        // sheet_order MUST match WoSheet.id (the sheets map keys): Univer's
        // createWorkbook looks up sheets by these IDs, so using sheet names
        // here (when they differ from the ids) breaks every workbook.
        let sheet_order: Vec<String> = sheets_data
            .iter()
            .enumerate()
            .map(|(i, _s)| format!("sheet{}", i + 1))
            .collect();

        let sheets: Vec<WoSheet> = sheets_data
            .iter()
            .enumerate()
            .map(|(i, ods_sheet)| {
                let rows: Vec<WoRow> = ods_sheet
                    .rows
                    .iter()
                    .map(|row: &OdfSpreadsheetRow| {
                        let cells: Vec<WoCell> = row
                            .cells
                            .iter()
                            .map(|cell: &OdfSpreadsheetCell| {
                                let t = match cell.cell_type {
                                    CellType::Number => "n",
                                    CellType::Boolean => "b",
                                    CellType::Date => "d",
                                    CellType::Percentage => "n",
                                    CellType::Currency => "n",
                                    CellType::String => "s",
                                };
                                // For numeric types, use the numeric value; for strings, use the text
                                let v = match cell.cell_type {
                                    CellType::Number
                                    | CellType::Percentage
                                    | CellType::Currency => cell
                                        .value
                                        .map(|n| format!("{}", n))
                                        .unwrap_or_else(|| cell.text.clone()),
                                    CellType::Boolean => {
                                        // ODS booleans: value is 1.0/0.0, text might be "TRUE"/"FALSE"
                                        if cell.value.unwrap_or(0.0) != 0.0 {
                                            "TRUE".to_string()
                                        } else {
                                            "FALSE".to_string()
                                        }
                                    }
                                    CellType::Date => cell.text.clone(),
                                    CellType::String => cell.text.clone(),
                                };
                                WoCell {
                                    r: ods_cell_ref(cell.row, cell.column),
                                    t: t.to_string(),
                                    v,
                                    s: None,
                                    f: cell.formula.clone(),
                                }
                            })
                            .collect();
                        WoRow {
                            r: row.row_num,
                            cells,
                        }
                    })
                    .collect();

                let max_col = ods_sheet.max_column as u32;
                let max_row = ods_sheet.rows.last().map(|r| r.row_num).unwrap_or(0);

                WoSheet {
                    id: format!("sheet{}", i + 1),
                    name: if ods_sheet.name.is_empty() {
                        format!("Sheet{}", i + 1)
                    } else {
                        ods_sheet.name.clone()
                    },
                    row_count: max_row.max(1),
                    column_count: max_col.max(1),
                    rows,
                    merges: Vec::new(),
                }
            })
            .collect();

        let wo = WoSpreadsheet {
            version: 1,
            name: doc
                .metadata
                .title
                .clone()
                .unwrap_or_else(|| "Spreadsheet".to_string()),
            sheet_order,
            sheets,
            shared_strings: Vec::new(),
            extra_parts: vec![],
        };

        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Parse an A1-style cell reference ("B3") into 0-based (row, col).
pub(crate) fn parse_cell_ref_a1(ref_str: &str) -> Option<(u32, u32)> {
    let col_len = ref_str
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    if col_len == 0 {
        return None;
    }
    let (col_part, row_part) = ref_str.split_at(col_len);
    let col = a1_to_col(col_part).ok()?;
    let row: u32 = row_part.parse().ok()?;
    if row == 0 {
        return None;
    }
    Some((row - 1, col))
}

/// Convert a WoCell to a CellValue for formula evaluation.
pub(crate) fn wo_cell_to_cell_value(cell: &WoCell) -> CellValue {
    match cell.t.as_str() {
        "n" => cell
            .v
            .parse::<f64>()
            .map(CellValue::Num)
            .unwrap_or(CellValue::Empty),
        "b" => match cell.v.to_lowercase().as_str() {
            "1" | "true" => CellValue::Bool(true),
            "0" | "false" => CellValue::Bool(false),
            _ => CellValue::Empty,
        },
        "e" => CellValue::Err(CellErr::DivByZero),
        _ => CellValue::Text(cell.v.clone()),
    }
}

/// Convert a CellValue back to a string for XLSX serialization.
/// Formula results are serialized as inline strings, not shared strings.
pub(crate) fn cell_value_to_string(value: &CellValue) -> String {
    match value {
        CellValue::Num(n) => {
            if n.fract() == 0.0 {
                (n.trunc() as i64).to_string()
            } else {
                n.to_string()
            }
        }
        CellValue::Bool(b) => b.to_string(),
        CellValue::Text(s) => s.clone(),
        CellValue::Empty => String::new(),
        CellValue::Err(e) => e.to_string(),
        CellValue::Date(d) => d.to_string(),
    }
}

pub(crate) fn formula_error_str(err: &FormulaError) -> String {
    use wo_formula::ast::FormulaError::*;
    match err {
        DivByZero => "#DIV/0!".into(),
        ValueError => "#VALUE!".into(),
        RefError | InvalidReference(_) | CircularReference => "#REF!".into(),
        NameError | FunctionNotFound(_) => "#NAME?".into(),
        NullError => "#NULL!".into(),
        NumError => "#NUM!".into(),
        NotAvailable => "#N/A".into(),
        Syntax { .. }
        | UnexpectedEof
        | InvalidToken(_)
        | InvalidNumber(_)
        | WrongArgCount { .. }
        | TypeMismatch(_) => "#VALUE!".into(),
    }
}

/// Sheet implementation for formula evaluation. Owns a pre-built value map.
pub(crate) struct ValueSheet {
    pub(crate) values: std::collections::HashMap<(u32, u32), CellValue>,
}

impl FormulaSheet for ValueSheet {
    fn cell(&self, row: u32, col: u32) -> Option<&CellValue> {
        self.values.get(&(row, col))
    }
    fn cell_mut(&mut self, _row: u32, _col: u32) -> Option<&mut CellValue> {
        None
    }
    fn range(&self, start_row: u32, start_col: u32, end_row: u32, end_col: u32) -> Vec<&CellValue> {
        let mut result = Vec::new();
        for row in start_row..=end_row {
            for col in start_col..=end_col {
                if let Some(v) = self.values.get(&(row, col)) {
                    result.push(v);
                }
            }
        }
        result
    }
}

/// Copy the freshly-serialized XLSX ZIP (9 core parts) and splice the
/// non-core `extra_parts` back in byte-identically, re-declaring their
/// content-type overrides in `[Content_Types].xml` so the workbook stays
/// schema-openable. The extra parts' OWN bytes are untouched — this is the
/// byte-faithful preservation contract (F-200/206/207), not reserialization.
pub(crate) fn rewrite_xlsx_with_extra_parts(
    serialized: &[u8],
    extra_parts: &[XlsxExtraPart],
) -> Result<Vec<u8>, String> {
    use base64::Engine;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut src =
        zip::ZipArchive::new(std::io::Cursor::new(serialized)).map_err(|e| e.to_string())?;
    let buf = std::io::Cursor::new(Vec::new());
    let mut out = zip::ZipWriter::new(buf);
    let options = SimpleFileOptions::default();

    // Copy the core parts verbatim, but build [Content_Types].xml fresh with
    // the overrides for extra parts appended (kept deterministic: override
    // rows sorted by part name).
    let mut content_types_xml: Option<String> = None;
    for i in 0..src.len() {
        let mut entry = src.by_index(i).map_err(|e| e.to_string())?;
        let name = entry
            .name()
            .map_err(|e| format!("zip entry name: {e}"))?
            .into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|e| format!("{name}: {e}"))?;
        if name == "[Content_Types].xml" {
            content_types_xml = Some(String::from_utf8_lossy(&bytes).into_owned());
            continue; // re-emitted below with extra overrides
        }
        out.start_file(&name, options)
            .map_err(|e| format!("{name}: {e}"))?;
        out.write_all(&bytes).map_err(|e| e.to_string())?;
    }

    // Re-declare extra-part content types. We do not re-derive them from the
    // original [Content_Types].xml (the reader stores the override when it
    // knows one); a conservative Default-by-extension fallback keeps even
    // unknown binaries openable by the host app.
    let mut extra_cts: Vec<String> = Vec::new();
    for p in extra_parts {
        let ct = p
            .content_type
            .clone()
            .unwrap_or_else(|| default_content_type_for(&p.name));
        let part_name = format!("/{}", p.name);
        let row = format!(
            "<Override PartName=\"{}\" ContentType=\"{}\"/>",
            xml_escape(&part_name),
            xml_escape(&ct)
        );
        if !extra_cts.contains(&row) {
            extra_cts.push(row);
        }
    }
    extra_cts.sort();
    let base_types = content_types_xml.unwrap_or_else(|| {
        // Should never happen (serializer always writes it); keep the zip
        // valid anyway with a minimal well-formed document.
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"></Types>"
            .to_string()
    });
    let merged = if base_types.trim_end().ends_with("</Types>") {
        let inner = &base_types[..base_types.rfind("</Types>").unwrap_or(base_types.len())];
        format!("{inner}{}</Types>", extra_cts.join(""))
    } else {
        base_types
    };
    out.start_file("[Content_Types].xml", options)
        .map_err(|e| e.to_string())?;
    out.write_all(merged.as_bytes())
        .map_err(|e| e.to_string())?;

    for p in extra_parts {
        let decoded = b64.decode(&p.data_base64).map_err(|e| e.to_string())?;
        out.start_file(&p.name, options)
            .map_err(|e| e.to_string())?;
        out.write_all(&decoded).map_err(|e| e.to_string())?;
    }
    out.finish()
        .map_err(|e| e.to_string())
        .map(|c| c.into_inner())
}

/// A stable, deterministic content-type guess for extra parts whose override
/// the reader could not attribute (`application/xml` keeps pure-XML parts
/// openable; known binary families get their ECMA-376 type).
pub(crate) fn default_content_type_for(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png".to_string()
    } else if lower.ends_with(".jpeg") || lower.ends_with(".jpg") {
        "image/jpeg".to_string()
    } else if lower.ends_with(".gif") {
        "image/gif".to_string()
    } else if lower.ends_with(".tiff") || lower.ends_with(".tif") {
        "image/tiff".to_string()
    } else if lower.ends_with(".bmp") {
        "image/bmp".to_string()
    } else if lower.ends_with(".emf") {
        "image/x-emf".to_string()
    } else if lower.ends_with(".wmf") {
        "image/x-wmf".to_string()
    } else if lower.ends_with(".bin") {
        "application/octet-stream".to_string()
    } else {
        "application/xml".to_string()
    }
}

pub(crate) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Core PPTX parts `OoxmlSerializer::serialize_pptx` regenerates: anything
/// else from the source ZIP is carried byte-faithfully as `extra_parts`
/// (F-300/303/304 — part inventory, notes slides, theme/layout media).
pub(crate) fn collect_pptx_extra_parts(data: &[u8]) -> Vec<PptxExtraPart> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let is_core = |name: &str| {
        name == "[Content_Types].xml"
            || name == "_rels/.rels"
            || name == "ppt/presentation.xml"
            || name == "ppt/_rels/presentation.xml.rels"
            || (name.starts_with("ppt/slides/slide") && name.ends_with(".xml"))
            || name == "ppt/theme/theme1.xml"
            || (name.starts_with("ppt/slideMasters/slideMaster") && name.ends_with(".xml"))
            || name == "docProps/core.xml"
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(data)) else {
        return Vec::new();
    };
    let mut parts: Vec<PptxExtraPart> = Vec::new();
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        let Some(name) = entry.name().ok().map(|n| n.into_owned()) else {
            continue;
        };
        if entry.is_dir() || is_core(&name) {
            continue;
        }
        let mut bytes = Vec::new();
        if std::io::Read::read_to_end(&mut entry, &mut bytes).is_err() {
            continue;
        }
        parts.push(PptxExtraPart {
            name,
            data_base64: b64.encode(&bytes),
        });
    }
    parts
}

/// Copy the freshly-serialized PPTX ZIP (core parts) and splice the
/// non-core `extra_parts` back in byte-identically, merging content-type
/// overrides into `[Content_Types].xml` so the deck stays openable.
pub(crate) fn rewrite_pptx_with_extra_parts(
    serialized: &[u8],
    extra_parts: &[PptxExtraPart],
) -> Result<Vec<u8>, String> {
    use base64::Engine;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut src =
        zip::ZipArchive::new(std::io::Cursor::new(serialized)).map_err(|e| e.to_string())?;
    let buf = std::io::Cursor::new(Vec::new());
    let mut out = zip::ZipWriter::new(buf);
    let options = SimpleFileOptions::default();

    let mut content_types_xml: Option<String> = None;
    for i in 0..src.len() {
        let mut entry = src.by_index(i).map_err(|e| e.to_string())?;
        let name = entry
            .name()
            .map_err(|e| format!("zip entry name: {e}"))?
            .into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|e| format!("{name}: {e}"))?;
        if name == "[Content_Types].xml" {
            content_types_xml = Some(String::from_utf8_lossy(&bytes).into_owned());
            continue; // re-emitted below with extra overrides
        }
        out.start_file(&name, options)
            .map_err(|e| format!("{name}: {e}"))?;
        out.write_all(&bytes).map_err(|e| e.to_string())?;
    }

    let mut extra_rows: Vec<String> = Vec::new();
    for p in extra_parts {
        let ct = pptx_content_type_for(&p.name);
        let row = format!(
            "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
            xml_escape(&p.name),
            xml_escape(&ct)
        );
        if !extra_rows.contains(&row) {
            extra_rows.push(row);
        }
    }
    extra_rows.sort();
    let base_types = content_types_xml.unwrap_or_else(|| {
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"></Types>"
            .to_string()
    });
    let merged = if base_types.trim_end().ends_with("</Types>") {
        let inner = &base_types[..base_types.rfind("</Types>").unwrap_or(base_types.len())];
        format!("{inner}{}</Types>", extra_rows.join(""))
    } else {
        base_types
    };
    out.start_file("[Content_Types].xml", options)
        .map_err(|e| e.to_string())?;
    out.write_all(merged.as_bytes())
        .map_err(|e| e.to_string())?;

    for p in extra_parts {
        let decoded = b64.decode(&p.data_base64).map_err(|e| e.to_string())?;
        out.start_file(&p.name, options)
            .map_err(|e| e.to_string())?;
        out.write_all(&decoded).map_err(|e| e.to_string())?;
    }
    out.finish()
        .map_err(|e| e.to_string())
        .map(|c| c.into_inner())
}

pub(crate) fn pptx_content_type_for(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "image/png".to_string()
    } else if lower.ends_with(".jpeg") || lower.ends_with(".jpg") {
        "image/jpeg".to_string()
    } else if lower.ends_with(".bin") {
        "application/vnd.openxmlformats-officedocument.oleObject".to_string()
    } else if lower.ends_with(".xml")
        || lower.contains("layout")
        || lower.contains("notesMaster")
        || lower.contains("handoutMaster")
    {
        "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml".to_string()
    } else {
        "application/xml".to_string()
    }
}

// ── WoSpreadsheet → ODS Converter ───────────────────────────────────

/// Parse a WoSpreadsheet cell reference (e.g., "A1", "B23") into (0-based column, 1-based row).
pub(crate) fn parse_wo_cell_ref(ref_str: &str) -> (u32, u32) {
    let mut col_part = String::new();
    let mut row_part = String::new();
    for ch in ref_str.chars() {
        if ch.is_ascii_uppercase() {
            col_part.push(ch);
        } else if ch.is_ascii_digit() {
            row_part.push(ch);
        }
    }
    let col = col_part
        .chars()
        .fold(0u32, |acc, c| acc * 26 + (c as u32 - b'A' as u32));
    let row = row_part.parse::<u32>().unwrap_or(1);
    (col, row)
}

// ── VSDX Visio Format Converters (VSDX ↔ WoVisioDiagram) ──────────

use wo_pdf::model::{
    PdfAnnotation as CorePdfAnnotation, PdfDocument as CorePdfDocument, PdfPage as CorePdfPage,
};
use wo_visio::{GeoSegment, VisioConnector, VisioDocument, VisioGeometry, VisioShape};

use crate::pdf_model::{WoPdfAnnotation, WoPdfDocument, WoPdfPage};
use crate::visio_model::{WoVisioConnector, WoVisioDiagram, WoVisioGeoSegment, WoVisioShape};

pub(crate) fn core_pdf_to_wo(core: &CorePdfDocument) -> WoPdfDocument {
    WoPdfDocument {
        version: core.version.clone(),
        page_count: core.page_count,
        title: core.metadata.title.clone(),
        author: core.metadata.author.clone(),
        subject: core.metadata.subject.clone(),
        creator: core.metadata.creator.clone(),
        producer: core.metadata.producer.clone(),
        pages: core.pages.iter().map(core_page_to_wo).collect(),
    }
}

pub(crate) fn wo_to_core_pdf(wo: &WoPdfDocument) -> CorePdfDocument {
    use wo_pdf::model::{PdfMetadata, XrefType};
    CorePdfDocument {
        version: wo.version.clone(),
        page_count: wo.page_count,
        metadata: PdfMetadata {
            title: wo.title.clone(),
            author: wo.author.clone(),
            subject: wo.subject.clone(),
            keywords: None,
            creator: wo.creator.clone(),
            producer: wo.producer.clone(),
            creation_date: None,
            modification_date: None,
        },
        pages: wo.pages.iter().map(wo_page_to_core).collect(),
        objects: Vec::new(),
        linearized: false,
        xref_type: XrefType::Unknown,
        encryption: None,
    }
}

pub(crate) fn core_page_to_wo(page: &CorePdfPage) -> WoPdfPage {
    WoPdfPage {
        number: page.number,
        width: page.width.unwrap_or(612.0) as f64,
        height: page.height.unwrap_or(792.0) as f64,
        text: page.text.clone(),
        rotation: page.rotation,
        annotations: page.annotations.iter().map(core_annot_to_wo).collect(),
    }
}

pub(crate) fn wo_page_to_core(page: &WoPdfPage) -> CorePdfPage {
    CorePdfPage {
        number: page.number,
        width: Some(page.width as f32),
        height: Some(page.height as f32),
        text: page.text.clone(),
        rotation: page.rotation,
        annotations: page.annotations.iter().map(wo_annot_to_core).collect(),
    }
}

pub(crate) fn core_annot_to_wo(annot: &CorePdfAnnotation) -> WoPdfAnnotation {
    WoPdfAnnotation {
        subtype: annot.subtype.clone(),
        rect: [
            annot.rect[0] as f64,
            annot.rect[1] as f64,
            annot.rect[2] as f64,
            annot.rect[3] as f64,
        ],
        contents: annot.contents.clone(),
        author: annot.author.clone(),
        modified: annot.modified.clone(),
        quad_points: match &annot.quad_points {
            Some(points) => points.iter().map(|v| *v as f64).collect(),
            None => Vec::new(),
        },
        color: annot
            .color
            .map(|c| vec![c[0] as f64, c[1] as f64, c[2] as f64])
            .unwrap_or_default(),
        opacity: annot.opacity.map(|v| v as f64),
        open: annot.open,
        name: annot.name.clone(),
        border: match &annot.border {
            Some(b) => b.iter().map(|v| *v as f64).collect(),
            None => Vec::new(),
        },
    }
}

pub(crate) fn wo_annot_to_core(annot: &WoPdfAnnotation) -> CorePdfAnnotation {
    let quad_points = if annot.quad_points.is_empty() {
        None
    } else {
        Some(annot.quad_points.iter().map(|v| *v as f32).collect())
    };
    let border = if annot.border.is_empty() {
        None
    } else {
        Some(annot.border.iter().map(|v| *v as f32).collect())
    };
    CorePdfAnnotation {
        subtype: annot.subtype.clone(),
        rect: [
            annot.rect[0] as f32,
            annot.rect[1] as f32,
            annot.rect[2] as f32,
            annot.rect[3] as f32,
        ],
        contents: annot.contents.clone(),
        author: annot.author.clone(),
        modified: annot.modified.clone(),
        quad_points,
        color: if annot.color.len() >= 3 {
            Some([
                annot.color[0] as f32,
                annot.color[1] as f32,
                annot.color[2] as f32,
            ])
        } else {
            None
        },
        opacity: annot.opacity.map(|v| v as f32),
        open: annot.open,
        name: annot.name.clone(),
        border,
    }
}

/// Convert WoVisioDiagram back to the wo-visio VisioDocument model.
pub(crate) fn wo_diagram_to_visio(wo: &WoVisioDiagram) -> VisioDocument {
    use wo_visio::{VisioDocument, VisioPage, VisioProperties};

    VisioDocument {
        version: wo.version.clone(),
        properties: VisioProperties {
            title: wo.title.clone(),
            subject: None,
            creator: wo.creator.clone(),
            description: wo.description.clone(),
        },
        pages: wo
            .pages
            .iter()
            .map(|p| VisioPage {
                id: p.id.clone(),
                name: p.name.clone(),
                width: p.width,
                height: p.height,
                shapes: p.shapes.iter().map(wo_shape_to_visio).collect(),
                connectors: p.connectors.iter().map(wo_connector_to_visio).collect(),
                background_page_id: p.background_page_id.clone(),
            })
            .collect(),
        masters: vec![],
        theme_colors: vec![],
    }
}

/// Convert a WoVisioShape back to VisioShape.
pub(crate) fn wo_shape_to_visio(s: &WoVisioShape) -> VisioShape {
    use wo_visio::VisioFormatting;

    VisioShape {
        id: s.id.clone(),
        name: s.name.clone(),
        unique_id: None,
        master_id: None,
        x: s.x,
        y: s.y,
        width: s.width,
        height: s.height,
        rotation: s.rotation,
        text: s.text.clone(),
        fill_color: s.fill_color.clone(),
        fill_foreground: None,
        fill_background: None,
        stroke_color: s.stroke_color.clone(),
        stroke_width: s.stroke_width,
        stroke_pattern: None,
        shadow_color: None,
        shadow_offset_x: None,
        shadow_offset_y: None,
        layer_member: None,
        geometry: s.geometry.as_ref().map(|g| VisioGeometry {
            width: 0.0,
            height: 0.0,
            segments: g.segments.iter().map(wo_geoseg_to_visio).collect(),
        }),
        sub_shapes: s.sub_shapes.iter().map(wo_shape_to_visio).collect(),
        style: None,
        formatting: if s.font_size.is_some()
            || s.font_color.is_some()
            || s.bold.is_some()
            || s.italic.is_some()
            || s.underline.is_some()
        {
            Some(VisioFormatting {
                font: None,
                font_size: s.font_size,
                font_color: s.font_color.clone(),
                italic: s.italic,
                bold: s.bold,
                underline: s.underline,
                align_horizontal: None,
                align_vertical: None,
                tlbr: None,
            })
        } else {
            None
        },
    }
}

/// Convert a WoVisioGeoSegment back to GeoSegment.
pub(crate) fn wo_geoseg_to_visio(seg: &WoVisioGeoSegment) -> GeoSegment {
    match *seg {
        WoVisioGeoSegment::MoveTo { x, y } => GeoSegment::MoveTo { x, y },
        WoVisioGeoSegment::LineTo { x, y } => GeoSegment::LineTo { x, y },
        WoVisioGeoSegment::ArcTo { x, y } => GeoSegment::ArcTo {
            x,
            y,
            a: 0.0,
            b: 0.0,
            c: 0.0,
        },
        WoVisioGeoSegment::EllipticalArcTo { x, y } => GeoSegment::EllipticalArcTo {
            x,
            y,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            d: 0.0,
        },
        WoVisioGeoSegment::BezierTo { x, y } => GeoSegment::BezierTo {
            x,
            y,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            d: 0.0,
        },
        WoVisioGeoSegment::PolylineTo { x, y, ref points } => GeoSegment::PolylineTo {
            x,
            y,
            points: points.clone(),
        },
        WoVisioGeoSegment::Rectangle { w, h } => GeoSegment::Rectangle { w, h },
        WoVisioGeoSegment::Ellipse { x, y, cx, cy } => GeoSegment::Ellipse { x, y, cx, cy },
        WoVisioGeoSegment::InfiniteLine { x1, y1, x2, y2 } => {
            GeoSegment::InfiniteLine { x1, y1, x2, y2 }
        }
        WoVisioGeoSegment::NURBSTo {
            x,
            y,
            ref knots,
            ref weights,
        } => GeoSegment::NURBSTo {
            x,
            y,
            knots: knots.clone(),
            weights: weights.clone(),
        },
        WoVisioGeoSegment::SplineStart {
            x,
            y,
            degree,
            ref knots,
        } => GeoSegment::SplineStart {
            x,
            y,
            degree,
            knots: knots.clone(),
        },
    }
}

/// Convert a WoVisioConnector back to VisioConnector.
pub(crate) fn wo_connector_to_visio(c: &WoVisioConnector) -> VisioConnector {
    VisioConnector {
        id: c.id.clone(),
        name: c.name.clone(),
        from_shape_id: c.from_shape_id.clone(),
        to_shape_id: c.to_shape_id.clone(),
        from_connection: None,
        to_connection: None,
        arrow_type: None,
        routing_style: None,
        geometry: None,
        text: c.text.clone(),
    }
}

// ── ILVL-NESTING: real nested <ol>/<ul> in the HTML projection ──────
//
// The wo-html document AST models list items as inline runs only
// (`ListItem { content: Vec<InlineElement> }`), so a docx list whose
// paragraphs carry w:ilvl 0..N cannot be expressed as nested list blocks
// in the AST. Both conversion directions bridge through a private-use
// depth sentinel on the item content instead:
//
//   docx -> html: docx_body_to_html_blocks prefixes items deeper than
//   level 0 with `ilvl_marks(ilvl)`; nest_list_markup() (run by the
//   docx->html emitter) rewrites the flat serialized <ul>/<ol> into
//   genuinely nested markup and strips the sentinels.
//
//   html -> docx: flatten_nested_list_markup() (run before the wo-html
//   parse, which silently drops a sub-list inside <li>) hoists nested
//   <li> items out into flat sibling lists, prefixing each displaced
//   item with its absolute depth sentinel; the list -> docx arms read
//   the sentinel back into w:ilvl via split_ilvl_marker().
//
// U+E000 is private-use area: it never occurs in ordinary documents, is
// left untouched by the HTML/XML escapers, and every emitter path sweeps
// stray sentinels out of the final markup. Flat (ilvl 0 only) documents
// carry no sentinel at all and convert byte-identically to before.
pub(crate) const ILVL_MARK: char = '\u{E000}';

/// The depth sentinel text for a list item at `depth` (one mark per level).
pub(crate) fn ilvl_marks(depth: usize) -> String {
    std::iter::repeat_n(ILVL_MARK, depth).collect()
}

/// Splits a list item's inline content into its nesting depth (the count of
/// leading U+E000 marks on the first Text inline) and the content with the
/// marker removed.
pub(crate) fn split_ilvl_marker(content: &[InlineElement]) -> (usize, Vec<InlineElement>) {
    let mut out = content.to_vec();
    let mut depth = 0usize;
    let mut stripped = false;
    if let Some(InlineElement::Text { text, .. }) = out.first_mut() {
        let marks = text.chars().take_while(|&c| c == ILVL_MARK).count();
        if marks > 0 {
            depth = marks;
            *text = text.chars().skip(marks).collect();
            stripped = true;
        }
    }
    if stripped {
        // A pure-marker item leaves an empty Text inline behind; drop it.
        if let Some(InlineElement::Text { text, .. }) = out.first() {
            if text.is_empty() {
                out.remove(0);
            }
        }
    }
    (depth, out)
}

// ── token scanner shared by both passes ─────────────────────────────

/// One HTML tag seen by the ILVL-NESTING scanners: lowercased name, whether
/// it is a close tag, and the absolute index just past the tag's `>`.
struct IlvlTag {
    name: String,
    is_close: bool,
    end: usize,
}

/// Recognizes `<name ...>` / `</name>` at `start`. Returns `None` when the
/// slice does not start with a tag-shaped token.
fn ilvl_tag_at(s: &str, start: usize) -> Option<IlvlTag> {
    let b = s.as_bytes();
    if b.get(start) != Some(&b'<') {
        return None;
    }
    let mut j = start + 1;
    let is_close = b.get(j) == Some(&b'/');
    if is_close {
        j += 1;
    }
    let name_start = j;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b':' || b[j] == b'-') {
        j += 1;
    }
    if j == name_start {
        return None;
    }
    let name = s[name_start..j].to_ascii_lowercase();
    let gt = s[j..].find('>')?;
    Some(IlvlTag {
        name,
        is_close,
        end: j + gt + 1,
    })
}

fn ilvl_is_list_tag(name: &str) -> bool {
    name == "ul" || name == "ol"
}

// ── docx -> html: re-nest the flat serialized projection ────────────

/// One flattened `<li>` captured from serialized output: absolute nesting
/// depth and the raw inner markup with the depth sentinel removed.
struct IlvlFlatLi {
    depth: usize,
    inner: String,
}

/// ILVL-NESTING docx->html: rewrites the flat serialized list blocks (whose
/// deeper items carry the U+E000 depth sentinel) into genuinely nested
/// <ol>/<ul> markup, stripping every sentinel. Input without sentinels is
/// returned unchanged, so flat lists stay byte-identical.
pub(crate) fn nest_list_markup(html: &str) -> String {
    if !html.contains(ILVL_MARK) {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len() + 64);
    let mut copied = 0usize;
    let mut i = 0usize;
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            i += 1;
            continue;
        };
        if !t.is_close && ilvl_is_list_tag(&t.name) {
            // A root list: copy the prefix, emit its open tag verbatim
            // (keeps id/style/start attrs), then re-render the items with
            // real nesting.
            out.push_str(&html[copied..i]);
            out.push_str(&html[i..t.end]);
            let (items, next) = ilvl_capture_flat_items(html, t.end, &t.name);
            out.push_str(&ilvl_render_nested(&items, &t.name));
            copied = next;
            i = next;
            continue;
        }
        i = t.end;
    }
    out.push_str(&html[copied.min(html.len())..]);
    // Defensive sweep: header/footer furniture lists are converted through
    // the same block pipeline but nested outside the body walk above; and
    // any other stray sentinel must never reach the emitted markup.
    if out.contains(ILVL_MARK) {
        out.retain(|c| c != ILVL_MARK);
    }
    out
}

/// Captures the `<li>` items of one serialized list whose open tag ends at
/// `start`; returns them plus the index just past the list's close tag.
fn ilvl_capture_flat_items(html: &str, start: usize, tag: &str) -> (Vec<IlvlFlatLi>, usize) {
    let mut items = Vec::new();
    let mut i = start;
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            i += 1;
            continue;
        };
        if t.is_close && t.name == tag {
            return (items, t.end);
        }
        if !t.is_close && t.name == "li" {
            let (inner, next) = ilvl_capture_li_inner(html, t.end);
            let marks = inner.chars().take_while(|&c| c == ILVL_MARK).count();
            items.push(IlvlFlatLi {
                depth: marks,
                inner: inner[marks * ILVL_MARK.len_utf8()..].to_string(),
            });
            i = next;
            continue;
        }
        i = t.end;
    }
    (items, html.len())
}

/// Captures one `<li>` inner as raw markup up to its matching `</li>`
/// (nested `<li>`s inside list markup are tolerated and kept inside).
fn ilvl_capture_li_inner(html: &str, start: usize) -> (String, usize) {
    let mut li_depth = 1usize;
    let mut i = start;
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            let ch = html[i..].chars().next().unwrap();
            i += ch.len_utf8();
            continue;
        };
        if t.name == "li" {
            if t.is_close {
                li_depth -= 1;
                if li_depth == 0 {
                    return (html[start..i].to_string(), t.end);
                }
            } else {
                li_depth += 1;
            }
        }
        i = t.end;
    }
    (html[start..].to_string(), html.len())
}

/// Renders captured flat items as genuinely nested `<tag>` markup: an item
/// at depth d nests inside d open sub-lists of the same tag. The flat
/// (depth-0-only) rendering is byte-identical to the wo-html serializer's
/// own list format.
fn ilvl_render_nested(items: &[IlvlFlatLi], tag: &str) -> String {
    let mut out = String::new();
    // open[d]: whether an <li> is currently open at depth d (d = 0 is the
    // root list's own level).
    let mut open: Vec<bool> = vec![false];
    let indent = |d: usize| "  ".repeat(d + 1);

    for it in items {
        // docx w:ilvl is a u8; clamp pathological sentinels.
        let d = it.depth.min(u8::MAX as usize);
        while open.len() - 1 < d {
            // Descend: the sub-list nests inside the still-open parent li.
            out.push('\n');
            out.push_str(&indent(open.len() - 1));
            out.push('<');
            out.push_str(tag);
            out.push('>');
            open.push(false);
        }
        while open.len() - 1 > d {
            // Ascend: close this level's li and list, then the parent li
            // that wrapped the closed sub-list (inline, HTML idiom).
            let lvl = open.len() - 1;
            if open[lvl] {
                out.push_str("</li>");
                open[lvl] = false;
            }
            out.push('\n');
            out.push_str(&indent(lvl - 1));
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
            if *open.last().unwrap() {
                out.push_str("</li>");
                *open.last_mut().unwrap() = false;
            }
            open.pop();
        }
        if *open.last().unwrap() {
            out.push_str("</li>");
            *open.last_mut().unwrap() = false;
        }
        out.push('\n');
        out.push_str(&indent(d));
        out.push_str("<li>");
        out.push_str(&it.inner);
        *open.last_mut().unwrap() = true;
    }
    while open.len() > 1 {
        let lvl = open.len() - 1;
        if open[lvl] {
            out.push_str("</li>");
            open[lvl] = false;
        }
        out.push('\n');
        out.push_str(&indent(lvl - 1));
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
        if *open.last().unwrap() {
            out.push_str("</li>");
            *open.last_mut().unwrap() = false;
        }
        open.pop();
    }
    if open[0] {
        out.push_str("</li>");
    }
    out.push('\n');
    out.push_str("</");
    out.push_str(tag);
    out.push_str(">\n");
    out
}

// ── html -> docx: flatten nested markup before the parse ────────────

/// True when the markup nests one list inside another (a sub-<ol>/<ul>
/// inside an <li> or inside an open list region).
fn ilvl_has_nested_lists(html: &str) -> bool {
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            i += 1;
            continue;
        };
        if ilvl_is_list_tag(&t.name) {
            if t.is_close {
                depth = depth.saturating_sub(1);
            } else {
                depth += 1;
                if depth >= 2 {
                    return true;
                }
            }
        }
        i = t.end;
    }
    false
}

/// ILVL-NESTING html->docx: hoists nested <li> items out of their parent
/// lists into flat sibling lists, prefixing each displaced item with its
/// absolute depth sentinel so the list -> docx arms rebuild w:ilvl.
/// Markup without nesting returns None (parse the input unchanged —
/// byte-identical behavior for flat lists).
pub(crate) fn flatten_nested_list_markup(html: &str) -> Option<String> {
    if !ilvl_has_nested_lists(html) {
        return None;
    }
    let mut out = String::with_capacity(html.len() + 64);
    let mut copied = 0usize;
    let mut i = 0usize;
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            i += 1;
            continue;
        };
        if !t.is_close && ilvl_is_list_tag(&t.name) {
            // Each root list region is rewritten once, wholesale.
            let mut items: Vec<(usize, String, String)> = Vec::new(); // (depth, inner, source tag)
            let next = ilvl_collect_region(html, t.end, &t.name, 0, &mut items);
            out.push_str(&html[copied..i]);
            ilvl_emit_flattened(&mut out, &html[i..t.end], &t.name, &items);
            copied = next;
            i = next;
            continue;
        }
        i = t.end;
    }
    out.push_str(&html[copied.min(html.len())..]);
    Some(out)
}

/// Collects the flattened (depth, inner, source tag) items of one list
/// region whose open tag ends at `start`; nested sub-regions recurse with
/// depth + 1. Returns the index just past the region's close tag.
fn ilvl_collect_region(
    html: &str,
    start: usize,
    tag: &str,
    depth: usize,
    items: &mut Vec<(usize, String, String)>,
) -> usize {
    let mut i = start;
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            i += 1;
            continue;
        };
        if t.is_close {
            if t.name == tag {
                return t.end;
            }
            i = t.end; // stray </li> / </other>: skip
            continue;
        }
        if t.name == "li" {
            i = ilvl_capture_li(html, t.end, depth, tag, items);
            continue;
        }
        if ilvl_is_list_tag(&t.name) {
            let nested_tag = t.name.clone();
            i = ilvl_collect_region(html, t.end, &nested_tag, depth + 1, items);
            continue;
        }
        i = t.end;
    }
    html.len()
}

/// Captures one `<li>` at `depth` into `items`, stopping at the li's close;
/// a nested list region inside the li is recursed into (its items land at
/// depth + 1) and any trailing li content becomes its own item.
fn ilvl_capture_li(
    html: &str,
    start: usize,
    depth: usize,
    tag: &str,
    items: &mut Vec<(usize, String, String)>,
) -> usize {
    let mut seg_start = start;
    let mut i = start;
    let flush = |items: &mut Vec<(usize, String, String)>, seg: &str| {
        // Leading/trailing whitespace of an li's text is insignificant in
        // this projection; trimming keeps the rebuilt runs clean when the
        // nested markup was pretty-printed (newline + indent before a
        // sub-list).
        let seg = seg.trim();
        if !seg.is_empty() {
            items.push((depth, seg.to_string(), tag.to_string()));
        }
    };
    while i < html.len() {
        let Some(t) = ilvl_tag_at(html, i) else {
            let ch = html[i..].chars().next().unwrap();
            i += ch.len_utf8();
            continue;
        };
        if t.is_close {
            if t.name == "li" {
                flush(items, &html[seg_start..i]);
                return t.end;
            }
            if t.name == tag {
                // Region closed with the li left open: flush and let the
                // region collector consume the close tag.
                flush(items, &html[seg_start..i]);
                return i;
            }
            i = t.end;
            continue;
        }
        if t.name == "li" {
            // Unclosed previous li: flush and let the collector parse this
            // one as a sibling.
            flush(items, &html[seg_start..i]);
            return i;
        }
        if ilvl_is_list_tag(&t.name) {
            flush(items, &html[seg_start..i]);
            let nested_tag = t.name.clone();
            i = ilvl_collect_region(html, t.end, &nested_tag, depth + 1, items);
            seg_start = i;
            continue;
        }
        i = t.end;
    }
    flush(items, &html[seg_start..]);
    html.len()
}

/// Emits a list region flattened into sibling single-level lists: items are
/// grouped into consecutive runs of equal source tag; the first run reuses
/// the root open tag verbatim (its id/style/start attrs), later runs get a
/// bare tag. Items at depth > 0 carry the depth sentinel so the docx list
/// arms rebuild w:ilvl.
fn ilvl_emit_flattened(
    out: &mut String,
    root_open_tag: &str,
    root_tag: &str,
    items: &[(usize, String, String)],
) {
    let mut idx = 0usize;
    let mut first_run = true;
    while idx < items.len() {
        let run_tag = items[idx].2.clone();
        let run_start = idx;
        while idx < items.len() && items[idx].2 == run_tag {
            idx += 1;
        }
        if first_run && run_tag == root_tag {
            out.push_str(root_open_tag);
        } else {
            out.push('<');
            out.push_str(&run_tag);
            out.push('>');
        }
        for (depth, inner, _) in &items[run_start..idx] {
            out.push_str("\n  <li>");
            if *depth > 0 {
                out.push_str(&ilvl_marks(*depth));
            }
            out.push_str(inner);
            out.push_str("</li>");
        }
        out.push_str("\n</");
        out.push_str(&run_tag);
        out.push_str(">\n");
        first_run = false;
    }
}

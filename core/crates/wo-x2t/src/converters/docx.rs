//! DOCX family converters (DOCX -> TXT/HTML/ODT, TXT/HTML/Word 2003 XML -> DOCX).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;

use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{HtmlBody, HtmlDocument, HtmlHead};
use wo_html::{HtmlParser, HtmlSerializer};

use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::{TxtParser, TxtSerializer};

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph, DocxRun, HeaderFooter, OoxmlDocument, OoxmlFormat,
};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

/// Converts DOCX → plain text.
pub struct DocxToTxtConverter;

impl FormatConverter for DocxToTxtConverter {
    fn source_format(&self) -> &str {
        "docx"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OoxmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let lines = docx_body_to_text_lines(&doc);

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

/// Converts DOCX → HTML.
pub struct DocxToHtmlConverter;

impl FormatConverter for DocxToHtmlConverter {
    fn source_format(&self) -> &str {
        "docx"
    }

    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OoxmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let html_doc = HtmlDocument {
            doc_type: Some("html".into()),
            html_attributes: Vec::new(),
            head: HtmlHead {
                title: doc.core_properties.title.clone(),
                meta: Vec::new(),
                styles: Vec::new(),
                links: Vec::new(),
            },
            body: HtmlBody {
                elements: docx_body_to_html_blocks(&doc),
            },
        };

        let html_string = HtmlSerializer::new().serialize(&html_doc);
        let html_string = wrap_furniture(&doc, html_string);
        // ILVL-NESTING: the flat serialized list blocks carry per-item depth
        // sentinels; re-nest them into real nested <ol>/<ul> markup (a no-op
        // for flat documents, which carry no sentinel).
        let html_string = nest_list_markup(&html_string);
        Ok(html_string.into_bytes())
    }
}

/// Page furniture: emit the editor dialect — `<header class="page-header">`
/// as the first body element and `<footer class="page-footer">` as the last
/// (matching the Python converter and editor.js flatHtml). The furniture
/// blocks are converted through the same block pipeline as the body.
fn wrap_furniture(doc: &OoxmlDocument, mut html: String) -> String {
    let body = match &doc.docx_body {
        Some(b) => b,
        None => return html,
    };
    let hf_inner = |hf: &Option<HeaderFooter>| -> Option<String> {
        let hf = hf.as_ref()?;
        if hf.blocks.is_empty() {
            return None;
        }
        let tmp = OoxmlDocument {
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
                blocks: hf.blocks.clone(),
                raw_sect_pr: None,
                header: None,
                footer: None,
                media: Vec::new(),
                image_rels: Vec::new(),
                hyperlink_rels: Vec::new(),
                footnotes_raw: None,
                comments: Vec::new(),
                comment_anchors: Vec::new(),
                numbering: None,
                bookmarks: Vec::new(),
                sdt_wraps: Vec::new(),
                unmanaged_parts: Vec::new(),
                shapes: Vec::new(),
                charts: Vec::new(),
            }),
        };
        let hd = HtmlDocument {
            doc_type: Some("html".into()),
            html_attributes: Vec::new(),
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: docx_body_to_html_blocks(&tmp),
            },
        };
        let s = HtmlSerializer::new().serialize(&hd);
        let start = s.find("<body>").map(|i| i + 6)?;
        let end = s.rfind("</body>")?;
        if end <= start {
            return None;
        }
        Some(s[start..end].trim().to_string())
    };

    if let Some(h) = hf_inner(&body.header) {
        if let Some(bp) = html.find("<body>") {
            html.insert_str(
                bp + 6,
                &format!("<header class=\"page-header\">{}</header>\n", h),
            );
        }
    }
    if let Some(f) = hf_inner(&body.footer) {
        if let Some(bp) = html.rfind("</body>") {
            html.insert_str(
                bp,
                &format!("<footer class=\"page-footer\">{}</footer>\n", f),
            );
        }
    }
    html
}

/// Converts plain text → DOCX.
pub struct TxtToDocxConverter;

impl FormatConverter for TxtToDocxConverter {
    fn source_format(&self) -> &str {
        "txt"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let txt_doc = TxtParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = txt_to_ooxml(&txt_doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts HTML → DOCX.
pub struct HtmlToDocxConverter;

impl FormatConverter for HtmlToDocxConverter {
    fn source_format(&self) -> &str {
        "html"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        // ILVL-NESTING: nested <ol>/<ul> markup must be flattened (with
        // per-item depth sentinels) before the wo-html parse, which drops a
        // sub-list inside <li>. No-op for flat input.
        let flattened = std::str::from_utf8(data)
            .ok()
            .and_then(flatten_nested_list_markup);
        let input: &[u8] = match &flattened {
            Some(flat) => flat.as_bytes(),
            None => data,
        };
        let html_doc = HtmlParser::new()
            .parse(input)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = html_to_ooxml(&html_doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts Word 2003 flat XML (WordML) → DOCX.
///
/// The input must be flat Word 2003 XML whose root is `w:wordDocument`
/// (local-name based, independent of the exact wordml namespace URL).
/// Non-Word XML is rejected loudly with a parse error naming the root that
/// was found — never silently converted into an empty DOCX.
pub struct Word2003XmlToDocxConverter;

impl FormatConverter for Word2003XmlToDocxConverter {
    fn source_format(&self) -> &str {
        "xml"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let xml = std::str::from_utf8(data).map_err(|_| {
            ConversionError::Parse("not Word 2003 XML: input is not valid UTF-8".to_string())
        })?;

        let root = next_xml_tag(xml, 0).ok_or_else(|| {
            ConversionError::Parse("not Word 2003 XML: no root element found".to_string())
        })?;
        if root.local_name != "wordDocument" {
            return Err(ConversionError::Parse(format!(
                "not Word 2003 XML: root is {}",
                root.raw_name
            )));
        }

        let ooxml_doc = word2003_xml_to_ooxml(extract_wordml_paragraphs(xml, &root));

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── Word 2003 flat XML (WordML) extraction ──────────────────────────

/// A located XML tag: `<name ...>`, `</name>`, or `<name ... />`.
struct XmlTag<'a> {
    raw_name: &'a str,
    local_name: &'a str,
    start: usize,
    end: usize,
    is_close: bool,
    is_self_closing: bool,
}

fn split_xml_local_name(raw: &str) -> &str {
    match raw.split_once(':') {
        Some((_, local)) => local,
        None => raw,
    }
}

/// Finds the next element tag at or after `from`, skipping XML declarations
/// (`<?...?>`), comments (`<!--...-->`), and doctypes (`<!...>`). Only ASCII
/// structural bytes are inspected, so multi-byte UTF-8 text content is safe.
fn next_xml_tag(s: &str, from: usize) -> Option<XmlTag<'_>> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if s[i..].starts_with("<!--") {
            let offset = s[i + 4..].find("-->")?;
            i += offset + 7;
            continue;
        }
        if s[i..].starts_with("<?") || s[i..].starts_with("<!") {
            let offset = s[i..].find('>')?;
            i += offset + 1;
            continue;
        }
        let mut j = i + 1;
        let is_close = bytes.get(j) == Some(&b'/');
        if is_close {
            j += 1;
        }
        let name_start = j;
        while j < bytes.len() && !matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/') {
            j += 1;
        }
        if j == name_start {
            i += 1;
            continue;
        }
        let raw_name = &s[name_start..j];
        let tag_end = j + s[j..].find('>')?;
        return Some(XmlTag {
            raw_name,
            local_name: split_xml_local_name(raw_name),
            start: i,
            end: tag_end + 1,
            is_close,
            is_self_closing: s[..=tag_end].ends_with("/>"),
        });
    }
    None
}

/// Finds the byte offset of the `<` of the close tag for `raw_name`, scanning
/// from `from`.
fn find_close_tag(s: &str, from: usize, raw_name: &str) -> Option<usize> {
    let mut pos = from;
    while let Some(tag) = next_xml_tag(s, pos) {
        if tag.is_close && tag.raw_name == raw_name {
            return Some(tag.start);
        }
        pos = tag.end;
    }
    None
}

/// Extracts the text of every `w:p` paragraph inside the `w:body` element, in
/// document order. Paragraph text is the concatenation of all `w:t` descendant
/// runs; matching is local-name based so wordml namespace URL variants and
/// prefix spellings do not matter.
fn extract_wordml_paragraphs(xml: &str, root: &XmlTag<'_>) -> Vec<String> {
    let mut pos = root.end;
    let body_open = loop {
        match next_xml_tag(xml, pos) {
            None => return Vec::new(),
            Some(tag) => {
                if !tag.is_close && tag.local_name == "body" {
                    break tag;
                }
                pos = tag.end;
            }
        }
    };
    if body_open.is_self_closing {
        return Vec::new();
    }

    let body_end = find_close_tag(xml, body_open.end, body_open.raw_name).unwrap_or(xml.len());

    let mut paragraphs = Vec::new();
    let mut pos = body_open.end;
    while pos < body_end {
        let Some(tag) = next_xml_tag(xml, pos) else {
            break;
        };
        if tag.start >= body_end {
            break;
        }
        if tag.is_close || tag.local_name != "p" {
            pos = tag.end;
            continue;
        }
        if tag.is_self_closing {
            paragraphs.push(String::new());
            pos = tag.end;
            continue;
        }
        let inner_end = find_close_tag(xml, tag.end, tag.raw_name).unwrap_or(body_end);
        paragraphs.push(extract_wordml_text(xml, tag.end, inner_end));
        pos = inner_end;
    }
    paragraphs
}

/// Concatenates the text of all `w:t` elements within `[from, to)`, resolving
/// the predefined XML entity references.
fn extract_wordml_text(s: &str, from: usize, to: usize) -> String {
    let mut text = String::new();
    let mut pos = from;
    while pos < to {
        let Some(tag) = next_xml_tag(s, pos) else {
            break;
        };
        if tag.start >= to {
            break;
        }
        pos = tag.end;
        if tag.is_close || tag.is_self_closing || tag.local_name != "t" {
            continue;
        }
        let close = find_close_tag(s, tag.end, tag.raw_name).unwrap_or(to);
        text.push_str(&xml_unescape(&s[tag.end..close]));
        pos = close;
    }
    text
}

fn xml_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let tail = &rest[idx + 1..];
        let semi = tail.find(';');
        let decoded = semi.and_then(|pos| match &tail[..pos] {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => None,
        });
        match (semi, decoded) {
            (Some(pos), Some(ch)) => {
                out.push(ch);
                rest = &tail[pos + 1..];
            }
            _ => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Builds an OOXML DOCX document from WordML paragraph texts, going through
/// the same `OoxmlSerializer` emission path as `txt_to_ooxml` (one plain DOCX
/// paragraph per source paragraph, no style/format mapping).
fn word2003_xml_to_ooxml(paragraphs: Vec<String>) -> OoxmlDocument {
    let docx_paragraphs: Vec<DocxParagraph> = paragraphs
        .into_iter()
        .map(|text| DocxParagraph {
            runs: vec![DocxRun {
                text,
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
        docx_body: Some(DocxBody::from_parts(docx_paragraphs, vec![])),
        xlsx_workbook: None,
    }
}

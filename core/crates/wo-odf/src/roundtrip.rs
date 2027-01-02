//! Roundtrip implementation for ODF format.
//!
//! Provides FormatRoundtrip trait implementation for testing
//! parse-serialize-parse cycles.

use std::cell::RefCell;

use wo_common::test_harness::FormatRoundtrip;
use wo_office_utils::ArchiveWriter;
use zip::CompressionMethod;

use crate::model::{OdfContent, OdfDocument, OdfManifestEntry, OdfType};
use crate::parser::OdfParser;

/// Roundtrip handler for ODF format.
///
/// Stores parsed document internally for serialization.
/// Uses interior mutability (RefCell) because FormatRoundtrip::parse takes &self.
pub struct OdfRoundtrip {
    doc: RefCell<Option<crate::model::OdfDocument>>,
}

impl OdfRoundtrip {
    /// Create a new roundtrip handler.
    pub fn new() -> Self {
        Self {
            doc: RefCell::new(None),
        }
    }
}

impl Default for OdfRoundtrip {
    fn default() -> Self {
        Self::new()
    }
}

impl OdfRoundtrip {
    fn create_manifest(&self, manifest: &[OdfManifestEntry]) -> String {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.2\">\n",
        );
        for entry in manifest {
            xml.push_str(&format!(
                " <manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{}\"/>\n",
                entry.full_path.as_deref().unwrap_or(&entry.path),
                entry
                    .media_type
                    .as_deref()
                    .unwrap_or("application/octet-stream")
            ));
        }
        xml.push_str("</manifest>");
        xml
    }

    fn create_content_xml(&self, doc: &OdfDocument) -> String {
        // Build a minimal valid content.xml from the parsed document
        let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");

        let doc_type_name = match doc.doc_type {
            OdfType::Text => "text",
            OdfType::Spreadsheet => "spreadsheet",
            OdfType::Presentation => "presentation",
            _ => "text",
        };

        xml.push_str(&format!(
            "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" office:version=\"{}\">\n",
            doc.version
        ));
        xml.push_str(" <office:body>\n");
        xml.push_str(&format!("  <office:{}>\n", doc_type_name));

        // Extract text content from the document
        if let OdfContent::Text { content, .. } = &doc.content {
            for item in content {
                match item {
                    crate::model::OdfTextContent::Paragraph(p) => {
                        xml.push_str(&format!("   <text:p>{}</text:p>\n", escape_xml(&p.text)));
                    }
                    crate::model::OdfTextContent::Heading(h) => {
                        xml.push_str(&format!(
                            "   <text:h text:outline-level=\"{}\">{}</text:h>\n",
                            h.level,
                            escape_xml(&h.text)
                        ));
                    }
                    _ => {}
                }
            }
        }

        xml.push_str(&format!("  </office:{}>\n", doc_type_name));
        xml.push_str(" </office:body>\n");
        xml.push_str("</office:document-content>");

        xml
    }
}

/// Escape XML special characters.
fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

impl FormatRoundtrip for OdfRoundtrip {
    fn parse(&self, data: &[u8]) -> Result<(), String> {
        let parser = OdfParser::new();
        let doc = parser.parse(data).map_err(|e| format!("{e}"))?;
        *self.doc.borrow_mut() = Some(doc);
        Ok(())
    }

    fn serialize(&self) -> Result<Vec<u8>, String> {
        let doc = self.doc.borrow();
        let doc = doc.as_ref().ok_or("No document parsed")?;

        // ODF is a ZIP-based format, serialize to ZIP archive
        let mut writer =
            ArchiveWriter::new().map_err(|e| format!("Failed to create ZIP writer: {}", e))?;

        // Write mimetype file (must be first, uncompressed in ODF spec)
        let mimetype = match doc.doc_type {
            OdfType::Text => "application/vnd.oasis.opendocument.text",
            OdfType::Spreadsheet => "application/vnd.oasis.opendocument.spreadsheet",
            OdfType::Presentation => "application/vnd.oasis.opendocument.presentation",
            _ => "application/vnd.oasis.opendocument.text",
        };
        writer
            .add_file_with_compression("mimetype", mimetype.as_bytes(), CompressionMethod::Stored)
            .map_err(|e| format!("Failed to write mimetype: {}", e))?;

        // Write META-INF/manifest.xml
        let manifest_xml = self.create_manifest(&doc.manifest);
        writer
            .add_file("META-INF/manifest.xml", manifest_xml.as_bytes())
            .map_err(|e| format!("Failed to write manifest: {}", e))?;

        // Write content.xml from serialized document
        let content_xml = self.create_content_xml(doc);
        writer
            .add_file("content.xml", content_xml.as_bytes())
            .map_err(|e| format!("Failed to write content: {}", e))?;

        writer
            .finish()
            .map_err(|e| format!("Failed to finish ZIP: {}", e))
    }
}

// ---------------------------------------------------------------------------
// Fidelity measurement (O-TESTS): per-property round-trip assertions.
//
// The 38 tests this file shipped with asserted NOTHING about formatting —
// that is the hole that let 20 of 29 probed attributes drop from the ODT
// path unnoticed. These tests drive the REAL pair (OdfSerializer ->
// OdfParser) property by property and fail naming the property AND the
// stage where it was lost (WRITTEN = the package does not carry it,
// PARSED = the reader cannot recover it). Paragraph / extended-span /
// hyperlink / list properties travel as style-table carriers
// (crate::styling) — the ODF-canonical mechanism the readers already use.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod fidelity_tests {
    use super::*;
    use crate::model::{
        OdfList, OdfListItem, OdfListType, OdfMetadata, OdfPageLayout, OdfStyle, OdfTextContent,
        TextHeading, TextParagraph, TextSpan, TextSpanField,
    };
    use crate::serializer::OdfSerializer;
    use crate::styling::{self, keys, ParagraphDirect};

    /// Serialize with the real serializer, return (package XML,
    /// re-parsed document). Any package the parser rejects panics with the
    /// parse error — an ODT the engine itself cannot re-open is the worst
    /// possible fidelity failure.
    fn roundtrip(doc: &OdfDocument) -> (String, OdfDocument) {
        let bytes = OdfSerializer::new()
            .serialize(doc)
            .expect("ODT fidelity: serializer failed to produce a package");
        let xml =
            zip_entry_text(&bytes, "content.xml") + "\n" + &zip_entry_text(&bytes, "styles.xml");
        let parsed = OdfParser::new()
            .parse(&bytes)
            .unwrap_or_else(|e| {
                panic!("ODT fidelity: the saved package does not re-parse ({e}) — the ODT open path is broken")
            });
        (xml, parsed)
    }

    fn zip_entry_text(bytes: &[u8], name: &str) -> String {
        use std::io::Read;
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).expect("ODT package must be a ZIP");
        let mut s = String::new();
        archive
            .by_name(name)
            .unwrap_or_else(|e| panic!("ODT package missing {name}: {e}"))
            .read_to_string(&mut s)
            .expect("entry text");
        s
    }

    fn text_doc(content: Vec<OdfTextContent>, styles: Vec<OdfStyle>) -> OdfDocument {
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
            styles,
            automatic_cell_styles: vec![],
        }
    }

    fn plain_span(text: &str) -> TextSpan {
        TextSpan {
            text: text.to_string(),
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
        }
    }

    fn styled_span(text: &str, style_name: &str) -> TextSpan {
        TextSpan {
            style_name: Some(style_name.to_string()),
            ..plain_span(text)
        }
    }

    fn para(text: &str, spans: Vec<TextSpan>, style_name: Option<&str>) -> TextParagraph {
        TextParagraph {
            text: text.to_string(),
            style_name: style_name.map(|s| s.to_string()),
            spans,
        }
    }

    fn top_paragraphs(doc: &OdfDocument) -> Vec<&TextParagraph> {
        let OdfContent::Text { content, .. } = &doc.content else {
            panic!("parsed document must have Text content");
        };
        content
            .iter()
            .filter_map(|item| match item {
                OdfTextContent::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// One stage check. Every failure names the property and the stage —
    /// WRITTEN (the package must carry it) or PARSED (the reader must
    /// recover it).
    fn assert_stage(prop: &str, stage: &str, ok: bool, detail: &str) {
        assert!(
            ok,
            "ODT fidelity [{prop}]: LOST at {stage} stage — {detail}"
        );
    }

    // ── character properties ───────────────────────────────────────────

    fn assert_char_prop(prop: &str, xml_contains: &str, f: impl Fn(&TextSpan) -> bool) {
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(para(
                "formatted",
                vec![TextSpan {
                    bold: prop == "bold",
                    italic: prop == "italic",
                    underline: prop == "underline",
                    strike: prop == "strikethrough",
                    color: (prop == "color").then(|| "#CC0000".to_string()),
                    ..plain_span("formatted")
                }],
                None,
            ))],
            vec![],
        );
        let (xml, parsed) = roundtrip(&doc);
        assert_stage(
            prop,
            "WRITTEN",
            xml.contains(xml_contains),
            "content.xml/styles.xml must carry the formatting the span model holds",
        );
        let parsed_spans = top_paragraphs(&parsed)
            .into_iter()
            .flat_map(|p| p.spans.iter())
            .collect::<Vec<_>>();
        assert_stage(
            prop,
            "PARSED",
            !parsed_spans.is_empty(),
            "the reader must produce the span back",
        );
        assert_stage(
            prop,
            "PARSED",
            parsed_spans.iter().all(|s| f(s)),
            "the re-opened span must hold the property",
        );
    }

    #[test]
    fn fidelity_char_bold_roundtrips() {
        assert_char_prop("bold", "fo:font-weight=\"bold\"", |s| s.bold);
    }

    #[test]
    fn fidelity_char_italic_roundtrips() {
        assert_char_prop("italic", "fo:font-style=\"italic\"", |s| s.italic);
    }

    #[test]
    fn fidelity_char_underline_roundtrips() {
        assert_char_prop("underline", "style:text-underline-style=\"solid\"", |s| {
            s.underline
        });
    }

    #[test]
    fn fidelity_char_strikethrough_roundtrips() {
        assert_char_prop(
            "strikethrough",
            "style:text-line-through-style=\"solid\"",
            |s| s.strike,
        );
    }

    #[test]
    fn fidelity_char_color_roundtrips() {
        assert_char_prop("color", "fo:color=\"#CC0000\"", |s| {
            s.color.as_deref() == Some("#CC0000")
        });
    }

    /// Font size has no typed TextSpan slot; it travels on a `text`
    /// carrier referenced by the span.
    #[test]
    fn fidelity_char_font_size_roundtrips() {
        let carrier = styling::carrier(
            "TS1",
            styling::FAMILY_TEXT,
            None,
            vec![(keys::FONT_SIZE.to_string(), "14pt".to_string())],
        );
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(para(
                "big",
                vec![styled_span("big", "TS1")],
                None,
            ))],
            vec![carrier],
        );
        let (xml, parsed) = roundtrip(&doc);
        assert_stage(
            "font-size",
            "WRITTEN",
            xml.contains("fo:font-size=\"14pt\""),
            "styles.xml must carry the carrier's fo:font-size",
        );
        let parsed_span = &top_paragraphs(&parsed)[0].spans[0];
        let name = parsed_span.style_name.clone().unwrap_or_default();
        assert_stage(
            "font-size",
            "PARSED",
            !name.is_empty(),
            "the span must keep its style reference through the parse",
        );
        let direct = styling::span_direct_from_styles(&parsed.styles, Some(&name))
            .unwrap_or_else(|| {
                panic!("ODT fidelity [font-size]: LOST at PARSED stage — style table carries no font-size for {name}")
            });
        assert_stage(
            "font-size",
            "PARSED",
            direct.font_size.as_deref() == Some("14pt"),
            "the resolved font-size must be 14pt",
        );
    }

    // ── paragraph properties (carriers) ────────────────────────────────

    fn assert_para_prop(prop: &str, direct: ParagraphDirect, xml_needles: &[&str]) {
        let style = direct.to_style("P1", Some("Normal"));
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(para(
                "styled",
                vec![plain_span("styled")],
                Some("P1"),
            ))],
            vec![style],
        );
        let (xml, parsed) = roundtrip(&doc);
        for needle in xml_needles {
            assert_stage(
                prop,
                "WRITTEN",
                xml.contains(needle),
                &format!("the package must carry the property (missing: {needle})"),
            );
        }
        let parsed_para = top_paragraphs(&parsed)[0];
        let back = styling::paragraph_direct_from_styles(&parsed.styles, parsed_para.style_name.as_deref())
            .unwrap_or_else(|| {
                panic!("ODT fidelity [{prop}]: LOST at PARSED stage — style table carries no paragraph formatting for {:?}",
                    parsed_para.style_name)
            });
        assert_stage(
            prop,
            "PARSED",
            back == direct,
            "resolved paragraph formatting {back:?} must equal the source {direct:?}",
        );
    }

    #[test]
    fn fidelity_para_text_align_roundtrips() {
        for (value, needle) in [
            ("left", "fo:text-align=\"left\""),
            ("center", "fo:text-align=\"center\""),
            ("end", "fo:text-align=\"end\""),
            ("justify", "fo:text-align=\"justify\""),
        ] {
            let prop = format!("text-align={value}");
            assert_para_prop(
                &prop,
                ParagraphDirect {
                    text_align: Some(value.to_string()),
                    ..ParagraphDirect::default()
                },
                &[needle],
            );
        }
    }

    #[test]
    fn fidelity_para_indent_left_roundtrips() {
        assert_para_prop(
            "indent-left (fo:margin-left)",
            ParagraphDirect {
                margin_left: Some("1.27cm".to_string()),
                ..ParagraphDirect::default()
            },
            &["fo:margin-left=\"1.27cm\""],
        );
    }

    #[test]
    fn fidelity_para_indent_first_line_roundtrips() {
        assert_para_prop(
            "indent-first-line (fo:text-indent)",
            ParagraphDirect {
                text_indent: Some("0.635cm".to_string()),
                ..ParagraphDirect::default()
            },
            &["fo:text-indent=\"0.635cm\""],
        );
    }

    #[test]
    fn fidelity_para_indent_hanging_roundtrips() {
        assert_para_prop(
            "indent-hanging (margin-left + negative text-indent)",
            ParagraphDirect {
                margin_left: Some("1.27cm".to_string()),
                text_indent: Some("-0.635cm".to_string()),
                ..ParagraphDirect::default()
            },
            &["fo:margin-left=\"1.27cm\"", "fo:text-indent=\"-0.635cm\""],
        );
    }

    #[test]
    fn fidelity_para_spacing_before_after_roundtrips() {
        assert_para_prop(
            "spacing-before/after (fo:margin-top/bottom)",
            ParagraphDirect {
                margin_top: Some("0.254cm".to_string()),
                margin_bottom: Some("0.508cm".to_string()),
                ..ParagraphDirect::default()
            },
            &["fo:margin-top=\"0.254cm\"", "fo:margin-bottom=\"0.508cm\""],
        );
    }

    #[test]
    fn fidelity_para_line_spacing_and_rules_roundtrips() {
        for (key, value, needle, prop) in [
            (
                keys::LINE_SPACING,
                "150%",
                "style:line-spacing=\"150%\"",
                "line-spacing Auto",
            ),
            (
                keys::LINE_HEIGHT_EXACT,
                "18pt",
                "fo:line-height=\"18pt\"",
                "line-spacing Exact",
            ),
            (
                keys::LINE_HEIGHT_AT_LEAST,
                "15pt",
                "style:line-height-at-least=\"15pt\"",
                "line-spacing AtLeast",
            ),
        ] {
            assert_para_prop(
                prop,
                ParagraphDirect {
                    line_height: Some((key.to_string(), value.to_string())),
                    ..ParagraphDirect::default()
                },
                &[needle],
            );
        }
    }

    #[test]
    fn fidelity_para_keep_next_roundtrips() {
        assert_para_prop(
            "keep-next (fo:keep-with-next)",
            ParagraphDirect {
                keep_with_next: true,
                ..ParagraphDirect::default()
            },
            &["fo:keep-with-next=\"always\""],
        );
    }

    #[test]
    fn fidelity_para_keep_lines_roundtrips() {
        assert_para_prop(
            "keep-lines (fo:keep-together)",
            ParagraphDirect {
                keep_together: true,
                ..ParagraphDirect::default()
            },
            &["fo:keep-together=\"always\""],
        );
    }

    #[test]
    fn fidelity_para_widow_control_roundtrips() {
        assert_para_prop(
            "widow-control on (widows/orphans 2)",
            ParagraphDirect {
                widow_control: Some(true),
                ..ParagraphDirect::default()
            },
            &["fo:widows=\"2\"", "fo:orphans=\"2\""],
        );
        assert_para_prop(
            "widow-control off (widows/orphans 1)",
            ParagraphDirect {
                widow_control: Some(false),
                ..ParagraphDirect::default()
            },
            &["fo:widows=\"1\"", "fo:orphans=\"1\""],
        );
    }

    #[test]
    fn fidelity_para_page_break_before_roundtrips() {
        assert_para_prop(
            "page-break-before (fo:break-before)",
            ParagraphDirect {
                break_before_page: true,
                ..ParagraphDirect::default()
            },
            &["fo:break-before=\"page\""],
        );
    }

    // ── page flow: outline level (headings) ────────────────────────────

    #[test]
    fn fidelity_outline_level_roundtrips_through_headings() {
        let doc = text_doc(
            (1..=3)
                .map(|level| {
                    OdfTextContent::Heading(TextHeading {
                        text: format!("H{level}"),
                        level,
                        style_name: None,
                        spans: vec![],
                    })
                })
                .collect(),
            vec![],
        );
        let (xml, parsed) = roundtrip(&doc);
        assert_stage(
            "outline-level",
            "WRITTEN",
            xml.contains("text:outline-level=\"1\"")
                && xml.contains("text:outline-level=\"2\"")
                && xml.contains("text:outline-level=\"3\""),
            "text:h elements must carry their outline level",
        );
        let OdfContent::Text { content, .. } = &parsed.content else {
            panic!("parsed document must have Text content");
        };
        let levels: Vec<u32> = content
            .iter()
            .filter_map(|item| match item {
                OdfTextContent::Heading(h) => Some(h.level),
                _ => None,
            })
            .collect();
        assert_stage(
            "outline-level",
            "PARSED",
            levels == vec![1, 2, 3],
            "re-opened heading levels {levels:?} must equal the source [1, 2, 3]",
        );
    }

    // ── runs: vertical alignment + hyperlinks ──────────────────────────

    /// applyHeading2-styled-run: a heading carries styled spans (text:span
    /// children inside text:h). Both stages: the package must carry the
    /// spans inside the heading, the reader must hand them back.
    #[test]
    fn fidelity_heading_styled_run_roundtrips() {
        let doc = text_doc(
            vec![OdfTextContent::Heading(TextHeading {
                text: "loud calm".to_string(),
                level: 2,
                style_name: None,
                spans: vec![
                    TextSpan {
                        bold: true,
                        color: Some("#CC0000".to_string()),
                        ..plain_span("loud")
                    },
                    TextSpan {
                        italic: true,
                        ..plain_span("calm")
                    },
                ],
            })],
            vec![],
        );
        let (xml, parsed) = roundtrip(&doc);
        assert_stage(
            "applyHeading2-styled-run",
            "WRITTEN",
            xml.contains("<text:h text:outline-level=\"2\">")
                && xml.contains("fo:font-weight=\"bold\"")
                && xml.contains("fo:font-style=\"italic\"")
                && xml.contains("fo:color=\"#CC0000\""),
            "the heading's styled spans must be inside text:h with their formatting",
        );
        let OdfContent::Text { content, .. } = &parsed.content else {
            panic!("parsed document must have Text content");
        };
        let heading = content
            .iter()
            .find_map(|item| match item {
                OdfTextContent::Heading(h) => Some(h),
                _ => None,
            })
            .expect("the heading must come back");
        assert_stage(
            "applyHeading2-styled-run",
            "PARSED",
            heading.level == 2,
            "the heading level must come back",
        );
        let loud = heading
            .spans
            .iter()
            .find(|s| s.text == "loud")
            .unwrap_or_else(|| {
                panic!(
                    "ODT fidelity [applyHeading2-styled-run]: LOST at PARSED stage — the styled heading run was flattened to plain text"
                )
            });
        assert_stage(
            "applyHeading2-styled-run",
            "PARSED",
            loud.bold && loud.color.as_deref() == Some("#CC0000"),
            "the heading run must keep bold + color",
        );
        let calm = heading
            .spans
            .iter()
            .find(|s| s.text == "calm")
            .unwrap_or_else(|| {
                panic!(
                    "ODT fidelity [applyHeading2-styled-run]: LOST at PARSED stage — the second styled heading run was dropped"
                )
            });
        assert_stage(
            "applyHeading2-styled-run",
            "PARSED",
            calm.italic,
            "the heading run must keep italic",
        );
    }

    fn assert_vert_align(prop: &str, position: &str) {
        let carrier = styling::carrier(
            "TS1",
            styling::FAMILY_TEXT,
            None,
            vec![(keys::TEXT_POSITION.to_string(), position.to_string())],
        );
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(para(
                "raised",
                vec![styled_span("raised", "TS1")],
                None,
            ))],
            vec![carrier],
        );
        let (xml, parsed) = roundtrip(&doc);
        assert_stage(
            prop,
            "WRITTEN",
            xml.contains("style:text-position"),
            "styles.xml must carry the carrier's style:text-position",
        );
        let span = &top_paragraphs(&parsed)[0].spans[0];
        let name = span.style_name.clone().unwrap_or_default();
        let direct = styling::span_direct_from_styles(&parsed.styles, Some(&name))
            .unwrap_or_else(|| {
                panic!("ODT fidelity [{prop}]: LOST at PARSED stage — style table carries no text-position for {name}")
            });
        assert_stage(
            prop,
            "PARSED",
            direct.text_position.as_deref() == Some(position),
            "the resolved text-position must be {position}",
        );
    }

    #[test]
    fn fidelity_run_subscript_roundtrips() {
        assert_vert_align("vertAlign=subscript", "-33% 33%");
    }

    #[test]
    fn fidelity_run_superscript_roundtrips() {
        assert_vert_align("vertAlign=superscript", "33% 80%");
    }

    fn assert_hyperlink(href: &str, tooltip: Option<&str>, prop: &str) {
        let mut props = vec![(keys::HREF.to_string(), href.to_string())];
        if let Some(tip) = tooltip {
            props.push((keys::TOOLTIP.to_string(), tip.to_string()));
        }
        let carrier = styling::carrier("LK1", styling::FAMILY_LINK, None, props);
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(para(
                "linked",
                vec![styled_span("linked", "LK1")],
                None,
            ))],
            vec![carrier],
        );
        let (xml, parsed) = roundtrip(&doc);
        assert_stage(
            prop,
            "WRITTEN",
            xml.contains("<text:a") && xml.contains(&format!("xlink:href=\"{href}\"")),
            "content.xml must carry a real text:a with the address",
        );
        if let Some(tip) = tooltip {
            assert_stage(
                prop,
                "WRITTEN",
                xml.contains(&format!("office:tooltip=\"{tip}\"")),
                "the text:a must carry the tooltip",
            );
        }
        let span = &top_paragraphs(&parsed)[0].spans[0];
        let name = span.style_name.clone().unwrap_or_default();
        let (parsed_href, parsed_tip) =
            styling::link_direct_from_styles(&parsed.styles, Some(&name))
                .unwrap_or_else(|| {
                    panic!("ODT fidelity [{prop}]: LOST at PARSED stage — style table carries no hyperlink for {name}")
                });
        assert_stage(
            prop,
            "PARSED",
            parsed_href == href,
            "the recovered href must be {href}",
        );
        if let Some(tip) = tooltip {
            assert_stage(
                prop,
                "PARSED",
                parsed_tip.as_deref() == Some(tip),
                "the recovered tooltip must be {tip}",
            );
        }
    }

    #[test]
    fn fidelity_run_hyperlink_address_roundtrips() {
        assert_hyperlink("https://example.com/path", None, "hyperlink address");
    }

    #[test]
    fn fidelity_run_hyperlink_tooltip_roundtrips() {
        assert_hyperlink(
            "https://example.com/path",
            Some("open me"),
            "hyperlink tooltip",
        );
    }

    #[test]
    fn fidelity_run_hyperlink_anchor_roundtrips() {
        assert_hyperlink("#bookmark1", None, "hyperlink anchor");
    }

    // ── lists: ordered-ness (the numId carrier) + ilvl ─────────────────

    fn list_doc(ordered: bool, style_name: &str, nesting_levels: Vec<u32>) -> OdfDocument {
        let carrier = styling::carrier(
            style_name,
            styling::FAMILY_LIST,
            None,
            vec![(
                keys::LIST_ORDERED.to_string(),
                if ordered { "true" } else { "false" }.to_string(),
            )],
        );
        let items = nesting_levels
            .into_iter()
            .map(|level| OdfListItem {
                content: vec![OdfTextContent::Paragraph(para(
                    "item",
                    vec![plain_span("item")],
                    None,
                ))],
                nesting_level: level,
            })
            .collect();
        let list = OdfList {
            list_style_name: Some(style_name.to_string()),
            items,
            list_type: if ordered {
                OdfListType::Ordered
            } else {
                OdfListType::Unordered
            },
            continue_numbering: false,
            start_value: None,
        };
        text_doc(vec![OdfTextContent::List(list)], vec![carrier])
    }

    fn parsed_list<'a>(doc: &'a OdfDocument, prop: &str) -> &'a OdfList {
        let OdfContent::Text { content, .. } = &doc.content else {
            panic!("parsed document must have Text content");
        };
        content.iter().find_map(|item| match item {
            OdfTextContent::List(l) => Some(l),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("ODT fidelity [{prop}]: LOST at PARSED stage — the list did not survive as a list")
        })
    }

    #[test]
    fn fidelity_list_ordered_roundtrips() {
        let (xml, parsed) = roundtrip(&list_doc(true, "OL1", vec![0]));
        assert_stage(
            "list numId=ordered",
            "WRITTEN",
            xml.contains("<text:list-style style:name=\"OL1\">")
                && xml.contains("text:list-level-style-number"),
            "the package must define OL1 as a NUMBERED list style",
        );
        assert_stage(
            "list numId=ordered",
            "PARSED",
            parsed_list(&parsed, "list numId=ordered").list_type == OdfListType::Ordered,
            "the re-opened list must be Ordered (numId 2)",
        );
    }

    #[test]
    fn fidelity_list_unordered_roundtrips() {
        let (xml, parsed) = roundtrip(&list_doc(false, "UL1", vec![0]));
        assert_stage(
            "list numId=unordered",
            "WRITTEN",
            xml.contains("text:list-level-style-bullet"),
            "the package must define UL1 as a BULLET list style",
        );
        assert_stage(
            "list numId=unordered",
            "PARSED",
            parsed_list(&parsed, "list numId=unordered").list_type == OdfListType::Unordered,
            "the re-opened list must be Unordered (numId 1)",
        );
    }

    #[test]
    fn fidelity_list_ilvl_roundtrips() {
        let (_xml, parsed) = roundtrip(&list_doc(true, "OL1", vec![0, 1]));
        let list = parsed_list(&parsed, "list ilvl");
        // Flatten the parsed list tree in document order: each item that
        // directly holds a paragraph contributes its nesting level (the
        // w:ilvl the bridge restores from it).
        fn flatten(list: &OdfList, levels: &mut Vec<u32>) {
            for li in &list.items {
                let has_para = li
                    .content
                    .iter()
                    .any(|c| matches!(c, OdfTextContent::Paragraph(_)));
                if has_para {
                    levels.push(li.nesting_level);
                }
                for c in &li.content {
                    if let OdfTextContent::List(nested) = c {
                        flatten(nested, levels);
                    }
                }
            }
        }
        let mut levels = Vec::new();
        flatten(list, &mut levels);
        assert_stage(
            "list ilvl",
            "PARSED",
            levels == vec![0, 1],
            &format!("item nesting levels {levels:?} must equal the source [0, 1] (w:ilvl)"),
        );
    }

    /// insertOrderedList, the way-back stage: the list item's paragraph
    /// must appear ONCE. The reader used to walk the whole document tree
    /// (`doc.descendants()`), so every list-item paragraph ALSO landed as a
    /// phantom top-level paragraph — the reopened document showed each
    /// numbered item twice, once numbered and once plain.
    #[test]
    fn fidelity_list_item_not_duplicated_as_plain_paragraph() {
        let (_xml, parsed) = roundtrip(&list_doc(true, "OL1", vec![0]));
        let OdfContent::Text { content, .. } = &parsed.content else {
            panic!("parsed document must have Text content");
        };
        let top_plain_copies = content
            .iter()
            .filter(|c| matches!(c, OdfTextContent::Paragraph(_)))
            .count();
        assert_stage(
            "list item duplication",
            "PARSED",
            top_plain_copies == 0,
            &format!(
                "a list item must not reappear as a top-level paragraph (found {top_plain_copies} phantom copies) — the reader must walk office:text children, not the whole tree"
            ),
        );
        let list_items = content
            .iter()
            .filter(|c| matches!(c, OdfTextContent::List(_)))
            .count();
        assert_stage(
            "list item duplication",
            "PARSED",
            list_items == 1,
            "the list itself must come back exactly once",
        );
    }

    // ── page furniture: running header/footer + page-number fields ──────

    /// insertHeaderFooter / insertPageNumber: the header text and its
    /// text:page-number / text:page-count fields must reach the package as
    /// a master page with style:header / style:footer content and come
    /// back off it.
    #[test]
    fn fidelity_header_footer_page_number_roundtrips() {
        let header = vec![OdfTextContent::Paragraph(TextParagraph {
            text: "Page 1 of 1".to_string(),
            style_name: None,
            spans: vec![
                plain_span("Page "),
                TextSpan {
                    text: "1".to_string(),
                    field: Some(TextSpanField::PageNumber),
                    ..plain_span("1")
                },
                plain_span(" of "),
                TextSpan {
                    text: "1".to_string(),
                    field: Some(TextSpanField::PageCount),
                    ..plain_span("1")
                },
            ],
        })];
        let footer = vec![OdfTextContent::Paragraph(para("WO footer", vec![], None))];
        let mut doc = text_doc(
            vec![OdfTextContent::Paragraph(para("body", vec![], None))],
            vec![],
        );
        if let OdfContent::Text { page_layouts, .. } = &mut doc.content {
            *page_layouts = vec![OdfPageLayout {
                name: "Mpm1".to_string(),
                page_width: None,
                page_height: None,
                margin_top: None,
                margin_bottom: None,
                margin_left: None,
                margin_right: None,
                orientation: None,
                header: Some(header),
                footer: Some(footer),
                sect_children: Vec::new(),
            }];
        }
        let (xml, parsed) = roundtrip(&doc);

        assert_stage(
            "header/footer",
            "WRITTEN",
            xml.contains("<office:master-styles>")
                && xml.contains("<style:master-page")
                && xml.contains("<style:header>")
                && xml.contains("<style:footer>")
                && xml.contains("WO footer")
                && xml.contains("<text:page-number")
                && xml.contains("<text:page-count>"),
            "the package must carry the master page with header/footer paragraphs and the page fields",
        );
        let OdfContent::Text { page_layouts, .. } = &parsed.content else {
            panic!("parsed document must have Text content");
        };
        let layout = page_layouts
            .iter()
            .find(|l| l.header.is_some() || l.footer.is_some())
            .expect(
                "ODT fidelity [header/footer]: the reopened document must carry page furniture",
            );
        let Some(header) = &layout.header else {
            panic!("ODT fidelity [header]: the header must come back");
        };
        let header_p = match &header[0] {
            OdfTextContent::Paragraph(p) => p,
            other => panic!("expected a header paragraph, got {other:?}"),
        };
        assert_stage(
            "header text",
            "PARSED",
            header_p.text == "Page 1 of 1",
            &format!("the header text must survive ({:?})", header_p.text),
        );
        let fields: Vec<_> = header_p.spans.iter().filter_map(|s| s.field).collect();
        assert_stage(
            "page-number field",
            "PARSED",
            fields.contains(&TextSpanField::PageNumber)
                && fields.contains(&TextSpanField::PageCount),
            "the header's page-number and page-count fields must come back as field spans",
        );
        let footer_ok =
            layout
                .footer
                .as_ref()
                .and_then(|f| f.first())
                .is_some_and(|item| match item {
                    OdfTextContent::Paragraph(p) => p.text == "WO footer",
                    _ => false,
                });
        assert_stage(
            "footer text",
            "PARSED",
            footer_ok,
            "the footer text must come back off style:footer",
        );
    }

    /// The embedded-chart package (X-CHART-WIRE / P6a): a body object with a
    /// typed chart round-trips — the `Object N/content.xml` part is written
    /// with the chart media type in the manifest, the parser re-reads the
    /// typed chart field-exact, and the frame geometry comes back equal.
    #[test]
    fn fidelity_chart_object_package_roundtrips_field_exact() {
        let chart = crate::chart::OdfChart {
            chart_type: "column".to_string(),
            title: "Revenue".to_string(),
            series: vec![
                crate::chart::OdfChartSeries {
                    name: "2025".to_string(),
                    values: vec![120.0, 90.0],
                },
                crate::chart::OdfChartSeries {
                    name: "2026".to_string(),
                    values: vec![140.0, 110.0],
                },
            ],
            categories: vec!["Q1".to_string(), "Q2".to_string()],
            show_title: true,
            show_legend: true,
            legend_position: "bottom".to_string(),
            show_axes: true,
            show_data_labels: true,
            show_percent: false,
            show_axis_titles: true,
            axis_title: "Quarter".to_string(),
            show_error_bars: false,
            show_trendline: true,
            show_up_down_bars: false,
            gap_width: 150,
            rotation: crate::chart::OdfChartRotation {
                rot_x: 20,
                rot_y: 30,
                rot_z: 0,
                perspective: 10,
            },
        };
        let object = crate::model::OdfObject {
            href: "./Object 1".to_string(),
            width: Some("15.24cm".to_string()),
            height: Some("8.89cm".to_string()),
            anchor_type: Some("as-char".to_string()),
            x: None,
            y: None,
            wrap: Some("square".to_string()),
            float_align: None,
            chart: Some(chart.clone()),
        };
        let doc = text_doc(
            vec![
                OdfTextContent::Paragraph(TextParagraph {
                    text: "chart doc".to_string(),
                    style_name: None,
                    spans: vec![],
                }),
                OdfTextContent::Object(object),
            ],
            vec![],
        );
        let (xml, parsed) = &mut roundtrip(&doc);
        // The package: a draw:frame + draw:object referencing the embedded
        // chart document (the ODF mechanism); the manifest entry with the
        // chart media type is the next test's contract.
        assert!(
            xml.contains("<draw:object"),
            "the body must carry the draw:object frame — got: {}",
            &xml[..xml.len().min(2000)]
        );
        if let OdfContent::Text { content, .. } = &parsed.content {
            let obj = content.iter().find_map(|c| match c {
                OdfTextContent::Object(o) => Some(o),
                _ => None,
            });
            let obj = obj.expect("the embedded object must re-read");
            assert_eq!(obj.href, "./Object 1");
            assert_eq!(obj.width.as_deref(), Some("15.24cm"));
            assert_eq!(obj.height.as_deref(), Some("8.89cm"));
            assert_eq!(obj.anchor_type.as_deref(), Some("as-char"));
            assert_eq!(obj.wrap.as_deref(), Some("square"));
            let back = obj.chart.as_ref().expect("the chart must re-read");
            assert_eq!(back, &chart, "the chart document reads back field-exact");
        } else {
            panic!("expected text content");
        }
    }

    /// The manifest names every embedded chart document with the ODF chart
    /// media type (the package contract a foreign reader walks).
    #[test]
    fn fidelity_chart_manifest_names_the_chart_part() {
        let object = crate::model::OdfObject {
            href: "./Object 1".to_string(),
            width: None,
            height: None,
            anchor_type: Some("as-char".to_string()),
            x: None,
            y: None,
            wrap: None,
            float_align: None,
            chart: Some(crate::chart::OdfChart {
                chart_type: "pie".to_string(),
                ..crate::chart::OdfChart::default()
            }),
        };
        let doc = text_doc(vec![OdfTextContent::Object(object)], vec![]);
        let bytes = OdfSerializer::new()
            .serialize(&doc)
            .expect("serialize the chart package");
        let manifest = zip_entry_text(&bytes, "META-INF/manifest.xml");
        assert!(
            manifest.contains("Object 1/content.xml"),
            "the manifest must name the chart document: {manifest}"
        );
        assert!(
            manifest.contains("application/vnd.oasis.opendocument.chart"),
            "the chart document must carry the ODF chart media type: {manifest}"
        );
    }

    /// The tracked-change record (P6b, the office:change-region family): a
    /// revision the save half carried rides the REAL `text:tracked-changes`
    /// preamble — one `text:changed-region` per change, keyed on the ODF
    /// change id, with the `office:change-info` metadata inside — and the
    /// body's boundary elements (`text:change-start` / `text:change-end`)
    /// reference the same id. The read half synthesizes the revision
    /// carriers back off the regions, so the engine's marker runs — kind,
    /// id, author, date, and their run indices — come home.
    #[test]
    fn fidelity_tracked_change_region_roundtrips_with_its_metadata() {
        let boundary_span = |name: &str| TextSpan {
            text: String::new(),
            style_name: Some(name.to_string()),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: None,
            color: None,
            field: None,
            marker: None,
            math: None,
        };
        let rev = |extra: Vec<(String, String)>| {
            crate::styling::carrier(
                "REVX",
                crate::styling::FAMILY_TEXT,
                None,
                extra,
            )
        };
        let start = rev(vec![
            (
                crate::styling::keys::REVISION_STAGE.to_string(),
                "start".to_string(),
            ),
            (
                crate::styling::keys::REVISION_KIND.to_string(),
                "ins".to_string(),
            ),
            (
                crate::styling::keys::REVISION_ID.to_string(),
                "r1".to_string(),
            ),
            (
                crate::styling::keys::REVISION_AUTHOR.to_string(),
                "Ada".to_string(),
            ),
            (
                crate::styling::keys::REVISION_DATE.to_string(),
                "2027-01-02T10:00:00Z".to_string(),
            ),
            (
                crate::styling::keys::REVISION_PAIR.to_string(),
                "r1".to_string(),
            ),
        ]);
        let end = rev(vec![
            (
                crate::styling::keys::REVISION_STAGE.to_string(),
                "end".to_string(),
            ),
            (
                crate::styling::keys::REVISION_KIND.to_string(),
                "ins".to_string(),
            ),
            (
                crate::styling::keys::REVISION_PAIR.to_string(),
                "r1".to_string(),
            ),
        ]);
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(TextParagraph {
                text: "inserted".to_string(),
                style_name: None,
                spans: vec![
                    boundary_span("REVSTART"),
                    plain_span("inserted"),
                    boundary_span("REVEND"),
                ],
            })],
            vec![
                {
                    let mut s = start;
                    s.name = "REVSTART".to_string();
                    s
                },
                {
                    let mut s = end;
                    s.name = "REVEND".to_string();
                    s
                },
            ],
        );
        let (xml, parsed) = &mut roundtrip(&doc);
        // The package: the region record keyed on the change id, the
        // office:change-info metadata inside, and the body's boundary
        // elements referencing the same id.
        assert!(
            xml.contains("<text:tracked-changes>"),
            "the preamble must carry the tracked-change record: {xml}"
        );
        assert!(
            xml.contains("<text:changed-region text:id=\"r1\"><text:insertion>"),
            "the insertion region must be keyed on the change id: {xml}"
        );
        assert!(
            xml.contains("<dc:creator>Ada</dc:creator>"),
            "the change-info must name the author: {xml}"
        );
        assert!(
            xml.contains("<dc:date>2027-01-02T10:00:00Z</dc:date>"),
            "the change-info must carry the date: {xml}"
        );
        assert!(
            xml.contains("<text:change-start text:change-id=\"r1\"/>"),
            "the body must open the change by id: {xml}"
        );
        assert!(
            xml.contains("<text:change-end text:change-id=\"r1\"/>"),
            "the body must close the change by id: {xml}"
        );
        // The read half: the boundary spans come back with their metadata
        // resolved off the region record (stage/kind/id/author/date).
        if let OdfContent::Text { content, .. } = &parsed.content {
            let OdfTextContent::Paragraph(p) = &content[0] else {
                panic!("expected a paragraph");
            };
            assert_eq!(p.spans.len(), 3, "every run keeps its index");
            let resolve = |span: &TextSpan, key: &str| {
                span.style_name
                    .as_deref()
                    .and_then(|n| crate::styling::resolve_prop(&parsed.styles, n, key))
            };
            assert_eq!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_STAGE).as_deref(),
                Some("start"),
                "the Start boundary reads back"
            );
            assert_eq!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_KIND).as_deref(),
                Some("ins"),
                "the insertion kind reads back"
            );
            assert_eq!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_ID).as_deref(),
                Some("r1"),
                "the engine's own revision id reads back"
            );
            assert_eq!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_AUTHOR).as_deref(),
                Some("Ada"),
                "the author reads back off the region record"
            );
            assert_eq!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_DATE).as_deref(),
                Some("2027-01-02T10:00:00Z"),
                "the date reads back off the region record"
            );
            assert_eq!(
                resolve(&p.spans[2], crate::styling::keys::REVISION_STAGE).as_deref(),
                Some("end"),
                "the End boundary reads back"
            );
            assert_eq!(
                resolve(&p.spans[2], crate::styling::keys::REVISION_KIND).as_deref(),
                Some("ins"),
                "the End boundary's kind reads back"
            );
        } else {
            panic!("expected text content");
        }
    }

    /// The deletion half of the family: a deletion region
    /// (`text:deletion`) reads back the deletion kind, and a synthetic
    /// pair token (`rvtN` — minted for a revision the model carried
    /// WITHOUT an engine id) resolves back to NO id: the token is a
    /// lane-internal pairing key, never the model's revision id.
    #[test]
    fn fidelity_deletion_region_reads_back_and_the_synthetic_pair_stays_anonymous() {
        let boundary_span = |name: &str| TextSpan {
            text: String::new(),
            style_name: Some(name.to_string()),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: None,
            color: None,
            field: None,
            marker: None,
            math: None,
        };
        let rev = |name: &str, extra: Vec<(String, String)>| {
            let mut s = crate::styling::carrier(
                "REVX",
                crate::styling::FAMILY_TEXT,
                None,
                extra,
            );
            s.name = name.to_string();
            s
        };
        let start = rev(
            "REVSTART",
            vec![
                (
                    crate::styling::keys::REVISION_STAGE.to_string(),
                    "start".to_string(),
                ),
                (
                    crate::styling::keys::REVISION_KIND.to_string(),
                    "del".to_string(),
                ),
                (
                    crate::styling::keys::REVISION_PAIR.to_string(),
                    "rvt1".to_string(),
                ),
            ],
        );
        let end = rev(
            "REVEND",
            vec![
                (
                    crate::styling::keys::REVISION_STAGE.to_string(),
                    "end".to_string(),
                ),
                (
                    crate::styling::keys::REVISION_KIND.to_string(),
                    "del".to_string(),
                ),
                (
                    crate::styling::keys::REVISION_PAIR.to_string(),
                    "rvt1".to_string(),
                ),
            ],
        );
        let doc = text_doc(
            vec![OdfTextContent::Paragraph(TextParagraph {
                text: "deleted words".to_string(),
                style_name: None,
                spans: vec![boundary_span("REVSTART"), plain_span("gone"), boundary_span("REVEND")],
            })],
            vec![start, end],
        );
        let (xml, parsed) = &mut roundtrip(&doc);
        assert!(
            xml.contains("<text:changed-region text:id=\"rvt1\"><text:deletion>"),
            "a deletion change must ride a deletion region: {xml}"
        );
        if let OdfContent::Text { content, .. } = &parsed.content {
            let OdfTextContent::Paragraph(p) = &content[0] else {
                panic!("expected a paragraph");
            };
            let resolve = |span: &TextSpan, key: &str| {
                span.style_name
                    .as_deref()
                    .and_then(|n| crate::styling::resolve_prop(&parsed.styles, n, key))
            };
            assert_eq!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_KIND).as_deref(),
                Some("del"),
                "the deletion kind reads back"
            );
            assert!(
                resolve(&p.spans[0], crate::styling::keys::REVISION_ID).is_none(),
                "the synthetic pair token must NOT become the model's revision id"
            );
        } else {
            panic!("expected text content");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_minimal_odt() -> Vec<u8> {
        let mut writer = ArchiveWriter::new().unwrap();
        writer
            .add_file_with_compression(
                "mimetype",
                b"application/vnd.oasis.opendocument.text",
                CompressionMethod::Stored,
            )
            .unwrap();
        writer
            .add_file(
                "content.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2">
  <office:body>
    <office:text>
      <text:p>Hello ODF</text:p>
    </office:text>
  </office:body>
</office:document-content>"#.as_ref(),
            )
            .unwrap();
        writer
            .add_file(
                "META-INF/manifest.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
 <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#.as_ref(),
            )
            .unwrap();
        writer.finish().unwrap()
    }

    #[test]
    fn test_roundtrip_simple() {
        let rt = OdfRoundtrip::new();
        let input = create_minimal_odt();

        rt.parse(&input).unwrap();
        let output = rt.serialize().unwrap();

        // Verify output is valid ZIP
        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).unwrap();
        assert!(archive.by_name("mimetype").is_ok());
        assert!(archive.by_name("content.xml").is_ok());
    }

    #[test]
    fn test_roundtrip_with_content() {
        let rt = OdfRoundtrip::new();

        let mut writer = ArchiveWriter::new().unwrap();
        writer
            .add_file_with_compression(
                "mimetype",
                b"application/vnd.oasis.opendocument.text",
                CompressionMethod::Stored,
            )
            .unwrap();
        writer
            .add_file(
                "content.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2">
  <office:body>
    <office:text>
      <text:p>Test paragraph</text:p>
      <text:p>Another paragraph</text:p>
    </office:text>
  </office:body>
</office:document-content>"#.as_ref(),
            )
            .unwrap();
        writer
            .add_file(
                "META-INF/manifest.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
 <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#.as_ref(),
            )
            .unwrap();
        let input = writer.finish().unwrap();

        rt.parse(&input).unwrap();
        let output = rt.serialize().unwrap();

        // Verify content preserved
        use std::io::Read;
        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).unwrap();
        let mut content = archive.by_name("content.xml").unwrap();
        let mut content_str = String::new();
        content.read_to_string(&mut content_str).unwrap();
        assert!(content_str.contains("Test paragraph"));
    }

    #[test]
    fn test_roundtrip_odp_with_styled_shapes() {
        let rt = OdfRoundtrip::new();

        let mut writer = ArchiveWriter::new().unwrap();
        writer
            .add_file_with_compression(
                "mimetype",
                b"application/vnd.oasis.opendocument.presentation",
                CompressionMethod::Stored,
            )
            .unwrap();
        writer
            .add_file(
                "content.xml",
                br##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
  xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  office:version="1.2">
  <office:automatic-styles>
    <style:style style:name="gr1" style:family="graphic">
      <style:graphic-properties draw:fill-color="#FF0000" draw:stroke-color="#00FF00" svg:stroke-width="2pt"/>
    </style:style>
  </office:automatic-styles>
  <office:body>
    <office:presentation>
      <draw:page draw:name="Slide1">
        <draw:rect draw:style-name="gr1" svg:x="1cm" svg:y="1cm" svg:width="10cm" svg:height="5cm"/>
      </draw:page>
    </office:presentation>
  </office:body>
</office:document-content>"##.as_ref(),
            )
            .unwrap();
        writer
            .add_file(
                "META-INF/manifest.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
 <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#.as_ref(),
            )
            .unwrap();
        let input = writer.finish().unwrap();

        rt.parse(&input).unwrap();
        let doc = rt.doc.borrow();
        let doc = doc.as_ref().unwrap();
        if let OdfContent::Presentation { slides } = &doc.content {
            assert_eq!(slides.len(), 1);
            assert_eq!(slides[0].shapes.len(), 1);
            let shape = &slides[0].shapes[0];
            assert_eq!(
                shape.fill_color.as_deref(),
                Some("#FF0000"),
                "fill_color not resolved from automatic style"
            );
            assert_eq!(
                shape.stroke_color.as_deref(),
                Some("#00FF00"),
                "stroke_color not resolved from automatic style"
            );
            assert_eq!(
                shape.stroke_width.as_deref(),
                Some("2pt"),
                "stroke_width not resolved from automatic style"
            );
        } else {
            panic!("Expected ODP presentation content");
        }
    }

    // F-306: ODP slide background parse + serialize round-trip
    #[test]
    fn test_f306_odp_slide_background_roundtrip() {
        let rt = OdfRoundtrip::new();

        let mut writer = ArchiveWriter::new().unwrap();
        writer
            .add_file_with_compression(
                "mimetype",
                b"application/vnd.oasis.opendocument.presentation",
                CompressionMethod::Stored,
            )
            .unwrap();
        writer
            .add_file(
                "content.xml",
                br##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0"
  office:version="1.2">
  <office:automatic-styles>
    <style:style style:name="pgbg1" style:family="drawing-page">
      <style:drawing-page-properties draw:fill="solid" draw:fill-color="#3B82F6"/>
    </style:style>
  </office:automatic-styles>
  <office:body>
    <office:presentation>
      <draw:page draw:name="Slide1" draw:style-name="pgbg1">
        <draw:text-box svg:x="1cm" svg:y="1cm" svg:width="10cm" svg:height="2cm">
          <text:p>Hello Background</text:p>
        </draw:text-box>
      </draw:page>
    </office:presentation>
  </office:body>
</office:document-content>"##
                    .as_ref(),
            )
            .unwrap();
        writer
            .add_file(
                "META-INF/manifest.xml",
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
 <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#.as_ref(),
            )
            .unwrap();
        let input = writer.finish().unwrap();

        rt.parse(&input).unwrap();
        let doc = rt.doc.borrow();
        let doc = doc.as_ref().unwrap();
        if let OdfContent::Presentation { slides } = &doc.content {
            assert_eq!(slides.len(), 1);
            let bg = slides[0]
                .background
                .as_ref()
                .expect("F-306: slide background should be parsed");
            assert_eq!(
                bg.fill_color.as_deref(),
                Some("#3B82F6"),
                "F-306: fill_color should be #3B82F6"
            );
        } else {
            panic!("Expected ODP presentation content");
        }
    }
}

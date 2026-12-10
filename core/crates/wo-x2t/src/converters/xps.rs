//! XPS family converters (XPS -> TXT/HTML/DOCX, DOCX -> XPS/PDF).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;

use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{BlockElement, HtmlBody, HtmlDocument, HtmlHead, InlineElement};
use wo_html::HtmlSerializer;

use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::TxtSerializer;

use wo_xps::XpsParser;
use wo_xps::XpsSerializer;

use wo_ooxml::model::{
    CoreProperties, DocxBody, DocxParagraph, DocxParagraphProperties, DocxRun, OoxmlDocument,
    OoxmlFormat,
};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

/// Converts XPS → plain text.
pub struct XpsToTxtConverter;

impl FormatConverter for XpsToTxtConverter {
    fn source_format(&self) -> &str {
        "xps"
    }

    fn target_format(&self) -> &str {
        "txt"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = XpsParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut lines = Vec::new();

        for page in &doc.pages {
            lines.push(format!("Page {}:", page.index + 1));
            for glyph in &page.content.glyphs {
                if !glyph.text.is_empty() {
                    lines.push(glyph.text.clone());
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

/// Converts XPS → HTML.
pub struct XpsToHtmlConverter;

impl FormatConverter for XpsToHtmlConverter {
    fn source_format(&self) -> &str {
        "xps"
    }

    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = XpsParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let mut elements: Vec<BlockElement> = Vec::new();

        for page in &doc.pages {
            let mut page_inlines: Vec<InlineElement> = Vec::new();
            for glyph in &page.content.glyphs {
                if !glyph.text.is_empty() {
                    page_inlines.push(InlineElement::Text {
                        text: glyph.text.clone(),
                        style: None,
                    });
                }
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

/// Converts XPS → DOCX.
pub struct XpsToDocxConverter;

impl FormatConverter for XpsToDocxConverter {
    fn source_format(&self) -> &str {
        "xps"
    }

    fn target_format(&self) -> &str {
        "docx"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = XpsParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let ooxml_doc = xps_to_ooxml(&doc);

        OoxmlSerializer::new()
            .serialize(&ooxml_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Convert an XPS document to an OOXML DOCX document.
fn xps_to_ooxml(xps_doc: &wo_xps::model::XpsDocument) -> OoxmlDocument {
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();

    for page in &xps_doc.pages {
        for glyph in &page.content.glyphs {
            if !glyph.text.is_empty() {
                paragraphs.push(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: glyph.text.clone(),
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
            title: xps_doc.metadata.title.clone(),
            creator: xps_doc.metadata.author.clone(),
            subject: xps_doc.metadata.subject.clone(),
            ..Default::default()
        },
        relationships: vec![],
        xlsx_workbook: None,
        docx_body: Some(DocxBody::from_parts(paragraphs, vec![])),
    }
}

// ── OFD → DOCX ──────────────────────────────────────────────────────

/// Converts DOCX → XPS.
pub struct DocxToXpsConverter;

/// F-403/F-404: DOCX → PDF via the wo-docx-renderer pagination pipeline
/// (per-page command stream, same model as OO DocxRenderer). The pdf_writer
/// crate emits a %PDF-1.7 header for generated documents (OO contract:
/// 1.7 general, 1.4 only for PDF/A — we do not emit PDF/A yet).
pub struct DocxToPdfConverter;

impl FormatConverter for DocxToPdfConverter {
    fn source_format(&self) -> &str {
        "docx"
    }

    fn target_format(&self) -> &str {
        "pdf"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        use wo_docx_renderer::model::OutputFormat;
        use wo_docx_renderer::{DocxRenderPipeline, RenderConfig, RenderOutput};

        let config = RenderConfig {
            output_format: OutputFormat::Pdf,
            ..RenderConfig::default()
        };
        let result = DocxRenderPipeline::new(config)
            .render(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;
        match result.output {
            RenderOutput::Pdf(bytes) => Ok(bytes),
            _ => Err(ConversionError::Serialize(
                "docx render pipeline returned non-PDF output".to_string(),
            )),
        }
    }
}

impl FormatConverter for DocxToXpsConverter {
    fn source_format(&self) -> &str {
        "docx"
    }

    fn target_format(&self) -> &str {
        "xps"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = OoxmlParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let xps_doc = docx_to_xps(&doc);

        XpsSerializer::new()
            .serialize(&xps_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── Public converter surface pins ──────────────────────────────────

// Pins the public converter surface per format module (count of `pub struct`
// converter types and `pub fn` helpers in each `src/converters/*.rs`). If a
// converter is dropped from a module, the count changes and this pin fails
// loudly instead of the API silently narrowing.
#[cfg(test)]
mod converter_surface_pins {
    /// (module file, expected `pub struct` converters, expected `pub fn` items)
    const PINS: &[(&str, &str, usize, usize)] = &[
        ("djvu", include_str!("djvu.rs"), 2, 0),
        ("docx", include_str!("docx.rs"), 5, 0),
        ("epub", include_str!("epub.rs"), 6, 0),
        ("fb2", include_str!("fb2.rs"), 4, 0),
        ("html", include_str!("html.rs"), 2, 0),
        ("hwp", include_str!("hwp.rs"), 2, 0),
        ("odt", include_str!("odt.rs"), 6, 0),
        ("ofd", include_str!("ofd.rs"), 3, 0),
        ("pdf", include_str!("pdf.rs"), 2, 0),
        ("presentation", include_str!("presentation.rs"), 6, 0),
        ("rtf", include_str!("rtf.rs"), 5, 0),
        ("spreadsheet", include_str!("spreadsheet.rs"), 6, 0),
        ("visio", include_str!("visio.rs"), 4, 1),
        ("xps", include_str!("xps.rs"), 5, 0),
    ];

    #[test]
    fn pin_public_converter_fn_counts_per_format() {
        for (name, src, want_structs, want_fns) in PINS {
            let got_structs = src.lines().filter(|l| l.starts_with("pub struct ")).count();
            let got_fns = src.lines().filter(|l| l.starts_with("pub fn ")).count();
            assert_eq!(
                got_structs, *want_structs,
                "{name}: pub converter struct count drifted"
            );
            assert_eq!(got_fns, *want_fns, "{name}: pub fn count drifted");
        }
    }
}

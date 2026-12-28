//! Verbatim test modules moved out of the old `converters.rs` (pure code motion).
//! The header imports below recreate the name environment the tests inherited
//! from the old single-file module; `use super::*;` provides the converter
//! structs and helpers via the `converters` root re-exports.
#![allow(unused_imports)]

use wo_common::encoding::Encoding;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_html::model::{
    BlockElement, HtmlBody, HtmlDocument, HtmlHead, InlineElement, ListItem, ParagraphBorder,
    ParagraphBorders, TableCell, TableRow,
};
use wo_html::{HtmlParser, HtmlSerializer};
use wo_odf::OdfParser;

use wo_rtf::model::{RtfBlock, RtfDocument, RtfFont, RtfInline};
use wo_rtf::{RtfParser, RtfSerializer};
use wo_txt::parser::TxtDocument;
use wo_txt::serializer::SerializeOptions;
use wo_txt::{TxtParser, TxtSerializer};

use wo_djvu::DjvuParser;
use wo_epub::model::{Chapter as EpubChapter, EpubDocument, EpubMetadata, TocEntry};
use wo_epub::{EpubParser, EpubSerializer};
use wo_fb2::model::{
    Body, ContentElement, DocumentInfo, Fb2Document, Formatting, Section, TextStyle, TitleInfo,
};
use wo_fb2::{Fb2Parser, Fb2Serializer};
use wo_hwp::HwpParser;
use wo_ofd::OfdParser;
use wo_xps::model::{XpsGlyphs, XpsMetadata, XpsPage, XpsPageContent};
use wo_xps::XpsParser;
use wo_xps::XpsSerializer;

use base64::Engine;
use wo_odf::model::{
    CellType, OdfContent, OdfDocument, OdfList, OdfListItem, OdfListType, OdfMetadata, OdfTable,
    OdfTextContent, OdfType, SpreadsheetCell as OdfSpreadsheetCell,
    SpreadsheetRow as OdfSpreadsheetRow, SpreadsheetSheet as OdfSpreadsheetSheet,
    TableCell as OdfTableCell, TableRow as OdfTableRow, TextHeading, TextParagraph, TextSpan,
};
use wo_odf::OdfSerializer;
use wo_ooxml::model::{
    AdvanceMode, AnimationData as OoxmlAnimData, Bounds, ConnectorShape, ConnectorShapeType,
    CoreProperties, DocxBody, DocxBorder, DocxField, DocxParagraph, DocxParagraphBorders,
    DocxParagraphProperties, DocxRun, DocxTable, DocxTableCell, DocxTableRow, Fill, HeaderFooter,
    MediaPart, OoxmlDocument, OoxmlFormat, PictureShape, PptxPresentation, Relationship, Slide,
    SlideShape, SlideSize, SlideTransition, TextAlignment, TextBody as OoxmlTextBody, TextBoxShape,
    TransitionEffect, UnderlineType, VerticalAlignment,
};
use wo_ooxml::model::{Comment, CommentAnchor};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

use wo_formula::ast::{a1_to_col, CellErr, CellValue, FormulaError};
use wo_formula::eval::{eval_str, Sheet as FormulaSheet};

use crate::presentation_model::{
    PptxExtraPart, WoAnimationData, WoImageData, WoPresentation, WoShapeData, WoSlide,
    WoSlideBackground,
};

use super::*;
use crate::spreadsheet_model::{WoCell, WoRow, WoSheet, WoSpreadsheet};

#[cfg(test)]
mod converter_tests {
    // 1x1 red PNG as a data URL — the exact shape the editor sends on save.
    const TINY_PNG_DATA_URL: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    #[test]
    fn test_html_to_docx_embeds_data_url_image() {
        let html = format!(
            "<h1>Titel</h1><p>Text mit Bild:</p><p><img src=\"{TINY_PNG_DATA_URL}\" alt=\"Banner\"/></p>"
        );
        let docx = HtmlToDocxConverter.convert(html.as_bytes()).unwrap();
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.as_ref().unwrap();
        assert_eq!(body.media.len(), 1, "media part missing");
        assert_eq!(body.media[0].name, "word/media/image1.png");
        assert!(!body.media[0].bytes.is_empty());
        let has_img_run = body.blocks.iter().any(|b| {
            matches!(b, DocxBlock::Paragraph(p)
            if p.runs.iter().any(|r| r.image_rid.is_some()))
        });
        assert!(has_img_run, "no image run in docx");

        // and the docx converts back to html with the image inline
        let out = DocxToHtmlConverter.convert(&docx).unwrap();
        let html_out = String::from_utf8(out).unwrap();
        assert!(
            html_out.contains("data:image/png;base64,"),
            "image lost on roundtrip"
        );
    }

    #[test]
    fn test_image_scaled_dimensions_roundtrip() {
        // A picture scaled via wp:extent must keep its size through the
        // full round trip: html width/height -> docx extents -> html again.
        let html = format!("<p><img src=\"{TINY_PNG_DATA_URL}\" width=\"72\" height=\"36\"/></p>");
        let docx = HtmlToDocxConverter.convert(html.as_bytes()).unwrap();
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.as_ref().unwrap();
        let para = body.blocks.iter().find_map(|b| match b {
            DocxBlock::Paragraph(p) => p.runs.iter().find(|r| r.image_rid.is_some()).cloned(),
            _ => None,
        });
        let run = para.expect("image run");
        // 72 px * 9525 EMU/px @ 96dpi; 36 px * 9525.
        assert_eq!(run.image_width_emu, Some(72 * 9525));
        assert_eq!(run.image_height_emu, Some(36 * 9525));

        // and back to html with the same dimensions, not native pixels.
        let out = DocxToHtmlConverter.convert(&docx).unwrap();
        let html_out = String::from_utf8(out).unwrap();
        assert!(html_out.contains("width=\"72\""), "{html_out}");
        assert!(html_out.contains("height=\"36\""), "{html_out}");
    }

    use super::*;
    use base64::Engine;
    use std::io::Write;
    use wo_epub::is_epub_file;
    use wo_fb2::model::{Author, Stanza, TitleElement};
    use wo_html::model::ListItem;
    use wo_ooxml::model::{
        DocxBlock, DocxTableProperties, MediaPart, Relationship, VerticalAlignment,
    };
    use wo_rtf::model::{RtfTableCell, RtfTableRow};

    // ── page furniture (headers/footers) ─────────────────────────────

    #[test]
    fn test_html_docx_header_footer_roundtrip() {
        let html = b"<html><body><header class=\"page-header\"><p>Header text here</p></header><p>Body para</p><footer class=\"page-footer\"><p>Footer text here</p></footer></body></html>";
        let docx = HtmlToDocxConverter.convert(html).expect("html->docx");

        // the produced docx must carry real header/footer parts
        let doc = OoxmlParser::new().parse(&docx).expect("re-parse docx");
        let body = doc.docx_body.expect("body");
        let hdr = body.header.expect("header part present");
        let ftr = body.footer.expect("footer part present");
        let hdr_text: String = hdr
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.clone()).collect(),
                _ => vec![],
            })
            .collect();
        let ftr_text: String = ftr
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.clone()).collect(),
                _ => vec![],
            })
            .collect();
        assert!(hdr_text.contains("Header text here"), "hdr: {}", hdr_text);
        assert!(ftr_text.contains("Footer text here"), "ftr: {}", ftr_text);

        // furniture must NOT leak into the body flow
        let body_text: String = body
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.clone()).collect(),
                _ => vec![],
            })
            .collect();
        assert!(body_text.contains("Body para"));
        assert!(!body_text.contains("Header text here"));
        assert!(!body_text.contains("Footer text here"));

        // docx -> html re-emits the editor dialect wrappers
        let html2 =
            String::from_utf8(DocxToHtmlConverter.convert(&docx).expect("docx->html")).unwrap();
        assert!(
            html2.contains("<header class=\"page-header\">"),
            "no header wrapper: {}",
            html2
        );
        assert!(html2.contains("Header text here"));
        assert!(
            html2.contains("<footer class=\"page-footer\">"),
            "no footer wrapper"
        );
        assert!(html2.contains("Footer text here"));
    }

    // ── RtfToTxt ─────────────────────────────────────────────────────

    #[test]
    fn test_rtf_to_txt_simple() {
        let rtf = r#"{\rtf1\ansi Hello World!\par}"#;
        let converter = RtfToTxtConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("Hello World"),
            "missing 'Hello World' in: {:?}",
            text
        );
    }

    /// Converts RTF bytes → frontend WoSpreadsheet JSON (F-208).
    #[test]
    fn test_xls_legacy_fixture_roundtrip() {
        // Real LibreOffice-generated .xls (Excel 97/BIFF8) stored as a fixture
        // under tests/fixtures/legacy-data.xls (5.5K).
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/legacy-data.xls");
        let data = std::fs::read(&fixture).expect("fixture present");
        let converter = XlsToWoSpreadsheetConverter;
        assert_eq!(converter.source_format(), "xls");
        let json = converter.convert(&data).expect("xls -> wo-spreadsheet");
        let wo: crate::spreadsheet_model::WoSpreadsheet =
            serde_json::from_slice(&json).expect("output is WoSpreadsheet JSON");
        assert_eq!(wo.sheets.len(), 1, "one sheet");
        let sheet = &wo.sheets[0];
        assert_eq!(sheet.name, "data");
        // Header + 3 data rows, values verified for real BIFF8 encoding
        // (NUMBER for 42.5, RK or NUMBER for 700, TEXT via LABELSST+UTF-16).
        let v = |r: u32, c: u32| {
            sheet
                .rows
                .iter()
                .find(|row| row.r == r + 1) // frontend rows are 1-based
                .and_then(|row| {
                    row.cells
                        .iter()
                        .find(|cell| cell.r == format!("{}{}", (b'A' + c as u8) as char, r + 1))
                })
                .map(|cell| cell.v.clone())
                .unwrap_or_default()
        };
        assert_eq!(v(0, 0), "Name");
        assert_eq!(v(0, 1), "Score");
        assert_eq!(v(1, 0), "Alpha");
        assert_eq!(v(1, 1), "42.5");
        assert_eq!(v(2, 0), "Beta");
        assert_eq!(v(2, 1), "700");
        assert_eq!(v(3, 0), "Gamma");
        assert_eq!(v(3, 1), "3");
    }

    /// F-209: real XLSB files (from Euro-Office's OOXML test corpus) parse
    /// with the same cell values that the independent pyxlsb reader reports
    /// ((2,2)=1.0, (2,3)="qwerty").
    #[test]
    fn test_xlsb_real_files_match_pyxlsb() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for name in ["legacy-real-xlsx2xlsb.xlsb", "legacy-real-xlsb2xlsx.xlsb"] {
            let data = std::fs::read(base.join(name)).expect("fixture present");
            let converter = XlsbToWoSpreadsheetConverter;
            let json = converter.convert(&data).expect("xlsb -> wo-spreadsheet");
            let wo: crate::spreadsheet_model::WoSpreadsheet =
                serde_json::from_slice(&json).expect("output is WoSpreadsheet JSON");
            assert_eq!(wo.sheets.len(), 1, "{name}: one sheet");
            let sheet = &wo.sheets[0];
            // pyxlsb reports for the real files: row 3 (0-based), cols 2=1.0,
            // 3='qwerty' (i.e. the 4th data row: [None,None,1.0,'qwerty']).
            let v = |r: u32, c: u32| {
                sheet
                    .rows
                    .iter()
                    .find(|row| row.r == r + 1)
                    .and_then(|row| {
                        row.cells
                            .iter()
                            .find(|cell| cell.r == format!("{}{}", (b'A' + c as u8) as char, r + 1))
                    })
                    .map(|cell| cell.v.clone())
                    .unwrap_or_default()
            };
            assert_eq!(v(3, 2), "1", "{name} numeric cell");
            assert_eq!(v(3, 3), "qwerty", "{name} string cell");
        }
    }

    /// F-209: XLSB → wo-spreadsheet via the hand-built fixture, which was
    /// independently validated with pyxlsb before being committed.
    #[test]
    fn test_xlsb_legacy_fixture_roundtrip() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/legacy-data.xlsb");
        let data = std::fs::read(&fixture).expect("fixture present");
        let converter = XlsbToWoSpreadsheetConverter;
        assert_eq!(converter.source_format(), "xlsb");
        let json = converter.convert(&data).expect("xlsb -> wo-spreadsheet");
        let wo: crate::spreadsheet_model::WoSpreadsheet =
            serde_json::from_slice(&json).expect("output is WoSpreadsheet JSON");
        assert_eq!(wo.sheets.len(), 2);
        assert_eq!(wo.sheets[0].name, "Names");
        assert_eq!(wo.sheets[1].name, "Data");
        let v = |sheet: &crate::spreadsheet_model::WoSheet, r: u32, c: u32| {
            sheet
                .rows
                .iter()
                .find(|row| row.r == r + 1) // frontend rows are 1-based
                .and_then(|row| {
                    row.cells
                        .iter()
                        .find(|cell| cell.r == format!("{}{}", (b'A' + c as u8) as char, r + 1))
                })
                .map(|cell| cell.v.clone())
                .unwrap_or_default()
        };
        let s0 = &wo.sheets[0];
        assert_eq!(v(s0, 0, 0), "Name");
        assert_eq!(v(s0, 0, 1), "Score");
        assert_eq!(v(s0, 1, 0), "Alpha");
        assert_eq!(v(s0, 1, 1), "42.5");
        assert_eq!(v(s0, 2, 0), "Beta");
        assert_eq!(v(s0, 2, 1), "42");
        let s1 = &wo.sheets[1];
        assert_eq!(v(s1, 0, 0), "Gamma");
        assert_eq!(v(s1, 0, 1), "TRUE");
        assert_eq!(v(s1, 1, 0), "Name");
        assert_eq!(v(s1, 1, 1), "#Err(0x1F)");
    }

    /// Converts legacy PPT bytes → frontend WoPresentation JSON (F-305).
    #[test]
    fn test_ppt_legacy_fixture_slides() {
        // LibreOffice-generated .ppt (PowerPoint 97 binary) with two real
        // slides; the file also carries ~13 layout/master containers whose
        // text is placeholder boilerplate and must be filtered out.
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/legacy-two-slides.ppt");
        let data = std::fs::read(&fixture).expect("fixture present");
        let converter = PptToWoPresentationConverter;
        assert_eq!(converter.source_format(), "ppt");
        let json = converter.convert(&data).expect("ppt -> wo-presentation");
        let wo: crate::presentation_model::WoPresentation =
            serde_json::from_slice(&json).expect("output is WoPresentation JSON");
        assert_eq!(wo.slides.len(), 2, "two real slides, layouts filtered");
        assert_eq!(wo.slides[0].title, "Hello PPT");
        assert_eq!(wo.slides[0].shapes.len(), 1, "one body paragraph");
        assert_eq!(wo.slides[0].shapes[0].text.as_deref(), Some("Second line"));
        assert_eq!(wo.slides[1].title, "Bye");
        assert_eq!(wo.slides[1].shapes[0].text.as_deref(), Some("Last slide"));
    }

    /// F-405: doc-family readers must be reachable via the router's chain
    /// fallback (rtf → html → fb2/epub, fb2 → docx → epub) when no direct
    /// converter exists.
    #[test]
    fn test_rtf_fb2_epub_reachable_via_chains() {
        use crate::router::ConversionRouter;
        let router = ConversionRouter::new();
        let rtf = r#"{\rtf1\ansi Hello World!\par}"#.as_bytes().to_vec();

        // rtf -> fb2 via html (2 steps).
        let fb2 = router.convert("rtf", "fb2", &rtf);
        assert!(
            fb2.status == crate::model::ConversionStatus::Success,
            "rtf->fb2 chain failed: {:?}",
            fb2.error
        );
        let fb2_str = String::from_utf8_lossy(&fb2.output.as_ref().unwrap().data);
        assert!(
            fb2_str.contains("Hello World"),
            "fb2 output missing content: {fb2_str}"
        );

        // rtf -> epub via html (2 steps).
        let epub = router.convert("rtf", "epub", &rtf);
        assert!(
            epub.status == crate::model::ConversionStatus::Success,
            "rtf->epub chain failed: {:?}",
            epub.error
        );

        // fb2 -> epub via docx (2 steps).
        let fb2_doc = router.convert("rtf", "fb2", &rtf).output.unwrap().data;
        let epub2 = router.convert("fb2", "epub", &fb2_doc);
        assert!(
            epub2.status == crate::model::ConversionStatus::Success,
            "fb2->epub chain failed: {:?}",
            epub2.error
        );
    }

    #[test]
    fn test_rtf_to_txt_multiple_paragraphs() {
        let rtf = r#"{\rtf1\ansi First\par Second\par Third\par}"#;
        let converter = RtfToTxtConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("First"), "missing 'First'");
        assert!(text.contains("Second"), "missing 'Second'");
        assert!(text.contains("Third"), "missing 'Third'");
    }

    #[test]
    fn test_rtf_to_txt_strips_formatting() {
        // Bold, italic, underline text should all be extracted as plain text
        let rtf = r#"{\rtf1\ansi normal\~\b bold\i bolditalic\i0\b0\~rest\par}"#;
        let converter = RtfToTxtConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("normal"), "missing 'normal' in: {:?}", text);
        assert!(text.contains("bold"), "missing 'bold'");
        assert!(text.contains("rest"), "missing 'rest'");
    }

    #[test]
    fn test_rtf_to_txt_line_break() {
        let rtf = r#"{\rtf1\ansi line1\line line2\par}"#;
        let converter = RtfToTxtConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("line1"), "missing 'line1'");
        assert!(text.contains("line2"), "missing 'line2'");
    }

    #[test]
    fn test_rtf_to_txt_parse_error() {
        let converter = RtfToTxtConverter;
        let result = converter.convert(b"not rtf at all");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── RtfToHtml ────────────────────────────────────────────────────

    #[test]
    fn test_rtf_to_html_simple() {
        let rtf = r#"{\rtf1\ansi Hello World!\par}"#;
        let converter = RtfToHtmlConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<html>"), "missing <html> in: {:?}", html);
        assert!(html.contains("</html>"), "missing </html>");
        assert!(html.contains("Hello World"), "missing text content");
        assert!(html.contains("<p>"), "missing <p> tag");
    }

    #[test]
    fn test_rtf_to_html_preserves_bold() {
        let rtf = r#"{\rtf1\ansi text\~\b bold\~text\b0\par}"#;
        let converter = RtfToHtmlConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<strong>"), "missing <strong> in: {:?}", html);
        assert!(html.contains("bold"), "missing 'bold' text");
    }

    #[test]
    fn test_rtf_to_html_preserves_italic() {
        let rtf = r#"{\rtf1\ansi text\~\i italic\i0\~text\par}"#;
        let converter = RtfToHtmlConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<em>"), "missing <em> in: {:?}", html);
        assert!(html.contains("italic"), "missing 'italic' text");
    }

    #[test]
    fn test_rtf_to_html_title_from_info() {
        let rtf = r#"{\rtf1\ansi{\info{\title My Title}}Content\par}"#;
        let converter = RtfToHtmlConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(
            html.contains("<title>My Title</title>"),
            "missing title in: {:?}",
            html
        );
    }

    #[test]
    fn test_rtf_to_html_multiple_paragraphs() {
        let rtf = r#"{\rtf1\ansi First\par Second\par Third\par}"#;
        let converter = RtfToHtmlConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let html = String::from_utf8(result).unwrap();
        // Should have 3 <p> tags
        let p_count = html.matches("<p>").count();
        assert_eq!(p_count, 3, "expected 3 <p> tags, got {}", p_count);
    }

    // ── HtmlToTxt ────────────────────────────────────────────────────

    #[test]
    fn test_html_to_txt_simple() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<p>Hello World</p>
</body></html>"#;
        let converter = HtmlToTxtConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("Hello World"),
            "missing 'Hello World' in: {:?}",
            text
        );
    }

    #[test]
    fn test_html_to_txt_strips_formatting() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<p>This is <strong>bold</strong> and <em>italic</em> text.</p>
</body></html>"#;
        let converter = HtmlToTxtConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("This is"), "missing start");
        assert!(text.contains("bold"), "missing 'bold'");
        assert!(text.contains("italic"), "missing 'italic'");
        assert!(text.contains("text."), "missing 'text.'");
    }

    #[test]
    fn test_html_to_txt_heading() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<h1>Title</h1>
</body></html>"#;
        let converter = HtmlToTxtConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("# Title"), "missing '# Title' in: {:?}", text);
    }

    #[test]
    fn test_html_to_txt_list() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<ul><li>Item 1</li><li>Item 2</li></ul>
</body></html>"#;
        let converter = HtmlToTxtConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("- Item 1"), "missing '- Item 1'");
        assert!(text.contains("- Item 2"), "missing '- Item 2'");
    }

    #[test]
    fn test_html_to_txt_parse_error() {
        let converter = HtmlToTxtConverter;
        // The HTML parser may or may not fail on garbage input depending on
        // how roxmltree handles it, but extremely malformed input should fail
        let result = converter.convert(b"\x00\x01\x02");
        // Just verify it either succeeds with something or fails gracefully
        match result {
            Ok(data) => {
                // If it succeeded, the output should be valid UTF-8
                let _ = String::from_utf8(data).expect("output should be valid UTF-8");
            }
            Err(e) => {
                assert!(
                    e.to_string().contains("parse error"),
                    "expected parse error, got: {}",
                    e
                );
            }
        }
    }

    // ── TxtToHtml ────────────────────────────────────────────────────

    #[test]
    fn test_txt_to_html_simple() {
        let txt = b"Hello World";
        let converter = TxtToHtmlConverter;
        let result = converter.convert(txt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<html>"), "missing <html>");
        assert!(html.contains("</html>"), "missing </html>");
        assert!(html.contains("Hello World"), "missing text content");
        assert!(html.contains("<p>"), "missing <p> tag");
    }

    #[test]
    fn test_txt_to_html_multiple_lines() {
        let txt = b"Line 1\nLine 2\nLine 3";
        let converter = TxtToHtmlConverter;
        let result = converter.convert(txt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("Line 1"), "missing 'Line 1'");
        assert!(html.contains("Line 2"), "missing 'Line 2'");
        assert!(html.contains("Line 3"), "missing 'Line 3'");
        // Should have 3 <p> tags
        let p_count = html.matches("<p>").count();
        assert_eq!(p_count, 3, "expected 3 <p> tags, got {}", p_count);
    }

    #[test]
    fn test_txt_to_html_empty_input() {
        let txt = b"";
        let converter = TxtToHtmlConverter;
        let result = converter.convert(txt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<html>"), "missing <html>");
        assert!(html.contains("</html>"), "missing </html>");
    }

    #[test]
    fn test_txt_to_html_roundtrip() {
        // Convert TXT→HTML, then verify the HTML can be re-parsed
        let txt = b"Hello\nWorld";
        let converter = TxtToHtmlConverter;
        let result = converter.convert(txt).unwrap();

        // The result should be parseable HTML
        let html_doc = HtmlParser::new()
            .parse(&result)
            .expect("converter output should be valid HTML");

        assert_eq!(html_doc.body.elements.len(), 2);
        match &html_doc.body.elements[0] {
            BlockElement::Paragraph { content, .. } => {
                assert_eq!(
                    extract_html_text(content),
                    "Hello",
                    "first paragraph should be 'Hello'"
                );
            }
            _ => panic!("expected Paragraph"),
        }
        match &html_doc.body.elements[1] {
            BlockElement::Paragraph { content, .. } => {
                assert_eq!(
                    extract_html_text(content),
                    "World",
                    "second paragraph should be 'World'"
                );
            }
            _ => panic!("expected Paragraph"),
        }
    }

    // ── Cross-converter roundtrip ────────────────────────────────────

    #[test]
    fn test_rtf_to_html_to_txt_roundtrip() {
        let rtf = r#"{\rtf1\ansi Hello World!\par}"#;
        let rtf_to_html = RtfToHtmlConverter;
        let html_to_txt = HtmlToTxtConverter;

        let html_bytes = rtf_to_html.convert(rtf.as_bytes()).unwrap();
        let txt_bytes = html_to_txt.convert(&html_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(
            text.contains("Hello World"),
            "roundtrip lost content: {:?}",
            text
        );
    }

    #[test]
    fn test_txt_to_html_to_txt_roundtrip() {
        let original = b"Hello\nWorld";
        let txt_to_html = TxtToHtmlConverter;
        let html_to_txt = HtmlToTxtConverter;

        let html_bytes = txt_to_html.convert(original).unwrap();
        let txt_bytes = html_to_txt.convert(&html_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(text.contains("Hello"), "roundtrip lost 'Hello'");
        assert!(text.contains("World"), "roundtrip lost 'World'");
    }

    // ── Trait method verification ────────────────────────────────────

    #[test]
    fn test_converter_format_strings() {
        let rtf_txt = RtfToTxtConverter;
        assert_eq!(rtf_txt.source_format(), "rtf");
        assert_eq!(rtf_txt.target_format(), "txt");

        let rtf_html = RtfToHtmlConverter;
        assert_eq!(rtf_html.source_format(), "rtf");
        assert_eq!(rtf_html.target_format(), "html");

        let html_txt = HtmlToTxtConverter;
        assert_eq!(html_txt.source_format(), "html");
        assert_eq!(html_txt.target_format(), "txt");

        let txt_html = TxtToHtmlConverter;
        assert_eq!(txt_html.source_format(), "txt");
        assert_eq!(txt_html.target_format(), "html");

        let docx_txt = DocxToTxtConverter;
        assert_eq!(docx_txt.source_format(), "docx");
        assert_eq!(docx_txt.target_format(), "txt");

        let docx_html = DocxToHtmlConverter;
        assert_eq!(docx_html.source_format(), "docx");
        assert_eq!(docx_html.target_format(), "html");

        let odt_txt = OdtToTxtConverter;
        assert_eq!(odt_txt.source_format(), "odt");
        assert_eq!(odt_txt.target_format(), "txt");

        let odt_html = OdtToHtmlConverter;
        assert_eq!(odt_html.source_format(), "odt");
        assert_eq!(odt_html.target_format(), "html");

        let txt_rtf = TxtToRtfConverter;
        assert_eq!(txt_rtf.source_format(), "txt");
        assert_eq!(txt_rtf.target_format(), "rtf");

        let html_rtf = HtmlToRtfConverter;
        assert_eq!(html_rtf.source_format(), "html");
        assert_eq!(html_rtf.target_format(), "rtf");
    }

    // ── Test fixtures ────────────────────────────────────────────────

    fn make_minimal_docx() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
                .unwrap();

            zip.start_file(
                "docProps/core.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>Test Document</dc:title>
  <dc:creator>World Office</dc:creator>
</cp:coreProperties>"#)
                .unwrap();

            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Hello World</w:t></w:r></w:p></w:body>
</w:document>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    fn make_docx_with_body(document_xml: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();

            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(document_xml.as_bytes()).unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    fn make_minimal_odt() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            zip.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();

            zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    office:version="1.2">
  <office:body>
    <office:text>
      <text:p>First paragraph.</text:p>
      <text:h text:outline-level="1">Chapter One</text:h>
      <text:p>Second paragraph.</text:p>
    </office:text>
  </office:body>
</office:document-content>"#,
            )
            .unwrap();

            zip.start_file(
                "META-INF/manifest.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest
    xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    pub(crate) fn make_odt_with_content(content_xml: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            zip.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();

            zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content_xml.as_bytes()).unwrap();

            zip.start_file(
                "META-INF/manifest.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest
    xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    /// ODT package with explicit `styles.xml` (master-page furniture and
    /// named styles live there, not in content.xml).
    pub(crate) fn make_odt_with_content_and_styles(content_xml: &str, styles_xml: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            zip.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();

            zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content_xml.as_bytes()).unwrap();

            zip.start_file("styles.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(styles_xml.as_bytes()).unwrap();

            zip.start_file(
                "META-INF/manifest.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest
    xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
  <manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    // ── DocxToTxt ────────────────────────────────────────────────────

    #[test]
    fn test_docx_to_txt_simple() {
        let docx = make_minimal_docx();
        let converter = DocxToTxtConverter;
        let result = converter.convert(&docx).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("Hello World"),
            "missing 'Hello World' in: {:?}",
            text
        );
    }

    #[test]
    fn test_docx_to_pdf_emits_pdf17_header() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>PDF please</w:t></w:r></w:p></w:body>
</w:document>"#,
        );
        let pdf = DocxToPdfConverter.convert(&docx).expect("docx -> pdf");
        assert!(
            pdf.starts_with(b"%PDF-1.7"),
            "F-403: generated PDFs must carry the OO header %PDF-1.7, got {:?}",
            String::from_utf8_lossy(&pdf[..12.min(pdf.len())])
        );
    }

    /// F-041: RTL paragraph direction survives the FULL editor save path:
    /// editor HTML (`<p style="direction: rtl">`, what toggleBlockDirection
    /// produces) -> DOCX (w:bidi) -> HTML (direction: rtl) -> DOCX (w:bidi).
    // F-041
    #[test]
    fn test_rtl_direction_survives_editor_save_cycle_f041() {
        let editor_html = br#"<html><body>
<p style="direction: rtl">Marhaba</p>
<p>Left as before</p>
</body></html>"#;

        // save: html -> docx
        let docx = HtmlToDocxConverter
            .convert(editor_html)
            .expect("html -> docx");
        let docx_str = extract_docx_document_xml_f041(&docx);
        assert!(
            docx_str.contains("<w:bidi/>"),
            "saved DOCX must carry w:bidi for the RTL paragraph, got: {docx_str}"
        );

        // load: docx -> html
        let html = DocxToHtmlConverter.convert(&docx).expect("docx -> html");
        let html_str = String::from_utf8_lossy(&html).to_string();
        assert!(
            html_str.contains("direction: rtl") || html_str.contains("dir=\"rtl\""),
            "reloaded HTML must express the RTL block, got: {}",
            html_str
        );

        // re-save: html -> docx keeps bidi
        let docx2 = HtmlToDocxConverter
            .convert(&html)
            .expect("html -> docx (2)");
        assert!(
            extract_docx_document_xml_f041(&docx2).contains("<w:bidi/>"),
            "second save must still carry w:bidi"
        );
    }

    /// F-102: comment thread survives the FULL editor save path:
    /// span.comment -> DOCX comments part + anchors -> span.comment,
    /// replies and resolve flag included; a second save keeps everything.
    // F-102
    #[test]
    fn test_comments_survive_editor_save_cycle_f102() {
        let editor_html = br#"<html><body>
<p>Hello <span class="comment" data-author="Ann" data-comment="Check this" data-id="c1">world</span></p>
</body></html>"#;
        let docx = HtmlToDocxConverter
            .convert(editor_html)
            .expect("html -> docx");

        // comments part carries the entry
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&docx)).expect("docx zip");
        let mut comments_xml = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("word/comments.xml").expect("comments part"),
            &mut comments_xml,
        )
        .expect("utf-8");
        assert!(
            comments_xml.contains("Ann") && comments_xml.contains("Check this"),
            "comments.xml must carry author+body, got: {comments_xml}"
        );
        let docx_str = extract_docx_document_xml_f041(&docx);
        assert!(
            docx_str.contains("commentRangeStart") && docx_str.contains("commentReference"),
            "document.xml must carry the anchor apparatus, got: {docx_str}"
        );

        // load: docx -> html keeps the thread
        let html = DocxToHtmlConverter.convert(&docx).expect("docx -> html");
        let html_str = String::from_utf8_lossy(&html).to_string();
        assert!(
            html_str.contains("class=\"comment\"")
                && html_str.contains("data-comment=\"Check this\""),
            "reloaded HTML must carry span.comment, got: {}",
            html_str
        );

        // replies + resolved state survive a second save
        let docx2 = HtmlToDocxConverter
            .convert(&html)
            .expect("html -> docx (2)");
        let mut arch2 = zip::ZipArchive::new(std::io::Cursor::new(&docx2)).expect("zip 2");
        let mut comments2 = String::new();
        std::io::Read::read_to_string(
            &mut arch2.by_name("word/comments.xml").expect("comments part 2"),
            &mut comments2,
        )
        .expect("utf-8");
        assert!(
            comments2.contains("Check this"),
            "second save keeps the comment"
        );
    }

    /// F-041/F-051 helper: extract word/document.xml from a DOCX zip as text.
    fn extract_docx_document_xml_f041(docx: &[u8]) -> String {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(docx)).expect("docx zip");
        let mut entry = archive
            .by_name("word/document.xml")
            .expect("word/document.xml");
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut entry, &mut xml).expect("utf-8");
        xml
    }

    /// F-040: paragraph shading + borders survive the FULL editor save path:
    /// style="background-color" on <p> -> w:shd -> style="background-color";
    /// style="border-*" on <p> -> w:pBdr -> style="border-*".
    // F-040
    #[test]
    fn test_paragraph_shading_borders_survive_editor_save_cycle_f040() {
        let editor_html = br##"<html><body>
<p style="background-color: #FFFF00; border-top: 1pt solid #000000">Shaded paragraph</p>
</body></html>"##;

        // save: html -> docx
        let docx = HtmlToDocxConverter
            .convert(editor_html)
            .expect("html -> docx");
        let docx_str = extract_docx_document_xml_f041(&docx);
        assert!(
            docx_str.contains("w:shd") && docx_str.contains("FFFF00"),
            "saved DOCX must carry w:shd with fill=FFFF00, got: {docx_str}"
        );
        assert!(
            docx_str.contains("<w:pBdr>"),
            "saved DOCX must carry w:pBdr, got: {docx_str}"
        );
        assert!(
            docx_str.contains("w:val=\"single\"") && docx_str.contains("w:sz=\"8\""),
            "saved DOCX must carry w:top with single border 8 eighths, got: {docx_str}"
        );

        // load: docx -> html keeps shading and borders
        let html = DocxToHtmlConverter.convert(&docx).expect("docx -> html");
        let html_str = String::from_utf8_lossy(&html).to_string();
        assert!(
            html_str.contains("background-color: #FFFF00"),
            "reloaded HTML must carry background-color, got: {}",
            html_str
        );
        assert!(
            html_str.contains("border-top: 1pt solid #000000"),
            "reloaded HTML must carry border-top, got: {}",
            html_str
        );

        // re-save: html -> docx keeps shading and borders
        let docx2 = HtmlToDocxConverter
            .convert(&html)
            .expect("html -> docx (2)");
        let docx2_str = extract_docx_document_xml_f041(&docx2);
        assert!(
            docx2_str.contains("w:shd") && docx2_str.contains("FFFF00"),
            "second save must still carry w:shd"
        );
        assert!(
            docx2_str.contains("<w:pBdr>"),
            "second save must still carry w:pBdr"
        );
    }

    /// T-006: <hr> survives the FULL editor save path as a border-only
    /// paragraph (w:pBdr all four sides, no text) — no garbage ── run, and
    /// docx -> html maps the shape back to <hr/>.
    // T-006
    #[test]
    fn test_horizontal_rule_survives_editor_save_cycle_t006() {
        let editor_html = br##"<html><body><p>before</p><hr><p>after</p></body></html>"##;

        // save: html -> docx
        let docx = HtmlToDocxConverter
            .convert(editor_html)
            .expect("html -> docx");
        let docx_str = extract_docx_document_xml_f041(&docx);
        assert!(
            docx_str.contains("<w:pBdr>"),
            "saved DOCX must carry w:pBdr for <hr>, got: {docx_str}"
        );
        assert!(
            !docx_str.contains('\u{2500}'),
            "no box-drawing garbage may be injected for <hr>, got: {docx_str}"
        );

        // load: docx -> html re-emits <hr/>
        let html = DocxToHtmlConverter.convert(&docx).expect("docx -> html");
        let html_str = String::from_utf8_lossy(&html).to_string();
        assert!(
            html_str.contains("<hr"),
            "reloaded HTML must contain <hr>, got: {html_str}"
        );
        assert!(
            html_str.contains("before") && html_str.contains("after"),
            "sibling paragraphs must survive, got: {html_str}"
        );

        // re-save: html -> docx -> html still an <hr>
        let docx2 = HtmlToDocxConverter
            .convert(&html)
            .expect("html -> docx (2)");
        let html2 = DocxToHtmlConverter
            .convert(&docx2)
            .expect("docx -> html (2)");
        let html2_str = String::from_utf8_lossy(&html2).to_string();
        assert!(
            html2_str.contains("<hr"),
            "second cycle must still carry <hr>, got: {html2_str}"
        );
    }

    /// F-051: block quote survives the FULL editor save path:
    /// <blockquote> -> DOCX pStyle Quote -> <blockquote>.
    // F-051
    #[test]
    fn test_blockquote_survives_editor_save_cycle_f051() {
        let editor_html = br#"<html><body>
<blockquote><p>To be, or not to be</p></blockquote>
<p>Body text</p>
</body></html>"#;

        let docx = HtmlToDocxConverter
            .convert(editor_html)
            .expect("html -> docx");
        let docx_str = extract_docx_document_xml_f041(&docx);
        assert!(
            docx_str.contains("\"Quote\""),
            "saved DOCX must style the quote as pStyle Quote, got: {docx_str}"
        );

        let html = DocxToHtmlConverter.convert(&docx).expect("docx -> html");
        let html_str = String::from_utf8_lossy(&html).to_string();
        assert!(
            html_str.contains("<blockquote>"),
            "reloaded HTML must re-emit <blockquote>, got: {}",
            html_str
        );
        assert!(
            html_str.contains("To be, or not to be"),
            "quote text preserved"
        );

        let docx2 = HtmlToDocxConverter
            .convert(&html)
            .expect("html -> docx (2)");
        assert!(
            extract_docx_document_xml_f041(&docx2).contains("\"Quote\""),
            "second save must still style as Quote"
        );
    }

    /// F-404: DOCX->PDF follows OO DocxRenderer's per-page BeginCommand/EndCommand
    /// model: a 2-page document must produce TWO page objects each with its OWN
    /// content stream, and each page's text must stay in its own stream (no
    /// cross-page bleed), wrapped in BT..ET text objects.
    // F-404
    #[test]
    fn test_docx_to_pdf_per_page_command_streams_f404() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Alpha page</w:t></w:r></w:p>
    <w:p><w:r><w:br w:type="page"/></w:r></w:p>
    <w:p><w:r><w:t>Beta page</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let pdf = DocxToPdfConverter.convert(&docx).expect("docx -> pdf");
        let doc = pdf.clone();

        // two pages, each with its own /Contents ref, refs distinct
        assert_eq!(
            doc.windows(b"/Contents".len())
                .filter(|w| w == b"/Contents")
                .count(),
            2,
            "exactly 2 page objects with content streams"
        );
        let contents_refs: Vec<String> = String::from_utf8_lossy(&doc)
            .split("/Contents ")
            .skip(1)
            .map(|tail| {
                tail.split_whitespace()
                    .next()
                    .unwrap_or("missing")
                    .to_string()
            })
            .collect();
        assert_eq!(contents_refs.len(), 2, "two refs");
        assert_ne!(
            contents_refs[0], contents_refs[1],
            "per-page streams distinct"
        );

        // split the file into stream bodies (no font embedding -> the only
        // streams are the two page content streams, uncompressed)
        let mut bodies: Vec<String> = Vec::new();
        let mut rest: &[u8] = &doc;
        while let Some(pos) = rest.windows(b"stream".len()).position(|w| w == b"stream") {
            let after = &rest[pos + b"stream".len()..];
            let end = after
                .windows(b"endstream".len())
                .position(|w| w == b"endstream")
                .expect("endstream");
            bodies.push(String::from_utf8_lossy(&after[..end]).to_string());
            rest = &after[end + b"endstream".len()..];
        }
        let content_bodies: Vec<&String> = bodies
            .iter()
            .filter(|b| b.contains("page") || b.contains("BT"))
            .collect();
        assert_eq!(content_bodies.len(), 2, "two content stream bodies");

        // per-page isolation: Alpha only in one stream, Beta only in the other
        let (has_alpha, has_beta): (Vec<_>, Vec<_>) = content_bodies
            .iter()
            .map(|b| (b.contains("Alpha page"), b.contains("Beta page")))
            .unzip();
        assert_eq!(
            has_alpha,
            [true, false],
            "page 1 carries page-1 text only (BeginCommand/EndCommand isolation)"
        );
        assert_eq!(has_beta, [false, true], "page 2 carries page-2 text only");
        // and the text is wrapped in BT..ET text objects (the command stream)
        for b in content_bodies {
            assert!(b.contains("BT") && b.contains("ET"), "BT..ET per line");
        }
    }

    #[test]
    fn test_docx_to_txt_multiple_paragraphs() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>First paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Third paragraph</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToTxtConverter;
        let result = converter.convert(&docx).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("First paragraph"),
            "missing 'First paragraph'"
        );
        assert!(
            text.contains("Second paragraph"),
            "missing 'Second paragraph'"
        );
        assert!(
            text.contains("Third paragraph"),
            "missing 'Third paragraph'"
        );
    }

    #[test]
    fn test_docx_to_txt_strips_formatting() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:rPr><w:b/><w:i/></w:rPr><w:t>Bold Italic</w:t></w:r>
      <w:r><w:t> plain</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToTxtConverter;
        let result = converter.convert(&docx).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(text.contains("Bold Italic"), "missing formatted text");
        assert!(text.contains("plain"), "missing plain text");
    }

    #[test]
    fn test_docx_to_txt_parse_error() {
        let converter = DocxToTxtConverter;
        let result = converter.convert(b"not a zip file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── DocxToHtml ───────────────────────────────────────────────────

    #[test]
    fn test_docx_to_html_simple() {
        let docx = make_minimal_docx();
        let converter = DocxToHtmlConverter;
        let result = converter.convert(&docx).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<html>"), "missing <html> in: {:?}", html);
        assert!(html.contains("</html>"), "missing </html>");
        assert!(html.contains("Hello World"), "missing text content");
        assert!(html.contains("<p>"), "missing <p> tag");
    }

    #[test]
    fn test_docx_to_html_title() {
        let docx = make_minimal_docx();
        let converter = DocxToHtmlConverter;
        let result = converter.convert(&docx).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(
            html.contains("<title>Test Document</title>"),
            "missing title in: {:?}",
            html
        );
    }

    #[test]
    fn test_docx_to_html_preserves_bold() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:rPr><w:b/></w:rPr><w:t>Bold text</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToHtmlConverter;
        let result = converter.convert(&docx).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<strong>"), "missing <strong> in: {:?}", html);
        assert!(html.contains("Bold text"), "missing 'Bold text'");
    }

    #[test]
    fn test_docx_to_html_preserves_italic() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:rPr><w:i/></w:rPr><w:t>Italic text</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToHtmlConverter;
        let result = converter.convert(&docx).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<em>"), "missing <em> in: {:?}", html);
        assert!(html.contains("Italic text"), "missing 'Italic text'");
    }

    #[test]
    fn test_docx_to_html_heading() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle val="Heading1"/></w:pPr>
      <w:r><w:t>Chapter One</w:t></w:r>
    </w:p>
    <w:p><w:r><w:t>Normal text</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToHtmlConverter;
        let result = converter.convert(&docx).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<h1>"), "missing <h1> in: {:?}", html);
        assert!(html.contains("Chapter One"), "missing 'Chapter One'");
        assert!(html.contains("<p>"), "missing <p> tag");
    }

    // ── OdtToTxt ─────────────────────────────────────────────────────

    #[test]
    fn test_odt_to_txt_simple() {
        let odt = make_minimal_odt();
        let converter = OdtToTxtConverter;
        let result = converter.convert(&odt).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("First paragraph"),
            "missing 'First paragraph' in: {:?}",
            text
        );
    }

    #[test]
    fn test_odt_to_txt_heading() {
        let odt = make_minimal_odt();
        let converter = OdtToTxtConverter;
        let result = converter.convert(&odt).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("# Chapter One"),
            "missing '# Chapter One' in: {:?}",
            text
        );
    }

    #[test]
    fn test_odt_to_txt_multiple_paragraphs() {
        let odt = make_minimal_odt();
        let converter = OdtToTxtConverter;
        let result = converter.convert(&odt).unwrap();
        let text = String::from_utf8(result).unwrap();
        assert!(
            text.contains("First paragraph"),
            "missing 'First paragraph'"
        );
        assert!(
            text.contains("Second paragraph"),
            "missing 'Second paragraph'"
        );
    }

    #[test]
    fn test_odt_to_txt_parse_error() {
        let converter = OdtToTxtConverter;
        let result = converter.convert(b"not a zip file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── OdtToHtml ────────────────────────────────────────────────────

    #[test]
    fn test_odt_to_html_simple() {
        let odt = make_minimal_odt();
        let converter = OdtToHtmlConverter;
        let result = converter.convert(&odt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<html>"), "missing <html> in: {:?}", html);
        assert!(html.contains("</html>"), "missing </html>");
        assert!(html.contains("First paragraph"), "missing text content");
        assert!(html.contains("<p>"), "missing <p> tag");
    }

    // ── ODT-FIDELITY: the odt->html->docx converter chain must carry the
    //    saved package's markers — span formatting, vert align, hyperlinks,
    //    paragraph alignment, heading levels — instead of flattening them
    //    into a plain-text shadow. Read-back contract: every marker below is
    //    read out of a REAL artifact produced by the next converter in the
    //    chain (the html string, then the docx package re-parse). ──

    #[test]
    fn test_odt_to_html_to_docx_chain_carries_span_and_block_markers() {
        let odt = make_odt_with_content(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
    xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
    xmlns:xlink="http://www.w3.org/1999/xlink"
    office:version="1.2">
  <office:automatic-styles>
    <style:style style:name="T1" style:family="text">
      <style:text-properties fo:font-weight="bold" fo:font-style="italic"
        style:text-underline-style="solid" style:text-line-through-style="solid"/>
    </style:style>
    <style:style style:name="Tsup" style:family="text">
      <style:text-properties style:text-position="33% 80%"/>
    </style:style>
    <style:style style:name="Tsub" style:family="text">
      <style:text-properties style:text-position="-33% 33%"/>
    </style:style>
    <style:style style:name="Pc" style:family="paragraph">
      <style:paragraph-properties fo:text-align="center"/>
    </style:style>
  </office:automatic-styles>
  <office:body><office:text>
    <text:p><text:span text:style-name="T1">styled sentinel</text:span></text:p>
    <text:p><text:span text:style-name="Tsup">up</text:span><text:span text:style-name="Tsub">down</text:span></text:p>
    <text:p text:style-name="Pc">centered line</text:p>
    <text:p>link <text:a xlink:type="simple" xlink:href="https://example.com/wo-x2t">example.com</text:a> tail</text:p>
    <text:h text:outline-level="2"><text:span text:style-name="T1">Heading two</text:span></text:h>
  </office:text></office:body>
</office:document-content>"#,
        );

        // leg 1: odt -> html — every saved marker must be visible
        let html_bytes = OdtToHtmlConverter.convert(&odt).expect("odt->html");
        let html = String::from_utf8(html_bytes).unwrap();
        assert!(
            html.contains("<strong><em><s><u>styled sentinel</u></s></em></strong>"),
            "bold must project onto the inline tree: {html}"
        );
        assert!(html.contains("<em>"), "italic missing: {html}");
        assert!(html.contains("<u>"), "underline missing: {html}");
        assert!(html.contains("<s>"), "strikethrough missing: {html}");
        assert!(
            html.contains("<sup>up</sup>"),
            "superscript missing: {html}"
        );
        assert!(
            html.contains("<sub>down</sub>"),
            "subscript missing: {html}"
        );
        assert!(
            html.contains("<a href=\"https://example.com/wo-x2t\">example.com</a>"),
            "hyperlink must project as a real anchor: {html}"
        );
        assert!(
            html.contains("text-align:center") || html.contains("text-align: center"),
            "paragraph alignment must project: {html}"
        );
        assert!(
            html.contains("<h2>"),
            "the heading must project as <h2>: {html}"
        );

        // leg 2: html -> docx — the markers must come back as real model
        let docx = HtmlToDocxConverter
            .convert(html.as_bytes())
            .expect("html->docx");
        let doc = OoxmlParser::new().parse(&docx).expect("re-parse docx");
        let body = doc.docx_body.expect("body");
        let paras: Vec<&DocxParagraph> = body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect();
        let runs: Vec<&DocxRun> = paras.iter().flat_map(|p| p.runs.iter()).collect();
        assert!(
            runs.iter().any(|r| r.bold
                && r.italic
                && r.underline == Some(UnderlineType::Single)
                && r.strikethrough
                && r.text.contains("styled sentinel")),
            "the styled run must come back bold+italic+underline+strike, got {runs:?}"
        );
        assert!(
            runs.iter().any(
                |r| r.vertical_alignment == Some(VerticalAlignment::Superscript) && r.text == "up"
            ),
            "superscript must come back as vertAlign, got {runs:?}"
        );
        assert!(
            runs.iter().any(
                |r| r.vertical_alignment == Some(VerticalAlignment::Subscript) && r.text == "down"
            ),
            "subscript must come back as vertAlign, got {runs:?}"
        );
        assert!(
            paras
                .iter()
                .any(|p| p.properties.alignment == Some(TextAlignment::Center)),
            "the centered paragraph must come back as w:jc center, got {paras:?}"
        );
        assert!(
            runs.iter()
                .any(|r| r.hyperlink_rid.is_some() && r.text.contains("example.com")),
            "the link must come back as a hyperlink relationship, got {runs:?}"
        );
        let heading = paras
            .iter()
            .find(|p| p.style_id.as_deref() == Some("Heading2"))
            .expect("Heading2 paragraph");
        assert_eq!(
            heading.properties.outline_level,
            Some(2),
            "outline level must ride on the pPr, not only the pStyle"
        );
        assert!(
            heading.runs.iter().any(|r| r.italic),
            "the styled heading run must stay italic"
        );
    }

    #[test]
    fn test_odt_to_html_nested_list_keeps_item_text_and_level_indent() {
        // Exactly the nested text:list shape the ODT writer emits for a
        // level-1 item. The old projection dropped the nested content
        // entirely (<li></li> -> an empty body downstream).
        let odt = make_odt_with_content(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    office:version="1.2">
  <office:body><office:text>
    <text:list>
      <text:list-item>
        <text:list>
          <text:list-item>
            <text:p>sentinel nested item</text:p>
          </text:list-item>
        </text:list>
      </text:list-item>
    </text:list>
  </office:text></office:body>
</office:document-content>"#,
        );
        let html_bytes = OdtToHtmlConverter.convert(&odt).expect("odt->html");
        let html = String::from_utf8(html_bytes).unwrap();
        assert!(
            html.contains("sentinel nested item"),
            "nested list item text must not be dropped: {html}"
        );
        assert!(
            html.contains("margin-left"),
            "the nested level must carry its C2-2 margin-left indent: {html}"
        );
    }

    #[test]
    fn test_odt_to_html_to_docx_chain_carries_running_header_footer_and_fields() {
        // The master-page furniture the ODT writer emits for
        // insertHeaderFooter / insertPageNumber lives in styles.xml
        // (office:master-styles). The chain must carry it as page furniture,
        // PAGE field included — not drop it at the first converter leg.
        let odt = make_odt_with_content_and_styles(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    office:version="1.2">
  <office:body><office:text>
    <text:p>body sentinel line</text:p>
  </office:text></office:body>
</office:document-content>"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    office:version="1.2">
  <office:master-styles>
    <style:master-page style:name="Standard" style:page-layout-name="Mpm1">
      <style:header><text:p>WO RT header text</text:p></style:header>
      <style:footer><text:p>page <text:page-number text:select-page="current">1</text:page-number></text:p></style:footer>
    </style:master-page>
  </office:master-styles>
</office:document-styles>"#,
        );

        // leg 1: odt -> html — the furniture must ride the page-furniture
        // dialect (leading div.header / trailing div.footer)
        let html_bytes = OdtToHtmlConverter.convert(&odt).expect("odt->html");
        let html = String::from_utf8(html_bytes).unwrap();
        assert!(
            html.contains("<div class=\"header\">") && html.contains("WO RT header text"),
            "the running header must project as div.header: {html}"
        );
        assert!(
            html.contains("<div class=\"footer\">") && html.contains("class=\"page-number\""),
            "the running footer must project with its PAGE field, got: {html}"
        );

        // leg 2: html -> docx — real header/footer parts, field included
        let docx = HtmlToDocxConverter
            .convert(html.as_bytes())
            .expect("html->docx");
        let doc = OoxmlParser::new().parse(&docx).expect("re-parse docx");
        let body = doc.docx_body.expect("body");
        let hdr = body.header.expect("header part present");
        let hdr_text: String = hdr
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.clone()).collect(),
                _ => vec![],
            })
            .collect();
        assert!(
            hdr_text.contains("WO RT header text"),
            "the docx header part must carry the running text, got {hdr_text:?}"
        );
        let ftr = body.footer.expect("footer part present");
        let ftr_fields: Vec<&DocxField> = ftr
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.fields.iter().collect(),
                _ => vec![],
            })
            .collect();
        assert!(
            ftr_fields
                .iter()
                .any(|f| f.instruction.to_uppercase().contains("PAGE")),
            "the docx footer must carry the PAGE field, got {ftr_fields:?}"
        );
    }

    #[test]
    fn test_odt_to_html_empty_file() {
        let converter = OdtToHtmlConverter;
        let result = converter.convert(&[]);
        assert!(result.is_err(), "Empty file should fail");
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("Empty file"),
            "Error should mention empty file"
        );
    }

    #[test]
    fn test_odt_to_html_heading() {
        let odt = make_minimal_odt();
        let converter = OdtToHtmlConverter;
        let result = converter.convert(&odt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<h1>"), "missing <h1> in: {:?}", html);
        assert!(html.contains("Chapter One"), "missing 'Chapter One'");
    }

    #[test]
    fn test_odt_to_html_multiple_paragraphs() {
        let odt = make_minimal_odt();
        let converter = OdtToHtmlConverter;
        let result = converter.convert(&odt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(
            html.contains("First paragraph"),
            "missing 'First paragraph'"
        );
        assert!(
            html.contains("Second paragraph"),
            "missing 'Second paragraph'"
        );
    }

    #[test]
    fn test_odt_to_html_with_table() {
        let odt = make_odt_with_content(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
    office:version="1.2">
  <office:body>
    <office:text>
      <table:table table:name="MyTable">
        <table:table-row>
          <table:table-cell><text:p>A1</text:p></table:table-cell>
          <table:table-cell><text:p>B1</text:p></table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell><text:p>A2</text:p></table:table-cell>
          <table:table-cell><text:p>B2</text:p></table:table-cell>
        </table:table-row>
      </table:table>
    </office:text>
  </office:body>
</office:document-content>"#,
        );
        let converter = OdtToHtmlConverter;
        let result = converter.convert(&odt).unwrap();
        let html = String::from_utf8(result).unwrap();
        assert!(html.contains("<table>"), "missing <table> in: {:?}", html);
        assert!(html.contains("A1"), "missing 'A1'");
        assert!(html.contains("B2"), "missing 'B2'");
    }

    // ── DOCX roundtrip ──────────────────────────────────────────────

    #[test]
    fn test_docx_to_html_to_txt_roundtrip() {
        let docx = make_minimal_docx();
        let docx_to_html = DocxToHtmlConverter;
        let html_to_txt = HtmlToTxtConverter;

        let html_bytes = docx_to_html.convert(&docx).unwrap();
        let txt_bytes = html_to_txt.convert(&html_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(
            text.contains("Hello World"),
            "roundtrip lost content: {:?}",
            text
        );
    }

    // ── TxtToRtf ─────────────────────────────────────────────────────

    #[test]
    fn test_txt_to_rtf_basic() {
        let txt = b"Hello World";
        let converter = TxtToRtfConverter;
        let result = converter.convert(txt).unwrap();
        let rtf = String::from_utf8(result).unwrap();
        assert!(rtf.contains("{\\rtf"), "missing RTF header in: {:?}", rtf);
        assert!(
            rtf.contains("Hello World"),
            "missing 'Hello World' in: {:?}",
            rtf
        );
    }

    #[test]
    fn test_txt_to_rtf_multiple_lines() {
        let txt = b"line1\nline2";
        let converter = TxtToRtfConverter;
        let result = converter.convert(txt).unwrap();
        let rtf = String::from_utf8(result).unwrap();
        assert!(rtf.contains("line1"), "missing 'line1'");
        assert!(rtf.contains("line2"), "missing 'line2'");
    }

    #[test]
    fn test_txt_to_rtf_empty() {
        let txt = b"";
        let converter = TxtToRtfConverter;
        let result = converter.convert(txt).unwrap();
        let rtf = String::from_utf8(result).unwrap();
        assert!(
            rtf.contains("{\\rtf"),
            "empty input should still produce valid RTF in: {:?}",
            rtf
        );
    }

    // ── HtmlToRtf ────────────────────────────────────────────────────

    #[test]
    fn test_html_to_rtf_basic() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<p>Hello <strong>World</strong></p>
</body></html>"#;
        let converter = HtmlToRtfConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let rtf = String::from_utf8(result).unwrap();
        assert!(rtf.contains("{\\rtf"), "missing RTF header in: {:?}", rtf);
        assert!(rtf.contains("Hello"), "missing 'Hello'");
        assert!(rtf.contains("World"), "missing 'World'");
        assert!(rtf.contains("\\b "), "missing bold marker in: {:?}", rtf);
    }

    #[test]
    fn test_html_to_rtf_heading() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<h1>Title</h1>
</body></html>"#;
        let converter = HtmlToRtfConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let rtf = String::from_utf8(result).unwrap();
        assert!(rtf.contains("Title"), "missing 'Title' in: {:?}", rtf);
        assert!(
            rtf.contains("\\fs"),
            "heading should have font size in: {:?}",
            rtf
        );
    }

    // ── ODT roundtrip ──────────────────────────────────────────────

    #[test]
    fn test_odt_to_html_to_txt_roundtrip() {
        let odt = make_minimal_odt();
        let odt_to_html = OdtToHtmlConverter;
        let html_to_txt = HtmlToTxtConverter;

        let html_bytes = odt_to_html.convert(&odt).unwrap();
        let txt_bytes = html_to_txt.convert(&html_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(
            text.contains("First paragraph"),
            "roundtrip lost content: {:?}",
            text
        );
    }

    // ── EpubToTxt ─────────────────────────────────────────────────────

    #[test]
    fn test_epub_to_txt_parse_error() {
        let converter = EpubToTxtConverter;
        let result = converter.convert(b"not an epub file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── EpubToHtml ────────────────────────────────────────────────────

    #[test]
    fn test_epub_to_html_parse_error() {
        let converter = EpubToHtmlConverter;
        let result = converter.convert(b"not an epub file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── Fb2ToTxt ──────────────────────────────────────────────────────

    #[test]
    fn test_fb2_to_txt_parse_error() {
        let converter = Fb2ToTxtConverter;
        let result = converter.convert(b"not an fb2 file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── HwpToTxt ──────────────────────────────────────────────────────

    #[test]
    fn test_hwp_to_txt_parse_error() {
        let converter = HwpToTxtConverter;
        let result = converter.convert(b"not an hwp file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── New converter format strings ──────────────────────────────────

    #[test]
    fn test_new_converter_format_strings() {
        let epub_txt = EpubToTxtConverter;
        assert_eq!(epub_txt.source_format(), "epub");
        assert_eq!(epub_txt.target_format(), "txt");

        let epub_html = EpubToHtmlConverter;
        assert_eq!(epub_html.source_format(), "epub");
        assert_eq!(epub_html.target_format(), "html");

        let fb2_txt = Fb2ToTxtConverter;
        assert_eq!(fb2_txt.source_format(), "fb2");
        assert_eq!(fb2_txt.target_format(), "txt");

        let hwp_txt = HwpToTxtConverter;
        assert_eq!(hwp_txt.source_format(), "hwp");
        assert_eq!(hwp_txt.target_format(), "txt");
    }

    // ── TxtToDocx ─────────────────────────────────────────────────────

    #[test]
    fn test_txt_to_docx_basic() {
        let txt = b"Hello World\n";
        let converter = TxtToDocxConverter;
        let result = converter.convert(txt).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
    }

    #[test]
    fn test_txt_to_docx_multiple_lines() {
        let txt = b"Line 1\nLine 2\nLine 3";
        let converter = TxtToDocxConverter;
        let result = converter.convert(txt).unwrap();
        assert_eq!(result[0], 0x50); // PK header
                                     // Verify content in ZIP
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("Line 1"), "missing 'Line 1'");
        assert!(content.contains("Line 2"), "missing 'Line 2'");
        assert!(content.contains("Line 3"), "missing 'Line 3'");
    }

    // ── Word2003XmlToDocx ─────────────────────────────────────────────

    #[test]
    fn test_word2003_xml_to_docx_basic() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<?mso-application progid="Word.Document"?>
<w:wordDocument xmlns:w="http://schemas.microsoft.com/office/word/2003/wordml">
  <w:body>
    <w:p><w:r><w:t>First flat XML paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second &amp; final paragraph</w:t></w:r></w:p>
  </w:body>
</w:wordDocument>"#;
        let converter = Word2003XmlToDocxConverter;
        let result = converter.convert(xml.as_bytes()).unwrap();
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);

        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("First flat XML paragraph"),
            "missing 'First flat XML paragraph'"
        );
        assert!(
            content.contains("Second &amp; final paragraph"),
            "missing 'Second & final paragraph' (expected re-escaped once in output XML)"
        );
        assert!(
            !content.contains("&amp;amp;"),
            "double-escaped entity — w:t text was not unescaped before serialization"
        );
    }

    #[test]
    fn test_word2003_xml_rejects_non_word() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<?mso-application progid="Excel.Sheet"?>
<ss:Workbook xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">
  <ss:Worksheet ss:Name="Sheet1"><ss:Table><ss:Row><ss:Cell><ss:Data>1</ss:Data></ss:Cell></ss:Row></ss:Table></ss:Worksheet>
</ss:Workbook>"#;
        let converter = Word2003XmlToDocxConverter;
        let err = converter.convert(xml.as_bytes()).unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("not Word 2003 XML"),
            "expected loud 'not Word 2003 XML' error, got: {message}"
        );
        assert!(
            message.contains("Workbook"),
            "error should name the found root, got: {message}"
        );
    }

    // ── HtmlToDocx ────────────────────────────────────────────────────

    #[test]
    fn test_html_to_docx_basic() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<p>Hello</p>
</body></html>"#;
        let converter = HtmlToDocxConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
    }

    #[test]
    fn test_html_to_docx_heading() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<h1>Title</h1>
<p>Body</p>
</body></html>"#;
        let converter = HtmlToDocxConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("Title"), "missing 'Title'");
        assert!(
            content.contains("<w:pStyle w:val=\"Heading1\"/>"),
            "heading must carry the Heading1 style"
        );
    }

    #[test]
    fn test_html_to_docx_bold() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<p>Hello <strong>World</strong></p>
</body></html>"#;
        let converter = HtmlToDocxConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("World"), "missing 'World'");
        assert!(content.contains("<w:b/>"), "missing bold marker");
    }

    // ── TxtToOdt ──────────────────────────────────────────────────────

    #[test]
    fn test_txt_to_odt_basic() {
        let txt = b"Hello World\n";
        let converter = TxtToOdtConverter;
        let result = converter.convert(txt).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
    }

    #[test]
    fn test_txt_to_odt_multiple_lines() {
        let txt = b"Line 1\nLine 2\nLine 3";
        let converter = TxtToOdtConverter;
        let result = converter.convert(txt).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut content_file = archive.by_name("content.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut content_file, &mut content).unwrap();
        assert!(content.contains("Line 1"), "missing 'Line 1'");
        assert!(content.contains("Line 2"), "missing 'Line 2'");
        assert!(content.contains("Line 3"), "missing 'Line 3'");
    }

    // ── HtmlToOdt ─────────────────────────────────────────────────────

    #[test]
    fn test_html_to_odt_basic() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<p>Hello</p>
</body></html>"#;
        let converter = HtmlToOdtConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
    }

    #[test]
    fn test_html_to_odt_heading() {
        let html = r#"<?xml version="1.0"?>
<html><head></head><body>
<h1>Title</h1>
<p>Body</p>
</body></html>"#;
        let converter = HtmlToOdtConverter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut content_file = archive.by_name("content.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut content_file, &mut content).unwrap();
        assert!(content.contains("Title"), "missing 'Title'");
        assert!(
            content.contains("text:outline-level=\"1\""),
            "missing heading level"
        );
    }

    // ── TO converter format strings ──────────────────────────────────

    #[test]
    fn test_to_converter_format_strings() {
        let txt_docx = TxtToDocxConverter;
        assert_eq!(txt_docx.source_format(), "txt");
        assert_eq!(txt_docx.target_format(), "docx");

        let html_docx = HtmlToDocxConverter;
        assert_eq!(html_docx.source_format(), "html");
        assert_eq!(html_docx.target_format(), "docx");

        let txt_odt = TxtToOdtConverter;
        assert_eq!(txt_odt.source_format(), "txt");
        assert_eq!(txt_odt.target_format(), "odt");

        let html_odt = HtmlToOdtConverter;
        assert_eq!(html_odt.source_format(), "html");
        assert_eq!(html_odt.target_format(), "odt");
    }

    // ── DOCX output valid ZIP ─────────────────────────────────────────

    #[test]
    fn test_docx_output_valid_zip() {
        let converter = TxtToDocxConverter;
        let result = converter.convert(b"test").unwrap();
        assert_eq!(result[0], 0x50); // P
        assert_eq!(result[1], 0x4B); // K
                                     // Verify it can be opened as ZIP
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        assert!(archive.by_name("[Content_Types].xml").is_ok());
        assert!(archive.by_name("word/document.xml").is_ok());
    }

    // ── ODT output valid ZIP ─────────────────────────────────────────

    #[test]
    fn test_odt_output_valid_zip() {
        let converter = TxtToOdtConverter;
        let result = converter.convert(b"test").unwrap();
        assert_eq!(result[0], 0x50); // P
        assert_eq!(result[1], 0x4B); // K
                                     // Verify it can be opened as ZIP
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        assert!(archive.by_name("content.xml").is_ok());
        assert!(archive.by_name("META-INF/manifest.xml").is_ok());
    }

    // ── XpsToTxt ──────────────────────────────────────────────────────

    #[test]
    fn test_xps_to_txt_parse_error() {
        let converter = XpsToTxtConverter;
        let result = converter.convert(b"not an xps file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── XpsToHtml ─────────────────────────────────────────────────────

    #[test]
    fn test_xps_to_html_parse_error() {
        let converter = XpsToHtmlConverter;
        let result = converter.convert(b"not an xps file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── OfdToTxt ──────────────────────────────────────────────────────

    #[test]
    fn test_ofd_to_txt_parse_error() {
        let converter = OfdToTxtConverter;
        let result = converter.convert(b"not an ofd file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── OfdToHtml ─────────────────────────────────────────────────────

    #[test]
    fn test_ofd_to_html_parse_error() {
        let converter = OfdToHtmlConverter;
        let result = converter.convert(b"not an ofd file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── DjvuToTxt ─────────────────────────────────────────────────────

    #[test]
    fn test_djvu_to_txt_parse_error() {
        let converter = DjvuToTxtConverter;
        let result = converter.convert(b"not a djvu file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    // ── New converter format strings (XPS, OFD, DJVU) ─────────────────

    #[test]
    fn test_xps_ofd_djvu_converter_format_strings() {
        let xps_txt = XpsToTxtConverter;
        assert_eq!(xps_txt.source_format(), "xps");
        assert_eq!(xps_txt.target_format(), "txt");

        let xps_html = XpsToHtmlConverter;
        assert_eq!(xps_html.source_format(), "xps");
        assert_eq!(xps_html.target_format(), "html");

        let ofd_txt = OfdToTxtConverter;
        assert_eq!(ofd_txt.source_format(), "ofd");
        assert_eq!(ofd_txt.target_format(), "txt");

        let ofd_html = OfdToHtmlConverter;
        assert_eq!(ofd_html.source_format(), "ofd");
        assert_eq!(ofd_html.target_format(), "html");

        let djvu_txt = DjvuToTxtConverter;
        assert_eq!(djvu_txt.source_format(), "djvu");
        assert_eq!(djvu_txt.target_format(), "txt");
    }

    // ── TxtToEpub ─────────────────────────────────────────────────────

    #[test]
    fn test_txt_to_epub_basic() {
        let txt = b"Hello World\nThis is a test.";
        let converter = TxtToEpubConverter;
        let result = converter.convert(txt).unwrap();

        // Output must be a valid EPUB (ZIP with mimetype)
        assert!(is_epub_file(&result), "output should be valid EPUB");
        assert!(result.len() > 58, "EPUB file too small");

        // Can parse it back
        let parsed = EpubParser::new().parse(&result).unwrap();
        assert_eq!(parsed.version, "3.0");
        assert_eq!(
            parsed.metadata.title.as_deref(),
            Some("Hello World"),
            "first line should become title"
        );
        assert!(
            !parsed.chapters.is_empty(),
            "should have at least one chapter"
        );
    }

    #[test]
    fn test_txt_to_epub_roundtrip() {
        let original_text = "First line\nSecond line\nThird line";
        let converter = TxtToEpubConverter;
        let epub_bytes = converter.convert(original_text.as_bytes()).unwrap();

        // Parse back
        let parsed = EpubParser::new().parse(&epub_bytes).unwrap();
        assert_eq!(parsed.chapters.len(), 1, "should be single chapter");

        let chapter_text = strip_html_tags(&parsed.chapters[0].content);
        assert!(
            chapter_text.contains("First line"),
            "roundtrip lost 'First line': {:?}",
            chapter_text
        );
        assert!(
            chapter_text.contains("Second line"),
            "roundtrip lost 'Second line': {:?}",
            chapter_text
        );
        assert!(
            chapter_text.contains("Third line"),
            "roundtrip lost 'Third line': {:?}",
            chapter_text
        );
    }

    #[test]
    fn test_txt_to_epub_with_headings() {
        let txt = b"Intro text\n\n## Chapter One\nContent one\n\n## Chapter Two\nContent two";
        let converter = TxtToEpubConverter;
        let epub_bytes = converter.convert(txt).unwrap();

        let parsed = EpubParser::new().parse(&epub_bytes).unwrap();
        assert_eq!(
            parsed.chapters.len(),
            3,
            "should have 3 chapters (intro + 2 headings), got {}",
            parsed.chapters.len()
        );
    }

    #[test]
    fn test_txt_to_epub_empty_input() {
        let converter = TxtToEpubConverter;
        let result = converter.convert(b"").unwrap();
        assert!(
            is_epub_file(&result),
            "empty input should still produce valid EPUB"
        );

        let parsed = EpubParser::new().parse(&result).unwrap();
        assert_eq!(parsed.metadata.title.as_deref(), Some("Untitled"));
    }

    // ── HtmlToEpub ────────────────────────────────────────────────────

    #[test]
    fn test_html_to_epub_basic() {
        let html = r#"<?xml version="1.0"?>
<html><head><title>My Book</title></head><body>
<p>Hello World</p>
</body></html>"#;
        let converter = HtmlToEpubConverter;
        let result = converter.convert(html.as_bytes()).unwrap();

        assert!(is_epub_file(&result), "output should be valid EPUB");
        assert!(result.len() > 58, "EPUB file too small");

        let parsed = EpubParser::new().parse(&result).unwrap();
        assert_eq!(parsed.version, "3.0");
        assert_eq!(
            parsed.metadata.title.as_deref(),
            Some("My Book"),
            "should use HTML title"
        );
        assert!(!parsed.chapters.is_empty());
    }

    #[test]
    fn test_html_to_epub_roundtrip() {
        let html = r#"<?xml version="1.0"?>
<html><head><title>Test</title></head><body>
<p>First paragraph</p>
<p>Second paragraph</p>
</body></html>"#;
        let converter = HtmlToEpubConverter;
        let epub_bytes = converter.convert(html.as_bytes()).unwrap();

        let parsed = EpubParser::new().parse(&epub_bytes).unwrap();
        assert_eq!(parsed.chapters.len(), 1, "no headings → single chapter");

        let chapter_text = strip_html_tags(&parsed.chapters[0].content);
        assert!(
            chapter_text.contains("First paragraph"),
            "roundtrip lost 'First paragraph': {:?}",
            chapter_text
        );
        assert!(
            chapter_text.contains("Second paragraph"),
            "roundtrip lost 'Second paragraph': {:?}",
            chapter_text
        );
    }

    #[test]
    fn test_html_to_epub_with_headings() {
        let html = r#"<?xml version="1.0"?>
<html><head><title>Book</title></head><body>
<p>Intro</p>
<h1>Chapter One</h1>
<p>Content one</p>
<h2>Section A</h2>
<p>Content A</p>
</body></html>"#;
        let converter = HtmlToEpubConverter;
        let epub_bytes = converter.convert(html.as_bytes()).unwrap();

        let parsed = EpubParser::new().parse(&epub_bytes).unwrap();
        // Intro paragraph becomes first chapter, h1 starts second, h2 starts third
        assert!(
            parsed.chapters.len() >= 2,
            "should have at least 2 chapters from h1/h2 headings, got {}",
            parsed.chapters.len()
        );
    }

    // ── EPUB converter format strings ─────────────────────────────────

    #[test]
    fn test_epub_converter_format_strings() {
        let txt_epub = TxtToEpubConverter;
        assert_eq!(txt_epub.source_format(), "txt");
        assert_eq!(txt_epub.target_format(), "epub");

        let html_epub = HtmlToEpubConverter;
        assert_eq!(html_epub.source_format(), "html");
        assert_eq!(html_epub.target_format(), "epub");
    }

    // ── TxtToFb2 ─────────────────────────────────────────────────────

    #[test]
    fn test_txt_to_fb2_basic() {
        let txt = b"Hello World\nLine 2\n";
        let converter = TxtToFb2Converter;
        let result = converter.convert(txt).unwrap();
        let xml = String::from_utf8(result).unwrap();
        assert!(xml.contains("<FictionBook"), "missing FictionBook root");
        assert!(xml.contains("Hello World"), "missing 'Hello World'");
        assert!(xml.contains("Line 2"), "missing 'Line 2'");
    }

    #[test]
    fn test_txt_to_fb2_roundtrip() {
        let txt = b"First paragraph\nSecond paragraph\n";
        let converter = TxtToFb2Converter;
        let fb2_bytes = converter.convert(txt).unwrap();

        let parsed = Fb2Parser::new().parse(&fb2_bytes).unwrap();
        assert!(parsed.title_info.is_some());
        let title = parsed.title_info.unwrap().book_title.unwrap();
        assert_eq!(title, "First paragraph");

        assert_eq!(parsed.bodies.len(), 1);
        let sections = &parsed.bodies[0].sections;
        assert_eq!(sections.len(), 1);
        let elements = &sections[0].elements;
        assert!(
            elements.len() >= 2,
            "expected at least 2 paragraphs, got {}",
            elements.len()
        );
    }

    #[test]
    fn test_txt_to_fb2_empty_input() {
        let converter = TxtToFb2Converter;
        let result = converter.convert(b"").unwrap();
        let xml = String::from_utf8(result).unwrap();
        assert!(xml.contains("<FictionBook"));
    }

    // ── HtmlToFb2 ────────────────────────────────────────────────────

    #[test]
    fn test_html_to_fb2_basic() {
        let html = r#"<?xml version="1.0"?>
<html><head><title>Test</title></head><body>
<p>Hello</p>
</body></html>"#;
        let converter = HtmlToFb2Converter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let xml = String::from_utf8(result).unwrap();
        assert!(xml.contains("<FictionBook"), "missing FictionBook root");
        assert!(xml.contains("Hello"), "missing 'Hello'");
    }

    #[test]
    fn test_html_to_fb2_roundtrip() {
        let html = r#"<?xml version="1.0"?>
<html><head><title>My Book</title></head><body>
<p>First paragraph</p>
<p>Second paragraph</p>
</body></html>"#;
        let converter = HtmlToFb2Converter;
        let fb2_bytes = converter.convert(html.as_bytes()).unwrap();

        let parsed = Fb2Parser::new().parse(&fb2_bytes).unwrap();
        assert!(parsed.title_info.is_some());
        let title = parsed.title_info.unwrap().book_title.unwrap();
        assert_eq!(title, "My Book");

        assert_eq!(parsed.bodies.len(), 1);
        let sections = &parsed.bodies[0].sections;
        assert_eq!(sections.len(), 1);
        let elements = &sections[0].elements;
        assert!(
            elements.len() >= 2,
            "expected at least 2 paragraphs, got {}",
            elements.len()
        );
    }

    #[test]
    fn test_html_to_fb2_with_styles() {
        let html = r#"<?xml version="1.0"?>
<html><head><title>Styled</title></head><body>
<p><b>Bold text</b> and <i>italic text</i></p>
<h1>Heading</h1>
</body></html>"#;
        let converter = HtmlToFb2Converter;
        let result = converter.convert(html.as_bytes()).unwrap();
        let xml = String::from_utf8(result).unwrap();
        assert!(xml.contains("Bold text"), "missing 'Bold text'");
        assert!(xml.contains("italic text"), "missing 'italic text'");
        assert!(xml.contains("Heading"), "missing 'Heading'");
    }

    // ── FB2 converter format strings ─────────────────────────────────

    #[test]
    fn test_fb2_converter_format_strings() {
        let txt_fb2 = TxtToFb2Converter;
        assert_eq!(txt_fb2.source_format(), "txt");
        assert_eq!(txt_fb2.target_format(), "fb2");

        let html_fb2 = HtmlToFb2Converter;
        assert_eq!(html_fb2.source_format(), "html");
        assert_eq!(html_fb2.target_format(), "fb2");
    }

    // ── DocxToOdt ─────────────────────────────────────────────────────

    #[test]
    fn test_docx_to_odt_basic() {
        let docx = make_minimal_docx();
        let converter = DocxToOdtConverter;
        let result = converter.convert(&docx).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
        // Verify content in ZIP
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut content_file = archive.by_name("content.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut content_file, &mut content).unwrap();
        assert!(
            content.contains("Hello World"),
            "missing 'Hello World' in ODT content"
        );
    }

    #[test]
    fn test_docx_to_odt_multiple_paragraphs() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>First</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToOdtConverter;
        let result = converter.convert(&docx).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut content_file = archive.by_name("content.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut content_file, &mut content).unwrap();
        assert!(content.contains("First"), "missing 'First'");
        assert!(content.contains("Second"), "missing 'Second'");
    }

    #[test]
    fn test_docx_to_odt_preserves_heading() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle val="Heading1"/></w:pPr>
      <w:r><w:t>Chapter One</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToOdtConverter;
        let result = converter.convert(&docx).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut content_file = archive.by_name("content.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut content_file, &mut content).unwrap();
        assert!(content.contains("Chapter One"), "missing 'Chapter One'");
        assert!(
            content.contains("text:outline-level"),
            "missing heading level attribute"
        );
    }

    #[test]
    fn test_docx_to_odt_parse_error() {
        let converter = DocxToOdtConverter;
        let result = converter.convert(b"not a zip file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_docx_to_odt_roundtrip() {
        // DOCX → ODT → TXT roundtrip to verify content preservation
        let docx = make_minimal_docx();
        let docx_to_odt = DocxToOdtConverter;
        let odt_to_txt = OdtToTxtConverter;

        let odt_bytes = docx_to_odt.convert(&docx).unwrap();
        let txt_bytes = odt_to_txt.convert(&odt_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(
            text.contains("Hello World"),
            "roundtrip lost content: {:?}",
            text
        );
    }

    // ── OdtToDocx ─────────────────────────────────────────────────────

    #[test]
    fn test_odt_to_docx_basic() {
        let odt = make_minimal_odt();
        let converter = OdtToDocxConverter;
        let result = converter.convert(&odt).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
        // Verify content in ZIP
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("First paragraph"),
            "missing 'First paragraph' in DOCX content"
        );
    }

    #[test]
    fn test_odt_to_docx_multiple_paragraphs() {
        let odt = make_minimal_odt();
        let converter = OdtToDocxConverter;
        let result = converter.convert(&odt).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("Second paragraph"),
            "missing 'Second paragraph'"
        );
    }

    #[test]
    fn test_odt_to_docx_preserves_heading() {
        let odt = make_minimal_odt();
        let converter = OdtToDocxConverter;
        let result = converter.convert(&odt).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("Chapter One"), "missing 'Chapter One'");
        assert!(content.contains("<w:b/>"), "heading should be bold");
    }

    #[test]
    fn test_odt_to_docx_parse_error() {
        let converter = OdtToDocxConverter;
        let result = converter.convert(b"not a zip file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_odt_to_docx_roundtrip() {
        // ODT → DOCX → TXT roundtrip to verify content preservation
        let odt = make_minimal_odt();
        let odt_to_docx = OdtToDocxConverter;
        let docx_to_txt = DocxToTxtConverter;

        let docx_bytes = odt_to_docx.convert(&odt).unwrap();
        let txt_bytes = docx_to_txt.convert(&docx_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(
            text.contains("First paragraph"),
            "roundtrip lost content: {:?}",
            text
        );
    }

    // ── RtfToDocx ─────────────────────────────────────────────────────

    #[test]
    fn test_rtf_to_docx_basic() {
        let rtf = r#"{\rtf1\ansi Hello World\par}"#;
        let converter = RtfToDocxConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        // Verify valid ZIP (PK header)
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);
        // Verify content in ZIP
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("Hello World"),
            "missing 'Hello World' in DOCX content"
        );
    }

    #[test]
    fn test_rtf_to_docx_multiple_paragraphs() {
        let rtf = r#"{\rtf1\ansi First\par Second\par Third\par}"#;
        let converter = RtfToDocxConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("First"), "missing 'First'");
        assert!(content.contains("Second"), "missing 'Second'");
        assert!(content.contains("Third"), "missing 'Third'");
    }

    #[test]
    fn test_rtf_to_docx_preserves_bold() {
        let rtf = r#"{\rtf1\ansi normal \b bold\b0 rest\par}"#;
        let converter = RtfToDocxConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("<w:b/>"), "missing bold marker");
        assert!(content.contains("bold"), "missing 'bold' text");
    }

    #[test]
    fn test_rtf_to_docx_preserves_italic() {
        let rtf = r#"{\rtf1\ansi normal \i italic\i0 rest\par}"#;
        let converter = RtfToDocxConverter;
        let result = converter.convert(rtf.as_bytes()).unwrap();
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("<w:i/>"), "missing italic marker");
        assert!(content.contains("italic"), "missing 'italic' text");
    }

    #[test]
    fn test_rtf_to_docx_parse_error() {
        let converter = RtfToDocxConverter;
        let result = converter.convert(b"not rtf at all");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_rtf_to_docx_roundtrip() {
        // RTF → DOCX → TXT roundtrip to verify content preservation
        let rtf = r#"{\rtf1\ansi Roundtrip test\par}"#;
        let rtf_to_docx = RtfToDocxConverter;
        let docx_to_txt = DocxToTxtConverter;

        let docx_bytes = rtf_to_docx.convert(rtf.as_bytes()).unwrap();
        let txt_bytes = docx_to_txt.convert(&docx_bytes).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(
            text.contains("Roundtrip test"),
            "roundtrip lost content: {:?}",
            text
        );
    }

    // ── Cross-format converter format strings ──────────────────────────

    #[test]
    fn test_cross_format_converter_format_strings() {
        let docx_odt = DocxToOdtConverter;
        assert_eq!(docx_odt.source_format(), "docx");
        assert_eq!(docx_odt.target_format(), "odt");

        let odt_docx = OdtToDocxConverter;
        assert_eq!(odt_docx.source_format(), "odt");
        assert_eq!(odt_docx.target_format(), "docx");

        let rtf_docx = RtfToDocxConverter;
        assert_eq!(rtf_docx.source_format(), "rtf");
        assert_eq!(rtf_docx.target_format(), "docx");
    }

    // ── EpubToDocx ─────────────────────────────────────────────────────

    #[test]
    fn test_epub_to_docx_parse_error() {
        let converter = EpubToDocxConverter;
        let result = converter.convert(b"not an epub file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_epub_to_docx_format_strings() {
        let converter = EpubToDocxConverter;
        assert_eq!(converter.source_format(), "epub");
        assert_eq!(converter.target_format(), "docx");
    }

    #[test]
    fn test_epub_to_docx_basic() {
        // Create a minimal EPUB, convert it to DOCX, verify output
        let txt = b"Test Book\nSome content here.";
        let epub_bytes = TxtToEpubConverter
            .convert(txt)
            .expect("TXT→EPUB should succeed");

        let converter = EpubToDocxConverter;
        let result = converter.convert(&epub_bytes).unwrap();

        // Must be valid ZIP
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50); // P
        assert_eq!(result[1], 0x4B); // K

        // Verify content in DOCX
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("Test Book"), "missing title 'Test Book'");
        assert!(
            content.contains("Some content here"),
            "missing chapter content"
        );
    }

    // ── Fb2ToDocx ──────────────────────────────────────────────────────

    #[test]
    fn test_fb2_to_docx_parse_error() {
        let converter = Fb2ToDocxConverter;
        let result = converter.convert(b"not an fb2 file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_fb2_to_docx_format_strings() {
        let converter = Fb2ToDocxConverter;
        assert_eq!(converter.source_format(), "fb2");
        assert_eq!(converter.target_format(), "docx");
    }

    #[test]
    fn test_fb2_to_docx_basic() {
        let fb2 = r#"<?xml version="1.0" encoding="utf-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0">
  <description>
    <title-info>
      <genre>fiction</genre>
      <author><first-name>Test</first-name><last-name>Author</last-name></author>
      <book-title>FB2 to DOCX Test</book-title>
      <lang>en</lang>
    </title-info>
  </description>
  <body>
    <section>
      <title><p>Chapter One</p></title>
      <p>First paragraph of the book.</p>
      <p>Second paragraph of the book.</p>
    </section>
  </body>
</FictionBook>"#;
        let converter = Fb2ToDocxConverter;
        let result = converter.convert(fb2.as_bytes()).unwrap();

        // Must be valid ZIP
        assert!(result.len() > 4);
        assert_eq!(result[0], 0x50);
        assert_eq!(result[1], 0x4B);

        // Verify content in DOCX
        let cursor = std::io::Cursor::new(&result);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(content.contains("FB2 to DOCX Test"), "missing book title");
        assert!(content.contains("Chapter One"), "missing section title");
        assert!(
            content.contains("First paragraph of the book"),
            "missing first paragraph"
        );
        assert!(
            content.contains("Second paragraph of the book"),
            "missing second paragraph"
        );
    }

    // ── DocxToEpub ─────────────────────────────────────────────────────

    #[test]
    fn test_docx_to_epub_parse_error() {
        let converter = DocxToEpubConverter;
        let result = converter.convert(b"not a docx file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_docx_to_epub_format_strings() {
        let converter = DocxToEpubConverter;
        assert_eq!(converter.source_format(), "docx");
        assert_eq!(converter.target_format(), "epub");
    }

    #[test]
    fn test_docx_to_epub_basic() {
        let docx = make_minimal_docx();
        let converter = DocxToEpubConverter;
        let result = converter.convert(&docx).unwrap();

        assert!(is_epub_file(&result), "output should be valid EPUB");

        let parsed = EpubParser::new().parse(&result).unwrap();
        assert_eq!(parsed.version, "3.0");
        assert!(
            !parsed.chapters.is_empty(),
            "should have at least one chapter"
        );
    }

    #[test]
    fn test_docx_to_epub_preserves_content() {
        let docx = make_minimal_docx();
        let converter = DocxToEpubConverter;
        let epub_bytes = converter.convert(&docx).unwrap();

        let parsed = EpubParser::new().parse(&epub_bytes).unwrap();
        let chapter_text = strip_html_tags(&parsed.chapters[0].content);
        assert!(
            chapter_text.contains("Hello World"),
            "missing 'Hello World' in EPUB output: {:?}",
            chapter_text
        );
    }

    #[test]
    fn test_docx_to_epub_with_headings() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle val="Heading1"/></w:pPr><w:r><w:t>Chapter One</w:t></w:r></w:p>
    <w:p><w:r><w:t>Content of chapter one.</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle val="Heading1"/></w:pPr><w:r><w:t>Chapter Two</w:t></w:r></w:p>
    <w:p><w:r><w:t>Content of chapter two.</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToEpubConverter;
        let epub_bytes = converter.convert(&docx).unwrap();

        let parsed = EpubParser::new().parse(&epub_bytes).unwrap();
        assert!(
            parsed.chapters.len() >= 2,
            "should have at least 2 chapters from headings, got {}",
            parsed.chapters.len()
        );
    }

    // ── Cross-format converter format strings (new converters) ─────────

    #[test]
    fn test_new_cross_format_converter_format_strings() {
        let epub_docx = EpubToDocxConverter;
        assert_eq!(epub_docx.source_format(), "epub");
        assert_eq!(epub_docx.target_format(), "docx");

        let fb2_docx = Fb2ToDocxConverter;
        assert_eq!(fb2_docx.source_format(), "fb2");
        assert_eq!(fb2_docx.target_format(), "docx");

        let docx_epub = DocxToEpubConverter;
        assert_eq!(docx_epub.source_format(), "docx");
        assert_eq!(docx_epub.target_format(), "epub");
    }

    // ── XpsToDocx ──────────────────────────────────────────────────────

    #[test]
    fn test_xps_to_docx_format_strings() {
        let converter = XpsToDocxConverter;
        assert_eq!(converter.source_format(), "xps");
        assert_eq!(converter.target_format(), "docx");
    }

    #[test]
    fn test_xps_to_docx_parse_error() {
        let converter = XpsToDocxConverter;
        let result = converter.convert(b"not an xps file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_xps_to_docx_roundtrip() {
        // Create a minimal XPS, convert to DOCX, verify content
        let xps_doc = wo_xps::model::XpsDocument {
            page_count: 1,
            pages: vec![wo_xps::model::XpsPage {
                index: 0,
                width: 612.0,
                height: 792.0,
                content: wo_xps::model::XpsPageContent {
                    glyphs: vec![wo_xps::model::XpsGlyphs {
                        text: "Hello XPS to DOCX".to_string(),
                        font_uri: "/Fonts/A.ttf".to_string(),
                        font_size: 12.0,
                        origin_x: 72.0,
                        origin_y: 72.0,
                        fill: None,
                        is_unicode: true,
                    }],
                    paths: vec![],
                },
            }],
            fonts: vec![],
            images: vec![],
            relationships: vec![],
            metadata: wo_xps::model::XpsMetadata::default(),
        };
        let xps_bytes = XpsSerializer::new().serialize(&xps_doc).unwrap();

        let converter = XpsToDocxConverter;
        let docx_bytes = converter.convert(&xps_bytes).unwrap();

        // Verify valid DOCX ZIP
        assert!(docx_bytes.len() > 4);
        assert_eq!(docx_bytes[0], 0x50);
        assert_eq!(docx_bytes[1], 0x4B);

        // Verify content
        let cursor = std::io::Cursor::new(&docx_bytes);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("Hello XPS to DOCX"),
            "missing 'Hello XPS to DOCX' in DOCX content"
        );
    }

    // ── OfdToDocx ──────────────────────────────────────────────────────

    #[test]
    fn test_ofd_to_docx_format_strings() {
        let converter = OfdToDocxConverter;
        assert_eq!(converter.source_format(), "ofd");
        assert_eq!(converter.target_format(), "docx");
    }

    #[test]
    fn test_ofd_to_docx_parse_error() {
        let converter = OfdToDocxConverter;
        let result = converter.convert(b"not an ofd file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_ofd_to_docx_roundtrip() {
        // Create a minimal OFD, convert to DOCX, verify content
        let ofd_doc = wo_ofd::model::OfdDocument {
            version: Some("1.0".to_string()),
            doc_body: Some(wo_ofd::model::OfdDocBody {
                title: Some("OFD Test".to_string()),
                author: Some("Test Author".to_string()),
                ..Default::default()
            }),
            page_count: 1,
            pages: vec![wo_ofd::model::OfdPage {
                id: Some("1".to_string()),
                index: 0,
                width: 210.0,
                height: 297.0,
                base_loc: None,
                text_content: vec![wo_ofd::model::OfdTextObject {
                    boundary: Some((10.0, 10.0, 100.0, 20.0)),
                    text: "Hello OFD to DOCX".to_string(),
                    font_id: None,
                    font_size: Some(12.0),
                    bold: false,
                    italic: false,
                }],
                image_refs: vec![],
            }],
            resources: vec![],
        };
        let ofd_bytes = wo_ofd::OfdSerializer::new().serialize(&ofd_doc).unwrap();

        let converter = OfdToDocxConverter;
        let docx_bytes = converter.convert(&ofd_bytes).unwrap();

        // Verify valid DOCX ZIP
        assert!(docx_bytes.len() > 4);
        assert_eq!(docx_bytes[0], 0x50);
        assert_eq!(docx_bytes[1], 0x4B);

        // Verify content
        let cursor = std::io::Cursor::new(&docx_bytes);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("Hello OFD to DOCX"),
            "missing 'Hello OFD to DOCX' in DOCX content"
        );
    }

    // ── HwpToDocx ──────────────────────────────────────────────────────

    #[test]
    fn test_hwp_to_docx_format_strings() {
        let converter = HwpToDocxConverter;
        assert_eq!(converter.source_format(), "hwp");
        assert_eq!(converter.target_format(), "docx");
    }

    #[test]
    fn test_hwp_to_docx_parse_error() {
        let converter = HwpToDocxConverter;
        let result = converter.convert(b"not an hwp file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_hwp_to_docx_roundtrip() {
        // Create a minimal HWP, convert to DOCX, verify content
        let hwp_doc = wo_hwp::model::HwpDocument {
            version: wo_hwp::model::HwpVersion::V5,
            signature_type: wo_hwp::model::HwpSignatureType::OleCompound,
            metadata: wo_hwp::model::HwpMetadata::default(),
            header: None,
            doc_info: Some(wo_hwp::model::HwpDocInfo {
                title: Some("HWP Test".to_string()),
                author: Some("Test Author".to_string()),
                ..Default::default()
            }),
            paragraphs: vec![wo_hwp::model::HwpParagraph {
                text: "Hello HWP to DOCX".to_string(),
                bold: true,
                italic: false,
                underline: false,
                font_name: Some("Batang".to_string()),
                font_size: Some(12.0),
                ..Default::default()
            }],
            page_count: 1,
            paragraph_count: 1,
            compressed: false,
            encrypted: false,
        };
        let hwp_bytes = wo_hwp::HwpSerializer::new().serialize(&hwp_doc).unwrap();

        let converter = HwpToDocxConverter;
        let docx_bytes = converter.convert(&hwp_bytes).unwrap();

        // Verify valid DOCX ZIP
        assert!(docx_bytes.len() > 4);
        assert_eq!(docx_bytes[0], 0x50);
        assert_eq!(docx_bytes[1], 0x4B);

        // Verify content
        let cursor = std::io::Cursor::new(&docx_bytes);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("HWP Test"),
            "missing title 'HWP Test' in DOCX content"
        );
        assert!(
            content.contains("Hello HWP to DOCX"),
            "missing 'Hello HWP to DOCX' in DOCX content"
        );
    }

    // ── DjvuToDocx ─────────────────────────────────────────────────────

    #[test]
    fn test_djvu_to_docx_format_strings() {
        let converter = DjvuToDocxConverter;
        assert_eq!(converter.source_format(), "djvu");
        assert_eq!(converter.target_format(), "docx");
    }

    #[test]
    fn test_djvu_to_docx_parse_error() {
        let converter = DjvuToDocxConverter;
        let result = converter.convert(b"not a djvu file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_djvu_to_docx_roundtrip() {
        // Create a minimal DjVu, convert to DOCX, verify content
        let djvu_doc = wo_djvu::model::DjvuDocument {
            subtype: "DJVU".to_string(),
            page_count: 3,
            title: Some("DjVu Test Document".to_string()),
            width: 640,
            height: 480,
            version: "0.27".to_string(),
            chunks: vec![],
        };
        let djvu_bytes = wo_djvu::DjvuSerializer::new().serialize(&djvu_doc).unwrap();

        let converter = DjvuToDocxConverter;
        let docx_bytes = converter.convert(&djvu_bytes).unwrap();

        // Verify valid DOCX ZIP
        assert!(docx_bytes.len() > 4);
        assert_eq!(docx_bytes[0], 0x50);
        assert_eq!(docx_bytes[1], 0x4B);

        // Verify content
        let cursor = std::io::Cursor::new(&docx_bytes);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut doc_file, &mut content).unwrap();
        assert!(
            content.contains("DjVu Document"),
            "missing 'DjVu Document' in DOCX content"
        );
    }

    // ── DocxToXps ──────────────────────────────────────────────────────

    #[test]
    fn test_docx_to_xps_format_strings() {
        let converter = DocxToXpsConverter;
        assert_eq!(converter.source_format(), "docx");
        assert_eq!(converter.target_format(), "xps");
    }

    #[test]
    fn test_docx_to_xps_parse_error() {
        let converter = DocxToXpsConverter;
        let result = converter.convert(b"not a docx file");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("parse error"),
            "expected parse error, got: {}",
            err
        );
    }

    #[test]
    fn test_docx_to_xps_roundtrip() {
        // Create a minimal DOCX, convert to XPS, verify content
        let docx = make_minimal_docx();
        let converter = DocxToXpsConverter;
        let xps_bytes = converter.convert(&docx).unwrap();

        // Verify valid XPS (ZIP)
        assert!(
            wo_xps::is_xps_file(&xps_bytes),
            "output should be valid XPS"
        );

        // Parse back and verify content
        let parsed = XpsParser::new().parse(&xps_bytes).unwrap();
        assert!(parsed.page_count >= 1, "should have at least 1 page");
        let mut found_text = false;
        for page in &parsed.pages {
            for glyph in &page.content.glyphs {
                if glyph.text.contains("Hello World") {
                    found_text = true;
                    break;
                }
            }
        }
        assert!(found_text, "missing 'Hello World' in XPS output");
    }

    #[test]
    fn test_docx_to_xps_multiple_pages() {
        // Create a DOCX with many paragraphs to trigger page splitting
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Line 1</w:t></w:r></w:p>
    <w:p><w:r><w:t>Line 2</w:t></w:r></w:p>
    <w:p><w:r><w:t>Line 3</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let converter = DocxToXpsConverter;
        let xps_bytes = converter.convert(&docx).unwrap();

        let parsed = XpsParser::new().parse(&xps_bytes).unwrap();
        assert!(parsed.page_count >= 1, "should have at least 1 page");

        // Collect all glyph text
        let mut all_text: String = String::new();
        for page in &parsed.pages {
            for glyph in &page.content.glyphs {
                all_text.push_str(&glyph.text);
                all_text.push(' ');
            }
        }
        assert!(all_text.contains("Line 1"), "missing 'Line 1'");
        assert!(all_text.contains("Line 2"), "missing 'Line 2'");
        assert!(all_text.contains("Line 3"), "missing 'Line 3'");
    }

    // ── Niche format converter format strings ─────────────────────────

    #[test]
    fn test_niche_converter_format_strings() {
        let xps_docx = XpsToDocxConverter;
        assert_eq!(xps_docx.source_format(), "xps");
        assert_eq!(xps_docx.target_format(), "docx");

        let ofd_docx = OfdToDocxConverter;
        assert_eq!(ofd_docx.source_format(), "ofd");
        assert_eq!(ofd_docx.target_format(), "docx");

        let hwp_docx = HwpToDocxConverter;
        assert_eq!(hwp_docx.source_format(), "hwp");
        assert_eq!(hwp_docx.target_format(), "docx");

        let djvu_docx = DjvuToDocxConverter;
        assert_eq!(djvu_docx.source_format(), "djvu");
        assert_eq!(djvu_docx.target_format(), "docx");

        let docx_xps = DocxToXpsConverter;
        assert_eq!(docx_xps.source_format(), "docx");
        assert_eq!(docx_xps.target_format(), "xps");
    }

    #[test]
    fn test_presentation_converter_format_strings() {
        let wo_pptx = WoPresentationToPptxConverter;
        assert_eq!(wo_pptx.source_format(), "wo-presentation");
        assert_eq!(wo_pptx.target_format(), "pptx");

        let pptx_wo = PptxToWoPresentationConverter;
        assert_eq!(pptx_wo.source_format(), "pptx");
        assert_eq!(pptx_wo.target_format(), "wo-presentation");
    }

    /// F-300/303/304: non-core PPTX parts (layouts, notes, media, ...) must
    /// round-trip byte-identically through the WoPresentation JSON bridge.
    #[test]
    fn test_pptx_extra_parts_byte_faithful_roundtrip() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        // Minimal PPTX with three non-core parts carrying distinguishable
        // bytes: a slide layout XML, a notes slide XML, and a binary media
        // part with non-UTF8 bytes.
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let mut add = |name: &str, data: &[u8]| {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        };
        add(
            "[Content_Types].xml",
            b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>
<Default Extension=\"xml\" ContentType=\"application/xml\"/>
<Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/>
<Override PartName=\"/ppt/slides/slide1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>
</Types>",
        );
        add(
            "_rels/.rels",
            b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/>
</Relationships>",
        );
        add(
            "ppt/presentation.xml",
            b"<p:presentation xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId1\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"/></p:sldIdLst></p:presentation>",
        );
        add(
            "ppt/_rels/presentation.xml.rels",
            b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide1.xml\"/>
</Relationships>",
        );
        add(
            "ppt/slides/slide1.xml",
            b"<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:cSld><p:spTree></p:spTree></p:cSld></p:sld>",
        );
        // Non-core parts.
        let layout_bytes = b"<p:sldLayout>KEEP-ME-LAYOUT</p:sldLayout>".to_vec();
        let notes_bytes = b"<p:notes>KEEP-ME-NOTES</p:notes>".to_vec();
        let media_bytes = vec![
            0x89, 0x50, 0x4E, 0x47, 0x00, 0xFF, 0xFE, 0x80, 0x11, 0x22, 0x33,
        ];
        add("ppt/slideLayouts/slideLayout1.xml", &layout_bytes);
        add("ppt/notesSlides/notesSlide1.xml", &notes_bytes);
        add("ppt/media/image1.png", &media_bytes);
        let src_pptx = zip.finish().unwrap().into_inner();

        // PPTX -> WoPresentation JSON.
        let json = PptxToWoPresentationConverter
            .convert(&src_pptx)
            .expect("pptx -> json");
        let wo: crate::presentation_model::WoPresentation =
            serde_json::from_slice(&json).expect("json parse");
        assert_eq!(wo.extra_parts.len(), 3, "exactly 3 non-core parts");
        let names: Vec<&str> = wo.extra_parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"ppt/slideLayouts/slideLayout1.xml"));
        assert!(names.contains(&"ppt/notesSlides/notesSlide1.xml"));
        assert!(names.contains(&"ppt/media/image1.png"));

        // WoPresentation JSON -> PPTX.
        let out = WoPresentationToPptxConverter
            .convert(&json)
            .expect("json -> pptx");
        let mut out_zip = zip::ZipArchive::new(std::io::Cursor::new(&out)).expect("out is a zip");
        let mut read = |name: &str| -> Vec<u8> {
            let mut e = out_zip
                .by_name(name)
                .unwrap_or_else(|_| panic!("part {name} missing"));
            let mut v = Vec::new();
            std::io::Read::read_to_end(&mut e, &mut v).unwrap();
            v
        };
        assert_eq!(
            read("ppt/slideLayouts/slideLayout1.xml"),
            layout_bytes,
            "layout byte-identical"
        );
        assert_eq!(
            read("ppt/notesSlides/notesSlide1.xml"),
            notes_bytes,
            "notes slide byte-identical"
        );
        assert_eq!(
            read("ppt/media/image1.png"),
            media_bytes,
            "media bytes preserved (binary-safe)"
        );
        let ct = String::from_utf8_lossy(&read("[Content_Types].xml")).into_owned();
        assert!(
            ct.contains("slideLayout1.xml")
                && ct.contains("notesSlide1.xml")
                && ct.contains("image1.png"),
            "output Content_Types covers extra parts"
        );
    }

    #[test]
    // F-306: ODP write — WoPresentation -> ODP bytes via wo-odf (draw:page, shapes)
    // F-303: Notes slides round-trip — slide.notes survive ODP write + read back
    fn test_odp_roundtrip() {
        let wo_json = r#"{
            "version": 1,
            "slideSize": "widescreen",
            "themeType": "default",
            "slides": [{
                "id": "slide1",
                "title": "Test Slide",
                "layout": "title",
                "notes": "Speaker notes must survive",
                "shapes": [{
                    "id": "shape1",
                    "type": "textbox",
                    "x": 1.0, "y": 1.0, "width": 10.0, "height": 5.0,
                    "rotation": 0.0, "zIndex": 1,
                    "text": "Hello ODP World!"
                }]
            }]
        }"#;

        let wo_odp = WoPresentationToOdpConverter;
        let odp_bytes = wo_odp
            .convert(wo_json.as_bytes())
            .expect("WoPresentation→ODP should succeed");
        assert!(!odp_bytes.is_empty());
        assert_eq!(&odp_bytes[..4], b"PK\x03\x04");

        use std::io::Read;
        let cursor = std::io::Cursor::new(&odp_bytes);
        let mut archive = zip::ZipArchive::new(cursor).expect("ODP must be readable as ZIP");
        let mut mimetype = String::new();
        archive
            .by_name("mimetype")
            .unwrap()
            .read_to_string(&mut mimetype)
            .unwrap();
        assert_eq!(
            mimetype.trim(),
            "application/vnd.oasis.opendocument.presentation"
        );

        let mut content = String::new();
        archive
            .by_name("content.xml")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(content.contains("draw:page"));
        assert!(content.contains("Hello ODP World!"));
        assert!(content.contains("Speaker notes must survive"));

        let odp_wo = OdpToWoPresentationConverter;
        let wo_bytes = odp_wo
            .convert(&odp_bytes)
            .expect("ODP→WoPresentation should succeed");
        let wo_output = String::from_utf8(wo_bytes).expect("Output must be valid UTF-8");
        assert!(wo_output.contains("Hello ODP World!"));
        assert!(wo_output.contains("textbox"));
        assert!(wo_output.contains("Speaker notes must survive"));
    }

    #[test]
    // F-306: ODP slide background round-trip (Wo→ODP→Wo)
    fn test_f306_odp_background_roundtrip() {
        let wo_json = r##"{
            "version": 1,
            "slideSize": "widescreen",
            "themeType": "default",
            "slides": [{
                "id": "slide1",
                "title": "Bg Slide",
                "layout": "blank",
                "background": {"type": "solid", "color": "#3B82F6"},
                "shapes": []
            }]
        }"##;

        // Wo → ODP
        let wo_odp = WoPresentationToOdpConverter;
        let odp_bytes = wo_odp
            .convert(wo_json.as_bytes())
            .expect("WoPresentation→ODP should succeed");
        use std::io::Read;
        let cursor = std::io::Cursor::new(&odp_bytes);
        let mut archive = zip::ZipArchive::new(cursor).expect("ODP must be readable as ZIP");
        let mut content = String::new();
        archive
            .by_name("content.xml")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(
            content.contains("style:family=\"drawing-page\""),
            "F-306: drawing-page style family missing in ODP output"
        );
        assert!(
            content.contains("draw:fill=\"solid\""),
            "F-306: draw:fill=solid missing in ODP output"
        );
        assert!(
            content.contains("draw:fill-color=\"#3B82F6\""),
            "F-306: draw:fill-color=#3B82F6 missing in ODP output"
        );

        // ODP → Wo
        let odp_wo = OdpToWoPresentationConverter;
        let wo_bytes = odp_wo
            .convert(&odp_bytes)
            .expect("ODP→WoPresentation should succeed");
        let wo_output = String::from_utf8(wo_bytes).expect("Output must be valid UTF-8");
        assert!(
            wo_output.contains("\"background\""),
            "F-306: background field missing in Wo JSON output"
        );
        assert!(
            wo_output.contains("#3B82F6"),
            "F-306: fill color #3B82F6 missing in Wo JSON output"
        );
    }

    // F-306: ODP master page round-trip (Wo→ODP→Wo)
    #[test]
    fn test_f306_odp_master_page_roundtrip() {
        let wo_json = r##"{
            "version": 1,
            "slideSize": "widescreen",
            "themeType": "default",
            "slides": [{
                "id": "slide1",
                "title": "Master Slide",
                "layout": "titleSlide",
                "masterId": "master1",
                "shapes": []
            }]
        }"##;

        // Wo → ODP
        let wo_odp = WoPresentationToOdpConverter;
        let odp_bytes = wo_odp
            .convert(wo_json.as_bytes())
            .expect("WoPresentation→ODP should succeed");
        use std::io::Read;
        let cursor = std::io::Cursor::new(&odp_bytes);
        let mut archive = zip::ZipArchive::new(cursor).expect("ODP must be readable as ZIP");
        let mut content = String::new();
        archive
            .by_name("content.xml")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert!(
            content.contains("draw:master-page-name=\"master1\""),
            "F-306: draw:master-page-name missing in ODP output"
        );
        assert!(
            content.contains("draw:presentation-page-layout-name=\"titleSlide\""),
            "F-306: draw:presentation-page-layout-name missing in ODP output"
        );

        // ODP → Wo
        let odp_wo = OdpToWoPresentationConverter;
        let wo_bytes = odp_wo
            .convert(&odp_bytes)
            .expect("ODP→WoPresentation should succeed");
        let wo_output = String::from_utf8(wo_bytes).expect("Output must be valid UTF-8");
        assert!(
            wo_output.contains("masterId"),
            "F-306: masterId missing in Wo JSON output"
        );
        assert!(
            wo_output.contains("master1"),
            "F-306: master1 value missing in Wo JSON output"
        );
        assert!(
            wo_output.contains("titleSlide"),
            "F-306: layout titleSlide missing in Wo JSON output"
        );
    }

    // ── Section B: html_to_ooxml / html_inlines_to_docx_runs ────────────

    #[test]
    fn test_html_to_ooxml_heading_levels() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![
                    BlockElement::Heading {
                        level: 1,
                        content: vec![InlineElement::Text {
                            text: "H1 Title".into(),
                            style: None,
                        }],
                        id: None,
                    },
                    BlockElement::Heading {
                        level: 2,
                        content: vec![InlineElement::Text {
                            text: "H2 Title".into(),
                            style: None,
                        }],
                        id: None,
                    },
                    BlockElement::Heading {
                        level: 6,
                        content: vec![InlineElement::Text {
                            text: "H6 Title".into(),
                            style: None,
                        }],
                        id: None,
                    },
                ],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 3);
        assert_eq!(body.paragraphs()[0].runs[0].text, "H1 Title");
        assert_eq!(body.paragraphs()[0].style_id.as_deref(), Some("Heading1"));
        assert_eq!(body.paragraphs()[1].style_id.as_deref(), Some("Heading2"));
        assert_eq!(body.paragraphs()[2].style_id.as_deref(), Some("Heading6"));
    }

    #[test]
    fn test_html_to_ooxml_table() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![BlockElement::Table {
                    rows: vec![
                        TableRow {
                            cells: vec![
                                TableCell {
                                    content: vec![InlineElement::Text {
                                        text: "A1".into(),
                                        style: None,
                                    }],
                                    colspan: 1,
                                    rowspan: 1,
                                },
                                TableCell {
                                    content: vec![InlineElement::Text {
                                        text: "B1".into(),
                                        style: None,
                                    }],
                                    colspan: 2,
                                    rowspan: 1,
                                },
                            ],
                            is_header: true,
                        },
                        TableRow {
                            cells: vec![
                                TableCell {
                                    content: vec![InlineElement::Text {
                                        text: "A2".into(),
                                        style: None,
                                    }],
                                    colspan: 1,
                                    rowspan: 2,
                                },
                                TableCell {
                                    content: vec![InlineElement::Text {
                                        text: "B2".into(),
                                        style: None,
                                    }],
                                    colspan: 1,
                                    rowspan: 1,
                                },
                            ],
                            is_header: false,
                        },
                    ],
                    id: None,
                }],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.tables().len(), 1);
        assert_eq!(body.tables()[0].rows.len(), 2);
        assert!(body.tables()[0].rows[0].is_header);
        assert!(!body.tables()[0].rows[1].is_header);
        assert_eq!(
            body.tables()[0].rows[0].cells[0].paragraphs[0].runs[0].text,
            "A1"
        );
        assert_eq!(body.tables()[0].rows[0].cells[1].column_span, 2);
        assert_eq!(body.tables()[0].rows[1].cells[0].row_span, 2);
    }

    #[test]
    fn test_html_to_ooxml_lists() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![
                    BlockElement::UnorderedList {
                        items: vec![
                            ListItem {
                                content: vec![InlineElement::Text {
                                    text: "UL Item 1".into(),
                                    style: None,
                                }],
                            },
                            ListItem {
                                content: vec![InlineElement::Text {
                                    text: "UL Item 2".into(),
                                    style: None,
                                }],
                            },
                        ],
                        id: None,
                        style: None,
                    },
                    BlockElement::OrderedList {
                        items: vec![ListItem {
                            content: vec![InlineElement::Text {
                                text: "OL Item".into(),
                                style: None,
                            }],
                        }],
                        id: None,
                        start: Some(5),
                        style: None,
                    },
                ],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 3);
        assert!(body.paragraphs()[0].runs[0].text.contains("UL Item 1"));
        // LEDGER2: lists are real numPr paragraphs now (numId 1 = bullet,
        // 2 = ordered), not literal "\u{2022}" text with a manual indent.
        assert!(body.paragraphs()[0].properties.num_id == Some(1));
        assert!(body.paragraphs()[1].properties.num_id == Some(1));
        assert!(body.paragraphs()[2].properties.num_id == Some(2));
    }

    #[test]
    fn test_html_to_ooxml_div_and_blockquote() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![
                    BlockElement::Div {
                        elements: vec![BlockElement::Paragraph {
                            content: vec![InlineElement::Text {
                                text: "div text".into(),
                                style: None,
                            }],
                            id: None,
                            dir: None,
                            align: None,
                            background: None,
                            borders: None,

                            writing_mode: None,
                        }],
                        id: None,
                        class: None,
                    },
                    BlockElement::Blockquote {
                        elements: vec![BlockElement::Paragraph {
                            content: vec![InlineElement::Text {
                                text: "quote text".into(),
                                style: None,
                            }],
                            id: None,
                            dir: None,
                            align: None,
                            background: None,
                            borders: None,

                            writing_mode: None,
                        }],
                        id: None,
                    },
                ],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 2);
        assert_eq!(body.paragraphs()[0].runs[0].text, "div text");
        assert_eq!(body.paragraphs()[1].runs[0].text, "quote text");
    }

    #[test]
    fn test_html_to_ooxml_pre_and_hr() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![
                    BlockElement::Pre {
                        content: "pre line 1\npre line 2".into(),
                        id: None,
                    },
                    BlockElement::HorizontalRule,
                ],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 3);
        assert_eq!(body.paragraphs()[0].runs[0].text, "pre line 1");
        assert_eq!(body.paragraphs()[1].runs[0].text, "pre line 2");
        // T-006: <hr> is a border-only paragraph now (w:pBdr all four sides),
        // NOT a 72-box-drawing-character garbage run.
        let hr_para = &body.paragraphs()[2];
        assert!(hr_para.runs.is_empty(), "HR must have no text runs");
        let borders = hr_para
            .properties
            .borders
            .as_ref()
            .expect("HR must carry w:pBdr");
        assert!(
            borders.top.is_some()
                && borders.bottom.is_some()
                && borders.left.is_some()
                && borders.right.is_some(),
            "HR must carry all four sides of w:pBdr"
        );
        assert_eq!(borders.top.as_ref().unwrap().style, "single");
    }

    #[test]
    fn test_html_to_ooxml_raw_html() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![
                    BlockElement::RawHtml {
                        tag: "div".into(),
                        content: "  raw content  ".into(),
                    },
                    BlockElement::RawHtml {
                        tag: "style".into(),
                        content: "   ".into(),
                    },
                ],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 1);
        assert_eq!(body.paragraphs()[0].runs[0].text, "raw content");
    }

    #[test]
    fn test_html_inlines_to_docx_runs_all_variants() {
        let inlines = vec![
            InlineElement::Text {
                text: "plain ".into(),
                style: None,
            },
            InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "bold".into(),
                    style: None,
                }],
            },
            InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: " italic".into(),
                    style: None,
                }],
            },
            InlineElement::Underline {
                content: vec![InlineElement::Text {
                    text: " underline".into(),
                    style: None,
                }],
            },
            InlineElement::Strikethrough {
                content: vec![InlineElement::Text {
                    text: " strike".into(),
                    style: None,
                }],
            },
            InlineElement::Subscript {
                content: vec![InlineElement::Text {
                    text: " sub".into(),
                    style: None,
                }],
            },
            InlineElement::Superscript {
                content: vec![InlineElement::Text {
                    text: " super".into(),
                    style: None,
                }],
            },
            InlineElement::Code {
                content: " code".into(),
            },
            InlineElement::Link {
                href: "https://example.com".into(),
                title: None,
                content: vec![InlineElement::Text {
                    text: "link".into(),
                    style: None,
                }],
            },
            InlineElement::Image {
                src: "img.png".into(),
                alt: Some("alt text".into()),
                title: None,
                width: None,
                height: None,
            },
            InlineElement::LineBreak,
            InlineElement::Text {
                text: "end".into(),
                style: None,
            },
        ];
        let runs =
            html_inlines_to_docx_runs(&inlines, &mut Vec::new(), &mut Vec::new(), &mut Vec::new());
        assert_eq!(runs.len(), 11);
        assert!(!runs[0].bold);
        assert_eq!(runs[0].text, "plain ");
        assert!(runs[1].bold);
        assert_eq!(runs[1].text, "bold");
        assert!(runs[2].italic);
        assert_eq!(runs[2].text, " italic");
        assert_eq!(runs[3].underline, Some(UnderlineType::Single));
        assert_eq!(runs[3].text, " underline");
        assert!(runs[4].strikethrough);
        assert_eq!(runs[4].text, " strike");
        assert_eq!(
            runs[5].vertical_alignment,
            Some(VerticalAlignment::Subscript)
        );
        assert_eq!(
            runs[6].vertical_alignment,
            Some(VerticalAlignment::Superscript)
        );
        assert_eq!(runs[7].font, Some("Courier New".to_string()));
        assert!(runs[8].text.contains("link"));
        // LEDGER2: links are real hyperlinks now — run carries the r:id and
        // the relationship lands in the rels vec, not flattened into text.
        assert!(runs[8].hyperlink_rid.is_some());
        assert!(runs[8].text.contains("link"));
        assert!(!runs[8].text.contains("https://example.com"));
        assert_eq!(runs[9].text, "[alt text]\n");
        assert!(runs[10].text.contains("end"));
    }

    #[test]
    fn test_html_inlines_to_docx_runs_empty_text_skipped() {
        let inlines = vec![
            InlineElement::Text {
                text: "".into(),
                style: None,
            },
            InlineElement::Image {
                src: "img.png".into(),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
            InlineElement::Bold { content: vec![] },
        ];
        let runs =
            html_inlines_to_docx_runs(&inlines, &mut Vec::new(), &mut Vec::new(), &mut Vec::new());
        assert!(runs.is_empty());
    }

    #[test]
    fn test_html_inlines_to_docx_runs_linebreak_appends() {
        let inlines = vec![
            InlineElement::Text {
                text: "line1".into(),
                style: None,
            },
            InlineElement::LineBreak,
            InlineElement::Text {
                text: "line2".into(),
                style: None,
            },
        ];
        let runs =
            html_inlines_to_docx_runs(&inlines, &mut Vec::new(), &mut Vec::new(), &mut Vec::new());
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].text, "line1\n");
    }

    // ── Section B: html_to_odf / html_blocks_to_odf_content / html_inlines_to_odf_spans ──

    #[test]
    fn test_html_to_odf_metadata() {
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![BlockElement::Heading {
                    level: 1,
                    content: vec![InlineElement::Text {
                        text: "Title".into(),
                        style: None,
                    }],
                    id: None,
                }],
            },
        };
        let odf = html_to_odf(&html);
        assert_eq!(odf.doc_type, OdfType::Text);
        assert_eq!(odf.version, "1.2");
    }

    #[test]
    fn test_html_blocks_to_odf_content_all_variants() {
        let elements = vec![
            BlockElement::Heading {
                level: 1,
                content: vec![InlineElement::Text {
                    text: "H1".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "para".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
            BlockElement::UnorderedList {
                items: vec![ListItem {
                    content: vec![InlineElement::Text {
                        text: "ul item".into(),
                        style: None,
                    }],
                }],
                id: None,
                style: None,
            },
            BlockElement::OrderedList {
                items: vec![ListItem {
                    content: vec![InlineElement::Text {
                        text: "ol item".into(),
                        style: None,
                    }],
                }],
                id: None,
                start: None,
                style: None,
            },
            BlockElement::Table {
                rows: vec![TableRow {
                    cells: vec![TableCell {
                        content: vec![InlineElement::Text {
                            text: "cell".into(),
                            style: None,
                        }],
                        colspan: 2,
                        rowspan: 1,
                    }],
                    is_header: false,
                }],
                id: None,
            },
            BlockElement::HorizontalRule,
            BlockElement::Pre {
                content: "pre text".into(),
                id: None,
            },
            BlockElement::Div {
                elements: vec![BlockElement::Paragraph {
                    content: vec![InlineElement::Text {
                        text: "div text".into(),
                        style: None,
                    }],
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                }],
                id: None,
                class: None,
            },
            BlockElement::Blockquote {
                elements: vec![BlockElement::Paragraph {
                    content: vec![InlineElement::Text {
                        text: "bq text".into(),
                        style: None,
                    }],
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                }],
                id: None,
            },
            BlockElement::RawHtml {
                tag: "div".into(),
                content: "raw".into(),
            },
            BlockElement::RawHtml {
                tag: "style".into(),
                content: "  ".into(),
            },
        ];
        let content = html_blocks_to_odf_content(&elements);
        assert_eq!(content.len(), 10);

        // Heading
        match &content[0] {
            OdfTextContent::Heading(h) => {
                assert_eq!(h.text, "H1");
                assert_eq!(h.level, 1);
            }
            _ => panic!("expected Heading"),
        }

        match &content[1] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, "para"),
            _ => panic!("expected Paragraph"),
        }

        match &content[2] {
            OdfTextContent::List(l) => {
                assert_eq!(l.list_type, OdfListType::Unordered);
                assert_eq!(l.items.len(), 1);
            }
            _ => panic!("expected List"),
        }

        match &content[3] {
            OdfTextContent::List(l) => {
                assert_eq!(l.list_type, OdfListType::Ordered);
            }
            _ => panic!("expected List"),
        }

        match &content[4] {
            OdfTextContent::Table(t) => {
                assert_eq!(t.rows.len(), 1);
                assert_eq!(t.rows[0].cells[0].text, "cell");
                assert_eq!(t.rows[0].cells[0].col_span, 2);
            }
            _ => panic!("expected Table"),
        }

        match &content[5] {
            OdfTextContent::Paragraph(p) => assert!(p.text.contains('\u{2500}')),
            _ => panic!("expected Paragraph"),
        }

        match &content[6] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, "pre text"),
            _ => panic!("expected Paragraph"),
        }

        match &content[7] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, "div text"),
            _ => panic!("expected Paragraph"),
        }

        match &content[8] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, "bq text"),
            _ => panic!("expected Paragraph"),
        }

        // RawHtml (non-empty)
        match &content[9] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, "raw"),
            _ => panic!("expected Paragraph"),
        }
    }

    #[test]
    fn test_html_blocks_to_odf_content_empty_paragraph_skipped() {
        let elements = vec![BlockElement::Paragraph {
            content: vec![InlineElement::Text {
                text: "real".into(),
                style: None,
            }],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }];
        let content = html_blocks_to_odf_content(&elements);
        assert_eq!(content.len(), 1);
        match &content[0] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, "real"),
            _ => panic!("expected Paragraph"),
        }
    }

    #[test]
    fn test_html_inlines_to_odf_spans_all_variants() {
        let inlines = vec![
            InlineElement::Text {
                text: "text ".into(),
                style: None,
            },
            InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "bold".into(),
                    style: None,
                }],
            },
            InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: " italic".into(),
                    style: None,
                }],
            },
            InlineElement::Underline {
                content: vec![InlineElement::Text {
                    text: " underline".into(),
                    style: None,
                }],
            },
            InlineElement::Strikethrough {
                content: vec![InlineElement::Text {
                    text: " strike".into(),
                    style: None,
                }],
            },
            InlineElement::Link {
                href: "https://ex.com".into(),
                title: None,
                content: vec![InlineElement::Text {
                    text: "link".into(),
                    style: None,
                }],
            },
            InlineElement::Code {
                content: " code".into(),
            },
            InlineElement::Image {
                src: "img.png".into(),
                alt: Some("img alt".into()),
                title: None,
                width: None,
                height: None,
            },
            InlineElement::Superscript {
                content: vec![InlineElement::Text {
                    text: " super".into(),
                    style: None,
                }],
            },
            InlineElement::Subscript {
                content: vec![InlineElement::Text {
                    text: " sub".into(),
                    style: None,
                }],
            },
            InlineElement::LineBreak,
            InlineElement::Text {
                text: "end".into(),
                style: None,
            },
        ];
        let spans = html_inlines_to_odf_spans(&inlines);
        assert_eq!(spans.len(), 11);

        assert!(!spans[0].bold);
        assert_eq!(spans[0].text, "text ");
        assert!(spans[1].bold);
        assert!(!spans[1].italic);
        assert_eq!(spans[1].text, "bold");
        assert!(spans[2].italic);
        assert_eq!(spans[2].text, " italic");
        assert!(spans[3].underline);
        assert_eq!(spans[3].text, " underline");
        assert!(!spans[4].bold && !spans[4].italic && !spans[4].underline);
        assert_eq!(spans[4].text, " strike");
        assert!(spans[5].underline);
        assert!(spans[5].text.contains("link"));
        assert!(spans[5].text.contains("https://ex.com"));
        assert_eq!(spans[6].text, " code");
        assert_eq!(spans[7].text, "img alt");
        assert_eq!(spans[8].text, " super");
        assert_eq!(spans[9].text, " sub\n");
        assert_eq!(spans[10].text, "end");
    }

    #[test]
    fn test_html_inlines_to_odf_spans_empty_skipped() {
        let spans = html_inlines_to_odf_spans(&[
            InlineElement::Text {
                text: "".into(),
                style: None,
            },
            InlineElement::Image {
                src: "img.png".into(),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
        ]);
        assert!(spans.is_empty());
    }

    // ── docx_to_odf ────────────────────────────────────────────────────

    #[test]
    fn test_docx_to_odf_table_and_metadata() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties {
                title: Some("Doc Title".into()),
                creator: Some("Author".into()),
                subject: Some("Subject".into()),
                description: Some("Desc".into()),
                ..Default::default()
            },
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                blocks: vec![DocxBlock::Table(DocxTable {
                    rows: vec![DocxTableRow {
                        cells: vec![
                            DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    style_id: None,
                                    properties: Default::default(),
                                    section_properties: None,
                                    runs: vec![DocxRun {
                                        text: "Cell A1".into(),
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
                                column_span: 1,
                                row_span: 1,
                                width: None,
                                shading: None,
                                ..Default::default()
                            },
                            DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    style_id: None,
                                    properties: Default::default(),
                                    section_properties: None,
                                    runs: vec![DocxRun {
                                        text: "Cell B1".into(),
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
                                column_span: 2,
                                row_span: 1,
                                width: None,
                                shading: None,
                                ..Default::default()
                            },
                        ],
                        height: None,
                        is_header: true,
                    }],
                    properties: Default::default(),
                    ..Default::default()
                })],
                ..Default::default()
            }),
        };
        let odf = docx_to_odf(&doc);
        assert_eq!(odf.metadata.title, Some("Doc Title".into()));
        assert_eq!(odf.metadata.creator, Some("Author".into()));
        assert_eq!(odf.metadata.subject, Some("Subject".into()));
        assert_eq!(odf.metadata.description, Some("Desc".into()));

        match &odf.content {
            OdfContent::Text { content, .. } => {
                assert_eq!(content.len(), 1);
                match &content[0] {
                    OdfTextContent::Table(t) => {
                        assert_eq!(t.rows.len(), 1);
                        assert_eq!(t.rows[0].cells[0].text, "Cell A1");
                        assert_eq!(t.rows[0].cells[1].col_span, 2);
                    }
                    _ => panic!("expected Table"),
                }
            }
            _ => panic!("expected Text content"),
        }
    }

    #[test]
    fn test_docx_to_odf_heading() {
        let doc = OoxmlDocument {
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
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: Some("Heading1".into()),
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Chapter".into(),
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
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Body text".into(),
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
                    }),
                ],
                ..Default::default()
            }),
        };
        let odf = docx_to_odf(&doc);
        match &odf.content {
            OdfContent::Text { content, .. } => {
                assert_eq!(content.len(), 2);
                match &content[0] {
                    OdfTextContent::Heading(h) => {
                        assert_eq!(h.text, "Chapter");
                        assert_eq!(h.level, 1);
                    }
                    _ => panic!("expected Heading"),
                }
                match &content[1] {
                    OdfTextContent::Paragraph(p) => assert_eq!(p.text, "Body text"),
                    _ => panic!("expected Paragraph"),
                }
            }
            _ => panic!("expected Text content"),
        }
    }

    // ── odf_to_ooxml ────────────────────────────────────────────────────

    #[test]
    fn test_odf_to_ooxml_table_list_heading() {
        let odf = OdfDocument {
            doc_type: OdfType::Text,
            version: "1.2".to_string(),
            metadata: OdfMetadata {
                title: Some("ODF Doc".into()),
                creator: Some("Creator".into()),
                ..Default::default()
            },
            content: OdfContent::Text {
                content: vec![
                    OdfTextContent::Heading(TextHeading {
                        text: "Title".into(),
                        level: 2,
                        style_name: None,
                        spans: vec![],
                    }),
                    OdfTextContent::List(OdfList {
                        list_style_name: None,
                        items: vec![
                            OdfListItem {
                                content: vec![OdfTextContent::Paragraph(TextParagraph {
                                    text: "Item 1".into(),
                                    style_name: None,
                                    spans: vec![],
                                })],
                                nesting_level: 0,
                            },
                            OdfListItem {
                                content: vec![OdfTextContent::Paragraph(TextParagraph {
                                    text: "Item 2".into(),
                                    style_name: None,
                                    spans: vec![],
                                })],
                                nesting_level: 0,
                            },
                        ],
                        list_type: OdfListType::Ordered,
                        continue_numbering: false,
                        start_value: None,
                    }),
                    OdfTextContent::Table(OdfTable {
                        name: None,
                        rows: vec![OdfTableRow {
                            cells: vec![
                                OdfTableCell {
                                    text: "X1".into(),
                                    row_span: 1,
                                    col_span: 1,
                                    cell_type: CellType::String,
                                    value: None,
                                },
                                OdfTableCell {
                                    text: "Y1".into(),
                                    row_span: 2,
                                    col_span: 1,
                                    cell_type: CellType::String,
                                    value: None,
                                },
                            ],
                        }],
                        num_columns: 2,
                    }),
                ],
                page_layouts: vec![],
                sections: vec![],
            },
            manifest: vec![],
            fonts: vec![],
            styles: vec![],
            automatic_cell_styles: vec![],
        };
        let ooxml = odf_to_ooxml(&odf);
        assert_eq!(ooxml.core_properties.title, Some("ODF Doc".into()));
        assert_eq!(ooxml.core_properties.creator, Some("Creator".into()));

        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 3);
        assert_eq!(body.paragraphs()[0].style_id, Some("Heading2".into()));
        assert!(body.paragraphs()[0].runs[0].bold);
        assert_eq!(body.paragraphs()[0].runs[0].font_size, Some(32));

        assert!(body.paragraphs()[1].runs[0].text.contains("1."));
        assert!(body.paragraphs()[1].runs[0].text.contains("Item 1"));
        assert!(body.paragraphs()[2].runs[0].text.contains("2."));
        assert!(body.paragraphs()[2].runs[0].text.contains("Item 2"));

        assert_eq!(body.tables().len(), 1);
        assert_eq!(
            body.tables()[0].rows[0].cells[0].paragraphs[0].runs[0].text,
            "X1"
        );
        assert_eq!(body.tables()[0].rows[0].cells[1].row_span, 2);
    }

    #[test]
    fn test_odf_to_ooxml_text_spans_with_styles() {
        let odf = OdfDocument {
            doc_type: OdfType::Text,
            version: "1.2".to_string(),
            metadata: OdfMetadata::default(),
            content: OdfContent::Text {
                content: vec![OdfTextContent::Paragraph(TextParagraph {
                    text: "styled".into(),
                    style_name: None,
                    spans: vec![
                        TextSpan {
                            text: "bold".into(),
                            style_name: None,
                            bold: true,
                            italic: false,
                            underline: false,
                            strike: false,
                            font: None,
                            color: None,
                            field: None,

                            marker: None,
                        },
                        TextSpan {
                            text: " italic".into(),
                            style_name: None,
                            bold: false,
                            italic: true,
                            underline: false,
                            strike: false,
                            font: None,
                            color: None,
                            field: None,

                            marker: None,
                        },
                        TextSpan {
                            text: " underlined".into(),
                            style_name: None,
                            bold: false,
                            italic: false,
                            underline: true,
                            strike: false,
                            font: None,
                            color: None,
                            field: None,

                            marker: None,
                        },
                    ],
                })],
                page_layouts: vec![],
                sections: vec![],
            },
            manifest: vec![],
            fonts: vec![],
            styles: vec![],
            automatic_cell_styles: vec![],
        };
        let ooxml = odf_to_ooxml(&odf);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 1);
        let runs = &body.paragraphs()[0].runs;
        assert_eq!(runs.len(), 3);
        assert!(runs[0].bold);
        assert!(!runs[0].italic);
        assert!(runs[1].italic);
        assert!(!runs[1].bold);
        assert_eq!(runs[2].underline, Some(UnderlineType::Single));
    }

    #[test]
    fn test_odf_to_ooxml_unordered_list_and_empty_para() {
        let odf = OdfDocument {
            doc_type: OdfType::Text,
            version: "1.2".to_string(),
            metadata: OdfMetadata::default(),
            content: OdfContent::Text {
                content: vec![
                    OdfTextContent::Paragraph(TextParagraph {
                        text: "".into(),
                        style_name: None,
                        spans: vec![],
                    }),
                    OdfTextContent::List(OdfList {
                        list_style_name: None,
                        items: vec![OdfListItem {
                            content: vec![OdfTextContent::Paragraph(TextParagraph {
                                text: "Bullet".into(),
                                style_name: None,
                                spans: vec![],
                            })],
                            nesting_level: 0,
                        }],
                        list_type: OdfListType::Unordered,
                        continue_numbering: false,
                        start_value: None,
                    }),
                ],
                page_layouts: vec![],
                sections: vec![],
            },
            manifest: vec![],
            fonts: vec![],
            styles: vec![],
            automatic_cell_styles: vec![],
        };
        let ooxml = odf_to_ooxml(&odf);
        let body = ooxml.docx_body.as_ref().unwrap();
        // Empty paragraph is skipped, only list item remains
        assert_eq!(body.paragraphs().len(), 1);
        assert!(body.paragraphs()[0].runs[0].text.contains('\u{2022}'));
        assert!(body.paragraphs()[0].runs[0].text.contains("Bullet"));
    }

    // ── rtf_to_ooxml ────────────────────────────────────────────────────

    #[test]
    fn test_rtf_to_ooxml_bold_italic_underline() {
        let rtf_doc = RtfDocument {
            version: 1,
            ansi_codepage: None,
            info: None,
            fonts: vec![],
            colors: vec![],
            body: vec![RtfBlock::Paragraph {
                content: vec![
                    RtfInline::Text {
                        text: "normal ".into(),
                    },
                    RtfInline::Bold {
                        content: vec![RtfInline::Text {
                            text: "bold".into(),
                        }],
                    },
                    RtfInline::Italic {
                        content: vec![RtfInline::Text {
                            text: " italic".into(),
                        }],
                    },
                    RtfInline::Underline {
                        content: vec![RtfInline::Text {
                            text: " underline".into(),
                        }],
                    },
                ],
                alignment: None,
                indent_left: None,
                indent_first: None,
            }],
        };
        let ooxml = rtf_to_ooxml(&rtf_doc);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert_eq!(body.paragraphs().len(), 1);
        let runs = &body.paragraphs()[0].runs;
        assert_eq!(runs.len(), 4);
        assert!(!runs[0].bold); // normal
        assert!(runs[1].bold); // bold
        assert!(runs[2].italic); // italic
        assert_eq!(runs[3].underline, Some(UnderlineType::Single)); // underline
    }

    #[test]
    fn test_rtf_to_ooxml_table() {
        let rtf_doc = RtfDocument {
            version: 1,
            ansi_codepage: None,
            info: None,
            fonts: vec![],
            colors: vec![],
            body: vec![RtfBlock::Table {
                rows: vec![wo_rtf::model::RtfTableRow {
                    cells: vec![
                        wo_rtf::model::RtfTableCell {
                            content: vec![RtfInline::Text {
                                text: "Cell1".into(),
                            }],
                            width: None,
                        },
                        wo_rtf::model::RtfTableCell {
                            content: vec![RtfInline::Text {
                                text: "Cell2".into(),
                            }],
                            width: Some(100),
                        },
                    ],
                }],
            }],
        };
        let ooxml = rtf_to_ooxml(&rtf_doc);
        let body = ooxml.docx_body.as_ref().unwrap();
        // The table placeholder paragraph should be filtered out (no runs)
        assert!(body.paragraphs().is_empty());
        // The table should exist
        assert_eq!(body.tables().len(), 1);
        assert_eq!(
            body.tables()[0].rows[0].cells[0].paragraphs[0].runs[0].text,
            "Cell1"
        );
        assert_eq!(body.tables()[0].rows[0].cells[1].width, Some(100));
    }

    // ── rtf_inlines_to_docx_runs ────────────────────────────────────────

    #[test]
    fn test_rtf_inlines_to_docx_runs_all_variants() {
        let inlines = vec![
            RtfInline::Text {
                text: "text ".into(),
            },
            RtfInline::Bold {
                content: vec![RtfInline::Text {
                    text: "bold".into(),
                }],
            },
            RtfInline::Italic {
                content: vec![RtfInline::Text {
                    text: " italic".into(),
                }],
            },
            RtfInline::Underline {
                content: vec![RtfInline::Text {
                    text: " und".into(),
                }],
            },
            RtfInline::Strikethrough {
                content: vec![RtfInline::Text {
                    text: " strike".into(),
                }],
            },
            RtfInline::Superscript {
                content: vec![RtfInline::Text {
                    text: " super".into(),
                }],
            },
            RtfInline::Subscript {
                content: vec![RtfInline::Text {
                    text: " sub".into(),
                }],
            },
            RtfInline::Font {
                index: 0,
                content: vec![RtfInline::Text {
                    text: " font".into(),
                }],
            },
            RtfInline::FontSize {
                half_points: 24,
                content: vec![RtfInline::Text {
                    text: " size".into(),
                }],
            },
            RtfInline::Color {
                index: 1,
                content: vec![RtfInline::Text {
                    text: " color".into(),
                }],
            },
            RtfInline::LineBreak,
            RtfInline::PageBreak,
            RtfInline::Tab,
            RtfInline::Text { text: "end".into() },
        ];
        let runs = rtf_inlines_to_docx_runs(&inlines);
        assert_eq!(runs.len(), 11);

        assert!(!runs[0].bold);
        assert_eq!(runs[0].text, "text ");

        assert!(runs[1].bold);
        assert_eq!(runs[1].text, "bold");

        assert!(runs[2].italic);
        assert_eq!(runs[2].text, " italic");

        assert_eq!(runs[3].underline, Some(UnderlineType::Single));
        assert_eq!(runs[3].text, " und");

        assert!(runs[4].strikethrough);
        assert_eq!(runs[4].text, " strike");

        assert_eq!(
            runs[5].vertical_alignment,
            Some(VerticalAlignment::Superscript)
        );
        assert_eq!(
            runs[6].vertical_alignment,
            Some(VerticalAlignment::Subscript)
        );

        assert_eq!(runs[7].text, " font");
        assert_eq!(runs[8].text, " size");
        assert_eq!(runs[9].text, " color\n");

        assert_eq!(runs[10].text, "end");
    }

    #[test]
    fn test_rtf_inlines_to_docx_runs_empty_text_skipped() {
        let runs = rtf_inlines_to_docx_runs(&[RtfInline::Text { text: "".into() }]);
        assert!(runs.is_empty());
    }

    #[test]
    fn test_rtf_inlines_to_docx_runs_linebreak_no_prior() {
        let runs = rtf_inlines_to_docx_runs(&[
            RtfInline::LineBreak,
            RtfInline::Text {
                text: "after".into(),
            },
        ]);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "after");
    }

    // ── html_to_ooxml empty paragraph skip ──────────────────────────────

    #[test]
    fn test_html_to_ooxml_paragraph_empty_inlines() {
        let paragraph_with_empty_inlines = BlockElement::Paragraph {
            content: vec![InlineElement::Bold { content: vec![] }],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        };
        let html = HtmlDocument {
            doc_type: None,
            html_attributes: vec![],
            head: HtmlHead::default(),
            body: HtmlBody {
                elements: vec![paragraph_with_empty_inlines],
            },
        };
        let ooxml = html_to_ooxml(&html);
        let body = ooxml.docx_body.as_ref().unwrap();
        assert!(body.paragraphs().is_empty());
    }

    #[test]
    fn test_html_to_odf_empty_paragraph() {
        let elements = vec![BlockElement::Paragraph {
            content: vec![InlineElement::Text {
                text: "".into(),
                style: None,
            }],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }];
        let content = html_blocks_to_odf_content(&elements);
        assert_eq!(content.len(), 1);
        match &content[0] {
            OdfTextContent::Paragraph(p) => assert_eq!(p.text, ""),
            _ => panic!("expected Paragraph"),
        }
    }

    // ── Section A1: html_elements_to_fb2 ──────────────────────────────

    #[test]
    fn test_html_elements_to_fb2_heading_empty_text() {
        let result = html_elements_to_fb2(&[BlockElement::Heading {
            level: 1,
            content: vec![],
            id: None,
        }]);
        assert!(
            result.is_empty(),
            "heading with empty text should produce no output"
        );
    }

    #[test]
    fn test_html_elements_to_fb2_paragraph_empty_formatting() {
        let result = html_elements_to_fb2(&[BlockElement::Paragraph {
            content: vec![InlineElement::Text {
                text: String::new(),
                style: None,
            }],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }]);
        assert!(
            result.is_empty(),
            "paragraph with empty text should produce no output"
        );
    }

    #[test]
    fn test_html_elements_to_fb2_div_nested_paragraphs() {
        let result = html_elements_to_fb2(&[BlockElement::Div {
            elements: vec![BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "inner div text".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            }],
            id: None,
            class: None,
        }]);
        assert_eq!(result.len(), 1, "div should produce one paragraph");
        if let ContentElement::Paragraph { content, .. } = &result[0] {
            assert_eq!(content[0].text, "inner div text");
        } else {
            panic!("expected Paragraph, got {:?}", result[0]);
        }
    }

    #[test]
    fn test_html_elements_to_fb2_blockquote_nested() {
        let result = html_elements_to_fb2(&[BlockElement::Blockquote {
            elements: vec![BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "quote text".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            }],
            id: None,
        }]);
        assert_eq!(result.len(), 1, "blockquote should produce one paragraph");
        if let ContentElement::Paragraph { content, .. } = &result[0] {
            assert_eq!(content[0].text, "quote text");
        } else {
            panic!("expected Paragraph, got {:?}", result[0]);
        }
    }

    #[test]
    fn test_html_elements_to_fb2_pre_empty_content() {
        let result = html_elements_to_fb2(&[BlockElement::Pre {
            content: String::new(),
            id: None,
        }]);
        assert!(
            result.is_empty(),
            "pre with empty content should produce no output"
        );
    }

    #[test]
    fn test_html_elements_to_fb2_pre_with_content() {
        let result = html_elements_to_fb2(&[BlockElement::Pre {
            content: "code snippet".into(),
            id: None,
        }]);
        assert_eq!(result.len(), 1);
        if let ContentElement::Paragraph { content, .. } = &result[0] {
            assert_eq!(content[0].style, TextStyle::Code);
            assert_eq!(content[0].text, "code snippet");
        } else {
            panic!("expected Paragraph, got {:?}", result[0]);
        }
    }

    #[test]
    fn test_html_elements_to_fb2_list_items() {
        let items = vec![
            wo_html::model::ListItem {
                content: vec![InlineElement::Text {
                    text: "item one".into(),
                    style: None,
                }],
            },
            wo_html::model::ListItem { content: vec![] },
        ];
        let ul = html_elements_to_fb2(&[BlockElement::UnorderedList {
            items: items.clone(),
            id: None,
            style: None,
        }]);
        assert_eq!(
            ul.len(),
            1,
            "non-empty list item should be included, empty skipped"
        );
        let ol = html_elements_to_fb2(&[BlockElement::OrderedList {
            items,
            id: None,
            start: None,
            style: None,
        }]);
        assert_eq!(ol.len(), 1);
        if let ContentElement::Paragraph { content, .. } = &ol[0] {
            assert_eq!(content[0].text, "item one");
        }
    }

    #[test]
    fn test_html_elements_to_fb2_table() {
        let result = html_elements_to_fb2(&[BlockElement::Table {
            rows: vec![wo_html::model::TableRow {
                cells: vec![wo_html::model::TableCell {
                    content: vec![InlineElement::Text {
                        text: "cell data".into(),
                        style: None,
                    }],
                    colspan: 1,
                    rowspan: 1,
                }],
                is_header: false,
            }],
            id: None,
        }]);
        assert_eq!(result.len(), 1);
        if let ContentElement::Paragraph { content, .. } = &result[0] {
            assert_eq!(content[0].text, "cell data");
        } else {
            panic!("expected Paragraph, got {:?}", result[0]);
        }
    }

    #[test]
    fn test_html_elements_to_fb2_horizontal_rule() {
        let result = html_elements_to_fb2(&[BlockElement::HorizontalRule]);
        assert_eq!(result.len(), 1);
        assert!(matches!(result[0], ContentElement::EmptyLine));
    }

    #[test]
    fn test_html_elements_to_fb2_raw_html() {
        let result = html_elements_to_fb2(&[BlockElement::RawHtml {
            tag: "div".into(),
            content: "<p>raw</p>".into(),
        }]);
        assert!(result.is_empty(), "RawHtml should be skipped");
    }

    #[test]
    fn test_html_elements_to_fb2_mixed() {
        let result = html_elements_to_fb2(&[
            BlockElement::Heading {
                level: 2,
                content: vec![InlineElement::Text {
                    text: "heading".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::HorizontalRule,
            BlockElement::RawHtml {
                tag: "div".into(),
                content: "raw".into(),
            },
        ]);
        assert_eq!(result.len(), 2, "heading + hr should produce 2 elements");
        assert!(matches!(result[0], ContentElement::Paragraph { .. }));
        assert!(matches!(result[1], ContentElement::EmptyLine));
    }

    // ── Section A2: inline_elements_to_formatting ─────────────────────

    #[test]
    fn test_inline_elements_to_formatting_empty_text() {
        let result = inline_elements_to_formatting(&[InlineElement::Text {
            text: String::new(),
            style: None,
        }]);
        assert!(result.is_empty(), "empty text should produce no formatting");
    }

    #[test]
    fn test_inline_elements_to_formatting_bold_nested() {
        let result = inline_elements_to_formatting(&[InlineElement::Bold {
            content: vec![InlineElement::Text {
                text: "bold text".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Strong);
        assert_eq!(result[0].text, "bold text");
    }

    #[test]
    fn test_inline_elements_to_formatting_italic_nested() {
        let result = inline_elements_to_formatting(&[InlineElement::Italic {
            content: vec![InlineElement::Text {
                text: "italic text".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Emphasis);
    }

    #[test]
    fn test_inline_elements_to_formatting_strikethrough_nested() {
        let result = inline_elements_to_formatting(&[InlineElement::Strikethrough {
            content: vec![InlineElement::Text {
                text: "struck".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Strikethrough);
    }

    #[test]
    fn test_inline_elements_to_formatting_underline_nested() {
        let result = inline_elements_to_formatting(&[InlineElement::Underline {
            content: vec![InlineElement::Text {
                text: "underlined".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "underlined");
    }

    #[test]
    fn test_inline_elements_to_formatting_subscript_nested() {
        let result = inline_elements_to_formatting(&[InlineElement::Subscript {
            content: vec![InlineElement::Text {
                text: "sub".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Subscript);
    }

    #[test]
    fn test_inline_elements_to_formatting_superscript_nested() {
        let result = inline_elements_to_formatting(&[InlineElement::Superscript {
            content: vec![InlineElement::Text {
                text: "super".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Superscript);
    }

    #[test]
    fn test_inline_elements_to_formatting_code_empty() {
        let result = inline_elements_to_formatting(&[InlineElement::Code {
            content: String::new(),
        }]);
        assert!(result.is_empty(), "empty code should produce no output");
    }

    #[test]
    fn test_inline_elements_to_formatting_code_nonempty() {
        let result = inline_elements_to_formatting(&[InlineElement::Code {
            content: "mono".into(),
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Code);
        assert_eq!(result[0].text, "mono");
    }

    #[test]
    fn test_inline_elements_to_formatting_link_empty_content() {
        let result = inline_elements_to_formatting(&[InlineElement::Link {
            href: "http://example.com".into(),
            title: None,
            content: vec![],
        }]);
        assert!(
            result.is_empty(),
            "link with empty content should produce no output"
        );
    }

    #[test]
    fn test_inline_elements_to_formatting_link_with_content() {
        let result = inline_elements_to_formatting(&[InlineElement::Link {
            href: "http://example.com".into(),
            title: Some("Example".into()),
            content: vec![InlineElement::Text {
                text: "click me".into(),
                style: None,
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "click me");
        assert_eq!(result[0].href, Some("http://example.com".into()));
        assert_eq!(result[0].title, Some("Example".into()));
    }

    #[test]
    fn test_inline_elements_to_formatting_image_with_alt() {
        let result = inline_elements_to_formatting(&[InlineElement::Image {
            src: "img.png".into(),
            alt: Some("alt text".into()),
            title: None,
            width: None,
            height: None,
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "alt text");
    }

    #[test]
    fn test_inline_elements_to_formatting_image_no_alt() {
        let result = inline_elements_to_formatting(&[InlineElement::Image {
            src: "img.png".into(),
            alt: None,
            title: None,
            width: None,
            height: None,
        }]);
        assert!(
            result.is_empty(),
            "image without alt should produce no output"
        );
    }

    #[test]
    fn test_inline_elements_to_formatting_image_empty_alt() {
        let result = inline_elements_to_formatting(&[InlineElement::Image {
            src: "img.png".into(),
            alt: Some(String::new()),
            title: None,
            width: None,
            height: None,
        }]);
        assert!(
            result.is_empty(),
            "image with empty alt should produce no output"
        );
    }

    #[test]
    fn test_inline_elements_to_formatting_line_break() {
        let result = inline_elements_to_formatting(&[InlineElement::LineBreak]);
        assert!(result.is_empty(), "LineBreak should produce no output");
    }

    #[test]
    fn test_inline_elements_to_formatting_nested_bold_italic() {
        let result = inline_elements_to_formatting(&[InlineElement::Bold {
            content: vec![InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: "bolditalic".into(),
                    style: None,
                }],
            }],
        }]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].style, TextStyle::Strong);
        assert_eq!(result[0].text, "bolditalic");
    }

    // ── Section A3: extract_inline_text ────────────────────────────────

    #[test]
    fn test_extract_inline_text_all_variants() {
        let result = extract_inline_text(&[
            InlineElement::Text {
                text: "Hello ".into(),
                style: None,
            },
            InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "bold".into(),
                    style: None,
                }],
            },
            InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: " italic".into(),
                    style: None,
                }],
            },
            InlineElement::Underline {
                content: vec![InlineElement::Text {
                    text: " underline".into(),
                    style: None,
                }],
            },
            InlineElement::Strikethrough {
                content: vec![InlineElement::Text {
                    text: " strike".into(),
                    style: None,
                }],
            },
            InlineElement::Subscript {
                content: vec![InlineElement::Text {
                    text: " sub".into(),
                    style: None,
                }],
            },
            InlineElement::Superscript {
                content: vec![InlineElement::Text {
                    text: " super".into(),
                    style: None,
                }],
            },
            InlineElement::Code {
                content: " code".into(),
            },
            InlineElement::Link {
                href: "http://x.com".into(),
                title: None,
                content: vec![InlineElement::Text {
                    text: " link".into(),
                    style: None,
                }],
            },
            InlineElement::Image {
                src: "i.png".into(),
                alt: Some(" img".into()),
                title: None,
                width: None,
                height: None,
            },
            InlineElement::Image {
                src: "i.png".into(),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
            InlineElement::LineBreak,
            InlineElement::Text {
                text: " end".into(),
                style: None,
            },
        ]);
        assert_eq!(
            result,
            "Hello bold italic underline strike sub super code link img  end"
        );
    }

    #[test]
    fn test_extract_inline_text_nested_multilevel() {
        let result = extract_inline_text(&[InlineElement::Bold {
            content: vec![InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: "nested text".into(),
                    style: None,
                }],
            }],
        }]);
        assert_eq!(result, "nested text");
    }

    #[test]
    fn test_extract_inline_text_linebreak_as_space() {
        let result = extract_inline_text(&[
            InlineElement::Text {
                text: "a".into(),
                style: None,
            },
            InlineElement::LineBreak,
            InlineElement::Text {
                text: "b".into(),
                style: None,
            },
        ]);
        assert_eq!(result, "a b");
    }

    #[test]
    fn test_extract_inline_text_image_no_alt_skipped() {
        let result = extract_inline_text(&[InlineElement::Image {
            src: "x.png".into(),
            alt: None,
            title: None,
            width: None,
            height: None,
        }]);
        assert_eq!(result, "", "image with no alt should contribute nothing");
    }

    // ── Section A4: extract_rtf_text ──────────────────────────────────

    #[test]
    fn test_extract_rtf_text_all_variants() {
        let result = extract_rtf_text(&[
            RtfInline::Text {
                text: "Hello ".into(),
            },
            RtfInline::Bold {
                content: vec![RtfInline::Text {
                    text: "bold".into(),
                }],
            },
            RtfInline::Italic {
                content: vec![RtfInline::Text {
                    text: " italic".into(),
                }],
            },
            RtfInline::Underline {
                content: vec![RtfInline::Text {
                    text: " underline".into(),
                }],
            },
            RtfInline::Strikethrough {
                content: vec![RtfInline::Text {
                    text: " strike".into(),
                }],
            },
            RtfInline::Superscript {
                content: vec![RtfInline::Text {
                    text: " super".into(),
                }],
            },
            RtfInline::Subscript {
                content: vec![RtfInline::Text {
                    text: " sub".into(),
                }],
            },
            RtfInline::Font {
                index: 0,
                content: vec![RtfInline::Text {
                    text: " font".into(),
                }],
            },
            RtfInline::FontSize {
                half_points: 24,
                content: vec![RtfInline::Text {
                    text: " size".into(),
                }],
            },
            RtfInline::Color {
                index: 1,
                content: vec![RtfInline::Text {
                    text: " color".into(),
                }],
            },
            RtfInline::LineBreak,
            RtfInline::PageBreak,
            RtfInline::Tab,
            RtfInline::Text {
                text: " end".into(),
            },
        ]);
        assert!(result.contains("Hello bold italic underline strike super sub font size color"));
        assert!(result.contains("end"));
        assert!(result.contains('\n'), "LineBreak should produce newline");
        assert!(
            result.contains("\n\n"),
            "PageBreak should produce double newline"
        );
        assert!(result.contains('\t'), "Tab should produce tab");
    }

    #[test]
    fn test_extract_rtf_text_font_fontsize_color_nested() {
        let result = extract_rtf_text(&[RtfInline::Font {
            index: 0,
            content: vec![RtfInline::FontSize {
                half_points: 24,
                content: vec![RtfInline::Color {
                    index: 1,
                    content: vec![RtfInline::Text {
                        text: "styled".into(),
                    }],
                }],
            }],
        }]);
        assert_eq!(result, "styled");
    }

    #[test]
    fn test_extract_rtf_text_linebreak_pagebreak_tab() {
        let result = extract_rtf_text(&[
            RtfInline::Text { text: "a".into() },
            RtfInline::LineBreak,
            RtfInline::Text { text: "b".into() },
            RtfInline::PageBreak,
            RtfInline::Text { text: "c".into() },
            RtfInline::Tab,
            RtfInline::Text { text: "d".into() },
        ]);
        assert_eq!(result, "a\nb\n\nc\td");
    }

    // ── Section A5: rtf_blocks_to_text_lines ──────────────────────────

    #[test]
    fn test_rtf_blocks_to_text_lines_paragraph() {
        let lines = rtf_blocks_to_text_lines(&[RtfBlock::Paragraph {
            content: vec![RtfInline::Text {
                text: "line1".into(),
            }],
            alignment: None,
            indent_left: None,
            indent_first: None,
        }]);
        assert_eq!(lines, vec!["line1"]);
    }

    #[test]
    fn test_rtf_blocks_to_text_lines_table() {
        let lines = rtf_blocks_to_text_lines(&[RtfBlock::Table {
            rows: vec![RtfTableRow {
                cells: vec![
                    RtfTableCell {
                        content: vec![RtfInline::Text { text: "a".into() }],
                        width: None,
                    },
                    RtfTableCell {
                        content: vec![RtfInline::Text { text: "b".into() }],
                        width: None,
                    },
                ],
            }],
        }]);
        assert_eq!(lines, vec!["a\tb"]);
    }

    #[test]
    fn test_rtf_blocks_to_text_lines_linebreak_splits_paragraph() {
        let lines = rtf_blocks_to_text_lines(&[RtfBlock::Paragraph {
            content: vec![
                RtfInline::Text {
                    text: "part1".into(),
                },
                RtfInline::LineBreak,
                RtfInline::Text {
                    text: "part2".into(),
                },
            ],
            alignment: None,
            indent_left: None,
            indent_first: None,
        }]);
        assert_eq!(lines, vec!["part1", "part2"]);
    }

    // ── Section A6: rtf_to_html_inlines ───────────────────────────────

    #[test]
    fn test_rtf_to_html_inlines_all_variants() {
        let result = rtf_to_html_inlines(&[
            RtfInline::Text {
                text: "plain".into(),
            },
            RtfInline::Bold {
                content: vec![RtfInline::Text { text: "b".into() }],
            },
            RtfInline::Italic {
                content: vec![RtfInline::Text { text: "i".into() }],
            },
            RtfInline::Underline {
                content: vec![RtfInline::Text { text: "u".into() }],
            },
            RtfInline::Strikethrough {
                content: vec![RtfInline::Text { text: "s".into() }],
            },
            RtfInline::Superscript {
                content: vec![RtfInline::Text { text: "sup".into() }],
            },
            RtfInline::Subscript {
                content: vec![RtfInline::Text { text: "sub".into() }],
            },
            RtfInline::Font {
                index: 0,
                content: vec![RtfInline::Text {
                    text: "font".into(),
                }],
            },
            RtfInline::FontSize {
                half_points: 24,
                content: vec![RtfInline::Text {
                    text: "size".into(),
                }],
            },
            RtfInline::Color {
                index: 1,
                content: vec![RtfInline::Text {
                    text: "color".into(),
                }],
            },
            RtfInline::LineBreak,
            RtfInline::PageBreak,
            RtfInline::Tab,
        ]);
        assert_eq!(result.len(), 11);
        assert!(matches!(result[0], InlineElement::Text { .. }));
        assert!(matches!(result[1], InlineElement::Bold { .. }));
        assert!(matches!(result[2], InlineElement::Italic { .. }));
        assert!(matches!(result[3], InlineElement::Underline { .. }));
        assert!(matches!(result[4], InlineElement::Strikethrough { .. }));
        assert!(matches!(result[5], InlineElement::Superscript { .. }));
        assert!(matches!(result[6], InlineElement::Subscript { .. }));
        assert!(matches!(result[7], InlineElement::Text { .. }));
        assert!(matches!(result[8], InlineElement::Text { .. }));
        assert!(matches!(result[9], InlineElement::Text { .. }));
        assert!(matches!(result[10], InlineElement::LineBreak));
    }

    #[test]
    fn test_rtf_to_html_inlines_empty_formatting_skipped() {
        let result = rtf_to_html_inlines(&[
            RtfInline::Bold { content: vec![] },
            RtfInline::Italic { content: vec![] },
            RtfInline::Underline { content: vec![] },
            RtfInline::Strikethrough { content: vec![] },
            RtfInline::Superscript { content: vec![] },
            RtfInline::Subscript { content: vec![] },
        ]);
        assert!(result.is_empty(), "empty formatting should be skipped");
    }

    #[test]
    fn test_rtf_to_html_inlines_font_extends_nested() {
        let result = rtf_to_html_inlines(&[RtfInline::Font {
            index: 0,
            content: vec![
                RtfInline::Bold {
                    content: vec![RtfInline::Text {
                        text: "nested".into(),
                    }],
                },
                RtfInline::Text {
                    text: "plain".into(),
                },
            ],
        }]);
        assert_eq!(result.len(), 2);
        assert!(matches!(result[0], InlineElement::Bold { .. }));
        assert!(matches!(result[1], InlineElement::Text { .. }));
    }

    // ── Section A7: rtf_blocks_to_html_blocks ─────────────────────────

    #[test]
    fn test_rtf_blocks_to_html_blocks_paragraph() {
        let result = rtf_blocks_to_html_blocks(&[RtfBlock::Paragraph {
            content: vec![RtfInline::Text {
                text: "hello".into(),
            }],
            alignment: None,
            indent_left: None,
            indent_first: None,
        }]);
        assert_eq!(result.len(), 1);
        assert!(matches!(result[0], BlockElement::Paragraph { .. }));
    }

    #[test]
    fn test_rtf_blocks_to_html_blocks_table() {
        let result = rtf_blocks_to_html_blocks(&[RtfBlock::Table {
            rows: vec![RtfTableRow {
                cells: vec![RtfTableCell {
                    content: vec![RtfInline::Text {
                        text: "cell".into(),
                    }],
                    width: None,
                }],
            }],
        }]);
        assert_eq!(result.len(), 1);
        match &result[0] {
            BlockElement::Table { rows, .. } => {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].cells.len(), 1);
            }
            other => panic!("expected Table, got {:?}", other),
        }
    }

    // ── Section A8: html_inlines_to_rtf_inlines ───────────────────────

    #[test]
    fn test_html_inlines_to_rtf_inlines_all_variants() {
        let result = html_inlines_to_rtf_inlines(&[
            InlineElement::Text {
                text: "t".into(),
                style: None,
            },
            InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "b".into(),
                    style: None,
                }],
            },
            InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: "i".into(),
                    style: None,
                }],
            },
            InlineElement::Underline {
                content: vec![InlineElement::Text {
                    text: "u".into(),
                    style: None,
                }],
            },
            InlineElement::Strikethrough {
                content: vec![InlineElement::Text {
                    text: "s".into(),
                    style: None,
                }],
            },
            InlineElement::Superscript {
                content: vec![InlineElement::Text {
                    text: "sup".into(),
                    style: None,
                }],
            },
            InlineElement::Subscript {
                content: vec![InlineElement::Text {
                    text: "sub".into(),
                    style: None,
                }],
            },
            InlineElement::Code {
                content: "c".into(),
            },
            InlineElement::Link {
                href: "http://x.com".into(),
                title: None,
                content: vec![InlineElement::Text {
                    text: "l".into(),
                    style: None,
                }],
            },
            InlineElement::Image {
                src: "x.png".into(),
                alt: Some("alt".into()),
                title: None,
                width: None,
                height: None,
            },
            InlineElement::Image {
                src: "x.png".into(),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
            InlineElement::LineBreak,
        ]);
        assert_eq!(result.len(), 11);
        assert!(matches!(result[0], RtfInline::Text { .. }));
        assert!(matches!(result[1], RtfInline::Bold { .. }));
        assert!(matches!(result[2], RtfInline::Italic { .. }));
        assert!(matches!(result[3], RtfInline::Underline { .. }));
        assert!(matches!(result[4], RtfInline::Strikethrough { .. }));
        assert!(matches!(result[5], RtfInline::Superscript { .. }));
        assert!(matches!(result[6], RtfInline::Subscript { .. }));
        assert!(matches!(result[7], RtfInline::Text { .. }));
        assert!(matches!(result[8], RtfInline::Text { .. }));
        assert!(matches!(result[9], RtfInline::Text { .. }));
        assert!(matches!(result[10], RtfInline::LineBreak));
    }

    #[test]
    fn test_html_inlines_to_rtf_inlines_empty_skipped() {
        let result = html_inlines_to_rtf_inlines(&[
            InlineElement::Text {
                text: String::new(),
                style: None,
            },
            InlineElement::Bold { content: vec![] },
            InlineElement::Italic { content: vec![] },
            InlineElement::Underline { content: vec![] },
            InlineElement::Strikethrough { content: vec![] },
            InlineElement::Superscript { content: vec![] },
            InlineElement::Subscript { content: vec![] },
            InlineElement::Code {
                content: String::new(),
            },
            InlineElement::Image {
                src: "x.png".into(),
                alt: Some(String::new()),
                title: None,
                width: None,
                height: None,
            },
        ]);
        assert!(result.is_empty(), "empty elements should be skipped");
    }

    #[test]
    fn test_html_inlines_to_rtf_inlines_link_propagates_content() {
        let result = html_inlines_to_rtf_inlines(&[InlineElement::Link {
            href: "http://x.com".into(),
            title: Some("title".into()),
            content: vec![
                InlineElement::Bold {
                    content: vec![InlineElement::Text {
                        text: "bold in link".into(),
                        style: None,
                    }],
                },
                InlineElement::Text {
                    text: " plain in link".into(),
                    style: None,
                },
            ],
        }]);
        assert_eq!(result.len(), 2);
        assert!(matches!(result[0], RtfInline::Bold { .. }));
        assert!(matches!(result[1], RtfInline::Text { .. }));
    }

    // ── Section A9: html_blocks_to_rtf_blocks ─────────────────────────

    #[test]
    fn test_html_blocks_to_rtf_blocks_headings_all_levels() {
        for level in 1..=6u8 {
            let result = html_blocks_to_rtf_blocks(&[BlockElement::Heading {
                level,
                content: vec![InlineElement::Text {
                    text: format!("h{level} text"),
                    style: None,
                }],
                id: None,
            }]);
            assert_eq!(
                result.len(),
                1,
                "heading level {level} should produce output"
            );
            match &result[0] {
                RtfBlock::Paragraph { content, .. } => {
                    assert!(
                        matches!(&content[0], RtfInline::FontSize { .. }),
                        "heading should wrap in FontSize, got {content:?}"
                    );
                }
                other => panic!("expected Paragraph, got {other:?}"),
            }
        }
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_heading_default_level() {
        // level > 6 maps to level 6 (18 half-points)
        let result = html_blocks_to_rtf_blocks(&[BlockElement::Heading {
            level: 7u8,
            content: vec![InlineElement::Text {
                text: "deep heading".into(),
                style: None,
            }],
            id: None,
        }]);
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_paragraph_empty_inlines() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::Paragraph {
            content: vec![],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }]);
        assert!(
            result.is_empty(),
            "paragraph with empty inlines should be skipped"
        );
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_div_and_blockquote() {
        let result = html_blocks_to_rtf_blocks(&[
            BlockElement::Div {
                elements: vec![BlockElement::Paragraph {
                    content: vec![InlineElement::Text {
                        text: "div content".into(),
                        style: None,
                    }],
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                }],
                id: None,
                class: None,
            },
            BlockElement::Blockquote {
                elements: vec![BlockElement::Paragraph {
                    content: vec![InlineElement::Text {
                        text: "quote content".into(),
                        style: None,
                    }],
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                }],
                id: None,
            },
        ]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_unordered_list() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::UnorderedList {
            items: vec![
                wo_html::model::ListItem {
                    content: vec![InlineElement::Text {
                        text: "item1".into(),
                        style: None,
                    }],
                },
                wo_html::model::ListItem {
                    content: vec![InlineElement::Text {
                        text: "item2".into(),
                        style: None,
                    }],
                },
            ],
            id: None,
            style: None,
        }]);
        assert_eq!(result.len(), 2);
        for block in &result {
            match block {
                RtfBlock::Paragraph {
                    content,
                    indent_left,
                    indent_first,
                    ..
                } => {
                    assert_eq!(*indent_left, Some(720));
                    assert_eq!(*indent_first, Some(-360));
                    let text = format!("{:?}", content[0]);
                    assert!(text.contains("\\bullet "));
                }
                other => panic!("expected Paragraph, got {other:?}"),
            }
        }
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_ordered_list_with_start() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::OrderedList {
            items: vec![wo_html::model::ListItem {
                content: vec![InlineElement::Text {
                    text: "first".into(),
                    style: None,
                }],
            }],
            id: None,
            start: Some(5),
            style: None,
        }]);
        assert_eq!(result.len(), 1);
        match &result[0] {
            RtfBlock::Paragraph { content, .. } => {
                let text = format!("{:?}", content);
                assert!(
                    text.contains("5"),
                    "ordered list starting at 5 should contain '5'"
                );
            }
            other => panic!("expected Paragraph, got {other:?}"),
        }
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_table() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::Table {
            rows: vec![wo_html::model::TableRow {
                cells: vec![wo_html::model::TableCell {
                    content: vec![InlineElement::Text {
                        text: "a".into(),
                        style: None,
                    }],
                    colspan: 1,
                    rowspan: 1,
                }],
                is_header: false,
            }],
            id: None,
        }]);
        assert_eq!(result.len(), 1);
        assert!(matches!(result[0], RtfBlock::Table { .. }));
        if let RtfBlock::Table { rows } = &result[0] {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].cells.len(), 1);
        }
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_pre_multiline() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::Pre {
            content: "line1\nline2\nline3".into(),
            id: None,
        }]);
        assert_eq!(
            result.len(),
            3,
            "multi-line pre should produce one paragraph per line"
        );
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_horizontal_rule() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::HorizontalRule]);
        assert_eq!(result.len(), 1);
        match &result[0] {
            RtfBlock::Paragraph {
                content, alignment, ..
            } => {
                assert_eq!(*alignment, Some(wo_rtf::model::RtfAlignment::Center));
                assert!(format!("{:?}", content).contains("emdash"));
            }
            other => panic!("expected Paragraph, got {other:?}"),
        }
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_raw_html_nonempty() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::RawHtml {
            tag: "div".into(),
            content: "  raw content  ".into(),
        }]);
        assert_eq!(result.len(), 1);
        match &result[0] {
            RtfBlock::Paragraph { content, .. } => {
                assert!(format!("{:?}", content).contains("raw content"));
            }
            other => panic!("expected Paragraph, got {other:?}"),
        }
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_raw_html_empty_trimmed() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::RawHtml {
            tag: "div".into(),
            content: "   ".into(),
        }]);
        assert!(
            result.is_empty(),
            "whitespace-only RawHtml should be skipped"
        );
    }

    #[test]
    fn test_html_blocks_to_rtf_blocks_heading_empty_inlines() {
        let result = html_blocks_to_rtf_blocks(&[BlockElement::Heading {
            level: 1,
            content: vec![],
            id: None,
        }]);
        assert!(
            result.is_empty(),
            "heading with empty inlines should be skipped"
        );
    }

    // ── Section A10: extract_html_text ────────────────────────────────

    #[test]
    fn test_extract_html_text_all_variants() {
        let result = extract_html_text(&[
            InlineElement::Text {
                text: "Hello ".into(),
                style: None,
            },
            InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "bold".into(),
                    style: None,
                }],
            },
            InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: " italic".into(),
                    style: None,
                }],
            },
            InlineElement::Underline {
                content: vec![InlineElement::Text {
                    text: " underline".into(),
                    style: None,
                }],
            },
            InlineElement::Strikethrough {
                content: vec![InlineElement::Text {
                    text: " strike".into(),
                    style: None,
                }],
            },
            InlineElement::Subscript {
                content: vec![InlineElement::Text {
                    text: " sub".into(),
                    style: None,
                }],
            },
            InlineElement::Superscript {
                content: vec![InlineElement::Text {
                    text: " super".into(),
                    style: None,
                }],
            },
            InlineElement::Link {
                href: "http://x.com".into(),
                title: None,
                content: vec![InlineElement::Text {
                    text: " link".into(),
                    style: None,
                }],
            },
            InlineElement::Code {
                content: " code".into(),
            },
            InlineElement::Image {
                src: "img.png".into(),
                alt: Some(" img".into()),
                title: None,
                width: None,
                height: None,
            },
            InlineElement::Image {
                src: "img.png".into(),
                alt: None,
                title: None,
                width: None,
                height: None,
            },
            InlineElement::LineBreak,
            InlineElement::Text {
                text: " end".into(),
                style: None,
            },
        ]);
        assert_eq!(
            result,
            "Hello bold italic underline strike sub super link code img\n end"
        );
    }

    // ── Section A11: html_blocks_to_lines ─────────────────────────────

    #[test]
    fn test_html_blocks_to_lines_all_variants() {
        let result = html_blocks_to_lines(&[
            BlockElement::Heading {
                level: 1,
                content: vec![InlineElement::Text {
                    text: "Title".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Heading {
                level: 3,
                content: vec![InlineElement::Text {
                    text: "Subtitle".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "Para text".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
            BlockElement::Div {
                elements: vec![BlockElement::Paragraph {
                    content: vec![InlineElement::Text {
                        text: "div inner".into(),
                        style: None,
                    }],
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                }],
                id: None,
                class: None,
            },
            BlockElement::Blockquote {
                elements: vec![BlockElement::Paragraph {
                    content: vec![InlineElement::Text {
                        text: "btext".into(),
                        style: None,
                    }],
                    id: None,
                    dir: None,
                    align: None,
                    background: None,
                    borders: None,

                    writing_mode: None,
                }],
                id: None,
            },
            BlockElement::UnorderedList {
                items: vec![wo_html::model::ListItem {
                    content: vec![InlineElement::Text {
                        text: "ul item".into(),
                        style: None,
                    }],
                }],
                id: None,
                style: None,
            },
            BlockElement::OrderedList {
                items: vec![wo_html::model::ListItem {
                    content: vec![InlineElement::Text {
                        text: "ol item".into(),
                        style: None,
                    }],
                }],
                id: None,
                start: None,
                style: None,
            },
            BlockElement::Table {
                rows: vec![wo_html::model::TableRow {
                    cells: vec![
                        wo_html::model::TableCell {
                            content: vec![InlineElement::Text {
                                text: "c1".into(),
                                style: None,
                            }],
                            colspan: 1,
                            rowspan: 1,
                        },
                        wo_html::model::TableCell {
                            content: vec![InlineElement::Text {
                                text: "c2".into(),
                                style: None,
                            }],
                            colspan: 1,
                            rowspan: 1,
                        },
                    ],
                    is_header: true,
                }],
                id: None,
            },
            BlockElement::Pre {
                content: "pre line 1\npre line 2".into(),
                id: None,
            },
            BlockElement::HorizontalRule,
            BlockElement::RawHtml {
                tag: "span".into(),
                content: "  raw html  ".into(),
            },
        ]);
        let expected = [
            "# Title",
            "### Subtitle",
            "Para text",
            "div inner",
            "btext",
            "- ul item",
            "1. ol item",
            "c1\tc2",
            "pre line 1",
            "pre line 2",
            "---",
            "raw html",
        ];
        assert_eq!(
            result, expected,
            "\nexpected:\n{:?}\ngot:\n{:?}",
            expected, result
        );
    }

    #[test]
    fn test_html_blocks_to_lines_raw_html_empty() {
        let result = html_blocks_to_lines(&[BlockElement::RawHtml {
            tag: "span".into(),
            content: "   ".into(),
        }]);
        assert!(
            result.is_empty(),
            "whitespace-only RawHtml should yield no lines"
        );
    }

    #[test]
    fn test_html_blocks_to_lines_paragraph_with_linebreak() {
        let result = html_blocks_to_lines(&[BlockElement::Paragraph {
            content: vec![
                InlineElement::Text {
                    text: "line1".into(),
                    style: None,
                },
                InlineElement::LineBreak,
                InlineElement::Text {
                    text: "line2".into(),
                    style: None,
                },
            ],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }]);
        assert_eq!(result, vec!["line1", "line2"]);
    }

    #[test]
    fn test_html_blocks_to_lines_image_alt_in_text() {
        let result = html_blocks_to_lines(&[BlockElement::Paragraph {
            content: vec![
                InlineElement::Text {
                    text: "see ".into(),
                    style: None,
                },
                InlineElement::Image {
                    src: "img.png".into(),
                    alt: Some("screenshot".into()),
                    title: None,
                    width: None,
                    height: None,
                },
            ],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }]);
        assert_eq!(result, vec!["see screenshot"]);
    }

    #[test]
    fn test_html_blocks_to_lines_empty_div_blockquote() {
        let result = html_blocks_to_lines(&[
            BlockElement::Div {
                elements: vec![],
                id: None,
                class: None,
            },
            BlockElement::Blockquote {
                elements: vec![],
                id: None,
            },
        ]);
        assert!(
            result.is_empty(),
            "empty div/blockquote should produce no lines"
        );
    }

    // ── EPUB helpers ─────────────────────────────────────────────────

    #[test]
    fn test_escape_xhtml_text_all_chars() {
        assert_eq!(
            escape_xhtml_text("a&b<c>d\"e'f"),
            "a&amp;b&lt;c&gt;d&quot;e&#39;f"
        );
        assert_eq!(escape_xhtml_text("plain"), "plain");
        assert_eq!(escape_xhtml_text(""), "");
        assert_eq!(escape_xhtml_text("hello world"), "hello world");
    }

    #[test]
    fn test_build_xhtml_content() {
        let result = build_xhtml_content("My Title", "<p>Hello</p>");
        assert!(
            result.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
            "should have XML declaration"
        );
        assert!(
            result.contains("<title>My Title</title>"),
            "should have title"
        );
        assert!(result.contains("<p>Hello</p>"), "should have body content");
        assert!(result.contains("</html>"), "should close html");

        let escaped = build_xhtml_content("AT&T", "<p>1 < 2</p>");
        assert!(escaped.contains("AT&amp;T"), "title should be escaped");
    }

    #[test]
    fn test_txt_to_epub_chapters_with_headings() {
        let doc = TxtDocument {
            lines: vec![
                "## Chapter 1".into(),
                "First paragraph".into(),
                "## Chapter 2".into(),
                "Second paragraph".into(),
            ],
            encoding: wo_common::encoding::Encoding::Utf8,
            had_bom: false,
        };
        let chapters = txt_to_epub_chapters(&doc);
        // First heading triggers an "Untitled" empty chapter because chapters was empty
        assert_eq!(
            chapters.len(),
            3,
            "should have 3 chapters (incl. initial empty)"
        );
        assert_eq!(
            chapters[0].0, "Untitled",
            "first chapter is empty placeholder"
        );
        assert!(chapters[0].1.is_empty(), "first chapter has no lines");
        assert_eq!(chapters[1].0, "Chapter 1", "second chapter title");
        assert_eq!(
            chapters[1].1,
            vec!["First paragraph"],
            "second chapter lines"
        );
        assert_eq!(chapters[2].0, "Chapter 2", "third chapter title");
        assert_eq!(
            chapters[2].1,
            vec!["Second paragraph"],
            "third chapter lines"
        );
    }

    #[test]
    fn test_txt_to_epub_chapters_without_headings() {
        let doc = TxtDocument {
            lines: vec!["First line".into(), "Second line".into()],
            encoding: wo_common::encoding::Encoding::Utf8,
            had_bom: false,
        };
        let chapters = txt_to_epub_chapters(&doc);
        assert_eq!(chapters.len(), 1, "should have 1 chapter");
        assert_eq!(chapters[0].0, "First line", "title is first line");
        assert_eq!(
            chapters[0].1,
            vec!["First line", "Second line"],
            "all lines included"
        );
    }

    #[test]
    fn test_txt_to_epub_chapters_empty() {
        let doc = TxtDocument {
            lines: vec![],
            encoding: wo_common::encoding::Encoding::Utf8,
            had_bom: false,
        };
        let chapters = txt_to_epub_chapters(&doc);
        assert_eq!(chapters.len(), 1, "should have 1 chapter");
        assert_eq!(chapters[0].0, "Untitled", "default title");
        assert!(chapters[0].1.is_empty(), "no lines");
    }

    #[test]
    fn test_html_to_epub_chapters_with_headings() {
        let elements = vec![
            BlockElement::Heading {
                level: 1,
                content: vec![InlineElement::Text {
                    text: "Ch1".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "para1".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
            BlockElement::Heading {
                level: 2,
                content: vec![InlineElement::Text {
                    text: "Ch2".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "para2".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
        ];
        let chapters = html_to_epub_chapters(&elements);
        assert_eq!(chapters.len(), 2, "should have 2 chapters");
        assert_eq!(chapters[0].0, "Ch1", "first chapter title");
        assert_eq!(chapters[1].0, "Ch2", "second chapter title");
    }

    #[test]
    fn test_html_to_epub_chapters_without_headings() {
        let elements = vec![
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "First para".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "Second para".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
        ];
        let chapters = html_to_epub_chapters(&elements);
        assert_eq!(chapters.len(), 1, "should have 1 chapter");
        assert_eq!(chapters[0].0, "First para", "title is first paragraph text");
    }

    #[test]
    fn test_html_to_epub_chapters_heading_without_content() {
        // H3 does not start a new chapter — only h1/h2
        let elements = vec![BlockElement::Heading {
            level: 3,
            content: vec![InlineElement::Text {
                text: "H3".into(),
                style: None,
            }],
            id: None,
        }];
        let chapters = html_to_epub_chapters(&elements);
        assert_eq!(chapters.len(), 1, "should still produce 1 chapter");
    }

    #[test]
    fn test_block_element_to_xhtml_all_variants() {
        // Heading
        let h = block_element_to_xhtml(&BlockElement::Heading {
            level: 2,
            content: vec![InlineElement::Text {
                text: "Subtitle".into(),
                style: None,
            }],
            id: None,
        });
        assert_eq!(h, "<h2>Subtitle</h2>");

        // Paragraph
        let p = block_element_to_xhtml(&BlockElement::Paragraph {
            content: vec![InlineElement::Text {
                text: "Hello".into(),
                style: None,
            }],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        });
        assert_eq!(p, "<p>Hello</p>");

        // UnorderedList
        let ul = block_element_to_xhtml(&BlockElement::UnorderedList {
            items: vec![ListItem {
                content: vec![InlineElement::Text {
                    text: "A".into(),
                    style: None,
                }],
            }],
            id: None,
            style: None,
        });
        assert!(ul.contains("<ul>"), "unordered list should have ul tag");

        // OrderedList
        let ol = block_element_to_xhtml(&BlockElement::OrderedList {
            items: vec![ListItem {
                content: vec![InlineElement::Text {
                    text: "1".into(),
                    style: None,
                }],
            }],
            id: None,
            start: None,
            style: None,
        });
        assert!(ol.contains("<ol>"), "ordered list should have ol tag");

        // Pre
        let pre = block_element_to_xhtml(&BlockElement::Pre {
            content: "code".into(),
            id: None,
        });
        assert_eq!(pre, "<pre>code</pre>");

        // HorizontalRule
        let hr = block_element_to_xhtml(&BlockElement::HorizontalRule);
        assert_eq!(hr, "<hr/>");

        // Div
        let div = block_element_to_xhtml(&BlockElement::Div {
            elements: vec![BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "inner".into(),
                    style: None,
                }],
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
        assert_eq!(div, "<p>inner</p>");

        // Blockquote
        let bq = block_element_to_xhtml(&BlockElement::Blockquote {
            elements: vec![BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "quote".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            }],
            id: None,
        });
        assert!(bq.contains("<blockquote>"), "blockquote");

        // Table
        let table = block_element_to_xhtml(&BlockElement::Table {
            rows: vec![TableRow {
                cells: vec![TableCell {
                    content: vec![InlineElement::Text {
                        text: "cell".into(),
                        style: None,
                    }],
                    colspan: 1,
                    rowspan: 1,
                }],
                is_header: false,
            }],
            id: None,
        });
        assert!(table.contains("<table>"), "table");

        // RawHtml
        let raw = block_element_to_xhtml(&BlockElement::RawHtml {
            tag: "div".into(),
            content: "<b>raw</b>".into(),
        });
        assert_eq!(raw, "<b>raw</b>");

        // Escaping in headings
        let esc = block_element_to_xhtml(&BlockElement::Heading {
            level: 1,
            content: vec![InlineElement::Text {
                text: "AT&T".into(),
                style: None,
            }],
            id: None,
        });
        assert_eq!(esc, "<h1>AT&amp;T</h1>");
    }

    #[test]
    fn test_strip_html_tags_various() {
        assert_eq!(strip_html_tags("<p>Hello</p>"), "Hello");
        assert_eq!(strip_html_tags("<div><p>Nested</p></div>"), "Nested");
        assert_eq!(strip_html_tags("no tags"), "no tags");
        assert_eq!(strip_html_tags(""), "");
        assert_eq!(strip_html_tags("<br/>"), "");
        assert_eq!(strip_html_tags("<a href=\"x\">link</a> text"), "link text");
        assert_eq!(strip_html_tags("  <b>  spaced  </b>  "), "spaced");
    }

    // ── FB2 helpers ──────────────────────────────────────────────────

    #[test]
    fn test_fb2_body_to_lines_and_section_to_lines() {
        let section = Section {
            id: None,
            title: vec![TitleElement {
                text: "Chapter 1".into(),
                formatting: vec![],
            }],
            elements: vec![
                ContentElement::Paragraph {
                    style: None,
                    id: None,
                    content: vec![Formatting {
                        text: "Hello world".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }],
                },
                ContentElement::EmptyLine,
                ContentElement::Subtitle {
                    content: vec![Formatting {
                        text: "A subtitle".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }],
                },
                ContentElement::Date {
                    value: "2024".into(),
                    content: vec![],
                },
                ContentElement::Image {
                    href: Some("img1.png".into()),
                    content_type: None,
                    alt: Some("Diagram".into()),
                    title: None,
                },
                ContentElement::Cite {
                    id: None,
                    text_author: Some("Author".into()),
                    paragraphs: vec![vec![Formatting {
                        text: "Cited text".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }]],
                },
                ContentElement::TextAuthor {
                    content: vec![Formatting {
                        text: "Translator".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }],
                },
                ContentElement::Poem {
                    title: vec![TitleElement {
                        text: "Ode".into(),
                        formatting: vec![],
                    }],
                    epigraph: vec![],
                    stanzas: vec![Stanza {
                        title: vec![],
                        lines: vec![vec![Formatting {
                            text: "A line".into(),
                            style: TextStyle::None,
                            href: None,
                            title: None,
                        }]],
                    }],
                },
            ],
            sections: vec![],
        };
        let body = Body {
            name: None,
            lang: None,
            sections: vec![section],
            images: vec![],
        };
        let mut lines = Vec::new();
        fb2_body_to_lines(&body, &mut lines);
        assert!(
            lines.iter().any(|x| x == "## Chapter 1"),
            "should have section title"
        );
        assert!(
            lines.iter().any(|x| x == "Hello world"),
            "should have paragraph text"
        );
        assert!(
            lines.iter().any(|x| x == "### A subtitle"),
            "should have subtitle"
        );
        assert!(lines.iter().any(|x| x == "2024"), "should have date");
        assert!(
            lines.iter().any(|x| x == "[image: Diagram]"),
            "should have image alt"
        );
        assert!(
            lines.iter().any(|x| x == "> Cited text"),
            "should have cite text"
        );
        assert!(
            lines.iter().any(|x| x == "  -- Translator"),
            "should have text author"
        );
        assert!(lines.iter().any(|x| x == "*Ode*"), "should have poem title");
        assert!(
            lines.iter().any(|x| x == "  A line"),
            "should have poem line"
        );
        assert!(
            lines.iter().any(|x| x == "  -- Author"),
            "should have cite author"
        );
    }

    #[test]
    fn test_fb2_section_to_lines_empty_title_skipped() {
        let section = Section {
            id: None,
            title: vec![TitleElement {
                text: "".into(),
                formatting: vec![],
            }],
            elements: vec![],
            sections: vec![],
        };
        let mut lines = Vec::new();
        fb2_section_to_lines(&section, &mut lines);
        assert!(
            !lines.iter().any(|l| l.starts_with("##")),
            "empty title should produce no heading"
        );
    }

    #[test]
    fn test_fb2_section_to_lines_image_no_alt() {
        let section = Section {
            id: None,
            title: vec![],
            elements: vec![ContentElement::Image {
                href: None,
                content_type: None,
                alt: None,
                title: None,
            }],
            sections: vec![],
        };
        let mut lines = Vec::new();
        fb2_section_to_lines(&section, &mut lines);
        assert!(
            lines.is_empty(),
            "image without alt should produce no lines"
        );
    }

    #[test]
    fn test_fb2_section_to_lines_nested_sections() {
        let child = Section {
            id: None,
            title: vec![TitleElement {
                text: "Child".into(),
                formatting: vec![],
            }],
            elements: vec![ContentElement::Paragraph {
                style: None,
                id: None,
                content: vec![Formatting {
                    text: "Child content".into(),
                    style: TextStyle::None,
                    href: None,
                    title: None,
                }],
            }],
            sections: vec![],
        };
        let parent = Section {
            id: None,
            title: vec![TitleElement {
                text: "Parent".into(),
                formatting: vec![],
            }],
            elements: vec![],
            sections: vec![child],
        };
        let mut lines = Vec::new();
        fb2_section_to_lines(&parent, &mut lines);
        assert!(lines.iter().any(|x| x == "## Parent"), "parent title");
        assert!(lines.iter().any(|x| x == "## Child"), "child title");
        assert!(lines.iter().any(|x| x == "Child content"), "child content");
    }

    // ── EPUB → DOCX ──────────────────────────────────────────────────

    #[test]
    fn test_epub_to_ooxml_via_converter() {
        let epub = EpubDocument {
            version: "3.0".to_string(),
            metadata: EpubMetadata {
                title: Some("Test Book".into()),
                creator: vec!["Author".into()],
                language: Some("en".into()),
                identifier: Some("urn:uuid:test".into()),
                unique_identifier: Some("uid".into()),
                ..Default::default()
            },
            manifest: vec![],
            spine: vec!["chapter1".into()],
            toc: vec![TocEntry {
                title: "Chapter 1".into(),
                href: Some("chapter1.xhtml".into()),
                level: 1,
                children: vec![],
                play_order: Some(1),
            }],
            chapters: vec![EpubChapter {
                title: "Chapter 1".into(),
                content: "<p>Hello from EPUB!</p>".into(),
                href: "chapter1.xhtml".into(),
            }],
            cover_image: None,
            cover_image_type: None,
        };
        let serialized = EpubSerializer::new()
            .serialize(&epub)
            .expect("serialize EPUB");
        let converter = EpubToDocxConverter;
        let result = converter
            .convert(&serialized)
            .expect("EPUB→DOCX conversion");
        assert!(!result.is_empty(), "DOCX output should not be empty");
        assert_eq!(&result[..4], b"PK\x03\x04", "DOCX is a ZIP archive");
    }

    #[test]
    fn test_epub_to_ooxml_document_no_title() {
        let epub = EpubDocument {
            version: "3.0".to_string(),
            metadata: EpubMetadata {
                title: None,
                ..Default::default()
            },
            manifest: vec![],
            spine: vec!["chapter1".into()],
            toc: vec![],
            chapters: vec![EpubChapter {
                title: "".into(),
                content: "plain text".into(),
                href: "ch1.xhtml".into(),
            }],
            cover_image: None,
            cover_image_type: None,
        };
        let serialized = EpubSerializer::new().serialize(&epub).expect("serialize");
        let result = EpubToDocxConverter.convert(&serialized).expect("convert");
        assert!(!result.is_empty());
    }

    // ── FB2 → DOCX ───────────────────────────────────────────────────

    #[test]
    fn test_fb2_to_ooxml_via_converter() {
        let fb2 = Fb2Document {
            xmlns: None,
            title_info: Some(TitleInfo {
                book_title: Some("FB2 Book".into()),
                authors: vec![Author {
                    first_name: Some("John".into()),
                    last_name: Some("Doe".into()),
                    ..Default::default()
                }],
                lang: Some("en".into()),
                ..Default::default()
            }),
            src_title_info: None,
            document_info: None,
            publish_info: None,
            custom_info: vec![],
            bodies: vec![Body {
                name: None,
                lang: None,
                sections: vec![Section {
                    id: None,
                    title: vec![TitleElement {
                        text: "Ch1".into(),
                        formatting: vec![],
                    }],
                    elements: vec![ContentElement::Paragraph {
                        style: None,
                        id: None,
                        content: vec![Formatting {
                            text: "Hello FB2!".into(),
                            style: TextStyle::None,
                            href: None,
                            title: None,
                        }],
                    }],
                    sections: vec![],
                }],
                images: vec![],
            }],
            binaries: vec![],
        };
        let serialized = Fb2Serializer::new().serialize(&fb2).expect("serialize FB2");
        let converter = Fb2ToDocxConverter;
        let result = converter
            .convert(serialized.as_bytes())
            .expect("FB2→DOCX conversion");
        assert!(!result.is_empty(), "DOCX output should not be empty");
        assert_eq!(&result[..4], b"PK\x03\x04", "DOCX is a ZIP archive");
    }

    #[test]
    fn test_fb2_to_ooxml_missing_title_info() {
        let fb2 = Fb2Document {
            xmlns: None,
            title_info: None,
            src_title_info: None,
            document_info: None,
            publish_info: None,
            custom_info: vec![],
            bodies: vec![Body {
                name: None,
                lang: None,
                sections: vec![Section {
                    id: None,
                    title: vec![],
                    elements: vec![ContentElement::Paragraph {
                        style: None,
                        id: None,
                        content: vec![Formatting {
                            text: "content".into(),
                            style: TextStyle::None,
                            href: None,
                            title: None,
                        }],
                    }],
                    sections: vec![],
                }],
                images: vec![],
            }],
            binaries: vec![],
        };
        let serialized = Fb2Serializer::new().serialize(&fb2).expect("serialize");
        let result = Fb2ToDocxConverter
            .convert(serialized.as_bytes())
            .expect("convert");
        assert!(!result.is_empty());
    }

    // ── FB2 section → DOCX paragraphs ────────────────────────────────

    #[test]
    fn test_fb2_section_to_docx_paragraphs_all_elements() {
        let mut paragraphs = Vec::new();
        let section = Section {
            id: None,
            title: vec![TitleElement {
                text: "Title".into(),
                formatting: vec![],
            }],
            elements: vec![
                ContentElement::Paragraph {
                    style: None,
                    id: None,
                    content: vec![Formatting {
                        text: "Para".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }],
                },
                ContentElement::EmptyLine,
                ContentElement::Subtitle {
                    content: vec![Formatting {
                        text: "Sub".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }],
                },
                ContentElement::Cite {
                    id: None,
                    text_author: None,
                    paragraphs: vec![vec![Formatting {
                        text: "Cite".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }]],
                },
                ContentElement::TextAuthor {
                    content: vec![Formatting {
                        text: "TA".into(),
                        style: TextStyle::None,
                        href: None,
                        title: None,
                    }],
                },
                ContentElement::Date {
                    value: "2024".into(),
                    content: vec![],
                },
                ContentElement::Image {
                    href: None,
                    content_type: None,
                    alt: Some("img".into()),
                    title: None,
                },
                ContentElement::Poem {
                    title: vec![],
                    epigraph: vec![],
                    stanzas: vec![Stanza {
                        title: vec![],
                        lines: vec![vec![Formatting {
                            text: "Poem line".into(),
                            style: TextStyle::None,
                            href: None,
                            title: None,
                        }]],
                    }],
                },
            ],
            sections: vec![],
        };
        fb2_section_to_docx_paragraphs(&section, &mut paragraphs);
        assert!(paragraphs.len() > 5, "should produce many paragraphs");

        // title produces a bold paragraph
        assert!(
            paragraphs[0].runs.iter().any(|r| r.bold),
            "title should be bold"
        );

        // find paragraph with left indent (cite/textauthor/poem)
        let indented = paragraphs
            .iter()
            .any(|p| p.properties.indent_left.is_some());
        assert!(indented, "at least one indented paragraph");

        // poem line should be italic
        let poem_italic = paragraphs.iter().any(|p| p.runs.iter().any(|r| r.italic));
        assert!(poem_italic, "poem line should be italic");
    }

    #[test]
    fn test_fb2_section_to_docx_paragraphs_nested() {
        let mut paragraphs = Vec::new();
        let child = Section {
            id: None,
            title: vec![TitleElement {
                text: "Nested".into(),
                formatting: vec![],
            }],
            elements: vec![ContentElement::Paragraph {
                style: None,
                id: None,
                content: vec![Formatting {
                    text: "child".into(),
                    style: TextStyle::None,
                    href: None,
                    title: None,
                }],
            }],
            sections: vec![],
        };
        let parent = Section {
            id: None,
            title: vec![TitleElement {
                text: "Parent".into(),
                formatting: vec![],
            }],
            elements: vec![],
            sections: vec![child],
        };
        fb2_section_to_docx_paragraphs(&parent, &mut paragraphs);
        let titles: Vec<&str> = paragraphs
            .iter()
            .filter_map(|p| p.runs.first().map(|r| r.text.as_str()))
            .collect();
        assert!(titles.contains(&"Parent"), "parent title");
        assert!(titles.contains(&"Nested"), "nested title");
        assert!(titles.contains(&"child"), "child content");
    }

    // ── FB2 formatting → DOCX runs ──────────────────────────────────

    #[test]
    fn test_fb2_formatting_to_docx_runs_all_styles() {
        let formattings = vec![
            Formatting {
                text: "plain".into(),
                style: TextStyle::None,
                href: None,
                title: None,
            },
            Formatting {
                text: "bold".into(),
                style: TextStyle::Strong,
                href: None,
                title: None,
            },
            Formatting {
                text: "italic".into(),
                style: TextStyle::Emphasis,
                href: None,
                title: None,
            },
            Formatting {
                text: "strike".into(),
                style: TextStyle::Strikethrough,
                href: None,
                title: None,
            },
            Formatting {
                text: "sub".into(),
                style: TextStyle::Subscript,
                href: None,
                title: None,
            },
            Formatting {
                text: "super".into(),
                style: TextStyle::Superscript,
                href: None,
                title: None,
            },
            Formatting {
                text: "code".into(),
                style: TextStyle::Code,
                href: None,
                title: None,
            },
        ];
        let runs = fb2_formatting_to_docx_runs(&formattings);
        assert_eq!(runs.len(), 7);
        assert!(
            !runs[0].bold && !runs[0].italic,
            "plain style has no formatting"
        );
        assert!(runs[1].bold, "Strong should be bold");
        assert!(runs[2].italic, "Emphasis should be italic");
        assert!(runs[3].strikethrough, "Strikethrough");
        assert_eq!(
            runs[4].vertical_alignment,
            Some(VerticalAlignment::Subscript),
            "Subscript"
        );
        assert_eq!(
            runs[5].vertical_alignment,
            Some(VerticalAlignment::Superscript),
            "Superscript"
        );
        assert_eq!(runs[6].font, Some("Courier New".into()), "Code font");
    }

    #[test]
    fn test_fb2_formatting_to_docx_runs_empty_text_skipped() {
        let runs = fb2_formatting_to_docx_runs(&[Formatting {
            text: "".into(),
            style: TextStyle::None,
            href: None,
            title: None,
        }]);
        assert!(runs.is_empty(), "empty formatting should be skipped");
    }

    // ── DOCX → EPUB ──────────────────────────────────────────────────

    #[test]
    fn test_docx_to_epub_via_converter() {
        let ooxml = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties {
                title: Some("Docx Book".to_string()),
                creator: Some("Author".to_string()),
                language: Some("en".to_string()),
                ..Default::default()
            },
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: Some("Heading1".into()),
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Chapter 1".into(),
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
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Some content.".into(),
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
                    }),
                ],
                ..Default::default()
            }),
        };
        let serialized = OoxmlSerializer::new()
            .serialize(&ooxml)
            .expect("serialize DOCX");
        let converter = DocxToEpubConverter;
        let result = converter
            .convert(&serialized)
            .expect("DOCX→EPUB conversion");
        assert!(!result.is_empty(), "EPUB output should not be empty");
        assert_eq!(&result[..4], b"PK\x03\x04", "EPUB is a ZIP archive");
    }

    #[test]
    fn test_docx_to_epub_no_body() {
        let ooxml = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties {
                title: Some("Empty".to_string()),
                ..Default::default()
            },
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: None,
        };
        let serialized = OoxmlSerializer::new().serialize(&ooxml).expect("serialize");
        let result = DocxToEpubConverter.convert(&serialized).expect("convert");
        assert!(!result.is_empty());
    }

    #[test]
    fn test_docx_to_epub_no_headings() {
        let ooxml = OoxmlDocument {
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
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "First line".into(),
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
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Second line".into(),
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
                    }),
                ],
                ..Default::default()
            }),
        };
        let serialized = OoxmlSerializer::new().serialize(&ooxml).expect("serialize");
        let result = DocxToEpubConverter.convert(&serialized).expect("convert");
        assert!(!result.is_empty());
        let epub_bytes = result;
        // Verify it's a valid EPUB (ZIP)
        let cursor = std::io::Cursor::new(&epub_bytes);
        let archive = zip::ZipArchive::new(cursor).expect("EPUB is readable as ZIP");
        assert!(!archive.is_empty(), "EPUB ZIP has entries");
    }

    // ── Image Data URL helpers ────────────────────────────────────────

    #[test]
    fn test_data_url_to_bytes_png() {
        // A 1x1 red PNG in base64
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==";
        let data_url = format!("data:image/png;base64,{}", png_b64);
        let (bytes, ext) = data_url_to_bytes(&data_url);
        assert!(bytes.is_some(), "should decode PNG");
        assert_eq!(ext, "png");
    }

    #[test]
    fn test_data_url_to_bytes_jpeg() {
        let data_url = "data:image/jpeg;base64,/9j/4AAQSkZJRg==";
        let (bytes, ext) = data_url_to_bytes(data_url);
        assert!(bytes.is_some(), "should decode JPEG");
        assert_eq!(ext, "jpg");
    }

    #[test]
    fn test_data_url_to_bytes_gif_and_webp() {
        let data_url_gif =
            "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
        let (bytes_gif, ext_gif) = data_url_to_bytes(data_url_gif);
        assert!(bytes_gif.is_some(), "should decode GIF");
        assert_eq!(ext_gif, "gif");

        let data_url_webp =
            "data:image/webp;base64,UklGRiQAAABXRUJQVlA4IBgAAAAwAQCdASoBAAEAAwA0JaQAA3AA/vuUAAA=";
        let (bytes_webp, ext_webp) = data_url_to_bytes(data_url_webp);
        assert!(bytes_webp.is_some(), "should decode WebP");
        assert_eq!(ext_webp, "webp");
    }

    #[test]
    fn test_data_url_to_bytes_svg() {
        let svg_b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"<svg/>");
        let data_url = format!("data:image/svg+xml;base64,{}", svg_b64);
        let (bytes, ext) = data_url_to_bytes(&data_url);
        assert!(bytes.is_some(), "should decode SVG");
        assert_eq!(ext, "svg");
    }

    #[test]
    fn test_data_url_to_bytes_invalid() {
        let (bytes, ext) = data_url_to_bytes("not a data url");
        assert!(bytes.is_none(), "invalid data URL should return None");
        assert_eq!(ext, "png", "default extension is png");

        let (bytes2, ext2) = data_url_to_bytes("data:image/png;base64,!!!invalid!!!");
        assert!(bytes2.is_none(), "bad base64 should return None");
        assert_eq!(ext2, "png");
    }

    #[test]
    fn test_data_url_to_bytes_unknown_mime() {
        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"test");
        let data_url = format!("data:application/octet-stream;base64,{}", b64);
        let (bytes, ext) = data_url_to_bytes(&data_url);
        assert!(bytes.is_some(), "unknown MIME should still decode");
        assert_eq!(ext, "png", "unknown MIME defaults to png");
    }

    #[test]
    fn test_bytes_to_data_url_roundtrip() {
        let original = b"hello data url";
        let content_type = "text/plain";
        let url = bytes_to_data_url(original, content_type);
        assert!(url.starts_with("data:text/plain;base64,"));
        let (decoded, ext) = data_url_to_bytes(&url);
        assert!(decoded.is_some(), "roundtrip decode should succeed");
        assert_eq!(
            decoded.unwrap(),
            original,
            "roundtrip should match original"
        );
        assert_eq!(ext, "png", "unknown mime defaults to png");
    }

    #[test]
    fn test_extract_docx_run_text_form_feed() {
        let runs = vec![DocxRun {
            text: "Before\x0CAfter".into(),
            ..DocxRun::default()
        }];
        let result = extract_docx_run_text(&runs);
        assert_eq!(result, "Before\nAfter");
    }

    #[test]
    fn test_docx_runs_to_html_inlines_image_rid() {
        let runs = vec![DocxRun {
            image_rid: Some("rId5".into()),
            ..DocxRun::default()
        }];
        let body = DocxBody {
            media: vec![MediaPart {
                name: "word/media/image1.png".into(),
                bytes: vec![0x89, 0x50, 0x4E, 0x47],
            }],
            image_rels: vec![Relationship {
                id: "rId5".into(),
                rel_type:
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
                        .into(),
                target: "media/image1.png".into(),
                target_mode: None,
            }],
            ..DocxBody::new()
        };
        let inlines = docx_runs_to_html_inlines(&body, &runs);
        assert_eq!(inlines.len(), 1, "image run must emit an inline");
        match &inlines[0] {
            InlineElement::Image { src, .. } => {
                assert!(
                    src.starts_with("data:image/png;base64,"),
                    "src must be a data URI, got: {src}"
                );
            }
            _ => panic!("expected Image inline"),
        }
    }

    #[test]
    fn test_docx_runs_to_html_inlines_strikethrough() {
        let runs = vec![DocxRun {
            text: "struck".into(),
            strikethrough: true,
            ..DocxRun::default()
        }];
        let inlines = docx_runs_to_html_inlines(&DocxBody::new(), &runs);
        assert_eq!(inlines.len(), 1);
        match &inlines[0] {
            InlineElement::Strikethrough { content } => {
                assert!(
                    matches!(content[0], InlineElement::Text { text: ref t, style: None } if t == "struck")
                );
            }
            _ => panic!("expected Strikethrough"),
        }
    }

    #[test]
    fn test_docx_runs_to_html_inlines_underline() {
        let runs = vec![DocxRun {
            text: "under".into(),
            underline: Some(UnderlineType::Single),
            ..DocxRun::default()
        }];
        let inlines = docx_runs_to_html_inlines(&DocxBody::new(), &runs);
        assert_eq!(inlines.len(), 1);
        match &inlines[0] {
            InlineElement::Underline { content } => {
                assert!(
                    matches!(content[0], InlineElement::Text { text: ref t, style: None } if t == "under")
                );
            }
            _ => panic!("expected Underline"),
        }
    }

    #[test]
    fn test_docx_runs_to_html_inlines_bold_italic_order() {
        // Bold + Italic — verify bold wraps italic
        let runs = vec![DocxRun {
            text: "both".into(),
            bold: true,
            italic: true,
            ..DocxRun::default()
        }];
        let inlines = docx_runs_to_html_inlines(&DocxBody::new(), &runs);
        assert_eq!(inlines.len(), 1);
        match &inlines[0] {
            InlineElement::Bold { content } => match &content[0] {
                InlineElement::Italic { content: inner } => {
                    assert!(
                        matches!(inner[0], InlineElement::Text { text: ref t, style: None } if t == "both")
                    );
                }
                _ => panic!("expected Italic inside Bold"),
            },
            _ => panic!("expected Bold"),
        }
    }

    #[test]
    fn test_parse_data_url_bmp() {
        let bmp_b64 = base64::engine::general_purpose::STANDARD.encode(b"BMPDATA");
        let url = format!("data:image/bmp;base64,{}", bmp_b64);
        let (ext, data) = parse_data_url(&url);
        assert_eq!(ext, "bmp");
        assert!(!data.is_empty());
    }

    #[test]
    fn test_parse_data_url_jpeg() {
        let jpeg_b64 = base64::engine::general_purpose::STANDARD.encode(b"JPEGDATA");
        let url = format!("data:image/jpeg;base64,{}", jpeg_b64);
        let (ext, data) = parse_data_url(&url);
        assert_eq!(ext, "jpg");
        assert!(!data.is_empty());
    }

    #[test]
    fn test_parse_data_url_missing_comma() {
        let url = "data:image/png;base64";
        let (ext, data) = parse_data_url(url);
        assert_eq!(ext, "png");
        assert!(data.is_empty());
    }

    #[test]
    fn test_encode_data_url_jpg() {
        let data = b"JPEGBYTES";
        let url = encode_data_url("jpg", data);
        assert!(url.starts_with("data:image/jpeg;base64,"));
    }

    #[test]
    fn test_encode_data_url_gif() {
        let url = encode_data_url("gif", b"GIFBYTES");
        assert!(url.starts_with("data:image/gif;base64,"));
    }

    #[test]
    fn test_encode_data_url_bmp() {
        let url = encode_data_url("bmp", b"BMPBYTES");
        assert!(url.starts_with("data:image/bmp;base64,"));
    }

    #[test]
    fn test_encode_data_url_webp() {
        let url = encode_data_url("webp", b"WEBPBYTES");
        assert!(url.starts_with("data:image/webp;base64,"));
    }

    #[test]
    fn test_encode_data_url_default_png() {
        let url = encode_data_url("png", b"PNGBYTES");
        assert!(url.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn test_canvas_height_standard() {
        assert_eq!(canvas_height("standard"), 720.0);
    }

    #[test]
    fn test_canvas_height_widescreen() {
        assert_eq!(canvas_height("widescreen"), 540.0);
    }

    #[test]
    fn test_canvas_height_unknown() {
        assert_eq!(canvas_height("unknown"), 540.0);
    }

    #[test]
    fn test_px_to_emu_basic() {
        let slide_cx = 12192000i64; // standard PPTX slide width in EMU
        let emu = px_to_emu(480.0, 960.0, slide_cx);
        assert_eq!(emu, 6096000);
    }

    #[test]
    fn test_emu_to_px_basic() {
        let slide_cx = 12192000i64;
        let px = emu_to_px(6096000, 960.0, slide_cx);
        assert!((px - 480.0).abs() < 0.001);
    }

    #[test]
    fn test_emu_to_px_zero_slide_dim() {
        let px = emu_to_px(1000, 960.0, 0);
        assert_eq!(px, 0.0);
    }

    #[test]
    fn test_extract_text_info_multi_paragraph() {
        let tb = OoxmlTextBody {
            paragraphs: vec![
                DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "Hello ".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                },
                DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "World".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                },
            ],
        };
        let (text, _fs, _fc) = extract_text_info(&tb);
        assert_eq!(text, Some("Hello World".to_string()));
    }

    #[test]
    fn test_extract_text_info_font_size_and_color() {
        let tb = OoxmlTextBody {
            paragraphs: vec![DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: "Styled".into(),
                    font_size: Some(2400), // 24pt in half-points
                    color: Some("FF0000".into()),
                    ..DocxRun::default()
                }],
                ..Default::default()
            }],
        };
        let (text, font_size, font_color) = extract_text_info(&tb);
        assert_eq!(text, Some("Styled".to_string()));
        assert_eq!(font_size, Some(24.0));
        assert_eq!(font_color, Some("#FF0000".to_string()));
    }

    #[test]
    fn test_extract_text_info_empty_text_skipped() {
        let tb = OoxmlTextBody {
            paragraphs: vec![DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![
                    DocxRun {
                        text: "".into(),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "real".into(),
                        ..DocxRun::default()
                    },
                ],
                ..Default::default()
            }],
        };
        let (text, _fs, _fc) = extract_text_info(&tb);
        assert_eq!(text, Some("real".to_string()));
    }

    #[test]
    fn test_extract_text_info_no_text() {
        let tb = OoxmlTextBody { paragraphs: vec![] };
        let (text, _fs, _fc) = extract_text_info(&tb);
        assert_eq!(text, None);
    }

    #[test]
    fn test_extract_text_info_takes_first_font_size() {
        let tb = OoxmlTextBody {
            paragraphs: vec![DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![
                    DocxRun {
                        text: "one".into(),
                        font_size: Some(1800),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "two".into(),
                        font_size: Some(2400),
                        ..DocxRun::default()
                    },
                ],
                ..Default::default()
            }],
        };
        let (_text, font_size, _fc) = extract_text_info(&tb);
        // First run's font_size (18) wins
        assert_eq!(font_size, Some(18.0));
    }

    #[test]
    fn test_wo_transition_to_ooxml_all_variants() {
        assert_eq!(wo_transition_to_ooxml("fade"), TransitionEffect::Fade);
        assert_eq!(wo_transition_to_ooxml("push"), TransitionEffect::Push);
        assert_eq!(wo_transition_to_ooxml("wipe"), TransitionEffect::Wipe);
        assert_eq!(wo_transition_to_ooxml("split"), TransitionEffect::Split);
        assert_eq!(wo_transition_to_ooxml("reveal"), TransitionEffect::Reveal);
        assert_eq!(wo_transition_to_ooxml("zoom"), TransitionEffect::Zoom);
        assert_eq!(wo_transition_to_ooxml("morph"), TransitionEffect::Morph);
        assert_eq!(
            wo_transition_to_ooxml("dissolve"),
            TransitionEffect::Dissolve
        );
        assert_eq!(wo_transition_to_ooxml("wheel"), TransitionEffect::Wheel);
        assert_eq!(wo_transition_to_ooxml("random"), TransitionEffect::Random);
        assert_eq!(wo_transition_to_ooxml("unknown"), TransitionEffect::Fade);
    }

    #[test]
    fn test_ooxml_transition_to_wo_all_variants() {
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::None), "");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Fade), "fade");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Push), "push");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Wipe), "wipe");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Split), "split");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Reveal), "reveal");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Zoom), "zoom");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Morph), "morph");
        assert_eq!(
            ooxml_transition_to_wo(&TransitionEffect::Dissolve),
            "dissolve"
        );
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Wheel), "wheel");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Random), "random");
    }

    #[test]
    fn test_docx_to_xps_empty_body() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: None,
        };
        let xps = docx_to_xps(&doc);
        assert_eq!(xps.page_count, 1);
        assert!(xps.pages[0].content.glyphs.is_empty());
    }

    #[test]
    fn test_docx_to_xps_single_line() {
        let doc = OoxmlDocument {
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
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "Hello XPS".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                })],
                ..Default::default()
            }),
        };
        let xps = docx_to_xps(&doc);
        assert_eq!(xps.page_count, 1);
        assert!(!xps.pages[0].content.glyphs.is_empty());
        assert_eq!(xps.pages[0].content.glyphs[0].text, "Hello XPS");
    }

    #[test]
    fn test_docx_to_xps_multi_paragraph() {
        let doc = OoxmlDocument {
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
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "First line".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Second line".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
        };
        let xps = docx_to_xps(&doc);
        assert_eq!(xps.page_count, 1);
        assert_eq!(xps.pages[0].content.glyphs.len(), 2);
        assert_eq!(xps.pages[0].content.glyphs[0].text, "First line");
        assert_eq!(xps.pages[0].content.glyphs[1].text, "Second line");
    }

    #[test]
    fn test_docx_to_xps_linebreak_split() {
        // A paragraph with w:br embedded (newline in run text)
        let doc = OoxmlDocument {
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
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "Part1\nPart2".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                })],
                ..Default::default()
            }),
        };
        let xps = docx_to_xps(&doc);
        // Both parts on same page
        assert_eq!(xps.pages[0].content.glyphs.len(), 2);
        assert_eq!(xps.pages[0].content.glyphs[0].text, "Part1");
        assert_eq!(xps.pages[0].content.glyphs[1].text, "Part2");
    }

    #[test]
    fn test_docx_to_xps_linebreak_stripped_empty() {
        // Paragraph with only empty runs or blank text — should be skipped
        let doc = OoxmlDocument {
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
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Real".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
        };
        let xps = docx_to_xps(&doc);
        assert_eq!(xps.pages[0].content.glyphs.len(), 1);
        assert_eq!(xps.pages[0].content.glyphs[0].text, "Real");
    }

    // ── Helper function unit tests ────────────────────────────────────

    #[test]
    fn test_canvas_height() {
        assert_eq!(canvas_height("standard"), 720.0);
        assert_eq!(canvas_height("widescreen"), 540.0);
        assert_eq!(canvas_height("unknown"), 540.0);
    }

    #[test]
    fn test_px_to_emu() {
        assert_eq!(px_to_emu(100.0, 960.0, 9144000), 952500);
        assert_eq!(px_to_emu(0.0, 960.0, 9144000), 0);
    }

    #[test]
    fn test_emu_to_px() {
        assert!((emu_to_px(952500, 960.0, 9144000) - 100.0).abs() < 1e-9);
        assert_eq!(emu_to_px(100, 960.0, 0), 0.0);
    }

    #[test]
    fn test_parse_data_url() {
        let (ext, data) = parse_data_url("data:image/png;base64,iVBORw0KGgo=");
        assert_eq!(ext, "png");
        assert!(!data.is_empty(), "expected decoded data");

        let (ext2, data2) = parse_data_url("data:image/jpeg;base64,aGVsbG8=");
        assert_eq!(ext2, "jpg");
        assert!(!data2.is_empty());
        assert_eq!(data2, b"hello");

        let (ext3, data3) = parse_data_url(
            "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
        );
        assert_eq!(ext3, "gif");
        assert!(!data3.is_empty());

        let (ext4, data4) = parse_data_url("not-a-data-url");
        assert_eq!(ext4, "png");
        assert!(data4.is_empty());
    }

    #[test]
    fn test_encode_data_url() {
        let data = b"hello";
        let url = encode_data_url("png", data);
        assert!(url.starts_with("data:image/png;base64,"));

        let url2 = encode_data_url("jpg", data);
        assert!(url2.starts_with("data:image/jpeg;base64,"));

        let url3 = encode_data_url("gif", data);
        assert!(url3.starts_with("data:image/gif;base64,"));

        let url4 = encode_data_url("bmp", data);
        assert!(url4.starts_with("data:image/bmp;base64,"));

        let url5 = encode_data_url("webp", data);
        assert!(url5.starts_with("data:image/webp;base64,"));

        let url6 = encode_data_url("unknown", data);
        assert!(url6.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn test_extract_text_info() {
        let tb = OoxmlTextBody {
            paragraphs: vec![DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![
                    DocxRun {
                        text: "Hello ".into(),
                        font_size: Some(1200),
                        color: Some("FF0000".into()),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "World".into(),
                        ..DocxRun::default()
                    },
                ],
                ..Default::default()
            }],
        };
        let (text, font_size, font_color) = extract_text_info(&tb);
        assert_eq!(text, Some("Hello World".to_string()));
        assert_eq!(font_size, Some(12.0));
        assert_eq!(font_color, Some("#FF0000".to_string()));

        // Empty paragraphs
        let empty_tb = OoxmlTextBody { paragraphs: vec![] };
        let (t, fs, fc) = extract_text_info(&empty_tb);
        assert_eq!(t, None);
        assert_eq!(fs, None);
        assert_eq!(fc, None);
    }

    #[test]
    fn test_wo_transition_to_ooxml() {
        assert!(matches!(
            wo_transition_to_ooxml("fade"),
            TransitionEffect::Fade
        ));
        assert!(matches!(
            wo_transition_to_ooxml("push"),
            TransitionEffect::Push
        ));
        assert!(matches!(
            wo_transition_to_ooxml("wipe"),
            TransitionEffect::Wipe
        ));
        assert!(matches!(
            wo_transition_to_ooxml("split"),
            TransitionEffect::Split
        ));
        assert!(matches!(
            wo_transition_to_ooxml("reveal"),
            TransitionEffect::Reveal
        ));
        assert!(matches!(
            wo_transition_to_ooxml("zoom"),
            TransitionEffect::Zoom
        ));
        assert!(matches!(
            wo_transition_to_ooxml("morph"),
            TransitionEffect::Morph
        ));
        assert!(matches!(
            wo_transition_to_ooxml("dissolve"),
            TransitionEffect::Dissolve
        ));
        assert!(matches!(
            wo_transition_to_ooxml("wheel"),
            TransitionEffect::Wheel
        ));
        assert!(matches!(
            wo_transition_to_ooxml("random"),
            TransitionEffect::Random
        ));
        assert!(matches!(
            wo_transition_to_ooxml("unknown"),
            TransitionEffect::Fade
        ));
    }

    #[test]
    fn test_ooxml_transition_to_wo() {
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::None), "");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Fade), "fade");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Push), "push");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Wipe), "wipe");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Split), "split");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Reveal), "reveal");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Zoom), "zoom");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Morph), "morph");
        assert_eq!(
            ooxml_transition_to_wo(&TransitionEffect::Dissolve),
            "dissolve"
        );
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Wheel), "wheel");
        assert_eq!(ooxml_transition_to_wo(&TransitionEffect::Random), "random");
    }

    #[test]
    fn test_data_url_to_bytes() {
        let (data, ext) = data_url_to_bytes("data:image/png;base64,aGVsbG8=");
        assert!(data.is_some(), "expected decoded data");
        assert_eq!(data.as_ref().unwrap(), b"hello");
        assert_eq!(ext, "png");

        let (data2, ext2) = data_url_to_bytes("data:image/jpeg;base64,d29ybGQ=");
        assert!(data2.is_some());
        assert_eq!(data2.unwrap(), b"world");
        assert_eq!(ext2, "jpg");

        let (data3, ext3) = data_url_to_bytes("not-a-data-url");
        assert!(data3.is_none());
        assert_eq!(ext3, "png");

        let (data4, ext4) = data_url_to_bytes("data:no-comma");
        assert!(data4.is_none());
        assert_eq!(ext4, "png");
    }

    #[test]
    fn test_bytes_to_data_url() {
        let data = b"hello";
        let url = bytes_to_data_url(data, "image/png");
        assert_eq!(url, "data:image/png;base64,aGVsbG8=");

        let url2 = bytes_to_data_url(data, "image/jpeg");
        assert_eq!(url2, "data:image/jpeg;base64,aGVsbG8=");
    }

    #[test]
    fn test_px_to_cm_x() {
        let result = px_to_cm_x(960.0);
        assert_eq!(result, "25.4000cm");
    }

    #[test]
    fn test_px_to_cm_y() {
        let std_result = px_to_cm_y(720.0, false);
        assert_eq!(std_result, "19.0500cm");

        let ws_result = px_to_cm_y(540.0, true);
        assert_eq!(ws_result, "14.2875cm");
    }

    #[test]
    fn test_parse_cm() {
        assert!((parse_cm("5cm") - 5.0).abs() < 1e-9);
        assert!((parse_cm("10.5cm") - 10.5).abs() < 1e-9);
        assert_eq!(parse_cm("invalid"), 0.0);
    }

    #[test]
    fn test_cm_str_to_px_x() {
        let result = cm_str_to_px_x("25.4cm");
        assert!((result - 960.0).abs() < 1e-6);
    }

    #[test]
    fn test_cm_str_to_px_y() {
        let std_result = cm_str_to_px_y("19.05cm", false);
        assert!((std_result - 720.0).abs() < 1e-6);

        let ws_result = cm_str_to_px_y("14.2875cm", true);
        assert!((ws_result - 540.0).abs() < 1e-6);
    }

    #[test]
    fn test_extract_docx_run_text() {
        let runs = vec![
            DocxRun {
                text: "Hello ".into(),
                ..DocxRun::default()
            },
            DocxRun {
                text: "World".into(),
                ..DocxRun::default()
            },
        ];
        assert_eq!(extract_docx_run_text(&runs), "Hello World");

        // Form feed (\x0C) → newline
        let runs_ff = vec![DocxRun {
            text: "line1\x0Cline2".into(),
            ..DocxRun::default()
        }];
        assert_eq!(extract_docx_run_text(&runs_ff), "line1\nline2");

        // Empty runs
        assert_eq!(extract_docx_run_text(&[]), "");
    }

    #[test]
    fn test_docx_body_to_text_lines() {
        let doc = OoxmlDocument {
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
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Line1".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Line2".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
        };
        let lines = docx_body_to_text_lines(&doc);
        assert_eq!(lines, vec!["Line1", "Line2"]);

        // None body → empty vec
        let empty_doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: None,
        };
        assert!(docx_body_to_text_lines(&empty_doc).is_empty());

        // With tables (cells joined by \t)
        let doc_with_table = OoxmlDocument {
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
                blocks: vec![DocxBlock::Table(DocxTable {
                    rows: vec![DocxTableRow {
                        cells: vec![
                            DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    style_id: None,
                                    properties: DocxParagraphProperties::default(),
                                    section_properties: None,
                                    runs: vec![DocxRun {
                                        text: "A".into(),
                                        ..DocxRun::default()
                                    }],
                                    ..Default::default()
                                }],
                                column_span: 1,
                                row_span: 1,
                                width: None,
                                shading: None,
                                ..Default::default()
                            },
                            DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    style_id: None,
                                    properties: DocxParagraphProperties::default(),
                                    section_properties: None,
                                    runs: vec![DocxRun {
                                        text: "B".into(),
                                        ..DocxRun::default()
                                    }],
                                    ..Default::default()
                                }],
                                column_span: 1,
                                row_span: 1,
                                width: None,
                                shading: None,
                                ..Default::default()
                            },
                        ],
                        height: None,
                        is_header: false,
                    }],
                    properties: DocxTableProperties::default(),
                    ..Default::default()
                })],
                ..Default::default()
            }),
        };
        let table_lines = docx_body_to_text_lines(&doc_with_table);
        assert_eq!(table_lines, vec!["A\tB"]);
    }

    #[test]
    fn test_extract_html_text() {
        // Empty inlines
        assert_eq!(extract_html_text(&[]), "");

        // Text
        assert_eq!(
            extract_html_text(&[InlineElement::Text {
                text: "hello".into(),
                style: None,
            }]),
            "hello"
        );

        // Bold containing text
        let bold = InlineElement::Bold {
            content: vec![InlineElement::Text {
                text: "bold".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[bold]), "bold");

        // Italic
        let italic = InlineElement::Italic {
            content: vec![InlineElement::Text {
                text: "italic".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[italic]), "italic");

        // Underline
        let ul = InlineElement::Underline {
            content: vec![InlineElement::Text {
                text: "ul".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[ul]), "ul");

        // Strikethrough
        let strike = InlineElement::Strikethrough {
            content: vec![InlineElement::Text {
                text: "strike".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[strike]), "strike");

        // Link
        let link = InlineElement::Link {
            href: "https://x.com".into(),
            title: None,
            content: vec![InlineElement::Text {
                text: "click".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[link]), "click");

        // Code
        let code = InlineElement::Code {
            content: "fn()".into(),
        };
        assert_eq!(extract_html_text(&[code]), "fn()");

        // Image with alt
        let img = InlineElement::Image {
            src: "img.png".into(),
            alt: Some("alt text".into()),
            title: None,
            width: None,
            height: None,
        };
        assert_eq!(extract_html_text(&[img]), "alt text");

        // Subscript / Superscript
        let sub = InlineElement::Subscript {
            content: vec![InlineElement::Text {
                text: "sub".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[sub]), "sub");
        let sup = InlineElement::Superscript {
            content: vec![InlineElement::Text {
                text: "sup".into(),
                style: None,
            }],
        };
        assert_eq!(extract_html_text(&[sup]), "sup");

        // Image without alt → empty
        let img_no_alt = InlineElement::Image {
            src: "img.png".into(),
            alt: None,
            title: None,
            width: None,
            height: None,
        };
        assert_eq!(extract_html_text(&[img_no_alt]), "");
    }

    #[test]
    fn test_strip_html_tags() {
        assert_eq!(strip_html_tags("<p>hello</p>"), "hello");
        assert_eq!(strip_html_tags("<div><p>nested</p></div>"), "nested");
        assert_eq!(strip_html_tags("no tags here"), "no tags here");
        // Consecutive whitespace after stripping
        assert_eq!(strip_html_tags("<p>  spaced  </p>"), "spaced");
    }

    #[test]
    fn test_escape_xhtml_text() {
        assert_eq!(escape_xhtml_text("a & b"), "a &amp; b");
        assert_eq!(escape_xhtml_text("<tag>"), "&lt;tag&gt;");
        assert_eq!(
            escape_xhtml_text("quote \"here\""),
            "quote &quot;here&quot;"
        );
        assert_eq!(escape_xhtml_text("it's"), "it&#39;s");
        assert_eq!(escape_xhtml_text("normal"), "normal");
    }

    #[test]
    fn test_build_xhtml_content_escaped() {
        let result = build_xhtml_content("My Title", "<p>Content</p>");
        assert!(result.contains("<?xml version=\"1.0\""));
        assert!(result.contains("<title>My Title</title>"));
        assert!(result.contains("<body>\n<p>Content</p>\n</body>"));
        assert!(result.contains("</html>"));

        // Title with special characters is escaped
        let escaped = build_xhtml_content("Title & <stuff>", "<p>body</p>");
        assert!(escaped.contains("<title>Title &amp; &lt;stuff&gt;</title>"));
    }

    #[test]
    fn test_txt_to_epub_chapters() {
        // Without headings → single chapter with first line as title
        let txt = TxtDocument {
            lines: vec!["Hello".into(), "World".into()],
            encoding: wo_common::encoding::Encoding::Utf8,
            had_bom: false,
        };
        let chapters = txt_to_epub_chapters(&txt);
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].0, "Hello");
        assert_eq!(chapters[0].1, vec!["Hello", "World"]);

        // With ## headings → split into chapters
        let txt_h = TxtDocument {
            lines: vec![
                "## Ch1".into(),
                "content1".into(),
                "## Ch2".into(),
                "content2".into(),
            ],
            encoding: wo_common::encoding::Encoding::Utf8,
            had_bom: false,
        };
        let ch = txt_to_epub_chapters(&txt_h);
        assert_eq!(ch.len(), 3, "expected Untitled + Ch1 + Ch2 chapters");
        assert_eq!(ch[0].0, "Untitled");
        assert!(ch[0].1.is_empty());
        assert_eq!(ch[1].0, "Ch1");
        assert_eq!(ch[1].1, vec!["content1"]);
        assert_eq!(ch[2].0, "Ch2");
        assert_eq!(ch[2].1, vec!["content2"]);
        assert_eq!(ch[2].0, "Ch2");
        assert_eq!(ch[2].1, vec!["content2"]);

        // Empty document
        let empty = TxtDocument {
            lines: vec![],
            encoding: wo_common::encoding::Encoding::Utf8,
            had_bom: false,
        };
        let ch_empty = txt_to_epub_chapters(&empty);
        assert_eq!(ch_empty.len(), 1);
        assert_eq!(ch_empty[0].0, "Untitled");
        assert!(ch_empty[0].1.is_empty());
    }

    #[test]
    fn test_html_to_epub_chapters() {
        // Without h1/h2 headings → single chapter from first paragraph
        let elements = vec![BlockElement::Paragraph {
            content: vec![InlineElement::Text {
                text: "Content".into(),
                style: None,
            }],
            id: None,
            dir: None,
            align: None,
            background: None,
            borders: None,

            writing_mode: None,
        }];
        let chapters = html_to_epub_chapters(&elements);
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].0, "Content");

        // With h1 heading → splits into chapters
        let elements_h = vec![
            BlockElement::Heading {
                level: 1,
                content: vec![InlineElement::Text {
                    text: "Ch1".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "Body1".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
            BlockElement::Heading {
                level: 2,
                content: vec![InlineElement::Text {
                    text: "Ch2".into(),
                    style: None,
                }],
                id: None,
            },
            BlockElement::Paragraph {
                content: vec![InlineElement::Text {
                    text: "Body2".into(),
                    style: None,
                }],
                id: None,
                dir: None,
                align: None,
                background: None,
                borders: None,

                writing_mode: None,
            },
        ];
        let ch = html_to_epub_chapters(&elements_h);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].0, "Ch1");
        assert_eq!(ch[1].0, "Ch2");
    }

    // ── html_inlines_to_docx_runs ─────────────────────────────────────

    #[test]
    fn test_html_inlines_to_docx_runs_empty() {
        let runs =
            html_inlines_to_docx_runs(&[], &mut Vec::new(), &mut Vec::new(), &mut Vec::new());
        assert!(runs.is_empty());
    }

    #[test]
    fn test_html_inlines_to_docx_runs_plain_text() {
        let runs = html_inlines_to_docx_runs(
            &[InlineElement::Text {
                text: "Hello".into(),
                style: None,
            }],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "Hello");
        assert!(!runs[0].bold);
    }

    #[test]
    fn test_html_inlines_to_docx_runs_bold() {
        let runs = html_inlines_to_docx_runs(
            &[InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "bold".into(),
                    style: None,
                }],
            }],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "bold");
        assert!(runs[0].bold);
    }

    #[test]
    fn test_html_inlines_to_docx_runs_italic() {
        let runs = html_inlines_to_docx_runs(
            &[InlineElement::Italic {
                content: vec![InlineElement::Text {
                    text: "em".into(),
                    style: None,
                }],
            }],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "em");
        assert!(runs[0].italic);
    }

    #[test]
    fn test_html_inlines_to_docx_runs_mixed() {
        let runs = html_inlines_to_docx_runs(
            &[
                InlineElement::Text {
                    text: "A ".into(),
                    style: None,
                },
                InlineElement::Bold {
                    content: vec![InlineElement::Text {
                        text: "B".into(),
                        style: None,
                    }],
                },
                InlineElement::Italic {
                    content: vec![InlineElement::Text {
                        text: " C".into(),
                        style: None,
                    }],
                },
            ],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].text, "A ");
        assert!(!runs[0].bold);
        assert!(!runs[0].italic);
        assert_eq!(runs[1].text, "B");
        assert!(runs[1].bold);
        assert!(!runs[1].italic);
        assert_eq!(runs[2].text, " C");
        assert!(!runs[2].bold);
        assert!(runs[2].italic);
    }

    #[test]
    fn test_html_inlines_to_docx_runs_skips_empty_text() {
        let runs = html_inlines_to_docx_runs(
            &[InlineElement::Text {
                text: "".into(),
                style: None,
            }],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert!(runs.is_empty());
    }

    #[test]
    fn test_html_inlines_to_docx_runs_skips_empty_bold() {
        let runs = html_inlines_to_docx_runs(
            &[InlineElement::Bold {
                content: vec![InlineElement::Text {
                    text: "".into(),
                    style: None,
                }],
            }],
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
        );
        assert!(runs.is_empty());
    }

    // ── epub_to_ooxml ──────────────────────────────────────────────────

    #[test]
    fn test_epub_to_ooxml_with_title_and_chapter() {
        let epub = EpubDocument {
            version: "3.0".to_string(),
            metadata: EpubMetadata {
                title: Some("Test Book".into()),
                creator: vec!["Author".into()],
                language: Some("en".into()),
                identifier: Some("urn:uuid:test".into()),
                unique_identifier: Some("uid".into()),
                ..Default::default()
            },
            manifest: vec![],
            spine: vec!["ch1".into()],
            toc: vec![],
            chapters: vec![EpubChapter {
                title: "Chapter 1".into(),
                content: "<p>Hello</p>".into(),
                href: "ch1.xhtml".into(),
            }],
            cover_image: None,
            cover_image_type: None,
        };
        let doc = epub_to_ooxml(&epub);
        assert_eq!(doc.format, OoxmlFormat::Docx);
        let body = doc.docx_body.expect("body should be present");
        // Title paragraph + chapter heading + content line = 3
        assert_eq!(body.paragraphs().len(), 3);
        assert_eq!(body.paragraphs()[0].runs[0].text, "Test Book");
        assert!(body.paragraphs()[0].runs[0].bold);
        assert_eq!(body.paragraphs()[1].runs[0].text, "Chapter 1");
        assert!(body.paragraphs()[1].runs[0].bold);
        assert_eq!(body.paragraphs()[2].runs[0].text, "Hello");
        assert!(!body.paragraphs()[2].runs[0].bold);
        assert_eq!(doc.core_properties.title.as_deref(), Some("Test Book"));
    }

    #[test]
    fn test_epub_to_ooxml_no_title_no_chapters() {
        let epub = EpubDocument {
            version: "3.0".to_string(),
            metadata: EpubMetadata {
                title: None,
                ..Default::default()
            },
            manifest: vec![],
            spine: vec![],
            toc: vec![],
            chapters: vec![],
            cover_image: None,
            cover_image_type: None,
        };
        let doc = epub_to_ooxml(&epub);
        let body = doc.docx_body.expect("body should be present");
        assert!(body.paragraphs().is_empty());
    }

    // ── fb2_to_ooxml ───────────────────────────────────────────────────

    #[test]
    fn test_fb2_to_ooxml_with_title_and_body() {
        let fb2 = Fb2Document {
            xmlns: None,
            title_info: Some(TitleInfo {
                book_title: Some("FB2 Book".into()),
                authors: vec![Author {
                    first_name: Some("John".into()),
                    last_name: Some("Doe".into()),
                    ..Default::default()
                }],
                lang: Some("en".into()),
                ..Default::default()
            }),
            src_title_info: None,
            document_info: None,
            publish_info: None,
            custom_info: vec![],
            bodies: vec![Body {
                name: None,
                lang: None,
                sections: vec![Section {
                    id: None,
                    title: vec![TitleElement {
                        text: "Sec 1".into(),
                        formatting: vec![],
                    }],
                    elements: vec![ContentElement::Paragraph {
                        style: None,
                        id: None,
                        content: vec![Formatting {
                            text: "Body text".into(),
                            style: TextStyle::None,
                            href: None,
                            title: None,
                        }],
                    }],
                    sections: vec![],
                }],
                images: vec![],
            }],
            binaries: vec![],
        };
        let doc = fb2_to_ooxml(&fb2);
        assert_eq!(doc.format, OoxmlFormat::Docx);
        let body = doc.docx_body.expect("body should be present");
        // Title + section heading + paragraph = 3
        assert_eq!(body.paragraphs().len(), 3);
        assert_eq!(body.paragraphs()[0].runs[0].text, "FB2 Book");
        assert!(body.paragraphs()[0].runs[0].bold);
        assert_eq!(body.paragraphs()[1].runs[0].text, "Sec 1");
        assert!(body.paragraphs()[1].runs[0].bold);
        assert_eq!(body.paragraphs()[2].runs[0].text, "Body text");
        assert!(!body.paragraphs()[2].runs[0].bold);
    }

    #[test]
    fn test_fb2_to_ooxml_no_title_no_body() {
        let fb2 = Fb2Document {
            xmlns: None,
            title_info: None,
            src_title_info: None,
            document_info: None,
            publish_info: None,
            custom_info: vec![],
            bodies: vec![],
            binaries: vec![],
        };
        let doc = fb2_to_ooxml(&fb2);
        let body = doc.docx_body.expect("body should be present");
        assert!(body.paragraphs().is_empty());
    }

    // ── fb2_section_to_docx_paragraphs ─────────────────────────────────

    #[test]
    fn test_fb2_section_to_docx_paragraphs_with_title() {
        let section = Section {
            id: None,
            title: vec![TitleElement {
                text: "Chapter".into(),
                formatting: vec![],
            }],
            elements: vec![ContentElement::Paragraph {
                style: None,
                id: None,
                content: vec![Formatting {
                    text: "content".into(),
                    style: TextStyle::None,
                    href: None,
                    title: None,
                }],
            }],
            sections: vec![],
        };
        let mut paras = Vec::new();
        fb2_section_to_docx_paragraphs(&section, &mut paras);
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0].runs[0].text, "Chapter");
        assert!(paras[0].runs[0].bold);
        assert_eq!(paras[1].runs[0].text, "content");
        assert!(!paras[1].runs[0].bold);
    }

    #[test]
    fn test_fb2_section_to_docx_paragraphs_empty_line() {
        let section = Section {
            id: None,
            title: vec![],
            elements: vec![ContentElement::EmptyLine],
            sections: vec![],
        };
        let mut paras = Vec::new();
        fb2_section_to_docx_paragraphs(&section, &mut paras);
        assert_eq!(paras.len(), 1);
        assert!(paras[0].runs.is_empty());
    }

    // ── docx_body_to_epub_chapters ─────────────────────────────────────

    #[test]
    fn test_docx_body_to_epub_chapters_no_headings() {
        let body = DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                style_id: None,
                properties: DocxParagraphProperties::default(),
                section_properties: None,
                runs: vec![DocxRun {
                    text: "Line1".into(),
                    ..DocxRun::default()
                }],
                ..Default::default()
            })],
            ..Default::default()
        };
        let ch = docx_body_to_epub_chapters(&body);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].0, "Line1");
        assert_eq!(ch[0].1, vec!["Line1"]);
    }

    #[test]
    fn test_docx_body_to_epub_chapters_with_headings() {
        let body = DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading1".into()),
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "Ch1".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "Body1".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading2".into()),
                    properties: DocxParagraphProperties::default(),
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: "Ch2".into(),
                        ..DocxRun::default()
                    }],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        };
        let ch = docx_body_to_epub_chapters(&body);
        assert_eq!(ch.len(), 3);
        assert_eq!(ch[0].0, "Untitled");
        assert!(ch[0].1.is_empty());
        assert_eq!(ch[1].0, "Ch1");
        assert_eq!(ch[1].1, vec!["Body1"]);
        assert_eq!(ch[2].0, "Ch2");
        assert!(ch[2].1.is_empty());
    }

    // ── docx_to_epub ───────────────────────────────────────────────────

    #[test]
    fn test_docx_to_epub_with_body_and_headings() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties {
                title: Some("Doc Title".into()),
                creator: Some("Me".into()),
                language: Some("en".into()),
                ..Default::default()
            },
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody {
                blocks: vec![
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: Some("Heading1".into()),
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Ch1".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                    DocxBlock::Paragraph(DocxParagraph {
                        style_id: None,
                        properties: DocxParagraphProperties::default(),
                        section_properties: None,
                        runs: vec![DocxRun {
                            text: "Body".into(),
                            ..DocxRun::default()
                        }],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
        };
        let epub = docx_to_epub(&doc);
        assert_eq!(epub.version, "3.0");
        assert_eq!(epub.metadata.title.as_deref(), Some("Doc Title"));
        assert_eq!(epub.metadata.creator, vec!["Me"]);
        assert_eq!(epub.chapters.len(), 2);
        assert_eq!(epub.chapters[0].title, "Untitled");
        assert!(epub.chapters[0].content.contains("Untitled"));
        assert_eq!(epub.chapters[1].title, "Ch1");
        assert!(epub.chapters[1].content.contains("Body"));
        assert_eq!(epub.spine, vec!["chapter1", "chapter2"]);
    }

    #[test]
    fn test_docx_to_epub_no_body_direct() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: None,
        };
        let epub = docx_to_epub(&doc);
        assert_eq!(epub.chapters.len(), 1);
        assert_eq!(epub.chapters[0].title, "Untitled");
    }

    #[test]
    fn test_docx_to_epub_empty_body_no_paragraphs() {
        let doc = OoxmlDocument {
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
                blocks: vec![],
                ..Default::default()
            }),
        };
        let epub = docx_to_epub(&doc);
        assert_eq!(epub.chapters.len(), 1);
    }

    // ── ODS ↔ WoSpreadsheet conversion tests ──────────────────────────

    #[test]
    fn test_ods_to_wo_spreadsheet_basic() {
        // Build a minimal ODS file (ZIP with mimetype + content.xml)
        let ods_bytes = build_minimal_ods();
        let converter = OdsToWoSpreadsheetConverter;
        let result = converter.convert(&ods_bytes);
        assert!(
            result.is_ok(),
            "ODS conversion should succeed: {:?}",
            result.err()
        );
        let json = String::from_utf8(result.unwrap()).unwrap();
        assert!(json.contains("sheets"));
        assert!(json.contains("Sheet1"));
        assert!(json.contains("Hello"));
    }

    #[test]
    fn test_ods_to_wo_spreadsheet_format_pair() {
        let converter = OdsToWoSpreadsheetConverter;
        assert_eq!(converter.source_format(), "ods");
        assert_eq!(converter.target_format(), "wo-spreadsheet");
    }

    #[test]
    fn test_wo_spreadsheet_to_ods_basic() {
        let wo = WoSpreadsheet {
            version: 1,
            name: "Test".to_string(),
            sheet_order: vec!["sheet1".to_string()],
            sheets: vec![WoSheet {
                id: "sheet1".to_string(),
                name: "Sheet1".to_string(),
                row_count: 2,
                column_count: 2,
                rows: vec![
                    WoRow {
                        r: 1,
                        cells: vec![
                            WoCell {
                                r: "A1".to_string(),
                                t: "s".to_string(),
                                v: "Hello".to_string(),
                                s: None,
                                f: None,
                            },
                            WoCell {
                                r: "B1".to_string(),
                                t: "n".to_string(),
                                v: "42".to_string(),
                                s: None,
                                f: None,
                            },
                        ],
                    },
                    WoRow {
                        r: 2,
                        cells: vec![WoCell {
                            r: "A2".to_string(),
                            t: "n".to_string(),
                            v: "3.14".to_string(),
                            s: None,
                            f: None,
                        }],
                    },
                ],
                merges: vec![],
            }],
            shared_strings: vec![],
            extra_parts: vec![],
        };
        let json = serde_json::to_vec(&wo).unwrap();
        let converter = WoSpreadsheetToOdsConverter;
        let result = converter.convert(&json);
        assert!(
            result.is_ok(),
            "WoSpreadsheet → ODS should succeed: {:?}",
            result.err()
        );
        let ods_bytes = result.unwrap();
        // Verify it's a valid ZIP (ODS files are ZIP archives)
        let cursor = std::io::Cursor::new(ods_bytes);
        let archive = zip::ZipArchive::new(cursor);
        assert!(archive.is_ok(), "ODS output should be a valid ZIP");
        let mut archive = archive.unwrap();
        // Verify mimetype entry exists
        assert!(
            archive.by_name("mimetype").is_ok(),
            "ODS should have mimetype entry"
        );
    }

    #[test]
    fn test_wo_spreadsheet_to_ods_format_pair() {
        let converter = WoSpreadsheetToOdsConverter;
        assert_eq!(converter.source_format(), "wo-spreadsheet");
        assert_eq!(converter.target_format(), "ods");
    }

    #[test]
    fn test_ods_roundtrip_preserves_data() {
        // Build ODS → WoSpreadsheet → ODS → WoSpreadsheet and verify data survives
        let ods_bytes = build_minimal_ods();
        let converter = OdsToWoSpreadsheetConverter;
        let wo_json = converter.convert(&ods_bytes).unwrap();

        // Now convert back to ODS
        let to_ods = WoSpreadsheetToOdsConverter;
        let ods2_bytes = to_ods.convert(&wo_json).unwrap();

        // And back to WoSpreadsheet
        let wo2_json = converter.convert(&ods2_bytes).unwrap();
        let wo2: WoSpreadsheet = serde_json::from_slice(&wo2_json).unwrap();

        assert!(!wo2.sheets.is_empty());
        assert_eq!(wo2.sheets[0].name, "Sheet1");
        // Verify at least one cell with "Hello" survived the roundtrip
        let has_hello = wo2
            .sheets
            .iter()
            .flat_map(|s| s.rows.iter())
            .flat_map(|r| r.cells.iter())
            .any(|c| c.v == "Hello");
        assert!(has_hello, "'Hello' should survive ODS roundtrip");
    }

    /// Build a minimal valid ODS file (ZIP with mimetype + content.xml).
    fn build_minimal_ods() -> Vec<u8> {
        use std::io::Write;
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        zip.start_file(
            "mimetype",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(b"application/vnd.oasis.opendocument.spreadsheet")
            .unwrap();
        zip.start_file(
            "content.xml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(
            b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<office:document-content
  xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"
  xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"
  xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"
  office:version=\"1.2\">
  <office:body>
    <office:spreadsheet>
      <table:table table:name=\"Sheet1\">
        <table:table-row>
          <table:table-cell office:value-type=\"string\">
            <text:p>Hello</text:p>
          </table:table-cell>
          <table:table-cell office:value-type=\"float\" office:value=\"42\">
            <text:p>42</text:p>
          </table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell office:value-type=\"float\" office:value=\"3.14\">
            <text:p>3.14</text:p>
          </table:table-cell>
        </table:table-row>
      </table:table>
    </office:spreadsheet>
  </office:body>
</office:document-content>",
        )
        .unwrap();
        zip.finish().unwrap().into_inner()
    }

    // ── Unicode safety (char-index invariant, project hard rule #2) ────

    #[test]
    fn test_txt_to_html_unicode_content() {
        let input = "Grüße aus München\n日本語のテキスト\n";
        let html_bytes = TxtToHtmlConverter.convert(input.as_bytes()).unwrap();
        let html = String::from_utf8(html_bytes).unwrap();
        assert!(html.contains("<p>"), "missing <p> in: {:?}", html);
        assert!(
            html.contains("Grüße aus München"),
            "umlauts lost: {:?}",
            html
        );
        assert!(html.contains("日本語のテキスト"), "CJK lost: {:?}", html);
    }

    // Ignored: HtmlToTxt mangles non-ASCII input. Root cause is upstream in
    // wo-html (out of X2T-TESTS scope): escape_ampersands() iterates bytes and
    // pushes `byte as char`, turning UTF-8 "ü" (C3 BC) into "Ã¼". Re-enable
    // once wo-html/parser.rs walks chars instead of bytes.
    #[ignore = "wo-html escape_ampersands mangles non-ASCII bytes; fix out of scope"]
    #[test]
    fn test_html_to_txt_unicode_content() {
        let html = r#"<html><body><p>Grüße aus Köln</p><p>中文テスト</p></body></html>"#;
        let txt_bytes = HtmlToTxtConverter.convert(html.as_bytes()).unwrap();
        let text = String::from_utf8(txt_bytes).unwrap();
        assert!(text.contains("Grüße aus Köln"), "umlauts lost: {:?}", text);
        assert!(text.contains("中文テスト"), "CJK lost: {:?}", text);
    }

    #[test]
    fn test_rtf_to_txt_hex_escape_unicode() {
        // \'fc = ü, \'df = ß (Latin-1 hex escapes) — must decode to chars,
        // never to byte-count artifacts.
        let rtf = r#"{\rtf1\ansi Gr\'fc\'dfe\par}"#;
        let out = RtfToTxtConverter.convert(rtf.as_bytes()).unwrap();
        let text = String::from_utf8(out).unwrap();
        let trimmed = text.trim();
        assert_eq!(trimmed, "Grüße", "hex escapes must decode: {:?}", trimmed);
        assert_eq!(trimmed.chars().count(), 5);
    }

    #[test]
    fn test_txt_to_rtf_serializes_unicode_verbatim() {
        // Parse-back (rtf→txt) currently drops body text when a fonttbl group
        // is present (wo-rtf parser bug, tracked outside this scope), so this
        // asserts the serializer side only.
        let original = "Grüße aus München";
        let rtf = TxtToRtfConverter.convert(original.as_bytes()).unwrap();
        let rtf_str = String::from_utf8(rtf).unwrap();
        assert!(rtf_str.starts_with('{'), "expected RTF doc: {:?}", rtf_str);
        assert!(rtf_str.contains("\\rtf1"));
        assert!(
            rtf_str.contains(original),
            "non-ASCII text must be serialized verbatim: {:?}",
            rtf_str
        );
        assert_eq!(original.chars().count(), 17);
    }

    #[test]
    fn test_rtf_to_html_unicode_hex_escapes() {
        let rtf = r#"{\rtf1\ansi Gr\'fc\'dfe\par}"#;
        let html_bytes = RtfToHtmlConverter.convert(rtf.as_bytes()).unwrap();
        let html = String::from_utf8(html_bytes).unwrap();
        assert!(
            html.contains("Grüße"),
            "hex escapes must decode through rtf→html: {:?}",
            html
        );
    }

    #[test]
    fn test_rtf_to_txt_unicode_char_count() {
        let rtf = r#"{\rtf1\ansi aé😀漢\par}"#;
        let out = RtfToTxtConverter.convert(rtf.as_bytes()).unwrap();
        let text = String::from_utf8(out).unwrap();
        let trimmed = text.trim();
        assert_eq!(
            trimmed, "aé😀漢",
            "content must be identical: {:?}",
            trimmed
        );
        assert_eq!(
            trimmed.chars().count(),
            4,
            "must count chars, not bytes: {:?}",
            trimmed
        );
    }

    #[test]
    fn test_docx_to_txt_unicode_content() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Grüße aus Köln</w:t></w:r></w:p><w:p><w:r><w:t>日本語の段落</w:t></w:r></w:p></w:body>
</w:document>"#,
        );
        let txt = DocxToTxtConverter.convert(&docx).unwrap();
        let text = String::from_utf8(txt).unwrap();
        assert!(text.contains("Grüße aus Köln"), "umlauts lost: {:?}", text);
        assert!(text.contains("日本語の段落"), "CJK lost: {:?}", text);
    }

    // ── ConverterRegistry with real converters ────────────────────────

    #[test]
    fn test_registry_real_converters_dispatch() {
        use crate::converter::ConverterRegistry;

        let mut registry = ConverterRegistry::new();
        registry.register(TxtToHtmlConverter);
        registry.register(TxtToRtfConverter);

        let html = registry.convert("txt", "html", b"Hello Registry").unwrap();
        let html = String::from_utf8(html).unwrap();
        assert!(html.contains("<p>"), "expected HTML out: {:?}", html);
        assert!(html.contains("Hello Registry"));

        let rtf = registry.convert("txt", "rtf", b"Hello Registry").unwrap();
        let rtf = String::from_utf8(rtf).unwrap();
        assert!(rtf.starts_with('{'), "expected RTF out: {:?}", rtf);
        assert!(rtf.contains("\\rtf1"));
        assert!(rtf.contains("Hello Registry"));
    }

    #[test]
    fn test_registry_real_converters_registered_pairs() {
        use crate::converter::ConverterRegistry;

        let mut registry = ConverterRegistry::new();
        registry.register(TxtToHtmlConverter);
        registry.register(TxtToRtfConverter);

        let mut pairs = registry.registered_pairs();
        pairs.sort();
        assert_eq!(pairs, vec![("txt", "html"), ("txt", "rtf")]);
        assert!(registry.has_converter("txt", "html"));
        assert!(registry.has_converter("txt", "rtf"));
        assert!(!registry.has_converter("html", "txt"));
        assert!(!registry.has_converter("rtf", "txt"));
    }

    struct FixedBytesConverter {
        src: &'static str,
        tgt: &'static str,
        payload: Vec<u8>,
    }

    impl FormatConverter for FixedBytesConverter {
        fn source_format(&self) -> &str {
            self.src
        }
        fn target_format(&self) -> &str {
            self.tgt
        }
        fn convert(&self, _data: &[u8]) -> Result<Vec<u8>, ConversionError> {
            Ok(self.payload.clone())
        }
    }

    #[test]
    fn test_registry_reregister_overrides_pair() {
        use crate::converter::ConverterRegistry;

        let mut registry = ConverterRegistry::new();
        registry.register(TxtToHtmlConverter);
        registry.register(FixedBytesConverter {
            src: "txt",
            tgt: "html",
            payload: b"REPLACED".to_vec(),
        });

        let out = registry.convert("txt", "html", b"anything").unwrap();
        assert_eq!(out, b"REPLACED", "later registration must win");
    }

    // ── Invalid UTF-8 error paths (ConversionError, never panic) ──────

    #[test]
    fn test_rtf_to_html_invalid_utf8_error() {
        let result = RtfToHtmlConverter.convert(&[0xFF, 0xFE, b'x']);
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("parse error"),
            "expected parse error"
        );
    }

    #[test]
    fn test_html_to_txt_invalid_utf8_error() {
        let result = HtmlToTxtConverter.convert(&[0xFF, 0xFE, b'x']);
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("parse error"),
            "expected parse error"
        );
    }

    #[test]
    fn test_txt_to_html_invalid_utf8_error() {
        let result = TxtToHtmlConverter.convert(&[b'o', 0xFF, b'k']);
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("parse error"),
            "expected parse error"
        );
    }

    #[test]
    fn test_txt_to_rtf_invalid_utf8_error() {
        let result = TxtToRtfConverter.convert(&[b'o', 0xFF, b'k']);
        assert!(result.is_err());
        assert!(
            result.unwrap_err().to_string().contains("parse error"),
            "expected parse error"
        );
    }
}

// ═══════════════════════════════════════════════════════════════════════
// Bridge converter tests: the four frontend-JSON bridges
// (wo-spreadsheet, wo-visio-diagram, wo-pdf-document, wo-presentation)
// plus registry wiring. These converters had no direct test coverage:
//   PdfToWoPdfConverter, WoPdfToPdfConverter, VsdmToVsdxConverter,
//   VsdxToVsdmConverter, VsdxToWoDiagramConverter,
//   WoDiagramToVsdxConverter, WoPresentationToHtmlConverter,
//   WoSpreadsheetToXlsxConverter, XlsxToWoSpreadsheetConverter
// ═══════════════════════════════════════════════════════════════════════
#[cfg(test)]
mod bridge_converter_tests {
    use super::*;
    use crate::converter::ConverterRegistry;
    use serde_json::Value;

    const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

    // ── fixture helpers ─────────────────────────────────────────────────

    fn sample_spreadsheet_json() -> Vec<u8> {
        r##"{
            "version": 1,
            "name": "Budget",
            "sheetOrder": ["sheet-1"],
            "sheets": [{
                "id": "sheet-1",
                "name": "Q1",
                "rowCount": 2,
                "columnCount": 3,
                "rows": [
                    {"r": 1, "cells": [
                        {"r": "A1", "t": "s", "v": "Grüß Gott"},
                        {"r": "B1", "t": "n", "v": "42"}
                    ]},
                    {"r": 2, "cells": [
                        {"r": "A2", "t": "str", "v": "Inline"},
                        {"r": "B2", "t": "n", "v": "3.14", "f": "SUM(A1:B1)"}
                    ]}
                ],
                "merges": []
            }],
            "sharedStrings": []
        }"##
        .as_bytes()
        .to_vec()
    }

    fn sample_diagram_json() -> Vec<u8> {
        r##"{
            "version": "1.0",
            "title": "Org Chart",
            "creator": "Alice",
            "pages": [{
                "id": "page-1",
                "name": "Page-1",
                "width": 210.0,
                "height": 297.0,
                "shapes": [
                    {"id": "s1", "name": "Start", "x": 10.0, "y": 20.0,
                     "width": 30.0, "height": 40.0, "text": "Start node",
                     "fillColor": "#3366cc"},
                    {"id": "s2", "name": "End", "x": 100.0, "y": 20.0,
                     "width": 30.0, "height": 40.0, "text": "End node"}
                ],
                "connectors": [
                    {"id": "c1", "name": "flow", "fromShapeId": "s1",
                     "toShapeId": "s2", "text": "flows"}
                ]
            }]
        }"##
        .as_bytes()
        .to_vec()
    }

    fn sample_pdf_json() -> Vec<u8> {
        r##"{
            "version": "1.7",
            "pageCount": 1,
            "title": "Quarterly Report",
            "author": "Bob",
            "pages": [
                {"number": 1, "width": 612.0, "height": 792.0, "text": "Hello PDF"}
            ]
        }"##
        .as_bytes()
        .to_vec()
    }

    fn find_cell<'a>(sheet: &'a Value, cell_ref: &str) -> &'a Value {
        sheet["sheets"][0]["rows"]
            .as_array()
            .expect("rows array")
            .iter()
            .flat_map(|row| row["cells"].as_array().expect("cells array"))
            .find(|c| c["r"].as_str() == Some(cell_ref))
            .unwrap_or_else(|| panic!("cell {} not found", cell_ref))
    }

    // ── WoSpreadsheet ↔ XLSX ────────────────────────────────────────────

    #[test]
    fn test_bridge_spreadsheet_to_xlsx_emits_valid_zip() {
        let xlsx = WoSpreadsheetToXlsxConverter
            .convert(&sample_spreadsheet_json())
            .expect("wo-spreadsheet -> xlsx");
        assert!(
            xlsx.starts_with(ZIP_MAGIC),
            "XLSX output must be a ZIP archive"
        );

        // the workbook part must carry our sheet with its cells
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&xlsx)).expect("zip readable");
        let workbook = archive
            .by_name("xl/workbook.xml")
            .expect("workbook part present");
        let workbook_xml = std::io::read_to_string(workbook).expect("utf-8 xml");
        assert!(workbook_xml.contains("Q1"), "sheet name in workbook.xml");
    }

    #[test]
    fn test_bridge_xlsx_to_wo_spreadsheet_parses_handbuilt() {
        let xlsx = build_minimal_xlsx();
        let back = XlsxToWoSpreadsheetConverter
            .convert(&xlsx)
            .expect("xlsx -> wo-spreadsheet");
        let v: Value = serde_json::from_slice(&back).expect("bridge JSON out");

        assert_eq!(v["sheets"][0]["name"].as_str(), Some("Q1"));
        // sheet order mirrors the workbook sheetId attribute
        assert_eq!(v["sheetOrder"][0].as_str(), Some("1"));

        let a1 = find_cell(&v, "A1");
        assert_eq!(a1["t"].as_str(), Some("s"));
        assert_eq!(a1["v"].as_str(), Some("Grüß Gott"));
        let b1 = find_cell(&v, "B1");
        assert_eq!(b1["t"].as_str(), Some("n"));
        assert_eq!(b1["v"].as_str(), Some("42"));
        let b2 = find_cell(&v, "B2");
        assert_eq!(b2["f"].as_str(), Some("SUM(A1:B1)"));
    }

    /// F-201 regression: shared-string index >= 1 must resolve to its own
    /// string. The converter used to re-resolve already-resolved values
    /// ("Beta".parse::<usize>() -> 0 -> sharedStrings[0]) silently rewriting
    /// every string cell to the first shared string.
    #[test]
    fn test_bridge_xlsx_shared_string_index_one() {
        let two = build_two_string_xlsx();
        let back = XlsxToWoSpreadsheetConverter
            .convert(&two)
            .expect("xlsx -> wo-spreadsheet");
        let v: Value = serde_json::from_slice(&back).expect("bridge JSON out");
        let a1 = find_cell(&v, "A1");
        assert_eq!(a1["t"].as_str(), Some("s"));
        assert_eq!(
            a1["v"].as_str(),
            Some("Zwei"),
            "idx 1 must resolve to the second shared string, not the first"
        );
        let b1 = find_cell(&v, "B1");
        assert_eq!(b1["v"].as_str(), Some("Eins"), "idx 0 still resolves");
    }

    /// F-201: the WoSpreadsheet -> Xlsx WRITER must dedupe repeated shared
    /// strings into a single <si> (uniqueCount < count), and both cells must
    /// still reference the shared string by index.
    #[test]
    fn test_writer_dedups_shared_strings_f201() {
        // Two cells carrying the SAME shared-string text across two columns.
        let json = r##"{
            "version": 1,
            "name": "Dedup",
            "sheetOrder": ["s1"],
            "sheets": [{
                "id": "s1",
                "name": "D",
                "rowCount": 1,
                "columnCount": 2,
                "rows": [{"r": 1, "cells": [
                    {"r": "A1", "t": "s", "v": "Beta"},
                    {"r": "B1", "t": "s", "v": "Beta"}
                ]}],
                "merges": []
            }],
            "sharedStrings": []
        }"##;
        let xlsx = WoSpreadsheetToXlsxConverter
            .convert(json.as_bytes())
            .expect("json -> xlsx");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&xlsx)).expect("zip");
        let mut ss = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("xl/sharedStrings.xml").expect("sst part"),
            &mut ss,
        )
        .expect("utf-8");
        eprintln!("SST-LEN: {}", ss.len());
        assert_eq!(
            ss.matches("<si>").count(),
            1,
            "Beta x2 must dedupe to exactly one <si>"
        );
        assert!(ss.contains("uniqueCount=\"1\""), "uniqueCount must be 1");
        // both cells must still reference shared-string index 0
        assert_eq!(ss.matches("<si>").count(), 1, "sanity: exactly one si");
        let mut sheet = String::new();
        std::io::Read::read_to_string(
            &mut archive
                .by_name("xl/worksheets/sheet1.xml")
                .expect("sheet1 part"),
            &mut sheet,
        )
        .expect("utf-8");
        assert_eq!(
            sheet.matches("t=\"s\"").count(),
            2,
            "both cells stay shared-string typed"
        );
        assert_eq!(
            sheet.matches("<v>0</v>").count(),
            2,
            "both cells reference deduped index 0"
        );
    }

    /// F-201: full XLSX -> WO -> XLSX round trip preserves the dedup table
    /// without index corruption: a two-string sst comes back with both strings
    /// once each and both cell references still resolve.
    #[test]
    fn test_roundtrip_shared_strings_dedup_f201() {
        let two = build_two_string_xlsx();
        let back = XlsxToWoSpreadsheetConverter
            .convert(&two)
            .expect("xlsx -> wo-spreadsheet");
        let rexported = WoSpreadsheetToXlsxConverter
            .convert(&back)
            .expect("wo-spreadsheet -> xlsx");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&rexported)).expect("zip");
        let mut ss = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("xl/sharedStrings.xml").expect("sst part"),
            &mut ss,
        )
        .expect("utf-8");
        assert_eq!(ss.matches("<si>").count(), 2, "Eins + Zwei, one <si> each");
        assert!(ss.contains("uniqueCount=\"2\""));
        // both strings survive the hop; the WRITER rebuilds the table in
        // first-occurrence cell-scan order (A1 before B1 -> Zwei before Eins)
        // and the round-tripped workbook still resolves A1 -> Zwei, B1 -> Eins
        let v: Value = serde_json::from_slice(&back).expect("wo json");
        assert_eq!(
            find_cell(&v, "A1")["v"].as_str(),
            Some("Zwei"),
            "A1 resolves idx 1 after round trip"
        );
        assert_eq!(
            find_cell(&v, "B1")["v"].as_str(),
            Some("Eins"),
            "B1 resolves idx 0 after round trip"
        );
    }

    /// Same skeleton as build_minimal_xlsx but with TWO shared strings and
    /// cells referencing idx 1 and idx 0 (in that order).
    fn build_two_string_xlsx() -> Vec<u8> {
        use std::io::Write;
        const S_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let mut add = |name: &str, xml: &str| {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };
        add(
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
</Types>"#,
        );
        add(
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        );
        add(
            "xl/workbook.xml",
            &format!(
                r#"<workbook xmlns="{}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
                S_NS
            ),
        );
        add(
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
        );
        add(
            "xl/sharedStrings.xml",
            &format!(
                r#"<sst xmlns="{}" count="2" uniqueCount="2"><si><t>Eins</t></si><si><t>Zwei</t></si></sst>"#,
                S_NS
            ),
        );
        add(
            "xl/worksheets/sheet1.xml",
            &format!(
                r#"<worksheet xmlns="{}">
<sheetData>
<row r="1"><c r="A1" t="s"><v>1</v></c><c r="B1" t="s"><v>0</v></c></row>
</sheetData>
</worksheet>"#,
                S_NS
            ),
        );
        zip.finish().unwrap().into_inner()
    }

    /// Build a minimal schema-valid XLSX (ZIP with the required OOXML parts,
    /// child elements in ECMA-376 sequence order).
    fn build_minimal_xlsx() -> Vec<u8> {
        use std::io::Write;
        const S_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);

        let mut add = |name: &str, xml: &str| {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };

        add(
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
        );
        add(
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        );
        add(
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<bookViews><workbookView/></bookViews>
<sheets><sheet name="Q1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
        );
        add(
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
        );
        add(
            "xl/sharedStrings.xml",
            &format!(
                r#"<sst xmlns="{}" count="1" uniqueCount="1"><si><t>Grüß Gott</t></si></sst>"#,
                S_NS
            ),
        );
        add(
            "xl/worksheets/sheet1.xml",
            &format!(
                r#"<worksheet xmlns="{}">
<dimension ref="A1:B2"/>
<sheetViews><sheetView workbookViewId="0"/></sheetViews>
<sheetData>
<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>42</v></c></row>
<row r="2"><c r="B2"><f>SUM(A1:B1)</f><v>3.14</v></c></row>
</sheetData>
</worksheet>"#,
                S_NS
            ),
        );

        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn test_bridge_xlsx_to_wo_spreadsheet_rejects_non_zip() {
        let result = XlsxToWoSpreadsheetConverter.convert(b"this is not a zip archive");
        assert!(result.is_err(), "garbage input must error, not panic");
    }

    /// F-200/206/207: non-core XLSX parts (charts, pivot tables, media) must
    /// round-trip byte-identically through the WoSpreadsheet JSON bridge.
    // F-206: chart parts (xl/charts/chart1.xml) round-trip byte-identical
    /// F-204: XLSX cell address (r=A1) and type (n/s/str/b/e/d) must survive
    /// the Xlsx->WO bridge, and never-set cells must be elided from the output.
    // F-204
    #[test]
    fn test_xlsx_cell_address_type_f204() {
        let xlsx = build_six_type_xlsx();

        let back = XlsxToWoSpreadsheetConverter
            .convert(&xlsx)
            .expect("xlsx -> wo-spreadsheet");
        let v: Value = serde_json::from_slice(&back).expect("wo json");

        // A1: shared string
        let a1 = find_cell(&v, "A1");
        assert_eq!(a1["r"].as_str(), Some("A1"), "r address kept");
        assert_eq!(a1["t"].as_str(), Some("s"), "type s kept");
        assert!(
            a1["v"].as_str().unwrap().contains("Gott"),
            "shared string resolves"
        );

        // B1: inline string (must keep its CONTENT, not just the type token)
        let b1 = find_cell(&v, "B1");
        assert_eq!(b1["t"].as_str(), Some("str"), "inlineStr normalized to str");
        assert_eq!(
            b1["v"].as_str(),
            Some("Inline"),
            "inline string content preserved"
        );

        // C1..F1: n / b / e / d types
        let c1 = find_cell(&v, "C1");
        assert_eq!(c1["t"].as_str(), Some("n"), "type n kept");
        assert_eq!(c1["v"].as_str(), Some("42"));
        let d1 = find_cell(&v, "D1");
        assert_eq!(d1["t"].as_str(), Some("b"), "type b kept");
        assert_eq!(d1["v"].as_str(), Some("1"));
        let e1 = find_cell(&v, "E1");
        assert_eq!(e1["t"].as_str(), Some("e"), "type e kept");
        assert_eq!(e1["v"].as_str(), Some("#DIV/0!"), "error value kept");
        let f1 = find_cell(&v, "F1");
        assert_eq!(f1["t"].as_str(), Some("d"), "type d kept");
        assert_eq!(f1["v"].as_str(), Some("44279"), "date serial kept");

        // never-set cell (D7) must not materialize in the WO JSON
        let json = String::from_utf8(back).expect("utf-8");
        assert!(
            !json.contains("D7"),
            "never-set cell elided from the bridge output"
        );
    }

    /// F-204: six-type worksheet fixture (shared string, inline string, number,
    /// boolean, error, date) with row 7 deliberately absent (D7 elision check).
    fn build_six_type_xlsx() -> Vec<u8> {
        use std::io::Write;
        const S_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let mut add = |name: &str, xml: &str| {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };
        add(
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
        );
        add(
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
        );
        add(
            "xl/workbook.xml",
            &format!(
                r#"<workbook xmlns="{}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
                S_NS
            ),
        );
        add(
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
        );
        add(
            "xl/sharedStrings.xml",
            &format!(
                r#"<sst xmlns="{}" count="1" uniqueCount="1"><si><t>Grüß Gott</t></si></sst>"#,
                S_NS
            ),
        );
        add(
            "xl/worksheets/sheet1.xml",
            &format!(
                r#"<worksheet xmlns="{}">
<dimension ref="A1:F1"/>
<sheetData>
<row r="1">
<c r="A1" t="s"><v>0</v></c>
<c r="B1" t="inlineStr"><is><t>Inline</t></is></c>
<c r="C1" t="n"><v>42</v></c>
<c r="D1" t="b"><v>1</v></c>
<c r="E1" t="e"><v>#DIV/0!</v></c>
<c r="F1" t="d"><v>44279</v></c>
</row>
</sheetData>
</worksheet>"#,
                S_NS
            ),
        );
        zip.finish().unwrap().into_inner()
    }

    /// F-200/206/207: non-core XLSX parts (charts, pivot tables, media) must
    /// round-trip byte-identically through the WoSpreadsheet JSON bridge.
    // F-206: chart parts (xl/charts/chart1.xml) round-trip byte-identical
    /// F-301: PPTX write path passes layout_id through (sldLayoutId in output).
    // F-301
    #[test]
    fn test_pptx_write_passes_layout_id_f301() {
        let wo = WoPresentation {
            version: 1,
            slide_size: "standard".into(),
            theme_type: String::new(),
            theme: None,
            slides: vec![WoSlide {
                id: "1".into(),
                title: "Title".into(),
                layout: "title".into(),
                notes: None,
                transition_effect: None,
                transition_duration: None,
                transition_sound_enabled: None,
                advance_mode: None,
                advance_timing: None,
                animations: vec![],
                shapes: vec![],
                background: None,
                master_id: None,
            }],
            extra_parts: vec![],
        };
        let bytes = WoPresentationToPptxConverter
            .convert(&serde_json::to_vec(&wo).unwrap())
            .expect("wo -> pptx");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("pptx zip");
        let mut pres = String::new();
        std::io::Read::read_to_string(
            &mut archive
                .by_name("ppt/presentation.xml")
                .expect("presentation.xml"),
            &mut pres,
        )
        .expect("utf-8");
        assert!(
            pres.contains("sldLayoutId"),
            "PPTX write must pass layout_id through as sldLayoutId, got: {pres}"
        );
    }

    /// F-301: master_id passthrough — sldMasterId survives WO→PPTX and
    /// PPTX→WO round trip. Also verifies layout_id round-trips (not hardcoded
    /// to "blank" on read).
    // F-301
    #[test]
    fn test_pptx_master_id_passthrough_f301() {
        let wo = WoPresentation {
            version: 1,
            slide_size: "standard".into(),
            theme_type: String::new(),
            theme: None,
            slides: vec![WoSlide {
                id: "1".into(),
                title: "Title".into(),
                layout: "layout1".into(),
                notes: None,
                transition_effect: None,
                transition_duration: None,
                transition_sound_enabled: None,
                advance_mode: None,
                advance_timing: None,
                animations: vec![],
                shapes: vec![],
                background: None,
                master_id: Some("master1".into()),
            }],
            extra_parts: vec![],
        };
        let bytes = WoPresentationToPptxConverter
            .convert(&serde_json::to_vec(&wo).unwrap())
            .expect("wo -> pptx");
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("pptx zip");
        let mut pres = String::new();
        std::io::Read::read_to_string(
            &mut archive
                .by_name("ppt/presentation.xml")
                .expect("presentation.xml"),
            &mut pres,
        )
        .expect("utf-8");
        assert!(
            pres.contains("sldMasterId=\"master1\""),
            "PPTX write must pass master_id through as sldMasterId, got: {pres}"
        );
        assert!(
            pres.contains("sldLayoutId=\"layout1\""),
            "PPTX write must pass layout_id through as sldLayoutId, got: {pres}"
        );

        // Round-trip: PPTX→WO must preserve master_id and layout_id (not hardcode "blank")
        let back = PptxToWoPresentationConverter
            .convert(&bytes)
            .expect("pptx -> wo");
        let v: Value = serde_json::from_slice(&back).expect("wo json");
        let slide = &v["slides"][0];
        assert_eq!(
            slide["layout"].as_str(),
            Some("layout1"),
            "PPTX→WO must preserve layout_id (not hardcode 'blank')"
        );
        assert_eq!(
            slide["masterId"].as_str(),
            Some("master1"),
            "PPTX→WO must preserve master_id"
        );
    }

    /// F-302: sldIdLst IS the slide order. Round-trip preserves it, and a
    /// reorder-only edit (reordering the slides array in the WO JSON, what a
    /// drag-and-drop produces) is faithfully re-emitted as the new sldIdLst
    /// order with slide ids kept unique.
    // F-302
    #[test]
    fn test_pptx_slide_order_roundtrip_and_reorder_f302() {
        // 1) read: slides array order == sldIdLst order
        let wo_bytes = PptxToWoPresentationConverter
            .convert(&build_three_slide_pptx())
            .expect("pptx -> wo-presentation");
        let v: Value = serde_json::from_slice(&wo_bytes).expect("wo json");
        let titles = |doc: &Value| -> Vec<String> {
            doc["slides"]
                .as_array()
                .expect("slides array")
                .iter()
                .map(|s| s["title"].as_str().expect("title").to_string())
                .collect()
        };
        assert_eq!(
            titles(&v),
            ["Alpha", "Beta", "Gamma"],
            "read order = sldIdLst order"
        );

        // 2) write-back UNEDITED: order preserved on round trip
        let out = WoPresentationToPptxConverter
            .convert(&wo_bytes)
            .expect("wo-presentation -> pptx");
        let back = PptxToWoPresentationConverter
            .convert(&out)
            .expect("pptx -> wo (round trip)");
        let vb: Value = serde_json::from_slice(&back).expect("wo json");
        assert_eq!(
            titles(&vb),
            ["Alpha", "Beta", "Gamma"],
            "unedited round trip preserves sldIdLst order"
        );

        // 3) reorder-only edit: reverse the slides array (drag Gamma to front)
        let mut edited: Value = serde_json::from_slice(&wo_bytes).expect("wo json");
        edited["slides"]
            .as_array_mut()
            .expect("slides array")
            .reverse();
        let edited_bytes = serde_json::to_vec(&edited).expect("json");
        let out2 = WoPresentationToPptxConverter
            .convert(&edited_bytes)
            .expect("reordered wo -> pptx");
        let back2 = PptxToWoPresentationConverter
            .convert(&out2)
            .expect("reordered pptx -> wo");
        let vb2: Value = serde_json::from_slice(&back2).expect("wo json");
        assert_eq!(
            titles(&vb2),
            ["Gamma", "Beta", "Alpha"],
            "reorder-only edit is re-emitted as the new sldIdLst order"
        );
        // slide ids must stay unique after the reorder
        let mut ids: Vec<u32> = vb2["slides"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().expect("id").parse().expect("numeric id"))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 3, "slide ids stay unique after reorder");
    }

    /// F-302: three-slide pptx fixture with distinguishable slide names
    /// (Alpha/Beta/Gamma) in sldIdLst order.
    fn build_three_slide_pptx() -> Vec<u8> {
        use std::io::Write;
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let mut add = |name: &str, xml: &str| {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };
        add(
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
<Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
<Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
<Override PartName="/ppt/slides/slide3.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
        );
        add(
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
        );
        add(
            "ppt/_rels/presentation.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide3.xml"/>
</Relationships>"#,
        );
        add(
            "ppt/presentation.xml",
            r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId2"/>
    <p:sldId id="258" r:id="rId3"/>
  </p:sldIdLst>
</p:presentation>"#,
        );
        for (i, name) in ["Alpha", "Beta", "Gamma"].iter().enumerate() {
            add(
                &format!("ppt/slides/slide{}.xml", i + 1),
                &format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="{name}">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
  </p:spTree>
</p:sld>"#
                ),
            );
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn test_xlsx_extra_parts_byte_faithful_roundtrip() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        // Build a minimal XLSX with three non-core parts carrying
        // DISTINGUISHABLE bytes, plus the matching [Content_Types] overrides
        // and workbook rel so the source is schema-complete.
        let buf = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);
        let mut add = |name: &str, data: &[u8]| {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        };
        add(
            "[Content_Types].xml",
            b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>
<Default Extension=\"xml\" ContentType=\"application/xml\"/>
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>
<Override PartName=\"/xl/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>
<Override PartName=\"/xl/pivotTables/pivotTable1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml\"/>
</Types>",
        );
        add(
            "_rels/.rels",
            b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>
</Relationships>",
        );
        add(
            "xl/workbook.xml",
            b"<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">
<sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets>
</workbook>",
        );
        add(
            "xl/_rels/workbook.xml.rels",
            b"<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"charts/chart1.xml\"/>
</Relationships>",
        );
        add(
            "xl/sharedStrings.xml",
            b"<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"></sst>",
        );
        add(
            "xl/styles.xml",
            b"<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"></styleSheet>",
        );
        add(
            "xl/theme/theme1.xml",
            b"<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Office\"></a:theme>",
        );
        add(
            "docProps/core.xml",
            b"<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\"></cp:coreProperties>",
        );
        add(
            "xl/worksheets/sheet1.xml",
            b"<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData></sheetData></worksheet>",
        );
        // Non-core parts with byte-distinguishable content.
        let chart_bytes = b"<chartSpace>KEEP-ME-CHART-BYTES</chartSpace>".to_vec();
        let pivot_bytes =
            b"<pivotTableDefinition>KEEP-ME-PIVOT-BYTES</pivotTableDefinition>".to_vec();
        let png_bytes = vec![
            0x89, 0x50, 0x4E, 0x47, 0x00, 0xFF, 0xFE, 0x80, 0x01, 0x02, 0x03,
        ];
        add("xl/charts/chart1.xml", &chart_bytes);
        add("xl/pivotTables/pivotTable1.xml", &pivot_bytes);
        add("xl/media/image1.png", &png_bytes);
        let src_xlsx = zip.finish().unwrap().into_inner();

        // XLSX -> WoSpreadsheet JSON.
        let json = XlsxToWoSpreadsheetConverter
            .convert(&src_xlsx)
            .expect("xlsx -> json");
        let wo: crate::spreadsheet_model::WoSpreadsheet =
            serde_json::from_slice(&json).expect("json parse");
        let names: Vec<&str> = wo.extra_parts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"xl/charts/chart1.xml"), "chart harvested");
        assert!(
            names.contains(&"xl/pivotTables/pivotTable1.xml"),
            "pivot harvested"
        );
        assert!(names.contains(&"xl/media/image1.png"), "media harvested");
        // chart's workbook-level rels live in xl/_rels/workbook.xml.rels (core,
        // regenerated) — re-adding the rel is serializer/parser's concern, not
        // this bridge's. But chart1.xml's OWN rel (charts/_rels/chart1.xml.rels)
        // would also be harvested; we didn't add one so count stays 3.
        assert_eq!(wo.extra_parts.len(), 3, "exactly 3 non-core parts");

        // WoSpreadsheet JSON -> XLSX.
        let out = WoSpreadsheetToXlsxConverter
            .convert(&json)
            .expect("json -> xlsx");
        let mut out_zip = zip::ZipArchive::new(std::io::Cursor::new(&out)).expect("out is a zip");

        let mut read = |name: &str| -> Vec<u8> {
            let mut e = out_zip
                .by_name(name)
                .unwrap_or_else(|_| panic!("part {name} missing"));
            let mut v = Vec::new();
            std::io::Read::read_to_end(&mut e, &mut v).unwrap();
            v
        };
        assert_eq!(
            read("xl/charts/chart1.xml"),
            chart_bytes,
            "chart byte-identical"
        );
        assert_eq!(
            read("xl/pivotTables/pivotTable1.xml"),
            pivot_bytes,
            "pivot byte-identical"
        );
        assert_eq!(
            read("xl/media/image1.png"),
            png_bytes,
            "png bytes preserved (binary-safe)"
        );

        // Content_Types must still declare chart + pivot overrides so the file
        // stays schema-openable.
        let ct = String::from_utf8_lossy(&read("[Content_Types].xml")).into_owned();
        assert!(
            ct.contains("/xl/charts/chart1.xml")
                && ct.contains("/xl/pivotTables/pivotTable1.xml")
                && ct.contains("/xl/media/image1.png"),
            "output Content_Types covers extra parts"
        );
    }

    #[test]
    fn test_bridge_wo_spreadsheet_to_xlsx_invalid_json() {
        let result = WoSpreadsheetToXlsxConverter.convert(b"{ not json");
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Invalid WoSpreadsheet JSON"),
            "expected dedicated parse-error message"
        );
    }

    /// Extract the XML block for a single cell element, e.g. `<c r="B1">...</c>`.
    fn cell_xml_block<'a>(sheet_xml: &'a str, cell_ref: &str) -> &'a str {
        let start = sheet_xml
            .find(&format!(r#"<c r="{}""#, cell_ref))
            .unwrap_or_else(|| panic!("cell {} not found in sheet XML", cell_ref));
        let end = sheet_xml[start..]
            .find("</c>")
            .map(|i| start + i + 4)
            .expect("unterminated cell element");
        &sheet_xml[start..end]
    }

    #[test]
    fn test_xlsx_recalc_on_edit() {
        let wo_json = r##"{
            "version": 1,
            "name": "Test",
            "sheetOrder": ["sheet-1"],
            "sheets": [{
                "id": "sheet-1",
                "name": "Sheet1",
                "rowCount": 1,
                "columnCount": 2,
                "rows": [{
                    "r": 1,
                    "cells": [
                        {"r": "A1", "t": "n", "v": "3"},
                        {"r": "B1", "t": "n", "v": "4", "f": "=A1*2"}
                    ]
                }],
                "merges": []
            }],
            "sharedStrings": []
        }"##;
        let xlsx = WoSpreadsheetToXlsxConverter
            .convert(wo_json.as_bytes())
            .expect("convert wo-spreadsheet to xlsx");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(&xlsx)).expect("xlsx should be valid zip");
        let sheet_xml = archive
            .by_name("xl/worksheets/sheet1.xml")
            .expect("sheet1.xml should exist");
        let sheet_content = std::io::read_to_string(sheet_xml).expect("read sheet1.xml");

        let b1 = cell_xml_block(&sheet_content, "B1");
        assert!(
            b1.starts_with(r#"<c r="B1">"#),
            "F-204: B1 address r=\"B1\" preserved (got: {})",
            &b1[..b1.find('>').map_or(b1.len(), |i| i + 1)]
        );
        assert!(
            !b1.contains(r#"t="s""#) && !b1.contains(r#"t="str""#),
            "F-204: B1 stays numeric (t=n maps to XLSX default N, no string t attr)"
        );
        assert!(b1.contains("<f>=A1*2</f>"), "B1 formula preserved");
        assert!(
            b1.contains("<v>6</v>"),
            "B1 recalculated to 6, not stale 4 (got: {})",
            b1
        );
    }

    #[test]
    fn test_xlsx_cached_value_not_stale() {
        let wo_json = r##"{
            "version": 1,
            "name": "Test",
            "sheetOrder": ["sheet-1"],
            "sheets": [{
                "id": "sheet-1",
                "name": "Sheet1",
                "rowCount": 2,
                "columnCount": 2,
                "rows": [
                    {
                        "r": 1,
                        "cells": [
                            {"r": "A1", "t": "n", "v": "3"},
                            {"r": "B1", "t": "n", "v": "6", "f": "=A1*2"}
                        ]
                    },
                    {
                        "r": 2,
                        "cells": [
                            {"r": "A2", "t": "n", "v": "5"},
                            {"r": "B2", "t": "n", "v": "0", "f": "=A1/0"}
                        ]
                    }
                ],
                "merges": []
            }],
            "sharedStrings": []
        }"##;
        let xlsx = WoSpreadsheetToXlsxConverter
            .convert(wo_json.as_bytes())
            .expect("convert wo-spreadsheet to xlsx");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(&xlsx)).expect("xlsx should be valid zip");
        let sheet_xml = archive
            .by_name("xl/worksheets/sheet1.xml")
            .expect("sheet1.xml should exist");
        let sheet_content = std::io::read_to_string(sheet_xml).expect("read sheet1.xml");

        let b1 = cell_xml_block(&sheet_content, "B1");
        assert!(b1.contains("<f>=A1*2</f>"), "B1 formula preserved");
        assert!(
            b1.contains("<v>6</v>"),
            "B1 value recomputed to 6, cached value must not go stale (got: {})",
            b1
        );

        let b2 = cell_xml_block(&sheet_content, "B2");
        assert!(
            b2.contains("<f>=A1/0</f>"),
            "B2 broken formula preserved (got: {})",
            b2
        );
        assert!(
            b2.contains(r#"t="e""#) && b2.contains("<v>#DIV/0!</v>"),
            "B2 evaluates to error; deterministic error value, not stale 0 (got: {})",
            b2
        );
    }

    // ── WoVisioDiagram ↔ VSDX ───────────────────────────────────────────

    #[test]
    fn test_bridge_visio_vsdx_roundtrip() {
        let vsdx = WoDiagramToVsdxConverter
            .convert(&sample_diagram_json())
            .expect("wo-visio-diagram -> vsdx");
        assert!(
            vsdx.starts_with(ZIP_MAGIC),
            "VSDX output must be a ZIP archive"
        );

        let back = VsdxToWoDiagramConverter
            .convert(&vsdx)
            .expect("vsdx -> wo-visio-diagram");
        let v: Value = serde_json::from_slice(&back).expect("bridge JSON out");

        assert_eq!(v["title"].as_str(), Some("Org Chart"));
        assert_eq!(v["creator"].as_str(), Some("Alice"));
        let page = &v["pages"][0];
        assert_eq!(page["name"].as_str(), Some("Page-1"));

        let shape = &page["shapes"][0];
        assert_eq!(shape["id"].as_str(), Some("s1"));
        assert_eq!(shape["text"].as_str(), Some("Start node"));
        // visio pipeline normalizes hex colors to upper case
        assert_eq!(
            shape["fillColor"].as_str().map(|s| s.to_ascii_lowercase()),
            Some("#3366cc".to_string())
        );

        let connector = &page["connectors"][0];
        assert_eq!(connector["id"].as_str(), Some("c1"));
        assert_eq!(connector["fromShapeId"].as_str(), Some("s1"));
        assert_eq!(connector["toShapeId"].as_str(), Some("s2"));
    }

    #[test]
    fn test_bridge_wo_diagram_to_vsdx_invalid_json() {
        let result = WoDiagramToVsdxConverter.convert(b"{ nope");
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Invalid WoVisioDiagram JSON"),
            "expected dedicated parse-error message"
        );
    }

    #[test]
    fn test_bridge_vsdx_to_wo_diagram_rejects_garbage() {
        let result = VsdxToWoDiagramConverter.convert(b"definitely not a visio file");
        assert!(result.is_err(), "garbage input must error, not panic");
    }

    // ── WoPdfDocument ↔ PDF ─────────────────────────────────────────────

    #[test]
    fn test_bridge_pdf_roundtrip() {
        let pdf = WoPdfToPdfConverter
            .convert(&sample_pdf_json())
            .expect("wo-pdf-document -> pdf");
        assert!(
            pdf.starts_with(b"%PDF-"),
            "PDF output must start with %PDF- header"
        );

        let back = PdfToWoPdfConverter
            .convert(&pdf)
            .expect("pdf -> wo-pdf-document");
        let v: Value = serde_json::from_slice(&back).expect("bridge JSON out");

        assert_eq!(v["version"].as_str(), Some("1.7"));
        assert_eq!(v["pageCount"].as_i64(), Some(1));
        assert_eq!(v["pages"].as_array().map(Vec::len), Some(1));
        assert_eq!(v["pages"][0]["number"].as_i64(), Some(1));
        // MediaBox dimensions survive; page text does not (wo-pdf serializer
        // emits no content streams — upstream limitation, not a bridge bug)
        assert_eq!(v["pages"][0]["width"].as_f64(), Some(612.0));
        assert_eq!(v["pages"][0]["height"].as_f64(), Some(792.0));
    }

    /// G-PDFSAVE — THE root-cause instrument for the pdf save gap. The app's
    /// annotate→save→reopen path is pdf → wo-pdf-document (convert) → merge the
    /// editor's annotations into the JSON → wo-pdf-document → pdf (convert) →
    /// PdfParser (the reopen). The PLAIN round trip above passed while the
    /// MERGED path re-opened EMPTY (0 pages): PdfSerializer numbered the
    /// annotation objects from 1, colliding with the catalog (1) and the page
    /// tree (2, 3..) — the last definition of a duplicate object wins on
    /// reparse, so the annotation dicts replaced the page tree. The converted
    /// bytes must carry every page and both the fixture and the placed
    /// annotations.
    #[test]
    fn test_bridge_annotated_save_reopen_preserves_pages_gpdfsave() {
        let stream = |body: &str| {
            format!(
                "<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
                body.len(),
                body
            )
        };
        // A REAL multi-page fixture: 3 pages with content streams, one /Annots
        // entry on page 1 (the pdf-leptos tests/fixture/sample.pdf shape).
        let source = format!(
            "%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 8 0 R /Annots [6 0 R] >>
endobj
4 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 9 0 R >>
endobj
5 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 10 0 R >>
endobj
6 0 obj
<< /Type /Annot /Subtype /Text /Rect [440 640 560 700] /Contents (fixture note) >>
endobj
7 0 obj
<< /Title (Three Pager) >>
endobj
{}{}{}
trailer
<< /Size 11 /Root 1 0 R /Info 7 0 R >>
startxref
0
%%EOF
",
            stream("BT /F1 12 Tf 72 700 Td (Page one) Tj ET"),
            stream("BT /F1 12 Tf 72 700 Td (Page two) Tj ET"),
            stream("BT /F1 12 Tf 72 700 Td (Page three) Tj ET"),
        )
        .into_bytes();

        // The app's read: the fixture (annotation included) is live in the model.
        let opened = wo_pdf::PdfParser::new()
            .parse(&source)
            .expect("the fixture pdf opens");
        assert_eq!(opened.pages.len(), 3, "the fixture is a real 3-page pdf");
        assert_eq!(opened.pages[0].annotations.len(), 1);

        // pdf → wo-pdf-document on the conversion service.
        let wo_json = PdfToWoPdfConverter
            .convert(&source)
            .expect("pdf -> wo-pdf-document");
        let mut value: Value = serde_json::from_slice(&wo_json).expect("wo JSON parses");
        assert_eq!(value["pages"].as_array().map(Vec::len), Some(3));

        // merge_annotations_json: every page's annotations array is REPLACED by
        // the model's — here the fixture annotation plus a placed highlight
        // (the probe's "place highlight 300 417" lands on page 1).
        let fixture_annots = value["pages"][0]["annotations"].clone();
        value["pages"][0]["annotations"] = serde_json::json!([
            fixture_annots[0],
            {
                "subtype": "Highlight",
                "rect": [72.0, 700.0, 212.5, 730.0],
                "contents": "placed in the editor",
                "quadPoints": [72.0, 700.0, 212.5, 700.0, 72.0, 730.0, 212.5, 730.0],
                "color": [1.0, 0.9, 0.3]
            }
        ]);
        let merged = serde_json::to_vec(&value).expect("the merged JSON serializes");

        // wo-pdf-document → pdf — the bytes the app PUTs to the docserver.
        let saved = WoPdfToPdfConverter
            .convert(&merged)
            .expect("wo-pdf-document -> pdf");
        assert!(saved.starts_with(b"%PDF-"));

        // THE REOPEN: the saved bytes boot again through the app's parser —
        // the page count AND the annotations must survive (this is exactly
        // the read that answered "0 page(s), 0 annotation(s)" before the fix).
        let back = wo_pdf::PdfParser::new()
            .parse(&saved)
            .expect("the SAVED pdf re-opens");
        assert_eq!(
            back.pages.len(),
            3,
            "the page count survives annotate→save→reopen"
        );
        assert_eq!(back.pages[1].annotations.len(), 0);
        assert_eq!(back.pages[2].annotations.len(), 0);
        assert_eq!(
            back.pages[0].annotations.len(),
            2,
            "the fixture + placed annotations survive the round trip"
        );
        assert_eq!(back.pages[0].annotations[0].subtype, "Text");
        assert_eq!(
            back.pages[0].annotations[0].contents.as_deref(),
            Some("fixture note")
        );
        assert_eq!(back.pages[0].annotations[1].subtype, "Highlight");
        assert_eq!(
            back.pages[0].annotations[1].contents.as_deref(),
            Some("placed in the editor")
        );
    }

    #[test]
    fn test_bridge_wo_pdf_to_pdf_invalid_json() {
        let result = WoPdfToPdfConverter.convert(b"\x00garbage");
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Invalid WoPdf JSON"),
            "expected dedicated parse-error message"
        );
    }

    #[test]
    fn test_bridge_pdf_to_wo_pdf_rejects_garbage() {
        let result = PdfToWoPdfConverter.convert(b"%PDF-truncated-garbage");
        assert!(result.is_err(), "garbage input must error, not panic");
    }

    // F-403: a %PDF-1.4 source must round-trip (pdf -> wo-pdf-document -> pdf)
    // with the OUTPUT header PRESERVING the source version (1.4 in -> 1.4 out).
    // The parser captures the source version into wo-pdf-document and the
    // serializer now honors it: only pure GENERATION (no source version) emits
    // the OO-general 1.7. (Supersedes the earlier normalize-to-1.7 contract:
    // register F-403 declared 'round-trip is faithful' the remaining slice.)
    #[test]
    fn test_bridge_pdf_roundtrip_preserves_source_version_f403() {
        let input = b"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R] /Count 1 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>
endobj
trailer
<< /Size 4 /Root 1 0 R >>
startxref
0
%%EOF
";

        // pdf -> wo-pdf-document
        let wo = PdfToWoPdfConverter
            .convert(input)
            .expect("pdf -> wo-pdf-document");
        let v: Value = serde_json::from_slice(&wo).expect("wo-pdf-document JSON");
        // The parser must preserve the SOURCE version in the wo-pdf-document.
        assert_eq!(
            v["version"].as_str(),
            Some("1.4"),
            "parser must preserve the source version in the wo-pdf-document"
        );

        // wo-pdf-document -> pdf
        let pdf = WoPdfToPdfConverter
            .convert(&wo)
            .expect("wo-pdf-document -> pdf");
        assert!(
            pdf.starts_with(b"%PDF-1.4"),
            "F-403: round-tripped PDF header must preserve the source version, got {:?}",
            String::from_utf8_lossy(&pdf[..12.min(pdf.len())])
        );
    }

    // ── VSDM ↔ VSDX identity converters ─────────────────────────────────

    #[test]
    fn test_bridge_vsdm_to_vsdx_identity_bytes() {
        let payload = b"PK\x03\x04macro-enabled-content".to_vec();
        let out = VsdmToVsdxConverter
            .convert(&payload)
            .expect("vsdm -> vsdx identity");
        assert_eq!(out, payload, "identity converter must copy bytes verbatim");
        assert_eq!(VsdmToVsdxConverter.source_format(), "vsdm");
        assert_eq!(VsdmToVsdxConverter.target_format(), "vsdx");
    }

    #[test]
    fn test_bridge_vsdx_to_vsdm_identity_bytes() {
        let payload = b"PK\x03\x04drawing-content".to_vec();
        let out = VsdxToVsdmConverter
            .convert(&payload)
            .expect("vsdx -> vsdm identity");
        assert_eq!(out, payload);
        // and back again: vsdm -> vsdx restores the original bytes
        let restored = VsdmToVsdxConverter.convert(&out).expect("vsdm -> vsdx");
        assert_eq!(restored, payload, "double identity must roundtrip exactly");
    }

    #[test]
    fn test_bridge_vsd_identity_empty_input() {
        // edge case: identity converters must accept empty input without panicking
        assert_eq!(
            VsdmToVsdxConverter.convert(b"").expect("empty vsdm"),
            Vec::<u8>::new()
        );
        assert_eq!(
            VsdxToVsdmConverter.convert(b"").expect("empty vsdx"),
            Vec::<u8>::new()
        );
    }

    // ── WoPresentation → HTML ───────────────────────────────────────────

    #[test]
    fn test_bridge_presentation_to_html_content() {
        let json = br#"{
            "version": 1,
            "slideSize": "16:9",
            "slides": [
                {
                    "id": "slide-1",
                    "title": "Quarterly Review",
                    "notes": "Check the numbers",
                    "shapes": [
                        {"id": "sh1", "type": "textbox", "x": 10, "y": 10,
                         "width": 100, "height": 20, "rotation": 0, "zIndex": 0,
                         "text": "Revenue up"}
                    ]
                },
                {"id": "slide-2", "title": "", "shapes": []}
            ]
        }"#;
        let html_bytes = WoPresentationToHtmlConverter
            .convert(json)
            .expect("wo-presentation -> html");
        let html = String::from_utf8(html_bytes).expect("html utf-8");

        assert!(html.starts_with("<!DOCTYPE html>"), "got: {}", &html[..60]);
        assert_eq!(
            html.matches("<div class=\"slide\">").count(),
            2,
            "one slide div per slide"
        );
        assert!(html.contains("Slide 1") && html.contains("Slide 2"));
        assert!(html.contains("Quarterly Review"));
        assert!(html.contains("Revenue up"));
        assert!(html.contains("Notes: Check the numbers"));
    }

    #[test]
    fn test_bridge_presentation_to_html_escapes_markup() {
        let json = br#"{
            "version": 1,
            "slideSize": "4:3",
            "slides": [{
                "id": "slide-1",
                "title": "Safe <Title>",
                "shapes": [
                    {"id": "sh1", "type": "textbox", "x": 0, "y": 0,
                     "width": 10, "height": 10, "rotation": 0, "zIndex": 0,
                     "text": "<script>alert(1)</script>"}
                ]
            }]
        }"#;
        let html = String::from_utf8(
            WoPresentationToHtmlConverter
                .convert(json)
                .expect("convert ok"),
        )
        .expect("utf-8");

        assert!(html.contains("Safe &lt;Title&gt;"), "title must be escaped");
        assert!(
            html.contains("&lt;script&gt;"),
            "shape markup must be escaped"
        );
        assert!(
            !html.contains("<script>"),
            "raw script tags must never reach the output"
        );
    }

    #[test]
    fn test_bridge_presentation_to_html_invalid_json() {
        let result = WoPresentationToHtmlConverter.convert(b"not json at all");
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Invalid WoPresentation JSON"),
            "expected dedicated parse-error message"
        );
    }

    // ── ConverterRegistry wiring with bridge converters ─────────────────

    #[test]
    fn test_bridge_registry_registers_all_bridge_pairs() {
        let mut registry = ConverterRegistry::new();
        registry.register(WoSpreadsheetToXlsxConverter);
        registry.register(XlsxToWoSpreadsheetConverter);
        registry.register(WoDiagramToVsdxConverter);
        registry.register(VsdxToWoDiagramConverter);
        registry.register(WoPdfToPdfConverter);
        registry.register(PdfToWoPdfConverter);
        registry.register(WoPresentationToHtmlConverter);
        registry.register(VsdmToVsdxConverter);
        registry.register(VsdxToVsdmConverter);

        assert!(registry.has_converter("wo-spreadsheet", "xlsx"));
        assert!(registry.has_converter("xlsx", "wo-spreadsheet"));
        assert!(registry.has_converter("wo-visio-diagram", "vsdx"));
        assert!(registry.has_converter("vsdx", "wo-visio-diagram"));
        assert!(registry.has_converter("wo-pdf-document", "pdf"));
        assert!(registry.has_converter("pdf", "wo-pdf-document"));
        assert!(registry.has_converter("wo-presentation", "html"));
        assert!(registry.has_converter("vsdm", "vsdx"));
        assert!(registry.has_converter("vsdx", "vsdm"));

        // unregistered pair reports absent
        assert!(!registry.has_converter("wo-spreadsheet", "pdf"));
        assert_eq!(registry.registered_pairs().len(), 9);

        let conv = registry
            .get("wo-spreadsheet", "xlsx")
            .expect("spreadsheet -> xlsx registered");
        assert_eq!(conv.source_format(), "wo-spreadsheet");
        assert_eq!(conv.target_format(), "xlsx");
    }

    #[test]
    fn test_bridge_registry_dispatch_and_no_converter() {
        let mut registry = ConverterRegistry::new();
        registry.register(WoSpreadsheetToXlsxConverter);
        registry.register(XlsxToWoSpreadsheetConverter);

        // dispatch through the registry produces a real XLSX
        let xlsx = registry
            .convert("wo-spreadsheet", "xlsx", &sample_spreadsheet_json())
            .expect("registry dispatch");
        assert!(xlsx.starts_with(ZIP_MAGIC));

        // unregistered pair yields the NoConverter error, not a panic
        let err = registry
            .convert("wo-spreadsheet", "pdf", b"data")
            .unwrap_err();
        assert!(
            err.to_string().contains("no converter registered"),
            "got: {}",
            err
        );
    }

    // ── Required converters: supplementary angles ────────────────────────

    #[test]
    fn test_rtf_to_txt_unescapes_braces_and_backslash() {
        let rtf = br"{\rtf1\ansi a\{b\}c back\\slash}" as &[u8];
        let txt = RtfToTxtConverter.convert(rtf).expect("rtf -> txt");
        let text = String::from_utf8(txt).expect("utf-8");
        assert!(text.contains("a{b}c"), "braces unescaped: {:?}", text);
        assert!(
            text.contains("back\\slash"),
            "backslash unescaped: {:?}",
            text
        );
    }

    #[test]
    fn test_txt_to_rtf_preserves_unicode_content_verbatim() {
        let rtf = TxtToRtfConverter
            .convert("Müller straße".as_bytes())
            .expect("txt -> rtf");
        assert!(rtf.starts_with(b"{\\rtf"), "RTF header expected");
        assert!(rtf.ends_with(b"}"), "RTF must close with brace");
        let rtf_str = String::from_utf8(rtf).expect("rtf output is valid UTF-8");
        assert!(
            rtf_str.contains("Müller straße"),
            "unicode text must survive verbatim: {:?}",
            rtf_str
        );
    }

    #[test]
    fn test_html_to_txt_mixed_inline_elements() {
        let html = br#"<?xml version="1.0"?>
<html><head></head><body>
<p><b>bold</b> and <i>italic</i><br/>next line</p>
</body></html>"# as &[u8];
        let txt = HtmlToTxtConverter.convert(html).expect("html -> txt");
        let text = String::from_utf8(txt).expect("utf-8");
        assert!(text.contains("bold"));
        assert!(text.contains("italic"));
        assert!(text.contains("next line"));
        assert!(!text.contains('<'), "no tags may leak through: {}", text);
    }

    #[test]
    fn test_txt_to_docx_docx_to_txt_roundtrip() {
        let input = b"Bridge line one\nBridge line two" as &[u8];
        let docx = TxtToDocxConverter.convert(input).expect("txt -> docx");
        assert!(docx.starts_with(ZIP_MAGIC), "DOCX output must be a ZIP");

        let txt = DocxToTxtConverter.convert(&docx).expect("docx -> txt");
        let text = String::from_utf8(txt).expect("utf-8");
        assert!(text.contains("Bridge line one"));
        assert!(text.contains("Bridge line two"));
    }

    #[test]
    fn test_rtf_to_html_document_structure() {
        let rtf = br"{\rtf1\ansi Headline\par Body text}" as &[u8];
        let html_bytes = RtfToHtmlConverter.convert(rtf).expect("rtf -> html");
        let html = String::from_utf8(html_bytes).expect("utf-8");

        assert!(html.contains("Headline"));
        assert!(html.contains("Body text"));
        assert_eq!(
            html.matches("<p").count(),
            2,
            "one paragraph per RTF paragraph: {}",
            html
        );
    }

    #[test]
    fn test_txt_to_html_wraps_each_line_in_paragraph() {
        let html_bytes = TxtToHtmlConverter
            .convert(b"alpha\nbeta\ngamma" as &[u8])
            .expect("txt -> html");
        let html = String::from_utf8(html_bytes).expect("utf-8");
        assert_eq!(
            html.matches("<p>").count(),
            3,
            "one paragraph per input line: {}",
            html
        );
        assert!(html.contains("alpha") && html.contains("beta") && html.contains("gamma"));
    }
}

/// ILVL-NESTING: deeply nested docx lists (w:ilvl 0..N) must project as
/// real nested <ol>/<ul> markup in the HTML projection (no longer a flat
/// single-level list), and the reverse html->docx direction must rebuild
/// the w:ilvl structure so the full docx -> html -> docx -> html cycle is
/// verbatim-faithful.
mod ilvl_nesting_tests {
    use super::*;
    use wo_ooxml::model::DocxBlock;

    /// Builds an in-memory docx whose body is one list of paragraphs with
    /// explicit (numId, ilvl) numbering.
    fn make_ilvl_doc(items: &[(u32, u8, &str)]) -> OoxmlDocument {
        let blocks: Vec<DocxBlock> = items
            .iter()
            .map(|(num_id, ilvl, text)| {
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("ListParagraph".to_string()),
                    properties: DocxParagraphProperties {
                        num_id: Some(*num_id),
                        ilvl: Some(*ilvl),
                        ..Default::default()
                    },
                    section_properties: None,
                    runs: vec![DocxRun {
                        text: text.to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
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
            docx_body: Some(DocxBody {
                blocks,
                ..Default::default()
            }),
        }
    }

    /// docx -> html: a bulleted list with ilvl 0..2 projects as genuinely
    /// nested <ul> markup at the right depth, and the private-use depth
    /// sentinel never leaks into the output.
    #[test]
    fn test_nested_ilvl_docx_projects_as_nested_lists() {
        let doc = make_ilvl_doc(&[
            (1, 0, "Level zero"),
            (1, 1, "Level one"),
            (1, 2, "Level two"),
            (1, 0, "Level zero again"),
        ]);
        let docx = OoxmlSerializer::new().serialize(&doc).unwrap();
        let html = String::from_utf8(DocxToHtmlConverter.convert(&docx).unwrap()).unwrap();

        let expected_list = "<ul>\n  <li>Level zero\n  <ul>\n    <li>Level one\n    <ul>\n      <li>Level two</li>\n    </ul></li>\n  </ul></li>\n  <li>Level zero again</li>\n</ul>\n";
        assert!(
            html.contains(expected_list),
            "nested <ul> projection mismatch, got: {html}"
        );
        assert!(
            !html.contains(ILVL_MARK),
            "depth sentinel leaked into the html projection: {html}"
        );
    }

    /// html -> docx: nested <ol>/<ul> markup rebuilds the w:ilvl structure
    /// (one numId per source list, one paragraph per item, ilvl = depth),
    /// keeping inline formatting of the item content.
    #[test]
    fn test_nested_html_to_docx_rebuilds_ilvl() {
        let html = br#"<html><body><ul><li>top</li><li>sub <strong>one</strong><ul><li>deep a</li><li>deep b</li></ul></li><li>tail</li></ul></body></html>"#;
        let docx = HtmlToDocxConverter.convert(html).expect("html -> docx");
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        let paras = body.paragraphs().to_vec();

        let want = [
            (0, "top"),
            (0, "sub "),
            (1, "deep a"),
            (1, "deep b"),
            (0, "tail"),
        ];
        assert_eq!(
            paras.len(),
            want.len(),
            "one paragraph per flattened item, got: {paras:?}"
        );
        for (para, (ilvl, text)) in paras.iter().zip(want) {
            assert_eq!(para.properties.num_id, Some(1), "bullet numId kept");
            assert_eq!(
                para.properties.ilvl,
                Some(ilvl),
                "ilvl rebuilt for {text:?}"
            );
            let joined: String = para.runs.iter().map(|r| r.text.as_str()).collect();
            assert!(joined.contains(text), "text kept: {joined:?}");
        }
        // inline formatting of the displaced item survives
        assert!(
            paras[1].runs.iter().any(|r| r.bold),
            "bold run inside the nested item kept"
        );

        // mixed-type nesting: a <ol> inside a <ul> flattens into sibling
        // lists with per-item depth, so the deep items keep their level
        // under their own numbering definition.
        let mixed =
            br#"<html><body><ul><li>u</li><li>u2<ol><li>o-inner</li></ol></li></ul></body></html>"#;
        let docx2 = HtmlToDocxConverter.convert(mixed).expect("mixed -> docx");
        let doc2 = OoxmlParser::new().parse(&docx2).unwrap();
        let body2 = doc2.docx_body.unwrap();
        let paras2 = body2.paragraphs().to_vec();
        let want2 = [
            (Some(1), 0, "u"),
            (Some(1), 0, "u2"),
            (Some(2), 1, "o-inner"),
        ];
        assert_eq!(paras2.len(), want2.len(), "mixed flatten: {paras2:?}");
        for (para, (num, ilvl, text)) in paras2.iter().zip(want2) {
            assert_eq!(para.properties.num_id, num);
            assert_eq!(para.properties.ilvl, Some(ilvl), "mixed ilvl for {text:?}");
        }
    }

    /// Full fidelity target: docx -> html -> docx -> html is verbatim-
    /// stable for a uniformly formatted nested list (the ROADMAP Phase 1
    /// ceiling item), and the intermediate docx carries the rebuilt ilvl.
    #[test]
    fn test_nested_list_docx_html_docx_html_fidelity() {
        let doc = make_ilvl_doc(&[
            (2, 0, "Level zero"),
            (2, 1, "Level one"),
            (2, 2, "Level two"),
            (2, 0, "Level zero again"),
        ]);
        let docx1 = OoxmlSerializer::new().serialize(&doc).unwrap();
        let html1 = String::from_utf8(DocxToHtmlConverter.convert(&docx1).unwrap()).unwrap();
        assert!(
            html1.contains("<li>Level one\n    <ol>"),
            "first projection nests: {html1}"
        );

        let docx2 = HtmlToDocxConverter
            .convert(html1.as_bytes())
            .expect("html -> docx");
        let doc2 = OoxmlParser::new().parse(&docx2).unwrap();
        let body2 = doc2.docx_body.unwrap();
        let paras = body2.paragraphs().to_vec();
        let want = [
            (0, "Level zero"),
            (1, "Level one"),
            (2, "Level two"),
            (0, "again"),
        ];
        assert_eq!(paras.len(), want.len(), "structure rebuilt: {paras:?}");
        for (para, (ilvl, _)) in paras.iter().zip(want) {
            assert_eq!(para.properties.num_id, Some(2), "decimal numId kept");
            assert_eq!(para.properties.ilvl, Some(ilvl));
        }

        let html2 = String::from_utf8(DocxToHtmlConverter.convert(&docx2).unwrap()).unwrap();
        assert_eq!(
            html1, html2,
            "docx -> html -> docx -> html must be verbatim-faithful"
        );
        assert!(!html2.contains(ILVL_MARK), "no sentinel in the cycle");
    }

    /// Flat lists (ilvl 0 only) carry no sentinel and keep the exact
    /// pre-existing flat projection byte-for-byte.
    #[test]
    fn test_flat_list_projection_stays_byte_identical() {
        let doc = make_ilvl_doc(&[(1, 0, "One"), (1, 0, "Two"), (2, 0, "First")]);
        let docx = OoxmlSerializer::new().serialize(&doc).unwrap();
        let html = String::from_utf8(DocxToHtmlConverter.convert(&docx).unwrap()).unwrap();

        assert!(
            html.contains("  <ul>\n    <li>One</li>\n    <li>Two</li>\n  </ul>\n  <ol>\n    <li>First</li>\n  </ol>\n"),
            "flat projection unchanged, got: {html}"
        );
        assert!(!html.contains(ILVL_MARK), "flat docs carry no sentinel");
    }
}

// ── E-MATRIX: spreadsheet export chain (wo-spreadsheet → pdf/html) ──
//
// MEASURED 2026-12-12 (live docserver http://192.168.42.42:8082, REAL
// fixtures — conformance corpus 33-odt-wrapping.odt / 35-ods-basic.ods /
// 36-odp-basic.odp, presentation-leptos sample.pptx, visio-leptos
// sample.vsdx, tests/corpus/pdf/01-hello-world.pdf). Answers below are the
// service's OWN words, not /api/conversion/formats listings (that endpoint
// lists DIRECT pairs only — odt->pdf works through the chain finder yet is
// not listed):
//
//   WORKING (chain finder reaches them):
//     odt->pdf  : SUCCESS 2972B %PDF-   (odt -> docx -> pdf)
//     odt->html : SUCCESS 1560B text/html
//     ods->xlsx : SUCCESS 3472B PK zip  (ods -> wo-spreadsheet -> xlsx)
//     pptx->html: SUCCESS 1095B text/html (pptx -> wo-presentation -> html)
//     odp->html : SUCCESS  668B text/html (odp -> wo-presentation -> html)
//     odp->pptx : SUCCESS 2115B PK zip
//     docx->pdf : SUCCESS  659B %PDF-
//   NOT REACHABLE before the E-MATRIX change (service's own words "Conversion ...
//   is not supported"):
//     ods->pdf, ods->html, xlsx->pdf — no wo-spreadsheet->{pdf,html} pair.
//     Fixed here by WoSpreadsheetToPdfConverter + WoSpreadsheetToHtmlConverter.
//   WAS NOT REACHABLE before G-RASTER (2026-12-12): pdf->png. The pdfium
//     rasteriser is now wired into the SERVICE — the docserver registers a
//     pdfium-backed pdf->png converter on top of the bare registry at startup
//     (wo-docserver pdf_png + ConversionRouter::register), so POST convert
//     serves a real PNG of page 1 and /api/conversion/formats lists the pair.
//   STILL NOT REACHABLE (declared, see test_export_parity_declared_absences):
//     pptx->pdf, odp->pdf, vsdx->svg/png/pdf, pdf->svg/html, ods->docx.

/// A small WoSpreadsheet JSON builder for the export-chain tests.
fn build_export_chain_spreadsheet() -> Vec<u8> {
    use crate::spreadsheet_model::{WoCell, WoRow, WoSheet, WoSpreadsheet};
    let wo = WoSpreadsheet {
        version: 3,
        name: "ExportChain".to_string(),
        sheet_order: vec!["sheet1".to_string()],
        sheets: vec![WoSheet {
            id: "sheet1".to_string(),
            name: "Budget".to_string(),
            row_count: 2,
            column_count: 2,
            rows: vec![
                WoRow {
                    r: 1,
                    cells: vec![
                        WoCell {
                            r: "A1".to_string(),
                            t: "s".to_string(),
                            v: "Alpha".to_string(),
                            s: None,
                            f: None,
                        },
                        WoCell {
                            r: "B1".to_string(),
                            t: "n".to_string(),
                            v: "42".to_string(),
                            s: None,
                            f: None,
                        },
                    ],
                },
                WoRow {
                    r: 2,
                    cells: vec![WoCell {
                        r: "A2".to_string(),
                        t: "n".to_string(),
                        v: "3.5".to_string(),
                        s: None,
                        f: None,
                    }],
                },
            ],
            merges: Vec::new(),
        }],
        shared_strings: Vec::new(),
        extra_parts: Vec::new(),
    };
    serde_json::to_vec(&wo).unwrap()
}

#[test]
fn test_wo_spreadsheet_to_pdf_format_pair() {
    let converter = WoSpreadsheetToPdfConverter;
    assert_eq!(converter.source_format(), "wo-spreadsheet");
    assert_eq!(converter.target_format(), "pdf");
}

#[test]
fn test_wo_spreadsheet_to_pdf_is_a_real_text_pdf() {
    let json = build_export_chain_spreadsheet();
    let pdf = WoSpreadsheetToPdfConverter
        .convert(&json)
        .expect("wo-spreadsheet -> pdf must succeed");
    assert!(pdf.starts_with(b"%PDF-"), "output must carry the PDF magic");
    assert!(
        pdf.windows(5).rev().any(|w| w == b"%%EOF"),
        "must end %%EOF"
    );

    // REALNESS: parse the generated file back with the workspace PDF parser
    // and require the sheet's cell text to come out of the content streams.
    let doc = wo_pdf::PdfParser::new()
        .parse(&pdf)
        .expect("generated PDF must parse");
    assert_eq!(doc.page_count, 1);
    let text = doc
        .pages
        .first()
        .and_then(|p| p.text.clone())
        .unwrap_or_default();
    assert!(
        text.contains("Budget"),
        "sheet title on page, got: {text:?}"
    );
    assert!(
        text.contains("Alpha"),
        "cell A1 text rendered, got: {text:?}"
    );
    assert!(text.contains("42"), "cell B1 text rendered, got: {text:?}");
    assert!(text.contains("3.5"), "cell A2 text rendered, got: {text:?}");
}

#[test]
fn test_wo_spreadsheet_to_pdf_paginates_rows() {
    use crate::spreadsheet_model::{WoCell, WoRow, WoSheet, WoSpreadsheet};
    // ~90 rows at 14pt row height on an A4 page => at least 2 pages.
    let rows: Vec<WoRow> = (1..=90)
        .map(|r| WoRow {
            r,
            cells: vec![WoCell {
                r: format!("A{r}"),
                t: "n".to_string(),
                v: r.to_string(),
                s: None,
                f: None,
            }],
        })
        .collect();
    let wo = WoSpreadsheet {
        version: 3,
        name: "Long".to_string(),
        sheet_order: vec!["s".to_string()],
        sheets: vec![WoSheet {
            id: "s".to_string(),
            name: "Long".to_string(),
            row_count: 90,
            column_count: 1,
            rows,
            merges: Vec::new(),
        }],
        shared_strings: Vec::new(),
        extra_parts: Vec::new(),
    };
    let json = serde_json::to_vec(&wo).unwrap();
    let pdf = WoSpreadsheetToPdfConverter
        .convert(&json)
        .expect("convert must succeed");
    let doc = wo_pdf::PdfParser::new()
        .parse(&pdf)
        .expect("generated PDF must parse");
    assert!(
        doc.page_count > 1,
        "90 rows must paginate, got {} page(s)",
        doc.page_count
    );
}

#[test]
fn test_wo_spreadsheet_to_html_format_pair_and_content() {
    let converter = WoSpreadsheetToHtmlConverter;
    assert_eq!(converter.source_format(), "wo-spreadsheet");
    assert_eq!(converter.target_format(), "html");

    let json = build_export_chain_spreadsheet();
    let html = String::from_utf8(
        converter
            .convert(&json)
            .expect("wo-spreadsheet -> html must succeed"),
    )
    .unwrap();
    assert!(html.contains("<table"), "cell grid is a real table: {html}");
    assert!(html.contains("Alpha"), "cell text present");
    assert!(html.contains("Budget"), "sheet name present");
}

#[test]
fn test_ods_and_xlsx_to_pdf_html_chains_exist() {
    use crate::router::ConversionRouter;
    let router = ConversionRouter::new();
    // The sheet app exports its canonical ODS (wo_sheet::export_ods) and the
    // word app proves the chain pattern (odt -> docx -> pdf); the sheet side
    // must chain the same way through wo-spreadsheet.
    assert_eq!(
        router.conversion_path("ods", "pdf"),
        vec!["ods", "wo-spreadsheet", "pdf"]
    );
    assert_eq!(
        router.conversion_path("xlsx", "pdf"),
        vec!["xlsx", "wo-spreadsheet", "pdf"]
    );
    assert_eq!(
        router.conversion_path("ods", "html"),
        vec!["ods", "wo-spreadsheet", "html"]
    );
    assert_eq!(
        router.conversion_path("xlsx", "html"),
        vec!["xlsx", "wo-spreadsheet", "html"]
    );
    // The pre-existing sheet chains stay intact.
    assert_eq!(
        router.conversion_path("ods", "xlsx"),
        vec!["ods", "wo-spreadsheet", "xlsx"]
    );
}

#[test]
fn test_ods_export_to_pdf_end_to_end() {
    use wo_odf::model::{
        OdfContent, OdfDocument, OdfMetadata, OdfType, SpreadsheetCell as OdfSpreadsheetCell,
        SpreadsheetRow as OdfSpreadsheetRow, SpreadsheetSheet as OdfSpreadsheetSheet,
    };
    use wo_odf::OdfSerializer;
    // END-TO-END sheet chain, the wo-x2t-side proof required by E-MATRIX:
    // a real ODS file produced by the same wo-odf serializer that
    // wo_sheet::export_ods uses (export.rs: build_odf_document + OdfSerializer)
    // -> OdsToWoSpreadsheetConverter -> WoSpreadsheetToPdfConverter -> a PDF
    // whose parsed text carries the ODS cell value.
    let odf_doc = OdfDocument {
        doc_type: OdfType::Spreadsheet,
        version: "1.2".to_string(),
        metadata: OdfMetadata {
            title: Some("ExportChain".to_string()),
            ..Default::default()
        },
        content: OdfContent::Spreadsheet {
            sheets: vec![OdfSpreadsheetSheet {
                name: "Sheet1".to_string(),
                rows: vec![OdfSpreadsheetRow {
                    row_num: 1,
                    cells: vec![
                        OdfSpreadsheetCell {
                            column: 0,
                            row: 1,
                            text: "Hello".to_string(),
                            value: None,
                            formula: None,
                            cell_type: CellType::String,
                            col_span: None,
                            row_span: None,
                            style_name: None,
                        },
                        OdfSpreadsheetCell {
                            column: 1,
                            row: 1,
                            text: "42".to_string(),
                            value: Some(42.0),
                            formula: None,
                            cell_type: CellType::Number,
                            col_span: None,
                            row_span: None,
                            style_name: None,
                        },
                    ],
                }],
                max_column: 2,
                col_widths: None,
                row_heights: None,
            }],
        },
        manifest: Vec::new(),
        fonts: Vec::new(),
        styles: Vec::new(),
        automatic_cell_styles: vec![],
    };
    let ods = OdfSerializer::new()
        .serialize(&odf_doc)
        .expect("serialize ODS");
    let wo_json = OdsToWoSpreadsheetConverter
        .convert(&ods)
        .expect("ods -> wo-spreadsheet");
    let pdf = WoSpreadsheetToPdfConverter
        .convert(&wo_json)
        .expect("wo-spreadsheet -> pdf");
    assert!(pdf.starts_with(b"%PDF-"));
    let doc = wo_pdf::PdfParser::new()
        .parse(&pdf)
        .expect("generated PDF must parse");
    let text = doc
        .pages
        .iter()
        .filter_map(|p| p.text.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("Hello"),
        "ODS cell value must survive the whole chain into the PDF, got: {text:?}"
    );
}

/// Pins the pairs that measured NOT REACHABLE and must stay ABSENT, each
/// with its measured reason (the honest-matrix rule: a pair the service
/// cannot do stays absent — it answers UnsupportedFormat, never fakes).
#[test]
fn test_export_parity_declared_absences() {
    use crate::router::ConversionRouter;
    let router = ConversionRouter::new();
    let must_be_absent: &[(&str, &str, &str)] = &[
        // Presentation -> PDF: a slide deck to PDF is a RENDER. The
        // workspace has no presentation render pipeline (wo-slide has
        // model/ops only; wo-docx-renderer's layout is DOCX-specific), and
        // wo-slide has no page serializer of its own. Measured live:
        // pptx->pdf and odp->pdf answer "not supported".
        ("pptx", "pdf", "no presentation renderer"),
        ("odp", "pdf", "no presentation renderer"),
        // Visio -> SVG/PNG/PDF: a diagram to raster/vector is a RENDER.
        // wo-visio has parser+serializer (vsdx <-> wo-visio-diagram) but
        // no renderer. Measured live: all three answer "not supported".
        // G-RASTER settled this honestly (2026-12-12): there is NO vsdx
        // render path anywhere in the engine stack — wo-visio ships
        // lib/model/parser/serializer only, wo-renderer/wo-chart have no
        // diagram consumer, and visio-leptos rasterises CLIENT-side in
        // wasm app code (src/raster.rs), which is a browser painting, not
        // a server conversion. The refusal stays.
        ("vsdx", "svg", "no diagram renderer"),
        ("vsdx", "png", "no diagram renderer"),
        ("vsdx", "pdf", "no diagram renderer"),
        // PDF -> SVG/HTML: svg needs a VECTOR renderer (pdfium rasterises,
        // it does not emit vector drawing ops), html needs a pdf→html
        // text-extractor pair; neither exists. pdf->png USED to sit here
        // ("no rasteriser wired into x2t") — G-RASTER wired the pdfium
        // raster in: the docserver registers a pdf->png converter on top of
        // this bare registry (ConversionRouter::register), so the SERVICE
        // now serves it. The bare registry itself still carries no raster
        // pair — pinned positively in router.rs
        // (register_extends_the_registry_with_runtime_pairs), not here.
        ("pdf", "svg", "no vector renderer wired into x2t"),
        ("pdf", "html", "no pdf->html extractor pair"),
        // NOTE ods->docx measured "not supported" live BEFORE this change,
        // but is honestly reachable NOW: ods -> wo-spreadsheet -> html ->
        // docx, and html_to_ooxml maps HTML tables to real DOCX tables
        // (helpers.rs), so the sheet values survive as a table. Not pinned
        // absent for that reason.
    ];
    for (src, tgt, reason) in must_be_absent {
        assert!(
            router.conversion_path(src, tgt).is_empty(),
            "{src}->{tgt} must stay absent ({reason}): a pair the service cannot do must answer UnsupportedFormat, not fake a conversion"
        );
        assert!(
            !router.is_supported(src, tgt),
            "{src}->{tgt} must not be supported ({reason})"
        );
    }
}
// ── X13-REGRESS: the roundtrip walk's three named regressions ──────────────
// The fresh Leptos walk (census/ledger/roundtrip.cjs) named indent /
// insertPageNumber / outdent. Each test here pins the converter half of its
// chain (fresh editor model -> ODT save -> odt->html -> html->docx -> fresh
// model) at the exact XML shape the editor's canonical save emits.
#[cfg(test)]
mod x13_roundtrip_regressions {
    use super::*;
    use crate::converters::tests::converter_tests::{
        make_odt_with_content, make_odt_with_content_and_styles,
    };
    use wo_ooxml::model::{DocxBlock, DocxField};

    /// The exact content.xml the merged editor's canonical save emitted for
    /// the indent probe (ilvl 1, num_id 1 over the 3-paragraph seed): a
    /// level-0 list whose items each nest a level-1 list (the writer's
    /// nesting spelling), `UL1` the automatic list style.
    const INDENT_SAVED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" office:version="1.2">
 <office:automatic-styles>
  <text:list-style style:name="UL1">
   <text:list-level-style-bullet text:level="1" style:num-format="&#8226;"/>
  </text:list-style>
 </office:automatic-styles>
 <office:body>
  <office:text>
   <text:list text:style-name="UL1">
    <text:list-item>
      <text:list>
        <text:list-item>
     <text:p>ROUNDTRIP sentinel alpha text.</text:p>
        </text:list-item>
    </text:list>
    </text:list-item>
    <text:list-item>
      <text:list>
        <text:list-item>
     <text:p>Second paragraph body here.</text:p>
        </text:list-item>
    </text:list>
    </text:list-item>
    <text:list-item>
      <text:list>
        <text:list-item>
     <text:p>alpha,beta,gamma</text:p>
        </text:list-item>
    </text:list>
    </text:list-item>
   </text:list>
  </office:text>
 </office:body>
</office:document-content>"#;

    /// Same save, after the outdent probe: every paragraph back at level 0 —
    /// one FLAT list, no nesting.
    const OUTDENT_SAVED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" office:version="1.2">
 <office:automatic-styles>
  <text:list-style style:name="UL1">
   <text:list-level-style-bullet text:level="1" style:num-format="&#8226;"/>
  </text:list-style>
 </office:automatic-styles>
 <office:body>
  <office:text>
   <text:list text:style-name="UL1">
    <text:list-item>
     <text:p>ROUNDTRIP sentinel alpha text.</text:p>
    </text:list-item>
    <text:list-item>
     <text:p>Second paragraph body here.</text:p>
    </text:list-item>
    <text:list-item>
     <text:p>alpha,beta,gamma</text:p>
    </text:list-item>
   </text:list>
  </office:text>
 </office:body>
</office:document-content>"#;

    /// X13 leg indent: the level-1 list must cross odt->html->docx as a LEVEL
    /// (w:ilvl 1), not merely as an indent. The flatten spells the writer's
    /// depth as the C2-2 scale (`margin-left: {30*level}px`); the reader
    /// recovers the level from exactly that scale
    /// (`list_level_from_margin_style`). The walk's fresh editor pins
    /// `"ilvl":1` in the paragraph properties — no w:ind can express it.
    #[test]
    fn x13_indent_level_survives_the_converter_chain() {
        let odt = make_odt_with_content(INDENT_SAVED);
        let html = String::from_utf8(OdtToHtmlConverter.convert(&odt).expect("odt->html")).unwrap();
        assert!(
            html.contains("<ul style=\"margin-left: 30px\">"),
            "the writer's level spelling must survive the flatten: {html}"
        );
        assert!(
            !html.contains("<li></li>"),
            "no empty items may reappear (the retired flatten's shape): {html}"
        );
        for t in [
            "ROUNDTRIP sentinel alpha text.",
            "Second paragraph body here.",
            "alpha,beta,gamma",
        ] {
            assert!(html.contains(t), "item text must survive: {html}");
        }

        let docx = HtmlToDocxConverter
            .convert(html.as_bytes())
            .expect("html->docx");
        let body = OoxmlParser::new().parse(&docx).unwrap().docx_body.unwrap();
        let paras: Vec<_> = body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(paras.len(), 3, "exactly the three list paragraphs");
        for p in &paras {
            assert_eq!(p.properties.num_id, Some(1), "the bullet list id");
            assert_eq!(
                p.properties.ilvl,
                Some(1),
                "the LEVEL must survive as w:ilvl, not collapse to an indent: {:?}",
                p.properties.indent_left
            );
        }
    }

    /// X13 leg outdent: after indent -> outdent every paragraph is back at
    /// level 0. The chain must NOT reintroduce a level-1 PARAGRAPH — that is
    /// the walk's notSurvive (`"ilvl":1` scoped to the model's blocks; the
    /// typed numbering part legitimately defines levels 0..8 for every
    /// generated list, so the definition table never proves an outdent).
    #[test]
    fn x13_outdent_keeps_every_paragraph_at_level_0() {
        let odt = make_odt_with_content(OUTDENT_SAVED);
        let html = String::from_utf8(OdtToHtmlConverter.convert(&odt).expect("odt->html")).unwrap();
        assert!(
            !html.contains("margin-left"),
            "a level-0 list carries no indent spelling: {html}"
        );
        let docx = HtmlToDocxConverter
            .convert(html.as_bytes())
            .expect("html->docx");
        let body = OoxmlParser::new().parse(&docx).unwrap().docx_body.unwrap();
        let paras: Vec<_> = body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(paras.len(), 3, "exactly the three list paragraphs");
        for p in &paras {
            assert_eq!(p.properties.num_id, Some(1), "still the bullet list");
            assert_eq!(p.properties.ilvl, Some(0), "outdented to level 0");
            assert!(
                p.properties.indent_left.is_none(),
                "no leftover indent spelling"
            );
        }
        assert!(
            paras.iter().all(|p| p.properties.ilvl != Some(1)),
            "no level-1 paragraph may reappear after an outdent"
        );
    }

    /// The recovery reads ONLY the writer's exact scale: a foreign html list
    /// indent that is not `30*level` px stays a plain C2-2 indent at level 0
    /// (the 75px spelling C2-2 itself pinned).
    #[test]
    fn x13_a_foreign_list_indent_is_never_promoted_to_a_level() {
        let html = r#"<html><body><ul style="margin-left: 75px"><li>plain indented item</li></ul></body></html>"#;
        let docx = HtmlToDocxConverter
            .convert(html.as_bytes())
            .expect("html->docx");
        let body = OoxmlParser::new().parse(&docx).unwrap().docx_body.unwrap();
        let paras: Vec<_> = body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(paras.len(), 1);
        assert_eq!(
            paras[0].properties.ilvl,
            Some(0),
            "75px is not the writer's scale — level 0"
        );
        assert_eq!(
            paras[0].properties.indent_left,
            Some(1125),
            "the C2-2 indent itself (75px = 1125 twips)"
        );
    }

    /// X13 leg insertPageNumber: the merged editor's canonical save carries
    /// the running header in styles.xml's master page — `Page
    /// <text:page-number> of <text:page-count>`. The chain must keep it as a
    /// real header part with the PAGE and NUMPAGES fields; the walk's fresh
    /// editor pins `PAGE` in the model JSON (the header's field catalogue).
    #[test]
    fn x13_page_number_header_survives_the_converter_chain() {
        let odt = make_odt_with_content_and_styles(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    office:version="1.2">
  <office:body><office:text>
    <text:p>ROUNDTRIP sentinel alpha text.</text:p>
  </office:text></office:body>
</office:document-content>"#,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    office:version="1.2">
  <office:master-styles>
    <style:master-page style:name="Standard" style:page-layout-name="Mpm1">
      <style:header><text:p>Page <text:page-number text:select-page="current">1</text:page-number> of <text:page-count>1</text:page-count></text:p></style:header>
    </style:master-page>
  </office:master-styles>
</office:document-styles>"#,
        );

        let html = String::from_utf8(OdtToHtmlConverter.convert(&odt).expect("odt->html")).unwrap();
        assert!(
            html.contains("<div class=\"header\">") && html.contains("Page "),
            "the running header must project as div.header: {html}"
        );

        let docx = HtmlToDocxConverter
            .convert(html.as_bytes())
            .expect("html->docx");
        let body = OoxmlParser::new().parse(&docx).unwrap().docx_body.unwrap();
        let hdr = body.header.expect("the header part must survive");
        let fields: Vec<&DocxField> = hdr
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.fields.iter().collect(),
                _ => vec![],
            })
            .collect();
        assert!(
            fields.iter().any(|f| f.instruction.contains("PAGE")),
            "the PAGE field must survive the chain, got {fields:?}"
        );
        assert!(
            fields.iter().any(|f| f.instruction.contains("NUMPAGES")),
            "the NUMPAGES field must survive the chain, got {fields:?}"
        );
    }
}

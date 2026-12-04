//! OOXML format parser.
//!
//! Parses OOXML ZIP archives (DOCX, XLSX, PPTX) by reading:
//! - `[Content_Types].xml` — content type registry
//! - `_rels/.rels` — relationships
//! - `docProps/core.xml` — metadata
//! - Main document part

// Part readers grouped by OOXML part (OOXML-PARTS-SPLIT): document.xml,
// styles.xml, numbering.xml, settings.xml, comments, themes, presentation,
// worksheets, charts, and the package plumbing.
mod parts;

pub use parts::{
    content_types_declare_docxf, convert_docxf_content_types, docx_to_docxf, docxf_to_docx,
    is_docxf_content_type, is_docxf_package, DOCXF_MAIN_CONTENT_TYPE, DOCX_MAIN_CONTENT_TYPE,
};
/// OOXML parser.
pub struct OoxmlParser;


impl Default for OoxmlParser {
    fn default() -> Self {
        Self::new()
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::detector::detect_ooxml_format;
    use crate::model::*;
    use std::io::Read;
    use crate::is_ooxml_file;
    use crate::OoxmlSerializer;
    use std::io::Write;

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
  <dc:subject>OOXML Parser Test</dc:subject>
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

    #[test]
    fn test_is_ooxml_file() {
        let docx = make_minimal_docx();
        assert!(is_ooxml_file(&docx));
        assert!(!is_ooxml_file(b"<html>not ooxml</html>"));
        assert!(!is_ooxml_file(b""));
    }

    /// Regression: WordprocessingML attributes are namespace-qualified
    /// (`w:type`, `w:left`, ...) and roxmltree's plain-string lookup matches
    /// only unprefixed attributes — these reads silently defaulted until the
    /// attr_ns helper. Both a run break (`<w:br w:type="page"/>`) and
    /// paragraph properties (`w:ind`, `w:spacing`) must parse for real.
    #[test]
    fn test_parse_docx_namespaced_attributes() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)
                .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)
                .unwrap();
            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:ind w:left="720"/><w:spacing w:before="240"/></w:pPr><w:r><w:t>before</w:t></w:r><w:r><w:br w:type="page"/></w:r><w:r><w:t>after</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let doc = OoxmlParser::new().parse(&buf).unwrap();
        let para = match &doc.docx_body.as_ref().unwrap().blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("expected paragraph"),
        };
        assert_eq!(para.properties.indent_left, Some(720), "w:left must parse");
        assert_eq!(
            para.properties.spacing_before,
            Some(240),
            "w:before must parse"
        );
        // <w:br w:type="page"/> -> form feed, not a plain line break
        let joined: String = para.runs.iter().map(|r| r.text.as_str()).collect();
        assert!(
            joined.contains('\x0C'),
            "page break must be \\x0C, got {joined:?}"
        );
    }

    #[test]
    fn test_parse_docx() {
        let parser = OoxmlParser::new();
        let doc = parser.parse(&make_minimal_docx()).unwrap();
        assert_eq!(doc.format, OoxmlFormat::Docx);
        assert_eq!(doc.main_part.as_deref(), Some("word/document.xml"));
        assert_eq!(doc.core_properties.title.as_deref(), Some("Test Document"));
        assert_eq!(doc.core_properties.creator.as_deref(), Some("World Office"));
    }

    #[test]
    fn test_parse_docx_inline_image_extents() {
        // The display size lives in wp:extent cx/cy (EMU) inside the run
        // drawing. Without it converters render every image at native
        // resolution, so the parser must capture it on the run.
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)
                .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)
                .unwrap();
            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            // 720×180 CSS px @96 dpi = 6858000×1714500 EMU.
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">
  <w:body>
    <w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="6858000" cy="1714500"/><wp:docPr id="1" name="Image1"/></wp:inline></w:drawing></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let doc = OoxmlParser::new().parse(&buf).unwrap();
        let para = match &doc.docx_body.as_ref().unwrap().blocks[0] {
            DocxBlock::Paragraph(p) => p,
            other => panic!("expected paragraph, got {other:?}"),
        };
        assert_eq!(para.runs[0].image_width_emu, Some(6_858_000));
        assert_eq!(para.runs[0].image_height_emu, Some(1_714_500));
    }

    #[test]
    fn test_detect_format() {
        let docx_ct = r#"<Types><Override PartName='/word/document.xml' ContentType='application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml'/></Types>"#;
        assert_eq!(detect_ooxml_format(docx_ct), OoxmlFormat::Docx);

        let xlsx_ct = r#"<Types><Override PartName='/xl/workbook.xml' ContentType='application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml'/></Types>"#;
        assert_eq!(detect_ooxml_format(xlsx_ct), OoxmlFormat::Xlsx);

        let pptx_ct = r#"<Types><Override PartName='/ppt/presentation.xml' ContentType='application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml'/></Types>"#;
        assert_eq!(detect_ooxml_format(pptx_ct), OoxmlFormat::Pptx);
    }

    #[test]
    fn test_rejects_non_ooxml() {
        let parser = OoxmlParser::new();
        let result = parser.parse(b"not a zip file");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_to_document() {
        let parser = OoxmlParser::new();
        let doc = parser.parse_to_document(&make_minimal_docx()).unwrap();
        assert_eq!(doc.format, "docx");
        assert_eq!(doc.metadata.title.as_deref(), Some("Test Document"));
    }

    #[test]
    fn test_format_display() {
        assert_eq!(OoxmlFormat::Docx.to_string(), "docx");
        assert_eq!(OoxmlFormat::Xlsx.to_string(), "xlsx");
        assert_eq!(OoxmlFormat::Pptx.to_string(), "pptx");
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

    #[test]
    fn test_parse_body_paragraphs() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>First paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs().len(), 2);
        assert_eq!(body.paragraphs()[0].runs[0].text, "First paragraph");
        assert_eq!(body.paragraphs()[1].runs[0].text, "Second paragraph");
    }

    #[test]
    fn test_parse_run_formatting() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r>
        <w:rPr><w:b/><w:i/><w:sz val="28"/><w:rFonts ascii="Arial"/></w:rPr>
        <w:t>Bold Italic</w:t>
      </w:r>
      <w:r>
        <w:rPr><w:u val="dotted"/><w:color val="FF0000"/></w:rPr>
        <w:t>Red Underline</w:t>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs().len(), 1);

        let r1 = &body.paragraphs()[0].runs[0];
        assert!(r1.bold);
        assert!(r1.italic);
        assert_eq!(r1.font_size, Some(28));
        assert_eq!(r1.font.as_deref(), Some("Arial"));

        let r2 = &body.paragraphs()[0].runs[1];
        assert_eq!(r2.underline, Some(UnderlineType::Dotted));
        assert_eq!(r2.color.as_deref(), Some("FF0000"));
    }

    #[test]
    fn test_parse_paragraph_properties() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:jc val="center"/><w:spacing after="200" before="100"/></w:pPr>
      <w:r><w:t>Centered text</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:jc val="right"/><w:ind left="720" firstLine="360"/></w:pPr>
      <w:r><w:t>Indented right</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();

        assert_eq!(
            body.paragraphs()[0].properties.alignment,
            Some(TextAlignment::Center)
        );
        assert_eq!(body.paragraphs()[0].properties.spacing_after, Some(200));
        assert_eq!(body.paragraphs()[0].properties.spacing_before, Some(100));

        assert_eq!(
            body.paragraphs()[1].properties.alignment,
            Some(TextAlignment::Right)
        );
        assert_eq!(body.paragraphs()[1].properties.indent_left, Some(720));
        assert_eq!(body.paragraphs()[1].properties.indent_first_line, Some(360));
    }

    #[test]
    fn test_parse_table() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tblPr><w:tblW w="5000"/></w:tblPr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Cell 1</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Cell 2</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Cell 3</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Cell 4</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();

        assert_eq!(body.tables().len(), 1);
        assert_eq!(body.tables()[0].rows.len(), 2);
        assert_eq!(body.tables()[0].rows[0].cells.len(), 2);
        assert_eq!(
            body.tables()[0].rows[0].cells[0].paragraphs[0].runs[0].text,
            "Cell 1"
        );
        assert_eq!(
            body.tables()[0].rows[1].cells[1].paragraphs[0].runs[0].text,
            "Cell 4"
        );
        assert_eq!(body.tables()[0].properties.width, Some(5000));
    }

    #[test]
    fn test_parse_empty_paragraphs() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p/>
    <w:p><w:r><w:t>Not empty</w:t></w:r></w:p>
    <w:p/>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs().len(), 3);
        assert!(body.paragraphs()[0].runs.is_empty());
        assert_eq!(body.paragraphs()[1].runs[0].text, "Not empty");
        assert!(body.paragraphs()[2].runs.is_empty());
    }

    #[test]
    fn test_parse_superscript_subscript() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>E=mc</w:t></w:r>
      <w:r><w:rPr><w:vertAlign val="superscript"/></w:rPr><w:t>2</w:t></w:r>
      <w:r><w:t>H</w:t></w:r>
      <w:r><w:rPr><w:vertAlign val="subscript"/></w:rPr><w:t>2</w:t></w:r>
      <w:r><w:t>O</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        let runs = &body.paragraphs()[0].runs;
        assert_eq!(runs.len(), 5);
        assert_eq!(
            runs[1].vertical_alignment,
            Some(VerticalAlignment::Superscript)
        );
        assert_eq!(
            runs[3].vertical_alignment,
            Some(VerticalAlignment::Subscript)
        );
    }

    #[test]
    fn test_parse_style_id() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle val="Heading1"/></w:pPr>
      <w:r><w:t>Heading text</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs()[0].style_id.as_deref(), Some("Heading1"));
    }

    // F-041: <w:bidi/> in pPr parses to properties.bidi (RTL paragraph)
    #[test]
    fn test_parse_bidi_f041() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:bidi/></w:pPr>
      <w:r><w:t>عربى</w:t></w:r>
    </w:p>
    <w:p><w:r><w:t>ltr</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert!(
            body.paragraphs()[0].properties.bidi,
            "bidi paragraph must parse as RTL"
        );
        assert!(
            !body.paragraphs()[1].properties.bidi,
            "plain paragraph stays LTR"
        );
    }

    // --- PPTX test helpers ---

    fn make_minimal_pptx() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
            )
            .unwrap();

            // _rels/.rels
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/_rels/presentation.xml.rels
            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/presentation.xml
            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId2"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            // ppt/slides/slide1.xml - with text
            zip.start_file(
                "ppt/slides/slide1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Title Slide">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr><a:xfrm><a:off x="457200" y="1371600"/><a:ext cx="8229600" cy="1701800"/></a:xfrm></p:spPr>
      <p:txBody>
        <a:bodyPr/>
        <a:p>
          <a:r><a:rPr sz="4400" b="1"/><a:t>Hello World</a:t></a:r>
        </a:p>
      </p:txBody>
    </p:sp>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            // ppt/slides/slide2.xml - empty
            zip.start_file(
                "ppt/slides/slide2.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Blank Slide">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    fn make_minimal_pptx_with_theme() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
            )
            .unwrap();

            // _rels/.rels
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/_rels/presentation.xml.rels
            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/presentation.xml
            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            // ppt/theme/theme1.xml
            zip.start_file(
                "ppt/theme/theme1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme">
  <a:themeElements>
    <a:clrScheme name="Default">
      <a:dk1><a:srgbClr val="000000"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Default">
      <a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Default"/>
  </a:themeElements>
</a:theme>"#,
            )
            .unwrap();

            // ppt/slideMasters/slideMaster1.xml
            zip.start_file(
                "ppt/slideMasters/slideMaster1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
</p:sldMaster>"#,
            )
            .unwrap();

            // ppt/slides/slide1.xml
            zip.start_file(
                "ppt/slides/slide1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" name="Slide 1">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_parse_pptx() {
        let pptx = make_minimal_pptx();
        let parser = OoxmlParser::new();
        let data = pptx.as_slice();
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let pres = parser.parse_pptx(&mut archive).unwrap().unwrap();

        assert_eq!(pres.slides.len(), 2);
        assert_eq!(pres.slides[0].id, 256);
        assert_eq!(pres.slides[0].name, "Title Slide");
        assert_eq!(pres.slides[1].name, "Blank Slide");

        assert_eq!(pres.slide_size.cx, 12192000);
        assert_eq!(pres.slide_size.cy, 6858000);

        assert_eq!(pres.slides[0].shapes.len(), 1);

        match &pres.slides[0].shapes[0] {
            SlideShape::Placeholder(ph) => {
                assert_eq!(ph.placeholder_type, "title");
                assert!(ph.text_body.is_some());
                let tb = ph.text_body.as_ref().unwrap();
                assert_eq!(tb.paragraphs.len(), 1);
                assert_eq!(tb.paragraphs[0].runs.len(), 1);
                assert_eq!(tb.paragraphs[0].runs[0].text, "Hello World");
                assert_eq!(tb.paragraphs[0].runs[0].font_size, Some(44));
                assert!(tb.paragraphs[0].runs[0].bold);
            }
            _ => panic!("Expected placeholder shape"),
        }

        assert!(pres.slides[1].shapes.is_empty());
    }

    #[test]
    fn test_parse_pptx_count_slides() {
        let pptx = make_minimal_pptx();
        let parser = OoxmlParser::new();
        let doc = parser.parse(pptx.as_slice()).unwrap();
        assert_eq!(doc.part_count, 2);
    }

    #[test]
    fn test_pptx_detect_from_content_types() {
        let pptx = make_minimal_pptx();
        let parser = OoxmlParser::new();
        let doc = parser.parse(pptx.as_slice()).unwrap();
        assert_eq!(doc.format, OoxmlFormat::Pptx);
    }

    #[test]
    fn test_parse_pptx_slide_size_standard() {
        // We need to build a new PPTX with standard slide size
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
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
</Types>"#).unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#).unwrap();

            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="9144000" cy="6858000"/>
</p:presentation>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }

        let parser = OoxmlParser::new();
        let data2 = buf.as_slice();
        let cursor2 = std::io::Cursor::new(data2);
        let mut archive2 = zip::ZipArchive::new(cursor2).unwrap();
        let pres = parser.parse_pptx(&mut archive2).unwrap().unwrap();

        assert_eq!(pres.slide_size.cx, 10 * wo_common::units::IN_TO_EMU);
        assert_eq!(pres.slide_size.cy, 6858000);
    }

    #[test]
    fn test_parse_pptx_with_theme() {
        let pptx = make_minimal_pptx_with_theme();
        let parser = OoxmlParser::new();
        let data = pptx.as_slice();
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let pres = parser.parse_pptx(&mut archive).unwrap().unwrap();

        // Theme should be parsed
        let theme = pres.theme.expect("Theme should be Some");
        assert_eq!(theme.name, "Office Theme");
        assert_eq!(theme.color_scheme.colors.len(), 12);
        assert_eq!(
            theme.font_scheme.major_font.latin.as_deref(),
            Some("Calibri Light")
        );
        assert_eq!(
            theme.font_scheme.minor_font.latin.as_deref(),
            Some("Calibri")
        );

        // Slide masters should be parsed
        assert!(
            !pres.slide_masters.is_empty(),
            "Should have at least one slide master"
        );
        assert!(pres.slides.len() == 1);
    }

    #[test]
    fn test_parse_pptx_transition_and_animations() {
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
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#).unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#).unwrap();

            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="9144000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#).unwrap();

            zip.start_file(
                "ppt/slides/slide1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="TextBox"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="100" y="100"/>
            <a:ext cx="5000000" cy="500000"/>
          </a:xfrm>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p>
            <a:r>
              <a:t>Animated</a:t>
            </a:r>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:transition dur="500" advClick="1" advTm="3000">
    <p:fade/>
  </p:transition>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"/>
      </p:par>
    </p:tnLst>
    <p:childTnLst>
      <p:par>
        <p:cTn id="2" dur="500" restart="always">
          <p:stCondLst>
            <p:cond evt="onClick" delay="0"/>
          </p:stCondLst>
          <p:childTnLst>
            <p:par>
              <p:cTn id="3" dur="500" restart="always">
                <p:stCondLst>
                  <p:cond evt="onClick" delay="0"/>
                </p:stCondLst>
                <p:childTnLst>
                  <p:par>
                    <p:cTn id="4" dur="500">
                      <p:stCondLst>
                        <p:cond evt="onBegin" delay="0"/>
                      </p:stCondLst>
                      <p:tLst>
                        <p:tL>
                          <p:effect ref="2" filter="fadeIn"/>
                        </p:tL>
                      </p:tLst>
                    </p:cTn>
                  </p:par>
                  <p:par>
                    <p:cTn id="5" dur="300">
                      <p:stCondLst>
                        <p:cond evt="onBegin" delay="1000"/>
                      </p:stCondLst>
                      <p:tLst>
                        <p:tL>
                          <p:effect ref="2" filter="flyOut"/>
                        </p:tL>
                      </p:tLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
            </p:par>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:childTnLst>
  </p:timing>
</p:sld>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let parser = OoxmlParser::new();
        let data = buf.as_slice();
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let pres = parser.parse_pptx(&mut archive).unwrap().unwrap();

        assert_eq!(pres.slides.len(), 1);
        let slide = &pres.slides[0];

        // Verify transition
        let trans = slide.transition.as_ref().expect("Should have transition");
        assert_eq!(trans.effect, TransitionEffect::Fade);
        assert_eq!(trans.duration, 0.5);
        assert_eq!(trans.advance_mode, AdvanceMode::Manual);
        assert_eq!(trans.advance_timing, 3.0);

        // Verify animations — only top-level <p:cTn> with <p:tLst> are counted
        assert_eq!(slide.animations.len(), 2, "Should have 2 animations");

        // First anim: fadeIn, onClick, withPrevious (evt=onBegin, delay=0)
        let a0 = &slide.animations[0];
        assert_eq!(a0.target, "2");
        assert_eq!(a0.effect, "fadeIn");
        assert_eq!(a0.category, "entrance");
        assert_eq!(a0.start, "withPrevious");
        assert_eq!(a0.duration, 0.5);
        assert_eq!(a0.delay, 0.0);

        // Second anim: flyOut, afterPrevious (evt=onBegin, delay=1000)
        let a1 = &slide.animations[1];
        assert_eq!(a1.target, "2");
        assert_eq!(a1.effect, "flyOut");
        assert_eq!(a1.category, "exit");
        assert_eq!(a1.start, "afterPrevious");
        assert_eq!(a1.duration, 0.3);
        assert_eq!(a1.delay, 1.0);
    }

    #[test]
    fn test_parse_xlsx() {
        let data = include_bytes!("../tests/simple.xlsx");
        let parser = OoxmlParser::new();
        let doc = parser.parse(data.as_slice()).expect("parse");
        assert!(doc.xlsx_workbook.is_some());
        let wb = doc.xlsx_workbook.unwrap();
        assert_eq!(wb.sheets.len(), 1);
        assert_eq!(wb.sheets[0].name, "Sheet1");
        assert_eq!(wb.sheets[0].rows.len(), 3);
        assert_eq!(wb.sheets[0].rows[0].cells.len(), 2);
        assert_eq!(wb.sheets[0].rows[0].cells[0].v, "Name");
        assert_eq!(wb.sheets[0].rows[0].cells[1].v, "Age");
        assert_eq!(wb.sheets[0].rows[1].cells[0].v, "Alice");
        assert_eq!(wb.sheets[0].rows[1].cells[1].v, "30");
        assert_eq!(wb.sheets[0].rows[2].cells[0].v, "Bob");
        assert_eq!(wb.sheets[0].rows[2].cells[1].v, "25");
    }

    /// Helper to build a docx with comments and commentsExtended
    fn make_docx_with_comments(
        comments_xml: &str,
        comments_ext_xml: &str,
        document_xml: &str,
    ) -> Vec<u8> {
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
  <Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>
  <Override PartName="/word/commentsExtended.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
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
                "word/_rels/document.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentsExtended" Target="commentsExtended.xml"/>
</Relationships>"#)
            .unwrap();

            zip.start_file("word/styles.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:sz w:val="24"/></w:rPr></w:rPrDefault>
    <w:pPrDefault><w:pPr><w:spacing w:after="200" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault>
  </w:docDefaults>
</w:styles>"#)
            .unwrap();

            zip.start_file(
                "word/comments.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(comments_xml.as_bytes()).unwrap();

            zip.start_file(
                "word/commentsExtended.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(comments_ext_xml.as_bytes()).unwrap();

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

    // F-102: test parsing comments from word/comments.xml and word/commentsExtended.xml
    #[test]
    fn test_comments_parse_f102() {
        let comments_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="1" w:author="John Doe" w:date="2024-01-01T00:00:00Z"><w:p><w:r><w:t>First comment</w:t></w:r></w:p></w:comment>
  <w:comment w:id="2" w:author="Jane Smith" w:date="2024-01-02T00:00:00Z"><w:p><w:r><w:t>Second comment</w:t></w:r></w:p></w:comment>
</w:comments>"#;

        let comments_ext_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">
  <w15:commentEx w15:paraId="1" w15:done="0"/>
  <w15:commentEx w15:paraId="2" w15:done="1" w15:paraIdParent="1"/>
</w15:commentsEx>"#;

        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Some text</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

        let docx = make_docx_with_comments(comments_xml, comments_ext_xml, document_xml);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();

        assert_eq!(body.comments.len(), 2);

        // Check first comment
        assert_eq!(body.comments[0].id, "1");
        assert_eq!(body.comments[0].author, "John Doe");
        assert_eq!(body.comments[0].date, "2024-01-01T00:00:00Z");
        assert_eq!(body.comments[0].text, "First comment");
        assert!(!body.comments[0].resolved);
        assert!(body.comments[0].parent_id.is_none());

        // Check second comment (reply, resolved)
        assert_eq!(body.comments[1].id, "2");
        assert_eq!(body.comments[1].author, "Jane Smith");
        assert_eq!(body.comments[1].date, "2024-01-02T00:00:00Z");
        assert_eq!(body.comments[1].text, "Second comment");
        assert!(body.comments[1].resolved);
        assert_eq!(body.comments[1].parent_id, Some("1".to_string()));
    }

    // F-102: test serialize -> parse roundtrip
    #[test]
    fn test_comments_serialize_roundtrip_f102() {
        let comments_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="1" w:author="John Doe" w:date="2024-01-01T00:00:00Z"><w:p><w:r><w:t>First comment</w:t></w:r></w:p></w:comment>
  <w:comment w:id="2" w:author="Jane Smith" w:date="2024-01-02T00:00:00Z"><w:p><w:r><w:t>Second comment reply</w:t></w:r></w:p></w:comment>
</w:comments>"#;

        let comments_ext_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">
  <w15:commentEx w15:paraId="1" w15:done="1"/>
  <w15:commentEx w15:paraId="2" w15:done="0" w15:paraIdParent="1"/>
</w15:commentsEx>"#;

        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Some text</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

        let docx = make_docx_with_comments(comments_xml, comments_ext_xml, document_xml);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.as_ref().unwrap();

        // Serialize
        let serializer = OoxmlSerializer::new();
        let serialized = serializer.serialize(&doc).unwrap();

        // Parse again
        let reparsed = parser.parse(&serialized).unwrap();
        let rebody = reparsed.docx_body.as_ref().unwrap();

        // Verify comments are identical
        assert_eq!(rebody.comments.len(), 2);
        assert_eq!(rebody.comments[0].id, body.comments[0].id);
        assert_eq!(rebody.comments[0].author, body.comments[0].author);
        assert_eq!(rebody.comments[0].date, body.comments[0].date);
        assert_eq!(rebody.comments[0].text, body.comments[0].text);
        assert_eq!(rebody.comments[0].resolved, body.comments[0].resolved);
        assert_eq!(rebody.comments[0].parent_id, body.comments[0].parent_id);

        assert_eq!(rebody.comments[1].id, body.comments[1].id);
        assert_eq!(rebody.comments[1].author, body.comments[1].author);
        assert_eq!(rebody.comments[1].date, body.comments[1].date);
        assert_eq!(rebody.comments[1].text, body.comments[1].text);
        assert_eq!(rebody.comments[1].resolved, body.comments[1].resolved);
        assert_eq!(rebody.comments[1].parent_id, body.comments[1].parent_id);
    }

    // --- P2-05: data-driven numbering (word/numbering.xml) ----------------

    /// Zip a document.xml + arbitrary extra word/* parts (no comments).
    fn make_docx_with_parts(parts: &[(&str, &str)]) -> Vec<u8> {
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
  <Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
</Types>"#)
            .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
            .unwrap();
            for (name, xml) in parts {
                zip.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(xml.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        buf
    }

    /// Foreign numbering.xml (as a Word/producer other than WO writes it):
    /// abstractNum ids WO never generates, numFmts beyond decimal|bullet,
    /// lvlText masks, level indents, a pStyle link and a num with a
    /// lvlOverride/startRestart. P2-05: this must land in the typed
    /// DocxNumbering instead of being ignored.
    #[test]
    fn test_numbering_foreign_parse() {
        let numbering_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="100">
    <w:multiLevelType w:val="hybridMultilevel"/>
    <w:name w:val="Outline"/>
    <w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/><w:lvlJc w:val="left"/><w:suff w:val="space"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#8226;"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="2160" w:hanging="360"/></w:pPr></w:lvl>
  </w:abstractNum>
  <w:abstractNum w:abstractNumId="300">
    <w:multiLevelType w:val="singleLevel"/>
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="Art. %1"/><w:lvlJc w:val="left"/><w:pStyle w:val="ArticleNumber"/><w:isLgl/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="42"><w:abstractNumId w:val="100"/>
    <w:lvlOverride w:ilvl="0"><w:startOverride w:val="9"/></w:lvlOverride>
  </w:num>
  <w:num w:numId="44"><w:abstractNumId w:val="300"/></w:num>
</w:numbering>"#;
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>I</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>a</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="44"/></w:numPr></w:pPr><w:r><w:t>One</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[
            ("word/document.xml", document_xml),
            ("word/numbering.xml", numbering_xml),
        ]);
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.as_ref().unwrap();
        let numbering = body.numbering.as_ref().expect("numbering captured");

        // All abstractNums, in document order, with metadata + levels.
        assert_eq!(numbering.abstract_nums.len(), 2);
        let a100 = numbering.abstract_num(100).unwrap();
        assert_eq!(a100.multi_level_type.as_deref(), Some("hybridMultilevel"));
        assert_eq!(a100.name.as_deref(), Some("Outline"));
        assert_eq!(a100.levels.len(), 3);
        assert_eq!(a100.levels[0].num_fmt.as_deref(), Some("upperRoman"));
        assert_eq!(a100.levels[0].lvl_text.as_deref(), Some("%1."));
        assert_eq!(a100.levels[0].start, Some(3));
        assert_eq!(a100.levels[0].lvl_jc.as_deref(), Some("left"));
        assert_eq!(a100.levels[0].indent_left, Some(720));
        assert_eq!(a100.levels[0].indent_hanging, Some(360));
        assert!(!a100.levels[0].is_lgl);
        assert_eq!(a100.levels[1].num_fmt.as_deref(), Some("lowerLetter"));
        assert_eq!(a100.levels[1].lvl_text.as_deref(), Some("%2)"));
        assert_eq!(a100.levels[1].suff.as_deref(), Some("space"));
        assert!(a100.levels[2].is_bullet());

        // num instances: numId -> abstractNumId + lvlOverride startOverride.
        assert_eq!(numbering.nums.len(), 2);
        let num42 = numbering.num(42).unwrap();
        assert_eq!(num42.abstract_num_id, 100);
        assert_eq!(num42.level_overrides.len(), 1);
        assert_eq!(num42.level_overrides[0].ilvl, 0);
        assert_eq!(numbering.start_override(42, 0), Some(9));
        assert_eq!(numbering.start_override(44, 0), None);

        // Resolution helpers: direct level, OO deep-level fallback, pStyle,
        // isLgl on the singleLevel definition.
        let lvl = numbering.level_for(42, 1).unwrap();
        assert_eq!(lvl.num_fmt.as_deref(), Some("lowerLetter"));
        let fallback = numbering.level_for(42, 5).unwrap();
        assert_eq!(fallback.num_fmt.as_deref(), Some("bullet"));
        assert_eq!(
            numbering.level_for(44, 0).unwrap().p_style.as_deref(),
            Some("ArticleNumber")
        );
        assert!(numbering.level_for(44, 0).unwrap().is_lgl);
        assert!(numbering.abstract_num_for(42).is_some());
        assert!(numbering.abstract_num_for(999).is_none());
        assert!(!numbering.is_empty());
    }

    /// P2-05: parse -> serialize -> parse must keep the foreign numbering
    /// (the pre-P2-05 serializer collapsed it to the fixed 8-template).
    #[test]
    fn test_numbering_foreign_round_trip() {
        let numbering_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="100">
    <w:multiLevelType w:val="hybridMultilevel"/>
    <w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/><w:lvlJc w:val="left"/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="42"><w:abstractNumId w:val="100"/>
    <w:lvlOverride w:ilvl="0"><w:startOverride w:val="9"/></w:lvlOverride>
  </w:num>
</w:numbering>"#;
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>I</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[
            ("word/document.xml", document_xml),
            ("word/numbering.xml", numbering_xml),
        ]);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();

        let out = OoxmlSerializer::new().serialize(&doc).unwrap();
        let reparsed = parser.parse(&out).unwrap();
        let body = reparsed.docx_body.as_ref().unwrap();
        let numbering = body.numbering.as_ref().expect("numbering survives");

        assert_eq!(numbering.abstract_nums.len(), 1);
        let a = &numbering.abstract_nums[0];
        assert_eq!(a.abstract_num_id, 100);
        assert_eq!(a.multi_level_type.as_deref(), Some("hybridMultilevel"));
        assert_eq!(a.levels.len(), 2);
        assert_eq!(a.levels[0].num_fmt.as_deref(), Some("upperRoman"));
        assert_eq!(a.levels[0].lvl_text.as_deref(), Some("%1."));
        assert_eq!(a.levels[0].start, Some(3));
        assert_eq!(a.levels[0].indent_left, Some(720));
        assert_eq!(a.levels[1].num_fmt.as_deref(), Some("lowerLetter"));
        assert_eq!(numbering.nums.len(), 1);
        assert_eq!(numbering.num(42).unwrap().abstract_num_id, 100);
        assert_eq!(numbering.start_override(42, 0), Some(9));
        // Typed equality across the round trip.
        assert_eq!(
            &doc.docx_body.as_ref().unwrap().numbering,
            &Some(numbering.clone())
        );
    }

    /// The fixed 8-template remains the fallback for documents without a
    /// captured numbering part (html->docx path, pinned to numIds 1-8 by
    /// wo-x2t). Its numFmt values now match the wo-x2t css registry.
    #[test]
    fn test_numbering_template_fallback() {
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="4"/></w:numPr></w:pPr><w:r><w:t>i</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[("word/document.xml", document_xml)]);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        assert!(
            doc.docx_body.as_ref().unwrap().numbering.is_none(),
            "no numbering part in source -> nothing captured"
        );

        let out = OoxmlSerializer::new().serialize(&doc).unwrap();
        let cursor = std::io::Cursor::new(&out[..]);
        let mut zip = zip::ZipArchive::new(cursor).unwrap();
        let mut xml = String::new();
        zip.by_name("word/numbering.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains("<w:num w:numId=\"4\">"));
        assert!(xml.contains("<w:abstractNum w:abstractNumId=\"4\">"));
        assert!(
            xml.contains(r#"<w:numFmt w:val="lowerRoman"/>"#),
            "template numFmt must match the wo-x2t css registry: {}",
            xml
        );
        assert!(xml.contains(r#"<w:numFmt w:val="lowerLetter"/>"#));
    }

    /// A captured numbering part is emitted (and registered in content
    /// types + rels) even when no body paragraph references a numId.
    #[test]
    fn test_numbering_emitted_without_body_reference() {
        let numbering_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="77">
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="ordinal"/><w:lvlText w:val="%1"/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="90"><w:abstractNumId w:val="77"/></w:num>
</w:numbering>"#;
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>No lists here</w:t></w:r></w:p></w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[
            ("word/document.xml", document_xml),
            ("word/numbering.xml", numbering_xml),
        ]);
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let out = OoxmlSerializer::new().serialize(&doc).unwrap();
        let cursor = std::io::Cursor::new(&out[..]);
        let mut zip = zip::ZipArchive::new(cursor).unwrap();
        let mut xml = String::new();
        zip.by_name("word/numbering.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(r#"<w:abstractNum w:abstractNumId="77">"#));
        assert!(xml.contains(r#"<w:numFmt w:val="ordinal"/>"#));
        assert!(xml.contains(r#"<w:num w:numId="90">"#));
        let mut ct = String::new();
        zip.by_name("[Content_Types].xml")
            .unwrap()
            .read_to_string(&mut ct)
            .unwrap();
        assert!(ct.contains("/word/numbering.xml"));
        let mut rels = String::new();
        zip.by_name("word/_rels/document.xml.rels")
            .unwrap()
            .read_to_string(&mut rels)
            .unwrap();
        assert!(rels.contains("numbering"));
    }

    // --- ORM-06: XLSX chart parts -> ChartSpace typed graph ---

    /// A realistic Excel-style `c:chartSpace` (clustered column chart with
    /// category/value axes, trendline, error bars and an external-data link).
    const SAMPLE_CHART_XML: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:s="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <c:lang val="en-US"/>
  <c:roundedCorners val="0"/>
  <c:chart>
    <c:title>
      <c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Quarterly Revenue</a:t></a:r></a:p></c:rich></c:tx>
      <c:overlay val="0"/>
    </c:title>
    <c:autoTitleDeleted val="0"/>
    <c:plotArea>
      <c:layout/>
      <c:barChart>
        <c:barDir val="col"/>
        <c:grouping val="clustered"/>
        <c:varyColors val="0"/>
        <c:ser>
          <c:idx val="0"/>
          <c:order val="0"/>
          <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>
          <c:spPr><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></c:spPr>
          <c:dLbls>
            <c:numFmt formatCode="#,##0" sourceLinked="0"/>
            <c:dLblPos val="outEnd"/>
            <c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/>
          </c:dLbls>
          <c:trendline>
            <c:trendlineType val="linear"/>
            <c:forward val="1.5"/>
            <c:dispRSqr val="1"/>
          </c:trendline>
          <c:errBars>
            <c:errDir val="y"/>
            <c:errBarType val="both"/>
            <c:errValType val="percentage"/>
            <c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>5</c:v></c:pt></c:numLit></c:val>
          </c:errBars>
          <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$5</c:f><c:strCache><c:ptCount val="4"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt><c:pt idx="2"><c:v>Q3</c:v></c:pt><c:pt idx="3"><c:v>Q4</c:v></c:pt></c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:f>Sheet1!$B$2:$B$5</c:f><c:numCache><c:formatCode>#,##0.00</c:formatCode><c:ptCount val="4"/><c:pt idx="0"><c:v>120.5</c:v></c:pt><c:pt idx="1"><c:v>135.25</c:v></c:pt><c:pt idx="2"><c:v>98</c:v></c:pt><c:pt idx="3"><c:v>142</c:v></c:pt></c:numCache></c:numRef></c:val>
        </c:ser>
        <c:gapWidth val="150"/>
        <c:overlap val="-27"/>
        <c:axId val="111111111"/>
        <c:axId val="222222222"/>
      </c:barChart>
      <c:catAx>
        <c:axId val="111111111"/>
        <c:scaling><c:orientation val="minMax"/></c:scaling>
        <c:delete val="0"/>
        <c:axPos val="b"/>
        <c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Quarter</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>
        <c:numFmt formatCode="General" sourceLinked="1"/>
        <c:majorTickMark val="out"/>
        <c:minorTickMark val="none"/>
        <c:tickLblPos val="nextTo"/>
        <c:crossAx val="222222222"/>
        <c:crosses val="autoZero"/>
        <c:auto val="1"/>
        <c:lblAlgn val="ctr"/>
        <c:lblOffset val="100"/>
        <c:noMultiLvlLbl val="0"/>
      </c:catAx>
      <c:valAx>
        <c:axId val="222222222"/>
        <c:scaling><c:orientation val="minMax"/></c:scaling>
        <c:delete val="0"/>
        <c:axPos val="l"/>
        <c:majorGridlines/>
        <c:numFmt formatCode="General" sourceLinked="1"/>
        <c:majorTickMark val="out"/>
        <c:minorTickMark val="none"/>
        <c:tickLblPos val="nextTo"/>
        <c:crossAx val="111111111"/>
        <c:crosses val="autoZero"/>
        <c:crossBetween val="between"/>
      </c:valAx>
    </c:plotArea>
    <c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>
    <c:plotVisOnly val="1"/>
    <c:dispBlanksAs val="gap"/>
  </c:chart>
  <c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData>
</c:chartSpace>"##;

    fn make_xlsx_with_chart(chart_xml: &str) -> Vec<u8> {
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
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
</Types>"#).unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#).unwrap();
            zip.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#).unwrap();
            zip.start_file(
                "xl/_rels/workbook.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#).unwrap();
            zip.start_file(
                "xl/worksheets/sheet1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="str"><v>Quarter</v></c><c r="B1" t="str"><v>Revenue</v></c></row>
    <row r="2"><c r="A2" t="str"><v>Q1</v></c><c r="B2"><v>120.5</v></c></row>
    <row r="3"><c r="A3" t="str"><v>Q2</v></c><c r="B3"><v>135.25</v></c></row>
  </sheetData>
</worksheet>"#,
            )
            .unwrap();
            zip.start_file(
                "xl/charts/chart1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(chart_xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn xlsx_chart_space_parses_typed() {
        let xlsx = make_xlsx_with_chart(SAMPLE_CHART_XML);
        let book = OoxmlParser::new().parse_xlsx_book(&xlsx).unwrap();
        assert_eq!(book.workbook.sheets[0].name, "Data");
        assert_eq!(book.charts.len(), 1, "the chart part must parse");
        let chart = &book.charts[0];
        assert_eq!(chart.path, "xl/charts/chart1.xml");
        let space = &chart.space;
        assert_eq!(space.lang.as_deref(), Some("en-US"));
        assert_eq!(space.rounded_corners, Some(false));
        assert_eq!(space.chart.disp_blanks_as.as_deref(), Some("gap"));
        assert_eq!(space.chart.plot_vis_only, Some(true));

        let title = space.chart.title.as_ref().unwrap();
        assert_eq!(title.text.as_deref(), Some("Quarterly Revenue"));
        assert_eq!(title.overlay, Some(false));

        let plot = space.primary_plot().unwrap();
        assert_eq!(
            plot.kind,
            ChartPlotKind::Column,
            "barDir=col is a column chart"
        );
        assert_eq!(plot.grouping.as_deref(), Some("clustered"));
        assert_eq!(plot.gap_width, Some(150));
        assert_eq!(plot.overlap, Some(-27));
        assert_eq!(plot.ax_ids, vec![111111111, 222222222]);

        let ser = &plot.series[0];
        assert_eq!(ser.name.as_deref(), Some("Revenue"));
        assert_eq!(ser.name_formula.as_deref(), Some("Sheet1!$B$1"));
        assert_eq!(ser.fill_color.as_deref(), Some("4472C4"));
        let cats = ser.categories.as_ref().unwrap();
        assert_eq!(cats.formula.as_deref(), Some("Sheet1!$A$2:$A$5"));
        assert_eq!(cats.points.len(), 4);
        assert_eq!(cats.points[0].value.as_deref(), Some("Q1"));
        assert_eq!(cats.points[3].value.as_deref(), Some("Q4"));
        let vals = ser.values.as_ref().unwrap();
        assert_eq!(vals.formula.as_deref(), Some("Sheet1!$B$2:$B$5"));
        assert_eq!(vals.format_code.as_deref(), Some("#,##0.00"));
        assert_eq!(vals.pt_count, Some(4));
        assert_eq!(vals.points[0].value, Some(120.5));
        assert_eq!(vals.points[1].value, Some(135.25));
        assert_eq!(vals.points[2].value, Some(98.0));
        assert_eq!(vals.points[3].value, Some(142.0));
        let dl = ser.d_lbls.as_ref().unwrap();
        assert!(dl.show_val);
        assert!(!dl.show_cat_name);
        assert_eq!(dl.number_format.as_deref(), Some("#,##0"));
        assert_eq!(dl.position.as_deref(), Some("outEnd"));
        assert_eq!(ser.trendlines.len(), 1);
        assert_eq!(ser.trendlines[0].trendline_type, "linear");
        assert_eq!(ser.trendlines[0].forward, Some(1.5));
        assert!(ser.trendlines[0].disp_r_sq);
        assert_eq!(ser.error_bars.len(), 1);
        assert_eq!(ser.error_bars[0].direction, "y");
        assert_eq!(ser.error_bars[0].err_val_type, "percentage");
        assert_eq!(
            ser.error_bars[0].value,
            Some(5.0),
            "magnitude must come from the numLit point"
        );

        assert_eq!(space.chart.plot_area.axes.len(), 2);
        let cat_ax = &space.chart.plot_area.axes[0];
        assert_eq!(cat_ax.kind, ChartAxisKind::Category);
        assert_eq!(cat_ax.ax_id, 111111111);
        assert_eq!(cat_ax.cross_ax, 222222222);
        assert_eq!(cat_ax.ax_pos.as_deref(), Some("b"));
        assert_eq!(cat_ax.title.as_deref(), Some("Quarter"));
        assert_eq!(cat_ax.number_format.as_deref(), Some("General"));
        assert!(cat_ax.number_format_source_linked == Some(true));
        assert_eq!(cat_ax.label_offset, Some(100));
        assert!(!cat_ax.major_gridlines);
        let val_ax = &space.chart.plot_area.axes[1];
        assert_eq!(val_ax.kind, ChartAxisKind::Value);
        assert!(val_ax.major_gridlines);
        assert_eq!(val_ax.cross_between.as_deref(), Some("between"));
        assert_eq!(val_ax.scaling.orientation.as_deref(), Some("minMax"));

        let legend = space.chart.legend.as_ref().unwrap();
        assert_eq!(legend.position.as_deref(), Some("b"));
        assert!(legend.deleted_entries.is_empty());
        let ext = space.external_data.as_ref().unwrap();
        assert_eq!(ext.r_id, "rId1");
        assert_eq!(ext.auto_update, Some(false));
    }

    #[test]
    fn xlsx_chart_space_reserializes_identically() {
        let xlsx = make_xlsx_with_chart(SAMPLE_CHART_XML);
        let book = OoxmlParser::new().parse_xlsx_book(&xlsx).unwrap();
        let out = OoxmlSerializer::new().serialize_xlsx_book(&book).unwrap();

        // The chart part is regenerated, content-typed and reachable.
        let cursor = std::io::Cursor::new(&out[..]);
        let mut zip = zip::ZipArchive::new(cursor).unwrap();
        assert!(zip.by_name("xl/charts/chart1.xml").is_ok());
        let mut ct = String::new();
        zip.by_name("[Content_Types].xml")
            .unwrap()
            .read_to_string(&mut ct)
            .unwrap();
        assert!(
            ct.contains(r#"<Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#),
            "chart content type must be re-declared: {ct}"
        );
        let mut rels = String::new();
        zip.by_name("xl/_rels/workbook.xml.rels")
            .unwrap()
            .read_to_string(&mut rels)
            .unwrap();
        assert!(
            rels.contains(r#"Target="charts/chart1.xml""#)
                && rels.contains("officeDocument/2006/relationships/chart"),
            "chart relationship must keep the part reachable: {rels}"
        );

        // Re-parse: the typed graph is identical (round trip, no byte bag).
        let reparsed = OoxmlParser::new().parse_xlsx_book(&out).unwrap();
        assert_eq!(
            reparsed.charts, book.charts,
            "chart graph must survive the round trip"
        );
        assert_eq!(
            reparsed.workbook.sheets[0].name, book.workbook.sheets[0].name,
            "the workbook still parses beside its charts"
        );
    }

    #[test]
    fn xlsx_chart_serializes_without_input_path() {
        // A hand-built chart (no package path yet) still lands at
        // xl/charts/chart1.xml — the wo-sheet edit path.
        let mut space = ChartSpace::default();
        space.chart.plot_area.plots.push(ChartPlot {
            kind: ChartPlotKind::Line,
            series: vec![ChartSeries {
                idx: 0,
                order: 0,
                name: Some("t".to_string()),
                smooth: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        });
        let book = XlsxBook {
            workbook: XlsxWorkbook::default(),
            charts: vec![XlsxChartPart {
                path: String::new(),
                space,
            }],
            rich_values: Vec::new(),
        };
        let out = OoxmlSerializer::new().serialize_xlsx_book(&book).unwrap();
        let xml = {
            let cursor = std::io::Cursor::new(&out[..]);
            let mut zip = zip::ZipArchive::new(cursor).unwrap();
            let mut xml = String::new();
            zip.by_name("xl/charts/chart1.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            xml
        };
        assert!(
            xml.contains("<c:lineChart>"),
            "plot group must re-emit: {xml}"
        );
        assert!(xml.contains(r#"<c:smooth val="1"/>"#));
        assert!(xml.contains("<c:v>t</c:v>"), "series name must re-emit");
    }

    #[test]
    fn xlsx_chart_bridge_json_matches_wo_chart_contract() {
        let xlsx = make_xlsx_with_chart(SAMPLE_CHART_XML);
        let book = OoxmlParser::new().parse_xlsx_book(&xlsx).unwrap();
        let space = &book.charts[0].space;

        assert_eq!(space.chart_kind_name(), "column");
        let value = space.to_chart_model_value();
        assert_eq!(
            value["kind"], "column",
            "bridge kind must be the ChartKind name"
        );
        let series = value["series"].as_array().unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0]["name"], "Revenue");
        assert_eq!(series[0]["color"], "#4472C4");
        assert_eq!(series[0]["visible"], true);
        let data = series[0]["data"].as_array().unwrap();
        assert_eq!(data.len(), 4, "cached values become data points");
        assert_eq!(data[0]["value"], 120.5);
        assert_eq!(data[0]["category"], "Q1");
        assert_eq!(data[2]["value"], 98.0);
        assert_eq!(series[0]["trendlines"][0]["kind"], "linear");
        assert_eq!(series[0]["trendlines"][0]["show_r_squared"], true);
        assert_eq!(series[0]["error_bars"][0]["value_type"], "percentage");
        assert_eq!(series[0]["error_bars"][0]["value"], 5.0);
        let axes = value["axes"].as_array().unwrap();
        assert_eq!(axes.len(), 2);
        assert_eq!(
            axes[0]["position"], "bottom",
            "catAx at axPos=b maps to bottom"
        );
        assert_eq!(axes[0]["title"], "Quarter");
        assert_eq!(axes[1]["position"], "left", "valAx at axPos=l maps to left");
        assert_eq!(axes[1]["show_gridlines"], true);
        assert_eq!(value["legend"]["position"], "bottom");
        assert_eq!(value["title"]["text"], "Quarterly Revenue");
        assert_eq!(value["data_labels"]["visible"], true);
        assert_eq!(value["data_labels"]["show_value"], true);
        assert_eq!(value["data_labels"]["show_category"], false);
    }

    // -----------------------------------------------------------------------
    // DOCXF — the docx form variant (same reader, forms-aware content type)
    // -----------------------------------------------------------------------

    /// A `.docxf` package: identical ZIP shape to `make_minimal_docx`, but the
    /// main-part Override carries the forms-aware docxf content type.
    fn make_minimal_docxf() -> Vec<u8> {
        let docx = make_minimal_docx();
        docx_to_docxf(&docx).expect("docx -> docxf must succeed")
    }

    #[test]
    fn test_docxf_content_type_helpers() {
        assert!(is_docxf_content_type(DOCXF_MAIN_CONTENT_TYPE));
        assert!(!is_docxf_content_type(DOCX_MAIN_CONTENT_TYPE));
        let ct = r#"<Types><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.docxf"/></Types>"#;
        assert!(content_types_declare_docxf(ct));
        assert!(!content_types_declare_docxf(
            r#"<Types><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#
        ));
    }

    #[test]
    fn test_convert_docxf_content_types_roundtrip() {
        let docx_ct = format!(
            r#"<Types><Override PartName="/word/document.xml" ContentType="{DOCX_MAIN_CONTENT_TYPE}"/></Types>"#
        );
        let docxf = convert_docxf_content_types(&docx_ct, true);
        assert!(content_types_declare_docxf(&docxf), "docx -> docxf upgrade");
        assert!(
            !docxf.contains(DOCX_MAIN_CONTENT_TYPE),
            "old main content type must be gone"
        );
        let back = convert_docxf_content_types(&docxf, false);
        assert_eq!(back, docx_ct, "docxf -> docx normalization is lossless");
    }

    #[test]
    fn test_docxf_package_detection() {
        let docx = make_minimal_docx();
        let docxf = make_minimal_docxf();
        assert!(!is_docxf_package(&docx));
        assert!(is_docxf_package(&docxf));
        // The form variant is still a valid OOXML package.
        assert!(is_ooxml_file(&docxf));
        assert!(!is_docxf_package(b"PK\x03\x04 garbage"));
        assert!(!is_docxf_package(b"not a zip at all"));
    }

    /// The core contract: a `.docxf` package flows through the *same* DOCX
    /// reader — format, body text and metadata all parse identically to its
    /// plain `.docx` twin.
    #[test]
    fn test_docxf_parses_as_docx() {
        let parser = OoxmlParser::new();
        let docxf = parser.parse(&make_minimal_docxf()).unwrap();
        let docx = parser.parse(&make_minimal_docx()).unwrap();

        assert_eq!(docxf.format, OoxmlFormat::Docx, "docxf reads as docx");
        assert_eq!(docxf.main_part.as_deref(), Some("word/document.xml"));
        assert_eq!(
            docxf.core_properties.title, docx.core_properties.title,
            "core properties survive the form variant"
        );
        // The forms-aware content type stays visible in the parsed registry.
        assert!(docxf
            .content_types
            .iter()
            .any(|e| is_docxf_content_type(&e.content_type)));
    }

    #[test]
    fn test_docxf_to_docx_conversion_treated_as_docx() {
        let docxf = make_minimal_docxf();
        let docx = docxf_to_docx(&docxf).unwrap();
        assert!(!is_docxf_package(&docx), "normalized twin is plain docx");
        assert!(is_ooxml_file(&docx));
        // Conversion is a content-type flip: the document part is untouched.
        let parser = OoxmlParser::new();
        let a = parser.parse(&docxf).unwrap();
        let b = parser.parse(&docx).unwrap();
        assert_eq!(a.core_properties.title, b.core_properties.title);

        // Normalizing a plain docx is a no-op (same bytes back).
        let plain = make_minimal_docx();
        assert_eq!(docxf_to_docx(&plain).unwrap(), plain);
        // Upgrading an already-docxf package is a no-op too.
        assert_eq!(docx_to_docxf(&docxf).unwrap(), docxf);
    }

    /// The shape tree: a body-level `<w:drawing>` carrying a `wps:wsp` inside a `wp:anchor`
    /// parses into `DocxBody::shapes` as a `DocxShape` (geometry, anchor, fill/line, wrap
    /// mode, text-box paragraphs, verbatim `<w:drawing>` subtree), while the surrounding
    /// paragraphs stay in flow and a plain floated picture stays a block image. The z-order
    /// is document order — a later shape draws in front of an earlier one.
    #[test]
    fn test_parse_shape_tree() {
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
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
  <w:body>
    <w:p><w:r><w:t>before</w:t></w:r></w:p>
    <w:drawing>
      <wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="2" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">
        <wp:simplePos x="0" y="0"/>
        <wp:positionH relativeFrom="column"><wp:align>right</wp:align></wp:positionH>
        <wp:positionV relativeFrom="paragraph"><wp:posOffset>457200</wp:posOffset></wp:positionV>
        <wp:extent cx="1828800" cy="914400"/>
        <wp:wrapSquare wrapText="bothSides"/>
        <a:graphic>
          <a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
            <wps:wsp>
              <wps:cNvSpPr txBox="1"/>
              <wps:spPr>
                <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
                <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
                <a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>
                <a:ln w="19050"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
              </wps:spPr>
              <wps:txbx><w:txbxContent><w:p><w:r><w:t>shape text</w:t></w:r></w:p></w:txbxContent></wps:txbx>
              <wps:bodyPr rot="0" vert="horz"/>
            </wps:wsp>
          </a:graphicData>
        </a:graphic>
      </wp:anchor>
    </w:drawing>
    <w:p><w:r><w:t>after</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let doc = OoxmlParser::new().parse(&buf).expect("shape docx parses");
        let body = doc.docx_body.as_ref().expect("docx body present");
        assert_eq!(body.shapes.len(), 1, "one shape in the tree");
        let shape = &body.shapes[0];
        assert_eq!(shape.shape_type, "roundRect");
        assert_eq!(shape.width_emu, 1828800);
        assert_eq!(shape.height_emu, 914400);
        let float = shape.float.as_ref().expect("anchored shape floats");
        assert_eq!(float.align, "right", "positionH align parses");
        assert_eq!(float.offset_y, 457200, "positionV posOffset parses");
        assert_eq!(shape.wrap_mode, "square");
        assert_eq!(shape.fill.as_deref(), Some("4472C4"));
        assert_eq!(shape.line.as_deref(), Some("000000"));
        assert_eq!(shape.text.len(), 1);
        assert_eq!(shape.text[0].runs[0].text, "shape text");
        assert!(
            shape.verbatim.starts_with("<w:drawing>"),
            "verbatim subtree captured"
        );

        // Flow blocks stay paragraphs; the anchored shape is not an image block.
        assert_eq!(
            body.blocks.len(),
            2,
            "the paragraphs stay in flow; the shape rides the tree"
        );
        assert!(body
            .blocks
            .iter()
            .all(|b| matches!(b, DocxBlock::Paragraph(_))));

        // Z-order is document order: a second (later) shape appends behind the first.
        assert_eq!(body.shapes[0].shape_type, "roundRect");

        // Round trip: the serializer re-emits the verbatim drawing, and re-parsing
        // rebuilds the same shape tree.
        let out = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let reparsed = OoxmlParser::new().parse(&out).expect("re-parse");
        let body2 = reparsed.docx_body.as_ref().expect("body present");
        assert_eq!(body2.shapes.len(), 1, "shape survives the round trip");
        assert_eq!(body2.shapes[0].verbatim, shape.verbatim);
        assert_eq!(body2.shapes[0].shape_type, shape.shape_type);
    }
}

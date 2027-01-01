//! Roundtrip implementation for OOXML format.
//!
//! Provides FormatRoundtrip trait implementation for testing
//! parse-serialize cycles using the native OOXML serializer.

use std::cell::RefCell;

use wo_common::test_harness::FormatRoundtrip;

use crate::model::{OoxmlDocument, OoxmlFormat};
use crate::parser::OoxmlParser;
use crate::serializer::OoxmlSerializer;

/// Roundtrip handler for OOXML format.
///
/// Stores parsed document internally for serialization.
/// Uses interior mutability (RefCell) because FormatRoundtrip::parse takes &self.
pub struct OoxmlRoundtrip {
    doc: RefCell<Option<OoxmlDocument>>,
}

impl OoxmlRoundtrip {
    /// Create a new roundtrip handler.
    pub fn new() -> Self {
        Self {
            doc: RefCell::new(None),
        }
    }
}

impl Default for OoxmlRoundtrip {
    fn default() -> Self {
        Self::new()
    }
}

impl FormatRoundtrip for OoxmlRoundtrip {
    fn parse(&self, data: &[u8]) -> Result<(), String> {
        let parser = OoxmlParser::new();
        let doc = parser.parse(data).map_err(|e| format!("{e}"))?;
        *self.doc.borrow_mut() = Some(doc);
        Ok(())
    }

    fn serialize(&self) -> Result<Vec<u8>, String> {
        let doc = self.doc.borrow();
        let doc = doc.as_ref().ok_or("No document parsed")?;
        let serializer = OoxmlSerializer::new();
        match doc.format {
            OoxmlFormat::Docx => serializer
                .serialize(doc)
                .map_err(|e| format!("OOXML serialize failed: {e}")),
            OoxmlFormat::Pptx => {
                // serialize_pptx takes a &PptxPresentation, not &OoxmlDocument.
                // For now, serialize as DOCX (the base document parts).
                // Full PPTX serialization needs PptxPresentation stored separately.
                serializer
                    .serialize(doc)
                    .map_err(|e| format!("OOXML serialize failed: {e}"))
            }
            OoxmlFormat::Xlsx | OoxmlFormat::Unknown => serializer
                .serialize(doc)
                .map_err(|e| format!("OOXML serialize failed: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DocxBlock;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    /// Create a minimal valid DOCX file for testing.
    fn create_minimal_docx() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();

            // _rels/.rels
            zip.start_file("_rels/.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
                .unwrap();

            // word/document.xml
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Hello OOXML</w:t></w:r></w:p></w:body>
</w:document>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_roundtrip_simple() {
        let rt = OoxmlRoundtrip::new();
        let input = create_minimal_docx();

        // Parse should succeed
        rt.parse(&input).expect("parse should succeed");

        // Serialize should succeed and produce valid DOCX/PPTX ZIP
        let output = rt.serialize().expect("serialize should succeed");
        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).expect("output should be valid DOCX/PPTX ZIP");
        // Verify essential OOXML parts exist
        assert!(archive.by_name("[Content_Types].xml").is_ok());
        assert!(archive.by_name("_rels/.rels").is_ok());
    }

    #[test]
    fn test_roundtrip_with_content() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();

            // word/document.xml with multiple paragraphs
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>First paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Third paragraph</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }

        let rt = OoxmlRoundtrip::new();
        let input = buf.clone();
        rt.parse(&input).expect("parse should succeed");
        let output = rt.serialize().expect("serialize should succeed");
        use std::io::Read;
        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).expect("valid ZIP");
        assert!(archive.by_name("[Content_Types].xml").is_ok());

        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut doc_content = String::new();
        doc_file.read_to_string(&mut doc_content).unwrap();
        assert!(doc_content.contains("First paragraph"));
        assert!(doc_content.contains("Second paragraph"));
        assert!(doc_content.contains("Third paragraph"));
    }

    #[test]
    fn test_roundtrip_keeps_table_header_row_flag() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:p><w:r><w:t>Head</w:t></w:r></w:p></w:tc></w:tr>
      <w:tr><w:tc><w:p><w:r><w:t>Body</w:t></w:r></w:p></w:tc></w:tr>
    </w:tbl>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let rt = OoxmlRoundtrip::new();
        rt.parse(&buf).expect("parse should succeed");
        let output = rt.serialize().expect("serialize should succeed");
        // The repeating header row is a property the user set: saving must not lose it.
        let body = crate::OoxmlParser::new()
            .parse(&output)
            .expect("the saved document parses")
            .docx_body
            .expect("a body");
        let crate::model::DocxBlock::Table(table) = &body.blocks[0] else {
            panic!("expected the table, got {:?}", body.blocks);
        };
        assert!(
            table.rows[0].is_header,
            "header flag lost: {:?}",
            table.rows
        );
        assert!(!table.rows[1].is_header);
    }

    #[test]
    fn test_roundtrip_comment_anchor_does_not_grow() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:commentRangeStart w:id="1"/><w:r><w:t>Anchored</w:t></w:r><w:commentRangeEnd w:id="1"/><w:r><w:commentReference w:id="1"/></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        // Every open → save must leave the anchor as it found it: one range start, the text,
        // one range end, one reference run. (The serializer used to add a reference run per
        // save — the flow-5 round-trip gate caught it on rich-fixture.docx.)
        let run_count = |bytes: &[u8]| -> usize {
            let body = crate::OoxmlParser::new()
                .parse(bytes)
                .expect("parses")
                .docx_body
                .expect("a body");
            let crate::model::DocxBlock::Paragraph(p) = &body.blocks[0] else {
                panic!("expected a paragraph");
            };
            p.runs.len()
        };
        let rt = OoxmlRoundtrip::new();
        rt.parse(&buf).expect("parse should succeed");
        let once = rt.serialize().expect("serialize should succeed");
        assert_eq!(
            run_count(&once),
            run_count(&buf),
            "first save changed the runs: {}",
            document_xml(&once)
        );
        let rt = OoxmlRoundtrip::new();
        rt.parse(&once).expect("re-parse should succeed");
        let twice = rt.serialize().expect("serialize should succeed");
        assert_eq!(
            run_count(&twice),
            run_count(&buf),
            "second save changed the runs"
        );
    }

    fn document_xml(bytes: &[u8]) -> String {
        use std::io::Read;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
        let mut xml = String::new();
        archive
            .by_name("word/document.xml")
            .expect("document.xml")
            .read_to_string(&mut xml)
            .unwrap();
        xml
    }

    /// A one-paragraph DOCX with the given `word/document.xml` and `word/settings.xml`.
    fn docx_with_document_and_settings(document: &str, settings: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>
</Types>"#,
            )
            .unwrap();
            zip.start_file("_rels/.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(document.as_bytes()).unwrap();
            zip.start_file("word/settings.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(settings.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    fn part_xml(bytes: &[u8], name: &str) -> String {
        use std::io::Read;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
        let mut xml = String::new();
        archive
            .by_name(name)
            .expect(name)
            .read_to_string(&mut xml)
            .unwrap();
        xml
    }

    #[test]
    fn test_roundtrip_tracked_changes_and_the_switch_survive_save_and_reopen() {
        use crate::model::{DocxBlock, RevisionMarker};
        // Word's own shape: an insertion is a `<w:ins>` around its runs (text in `w:t`), a
        // deletion a `<w:del>` around runs whose text is `w:delText`; both carry id/author/
        // date. Review › Track Changes on is the bare `<w:trackRevisions/>` Word writes.
        let document = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Keep </w:t></w:r><w:ins w:id="1" w:author="Ada" w:date="2024-01-01T10:00:00Z"><w:r><w:t>new</w:t></w:r></w:ins><w:del w:id="2" w:author="Ada" w:date="2024-01-02T10:00:00Z"><w:r><w:delText>old</w:delText></w:r></w:del><w:r><w:t> end</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let settings = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="708"/><w:trackRevisions/><w:characterSpacingControl w:val="doNotCompress"/></w:settings>"#;
        let original = docx_with_document_and_settings(document, settings);
        let read = |bytes: &[u8]| {
            let doc = crate::OoxmlParser::new().parse(bytes).expect("parses");
            let body = doc.docx_body.expect("a body");
            let DocxBlock::Paragraph(p) = &body.blocks[0] else {
                panic!("expected a paragraph")
            };
            (p.runs.clone(), body.settings.clone())
        };
        let (runs, parsed_settings) = read(&original);
        let shape = |runs: &[crate::model::DocxRun]| {
            runs.iter()
                .map(|r| match &r.revision {
                    Some(RevisionMarker::Start(rev)) => format!(
                        "Start({:?} {} {})",
                        rev.kind,
                        rev.id.as_deref().unwrap_or("-"),
                        rev.author.as_deref().unwrap_or("-")
                    ),
                    Some(RevisionMarker::End(kind)) => format!("End({kind:?})"),
                    None => r.text.clone(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shape(&runs),
            [
                "Keep ".to_string(),
                "Start(Insertion 1 Ada)".to_string(),
                "new".to_string(),
                "End(Insertion)".to_string(),
                "Start(Deletion 2 Ada)".to_string(),
                "old".to_string(),
                "End(Deletion)".to_string(),
                " end".to_string(),
            ]
        );
        assert_eq!(
            runs[1].revision.as_ref().and_then(|m| match m {
                RevisionMarker::Start(rev) => rev.date.clone(),
                _ => None,
            }),
            Some("2024-01-01T10:00:00Z".into())
        );
        let switch = parsed_settings.as_ref().and_then(|s| s.track_changes);
        assert_eq!(switch, Some(true), "a bare w:trackRevisions is on");

        // Save: the wrappers are written again around exactly their runs — `w:t` inside the
        // insertion, `w:delText` inside the deletion — with their metadata; the switch stays.
        let rt = OoxmlRoundtrip::new();
        rt.parse(&original).expect("parse should succeed");
        let saved = rt.serialize().expect("serialize should succeed");
        let xml = document_xml(&saved);
        assert!(
            xml.contains(
                r#"<w:ins w:id="1" w:author="Ada" w:date="2024-01-01T10:00:00Z"><w:r><w:t xml:space="preserve">new</w:t></w:r></w:ins>"#
            ),
            "{xml}"
        );
        assert!(
            xml.contains(
                r#"<w:del w:id="2" w:author="Ada" w:date="2024-01-02T10:00:00Z"><w:r><w:delText xml:space="preserve">old</w:delText></w:r></w:del>"#
            ),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<w:t xml:space="preserve">Keep </w:t></w:r><w:ins w:id="1""#),
            "{xml}"
        );
        let settings_xml = part_xml(&saved, "word/settings.xml");
        assert!(
            settings_xml.contains("<w:trackRevisions/>"),
            "{settings_xml}"
        );
        assert!(
            settings_xml.contains(r#"<w:defaultTabStop w:val="708"/>"#),
            "{settings_xml}"
        );
        assert_eq!(read(&saved), (runs.clone(), parsed_settings.clone()));

        // A second open → save leaves everything as it was.
        let rt = OoxmlRoundtrip::new();
        rt.parse(&saved).expect("re-parse should succeed");
        let twice = rt.serialize().expect("serialize should succeed");
        assert_eq!(
            document_xml(&twice),
            xml,
            "second save changed the revisions"
        );
        assert_eq!(part_xml(&twice, "word/settings.xml"), settings_xml);

        // The switch, written the way an editor's Review › Track Changes does: off takes the
        // element away and keeps every other setting; on puts the bare element back.
        let rt = OoxmlRoundtrip::new();
        rt.parse(&saved).expect("parse should succeed");
        rt.doc
            .borrow_mut()
            .as_mut()
            .unwrap()
            .docx_body
            .as_mut()
            .unwrap()
            .settings
            .as_mut()
            .unwrap()
            .set_track_changes(false);
        let off = rt.serialize().expect("serialize should succeed");
        let off_xml = part_xml(&off, "word/settings.xml");
        assert!(!off_xml.contains("trackRevisions"), "{off_xml}");
        assert!(
            off_xml.contains(r#"<w:defaultTabStop w:val="708"/>"#),
            "{off_xml}"
        );
        assert!(
            off_xml.contains(r#"<w:characterSpacingControl w:val="doNotCompress"/>"#),
            "{off_xml}"
        );
        // Off is Word's default: nothing in the file says so, and the model reads it as off.
        assert_ne!(read(&off).1.and_then(|s| s.track_changes), Some(true));

        // A document that never had the switch (and one that never had a settings part).
        let plain = docx_with_document_and_settings(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Plain</w:t></w:r></w:p></w:body></w:document>"#,
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="708"/></w:settings>"#,
        );
        let rt = OoxmlRoundtrip::new();
        rt.parse(&plain).expect("parse should succeed");
        assert_eq!(read(&plain).1.and_then(|s| s.track_changes), None);
        rt.doc
            .borrow_mut()
            .as_mut()
            .unwrap()
            .docx_body
            .as_mut()
            .unwrap()
            .settings
            .as_mut()
            .unwrap()
            .set_track_changes(true);
        let on = rt.serialize().expect("serialize should succeed");
        let on_xml = part_xml(&on, "word/settings.xml");
        assert!(
            on_xml.contains(r#"<w:trackRevisions/><w:defaultTabStop w:val="708"/>"#),
            "{on_xml}"
        );
        assert_eq!(read(&on).1.and_then(|s| s.track_changes), Some(true));
        let none = create_minimal_docx();
        let rt = OoxmlRoundtrip::new();
        rt.parse(&none).expect("parse should succeed");
        let mut doc = rt.doc.borrow_mut();
        let body = doc.as_mut().unwrap().docx_body.as_mut().unwrap();
        assert!(body.settings.is_none());
        body.settings
            .get_or_insert_with(Default::default)
            .set_track_changes(true);
        drop(doc);
        let made = rt.serialize().expect("serialize should succeed");
        assert!(part_xml(&made, "word/settings.xml").contains("<w:trackRevisions/>"));
        assert_eq!(read(&made).1.and_then(|s| s.track_changes), Some(true));
    }

    #[test]
    fn test_roundtrip_keeps_alternate_content_shapes() {
        // Word 2010+ wraps a group / text box in mc:AlternateContent (DrawingML choice, VML
        // fallback). The typed model has no equivalent, so it must ride along verbatim.
        let document = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
            xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"
            xmlns:v="urn:schemas-microsoft-com:vml">
  <w:body>
    <w:p><w:r><w:t>Before</w:t></w:r><w:r><mc:AlternateContent><mc:Choice Requires="wpg"><w:drawing><wp:inline><wp:extent cx="1000" cy="500"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>Box text</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></wpg:wgp></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>Box text</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>After</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(document).unwrap();
            zip.finish().unwrap();
        }
        let save = |bytes: &[u8]| -> Vec<u8> {
            let rt = OoxmlRoundtrip::new();
            rt.parse(bytes).expect("parse should succeed");
            rt.serialize().expect("serialize should succeed")
        };
        let once = save(&buf);
        let xml = document_xml(&once);
        assert!(
            xml.contains("<wpg:wgp>") && xml.matches("Box text").count() == 2,
            "text box lost: {xml}"
        );
        assert!(
            roxmltree::Document::parse(&xml).is_ok(),
            "saved document.xml is not well-formed XML: {xml}"
        );
        assert_eq!(
            document_xml(&save(&once)),
            xml,
            "second save changed the shapes"
        );
    }

    /// A .docx whose `word/document.xml` is `document` (the two plumbing parts Word
    /// needs around it): the package a page-setup round trip starts from.
    fn docx_with_document(document: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
            )
            .unwrap();
            zip.start_file("_rels/.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(document.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    /// P2 (wo-parity-100): THE PERSISTENCE-MARKER CONTRACT for the shortcut bucket's
    /// document ops. The wired Tab-family bindings (StartIndent/StartUnIndent — `indent` /
    /// `outdent`), the format painter (CopyFormat/PasteFormat — `copyStyle`/`pasteStyle`)
    /// and the field op (UpdateFields — F9) all act through the ribbon's own commands; the
    /// census re-tier (census-backclose-acts) only lifts a row to the round-trip tier when
    /// the marker the op writes is still in the model after the CANONICAL save→reopen —
    /// and that lane IS this crate: `Doc::to_docx` on save, the parser on reboot. This test
    /// pins the markers the shortcuts write through the same parse→serialize→parse cycle:
    /// the indent family's `w:numPr`/`w:ilvl` + `w:ind` paragraph markers and the painter's
    /// `w:b` run marker must come back equal, so a shortcut that acts can never quietly
    /// stop persisting.
    #[test]
    fn test_roundtrip_shortcut_persistence_markers_survive_save_and_reopen() {
        let document = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr>
        <w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr>
        <w:ind w:left="720"/>
      </w:pPr>
      <w:r><w:t>indented list paragraph</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:rPr><w:b/></w:rPr><w:t>painted bold run</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;
        let docx = docx_with_document(document);

        // the seeded document carries the markers (the act's pre-save state)
        let seeded = crate::OoxmlParser::new()
            .parse(&docx)
            .expect("the seed parses")
            .docx_body
            .expect("a body");
        let DocxBlock::Paragraph(indent_par) = &seeded.blocks[0] else {
            panic!("expected the indented paragraph, got {:?}", seeded.blocks);
        };
        let props = &indent_par.properties;
        assert_eq!(props.num_id, Some(3), "seed num_id");
        assert_eq!(props.ilvl, Some(1), "seed ilvl");
        assert_eq!(props.indent_left, Some(720), "seed w:ind left");

        // the CANONICAL save→reopen: serialize → parse — the markers must survive
        let saved = OoxmlSerializer::new()
            .serialize(
                &crate::OoxmlParser::new()
                    .parse(&docx)
                    .expect("re-parse for serialize"),
            )
            .expect("save");
        let reloaded = crate::OoxmlParser::new()
            .parse(&saved)
            .expect("the saved document parses")
            .docx_body
            .expect("a body");
        let DocxBlock::Paragraph(indent_par) = &reloaded.blocks[0] else {
            panic!("expected the indented paragraph, got {:?}", reloaded.blocks);
        };
        let props = &indent_par.properties;
        assert_eq!(props.num_id, Some(3), "the Tab-indent family's num_id marker");
        assert_eq!(props.ilvl, Some(1), "the Tab-indent family's ilvl marker");
        assert_eq!(props.indent_left, Some(720), "the indent's w:ind marker");
        let DocxBlock::Paragraph(painted_par) = &reloaded.blocks[1] else {
            panic!("expected the painted paragraph, got {:?}", reloaded.blocks);
        };
        assert!(
            painted_par.runs.first().map(|r| r.bold).unwrap_or(false),
            "the format painter's bold marker survives the save: {:?}",
            painted_par.runs.first()
        );
    }

    #[test]
    fn test_roundtrip_session_drawn_shapes_survive_the_z_order_save() {
        // X2-WIRE (the L2 walk's page.bring-forward / page.send-backward rows): a shape the
        // SESSION drew carries no verbatim subtree — the engine never had XML to capture — and
        // the writer used to skip it entirely, so the saved package carried no drawing at all
        // and the z-order swap (a bubble swap of the tree entries, each with its anchored
        // position) read back null. The writer now generates the anchor from the model; the
        // tree (order + float positions) must round-trip.
        let minimal = docx_with_document(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Shapes</w:t></w:r></w:p></w:body>
</w:document>"#,
        );
        let rt = OoxmlRoundtrip::new();
        rt.parse(&minimal).expect("parse should succeed");
        // Two rects as the Draw panel's insert leaves them (front-most selected, the second
        // 300000 EMU below the first), then the z-order op's swap: the back shape bubbles to
        // the front — entry order + anchored positions are the mutation.
        let rect = |offset_y: u32, selected: bool| crate::model::DocxShape {
            shape_type: "rect".into(),
            width_emu: 1_143_000,
            height_emu: 762_000,
            float: Some(crate::model::DocxShapeFloat {
                align: "left".into(),
                offset_x: 0,
                offset_y,
            }),
            fill: Some("2E74B5".into()),
            selected,
            wrap_mode: "square".into(),
            ..Default::default()
        };
        {
            let mut doc = rt.doc.borrow_mut();
            let body = doc.as_mut().unwrap().docx_body.as_mut().unwrap();
            body.shapes = vec![rect(300_000, false), rect(1_362_000, true)];
        }
        let made = rt.serialize().expect("serialize should succeed");
        let xml = document_xml(&made);
        assert!(
            xml.contains("wps:wsp")
                && xml.contains(r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#),
            "the session-drawn shapes are not in the saved document.xml: {xml}"
        );
        assert!(
            roxmltree::Document::parse(&xml).is_ok(),
            "saved document.xml is not well-formed XML: {xml}"
        );
        // The reload: the generated anchors parse back as the model's shape tree, in the
        // swapped order with the swapped anchored positions — the z-order survives.
        let reloaded = crate::OoxmlParser::new()
            .parse(&made)
            .expect("re-parse should succeed");
        let shapes = reloaded.docx_body.as_ref().expect("a body").shapes.clone();
        assert_eq!(shapes.len(), 2, "the tree lost a shape on the round trip");
        assert_eq!(shapes[0].shape_type, "rect");
        let float = |s: &crate::model::DocxShape| s.float.as_ref().expect("a float").offset_y;
        assert_eq!(
            (float(&shapes[0]), float(&shapes[1])),
            (300_000, 1_362_000),
            "the swapped anchored positions dropped"
        );
        // The selection is view state (no markup carries it) — a reload opens unselected.
        assert!(!shapes.iter().any(|s| s.selected));
        // And the tree is stable across a second save (the reloaded shapes now carry the
        // generated subtree as their verbatim — the foreign-shape path).
        let again = {
            let rt2 = OoxmlRoundtrip::new();
            rt2.parse(&made).expect("parse should succeed");
            rt2.serialize().expect("serialize should succeed")
        };
        assert_eq!(
            document_xml(&again),
            xml,
            "second save changed the session-drawn shapes"
        );
    }

    /// The page geometry read from a saved package (the typed read of its `w:pgSz` /
    /// `w:pgMar`).
    fn geometry_of(bytes: &[u8]) -> Option<crate::model::SectPrGeometry> {
        crate::OoxmlParser::new()
            .parse(bytes)
            .expect("parses")
            .docx_body
            .expect("a body")
            .page_geometry_tw()
    }

    #[test]
    fn test_roundtrip_page_geometry_survives_save_and_reopen() {
        use crate::model::SectPrGeometry;
        // A4 portrait at Word's Normal margins, as a generator states it (no orientation
        // attribute, no header/footer distances) — and a second body without any sectPr.
        let a4 = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Page setup</w:t></w:r></w:p>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr>
  </w:body>
</w:document>"#;
        let none = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>No page setup</w:t></w:r></w:p></w:body>
</w:document>"#;
        // Letter, turned sideways, with Wide margins: the Layout tab's choice.
        let layout = SectPrGeometry {
            w: 15840,
            h: 12240,
            top: 2880,
            bottom: 2880,
            left: 2880,
            right: 2880,
            ..SectPrGeometry::default()
        };

        for document in [&a4[..], &none[..]] {
            let original = docx_with_document(std::str::from_utf8(document).unwrap());
            let rt = OoxmlRoundtrip::new();
            rt.parse(&original).expect("parse should succeed");
            {
                let mut doc = rt.doc.borrow_mut();
                let body = doc
                    .as_mut()
                    .expect("parsed")
                    .docx_body
                    .as_mut()
                    .expect("a body");
                body.set_page_geometry_tw(&layout);
            }
            let saved = rt.serialize().expect("serialize should succeed");
            let xml = document_xml(&saved);
            assert!(
                xml.contains(r#"<w:pgSz w:w="15840" w:h="12240" w:orient="landscape"/>"#),
                "{xml}"
            );
            assert!(
                xml.contains(r#"<w:pgMar w:top="2880" w:right="2880" w:bottom="2880" w:left="2880" w:header="720" w:footer="720" w:gutter="0"/>"#),
                "{xml}"
            );
            assert!(
                roxmltree::Document::parse(&xml).is_ok(),
                "not well-formed: {xml}"
            );
            // Re-opened, the document reports exactly the geometry that was set — the
            // typed numbers, not just the string.
            assert_eq!(
                geometry_of(&saved),
                Some(layout),
                "{}",
                document_xml(&saved)
            );
            // And a second open → save leaves the page as it was.
            let rt = OoxmlRoundtrip::new();
            rt.parse(&saved).expect("re-parse should succeed");
            let twice = rt.serialize().expect("serialize should succeed");
            assert_eq!(geometry_of(&twice), Some(layout));
            assert_eq!(
                document_xml(&twice),
                xml,
                "second save changed the page setup"
            );
        }
    }

    /// A package from `document` (`word/document.xml`) and its `word/_rels/document.xml.rels`
    /// (`rels`) — for parts that reach outside the document part.
    fn docx_with_document_and_rels(document: &str, rels: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
            )
            .unwrap();
            zip.start_file("_rels/.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
            )
            .unwrap();
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(document.as_bytes()).unwrap();
            zip.start_file("word/_rels/document.xml.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(rels.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    /// The relationships part of a saved package.
    fn document_rels_xml(bytes: &[u8]) -> String {
        use std::io::Read;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
        let mut xml = String::new();
        archive
            .by_name("word/_rels/document.xml.rels")
            .expect("document.xml.rels")
            .read_to_string(&mut xml)
            .unwrap();
        xml
    }

    #[test]
    fn test_roundtrip_hyperlink_and_its_relationship_survive_save_and_reopen() {
        use crate::model::{DocxBlock, Relationship};
        const HYPERLINK: &str =
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
        const URL: &str = "https://example.com/a?b=1&c=2";
        // Word's own shape: a `<w:hyperlink r:id>` wrapper around the run, the relationship
        // in document.xml.rels with TargetMode="External".
        let document = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    <w:p><w:r><w:t>See </w:t></w:r><w:hyperlink r:id="rId4"><w:r><w:rPr><w:u w:val="single"/><w:color w:val="0563C1"/></w:rPr><w:t>Example</w:t></w:r></w:hyperlink><w:r><w:t> now</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let rels = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/a?b=1&amp;c=2" TargetMode="External"/>
</Relationships>"#;
        let reads_link = |bytes: &[u8], rid: &str| {
            let body = crate::OoxmlParser::new()
                .parse(bytes)
                .expect("parses")
                .docx_body
                .expect("a body");
            let DocxBlock::Paragraph(p) = &body.blocks[0] else {
                panic!("expected a paragraph")
            };
            let texts: Vec<String> = p.runs.iter().map(|r| r.text.clone()).collect();
            let linked: Vec<String> = p
                .runs
                .iter()
                .filter(|r| r.hyperlink_rid.as_deref() == Some(rid))
                .map(|r| r.text.clone())
                .collect();
            let rel = body
                .hyperlink_rels
                .iter()
                .find(|r| r.id == rid)
                .map(|r| (r.rel_type.clone(), r.target.clone(), r.target_mode.clone()));
            (texts, linked, rel)
        };

        let original = docx_with_document_and_rels(
            std::str::from_utf8(document).unwrap(),
            std::str::from_utf8(rels).unwrap(),
        );
        let (texts, linked, rel) = reads_link(&original, "rId4");
        assert_eq!(texts, ["See ", "Example", " now"]);
        assert_eq!(linked, ["Example"]);
        assert_eq!(
            rel,
            Some((HYPERLINK.into(), URL.into(), Some("External".into())))
        );

        // Save: the wrapper is written again around exactly the linked run, and the
        // relationship keeps its target and its TargetMode.
        let rt = OoxmlRoundtrip::new();
        rt.parse(&original).expect("parse should succeed");
        let saved = rt.serialize().expect("serialize should succeed");
        let xml = document_xml(&saved);
        assert!(
            xml.contains(r#"<w:hyperlink r:id="rId4"><w:r><w:rPr><w:u w:val="single"/><w:color w:val="0563C1"/></w:rPr><w:t xml:space="preserve">Example</w:t></w:r></w:hyperlink>"#),
            "{xml}"
        );
        let saved_rels = document_rels_xml(&saved);
        assert!(
            saved_rels.contains(&format!(
                r#"<Relationship Id="rId4" Type="{HYPERLINK}" Target="https://example.com/a?b=1&amp;c=2" TargetMode="External"/>"#
            )),
            "{saved_rels}"
        );
        assert_eq!(
            reads_link(&saved, "rId4"),
            (texts.clone(), linked.clone(), rel.clone())
        );
        // A second open → save leaves it as it was.
        let rt = OoxmlRoundtrip::new();
        rt.parse(&saved).expect("re-parse should succeed");
        let twice = rt.serialize().expect("serialize should succeed");
        assert_eq!(document_xml(&twice), xml, "second save changed the link");
        assert_eq!(reads_link(&twice, "rId4"), (texts, linked, rel));

        // In code — what an editor's Insert › Link does to a document without links: the
        // run names a new relationship, the body lists it. The save carries both.
        let plain = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body><w:p><w:r><w:t>Plain text</w:t></w:r></w:p></w:body>
</w:document>"#;
        let original = docx_with_document_and_rels(
            std::str::from_utf8(plain).unwrap(),
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#,
        );
        let rt = OoxmlRoundtrip::new();
        rt.parse(&original).expect("parse should succeed");
        {
            let mut doc = rt.doc.borrow_mut();
            let body = doc
                .as_mut()
                .expect("parsed")
                .docx_body
                .as_mut()
                .expect("a body");
            let DocxBlock::Paragraph(p) = &mut body.blocks[0] else {
                panic!("expected a paragraph")
            };
            p.runs[0].hyperlink_rid = Some("rIdLink1".into());
            body.hyperlink_rels.push(Relationship {
                id: "rIdLink1".into(),
                rel_type: HYPERLINK.into(),
                target: "https://example.org/".into(),
                target_mode: Some("External".into()),
            });
        }
        let saved = rt.serialize().expect("serialize should succeed");
        let xml = document_xml(&saved);
        assert!(
            xml.contains(r#"<w:hyperlink r:id="rIdLink1"><w:r><w:t xml:space="preserve">Plain text</w:t></w:r></w:hyperlink>"#),
            "{xml}"
        );
        assert!(
            document_rels_xml(&saved).contains(
                r#"<Relationship Id="rIdLink1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/" TargetMode="External"/>"#
            ),
            "{}",
            document_rels_xml(&saved)
        );
        let (texts, linked, rel) = reads_link(&saved, "rIdLink1");
        assert_eq!(texts, ["Plain text"]);
        assert_eq!(linked, ["Plain text"]);
        assert_eq!(
            rel,
            Some((
                HYPERLINK.into(),
                "https://example.org/".into(),
                Some("External".into())
            ))
        );
    }

    #[test]
    fn test_roundtrip_with_formatting() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();

            // word/document.xml with formatting
            zip.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r>
        <w:rPr><w:b/><w:i/><w:u w:val="single"/><w:color w:val="FF0000"/></w:rPr>
        <w:t>Bold italic red underlined</w:t>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }

        let rt = OoxmlRoundtrip::new();
        rt.parse(&buf).expect("parse should succeed");
        let output = rt.serialize().expect("serialize should succeed");

        use std::io::Read;
        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).expect("valid ZIP");

        let mut doc_file = archive.by_name("word/document.xml").unwrap();
        let mut doc_content = String::new();
        doc_file.read_to_string(&mut doc_content).unwrap();

        assert!(doc_content.contains("<w:b/>"));
        assert!(doc_content.contains("<w:i/>"));
        assert!(doc_content.contains("<w:u w:val=\"single\"/>"));
        assert!(doc_content.contains("<w:color w:val=\"FF0000\"/>"));
        assert!(doc_content.contains("Bold italic red underlined"));
    }

    #[test]
    fn test_roundtrip_without_parse_fails() {
        let rt = OoxmlRoundtrip::new();
        let result = rt.serialize();
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("No document parsed"));
    }

    #[test]
    fn test_roundtrip_invalid_input() {
        let rt = OoxmlRoundtrip::new();
        let result = rt.parse(b"not a valid DOCX file");
        assert!(result.is_err());
    }

    // --- PPTX roundtrip tests ---

    fn create_minimal_pptx() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
            )
            .unwrap();

            // _rels/.rels
            zip.start_file("_rels/.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/presentation.xml
            zip.start_file("ppt/presentation.xml", SimpleFileOptions::default())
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

            // ppt/_rels/presentation.xml.rels
            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/slides/slide1.xml
            zip.start_file("ppt/slides/slide1.xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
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
            <a:t>PPTX Roundtrip</a:t>
          </a:r>
        </a:p>
      </p:txBody>
    </p:sp>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_pptx_roundtrip_parse_json() {
        // The OoxmlDocument model doesn't expose the full PptxPresentation
        // (that model lives in PptxPresentation). This test verifies PPTX parses
        // and the roundtrip layer produces output (not full PPTX, since
        // FormatRoundtrip uses OoxmlDocument which only has common parts).
        let rt = OoxmlRoundtrip::new();
        let input = create_minimal_pptx();

        rt.parse(&input).expect("PPTX parse should succeed");
        let output = rt.serialize().expect("serialize should succeed");

        // Output will be DOCX format (roundtrip limitation)
        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).expect("valid ZIP");
        assert!(archive.by_name("[Content_Types].xml").is_ok());
        assert!(archive.by_name("_rels/.rels").is_ok());
        assert!(archive.by_name("word/document.xml").is_ok());
    }

    #[test]
    fn test_pptx_roundtrip_slide_count() {
        // PPTX roundtrip uses DOCX-style output (architecture limitation).
        let rt = OoxmlRoundtrip::new();
        let input = create_minimal_pptx();

        rt.parse(&input).expect("PPTX parse should succeed");
        let output = rt.serialize().expect("serialize should succeed");

        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).expect("valid ZIP");
        assert!(archive.by_name("word/document.xml").is_ok());
    }

    /// Create a PPTX with a slide that includes transition and animation timing.
    fn create_pptx_with_transition_and_animation() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            zip.start_file("[Content_Types].xml", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
            ).unwrap();

            zip.start_file("_rels/.rels", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            ).unwrap();

            zip.start_file("ppt/presentation.xml", SimpleFileOptions::default())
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
                SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#,
            ).unwrap();

            zip.start_file("ppt/slides/slide1.xml", SimpleFileOptions::default())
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
          <p:cNvPr id="2" name="Title 1"/>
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
            <a:r><a:t>Animation Test</a:t></a:r>
          </a:p>
        </p:txBody>
      </p:sp>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="3" name="Content 2"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="100" y="600000"/>
            <a:ext cx="5000000" cy="500000"/>
          </a:xfrm>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p>
            <a:r><a:t>Animated content</a:t></a:r>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:transition dur="500" advClick="0" advTm="3000">
    <p:fade/>
  </p:transition>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"/>
      </p:par>
    </p:tnLst>
    <p:bldLst>
      <p:bldP spid="2" grpId="0" build="p"/>
    </p:bldLst>
    <p:childTnLst>
      <p:seq>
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
                    <p:cTn id="5" dur="300">
                      <p:stCondLst>
                        <p:cond evt="onBegin" delay="1000"/>
                      </p:stCondLst>
                      <p:tLst>
                        <p:tL>
                          <p:effect ref="3" filter="flyOut"/>
                        </p:tL>
                      </p:tLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
            </p:par>
          </p:childTnLst>
        </p:cTn>
      </p:seq>
    </p:childTnLst>
  </p:timing>
</p:sld>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_pptx_roundtrip_transition_and_animation() {
        // The OoxmlDocument model doesn't expose full PPTX structure (those
        // details live in PptxPresentation). This test validates PPTX with
        // transition/animation XML parses to OoxmlDocument without error.
        let rt = OoxmlRoundtrip::new();
        let input = create_pptx_with_transition_and_animation();

        rt.parse(&input)
            .expect("PPTX with transition+animations should parse");
        let output = rt.serialize().expect("serialize should succeed");

        use zip::ZipArchive;
        let cursor = std::io::Cursor::new(&output);
        let mut archive = ZipArchive::new(cursor).expect("valid ZIP");
        assert!(archive.by_name("[Content_Types].xml").is_ok());
        assert!(archive.by_name("word/document.xml").is_ok());
    }
}

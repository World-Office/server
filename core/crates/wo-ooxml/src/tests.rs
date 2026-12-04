//! OOXML-PARTS-SPLIT regression pin: after moving every part reader/writer
//! into `parser/parts/*` and `serializer/parts/*`, a full
//! parse -> serialize -> parse cycle must still be model-stable.

use crate::parser::OoxmlParser;
use crate::serializer::OoxmlSerializer;
use std::io::Write;

/// Two-entry DOCX fixture: content types plus one "Hello" paragraph.
fn fixture_docx() -> Vec<u8> {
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
        zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Hello World</w:t></w:r></w:p></w:body>
</w:document>"#)
        .unwrap();
        zip.finish().unwrap();
    }
    buf
}

#[test]
fn parts_split_roundtrip_model_json_equal() {
    let seed = fixture_docx();
    let seed_doc = OoxmlParser::new().parse(&seed).expect("parse seed");
    // Normalize through the writer once so the fixture carries every part the
    // serializer emits (styles, settings, ...), then pin model-JSON equality
    // across parse -> serialize -> parse and the fixed point after it.
    let fixture = OoxmlSerializer::new()
        .serialize(&seed_doc)
        .expect("serialize seed");
    let doc1 = OoxmlParser::new().parse(&fixture).expect("parse fixture");
    let bytes = OoxmlSerializer::new().serialize(&doc1).expect("serialize");
    let doc2 = OoxmlParser::new().parse(&bytes).expect("re-parse");

    let json1 = serde_json::to_string(&doc1).expect("doc1 model JSON");
    let json2 = serde_json::to_string(&doc2).expect("doc2 model JSON");
    assert_eq!(
        json1, json2,
        "typed model JSON must survive parse -> serialize -> parse"
    );

    let bytes2 = OoxmlSerializer::new().serialize(&doc2).expect("re-serialize");
    let doc3 = OoxmlParser::new().parse(&bytes2).expect("third parse");
    let json3 = serde_json::to_string(&doc3).expect("doc3 model JSON");
    assert_eq!(json2, json3, "parse -> serialize must reach a fixed point");
}

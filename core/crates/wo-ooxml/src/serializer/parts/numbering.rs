//! `word/numbering.xml`.

use crate::model::*;
use crate::serializer::OoxmlSerializer;

use crate::serializer::escape_xml;

impl OoxmlSerializer {
    /// Minimal numbering part: abstractNum 1 = bullet (•), abstractNum 2 =
    /// decimal; num 1/2 map to them. Levels 0–5 each indent 360 twips more
    /// (hanging 360). Covers the html->docx list emission (numId 1/2 at
    /// level 0); hand-authored docx files may use ids not defined here —
    /// Word tolerates unknown numIds by falling back to body text.
    /// Numbering formats registry — ids 1..8 (wo-x2t keeps this in sync):
    /// 1 bullet `•` (css disc), 2 decimal (css decimal), 3 lowerAlpha,
    /// 4 lowerRoman, 5 upperAlpha, 6 upperRoman, 7 circle `◦`, 8 square `▪`.
    /// Levels 0..5 indent 720+360*lvl with a hanging 360. Used by the
    /// editor's Bullets and Numbering dialog via css list-style-type.
    ///
    /// P2-05: the numFmt values now match the css registry (3 lowerAlpha,
    /// 4 lowerRoman, ...) so a round trip through the typed parser yields
    /// the same css list-style-type the registry pins. This template is
    /// the html->docx fallback; documents that carry their own
    /// numbering.xml go through `build_numbering_xml_from` instead.
    pub(crate) fn build_numbering_xml(&self) -> String {
        self.build_numbering_xml_with_starts(&[])
    }

    /// LIST-START-EMIT: the same fixed template, but levels named by
    /// `(numId, ilvl, start)` triples carry `<w:start w:val="N"/>` on their
    /// abstractNum level. The template maps numId N onto abstractNum N 1:1,
    /// so the patch is unambiguous. `w:start` defaults to 1, so it is
    /// emitted only for non-default values (canonical omission, like the
    /// data-driven emitter below) — a saved html->docx list that starts at
    /// 5 no longer falls back to 1 in numbering.xml.
    pub(crate) fn build_numbering_xml_with_starts(&self, starts: &[(u32, u32, u32)]) -> String {
        let defs: Vec<(u32, &str, &str)> = vec![
            (1, "bullet", "\u{2022}"),
            (2, "decimal", "%1."),
            (3, "lowerLetter", "%1."),
            (4, "lowerRoman", "%1."),
            (5, "upperLetter", "%1."),
            (6, "upperRoman", "%1."),
            (7, "bullet", "\u{25E6}"),
            (8, "bullet", "\u{25AA}"),
        ];
        let levels = |id: u32, fmt: &str, text: &str| -> String {
            (0..6)
                .map(|lvl| {
                    let start = starts
                        .iter()
                        .find(|(nid, ilvl, v)| *nid == id && *ilvl == lvl && *v != 1)
                        .map(|(_, _, v)| format!("<w:start w:val=\"{}\"/>", v))
                        .unwrap_or_default();
                    format!(
                        "        <w:lvl w:ilvl=\"{}\">{}<w:numFmt w:val=\"{}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>\n",
                        lvl, start, fmt, text, 720 + lvl * 360
                    )
                })
                .collect()
        };
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
"#,
        );
        for (id, fmt, text) in &defs {
            xml.push_str(&format!(
                "  <w:abstractNum w:abstractNumId=\"{}\">\n{}\n  </w:abstractNum>\n",
                id,
                levels(*id, fmt, text)
            ));
        }
        for (id, _f, _t) in &defs {
            xml.push_str(&format!(
                "  <w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/></w:num>\n",
                id, id
            ));
        }
        xml.push_str("</w:numbering>");
        xml
    }

    /// LIST-START-EMIT: the html->docx fallback (no parsed numbering part)
    /// must not silently restart at 1 — collect the first non-default
    /// `w:startValue` per `(numId, ilvl)` from the body's list paragraphs
    /// (what the C2-3 html->docx leg puts on each restarted list) and let
    /// `build_numbering_xml_with_starts` carry it into numbering.xml.
    /// Per-`w:num` instances stay a ceiling: wo-x2t assigns numId by css
    /// format, so two ordered lists with different starts share numId and
    /// only the first non-default start can land in the definition.
    pub(crate) fn build_numbering_xml_for(&self, body: &DocxBody) -> String {
        let mut starts: Vec<(u32, u32, u32)> = Vec::new();
        for para in body.paragraphs() {
            let (Some(num_id), Some(v)) = (para.properties.num_id, para.properties.start_value)
            else {
                continue;
            };
            if v == 1 {
                continue;
            }
            let ilvl = para.properties.ilvl.unwrap_or(0) as u32;
            if !starts
                .iter()
                .any(|(nid, ilvl_seen, _)| *nid == num_id && *ilvl_seen == ilvl)
            {
                starts.push((num_id, ilvl, v));
            }
        }
        self.build_numbering_xml_with_starts(&starts)
    }

    /// Data-driven numbering part (P2-05): emit exactly what was parsed
    /// from `word/numbering.xml` — every `w:abstractNum` with its metadata
    /// and typed levels (start / numFmt / lvlText / lvlJc / lvlRestart /
    /// pStyle / suff / isLgl / ind), and every `w:num` with its
    /// abstractNumId link and lvlOverride/startOverride patches. A foreign
    /// numbering definition therefore survives parse -> serialize -> parse.
    pub(crate) fn build_numbering_xml_from(&self, numbering: &DocxNumbering) -> String {
        let val = |name: &str, v: &str| format!("<w:{} w:val=\"{}\"/>", name, escape_xml(v));
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
"#,
        );
        for a in &numbering.abstract_nums {
            xml.push_str(&format!(
                "  <w:abstractNum w:abstractNumId=\"{}\">\n",
                a.abstract_num_id
            ));
            if let Some(t) = a.multi_level_type.as_deref() {
                xml.push_str(&format!("    {}\n", val("multiLevelType", t)));
            }
            if let Some(n) = a.name.as_deref() {
                xml.push_str(&format!("    {}\n", val("name", n)));
            }
            if let Some(s) = a.style_link.as_deref() {
                xml.push_str(&format!("    {}\n", val("styleLink", s)));
            }
            if let Some(s) = a.num_style_link.as_deref() {
                xml.push_str(&format!("    {}\n", val("numStyleLink", s)));
            }
            for lvl in &a.levels {
                xml.push_str(&format!("    <w:lvl w:ilvl=\"{}\">", lvl.ilvl));
                // LIST-START-EMIT: w:start defaults to 1 (the parser
                // canonicalizes an explicit 1 to None) — re-emit only
                // non-default start values; lvlRestart likewise only when
                // present.
                if let Some(s) = lvl.start.filter(|s| *s != 1) {
                    xml.push_str(&format!("<w:start w:val=\"{}\"/>", s));
                }
                if let Some(f) = lvl.num_fmt.as_deref() {
                    xml.push_str(&format!("<w:numFmt w:val=\"{}\"/>", escape_xml(f)));
                }
                if let Some(t) = lvl.lvl_text.as_deref() {
                    xml.push_str(&format!("<w:lvlText w:val=\"{}\"/>", escape_xml(t)));
                }
                if let Some(j) = lvl.lvl_jc.as_deref() {
                    xml.push_str(&format!("<w:lvlJc w:val=\"{}\"/>", escape_xml(j)));
                }
                if let Some(r) = lvl.lvl_restart {
                    xml.push_str(&format!("<w:lvlRestart w:val=\"{}\"/>", r));
                }
                if let Some(s) = lvl.p_style.as_deref() {
                    xml.push_str(&format!("<w:pStyle w:val=\"{}\"/>", escape_xml(s)));
                }
                if let Some(s) = lvl.suff.as_deref() {
                    xml.push_str(&format!("<w:suff w:val=\"{}\"/>", escape_xml(s)));
                }
                if lvl.is_lgl {
                    xml.push_str("<w:isLgl/>");
                }
                let mut ind = String::new();
                if let Some(l) = lvl.indent_left {
                    ind.push_str(&format!(" w:left=\"{}\"", l));
                }
                if let Some(h) = lvl.indent_hanging {
                    ind.push_str(&format!(" w:hanging=\"{}\"", h));
                }
                if let Some(f) = lvl.indent_first_line {
                    ind.push_str(&format!(" w:firstLine=\"{}\"", f));
                }
                if !ind.is_empty() {
                    xml.push_str(&format!("<w:pPr><w:ind{}/></w:pPr>", ind));
                }
                xml.push_str("</w:lvl>\n");
            }
            xml.push_str("  </w:abstractNum>\n");
        }
        for num in &numbering.nums {
            xml.push_str(&format!(
                "  <w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/>",
                num.num_id, num.abstract_num_id
            ));
            for o in &num.level_overrides {
                xml.push_str(&format!("<w:lvlOverride w:ilvl=\"{}\">", o.ilvl));
                if let Some(s) = o.start_override {
                    xml.push_str(&format!("<w:startOverride w:val=\"{}\"/>", s));
                }
                xml.push_str("</w:lvlOverride>");
            }
            xml.push_str("</w:num>\n");
        }
        xml.push_str("</w:numbering>");
        xml
    }
}

// --- LIST-START-EMIT: list start values in numbering.xml on save --------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OoxmlParser;
    use std::io::{Cursor, Read, Write};

    /// Zip a minimal docx: fixed [Content_Types].xml + rels, plus `parts`.
    fn docx(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
        let mut add = |name: &str, xml: &str| {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };
        add(
            "[Content_Types].xml",
            r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#,
        );
        add(
            "_rels/.rels",
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
        );
        for (name, xml) in parts {
            add(name, xml);
        }
        zip.finish().unwrap();
        buf
    }

    fn entry(archive: &[u8], name: &str) -> String {
        let mut out = String::new();
        zip::ZipArchive::new(Cursor::new(archive))
            .unwrap()
            .by_name(name)
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        out
    }

    /// Scenario 1: the html->docx shape — the first list paragraph carries
    /// w:startValue=5 and no numbering part exists — must gain
    /// <w:start w:val="5"/> on the decimal level in numbering.xml on save
    /// while the default start=1 stays omitted, and keep the paragraph-level
    /// carrier the docx->html leg reads back into <ol start="5">.
    fn assert_template_fallback_carries_start(parser: &OoxmlParser, serializer: &OoxmlSerializer) {
        let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/><w:startValue w:val="5"/></w:numPr></w:pPr><w:r><w:t>five</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>v</w:t></w:r></w:p></w:body></w:document>"#;
        let saved = serializer
            .serialize(&parser.parse(&docx(&[("word/document.xml", doc)])).unwrap())
            .unwrap();
        let num_xml = entry(&saved, "word/numbering.xml");
        assert!(
            num_xml
                .contains(r#"<w:lvl w:ilvl="0"><w:start w:val="5"/><w:numFmt w:val="decimal"/>"#),
            "{num_xml}"
        );
        assert_eq!(num_xml.matches("<w:start").count(), 1, "{num_xml}");
        let body = parser.parse(&saved).unwrap().docx_body.unwrap();
        assert_eq!(body.paragraphs()[0].properties.start_value, Some(5));
    }

    /// Scenario 2: a foreign abstractNum level start=5 plus a num
    /// lvlOverride/startOverride=5 must survive parse -> save -> parse,
    /// with an explicit start="1" (the OOXML default) canonicalized away.
    fn assert_foreign_start_round_trip(parser: &OoxmlParser, serializer: &OoxmlSerializer) {
        let doc = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>v</w:t></w:r></w:p></w:body></w:document>"#;
        let num = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="100"><w:lvl w:ilvl="0"><w:start w:val="5"/><w:numFmt w:val="lowerRoman"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl></w:abstractNum><w:num w:numId="42"><w:abstractNumId w:val="100"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num></w:numbering>"#;
        let parsed = parser
            .parse(&docx(&[
                ("word/document.xml", doc),
                ("word/numbering.xml", num),
            ]))
            .unwrap();
        let original = parsed
            .docx_body
            .as_ref()
            .unwrap()
            .numbering
            .clone()
            .unwrap();
        assert_eq!(original.abstract_num(100).unwrap().levels[0].start, Some(5));
        assert_eq!(original.start_override(42, 0), Some(5));
        let saved = serializer.serialize(&parsed).unwrap();
        let num_xml = entry(&saved, "word/numbering.xml");
        assert!(
            num_xml.contains(r#"<w:startOverride w:val="5"/>"#)
                && num_xml.contains(r#"<w:start w:val="5"/>"#),
            "{num_xml}"
        );
        assert!(!num_xml.contains(r#"<w:start w:val="1"/>"#), "{num_xml}");
        assert_eq!(
            parser
                .parse(&saved)
                .unwrap()
                .docx_body
                .unwrap()
                .numbering
                .unwrap(),
            original
        );
    }

    /// Round trip (LIST-START-EMIT): the body's list start values land in
    /// numbering.xml on save and survive it — see the two scenario helpers.
    #[test]
    fn list_start_round_trips_through_save() {
        let parser = OoxmlParser::new();
        let serializer = OoxmlSerializer::new();
        assert_template_fallback_carries_start(&parser, &serializer);
        assert_foreign_start_round_trip(&parser, &serializer);
    }
}

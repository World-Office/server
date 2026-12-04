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
        let levels = |fmt: &str, text: &str| -> String {
            (0..6)
                .map(|lvl| {
                    format!(
                        "        <w:lvl w:ilvl=\"{}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>\n",
                        lvl, fmt, text, 720 + lvl * 360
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
                levels(fmt, text)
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
                if let Some(s) = lvl.start {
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

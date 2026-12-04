//! `word/numbering.xml` - abstract numbering + overrides, captured verbatim.

use std::io::Cursor;

use crate::model::*;
use crate::parser::OoxmlParser;
use roxmltree::Document as XmlDoc;

impl OoxmlParser {
    /// Parse `word/numbering.xml` into the typed `DocxNumbering` (P2-05).
    ///
    /// Every `w:abstractNum` (with all its `w:lvl` children: start, numFmt,
    /// lvlText, lvlJc, lvlRestart, pStyle, suff, isLgl, ind) and every
    /// `w:num` (abstractNumId + lvlOverride/startOverride) is captured, so
    /// the serializer can re-emit exactly what a foreign producer wrote
    /// instead of collapsing it to the fixed 8-template. Returns `None`
    /// when the part is absent or unparseable.
    pub(crate) fn parse_numbering(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Option<DocxNumbering> {
        let xml = self.read_zip_entry(archive, "word/numbering.xml").ok()?;
        let doc = XmlDoc::parse(&xml).ok()?;
        let mut numbering = DocxNumbering::default();
        for node in doc.descendants().filter(|n| n.is_element()) {
            match node.tag_name().name() {
                "abstractNum" => {
                    let id = self.attr_ns(node, "abstractNumId")?.parse().ok()?;
                    let levels = node
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "lvl")
                        .filter_map(|lvl| self.parse_numbering_level(lvl))
                        .collect();
                    numbering.abstract_nums.push(DocxAbstractNum {
                        abstract_num_id: id,
                        multi_level_type: self.child_val(node, "multiLevelType"),
                        name: self.child_val(node, "name"),
                        style_link: self.child_val(node, "styleLink"),
                        num_style_link: self.child_val(node, "numStyleLink"),
                        levels,
                    });
                }
                "num" => {
                    let id = self.attr_ns(node, "numId")?.parse().ok()?;
                    let abstract_num_id = self
                        .child_val(node, "abstractNumId")
                        .and_then(|v| v.parse().ok())?;
                    let level_overrides = node
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "lvlOverride")
                        .map(|o| DocxLvlOverride {
                            ilvl: self
                                .attr_ns(o, "ilvl")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0),
                            start_override: self
                                .child_val(o, "startOverride")
                                .and_then(|v| v.parse().ok()),
                        })
                        .collect();
                    numbering.nums.push(DocxNum {
                        num_id: id,
                        abstract_num_id,
                        level_overrides,
                    });
                }
                _ => {}
            }
        }
        Some(numbering)
    }

    /// One `w:lvl` of an abstractNum into a `DocxNumLevel`.
    pub(crate) fn parse_numbering_level(&self, lvl: roxmltree::Node) -> Option<DocxNumLevel> {
        let ilvl = self.attr_ns(lvl, "ilvl")?.parse().ok()?;
        // Level indent lives in the level's own w:pPr/w:ind.
        let ind = lvl
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "pPr")
            .and_then(|p| {
                p.children()
                    .find(|c| c.is_element() && c.tag_name().name() == "ind")
            });
        let read_ind = |name: &str| -> Option<i32> {
            ind.and_then(|i| self.attr_ns(i, name))
                .and_then(|v| v.parse().ok())
        };
        Some(DocxNumLevel {
            ilvl,
            // LIST-START-EMIT: w:start defaults to 1, so an explicit
            // start="1" is canonicalized away — the model (and the
            // re-emitted numbering.xml) keeps only non-default starts.
            start: self
                .child_val(lvl, "start")
                .and_then(|v| v.parse().ok())
                .filter(|v| *v != 1),
            num_fmt: self.child_val(lvl, "numFmt"),
            lvl_text: self.child_val(lvl, "lvlText"),
            lvl_jc: self.child_val(lvl, "lvlJc"),
            lvl_restart: self
                .child_val(lvl, "lvlRestart")
                .and_then(|v| v.parse().ok()),
            p_style: self.child_val(lvl, "pStyle"),
            suff: self.child_val(lvl, "suff"),
            is_lgl: lvl
                .children()
                .any(|c| c.is_element() && c.tag_name().name() == "isLgl"),
            indent_left: read_ind("left"),
            indent_hanging: read_ind("hanging"),
            indent_first_line: read_ind("firstLine"),
        })
    }
}

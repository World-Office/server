//! List operations for DOCX document mutation

use super::ops::{DocModel, DocOp, DocOpError, ListKind};
use wo_ooxml::model::{DocxAbstractNum, DocxBlock, DocxNum, DocxNumLevel, DocxParagraph};

/// The deepest list level Word defines (`w:ilvl` 0..=8).
pub const MAX_LIST_LEVEL: u8 = 8;

/// Word's default bullet glyphs by level (• ◦ ▪, then repeated).
const BULLET_GLYPHS: [&str; 3] = ["\u{2022}", "\u{25E6}", "\u{25AA}"];

/// Word's default multilevel numbering by level: 1. a. i. A. III. 1) a) i) A) —
/// (`numFmt`, the suffix after the counter).
const NUMBER_FORMATS: [(&str, &str); 9] = [
    ("decimal", "."),
    ("lowerLetter", "."),
    ("lowerRoman", "."),
    ("upperLetter", "."),
    ("upperRoman", "."),
    ("decimal", ")"),
    ("lowerLetter", ")"),
    ("lowerRoman", ")"),
    ("upperLetter", ")"),
];

/// Word's list indent per level: 0.5" for the first level, 0.25" more per level, with a
/// 0.25" hanging gutter for the marker (twips).
const LIST_INDENT_BASE: i32 = 720;
const LIST_INDENT_STEP: i32 = 360;
const LIST_HANGING: i32 = 360;

impl<'a> DocModel<'a> {
    /// Apply SetListLevel operation.
    /// Sets the list level and numbering ID for the specified paragraph.
    /// `num_id == 0` is OOXML's "no numbering" (`w:numId w:val="0"`): the paragraph is a plain
    /// paragraph again, and so is the model — `num_id` and `ilvl` become `None`.
    pub fn list_apply_set_level(
        &mut self,
        para: usize,
        level: u8,
        num_id: u32,
    ) -> Result<DocOp, DocOpError> {
        if level > MAX_LIST_LEVEL {
            return Err(DocOpError::Invalid(format!(
                "list level {level} (max {MAX_LIST_LEVEL})"
            )));
        }
        let paragraph = self.list_paragraph_mut(para)?;

        // Get old values for inverse operation
        let old_num_id = paragraph.properties.num_id;
        let old_ilvl = paragraph.properties.ilvl;

        if num_id == 0 {
            // The list ends here: no numPr at all, so nothing renders a marker.
            paragraph.properties.num_id = None;
            paragraph.properties.ilvl = None;
        } else {
            // Set new values
            paragraph.properties.num_id = Some(num_id);
            paragraph.properties.ilvl = Some(level);
        }

        // Return inverse: SetListLevel with old values
        // If there were no old values, the inverse should clear them (use None which becomes 0)
        let inverse_num_id = old_num_id.unwrap_or(0);
        let inverse_level = old_ilvl.unwrap_or(0);
        Ok(DocOp::SetListLevel {
            para,
            level: inverse_level,
            num_id: inverse_num_id,
        })
    }

    /// Apply `SetList`: the paragraph becomes an item of a `kind` list at `level`. The numbering
    /// definition comes from [`Self::ensure_numbering`] — one of that kind the document already
    /// has, or a Word-style one created in `DocxBody::numbering` (which the serializer emits as
    /// `word/numbering.xml`). The inverse restores the exact previous `(numId, ilvl)`:
    /// `SetListLevel` when the paragraph was in a list, the list-ending `SetListLevel` with
    /// `num_id: 0` when it was plain. A definition once created stays — Word keeps unused
    // numbering definitions too, and nothing visible depends on them.
    pub fn list_apply_set(
        &mut self,
        para: usize,
        kind: ListKind,
        level: u8,
    ) -> Result<DocOp, DocOpError> {
        if level > MAX_LIST_LEVEL {
            return Err(DocOpError::Invalid(format!(
                "list level {level} (max {MAX_LIST_LEVEL})"
            )));
        }
        // Validate the paragraph BEFORE touching the numbering part: a bad index must leave
        // the document exactly as it was.
        self.list_paragraph_mut(para)?;
        let num_id = self.ensure_numbering(kind);
        let paragraph = self.list_paragraph_mut(para)?;
        let old_num_id = paragraph.properties.num_id;
        let old_ilvl = paragraph.properties.ilvl;
        paragraph.properties.num_id = Some(num_id);
        paragraph.properties.ilvl = Some(level);
        Ok(match old_num_id {
            Some(previous) => DocOp::SetListLevel {
                para,
                level: old_ilvl.unwrap_or(0),
                num_id: previous,
            },
            None => DocOp::SetListLevel {
                para,
                level: 0,
                num_id: 0,
            },
        })
    }

    /// The `numId` of a numbering definition for `kind`: the first `w:num` whose first level
    /// renders that way — a bullet glyph for [`ListKind::Bullet`], a counter for
    /// [`ListKind::Number`] — or a new Word-style definition minted into `DocxBody::numbering`
    /// when the document has none. Ids never collide with the document's own: the new
    /// `abstractNumId` and `numId` are one past the largest in use (`numId` 0 is reserved for
    /// "no numbering").
    pub fn ensure_numbering(&mut self, kind: ListKind) -> u32 {
        let numbering = self.body.numbering.get_or_insert_with(Default::default);
        let existing = numbering.nums.iter().find_map(|num| {
            numbering
                .level_for(num.num_id, 0)
                .filter(|lvl| list_kind_of(lvl) == Some(kind))
                .map(|_| num.num_id)
        });
        if let Some(num_id) = existing {
            return num_id;
        }
        let abstract_num_id = numbering
            .abstract_nums
            .iter()
            .map(|a| a.abstract_num_id)
            .max()
            .unwrap_or(0)
            + 1;
        let num_id = numbering.nums.iter().map(|n| n.num_id).max().unwrap_or(0) + 1;
        numbering
            .abstract_nums
            .push(list_abstract_num(abstract_num_id, kind));
        numbering.nums.push(DocxNum {
            num_id,
            abstract_num_id,
            level_overrides: vec![],
        });
        num_id
    }

    /// The block at `para` as a paragraph, with the list ops' error cases.
    fn list_paragraph_mut(&mut self, para: usize) -> Result<&mut DocxParagraph, DocOpError> {
        match self.body.blocks.get_mut(para) {
            Some(DocxBlock::Paragraph(p)) => Ok(p),
            Some(DocxBlock::Table(_)) => Err(DocOpError::OutOfRange(format!(
                "block {para} is a table, not a paragraph"
            ))),
            Some(DocxBlock::Image(_)) => Err(DocOpError::Invalid(
                "Cannot operate on an image block".to_string(),
            )),
            None => Err(DocOpError::OutOfRange(format!("paragraph {para}"))),
        }
    }
}

/// Which ribbon list kind a numbering level renders as: a bullet glyph, a counter, or
/// nothing at all (`numFmt` `none` — a definition no `SetList` reuses).
fn list_kind_of(level: &DocxNumLevel) -> Option<ListKind> {
    match level.num_fmt.as_deref() {
        Some("bullet") => Some(ListKind::Bullet),
        Some("none") | None => None,
        Some(_) => Some(ListKind::Number),
    }
}

/// A Word-style multilevel definition for `kind`: nine levels, each indented a step further
/// with a hanging gutter for its marker.
fn list_abstract_num(abstract_num_id: u32, kind: ListKind) -> DocxAbstractNum {
    let levels = (0..=u32::from(MAX_LIST_LEVEL))
        .map(|ilvl| {
            let (num_fmt, lvl_text) = match kind {
                ListKind::Bullet => (
                    "bullet",
                    BULLET_GLYPHS[ilvl as usize % BULLET_GLYPHS.len()].to_string(),
                ),
                ListKind::Number => {
                    let (fmt, suffix) = NUMBER_FORMATS[ilvl as usize];
                    (fmt, format!("%{}{}", ilvl + 1, suffix))
                }
            };
            DocxNumLevel {
                ilvl,
                start: None,
                num_fmt: Some(num_fmt.to_string()),
                lvl_text: Some(lvl_text),
                lvl_jc: Some("left".to_string()),
                lvl_restart: None,
                p_style: None,
                suff: None,
                is_lgl: false,
                indent_left: Some(LIST_INDENT_BASE + LIST_INDENT_STEP * ilvl as i32),
                indent_hanging: Some(LIST_HANGING),
                indent_first_line: None,
            }
        })
        .collect();
    DocxAbstractNum {
        abstract_num_id,
        multi_level_type: Some("hybridMultilevel".to_string()),
        name: Some(
            match kind {
                ListKind::Bullet => "Bullets",
                ListKind::Number => "Numbers",
            }
            .to_string(),
        ),
        style_link: None,
        num_style_link: None,
        levels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_ooxml::model::{
        DocxBody, DocxNumbering, DocxParagraph, DocxParagraphProperties, DocxRun,
    };

    fn create_test_paragraph(text: &str) -> DocxParagraph {
        DocxParagraph {
            style_id: None,
            properties: DocxParagraphProperties::default(),
            runs: vec![DocxRun {
                text: text.to_string(),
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
            section_properties: None,
            ..Default::default()
        }
    }

    fn list_props(body: &DocxBody, para: usize) -> (Option<u32>, Option<u8>) {
        match &body.blocks[para] {
            DocxBlock::Paragraph(p) => (p.properties.num_id, p.properties.ilvl),
            _ => panic!("expected Paragraph block"),
        }
    }

    #[test]
    fn test_set_list_level() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        let result = model.list_apply_set_level(0, 1, 5);
        assert!(result.is_ok());

        let inverse = result.unwrap();
        match inverse {
            DocOp::SetListLevel {
                para: 0,
                level: 0,
                num_id: 0,
            } => {}
            _ => panic!("Expected inverse SetListLevel with level=0, num_id=0"),
        }

        // Check that the paragraph has the new list level
        assert_eq!(list_props(&body, 0), (Some(5), Some(1)));
    }

    #[test]
    fn test_set_list_level_out_of_range() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));

        {
            let mut model = DocModel { body: &mut body };

            let result = model.list_apply_set_level(5, 1, 5);
            assert!(result.is_err());
            match result.unwrap_err() {
                DocOpError::OutOfRange(_) => {}
                _ => panic!("Expected OutOfRange error"),
            }
            // A level Word has no definition for is refused, and nothing changes.
            assert_eq!(
                model.list_apply_set_level(0, MAX_LIST_LEVEL + 1, 5),
                Err(DocOpError::Invalid("list level 9 (max 8)".to_string()))
            );
        }
        assert_eq!(list_props(&body, 0), (None, None));
    }

    #[test]
    fn test_set_list_level_roundtrip() {
        let mut body = DocxBody::new();

        // Create a paragraph with existing list properties
        let mut para = create_test_paragraph("First");
        para.properties.num_id = Some(5);
        para.properties.ilvl = Some(1);
        body.push_paragraph(para);

        {
            let mut model = DocModel { body: &mut body };
            // Set list level to new values
            let op1 = model.list_apply_set_level(0, 2, 10);
            assert!(op1.is_ok());
        }

        // Verify the new values are set (model is dropped, so we can access body)
        assert_eq!(list_props(&body, 0), (Some(10), Some(2)));

        // Apply inverse
        let inverse_op = DocOp::SetListLevel {
            para: 0,
            level: 1,
            num_id: 5,
        };
        {
            let mut model = DocModel { body: &mut body };
            let op2 = model.apply(&inverse_op);
            assert!(op2.is_ok());
        }

        // Check that we're back to the original state
        assert_eq!(list_props(&body, 0), (Some(5), Some(1)));
    }

    /// `numId 0` is OOXML's "no numbering": the paragraph is plain in the model (no numPr is
    /// written for it), and the inverse brings its list back exactly.
    #[test]
    fn set_list_level_zero_ends_the_list() {
        let mut body = DocxBody::new();
        let mut para = create_test_paragraph("item");
        para.properties.num_id = Some(7);
        para.properties.ilvl = Some(2);
        body.push_paragraph(para);
        macro_rules! apply {
            ($op:expr) => {{
                let op: DocOp = $op;
                DocModel { body: &mut body }.apply(&op).unwrap()
            }};
        }

        let inverse = apply!(DocOp::SetListLevel {
            para: 0,
            level: 0,
            num_id: 0,
        });
        assert_eq!(list_props(&body, 0), (None, None));
        assert_eq!(
            inverse,
            DocOp::SetListLevel {
                para: 0,
                level: 2,
                num_id: 7
            }
        );
        apply!(inverse);
        assert_eq!(list_props(&body, 0), (Some(7), Some(2)));

        // The inverse recorded for a paragraph that was plain carries numId 0: undoing the
        // list ends it again instead of pinning a numId 0 onto the paragraph.
        apply!(DocOp::SetListLevel {
            para: 0,
            level: 0,
            num_id: 0,
        });
        let inv = apply!(DocOp::SetListLevel {
            para: 0,
            level: 3,
            num_id: 9,
        });
        assert_eq!(list_props(&body, 0), (Some(9), Some(3)));
        assert_eq!(
            inv,
            DocOp::SetListLevel {
                para: 0,
                level: 0,
                num_id: 0
            }
        );
        apply!(inv);
        assert_eq!(list_props(&body, 0), (None, None));
    }

    /// SetList on a document without numbering.xml creates the definition through the engine,
    /// and Bullets then Numbering are two lists whose undo leaves plain paragraphs.
    #[test]
    fn set_list_creates_the_definition_and_undoes_to_plain() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("one"));
        body.push_paragraph(create_test_paragraph("two"));
        assert!(body.numbering.is_none());

        let inv_bullet = DocModel { body: &mut body }
            .apply(&DocOp::SetList {
                para: 0,
                list: ListKind::Bullet,
                level: 0,
            })
            .unwrap();
        assert_eq!(list_props(&body, 0), (Some(1), Some(0)));
        let numbering = body.numbering.as_ref().expect("numbering created");
        assert_eq!(numbering.nums.len(), 1);
        assert_eq!(numbering.abstract_nums.len(), 1);
        let bullet_level = numbering.level_for(1, 0).unwrap();
        assert_eq!(bullet_level.num_fmt.as_deref(), Some("bullet"));
        assert_eq!(bullet_level.lvl_text.as_deref(), Some("\u{2022}"));
        assert_eq!(
            numbering.level_for(1, 1).unwrap().lvl_text.as_deref(),
            Some("\u{25E6}")
        );
        assert_eq!(
            numbering.level_for(1, 2).unwrap().lvl_text.as_deref(),
            Some("\u{25AA}")
        );
        assert_eq!(
            list_kind_of(numbering.level_for(1, 0).unwrap()),
            Some(ListKind::Bullet)
        );
        assert_eq!(
            inv_bullet,
            DocOp::SetListLevel {
                para: 0,
                level: 0,
                num_id: 0
            }
        );

        // The second paragraph joins the SAME bullet list: no second definition is minted.
        DocModel { body: &mut body }
            .apply(&DocOp::SetList {
                para: 1,
                list: ListKind::Bullet,
                level: 1,
            })
            .unwrap();
        assert_eq!(list_props(&body, 1), (Some(1), Some(1)));
        assert_eq!(body.numbering.as_ref().unwrap().nums.len(), 1);

        // Numbering is another definition, with counters.
        let inv_number = DocModel { body: &mut body }
            .apply(&DocOp::SetList {
                para: 0,
                list: ListKind::Number,
                level: 0,
            })
            .unwrap();
        assert_eq!(list_props(&body, 0), (Some(2), Some(0)));
        let numbering = body.numbering.as_ref().unwrap();
        assert_eq!(numbering.nums.len(), 2);
        assert_eq!(numbering.abstract_nums.len(), 2);
        let number_level = numbering.level_for(2, 0).unwrap();
        assert_eq!(number_level.num_fmt.as_deref(), Some("decimal"));
        assert_eq!(number_level.lvl_text.as_deref(), Some("%1."));
        assert_eq!(
            numbering.level_for(2, 1).unwrap().lvl_text.as_deref(),
            Some("%2.")
        );
        assert_eq!(list_kind_of(number_level), Some(ListKind::Number));
        assert_eq!(
            inv_number,
            DocOp::SetListLevel {
                para: 0,
                level: 0,
                num_id: 1
            }
        );

        // Undo: back to the bullet, then back to plain.
        DocModel { body: &mut body }.apply(&inv_number).unwrap();
        assert_eq!(list_props(&body, 0), (Some(1), Some(0)));
        DocModel { body: &mut body }.apply(&inv_bullet).unwrap();
        assert_eq!(list_props(&body, 0), (None, None));
    }

    /// A foreign document keeps its own numbering: Bullets reuses the document's bullet
    /// definition, and undo restores the exact foreign numId and level.
    #[test]
    fn set_list_reuses_a_foreign_definition_and_undoes_exactly() {
        let mut body = DocxBody::new();
        let mut para = create_test_paragraph("foreign");
        para.properties.num_id = Some(42);
        para.properties.ilvl = Some(2);
        body.push_paragraph(para);
        body.numbering = Some(DocxNumbering {
            abstract_nums: vec![DocxAbstractNum {
                abstract_num_id: 100,
                levels: vec![DocxNumLevel {
                    ilvl: 0,
                    num_fmt: Some("lowerRoman".into()),
                    lvl_text: Some("%1.".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            nums: vec![DocxNum {
                num_id: 42,
                abstract_num_id: 100,
                level_overrides: vec![],
            }],
        });

        {
            let mut model = DocModel { body: &mut body };
            assert_eq!(model.ensure_numbering(ListKind::Number), 42);
            assert_eq!(
                model.ensure_numbering(ListKind::Bullet),
                43,
                "a numId one past the largest in use"
            );
            assert_eq!(model.ensure_numbering(ListKind::Bullet), 43, "minted once");
        }
        let numbering = body.numbering.as_ref().unwrap();
        assert_eq!(numbering.abstract_nums.last().unwrap().abstract_num_id, 101);
        assert_eq!(numbering.abstract_nums.len(), 2);

        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::SetList {
                para: 0,
                list: ListKind::Bullet,
                level: 0,
            })
            .unwrap();
        assert_eq!(list_props(&body, 0), (Some(43), Some(0)));
        assert_eq!(
            inverse,
            DocOp::SetListLevel {
                para: 0,
                level: 2,
                num_id: 42
            }
        );
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(list_props(&body, 0), (Some(42), Some(2)));
    }

    #[test]
    fn set_list_rejects_bad_targets_without_touching_numbering() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.blocks.push(DocxBlock::Table(Default::default()));

        let mut model = DocModel { body: &mut body };
        assert!(matches!(
            model.apply(&DocOp::SetList {
                para: 5,
                list: ListKind::Bullet,
                level: 0,
            }),
            Err(DocOpError::OutOfRange(_))
        ));
        assert!(matches!(
            model.apply(&DocOp::SetList {
                para: 1,
                list: ListKind::Bullet,
                level: 0,
            }),
            Err(DocOpError::OutOfRange(_))
        ));
        assert_eq!(
            model.apply(&DocOp::SetList {
                para: 0,
                list: ListKind::Bullet,
                level: MAX_LIST_LEVEL + 1,
            }),
            Err(DocOpError::Invalid("list level 9 (max 8)".to_string()))
        );
        // Nothing was minted for a refused op.
        assert!(body.numbering.is_none());
    }

    /// Save → reopen: the created definition rides in word/numbering.xml, and the reopened
    /// document is the same list.
    #[test]
    fn set_list_survives_save_and_reopen() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("one"));
        body.push_paragraph(create_test_paragraph("two"));
        {
            let mut model = DocModel { body: &mut body };
            model
                .apply(&DocOp::SetList {
                    para: 0,
                    list: ListKind::Number,
                    level: 0,
                })
                .unwrap();
            model
                .apply(&DocOp::SetList {
                    para: 1,
                    list: ListKind::Number,
                    level: 0,
                })
                .unwrap();
        }
        let doc = wo_ooxml::model::OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: vec![],
            main_part: Some("word/document.xml".into()),
            shared_strings: vec![],
            part_count: 0,
            core_properties: Default::default(),
            relationships: vec![],
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        };
        let bytes = wo_ooxml::OoxmlSerializer::new()
            .serialize(&doc)
            .expect("serializes");
        let reopened = wo_ooxml::OoxmlParser::new()
            .parse(&bytes)
            .expect("re-parses")
            .docx_body
            .expect("body");
        assert_eq!(list_props(&reopened, 0), (Some(1), Some(0)));
        assert_eq!(list_props(&reopened, 1), (Some(1), Some(0)));
        assert_eq!(reopened.numbering, body.numbering);
    }
}

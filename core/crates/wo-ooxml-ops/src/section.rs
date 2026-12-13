//! Section operations for DOCX document mutation

use super::ops::{DocModel, DocOp, DocOpError};
use wo_ooxml::model::{DocxBlock, DocxParagraph, SectPrGeometry, SectionProperties};

impl<'a> DocModel<'a> {
    /// Apply InsertSectionBreak operation.
    /// Inserts a section break after the specified paragraph by setting section properties
    /// on the next paragraph. If there is no next paragraph, creates a new empty one.
    /// The `cols` parameter specifies the number of columns for the new section.
    pub fn section_apply_insert_break(
        &mut self,
        after_para: usize,
        cols: u8,
    ) -> Result<DocOp, DocOpError> {
        if after_para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("after_para {}", after_para)));
        }

        // Check if we're inserting at the end (need to create a new paragraph)
        if after_para + 1 == self.body.blocks.len() {
            // Create a new paragraph with the section properties
            let section_props = SectionProperties {
                header_first: None,
                header_even: None,
                header: None,
                footer_first: None,
                footer_even: None,
                footer: None,
                cols: Some(cols),
            };

            let new_para = DocxParagraph {
                style_id: None,
                properties: Default::default(),
                runs: vec![],
                section_properties: Some(section_props),
                raw_ppr: None,
                ..Default::default()
            };

            self.body.blocks.push(DocxBlock::Paragraph(new_para));

            // Return inverse: DeleteParagraph for the newly created paragraph
            Ok(DocOp::DeleteParagraph {
                para: after_para + 1,
            })
        } else {
            // Insert section properties on the next block (if it's a paragraph)
            let next_block = &mut self.body.blocks[after_para + 1];

            let section_props = match next_block {
                DocxBlock::Paragraph(p) => {
                    // Get existing section properties for inverse

                    p.section_properties.replace(SectionProperties {
                        header_first: None,
                        header_even: None,
                        header: None,
                        footer_first: None,
                        footer_even: None,
                        footer: None,
                        cols: Some(cols),
                    })
                }
                DocxBlock::Table(_) => {
                    // Cannot insert section break before a table
                    return Err(DocOpError::Invalid("Cannot insert section break before a table. Insert after the table instead.".to_string()));
                }
                DocxBlock::Image(_) => {
                    // Cannot insert section break before an image
                    return Err(DocOpError::Invalid("Cannot insert section break before an image. Insert after the image instead.".to_string()));
                }
            };

            // Return inverse: Set section properties back to old value
            // For now, we return a simplified inverse
            Ok(DocOp::InsertSectionBreak {
                after_para,
                cols: section_props.and_then(|s| s.cols).unwrap_or(1),
            })
        }
    }

    /// Apply SetPageLayout: `geometry` becomes the body's page (`w:pgSz` + `w:pgMar`,
    /// written complete). The inverse carries the geometry that was — Word's
    /// new-document defaults when the body had no page setup to read, so Undo still
    /// leaves a page where the document had none.
    pub fn section_apply_set_page_layout(
        &mut self,
        geometry: SectPrGeometry,
    ) -> Result<DocOp, DocOpError> {
        let before = self.body.page_geometry_tw().unwrap_or_default();
        self.body.set_page_geometry_tw(&geometry);
        Ok(DocOp::SetPageLayout { geometry: before })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{MarginPreset, Orientation, PageSetup, PaperSize};
    use wo_ooxml::model::{DocxBody, DocxParagraph, DocxParagraphProperties, DocxRun};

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

    #[test]
    fn test_insert_section_break_at_end() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        let result = model.section_apply_insert_break(1, 2);
        assert!(result.is_ok());

        let inverse = result.unwrap();
        match inverse {
            DocOp::DeleteParagraph { para: 2 } => {}
            _ => panic!("Expected DeleteParagraph as inverse"),
        }

        // Check that a new paragraph was added with section properties
        assert_eq!(body.blocks.len(), 3);
        match &body.blocks[2] {
            DocxBlock::Paragraph(p) => {
                assert!(p.section_properties.is_some());
                assert_eq!(p.section_properties.as_ref().unwrap().cols, Some(2));
            }
            _ => panic!("Expected Paragraph block"),
        }
    }

    // ── Layout › Margins, Orientation, Size ───────────────────────────────────────────────────

    const A4_PORTRAIT: &str = r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;

    fn apply(model: &mut DocModel<'_>, op: DocOp) -> DocOp {
        model.apply(&op).expect("the op applies")
    }

    #[test]
    fn a_page_layout_is_written_complete_and_its_inverse_is_the_geometry_that_was() {
        let mut body = DocxBody::new();
        body.raw_sect_pr = Some(A4_PORTRAIT.to_string());
        let before = body.page_geometry_tw().expect("the file's geometry");
        let mut model = DocModel { body: &mut body };

        let wide = apply(
            &mut model,
            DocOp::SetPageLayout {
                geometry: PageSetup::Margins(MarginPreset::Wide).apply(before),
            },
        );
        assert_eq!(wide, DocOp::SetPageLayout { geometry: before });
        let after = model.body.page_geometry_tw().expect("written");
        assert_eq!(
            (after.top, after.bottom, after.left, after.right),
            (2880, 2880, 2880, 2880)
        );
        // The paper and the orientation stay; the header/footer distances stay.
        assert_eq!(
            (after.w, after.h, after.header, after.footer, after.gutter),
            (11906, 16838, 720, 720, 0)
        );
        // Written the way Word writes it: orient stated, all seven margins present.
        let raw = model.body.raw_sect_pr.as_deref().expect("sectPr");
        assert!(
            raw.contains(r#"<w:pgSz w:w="11906" w:h="16838" w:orient="portrait"/>"#),
            "{raw}"
        );
        assert!(
            raw.contains(r#" w:header="720" w:footer="720" w:gutter="0"/>"#),
            "{raw}"
        );
        assert!(model.body.page_setup_complete());

        // Undo writes the geometry that was, and is itself undone by the same op.
        let again = apply(&mut model, wide);
        assert_eq!(model.body.page_geometry_tw(), Some(before));
        apply(&mut model, again);
        assert_eq!(model.body.page_geometry_tw(), Some(after));
    }

    #[test]
    fn a_body_without_a_page_setup_gains_one_and_undo_leaves_word_s_defaults() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        let mut model = DocModel { body: &mut body };

        let inverse = apply(
            &mut model,
            DocOp::SetPageLayout {
                geometry: PageSetup::Size(PaperSize::Letter).apply(SectPrGeometry::default()),
            },
        );
        assert_eq!(
            inverse,
            DocOp::SetPageLayout {
                geometry: SectPrGeometry::default()
            }
        );
        let raw = model
            .body
            .raw_sect_pr
            .as_deref()
            .expect("a sectPr was written");
        assert!(
            raw.starts_with("<w:sectPr><w:pgSz ") && raw.ends_with("</w:sectPr>"),
            "{raw}"
        );
        assert_eq!(
            model.body.page_geometry_tw(),
            Some(SectPrGeometry::default())
        );
    }

    #[test]
    fn the_presets_carry_word_s_numbers() {
        assert_eq!(PaperSize::A4.twips(), (11906, 16838));
        assert_eq!(PaperSize::Letter.twips(), (12240, 15840));
        assert_eq!(MarginPreset::Normal.twips(), 1440);
        assert_eq!(MarginPreset::Wide.twips(), 2880);
    }

    #[test]
    fn a_choice_sets_its_own_aspect_and_leaves_the_others() {
        let a4 = SectPrGeometry {
            w: 11906,
            h: 16838,
            ..SectPrGeometry::default()
        };
        let a4_landscape = PageSetup::Orientation(Orientation::Landscape).apply(a4);
        assert_eq!((a4_landscape.w, a4_landscape.h), (16838, 11906));
        assert_eq!(a4_landscape.top, a4.top);
        assert_eq!(Orientation::of(&a4_landscape), Orientation::Landscape);
        // Turned back, the page is what it was.
        assert_eq!(
            PageSetup::Orientation(Orientation::Portrait).apply(a4_landscape),
            a4
        );

        // A Letter page keeps the landscape it had.
        let letter_landscape = PageSetup::Size(PaperSize::Letter).apply(a4_landscape);
        assert_eq!((letter_landscape.w, letter_landscape.h), (15840, 12240));
        assert_eq!(
            PageSetup::Size(PaperSize::Letter).apply(a4),
            SectPrGeometry::default()
        );
        assert_eq!(PaperSize::of(&letter_landscape), Some(PaperSize::Letter));
        assert_eq!(PaperSize::of(&a4), Some(PaperSize::A4));
        assert_eq!(
            PaperSize::of(&SectPrGeometry {
                w: 10000,
                h: 10000,
                ..a4
            }),
            None
        );

        // Wide margins change the margins only; a custom margin is no preset.
        let wide = PageSetup::Margins(MarginPreset::Wide).apply(a4);
        assert_eq!(
            (wide.top, wide.bottom, wide.left, wide.right),
            (2880, 2880, 2880, 2880)
        );
        assert_eq!((wide.w, wide.h, wide.header), (a4.w, a4.h, a4.header));
        assert_eq!(MarginPreset::of(&wide), Some(MarginPreset::Wide));
        assert_eq!(MarginPreset::of(&a4), Some(MarginPreset::Normal));
        assert_eq!(MarginPreset::of(&SectPrGeometry { left: 1800, ..a4 }), None);
    }

    #[test]
    fn a_page_layout_is_a_body_thing_not_a_cell_op() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        let mut model = DocModel { body: &mut body };
        let err = model
            .apply(&DocOp::InCell {
                table: 0,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::SetPageLayout {
                    geometry: SectPrGeometry::default(),
                }),
            })
            .expect_err("no page inside a cell");
        assert!(matches!(err, DocOpError::Invalid(_)), "{err:?}");
    }

    #[test]
    fn test_insert_section_break_in_middle() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));
        body.push_paragraph(create_test_paragraph("Third"));

        let mut model = DocModel { body: &mut body };

        let result = model.section_apply_insert_break(0, 3);
        assert!(result.is_ok());

        // Check that the second paragraph now has section properties
        match &body.blocks[1] {
            DocxBlock::Paragraph(p) => {
                assert!(p.section_properties.is_some());
                assert_eq!(p.section_properties.as_ref().unwrap().cols, Some(3));
            }
            _ => panic!("Expected Paragraph block"),
        }
    }
}

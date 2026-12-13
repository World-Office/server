//! Image operations for DOCX document mutation

use super::ops::{DocModel, DocOp, DocOpError, WrapMode};
use wo_ooxml::model::{DocxBlock, DocxImage};

impl<'a> DocModel<'a> {
    pub fn image_apply_insert(
        &mut self,
        after_para: usize,
        bytes: Vec<u8>,
        width_emu: u32,
        height_emu: u32,
        wrap: WrapMode,
    ) -> Result<DocOp, DocOpError> {
        if after_para > self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!(
                "after_para {} exceeds body length {}",
                after_para,
                self.body.blocks.len()
            )));
        }

        let image = DocxImage {
            bytes,
            width_emu,
            height_emu,
            wrap_mode: wrap.as_name().to_string(),
            float: None,
        };

        if after_para == self.body.blocks.len() {
            self.body.blocks.push(DocxBlock::Image(image));
        } else {
            let insert_at = after_para + 1;
            self.body.blocks.insert(insert_at, DocxBlock::Image(image));
        }

        Ok(DocOp::DeleteParagraph {
            para: after_para + 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn test_insert_image_at_end() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        let image_bytes = vec![1, 2, 3, 4, 5];
        let result = model.image_apply_insert(1, image_bytes.clone(), 1000, 2000, WrapMode::Inline);

        assert!(result.is_ok());
        let inverse = result.unwrap();

        match inverse {
            DocOp::DeleteParagraph { para } => assert_eq!(para, 2),
            _ => panic!("Expected DeleteParagraph as inverse"),
        }

        assert_eq!(body.blocks.len(), 3);

        match &body.blocks[2] {
            DocxBlock::Image(img) => {
                assert_eq!(img.bytes, image_bytes);
                assert_eq!(img.width_emu, 1000);
                assert_eq!(img.height_emu, 2000);
                assert_eq!(img.wrap_mode, "inline");
            }
            _ => panic!("Expected Image block at position 2"),
        }
    }

    #[test]
    fn test_insert_image_in_middle() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));
        body.push_paragraph(create_test_paragraph("Third"));

        let mut model = DocModel { body: &mut body };

        let image_bytes = vec![10, 20, 30];
        let result = model.image_apply_insert(1, image_bytes.clone(), 500, 600, WrapMode::Square);

        assert!(result.is_ok());
        let inverse = result.unwrap();

        match inverse {
            DocOp::DeleteParagraph { para } => assert_eq!(para, 2),
            _ => panic!("Expected DeleteParagraph as inverse"),
        }

        assert_eq!(body.blocks.len(), 4);

        match &body.blocks[2] {
            DocxBlock::Image(img) => {
                assert_eq!(img.bytes, image_bytes);
                assert_eq!(img.width_emu, 500);
                assert_eq!(img.height_emu, 600);
                assert_eq!(img.wrap_mode, "square");
            }
            _ => panic!("Expected Image block at position 2"),
        }

        match &body.blocks[3] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Third");
            }
            _ => panic!("Expected Paragraph block at position 3"),
        }
    }

    fn text_of(body: &DocxBody, i: usize) -> &str {
        match &body.blocks[i] {
            DocxBlock::Paragraph(p) => p.runs[0].text.as_str(),
            other => panic!("expected a paragraph at {i}, got {other:?}"),
        }
    }

    #[test]
    fn test_insert_image_inverse_takes_the_picture_out_and_redo_brings_it_back() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));
        body.push_paragraph(create_test_paragraph("Third"));

        let image_bytes = vec![0x89, b'P', b'N', b'G', 7, 8, 9];
        let inverse = DocModel { body: &mut body }
            .image_apply_insert(
                1,
                image_bytes.clone(),
                120 * 9525,
                80 * 9525,
                WrapMode::Square,
            )
            .unwrap();

        // Undo: the inverse is a DeleteParagraph of the image block — it must be appliable,
        // and its own inverse carries the picture back.
        let redo = match (DocModel { body: &mut body }).apply(&inverse) {
            Ok(op @ DocOp::InsertImage { .. }) => {
                let summary = match &op {
                    DocOp::InsertImage {
                        after_para,
                        bytes,
                        width_emu,
                        height_emu,
                        wrap,
                    } => (*after_para, bytes.clone(), *width_emu, *height_emu, *wrap),
                    other => panic!("expected an InsertImage inverse, got {other:?}"),
                };
                assert_eq!(
                    summary,
                    (
                        1,
                        image_bytes.clone(),
                        120 * 9525,
                        80 * 9525,
                        WrapMode::Square
                    )
                );
                op
            }
            other => panic!("expected an InsertImage inverse, got {other:?}"),
        };
        assert!(matches!(inverse, DocOp::DeleteParagraph { para: 2 }));
        assert_eq!(body.blocks.len(), 3);
        assert_eq!(text_of(&body, 0), "First");
        assert_eq!(text_of(&body, 1), "Second");
        assert_eq!(text_of(&body, 2), "Third");

        // Redo: the picture is back where it was, byte for byte, at its size, with its wrap.
        let redo_inverse = DocModel { body: &mut body }.apply(&redo).unwrap();
        assert!(matches!(redo_inverse, DocOp::DeleteParagraph { para: 2 }));
        assert_eq!(body.blocks.len(), 4);
        match &body.blocks[2] {
            DocxBlock::Image(img) => {
                assert_eq!(img.bytes, image_bytes);
                assert_eq!(img.width_emu, 120 * 9525);
                assert_eq!(img.height_emu, 80 * 9525);
                assert_eq!(img.wrap_mode, "square");
            }
            _ => panic!("Expected Image block at position 2"),
        }
    }

    #[test]
    fn test_insert_image_at_the_end_undo_redo() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("Only"));

        let inverse = DocModel { body: &mut body }
            .image_apply_insert(0, vec![1, 2, 3], 9525, 9525, WrapMode::Inline)
            .unwrap();
        assert_eq!(body.blocks.len(), 2);
        let redo = DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(body.blocks.len(), 1);
        assert!(matches!(&body.blocks[0], DocxBlock::Paragraph(_)));
        DocModel { body: &mut body }.apply(&redo).unwrap();
        assert_eq!(body.blocks.len(), 2);
        assert!(matches!(&body.blocks[1], DocxBlock::Image(_)));
    }

    #[test]
    fn test_wrap_mode_round_trips_through_its_name() {
        for (mode, name) in [
            (WrapMode::Inline, "inline"),
            (WrapMode::Square, "square"),
            (WrapMode::Tight, "tight"),
            (WrapMode::Through, "through"),
            (WrapMode::TopBottom, "topBottom"),
            (WrapMode::Behind, "behind"),
            (WrapMode::InFront, "inFront"),
        ] {
            assert_eq!(mode.as_name(), name);
            assert_eq!(WrapMode::from_name(name), mode);
        }
        assert_eq!(WrapMode::from_name("something else"), WrapMode::Inline);
    }

    #[test]
    fn test_insert_image_out_of_range() {
        let mut body = DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));

        let mut model = DocModel { body: &mut body };

        let result = model.image_apply_insert(5, vec![1, 2, 3], 100, 100, WrapMode::Inline);

        assert!(result.is_err());
        match result.unwrap_err() {
            DocOpError::OutOfRange(_) => {}
            _ => panic!("Expected OutOfRange error"),
        }
    }
}

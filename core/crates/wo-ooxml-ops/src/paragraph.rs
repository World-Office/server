//! Paragraph operations for DOCX document mutation

use super::ops::{DocModel, DocOp, DocOpError, WrapMode};
use wo_ooxml::model::{DocxBlock, DocxParagraph, DocxParagraphProperties};

/// What `DeleteParagraph` took out: the block as it was, for the inverse.
// allow: the two block kinds differ in size by nature (a paragraph carries its runs).
#[allow(clippy::large_enum_variant)]
enum Deleted {
    Paragraph(DocxParagraph),
    Image(wo_ooxml::model::DocxImage),
}

impl<'a> DocModel<'a> {
    /// Apply InsertParagraph operation.
    /// Inserts a new paragraph after the specified paragraph index.
    pub fn apply_insert_paragraph(
        &mut self,
        after: usize,
        para: DocxParagraph,
    ) -> Result<DocOp, DocOpError> {
        if after >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("after index {}", after)));
        }

        // Insert after the specified block
        let insert_pos = after + 1;
        self.body
            .blocks
            .insert(insert_pos, DocxBlock::Paragraph(para));

        // Return inverse: DeleteParagraph
        Ok(DocOp::DeleteParagraph { para: insert_pos })
    }

    /// Apply DeleteParagraph operation.
    /// Deletes the paragraph at the specified index.
    ///
    /// An image block goes the same way — it is what `InsertImage`'s inverse names, so Undo of
    /// an inserted picture must be able to take it back out — and comes back through
    /// `InsertImage` with the same bytes, extents and wrap (a float position is not an
    /// `InsertImage` parameter and is not restored). A table stays undeletable here:
    /// `DeleteTable` is its op.
    pub fn apply_delete_paragraph(&mut self, para: usize) -> Result<DocOp, DocOpError> {
        if para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!(
                "paragraph {} (body has {} blocks)",
                para,
                self.body.blocks.len()
            )));
        }

        // Cannot delete the last paragraph
        if self.body.blocks.len() == 1 {
            return Err(DocOpError::EmptyBody);
        }

        let block = &self.body.blocks[para];
        let deleted = match block {
            DocxBlock::Paragraph(p) => Deleted::Paragraph(p.clone()),
            DocxBlock::Table(_) => {
                return Err(DocOpError::Invalid(
                    "Cannot delete a table as a paragraph".to_string(),
                ))
            }
            DocxBlock::Image(img) => Deleted::Image(img.clone()),
        };

        // Remove the paragraph
        self.body.blocks.remove(para);

        // Return the inverse: the block as it was, after the block that preceded it
        // (`InsertImage` lands after `after_para`; before the first block there is no place).
        let after = para.saturating_sub(1);
        Ok(match deleted {
            Deleted::Paragraph(para) => DocOp::InsertParagraph { after, para },
            Deleted::Image(img) => DocOp::InsertImage {
                after_para: after,
                bytes: img.bytes,
                width_emu: img.width_emu,
                height_emu: img.height_emu,
                wrap: WrapMode::from_name(&img.wrap_mode),
            },
        })
    }

    /// Apply SetParagraphProps operation.
    /// Sets the properties of the specified paragraph.
    pub fn apply_set_paragraph_props(
        &mut self,
        para: usize,
        props: DocxParagraphProperties,
    ) -> Result<DocOp, DocOpError> {
        if para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("paragraph {}", para)));
        }

        let block = &mut self.body.blocks[para];
        let paragraph = match block {
            DocxBlock::Paragraph(p) => p,
            DocxBlock::Table(_) => {
                return Err(DocOpError::OutOfRange(format!(
                    "block {} is a table, not a paragraph",
                    para
                )))
            }
            DocxBlock::Image(_) => {
                return Err(DocOpError::Invalid(
                    "Cannot operate on an image block".to_string(),
                ))
            }
        };

        // Get old properties for inverse
        let old_props = std::mem::replace(&mut paragraph.properties, props);

        // Return inverse: SetParagraphProps with old properties
        Ok(DocOp::SetParagraphProps {
            para,
            props: old_props,
        })
    }

    /// Apply SetParagraphStyle operation.
    /// The paragraph's style (`w:pStyle`) becomes `style_id`; `None` is the document's
    /// default style (Word's "Normal"), which OOXML writes as no `w:pStyle` at all. The
    /// paragraph keeps its own properties (alignment, indents, numbering). A verbatim
    /// `w:pPr` captured at parse time has only its `w:pStyle` child rewritten, so everything
    /// else in it survives — and the new style reaches the file the serializer writes.
    pub fn apply_set_paragraph_style(
        &mut self,
        para: usize,
        style_id: Option<String>,
    ) -> Result<DocOp, DocOpError> {
        if para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("paragraph {}", para)));
        }

        let block = &mut self.body.blocks[para];
        let paragraph = match block {
            DocxBlock::Paragraph(p) => p,
            DocxBlock::Table(_) => {
                return Err(DocOpError::OutOfRange(format!(
                    "block {} is a table, not a paragraph",
                    para
                )))
            }
            DocxBlock::Image(_) => {
                return Err(DocOpError::Invalid(
                    "Cannot operate on an image block".to_string(),
                ))
            }
        };

        // Get old style for inverse
        let old_style = std::mem::replace(&mut paragraph.style_id, style_id.clone());
        if let Some(raw) = &paragraph.raw_ppr {
            // A capture that is not a pPr element at all is dropped: the typed model then
            // speaks for the paragraph (its properties are all the model knows).
            paragraph.raw_ppr = raw_ppr_with_style(raw, style_id.as_deref());
        }

        // Return inverse: SetParagraphStyle with the old style
        Ok(DocOp::SetParagraphStyle {
            para,
            style_id: old_style,
        })
    }
}

/// A verbatim `<w:pPr>` with its `w:pStyle` child replaced by `style_id` (`None` removes
/// it). Every other child is kept byte for byte, whatever namespace prefix the document
/// used; `None` when `raw` is not a `pPr` element. Setting a style on a capture without
/// one inserts it first (the schema position of `w:pStyle`), so the inverse — the old
/// style, or its absence — restores the capture as it was.
fn raw_ppr_with_style(raw: &str, style_id: Option<&str>) -> Option<String> {
    let open_end = raw.find('>')?;
    if !raw.starts_with('<') || raw[1..].starts_with('/') {
        return None;
    }
    let name: &str = raw[1..]
        .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .next()?;
    let prefix = name.strip_suffix("pPr")?;
    let self_closing = raw[..=open_end].ends_with("/>");
    let pstyle = format!("<{prefix}pStyle");
    let mut out = String::with_capacity(raw.len() + pstyle.len() + 8);
    if self_closing {
        // `<w:pPr/>`: nothing to keep inside it.
        out.push_str(&raw[..open_end - 1]);
        out.push('>');
    } else {
        out.push_str(&raw[..=open_end]);
    }
    if let Some(id) = style_id {
        out.push_str(&pstyle);
        out.push_str(&format!(" {prefix}val=\"{}\"/>", escape_xml_text(id)));
    }
    if self_closing {
        out.push_str(&format!("</{prefix}pPr>"));
        return Some(out);
    }
    // Copy the children, leaving out a `w:pStyle` that is already there.
    let rest = &raw[open_end + 1..];
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = rest[at..].find(&pstyle) {
        let start = at + found;
        let after = start + pstyle.len();
        let delim = rest[after..].chars().next()?;
        if delim != '/' && delim != '>' && !delim.is_whitespace() {
            // Another element whose name merely starts with "pStyle".
            at = after;
            continue;
        }
        out.push_str(&rest[from..start]);
        // The element runs to its `>`: self-closing (whatever attributes it carries) or
        // paired with a closing tag.
        let gt = after + rest[after..].find('>')?;
        let end = if rest[..gt].ends_with('/') {
            gt + 1
        } else {
            let close = format!("</{prefix}pStyle>");
            gt + 1 + rest[gt + 1..].find(&close)? + close.len()
        };
        from = end;
        break;
    }
    out.push_str(&rest[from..]);
    Some(out)
}

/// The five characters an attribute value must not carry raw (same set as the serializer).
fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_ooxml::model::{DocxParagraphProperties, DocxRun};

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

    // ========================================================================
    // InsertParagraph tests
    // ========================================================================

    #[test]
    fn test_insert_paragraph_after_first() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        let new_para = create_test_paragraph("New");
        let op = DocOp::InsertParagraph {
            after: 0,
            para: new_para,
        };
        let inverse = model.apply(&op).unwrap();

        assert_eq!(body.blocks.len(), 3);

        match (&body.blocks[0], &body.blocks[1], &body.blocks[2]) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2), DocxBlock::Paragraph(p3)) => {
                assert_eq!(p1.runs[0].text, "First");
                assert_eq!(p2.runs[0].text, "New");
                assert_eq!(p3.runs[0].text, "Second");
            }
            _ => panic!("Expected three paragraphs"),
        }

        // Check inverse
        if let DocOp::DeleteParagraph { para: p } = inverse {
            assert_eq!(p, 1);
        } else {
            panic!("Expected DeleteParagraph inverse");
        }
    }

    #[test]
    fn test_insert_paragraph_at_end() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));

        let mut model = DocModel { body: &mut body };

        let new_para = create_test_paragraph("Last");
        let op = DocOp::InsertParagraph {
            after: 0,
            para: new_para,
        };
        let _inverse = model.apply(&op).unwrap();

        assert_eq!(body.blocks.len(), 2);

        match (&body.blocks[0], &body.blocks[1]) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                assert_eq!(p1.runs[0].text, "First");
                assert_eq!(p2.runs[0].text, "Last");
            }
            _ => panic!("Expected two paragraphs"),
        }
    }

    // ========================================================================
    // DeleteParagraph tests
    // ========================================================================

    #[test]
    fn test_delete_paragraph_middle() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));
        body.push_paragraph(create_test_paragraph("Third"));

        let mut model = DocModel { body: &mut body };

        let op = DocOp::DeleteParagraph { para: 1 };
        let inverse = model.apply(&op).unwrap();

        assert_eq!(body.blocks.len(), 2);

        match (&body.blocks[0], &body.blocks[1]) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                assert_eq!(p1.runs[0].text, "First");
                assert_eq!(p2.runs[0].text, "Third");
            }
            _ => panic!("Expected two paragraphs"),
        }

        // Check inverse
        if let DocOp::InsertParagraph { after, para: p } = inverse {
            assert_eq!(after, 0);
            assert_eq!(p.runs[0].text, "Second");
        } else {
            panic!("Expected InsertParagraph inverse");
        }
    }

    #[test]
    fn test_delete_paragraph_last() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        let op = DocOp::DeleteParagraph { para: 1 };
        let _inverse = model.apply(&op).unwrap();

        assert_eq!(body.blocks.len(), 1);

        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "First");
            }
            _ => panic!("Expected one paragraph"),
        }
    }

    #[test]
    fn test_delete_paragraph_last_of_one() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("Only"));

        let mut model = DocModel { body: &mut body };

        let op = DocOp::DeleteParagraph { para: 0 };
        let result = model.apply(&op);

        assert!(result.is_err());
        assert_eq!(body.blocks.len(), 1); // Body unchanged
    }

    #[test]
    fn test_delete_paragraph_first() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        let op = DocOp::DeleteParagraph { para: 0 };
        let inverse = model.apply(&op).unwrap();

        assert_eq!(body.blocks.len(), 1);

        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Second");
            }
            _ => panic!("Expected one paragraph"),
        }

        // Check inverse
        if let DocOp::InsertParagraph { after, para: p } = inverse {
            assert_eq!(after, 0);
            assert_eq!(p.runs[0].text, "First");
        } else {
            panic!("Expected InsertParagraph inverse");
        }
    }

    // ========================================================================
    // SetParagraphProps tests
    // ========================================================================

    #[test]
    fn test_set_paragraph_props() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("Test"));

        let mut model = DocModel { body: &mut body };

        let new_props = DocxParagraphProperties {
            alignment: Some(wo_ooxml::model::TextAlignment::Center),
            ..Default::default()
        };

        let op = DocOp::SetParagraphProps {
            para: 0,
            props: new_props.clone(),
        };
        let inverse = model.apply(&op).unwrap();

        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(
                    p.properties.alignment,
                    Some(wo_ooxml::model::TextAlignment::Center)
                );
            }
            _ => panic!("Expected paragraph"),
        }

        // Check inverse restores old props
        if let DocOp::SetParagraphProps {
            para: p,
            props: old_props,
        } = inverse
        {
            assert_eq!(p, 0);
            assert_eq!(old_props.alignment, None);
        } else {
            panic!("Expected SetParagraphProps inverse");
        }
    }

    // ========================================================================
    // SetParagraphStyle tests
    // ========================================================================

    fn style_of(body: &wo_ooxml::model::DocxBody, para: usize) -> Option<String> {
        match &body.blocks[para] {
            DocxBlock::Paragraph(p) => p.style_id.clone(),
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_set_paragraph_style_and_inverse() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("Plain"));
        let mut para = create_test_paragraph("Styled");
        para.style_id = Some("Heading2".into());
        body.push_paragraph(para);

        assert_eq!(style_of(&body, 0), None);

        // Normal → Heading 1: the style is set, the text and properties stay.
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 0,
                style_id: Some("Heading1".into()),
            })
            .unwrap();
        assert_eq!(style_of(&body, 0).as_deref(), Some("Heading1"));
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Plain");
                assert_eq!(p.properties, DocxParagraphProperties::default());
            }
            _ => panic!("Expected paragraph"),
        }
        assert_eq!(
            inverse,
            DocOp::SetParagraphStyle {
                para: 0,
                style_id: None,
            }
        );

        // Undo: the paragraph is Normal again (no w:pStyle).
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(style_of(&body, 0), None);

        // Heading 2 → Normal: the inverse names Heading 2, and Redo puts it back.
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 1,
                style_id: None,
            })
            .unwrap();
        assert_eq!(style_of(&body, 1), None);
        assert_eq!(
            inverse,
            DocOp::SetParagraphStyle {
                para: 1,
                style_id: Some("Heading2".into()),
            }
        );
        let redo = DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(style_of(&body, 1).as_deref(), Some("Heading2"));
        assert_eq!(
            redo,
            DocOp::SetParagraphStyle {
                para: 1,
                style_id: None,
            }
        );
    }

    #[test]
    fn test_set_paragraph_style_errors() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("Only"));
        let err = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 3,
                style_id: Some("Heading1".into()),
            })
            .unwrap_err();
        assert!(matches!(err, DocOpError::OutOfRange(_)));

        let mut body = body_with_table_block();
        let err = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 1,
                style_id: Some("Heading1".into()),
            })
            .unwrap_err();
        assert!(matches!(err, DocOpError::OutOfRange(_)));
        // The paragraph before the table is untouched.
        assert_eq!(style_of(&body, 0), None);
    }

    fn body_with_table_block() -> wo_ooxml::model::DocxBody {
        use wo_ooxml::model::{DocxTable, DocxTableProperties, DocxTableRow};
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("lead"));
        body.blocks.push(DocxBlock::Table(DocxTable {
            rows: vec![DocxTableRow {
                cells: vec![wo_ooxml::model::DocxTableCell {
                    paragraphs: vec![create_test_paragraph("cell")],
                    column_span: 1,
                    row_span: 1,
                    width: None,
                    shading: None,
                    raw_tc_pr: None,
                }],
                height: None,
                is_header: false,
            }],
            properties: DocxTableProperties::default(),
            raw_tbl_pr: None,
            raw_tbl_grid: None,
        }));
        body
    }

    #[test]
    fn test_set_paragraph_style_rewrites_only_the_pstyle_of_a_verbatim_ppr() {
        let raw = "<w:pPr><w:pStyle w:val=\"Heading2\"/><w:jc w:val=\"center\"/></w:pPr>";
        let mut para = create_test_paragraph("Kept");
        para.style_id = Some("Heading2".into());
        para.raw_ppr = Some(raw.into());
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(para);

        // The typed style and the capture agree afterwards; the other child is untouched.
        let back_to_heading2 = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 0,
                style_id: Some("Heading1".into()),
            })
            .unwrap();
        assert_eq!(
            raw_ppr_of(&body, 0).as_deref(),
            Some("<w:pPr><w:pStyle w:val=\"Heading1\"/><w:jc w:val=\"center\"/></w:pPr>")
        );
        // Normal: the w:pStyle goes, the alignment stays.
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 0,
                style_id: None,
            })
            .unwrap();
        assert_eq!(
            raw_ppr_of(&body, 0).as_deref(),
            Some("<w:pPr><w:jc w:val=\"center\"/></w:pPr>")
        );
        // Undo, step by step: Heading 1 comes back, then the capture is exactly as parsed.
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(
            raw_ppr_of(&body, 0).as_deref(),
            Some("<w:pPr><w:pStyle w:val=\"Heading1\"/><w:jc w:val=\"center\"/></w:pPr>")
        );
        assert_eq!(style_of(&body, 0).as_deref(), Some("Heading1"));
        DocModel { body: &mut body }
            .apply(&back_to_heading2)
            .unwrap();
        assert_eq!(raw_ppr_of(&body, 0).as_deref(), Some(raw));
        assert_eq!(style_of(&body, 0).as_deref(), Some("Heading2"));

        // A capture without a w:pStyle gets one first, and loses it again on undo.
        let bare = "<w:pPr><w:jc w:val=\"both\"/></w:pPr>";
        let mut para = create_test_paragraph("Bare");
        para.raw_ppr = Some(bare.into());
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(para);
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::SetParagraphStyle {
                para: 0,
                style_id: Some("Quote".into()),
            })
            .unwrap();
        assert_eq!(
            raw_ppr_of(&body, 0).as_deref(),
            Some("<w:pPr><w:pStyle w:val=\"Quote\"/><w:jc w:val=\"both\"/></w:pPr>")
        );
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(raw_ppr_of(&body, 0).as_deref(), Some(bare));
    }

    fn raw_ppr_of(body: &wo_ooxml::model::DocxBody, para: usize) -> Option<String> {
        match &body.blocks[para] {
            DocxBlock::Paragraph(p) => p.raw_ppr.clone(),
            _ => panic!("Expected paragraph"),
        }
    }

    /// Save → reopen: the applied style is the `w:pStyle` the file carries, for a paragraph
    /// with a verbatim `w:pPr` (every paragraph of a parsed document) as for one without.
    #[test]
    fn set_paragraph_style_survives_save_and_reopen() {
        let mut body = wo_ooxml::model::DocxBody::new();
        let mut parsed = create_test_paragraph("Aligned");
        parsed.raw_ppr = Some("<w:pPr><w:jc w:val=\"center\"/></w:pPr>".into());
        body.push_paragraph(parsed);
        body.push_paragraph(create_test_paragraph("Plain"));
        {
            let mut model = DocModel { body: &mut body };
            for para in 0..2 {
                model
                    .apply(&DocOp::SetParagraphStyle {
                        para,
                        style_id: Some("Heading1".into()),
                    })
                    .unwrap();
            }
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
        assert_eq!(style_of(&reopened, 0).as_deref(), Some("Heading1"));
        assert_eq!(style_of(&reopened, 1).as_deref(), Some("Heading1"));
        // The alignment the verbatim capture carried is still there.
        match &reopened.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(
                    p.properties.alignment,
                    Some(wo_ooxml::model::TextAlignment::Center)
                );
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_raw_ppr_with_style_shapes() {
        // The namespace prefix is the document's, not assumed.
        assert_eq!(
            raw_ppr_with_style(
                "<ns0:pPr><ns0:jc ns0:val=\"left\"/></ns0:pPr>",
                Some("Title")
            )
            .as_deref(),
            Some("<ns0:pPr><ns0:pStyle ns0:val=\"Title\"/><ns0:jc ns0:val=\"left\"/></ns0:pPr>")
        );
        // A paired (<w:pStyle>…</w:pStyle>) child and whitespace between children.
        assert_eq!(
            raw_ppr_with_style(
                "<w:pPr>\n  <w:pStyle w:val=\"Heading1\"></w:pStyle>\n  <w:keepNext/>\n</w:pPr>",
                None
            )
            .as_deref(),
            Some("<w:pPr>\n  \n  <w:keepNext/>\n</w:pPr>")
        );
        // An empty capture gains the style, and is empty again without one.
        assert_eq!(
            raw_ppr_with_style("<w:pPr/>", Some("Heading1")).as_deref(),
            Some("<w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr>")
        );
        assert_eq!(
            raw_ppr_with_style("<w:pPr/>", None).as_deref(),
            Some("<w:pPr></w:pPr>")
        );
        // Attributes on the opening tag are kept; an element that merely starts with
        // "pStyle" is not the style.
        assert_eq!(
            raw_ppr_with_style(
                "<w:pPr w:rsidR=\"00A1\"><w:pStyleFoo/><w:ind w:left=\"720\"/></w:pPr>",
                Some("Heading2")
            )
            .as_deref(),
            Some("<w:pPr w:rsidR=\"00A1\"><w:pStyle w:val=\"Heading2\"/><w:pStyleFoo/><w:ind w:left=\"720\"/></w:pPr>")
        );
        // Not a pPr capture at all: the caller drops it.
        assert_eq!(raw_ppr_with_style("<w:r><w:t/></w:r>", Some("x")), None);
        assert_eq!(raw_ppr_with_style("", Some("x")), None);
        // A self-closing w:pStyle with attributes is replaced whole.
        assert_eq!(
            raw_ppr_with_style(
                "<w:pPr><w:pStyle w:val=\"Heading1\"/><w:ind w:left=\"720\"/></w:pPr>",
                Some("Title")
            )
            .as_deref(),
            Some("<w:pPr><w:pStyle w:val=\"Title\"/><w:ind w:left=\"720\"/></w:pPr>")
        );
        // A style id never carries a raw quote or ampersand into the capture.
        assert_eq!(
            raw_ppr_with_style("<w:pPr/>", Some("a\"b&c")).as_deref(),
            Some("<w:pPr><w:pStyle w:val=\"a&quot;b&amp;c\"/></w:pPr>")
        );
    }

    // ========================================================================
    // Round-trip tests
    // ========================================================================

    #[test]
    fn test_insert_delete_paragraph_roundtrip() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("First"));
        body.push_paragraph(create_test_paragraph("Second"));

        let mut model = DocModel { body: &mut body };

        // Insert a paragraph
        let new_para = create_test_paragraph("New");
        let insert_op = DocOp::InsertParagraph {
            after: 0,
            para: new_para,
        };
        let _inverse = model.apply(&insert_op).unwrap();

        // Delete it
        let delete_op = DocOp::DeleteParagraph { para: 1 };
        let _inverse2 = model.apply(&delete_op).unwrap();

        assert_eq!(body.blocks.len(), 2);

        match (&body.blocks[0], &body.blocks[1]) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                assert_eq!(p1.runs[0].text, "First");
                assert_eq!(p2.runs[0].text, "Second");
            }
            _ => panic!("Expected two original paragraphs"),
        }
    }

    #[test]
    fn test_set_paragraph_props_roundtrip() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("Test"));

        let mut model = DocModel { body: &mut body };

        let new_props = DocxParagraphProperties {
            alignment: Some(wo_ooxml::model::TextAlignment::Right),
            ..Default::default()
        };

        let set_op = DocOp::SetParagraphProps {
            para: 0,
            props: new_props,
        };
        let _inverse = model.apply(&set_op).unwrap();

        // Set back to default
        let default_props = DocxParagraphProperties::default();
        let restore_op = DocOp::SetParagraphProps {
            para: 0,
            props: default_props,
        };
        let _inverse2 = model.apply(&restore_op).unwrap();

        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.properties.alignment, None);
            }
            _ => panic!("Expected paragraph with default props"),
        }
    }
}

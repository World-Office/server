//! Paragraph operations for DOCX document mutation

use super::ops::{DocModel, DocOp, DocOpError, WrapMode, PAGE_BREAK};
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

    /// Apply InsertPageBreak operation: Word's Ctrl+Enter at `char` of paragraph `para`.
    ///
    /// Inside the text the paragraph splits at `char` (as [`DocOp::SplitParagraph`]: the half
    /// after the caret becomes the next paragraph and keeps the look), and the half before
    /// the break ends with it — at the start of a paragraph that half is empty, at its end
    /// the paragraph stays whole. What follows the break, the rest of the paragraph or the
    /// next block, is what a page starts with. The break itself is the model's
    /// [`PAGE_BREAK`] character, inserted as text: the serializer writes it as
    /// `<w:br w:type="page"/>` and the parser reads that back.
    ///
    /// Returns the inverse: [`DocOp::RemovePageBreak`] naming whether the break split the
    /// paragraph — the model alone cannot tell a split half from a paragraph that was
    /// always there.
    pub fn apply_insert_page_break(
        &mut self,
        para: usize,
        char: usize,
    ) -> Result<DocOp, DocOpError> {
        // Everything that can be wrong is checked before anything changes.
        let len = self.paragraph_char_count(para)?;
        if char > len {
            return Err(DocOpError::OutOfRange(format!(
                "char index {} in paragraph {} (total: {})",
                char, para, len
            )));
        }
        let split = char < len;
        if split {
            self.apply_split_paragraph(para, char)?;
        }
        self.apply_insert_text_plain(para, char, PAGE_BREAK.to_string())?;
        Ok(DocOp::RemovePageBreak { para, split })
    }

    /// Apply RemovePageBreak operation: [`DocOp::apply_insert_page_break`]'s inverse.
    ///
    /// Paragraph `para` must end with a page break: it goes. When the break had split the
    /// paragraph (`split`), the paragraph after it — the half the break cut off — rejoins.
    /// Returns the page break again, at the offset the paragraph now ends.
    pub fn apply_remove_page_break(
        &mut self,
        para: usize,
        split: bool,
    ) -> Result<DocOp, DocOpError> {
        // Everything that can be wrong is checked before anything changes.
        let len = self.paragraph_char_count(para)?;
        // The paragraph's last character, over every run (an empty run may follow the break).
        let ends_with_break = match &self.body.blocks[para] {
            DocxBlock::Paragraph(p) => {
                p.runs.iter().flat_map(|r| r.text.chars()).next_back() == Some(PAGE_BREAK)
            }
            _ => false,
        };
        if !ends_with_break {
            return Err(DocOpError::Invalid(format!(
                "paragraph {} does not end with a page break",
                para
            )));
        }
        if split {
            let next = para + 1;
            if next >= self.body.blocks.len()
                || !matches!(self.body.blocks[next], DocxBlock::Paragraph(_))
            {
                return Err(DocOpError::OutOfRange(format!(
                    "paragraph {} after the page break (body has {} blocks)",
                    next,
                    self.body.blocks.len()
                )));
            }
        }
        self.apply_delete_text_plain(para, len - 1, len)?;
        if split {
            self.rejoin_after_page_break(para);
        }
        Ok(DocOp::InsertPageBreak {
            para,
            char: len - 1,
        })
    }

    /// The paragraph a removed page break had cut off rejoins `para`: its runs follow
    /// `para`'s — the run the split had cut in two is one run again when both halves still
    /// format alike, so Undo gives the paragraph back as it was (a plain merge would leave
    /// the cut visible as two runs). `para` keeps its own style and properties; the cut-off
    /// half only carried copies of them.
    fn rejoin_after_page_break(&mut self, para: usize) {
        let (before, after) = self.body.blocks.split_at_mut(para + 1);
        let (Some(head), Some(tail)) = (before.last_mut(), after.first_mut()) else {
            return;
        };
        let (DocxBlock::Paragraph(head), DocxBlock::Paragraph(tail)) = (head, tail) else {
            return;
        };
        let same_format = |a: &wo_ooxml::model::DocxRun, b: &wo_ooxml::model::DocxRun| {
            let without_text = |r: &wo_ooxml::model::DocxRun| {
                let mut key = r.clone();
                key.text.clear();
                key
            };
            without_text(a) == without_text(b)
        };
        let mut tail_runs = std::mem::take(&mut tail.runs);
        if let (Some(last), Some(first)) = (head.runs.last_mut(), tail_runs.first()) {
            if same_format(last, first) {
                last.text.push_str(&first.text);
                tail_runs.remove(0);
            }
        }
        head.runs.extend(tail_runs);
        // Track changes: a span the split had closed here and reopened is one again.
        crate::revision::splice_reopened(&mut head.runs);
        self.body.blocks.remove(para + 1);
    }

    /// The length in Unicode scalar values of paragraph `para` — and the checks every
    /// paragraph op starts with: `para` is a block, and a paragraph.
    fn paragraph_char_count(&self, para: usize) -> Result<usize, DocOpError> {
        match self.body.blocks.get(para) {
            Some(DocxBlock::Paragraph(p)) => {
                Ok(p.runs.iter().map(|r| r.text.chars().count()).sum())
            }
            Some(DocxBlock::Table(_)) => Err(DocOpError::OutOfRange(format!(
                "block {} is a table, not a paragraph",
                para
            ))),
            Some(DocxBlock::Image(_)) => Err(DocOpError::Invalid(
                "Cannot operate on an image block".to_string(),
            )),
            None => Err(DocOpError::OutOfRange(format!("paragraph {}", para))),
        }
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

    // ========================================================================
    // Page break tests
    // ========================================================================

    fn block_texts(body: &wo_ooxml::model::DocxBody) -> Vec<String> {
        body.blocks
            .iter()
            .map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.as_str()).collect(),
                _ => "table or image".to_string(),
            })
            .collect()
    }

    /// Two bodies compared as the JSON the model serializes to (`DocxBody` has no `PartialEq`).
    fn same_body(a: &wo_ooxml::model::DocxBody, b: &wo_ooxml::model::DocxBody) -> bool {
        serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
    }

    fn three_paragraphs() -> wo_ooxml::model::DocxBody {
        let mut body = wo_ooxml::model::DocxBody::new();
        let mut first = create_test_paragraph("Hello world");
        first.properties.alignment = Some(wo_ooxml::model::TextAlignment::Center);
        first.style_id = Some("Heading1".into());
        body.push_paragraph(first);
        body.push_paragraph(create_test_paragraph("Second"));
        body.push_paragraph(create_test_paragraph("Third"));
        body
    }

    #[test]
    fn page_break_inside_a_paragraph_splits_it_and_ends_the_first_half_with_the_break() {
        let mut body = three_paragraphs();
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 0, char: 5 })
            .unwrap();
        assert_eq!(
            block_texts(&body),
            ["Hello\u{c}", " world", "Second", "Third"]
        );
        // The half after the break is a paragraph of its own that keeps the first one's
        // look, as Enter's split does.
        match &body.blocks[1] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(
                    p.properties.alignment,
                    Some(wo_ooxml::model::TextAlignment::Center)
                );
                assert_eq!(p.style_id.as_deref(), Some("Heading1"));
            }
            _ => panic!("Expected paragraph"),
        }
        assert_eq!(
            inverse,
            DocOp::RemovePageBreak {
                para: 0,
                split: true
            }
        );
    }

    #[test]
    fn page_break_at_the_start_leaves_an_empty_break_paragraph_before_the_text() {
        let mut body = three_paragraphs();
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 1, char: 0 })
            .unwrap();
        assert_eq!(
            block_texts(&body),
            ["Hello world", "\u{c}", "Second", "Third"]
        );
        assert_eq!(
            inverse,
            DocOp::RemovePageBreak {
                para: 1,
                split: true
            }
        );
    }

    #[test]
    fn page_break_at_the_end_adds_no_paragraph() {
        let mut body = three_paragraphs();
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 0, char: 11 })
            .unwrap();
        assert_eq!(block_texts(&body), ["Hello world\u{c}", "Second", "Third"]);
        assert_eq!(
            inverse,
            DocOp::RemovePageBreak {
                para: 0,
                split: false
            }
        );
    }

    #[test]
    fn page_break_at_the_end_of_an_empty_paragraph() {
        let mut body = three_paragraphs();
        body.blocks
            .insert(1, DocxBlock::Paragraph(DocxParagraph::default()));
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 1, char: 0 })
            .unwrap();
        assert_eq!(
            block_texts(&body),
            ["Hello world", "\u{c}", "Second", "Third"]
        );
        assert_eq!(
            inverse,
            DocOp::RemovePageBreak {
                para: 1,
                split: false
            }
        );
    }

    #[test]
    fn page_break_at_the_end_of_the_document() {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.push_paragraph(create_test_paragraph("Only"));
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 0, char: 4 })
            .unwrap();
        assert_eq!(block_texts(&body), ["Only\u{c}"]);
        assert_eq!(
            inverse,
            DocOp::RemovePageBreak {
                para: 0,
                split: false
            }
        );
    }

    #[test]
    fn page_break_undo_and_redo_round_trip() {
        // Every caret position of every paragraph: the break lands, its inverse restores the
        // document exactly, and the inverse of THAT is the page break again.
        let original = three_paragraphs();
        for para in 0..3 {
            let len = match &original.blocks[para] {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.chars().count()).sum(),
                _ => unreachable!(),
            };
            for char in 0..=len {
                let mut body = original.clone();
                let inverse = DocModel { body: &mut body }
                    .apply(&DocOp::InsertPageBreak { para, char })
                    .unwrap_or_else(|e| panic!("para {para} char {char}: {e}"));
                let broken = body.clone();
                let redo = DocModel { body: &mut body }
                    .apply(&inverse)
                    .unwrap_or_else(|e| panic!("undo para {para} char {char}: {e}"));
                assert!(
                    same_body(&body, &original),
                    "undo of a break at para {para} char {char}"
                );
                assert_eq!(
                    redo,
                    DocOp::InsertPageBreak { para, char },
                    "redo of a break at para {para} char {char}"
                );
                DocModel { body: &mut body }.apply(&redo).unwrap();
                assert!(
                    same_body(&body, &broken),
                    "redo of a break at para {para} char {char}"
                );
            }
        }
    }

    #[test]
    fn page_break_errors_leave_the_document_unchanged() {
        let mut body = body_with_table_block();
        let before = body.clone();
        // Past the end of the paragraph.
        assert_eq!(
            DocModel { body: &mut body }.apply(&DocOp::InsertPageBreak { para: 0, char: 5 }),
            Err(DocOpError::OutOfRange(
                "char index 5 in paragraph 0 (total: 4)".into()
            ))
        );
        // No such paragraph.
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::InsertPageBreak { para: 9, char: 0 }),
            Err(DocOpError::OutOfRange(_))
        ));
        // A table is not a paragraph.
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::InsertPageBreak { para: 1, char: 0 }),
            Err(DocOpError::OutOfRange(_))
        ));
        assert!(same_body(&body, &before));
    }

    #[test]
    fn remove_page_break_needs_a_break_at_the_paragraph_end() {
        let mut body = three_paragraphs();
        // "Hello world" does not end with a page break.
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::RemovePageBreak {
                para: 0,
                split: false
            }),
            Err(DocOpError::Invalid(_))
        ));
        // A break in the middle of the paragraph is not one the op removes.
        DocModel { body: &mut body }
            .apply(&DocOp::InsertText {
                para: 2,
                char: 2,
                text: "\u{c}".into(),
            })
            .unwrap();
        let mid = body.clone();
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::RemovePageBreak {
                para: 2,
                split: false
            }),
            Err(DocOpError::Invalid(_))
        ));
        assert!(same_body(&body, &mid));
        // A split with nothing after it to rejoin cannot be undone — and nothing is taken.
        let mut last = wo_ooxml::model::DocxBody::new();
        last.push_paragraph(create_test_paragraph("Only\u{c}"));
        assert!(matches!(
            DocModel { body: &mut last }.apply(&DocOp::RemovePageBreak {
                para: 0,
                split: true
            }),
            Err(DocOpError::OutOfRange(_))
        ));
        assert_eq!(block_texts(&last), ["Only\u{c}"]);
    }

    #[test]
    fn remove_page_break_rejoins_the_split_text() {
        let mut body = three_paragraphs();
        DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 0, char: 5 })
            .unwrap();
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::RemovePageBreak {
                para: 0,
                split: true,
            })
            .unwrap();
        assert_eq!(block_texts(&body), ["Hello world", "Second", "Third"]);
        assert_eq!(inverse, DocOp::InsertPageBreak { para: 0, char: 5 });
        // The rejoined paragraph is the first half's (look) with the second half's runs.
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(
                    p.runs.iter().map(|r| r.text.as_str()).collect::<String>(),
                    "Hello world"
                );
                assert_eq!(
                    p.properties.alignment,
                    Some(wo_ooxml::model::TextAlignment::Center)
                );
            }
            _ => panic!("Expected paragraph"),
        }
    }

    /// Save → reopen: the break is Word's `<w:br w:type="page"/>` in the file and comes back
    /// as the same page break, at the same place.
    #[test]
    fn page_break_survives_save_and_reopen() {
        let mut body = three_paragraphs();
        DocModel { body: &mut body }
            .apply(&DocOp::InsertPageBreak { para: 0, char: 5 })
            .unwrap();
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
        assert_eq!(
            block_texts(&reopened),
            ["Hello\u{c}", " world", "Second", "Third"]
        );
    }

    /// A page break is a body-level thing: not inside a table cell.
    #[test]
    fn page_break_is_refused_inside_a_table_cell() {
        let mut body = body_with_table_block();
        let before = body.clone();
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::InsertPageBreak { para: 0, char: 2 }),
            }),
            Err(DocOpError::Invalid(_))
        ));
        assert!(same_body(&body, &before));
    }
}

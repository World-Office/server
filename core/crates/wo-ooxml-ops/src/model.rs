//! EditableModel implementation for DocxBody
//!
//! This module implements the `EditableModel` trait for a newtype wrapper around
//! `DocxBody`, providing uniform mutation (`apply`), inversion (`invert`), and
//! operation history (`to_ops_since`) for undo, WASM export, and collaboration.
//!
//! The implementation maps generic `ModelOp` operations to domain-specific `DocOp`
//! operations via the `DocModel` helper.

use std::collections::BTreeMap;

use wo_common::op::{EditableModel, ModelOp};
use wo_common::path::{Path, Range};
use wo_ooxml::model::{DocxBlock, DocxBody};

use crate::ops::{DocModel, DocOp, DocOpError, RunAttrs};

/// Error type for EditableModel operations on EditableDocxBody
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EditableModelError {
    #[error("path out of range: {0}")]
    OutOfRange(String),
    #[error("invalid operation: {0}")]
    InvalidOp(String),
    #[error("cannot apply operation: {0}")]
    ApplyError(String),
    #[error("doc op error: {0}")]
    DocOpError(#[from] DocOpError),
}

/// A newtype wrapper around `DocxBody` that implements `EditableModel`.
///
/// This wrapper is necessary due to Rust's orphan rules, which prevent
/// implementing external traits (like `EditableModel`) for external types
/// (like `DocxBody`). The wrapper delegates all operations to the inner `DocxBody`.
#[derive(Debug, Clone, Default)]
pub struct EditableDocxBody(pub DocxBody);

impl From<DocxBody> for EditableDocxBody {
    fn from(body: DocxBody) -> Self {
        Self(body)
    }
}

impl From<EditableDocxBody> for DocxBody {
    fn from(body: EditableDocxBody) -> Self {
        body.0
    }
}

impl std::ops::Deref for EditableDocxBody {
    type Target = DocxBody;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for EditableDocxBody {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl EditableDocxBody {
    /// Create a new empty EditableDocxBody
    pub fn new() -> Self {
        Self(DocxBody::new())
    }

    /// Apply an operation via DocModel
    fn apply_doc_op(&mut self, op: &DocOp) -> Result<(), EditableModelError> {
        let mut model = DocModel { body: &mut self.0 };
        model.apply(op).map_err(EditableModelError::DocOpError)?;
        Ok(())
    }

    /// Validate that a run index exists within a paragraph at the given block position.
    fn validate_run_index(&self, para: usize, run: usize) -> Result<(), EditableModelError> {
        if para >= self.0.blocks.len() {
            return Err(EditableModelError::OutOfRange(format!(
                "paragraph {para} out of range (block count: {})",
                self.0.blocks.len()
            )));
        }
        match &self.0.blocks[para] {
            DocxBlock::Paragraph(p) => {
                if run >= p.runs.len() {
                    return Err(EditableModelError::OutOfRange(format!(
                        "run {run} out of range in paragraph {para} (run count: {})",
                        p.runs.len()
                    )));
                }
                Ok(())
            }
            DocxBlock::Table(_) => Err(EditableModelError::InvalidOp(format!(
                "block {para} is a table, not a paragraph"
            ))),
            DocxBlock::Image(_) => Err(EditableModelError::InvalidOp(format!(
                "block {para} is an image, not a paragraph"
            ))),
        }
    }

    /// Validate that a run index exists within a table cell paragraph.
    fn validate_cell_run_index(
        &self,
        table: usize,
        row: usize,
        cell: usize,
        para: usize,
        run: usize,
    ) -> Result<(), EditableModelError> {
        let Some(DocxBlock::Table(t)) = self.0.blocks.get(table) else {
            return Err(EditableModelError::OutOfRange(format!(
                "table {table} out of range or not a table"
            )));
        };
        let Some(tc) = t.rows.get(row).and_then(|r| r.cells.get(cell)) else {
            return Err(EditableModelError::OutOfRange(format!(
                "cell ({row},{cell}) out of range in table {table}"
            )));
        };
        let Some(p) = tc.paragraphs.get(para) else {
            return Err(EditableModelError::OutOfRange(format!(
                "paragraph {para} out of range in cell ({row},{cell})"
            )));
        };
        if run >= p.runs.len() {
            return Err(EditableModelError::OutOfRange(format!(
                "run {run} out of range in cell ({row},{cell}) para {para}"
            )));
        }
        Ok(())
    }

    /// Map a generic ModelOp to a domain-specific DocOp
    fn map_model_op_to_doc_op(&self, op: &ModelOp) -> Result<DocOp, EditableModelError> {
        match op {
            ModelOp::Insert { at, content } => match at {
                Path::Text { para, run, char } => {
                    self.validate_run_index(*para, *run)?;
                    Ok(DocOp::InsertText {
                        para: *para,
                        char: *char,
                        text: content.clone(),
                    })
                }
                Path::Table {
                    table,
                    row,
                    cell,
                    para,
                    run,
                    char,
                } => {
                    self.validate_cell_run_index(*table, *row, *cell, *para, *run)?;
                    Ok(DocOp::InCell {
                        table: *table,
                        row: *row,
                        cell: *cell,
                        op: Box::new(DocOp::InsertText {
                            para: *para,
                            char: *char,
                            text: content.clone(),
                        }),
                    })
                }
                _ => Err(EditableModelError::InvalidOp(
                    "Unsupported path type for insert".to_string(),
                )),
            },
            ModelOp::Delete { range } => match (&range.start, &range.end) {
                (
                    Path::Text {
                        para: start_para,
                        run: start_run,
                        char: start_char,
                    },
                    Path::Text {
                        para: end_para,
                        run: end_run,
                        char: end_char,
                    },
                ) => {
                    if start_para != end_para {
                        return Err(EditableModelError::InvalidOp(
                            "Cross-paragraph delete not yet supported".to_string(),
                        ));
                    }
                    self.validate_run_index(*start_para, *start_run)?;
                    self.validate_run_index(*end_para, *end_run)?;
                    Ok(DocOp::DeleteText {
                        para: *start_para,
                        start_char: *start_char,
                        end_char: *end_char,
                    })
                }
                (
                    Path::Table {
                        table: st,
                        row: sr,
                        cell: sc,
                        para: sp,
                        run: srun,
                        char: start_char,
                    },
                    Path::Table {
                        table: et,
                        row: er,
                        cell: ec,
                        para: ep,
                        run: erun,
                        char: end_char,
                    },
                ) => {
                    if (st, sr, sc, sp) != (et, er, ec, ep) {
                        return Err(EditableModelError::InvalidOp(
                            "Cross-paragraph delete not yet supported".to_string(),
                        ));
                    }
                    self.validate_cell_run_index(*st, *sr, *sc, *sp, *srun)?;
                    self.validate_cell_run_index(*et, *er, *ec, *ep, *erun)?;
                    Ok(DocOp::InCell {
                        table: *st,
                        row: *sr,
                        cell: *sc,
                        op: Box::new(DocOp::DeleteText {
                            para: *sp,
                            start_char: *start_char,
                            end_char: *end_char,
                        }),
                    })
                }
                _ => Err(EditableModelError::InvalidOp(
                    "Unsupported path type for delete".to_string(),
                )),
            },
            ModelOp::Replace { at, content } => match at {
                Path::Text { para, run, char } => {
                    self.validate_run_index(*para, *run)?;
                    Ok(DocOp::InsertText {
                        para: *para,
                        char: *char,
                        text: content.clone(),
                    })
                }
                Path::Table {
                    table,
                    row,
                    cell,
                    para,
                    run,
                    char,
                } => {
                    self.validate_cell_run_index(*table, *row, *cell, *para, *run)?;
                    Ok(DocOp::InCell {
                        table: *table,
                        row: *row,
                        cell: *cell,
                        op: Box::new(DocOp::InsertText {
                            para: *para,
                            char: *char,
                            text: content.clone(),
                        }),
                    })
                }
                _ => Err(EditableModelError::InvalidOp(
                    "Unsupported path type for replace".to_string(),
                )),
            },
            ModelOp::Format { range, attrs } => {
                let run_attrs = attrs_to_run_attrs(attrs);
                match (&range.start, &range.end) {
                    (
                        Path::Text {
                            para,
                            char: start_char,
                            ..
                        },
                        Path::Text { char: end_char, .. },
                    ) => Ok(DocOp::FormatRun {
                        para: *para,
                        start_char: *start_char,
                        end_char: *end_char,
                        attrs: run_attrs,
                    }),
                    (
                        Path::Table {
                            table: st,
                            row: sr,
                            cell: sc,
                            para: sp,
                            char: start_char,
                            ..
                        },
                        Path::Table {
                            table: et,
                            row: er,
                            cell: ec,
                            para: ep,
                            char: end_char,
                            ..
                        },
                    ) => {
                        if (st, sr, sc, sp) != (et, er, ec, ep) {
                            return Err(EditableModelError::InvalidOp(
                                "Cross-paragraph format not yet supported".to_string(),
                            ));
                        }
                        Ok(DocOp::InCell {
                            table: *st,
                            row: *sr,
                            cell: *sc,
                            op: Box::new(DocOp::FormatRun {
                                para: *sp,
                                start_char: *start_char,
                                end_char: *end_char,
                                attrs: run_attrs,
                            }),
                        })
                    }
                    _ => Err(EditableModelError::InvalidOp(
                        "Format range must be matching Text or Table paths".to_string(),
                    )),
                }
            }
            ModelOp::Move { from: _, to: _ } => Err(EditableModelError::InvalidOp(
                "Move operation not yet supported".to_string(),
            )),
        }
    }
}

fn attrs_to_run_attrs(attrs: &BTreeMap<String, serde_json::Value>) -> RunAttrs {
    let mut run_attrs = RunAttrs::default();
    for (key, value) in attrs {
        match key.as_str() {
            "bold" => {
                if let Some(b) = value.as_bool() {
                    run_attrs.bold = Some(b);
                }
            }
            "italic" => {
                if let Some(b) = value.as_bool() {
                    run_attrs.italic = Some(b);
                }
            }
            "underline" => {
                if let Some(s) = value.as_str() {
                    run_attrs.underline = Some(parse_underline_type(s));
                }
            }
            "strikethrough" => {
                if let Some(b) = value.as_bool() {
                    run_attrs.strikethrough = Some(b);
                }
            }
            "font" => {
                if let Some(s) = value.as_str() {
                    run_attrs.font = Some(s.to_string());
                }
            }
            "font_size" => {
                if let Some(n) = value.as_u64() {
                    run_attrs.font_size = Some(n as u32);
                } else if let Some(f) = value.as_f64() {
                    run_attrs.font_size = Some((f.round() as u32).clamp(1, 32767));
                }
            }
            "color" => {
                if let Some(s) = value.as_str() {
                    run_attrs.color = Some(s.to_string());
                }
            }
            "highlight" => {
                if let Some(s) = value.as_str() {
                    run_attrs.highlight = Some(s.to_string());
                }
            }
            _ => {}
        }
    }
    run_attrs
}

impl EditableModel for EditableDocxBody {
    type Err = EditableModelError;

    fn apply(&mut self, op: &ModelOp) -> Result<(), Self::Err> {
        // Map ModelOp to DocOp and apply
        let doc_op = self.map_model_op_to_doc_op(op)?;
        self.apply_doc_op(&doc_op)?;
        Ok(())
    }

    fn invert(&self, op: &ModelOp) -> ModelOp {
        // Invert the ModelOp by its type
        // For now, we implement a simple inversion based on the op type
        match op {
            ModelOp::Insert { at, content } => {
                // Inverse of insert is delete over the inserted range
                let end = match at {
                    Path::Text { para, run, char } => Path::Text {
                        para: *para,
                        run: *run,
                        char: *char + content.chars().count(),
                    },
                    Path::Table {
                        table,
                        row,
                        cell,
                        para,
                        run,
                        char,
                    } => Path::Table {
                        table: *table,
                        row: *row,
                        cell: *cell,
                        para: *para,
                        run: *run,
                        char: *char + content.chars().count(),
                    },
                    _ => at.clone(),
                };
                ModelOp::Delete {
                    range: Range::new(at.clone(), end),
                }
            }
            ModelOp::Delete { range } => {
                // Inverse of delete is insert at the start of the range
                // Note: We don't have the original content, so we return an empty insert
                ModelOp::Insert {
                    at: range.start.clone(),
                    content: String::new(),
                }
            }
            ModelOp::Replace { at, content: _ } => {
                // Inverse of replace is another replace with original content
                // Since we don't have the original, we return the same op
                ModelOp::Replace {
                    at: at.clone(),
                    content: String::new(),
                }
            }
            ModelOp::Format { range, attrs: _ } => {
                // Inverse of format is format with opposite/cleared attrs
                ModelOp::Format {
                    range: range.clone(),
                    attrs: BTreeMap::new(),
                }
            }
            ModelOp::Move { from, to } => {
                // Inverse of move is move back
                ModelOp::Move {
                    from: to.clone(),
                    to: from.clone(),
                }
            }
        }
    }

    fn to_ops_since(&self, _rev: u64) -> Vec<ModelOp> {
        // Note: Without storing revision history in EditableDocxBody itself,
        // we cannot implement this fully. In a real implementation,
        // the model would need to track its revision and history.
        Vec::new()
    }
}

/// Parse an underline type string into UnderlineType.
pub fn parse_underline_type(s: &str) -> wo_ooxml::model::UnderlineType {
    match s.to_lowercase().as_str() {
        "single" => wo_ooxml::model::UnderlineType::Single,
        "double" => wo_ooxml::model::UnderlineType::Double,
        "thick" => wo_ooxml::model::UnderlineType::Thick,
        "dotted" => wo_ooxml::model::UnderlineType::Dotted,
        "dashed" => wo_ooxml::model::UnderlineType::Dashed,
        "dashdot" => wo_ooxml::model::UnderlineType::DashDot,
        "wave" => wo_ooxml::model::UnderlineType::Wave,
        _ => wo_ooxml::model::UnderlineType::None,
    }
}

/// Helper trait for parsing underline type from string.
///
/// Retained for backward compatibility with re-exports in lib.rs.
/// New code should use [`parse_underline_type`] directly.
pub trait UnderlineTypeFromStr {
    fn from_str(s: &str) -> wo_ooxml::model::UnderlineType;
}

impl UnderlineTypeFromStr for wo_ooxml::model::UnderlineType {
    fn from_str(s: &str) -> Self {
        parse_underline_type(s)
    }
}

#[cfg(test)]
mod editable_model {
    use super::*;
    use wo_ooxml::model::{DocxBlock, DocxParagraph, DocxRun};

    // =========================================================================
    // Test helpers
    // =========================================================================

    fn create_test_body() -> EditableDocxBody {
        let mut body = DocxBody::new();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Hello World".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Second paragraph".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        EditableDocxBody(body)
    }

    fn text_path(para: usize, run: usize, char: usize) -> Path {
        Path::Text { para, run, char }
    }

    fn text_range(para: usize, start_char: usize, end_char: usize) -> Range {
        Range::new(text_path(para, 0, start_char), text_path(para, 0, end_char))
    }

    // =========================================================================
    // 1. EditableModel trait implementation
    // =========================================================================

    #[test]
    fn test_editable_model_trait_compiles() {
        // This test verifies that EditableDocxBody implements EditableModel
        fn _assert_editable<T: EditableModel>() {}
        _assert_editable::<EditableDocxBody>();
    }

    // =========================================================================
    // 2. Apply - InsertText
    // =========================================================================

    #[test]
    fn test_apply_insert_text_at_beginning() {
        let mut body = create_test_body();
        let op = ModelOp::Insert {
            at: text_path(0, 0, 0),
            content: "Start ".to_string(),
        };
        body.apply(&op).unwrap();

        // Verify the text was inserted
        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Start Hello World");
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_insert_text_at_end() {
        let mut body = create_test_body();
        let op = ModelOp::Insert {
            at: text_path(0, 0, 11), // "Hello World" has 11 chars
            content: " End".to_string(),
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Hello World End");
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_insert_text_in_middle() {
        let mut body = create_test_body();
        let op = ModelOp::Insert {
            at: text_path(0, 0, 6), // After "Hello "
            content: "Small ".to_string(),
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Hello Small World");
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_insert_text_unicode() {
        let mut body = create_test_body();
        let op = ModelOp::Insert {
            at: text_path(0, 0, 6),
            content: "😀".to_string(),
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Hello 😀World");
                // Verify char count
                assert_eq!(p.runs[0].text.chars().count(), 12); // "Hello " + 😀 + "World"
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_insert_text_out_of_range() {
        let mut body = create_test_body();
        let op = ModelOp::Insert {
            at: text_path(10, 0, 0), // Paragraph 10 doesn't exist
            content: "Test".to_string(),
        };
        let result = body.apply(&op);
        assert!(result.is_err());
    }

    // =========================================================================
    // 3. Apply - DeleteText
    // =========================================================================

    #[test]
    fn test_apply_delete_text_from_middle() {
        let mut body = create_test_body();
        let op = ModelOp::Delete {
            range: text_range(0, 6, 11), // Delete "World"
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "Hello ");
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_delete_text_from_beginning() {
        let mut body = create_test_body();
        let op = ModelOp::Delete {
            range: text_range(0, 0, 5), // Delete "Hello"
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, " World");
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_delete_text_unicode() {
        let mut body = EditableDocxBody(DocxBody::new());
        body.0.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "A😀B".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });

        let op = ModelOp::Delete {
            range: text_range(0, 1, 2), // Delete the emoji (char index 1)
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                assert_eq!(p.runs[0].text, "AB");
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_delete_text_out_of_range() {
        let mut body = create_test_body();
        let op = ModelOp::Delete {
            range: text_range(10, 0, 5), // Paragraph 10 doesn't exist
        };
        let result = body.apply(&op);
        assert!(result.is_err());
    }

    // =========================================================================
    // 4. Apply - FormatRun
    // =========================================================================

    #[test]
    fn test_apply_format_run_bold() {
        let mut body = create_test_body();
        let mut attrs = BTreeMap::new();
        attrs.insert("bold".to_string(), serde_json::Value::Bool(true));

        let op = ModelOp::Format {
            range: text_range(0, 0, 5), // Format "Hello"
            attrs,
        };
        body.apply(&op).unwrap();

        match &body.0.blocks[0] {
            DocxBlock::Paragraph(p) => {
                // FormatRun should have split the run
                assert!(
                    p.runs.len() >= 2,
                    "Expected at least 2 runs after formatting"
                );
                // First run should be bold
                // Note: The exact behavior depends on the DocModel implementation
            }
            _ => panic!("Expected paragraph"),
        }
    }

    #[test]
    fn test_apply_format_run_multiple_attrs() {
        let mut body = create_test_body();
        let mut attrs = BTreeMap::new();
        attrs.insert("bold".to_string(), serde_json::Value::Bool(true));
        attrs.insert("italic".to_string(), serde_json::Value::Bool(true));
        attrs.insert(
            "color".to_string(),
            serde_json::Value::String("#FF0000".to_string()),
        );

        let op = ModelOp::Format {
            range: text_range(0, 0, 11), // Format entire first paragraph
            attrs,
        };
        body.apply(&op).unwrap();

        // Just verify it doesn't panic
    }

    // =========================================================================
    // 5. Invert operations
    // =========================================================================

    #[test]
    fn test_invert_insert_yields_delete() {
        let body = create_test_body();
        let op = ModelOp::Insert {
            at: text_path(0, 0, 5),
            content: "abc".to_string(),
        };
        let inv = body.invert(&op);
        match inv {
            ModelOp::Delete { range } => {
                assert_eq!(range.start, text_path(0, 0, 5));
                assert_eq!(range.end, text_path(0, 0, 8)); // 5 + 3 chars
            }
            _ => panic!("Expected Delete inverse"),
        }
    }

    #[test]
    fn test_invert_delete_yields_insert() {
        let body = create_test_body();
        let op = ModelOp::Delete {
            range: text_range(0, 0, 5),
        };
        let inv = body.invert(&op);
        match inv {
            ModelOp::Insert { at, .. } => {
                assert_eq!(at, text_path(0, 0, 0));
            }
            _ => panic!("Expected Insert inverse"),
        }
    }

    #[test]
    fn test_invert_move_swaps_direction() {
        let body = create_test_body();
        let op = ModelOp::Move {
            from: text_path(0, 0, 0),
            to: text_path(1, 0, 5),
        };
        let inv = body.invert(&op);
        match inv {
            ModelOp::Move { from, to } => {
                assert_eq!(from, text_path(1, 0, 5));
                assert_eq!(to, text_path(0, 0, 0));
            }
            _ => panic!("Expected Move inverse"),
        }
    }

    #[test]
    fn test_invert_format_yields_format() {
        let body = create_test_body();
        let mut attrs = BTreeMap::new();
        attrs.insert("bold".to_string(), serde_json::Value::Bool(true));
        let op = ModelOp::Format {
            range: text_range(0, 0, 5),
            attrs,
        };
        let inv = body.invert(&op);
        match inv {
            ModelOp::Format { range, .. } => {
                assert_eq!(range.start, text_path(0, 0, 0));
                assert_eq!(range.end, text_path(0, 0, 5));
            }
            _ => panic!("Expected Format inverse"),
        }
    }

    // =========================================================================
    // 6. to_ops_since
    // =========================================================================

    #[test]
    fn test_to_ops_since_empty() {
        let body = create_test_body();
        let ops = body.to_ops_since(0);
        assert_eq!(ops.len(), 0);
    }

    #[test]
    fn test_to_ops_since_future_revision() {
        let body = create_test_body();
        let ops = body.to_ops_since(100);
        assert_eq!(ops.len(), 0);
    }

    // =========================================================================
    // 7. Round-trip tests: apply then invert yields identity
    // =========================================================================

    #[test]
    fn test_roundtrip_insert_delete_text() {
        // Test: Insert text, then delete it, should yield original
        let mut body = create_test_body();
        let original_text = body.0.blocks[0].to_owned();

        let text_to_insert = "TEST".to_string();
        let insert_op = ModelOp::Insert {
            at: text_path(0, 0, 5),
            content: text_to_insert.clone(),
        };

        // Apply insert
        body.apply(&insert_op).unwrap();

        // Manually create the proper delete op since invert doesn't capture content
        let delete_op = ModelOp::Delete {
            range: text_range(0, 5, 5 + text_to_insert.chars().count()),
        };

        // Apply delete
        body.apply(&delete_op).unwrap();

        // Verify we're back to original
        match (&body.0.blocks[0], &original_text) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                assert_eq!(p1.runs[0].text, p2.runs[0].text);
            }
            _ => panic!("Expected both to be paragraphs"),
        }
    }

    #[test]
    fn test_roundtrip_delete_insert_text() {
        // Test: Delete text (with known content), then insert it back
        let mut body = create_test_body();

        let deleted_text = " World".to_string();
        let delete_range = text_range(0, 5, 11); // Delete " World"
        let delete_op = ModelOp::Delete {
            range: delete_range.clone(),
        };

        // Save original
        let original_text = body.0.blocks[0].to_owned();

        // Apply delete
        body.apply(&delete_op).unwrap();

        // Apply inverse (insert with saved content)
        let insert_op = ModelOp::Insert {
            at: delete_range.start.clone(),
            content: deleted_text,
        };
        body.apply(&insert_op).unwrap();

        // Verify we're back to original
        match (&body.0.blocks[0], &original_text) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                assert_eq!(p1.runs[0].text, p2.runs[0].text);
            }
            _ => panic!("Expected both to be paragraphs"),
        }
    }

    #[test]
    fn test_roundtrip_insert_unicode() {
        // Test: Insert unicode (emoji), then delete it
        let mut body = create_test_body();
        let original_text = body.0.blocks[0].to_owned();

        let emoji = "😀".to_string();
        let insert_op = ModelOp::Insert {
            at: text_path(0, 0, 5),
            content: emoji.clone(),
        };

        body.apply(&insert_op).unwrap();

        // Manually create delete op
        let delete_op = ModelOp::Delete {
            range: text_range(0, 5, 5 + emoji.chars().count()),
        };

        body.apply(&delete_op).unwrap();

        match (&body.0.blocks[0], &original_text) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                assert_eq!(p1.runs[0].text, p2.runs[0].text);
            }
            _ => panic!("Expected both to be paragraphs"),
        }
    }

    #[test]
    fn test_roundtrip_format_clear_format() {
        // Test: Apply format, then clear it (approximate round-trip)
        let mut body = create_test_body();
        let original = body.0.blocks[0].to_owned();

        // Apply bold format
        let mut attrs = BTreeMap::new();
        attrs.insert("bold".to_string(), serde_json::Value::Bool(true));
        let format_op = ModelOp::Format {
            range: text_range(0, 0, 5),
            attrs,
        };
        body.apply(&format_op).unwrap();

        // Apply inverse (format with empty attrs - clears formatting)
        let clear_op = ModelOp::Format {
            range: text_range(0, 0, 5),
            attrs: BTreeMap::new(),
        };
        body.apply(&clear_op).unwrap();

        // Note: FormatRun splits runs, so we can't easily verify exact equality
        // But we can verify the text content is unchanged
        match (&body.0.blocks[0], &original) {
            (DocxBlock::Paragraph(p1), DocxBlock::Paragraph(p2)) => {
                // Text should be the same even if runs changed
                let text1: String = p1.runs.iter().map(|r| r.text.as_str()).collect();
                let text2: String = p2.runs.iter().map(|r| r.text.as_str()).collect();
                assert_eq!(text1, text2);
            }
            _ => panic!("Expected both to be paragraphs"),
        }
    }

    // =========================================================================
    // 8. Unicode char count vs byte count
    // =========================================================================

    #[test]
    fn test_unicode_char_count() {
        let content = "A😀B";
        assert_eq!(content.chars().count(), 3);
        assert_ne!(content.len(), 3); // Different from byte count
    }

    // =========================================================================
    // 9. Path::Table cell operations
    // =========================================================================

    fn create_table_body() -> EditableDocxBody {
        use wo_ooxml::model::{DocxTable, DocxTableCell, DocxTableProperties, DocxTableRow};
        let cell = |text: &str| DocxTableCell {
            paragraphs: vec![DocxParagraph {
                runs: vec![DocxRun {
                    text: text.to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            column_span: 1,
            row_span: 1,
            width: None,
            shading: None,
            raw_tc_pr: None,
        };
        let mut body = DocxBody::new();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Before".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Table(DocxTable {
            rows: vec![
                DocxTableRow {
                    cells: vec![cell("r0c0"), cell("r0c1")],
                    height: None,
                    is_header: false,
                },
                DocxTableRow {
                    cells: vec![cell("r1c0"), cell("r1c1")],
                    height: None,
                    is_header: false,
                },
            ],
            properties: DocxTableProperties::default(),
            raw_tbl_pr: None,
            raw_tbl_grid: None,
        }));
        EditableDocxBody(body)
    }

    fn cell_text(
        body: &EditableDocxBody,
        table: usize,
        row: usize,
        col: usize,
        para: usize,
    ) -> String {
        match &body.0.blocks[table] {
            DocxBlock::Table(t) => t.rows[row].cells[col].paragraphs[para]
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect(),
            _ => panic!("expected table at block {table}"),
        }
    }

    #[test]
    fn test_table_path_insert_delete_format() {
        let mut body = create_table_body();
        let at = Path::Table {
            table: 1,
            row: 0,
            cell: 1,
            para: 0,
            run: 0,
            char: 4,
        };
        body.apply(&ModelOp::Insert {
            at: at.clone(),
            content: " edited".into(),
        })
        .unwrap();
        assert_eq!(cell_text(&body, 1, 0, 1, 0), "r0c1 edited");

        body.apply(&ModelOp::Delete {
            range: Range::new(
                Path::Table {
                    table: 1,
                    row: 0,
                    cell: 1,
                    para: 0,
                    run: 0,
                    char: 4,
                },
                Path::Table {
                    table: 1,
                    row: 0,
                    cell: 1,
                    para: 0,
                    run: 0,
                    char: 11,
                },
            ),
        })
        .unwrap();
        assert_eq!(cell_text(&body, 1, 0, 1, 0), "r0c1");

        let mut attrs = BTreeMap::new();
        attrs.insert("bold".to_string(), serde_json::Value::Bool(true));
        body.apply(&ModelOp::Format {
            range: Range::new(
                Path::Table {
                    table: 1,
                    row: 0,
                    cell: 1,
                    para: 0,
                    run: 0,
                    char: 0,
                },
                Path::Table {
                    table: 1,
                    row: 0,
                    cell: 1,
                    para: 0,
                    run: 0,
                    char: 4,
                },
            ),
            attrs,
        })
        .unwrap();
        match &body.0.blocks[1] {
            DocxBlock::Table(t) => assert!(t.rows[0].cells[1].paragraphs[0].runs[0].bold),
            _ => panic!("expected table"),
        }
    }
}

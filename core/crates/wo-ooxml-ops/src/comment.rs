//! Comment operations for DOCX document mutation — Review › New comment.

use super::ops::{DocModel, DocOp, DocOpError};
use wo_ooxml::model::{Comment, CommentAnchor, DocxBlock, DocxBody, DocxRun};

/// The id a new comment takes: one more than the highest numeric `w:id` the document already
/// uses — among the entries of `word/comments.xml` and among the anchors in the text (a
/// document may carry an anchor whose entry went missing; its id must not be reused either).
/// Word starts at 1.
pub fn next_comment_id(body: &DocxBody) -> String {
    let mut used: Vec<u32> = body
        .comments
        .iter()
        .filter_map(|c| c.id.parse().ok())
        .collect();
    for block in &body.blocks {
        match block {
            DocxBlock::Paragraph(p) => collect_anchor_ids(&p.runs, &mut used),
            DocxBlock::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        for p in &cell.paragraphs {
                            collect_anchor_ids(&p.runs, &mut used);
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {}
        }
    }
    (used.into_iter().max().unwrap_or(0) + 1).to_string()
}

fn collect_anchor_ids(runs: &[DocxRun], used: &mut Vec<u32>) {
    for run in runs {
        let Some(anchor) = &run.comment_anchor else {
            continue;
        };
        let (CommentAnchor::Start(id) | CommentAnchor::End(id) | CommentAnchor::Reference(id)) =
            anchor;
        if let Ok(n) = id.parse() {
            used.push(n);
        }
    }
}

/// Split the text runs of `runs` at model char offset `offset`, each half keeping the run's
/// formatting. A run that carries a marker of its own (a comment anchor with text, a field
/// char) stays whole: its marker must not be duplicated.
pub(super) fn split_runs_at(runs: &mut Vec<DocxRun>, offset: usize) {
    let mut pos = 0usize;
    let mut i = 0usize;
    while i < runs.len() {
        let len = runs[i].text.chars().count();
        let (start, end) = (pos, pos + len);
        pos = end;
        let atomic = runs[i].comment_anchor.is_some()
            || runs[i].field.is_some()
            || runs[i].bookmark.is_some();
        if !atomic && start < offset && offset < end {
            let split = runs[i]
                .text
                .char_indices()
                .nth(offset - start)
                .map(|(b, _)| b)
                .unwrap_or(runs[i].text.len());
            let tail = DocxRun {
                text: runs[i].text[split..].to_string(),
                ..runs[i].clone()
            };
            runs[i].text = runs[i].text[..split].to_string();
            runs.insert(i + 1, tail);
            i += 2;
            continue;
        }
        i += 1;
    }
}

/// A marker run: no text, one comment anchor — the shape the parser reads Word's
/// `commentRangeStart` / `commentRangeEnd` / `commentReference` into.
fn marker(anchor: CommentAnchor) -> DocxRun {
    DocxRun {
        text: String::new(),
        comment_anchor: Some(anchor),
        ..Default::default()
    }
}

impl<'a> DocModel<'a> {
    /// Apply [`DocOp::AddComment`]: the text runs are split at `start_char` and `end_char`,
    /// a `Start` marker run goes right before the first text run at or after `start_char`,
    /// and an `End` and a `Reference` marker run go right after the last text run that ends
    /// at or before `end_char` (Word's order: `commentRangeEnd`, then the reference run);
    /// the entry joins `DocxBody::comments`. The id must be free. The inverse is
    /// [`DocOp::DeleteComment`].
    pub fn comment_apply_add(
        &mut self,
        para: usize,
        start_char: usize,
        end_char: usize,
        comment: Comment,
    ) -> Result<DocOp, DocOpError> {
        if start_char > end_char {
            return Err(DocOpError::Invalid(format!(
                "start_char ({start_char}) must be <= end_char ({end_char})"
            )));
        }
        if comment.id.is_empty() {
            return Err(DocOpError::Invalid(
                "a comment needs a non-empty id".to_string(),
            ));
        }
        if para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("paragraph {para}")));
        }
        let paragraph = match &mut self.body.blocks[para] {
            DocxBlock::Paragraph(p) => p,
            DocxBlock::Table(_) => {
                return Err(DocOpError::OutOfRange(format!(
                    "block {para} is a table, not a paragraph"
                )))
            }
            DocxBlock::Image(_) => {
                return Err(DocOpError::Invalid(
                    "Cannot operate on an image block".to_string(),
                ))
            }
        };
        let total_chars: usize = paragraph.runs.iter().map(|r| r.text.chars().count()).sum();
        if end_char > total_chars {
            return Err(DocOpError::OutOfRange(format!(
                "end_char index {end_char} in paragraph {para} (total: {total_chars})"
            )));
        }
        if self.body.comments.iter().any(|c| c.id == comment.id) {
            return Err(DocOpError::Invalid(format!(
                "comment id {} is already used",
                comment.id
            )));
        }
        split_runs_at(&mut paragraph.runs, start_char);
        split_runs_at(&mut paragraph.runs, end_char);
        // Where the fences go: before the first text run at or after the start, after the
        // last text run that ends at or before the end (both at the paragraph's end when
        // there is no such run — a point comment at the end, an empty paragraph).
        let mut pos = 0usize;
        let mut start_idx = None;
        let mut end_idx = None;
        for (i, run) in paragraph.runs.iter().enumerate() {
            let len = run.text.chars().count();
            if len > 0 {
                if start_idx.is_none() && pos >= start_char {
                    start_idx = Some(i);
                }
                if pos + len <= end_char {
                    end_idx = Some(i + 1);
                }
            }
            pos += len;
        }
        let n = paragraph.runs.len();
        let start_idx = start_idx.unwrap_or(n);
        let end_idx = end_idx.unwrap_or(n).max(start_idx);
        let id = comment.id.clone();
        paragraph
            .runs
            .insert(end_idx, marker(CommentAnchor::Reference(id.clone())));
        paragraph
            .runs
            .insert(end_idx, marker(CommentAnchor::End(id.clone())));
        paragraph
            .runs
            .insert(start_idx, marker(CommentAnchor::Start(id.clone())));
        self.body.comments.push(comment);
        Ok(DocOp::DeleteComment { para, id })
    }

    /// Apply [`DocOp::DeleteComment`]: every run of paragraph `para` that anchors comment
    /// `id` goes (start, end, reference alike), and so does its entry in
    /// `DocxBody::comments`. Neither being there is an error. The inverse is the
    /// [`DocOp::AddComment`] that puts exactly that back: the entry as it was, over the
    /// range its anchors spanned (the characters before the start and before the end).
    pub fn comment_apply_delete(&mut self, para: usize, id: &str) -> Result<DocOp, DocOpError> {
        if para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("paragraph {para}")));
        }
        let paragraph = match &mut self.body.blocks[para] {
            DocxBlock::Paragraph(p) => p,
            DocxBlock::Table(_) => {
                return Err(DocOpError::OutOfRange(format!(
                    "block {para} is a table, not a paragraph"
                )))
            }
            DocxBlock::Image(_) => {
                return Err(DocOpError::Invalid(
                    "Cannot operate on an image block".to_string(),
                ))
            }
        };
        let mut pos = 0usize;
        let mut start = None;
        let mut end = None;
        let mut anchored = false;
        let mut kept = Vec::with_capacity(paragraph.runs.len());
        for run in &paragraph.runs {
            let len = run.text.chars().count();
            let ours = match &run.comment_anchor {
                Some(CommentAnchor::Start(i)) if i == id => {
                    start = Some(pos);
                    true
                }
                Some(CommentAnchor::End(i)) if i == id => {
                    end = Some(pos);
                    true
                }
                Some(CommentAnchor::Reference(i)) if i == id => true,
                _ => false,
            };
            if ours {
                anchored = true;
            } else {
                kept.push(run.clone());
            }
            pos += len;
        }
        let entry = self
            .body
            .comments
            .iter()
            .position(|c| c.id == id)
            .map(|i| self.body.comments.remove(i));
        if !anchored && entry.is_none() {
            return Err(DocOpError::Invalid(format!(
                "comment {id} is not anchored in paragraph {para}"
            )));
        }
        paragraph.runs = kept;
        let start = start.or(end).unwrap_or(0);
        let end = end.unwrap_or(start);
        Ok(DocOp::AddComment {
            para,
            start_char: start,
            end_char: end,
            comment: entry.unwrap_or(Comment {
                id: id.to_string(),
                ..Default::default()
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{DocModel, DocOp, DocOpError};
    use wo_ooxml::model::{
        Comment, CommentAnchor, DocxBlock, DocxBody, DocxParagraph, DocxRun, DocxTable,
        DocxTableCell, DocxTableRow,
    };

    /// The anchor runs of comment `id` in a paragraph's run list, by kind.
    fn anchors(runs: &[DocxRun], id: &str) -> Vec<&'static str> {
        runs.iter()
            .filter_map(|r| match &r.comment_anchor {
                Some(CommentAnchor::Start(i)) if i == id => Some("start"),
                Some(CommentAnchor::End(i)) if i == id => Some("end"),
                Some(CommentAnchor::Reference(i)) if i == id => Some("reference"),
                _ => None,
            })
            .collect()
    }

    /// The text of every run that carries text — the paragraph as a person reads it.
    fn texts(runs: &[DocxRun]) -> Vec<String> {
        runs.iter()
            .filter(|r| !r.text.is_empty())
            .map(|r| r.text.clone())
            .collect()
    }

    fn para(text: &str) -> DocxParagraph {
        DocxParagraph {
            runs: vec![DocxRun {
                text: text.into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn body_of(paras: &[&str]) -> DocxBody {
        let mut body = DocxBody::new();
        for p in paras {
            body.push_paragraph(para(p));
        }
        body
    }

    fn runs_of(body: &DocxBody, para: usize) -> &[DocxRun] {
        match &body.blocks[para] {
            DocxBlock::Paragraph(p) => &p.runs,
            _ => panic!("expected a paragraph"),
        }
    }

    fn entry(id: &str, text: &str) -> Comment {
        Comment {
            id: id.into(),
            author: "Anonymous".into(),
            date: "2026-12-13T12:00:00Z".into(),
            text: text.into(),
            resolved: false,
            parent_id: None,
        }
    }

    fn add(para: usize, start: usize, end: usize, comment: Comment) -> DocOp {
        DocOp::AddComment {
            para,
            start_char: start,
            end_char: end,
            comment,
        }
    }

    #[test]
    fn add_comment_fences_the_range_with_start_end_and_reference() {
        let mut body = body_of(&["alpha beta gamma"]);
        let inverse = DocModel { body: &mut body }
            .apply(&add(0, 6, 10, entry("1", "Check this word")))
            .expect("lands");
        assert_eq!(
            inverse,
            DocOp::DeleteComment {
                para: 0,
                id: "1".into()
            }
        );
        // The run is split at both boundaries; the three markers fence exactly "beta", as
        // Word writes them: commentRangeStart, the text, commentRangeEnd, the reference run.
        let runs = runs_of(&body, 0);
        assert_eq!(texts(runs), vec!["alpha ", "beta", " gamma"]);
        assert_eq!(anchors(runs, "1"), vec!["start", "end", "reference"]);
        assert_eq!(
            (anchors(runs, "1").len(), runs.len()),
            (3, 6),
            "three text runs and three marker runs"
        );
        // The marker runs are the first, fourth and fifth: Start before "beta", End and
        // Reference after it.
        assert!(matches!(
            runs[1].comment_anchor,
            Some(CommentAnchor::Start(_))
        ));
        assert!(matches!(
            runs[3].comment_anchor,
            Some(CommentAnchor::End(_))
        ));
        assert!(matches!(
            runs[4].comment_anchor,
            Some(CommentAnchor::Reference(_))
        ));
        // The entry is in word/comments.xml's model.
        assert_eq!(body.comments, vec![entry("1", "Check this word")]);
    }

    #[test]
    fn add_comment_whole_paragraph_and_a_point_take_the_fixture_shape() {
        let mut body = body_of(&["alpha beta gamma", "second"]);
        DocModel { body: &mut body }
            .apply(&add(0, 0, 16, entry("1", "whole")))
            .unwrap();
        let runs = runs_of(&body, 0);
        assert_eq!(texts(runs), vec!["alpha beta gamma"]);
        assert_eq!(anchors(runs, "1"), vec!["start", "end", "reference"]);
        assert!(runs[0].text.is_empty() && runs[0].comment_anchor.is_some());
        assert!(runs[2].text.is_empty() && runs[2].comment_anchor.is_some());
        assert!(runs[3].text.is_empty() && runs[3].comment_anchor.is_some());
        // A point comment (start == end) at the paragraph end: the three markers in order.
        DocModel { body: &mut body }
            .apply(&add(1, 6, 6, entry("2", "here")))
            .unwrap();
        let runs = runs_of(&body, 1);
        assert_eq!(texts(runs), vec!["second"]);
        assert_eq!(anchors(runs, "2"), vec!["start", "end", "reference"]);
        assert!(runs.last().unwrap().text.is_empty());
    }

    #[test]
    fn add_comment_refuses_a_taken_id_and_a_bad_range() {
        let mut body = body_of(&["alpha beta gamma", "second"]);
        body.comments.push(entry("1", "taken"));
        let mut model = DocModel { body: &mut body };
        // The id is taken.
        assert_eq!(
            model.apply(&add(0, 0, 5, entry("1", "again"))),
            Err(DocOpError::Invalid("comment id 1 is already used".into()))
        );
        // An empty id.
        assert!(matches!(
            model.apply(&add(0, 0, 5, entry("", "x"))),
            Err(DocOpError::Invalid(_))
        ));
        // The range is backwards, or past the paragraph, or the paragraph is not one.
        assert!(matches!(
            model.apply(&add(0, 5, 2, entry("3", "x"))),
            Err(DocOpError::Invalid(_))
        ));
        assert!(matches!(
            model.apply(&add(0, 0, 18, entry("3", "x"))),
            Err(DocOpError::OutOfRange(_))
        ));
        assert!(matches!(
            model.apply(&add(7, 0, 1, entry("3", "x"))),
            Err(DocOpError::OutOfRange(_))
        ));
        // Nothing landed.
        assert_eq!(texts(runs_of(model.body, 0)), vec!["alpha beta gamma"]);
        assert_eq!(model.body.comments.len(), 1);
    }

    #[test]
    fn delete_comment_is_the_inverse_and_redo_puts_it_back() {
        let mut body = body_of(&["alpha beta gamma"]);
        let delete = DocModel { body: &mut body }
            .apply(&add(0, 6, 10, entry("1", "Check")))
            .unwrap();
        let fenced: Vec<String> = runs_of(&body, 0)
            .iter()
            .map(|r| format!("{:?}{}", r.comment_anchor, r.text))
            .collect();
        // Undo: the markers and the entry go, the text stays as it was.
        let re_add = DocModel { body: &mut body }.apply(&delete).unwrap();
        assert_eq!(re_add, add(0, 6, 10, entry("1", "Check")));
        assert_eq!(texts(runs_of(&body, 0)), vec!["alpha ", "beta", " gamma"]);
        assert!(runs_of(&body, 0).iter().all(|r| r.comment_anchor.is_none()));
        assert!(body.comments.is_empty());
        // Redo: exactly the structure the first add made.
        DocModel { body: &mut body }.apply(&re_add).unwrap();
        let again: Vec<String> = runs_of(&body, 0)
            .iter()
            .map(|r| format!("{:?}{}", r.comment_anchor, r.text))
            .collect();
        assert_eq!(again, fenced);
        assert_eq!(body.comments, vec![entry("1", "Check")]);
        // Deleting a comment that is not there is an error, and changes nothing.
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::DeleteComment {
                para: 0,
                id: "9".into()
            }),
            Err(DocOpError::Invalid(_))
        ));
        assert_eq!(body.comments.len(), 1);
    }

    #[test]
    fn next_comment_id_counts_entries_and_anchors() {
        let mut body = DocxBody::new();
        assert_eq!(next_comment_id(&body), "1");
        body.comments = vec![entry("2", "a"), entry("7", "b")];
        assert_eq!(next_comment_id(&body), "8");
        // An anchor whose entry is missing keeps its id reserved too.
        let mut p = para("text");
        p.runs.insert(
            0,
            DocxRun {
                text: String::new(),
                comment_anchor: Some(CommentAnchor::Start("9".into())),
                ..Default::default()
            },
        );
        body.blocks.push(DocxBlock::Paragraph(p));
        assert_eq!(next_comment_id(&body), "10");
        // …also inside a table cell.
        body.comments.clear();
        let mut cp = para("cell");
        cp.runs.push(DocxRun {
            text: String::new(),
            comment_anchor: Some(CommentAnchor::Reference("4".into())),
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Table(DocxTable {
            rows: vec![DocxTableRow {
                cells: vec![DocxTableCell {
                    paragraphs: vec![cp],
                    ..Default::default()
                }],
                height: None,
                is_header: false,
            }],
            ..Default::default()
        }));
        assert_eq!(next_comment_id(&body), "10");
    }

    #[test]
    fn add_comment_inside_a_table_cell_keeps_its_entry_in_the_document() {
        let mut body = body_of(&["lead"]);
        body.blocks.push(DocxBlock::Table(DocxTable {
            rows: vec![DocxTableRow {
                cells: vec![DocxTableCell {
                    paragraphs: vec![para("cell text")],
                    ..Default::default()
                }],
                height: None,
                is_header: false,
            }],
            ..Default::default()
        }));
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(add(0, 5, 9, entry("1", "cell note"))),
            })
            .unwrap();
        assert_eq!(
            inverse,
            DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::DeleteComment {
                    para: 0,
                    id: "1".into()
                })
            }
        );
        assert_eq!(body.comments, vec![entry("1", "cell note")]);
        let DocxBlock::Table(t) = &body.blocks[1] else {
            panic!("table")
        };
        assert_eq!(
            anchors(&t.rows[0].cells[0].paragraphs[0].runs, "1").len(),
            3
        );
        // Undo takes the anchors and the entry back out — in one step.
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert!(body.comments.is_empty());
        let DocxBlock::Table(t) = &body.blocks[1] else {
            panic!("table")
        };
        assert!(anchors(&t.rows[0].cells[0].paragraphs[0].runs, "1").is_empty());
    }

    #[test]
    fn add_comment_survives_save_and_reopen() {
        let mut body = body_of(&["alpha beta gamma", "second"]);
        DocModel { body: &mut body }
            .apply(&add(0, 6, 10, entry("1", "Check <this> & that")))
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
        assert_eq!(reopened.comments.len(), 1);
        assert_eq!(reopened.comments[0].text, "Check <this> & that");
        assert_eq!(reopened.comments[0].author, "Anonymous");
        assert_eq!(reopened.comments[0].id, "1");
        assert_eq!(
            texts(runs_of(&reopened, 0)),
            vec!["alpha ", "beta", " gamma"]
        );
        assert_eq!(
            anchors(runs_of(&reopened, 0), "1"),
            vec!["start", "end", "reference"]
        );
    }
}

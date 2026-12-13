//! Hyperlink operations for DOCX document mutation — Insert › Link.

use super::comment::split_runs_at;
use super::ops::{DocModel, DocOp, DocOpError};
use wo_ooxml::model::{DocxBlock, DocxBody, Relationship, UnderlineType};

/// The relationship type of a hyperlink to an address (`TargetMode="External"`).
pub const HYPERLINK_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

/// Word's Hyperlink character style: the look linked text gets where the run sets neither
/// itself (the UI passes both to [`DocOp::SetLink`]).
pub const LINK_COLOR: &str = "0563C1";

/// The relationship id a new hyperlink takes: the first `rIdLinkN` (N from 1) no relationship
/// of the document uses. Word's own ids are `rIdN`, the pictures' `rIdImgN` — they never meet.
pub fn next_link_id(body: &DocxBody) -> String {
    let used: Vec<String> = body
        .hyperlink_rels
        .iter()
        .chain(&body.image_rels)
        .map(|r| r.id.clone())
        .collect();
    (1u32..)
        .map(|n| format!("rIdLink{n}"))
        .find(|id| !used.contains(id))
        .unwrap_or_else(|| "rIdLink".to_string())
}

/// The address relationship `rid` of the document targets (`DocxBody::hyperlink_rels`), if it
/// is a hyperlink.
pub fn link_url<'a>(body: &'a DocxBody, rid: &str) -> Option<&'a str> {
    body.hyperlink_rels
        .iter()
        .find(|r| r.id == rid)
        .map(|r| r.target.as_str())
}

impl<'a> DocModel<'a> {
    // allow: the op's own fields, as the other apply functions take theirs (a range, the
    // relationship with its address, the look) — the inverse carries them the same way.
    #[allow(clippy::too_many_arguments)]
    /// Apply [`DocOp::SetLink`]: the text runs of `[start_char, end_char)` are split at the
    /// bounds and each of them points at relationship `rid` (`None`: at nothing), dropping any
    /// internal (`w:anchor`) link it had, and shows `underline` / `color`. With `rid`, the
    /// relationship must target `url` — it is listed in `DocxBody::hyperlink_rels` when it is
    /// not yet (external); one that targets another address is an error. The inverse is the
    /// `SetLink` that gives the range back the link, underline and colour its first text run
    /// had (the relationship of that link, if any, is still listed — the engine never drops
    /// one).
    pub fn link_apply_set_link(
        &mut self,
        para: usize,
        start_char: usize,
        end_char: usize,
        rid: Option<&str>,
        url: &str,
        underline: Option<UnderlineType>,
        color: Option<&str>,
    ) -> Result<DocOp, DocOpError> {
        if start_char >= end_char {
            return Err(DocOpError::Invalid(format!(
                "start_char ({start_char}) must be < end_char ({end_char})"
            )));
        }
        if para >= self.body.blocks.len() {
            return Err(DocOpError::OutOfRange(format!("paragraph {para}")));
        }
        let total_chars: usize = match &self.body.blocks[para] {
            DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.chars().count()).sum(),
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
        if end_char > total_chars {
            return Err(DocOpError::OutOfRange(format!(
                "end_char index {end_char} in paragraph {para} (total: {total_chars})"
            )));
        }
        if let Some(rid) = rid {
            if rid.is_empty() || url.is_empty() {
                return Err(DocOpError::Invalid(
                    "a link needs a relationship id and an address".to_string(),
                ));
            }
            match self.body.hyperlink_rels.iter().find(|r| r.id == rid) {
                Some(rel) if rel.rel_type != HYPERLINK_REL_TYPE || rel.target != url => {
                    return Err(DocOpError::Invalid(format!(
                        "relationship {rid} already targets {}",
                        rel.target
                    )));
                }
                Some(_) => {}
                None => self.body.hyperlink_rels.push(Relationship {
                    id: rid.to_string(),
                    rel_type: HYPERLINK_REL_TYPE.to_string(),
                    target: url.to_string(),
                    target_mode: Some("External".to_string()),
                }),
            }
        }
        // Checked to be a paragraph above.
        let DocxBlock::Paragraph(paragraph) = &mut self.body.blocks[para] else {
            return Err(DocOpError::OutOfRange(format!(
                "block {para} is not a paragraph"
            )));
        };
        split_runs_at(&mut paragraph.runs, start_char);
        split_runs_at(&mut paragraph.runs, end_char);
        // The first text run of the range says what the range was: linked how, looking how.
        let mut prior: Option<(Option<String>, Option<UnderlineType>, Option<String>)> = None;
        let mut pos = 0usize;
        for run in &mut paragraph.runs {
            let len = run.text.chars().count();
            let (run_start, run_end) = (pos, pos + len);
            pos = run_end;
            if len == 0 || run_end <= start_char || run_start >= end_char {
                continue;
            }
            if prior.is_none() {
                prior = Some((run.hyperlink_rid.clone(), run.underline, run.color.clone()));
            }
            run.hyperlink_rid = rid.map(str::to_string);
            run.hyperlink_anchor = None;
            run.hyperlink_tooltip = None;
            run.underline = underline;
            run.color = color.map(str::to_string);
        }
        let Some((prior_rid, prior_underline, prior_color)) = prior else {
            return Err(DocOpError::OutOfRange(format!(
                "no text in range [{start_char},{end_char})"
            )));
        };
        let prior_url = prior_rid
            .as_deref()
            .and_then(|r| link_url(self.body, r))
            .unwrap_or_default()
            .to_string();
        Ok(DocOp::SetLink {
            para,
            start_char,
            end_char,
            rid: prior_rid,
            url: prior_url,
            underline: prior_underline,
            color: prior_color,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{DocModel, DocOp, DocOpError};
    use wo_ooxml::model::{
        DocxBody, DocxParagraph, DocxRun, DocxTable, DocxTableCell, DocxTableRow,
    };

    /// One line of a run: its text, the relationship it points at, its underline and colour.
    type Shape = (
        String,
        Option<String>,
        Option<UnderlineType>,
        Option<String>,
    );
    /// A relationship as plain fields (id, type, target, mode) — `Relationship` compares no
    /// further than these.
    type Rel = (String, String, String, Option<String>);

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

    /// One line per run: its text, the relationship it points at, its underline and colour.
    fn shape(body: &DocxBody, para: usize) -> Vec<Shape> {
        runs_of(body, para)
            .iter()
            .map(|r| {
                (
                    r.text.clone(),
                    r.hyperlink_rid.clone(),
                    r.underline,
                    r.color.clone(),
                )
            })
            .collect()
    }

    fn link(para: usize, start: usize, end: usize, rid: &str, url: &str) -> DocOp {
        DocOp::SetLink {
            para,
            start_char: start,
            end_char: end,
            rid: Some(rid.into()),
            url: url.into(),
            underline: Some(UnderlineType::Single),
            color: Some(LINK_COLOR.into()),
        }
    }

    fn rel(id: &str, url: &str) -> Rel {
        (
            id.into(),
            HYPERLINK_REL_TYPE.into(),
            url.into(),
            Some("External".into()),
        )
    }

    /// The document's hyperlink relationships as plain tuples.
    fn rels(body: &DocxBody) -> Vec<Rel> {
        body.hyperlink_rels
            .iter()
            .map(|r| {
                (
                    r.id.clone(),
                    r.rel_type.clone(),
                    r.target.clone(),
                    r.target_mode.clone(),
                )
            })
            .collect()
    }

    fn list_rel(id: &str, url: &str) -> Relationship {
        Relationship {
            id: id.into(),
            rel_type: HYPERLINK_REL_TYPE.into(),
            target: url.into(),
            target_mode: Some("External".into()),
        }
    }

    #[test]
    fn set_link_joins_the_range_under_one_hyperlink_and_lists_the_relationship() {
        let mut body = body_of(&["See Example now"]);
        let inverse = DocModel { body: &mut body }
            .apply(&link(0, 4, 11, "rIdLink1", "https://example.com/"))
            .unwrap();
        assert_eq!(
            inverse,
            DocOp::SetLink {
                para: 0,
                start_char: 4,
                end_char: 11,
                rid: None,
                url: String::new(),
                underline: None,
                color: None,
            }
        );
        assert_eq!(
            shape(&body, 0),
            vec![
                ("See ".into(), None, None, None),
                (
                    "Example".into(),
                    Some("rIdLink1".into()),
                    Some(UnderlineType::Single),
                    Some("0563C1".into())
                ),
                (" now".into(), None, None, None),
            ]
        );
        assert_eq!(rels(&body), vec![rel("rIdLink1", "https://example.com/")]);
        // The same id, the same address: the relationship is reused, not duplicated — that
        // is a Redo, and a second link on other text.
        DocModel { body: &mut body }
            .apply(&link(0, 0, 3, "rIdLink1", "https://example.com/"))
            .unwrap();
        assert_eq!(body.hyperlink_rels.len(), 1);
        assert_eq!(shape(&body, 0)[0].1, Some("rIdLink1".into()));
    }

    #[test]
    fn set_link_refuses_a_bad_range_an_empty_address_and_a_taken_id() {
        let mut body = body_of(&["See Example now"]);
        body.hyperlink_rels
            .push(list_rel("rId4", "https://other.example/"));
        let mut model = DocModel { body: &mut body };
        assert_eq!(
            model.apply(&link(0, 5, 5, "rIdLink1", "https://example.com/")),
            Err(DocOpError::Invalid(
                "start_char (5) must be < end_char (5)".to_string()
            ))
        );
        assert_eq!(
            model.apply(&link(0, 5, 17, "rIdLink1", "https://example.com/")),
            Err(DocOpError::OutOfRange(
                "end_char index 17 in paragraph 0 (total: 15)".to_string()
            ))
        );
        assert_eq!(
            model.apply(&link(0, 4, 11, "rIdLink1", "")),
            Err(DocOpError::Invalid(
                "a link needs a relationship id and an address".to_string()
            ))
        );
        assert_eq!(
            model.apply(&link(0, 4, 11, "rId4", "https://example.com/")),
            Err(DocOpError::Invalid(
                "relationship rId4 already targets https://other.example/".to_string()
            ))
        );
        assert_eq!(
            model.apply(&link(1, 0, 1, "rIdLink1", "https://example.com/")),
            Err(DocOpError::OutOfRange("paragraph 1".to_string()))
        );
        assert_eq!(shape(model.body, 0)[0].0, "See Example now");
        assert_eq!(
            rels(model.body),
            vec![rel("rId4", "https://other.example/")]
        );
    }

    #[test]
    fn set_link_inverse_is_the_link_the_first_run_had_and_redo_puts_it_back() {
        let mut body = body_of(&["plain ", "red "]);
        runs_of_mut(&mut body, 1)[0].color = Some("FF0000".into());
        runs_of_mut(&mut body, 1)[0].underline = Some(UnderlineType::Double);
        let mut model = DocModel { body: &mut body };

        // Plain text → link → undo → plain again, character for character.
        let forward = link(0, 0, 6, "rIdLink1", "https://example.com/");
        let inverse = model.apply(&forward).unwrap();
        assert_eq!(shape(model.body, 0)[0].1, Some("rIdLink1".into()));
        let again = model.apply(&inverse).unwrap();
        assert_eq!(again, forward);
        assert_eq!(
            shape(model.body, 0),
            vec![("plain ".into(), None, None, None)]
        );
        assert_eq!(model.apply(&again).unwrap(), inverse);
        assert_eq!(shape(model.body, 0)[0].1, Some("rIdLink1".into()));

        // Text with its own underline and colour: the link gives the range the hyperlink
        // look, and Undo gives the text back what its first run had.
        let forward = link(1, 0, 4, "rIdLink2", "https://example.com/");
        let inverse = model.apply(&forward).unwrap();
        assert_eq!(
            shape(model.body, 1),
            vec![(
                "red ".into(),
                Some("rIdLink2".into()),
                Some(UnderlineType::Single),
                Some("0563C1".into())
            )]
        );
        assert_eq!(
            inverse,
            DocOp::SetLink {
                para: 1,
                start_char: 0,
                end_char: 4,
                rid: None,
                url: String::new(),
                underline: Some(UnderlineType::Double),
                color: Some("FF0000".into()),
            }
        );
        model.apply(&inverse).unwrap();
        assert_eq!(
            shape(model.body, 1),
            vec![(
                "red ".into(),
                None,
                Some(UnderlineType::Double),
                Some("FF0000".into())
            )]
        );
    }

    fn runs_of_mut(body: &mut DocxBody, para: usize) -> &mut Vec<DocxRun> {
        match &mut body.blocks[para] {
            DocxBlock::Paragraph(p) => &mut p.runs,
            _ => panic!("expected a paragraph"),
        }
    }

    #[test]
    fn set_link_inside_a_table_cell_lists_the_relationship_in_the_document() {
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
                op: Box::new(link(0, 5, 9, "rIdLink1", "https://example.com/")),
            })
            .unwrap();
        assert_eq!(
            inverse,
            DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::SetLink {
                    para: 0,
                    start_char: 5,
                    end_char: 9,
                    rid: None,
                    url: String::new(),
                    underline: None,
                    color: None,
                })
            }
        );
        assert_eq!(rels(&body), vec![rel("rIdLink1", "https://example.com/")]);
        let DocxBlock::Table(t) = &body.blocks[1] else {
            panic!("table")
        };
        assert_eq!(
            t.rows[0].cells[0].paragraphs[0].runs[1]
                .hyperlink_rid
                .as_deref(),
            Some("rIdLink1")
        );
        // Undo takes the link off the cell's text in one step.
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        let DocxBlock::Table(t) = &body.blocks[1] else {
            panic!("table")
        };
        assert!(t.rows[0].cells[0].paragraphs[0]
            .runs
            .iter()
            .all(|r| r.hyperlink_rid.is_none()));
    }

    #[test]
    fn set_link_survives_save_and_reopen() {
        let mut body = body_of(&["See Example now", "second"]);
        DocModel { body: &mut body }
            .apply(&link(0, 4, 11, "rIdLink1", "https://example.com/?a=1&b=2"))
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
            rels(&reopened),
            vec![rel("rIdLink1", "https://example.com/?a=1&b=2")]
        );
        assert_eq!(
            shape(&reopened, 0),
            vec![
                ("See ".into(), None, None, None),
                (
                    "Example".into(),
                    Some("rIdLink1".into()),
                    Some(UnderlineType::Single),
                    Some("0563C1".into())
                ),
                (" now".into(), None, None, None),
            ]
        );
        assert_eq!(
            shape(&reopened, 1),
            vec![("second".into(), None, None, None)]
        );
        assert_eq!(
            link_url(&reopened, "rIdLink1"),
            Some("https://example.com/?a=1&b=2")
        );
        assert_eq!(link_url(&reopened, "rIdLink9"), None);
    }

    #[test]
    fn next_link_id_skips_taken_ids() {
        let mut body = body_of(&["text"]);
        assert_eq!(next_link_id(&body), "rIdLink1");
        body.hyperlink_rels
            .push(list_rel("rId4", "https://example.com/a"));
        body.hyperlink_rels
            .push(list_rel("rIdLink1", "https://example.com/b"));
        body.image_rels.push(Relationship {
            id: "rIdLink2".into(),
            rel_type: "image".into(),
            target: "media/image1.png".into(),
            target_mode: None,
        });
        assert_eq!(next_link_id(&body), "rIdLink3");
    }
}

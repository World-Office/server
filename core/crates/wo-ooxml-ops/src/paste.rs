//! Rich-text paste: content copied from a web page or from Word, as paragraphs of formatted
//! (and linked) runs, turned into the `DocOp`s that insert it at a caret.
//!
//! A paste is [`RichPaste`]: whole paragraphs, each with its paragraph mark (a style, direct
//! properties, a list membership) and its runs. [`paste_ops`] plans the edit over the paragraph
//! at the caret: the first paragraph continues the line unless it carries paragraph formatting
//! of its own and the line is not empty, every further paragraph starts with a
//! [`DocOp::SplitParagraph`], and the text after the caret keeps the formatting of the
//! paragraph it belonged to. The caller applies the ops in order and records the inverses as
//! ONE history entry, so one Undo takes the whole paste back.
//!
//! The HTML → [`RichPaste`] half lives with the editor (word-dom's `html_paste`, over
//! `wo-html`); nothing here knows HTML. The native tests apply the ops and their inverses.

use serde::{Deserialize, Serialize};
use wo_ooxml::model::{
    DocxParagraph, DocxParagraphProperties, DocxRun, Relationship, UnderlineType,
};

use super::link::{HYPERLINK_REL_TYPE, LINK_COLOR};
use super::ops::{DocModel, DocOp, DocOpError, ListKind, RunAttrs};

/// One run of pasted text: its formatting, and the address it links to when it is a link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasteRun {
    pub text: String,
    #[serde(default)]
    pub attrs: RunAttrs,
    /// The address of the link this run belongs to (`<a href>`), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// One paragraph of a paste, with the paragraph mark it carries.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PasteParagraph {
    /// The style the paragraph is (`w:pStyle`): a heading, a title…; `None` is body text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_id: Option<String>,
    /// Direct paragraph properties (alignment, indents). Numbering is not here: a list item
    /// says so in `list`, and the document's numbering definition is resolved when pasting.
    #[serde(default)]
    pub props: DocxParagraphProperties,
    /// A list item: the kind of list and its level (0 is the outermost).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<(ListKind, u8)>,
    pub runs: Vec<PasteRun>,
}

impl PasteParagraph {
    /// Whether the paragraph carries paragraph formatting of its own — a style, a list, direct
    /// properties. A paragraph without any continues the line at the caret, as plain text does;
    /// one with any starts a paragraph of its own when the caret is inside a line.
    pub fn formatted(&self) -> bool {
        self.style_id.is_some()
            || self.list.is_some()
            || self.props != DocxParagraphProperties::default()
    }

    /// The paragraph's text, run after run.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// The paragraph's length in characters (the model's unit).
    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }

    /// Whether the paragraph has no text at all (an empty line in the source).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Rich content to paste.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RichPaste {
    pub paragraphs: Vec<PasteParagraph>,
}

impl RichPaste {
    /// A paste of plain text: one paragraph per line, no formatting.
    pub fn plain(text: &str) -> Self {
        Self {
            paragraphs: text
                .split('\n')
                .map(|line| PasteParagraph {
                    runs: vec![PasteRun {
                        text: line.to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect(),
        }
    }

    /// The whole paste as text, paragraphs joined by line breaks.
    pub fn text(&self) -> String {
        self.paragraphs
            .iter()
            .map(PasteParagraph::text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The number of characters the paste adds (its text without the line breaks).
    pub fn chars(&self) -> usize {
        self.paragraphs.iter().map(PasteParagraph::len).sum()
    }
}

/// The planned paste: the ops in the order to apply them, and where the caret lands once they
/// are (the paragraph index and the character offset — in the coordinates the ops use).
#[derive(Debug, Clone, PartialEq)]
pub struct PastePlan {
    pub ops: Vec<DocOp>,
    pub caret: (usize, usize),
}

/// Plan pasting `paste` at character `char` of the paragraph `para` — `dest` is that paragraph
/// as it is now (its text, its paragraph mark, the run the caret is in), `rels` the document's
/// hyperlink relationships (a link to an address the document already knows reuses that
/// relationship). The ops are relative: `para` is the paragraph at the caret, `para + 1` the
/// one a split puts after it, and so on — the same in a body, where that is the next block,
/// and in a table cell, where it is the cell's next paragraph (the caller wraps each op in
/// [`DocOp::InCell`] there).
///
/// The paragraphs of the paste land in order. The first continues the paragraph at the caret
/// unless it carries paragraph formatting of its own and that paragraph is not empty — then
/// the caret's paragraph is split first and the paste starts a paragraph of its own, as Word
/// does when a heading or a list is pasted into a line. Each further paragraph starts with a
/// split. A paragraph of the paste sets its own style, properties and list membership
/// explicitly (`SetParagraphStyle`, `SetParagraphProps`, `SetList`), so nothing leaks from the
/// paragraph before; a plain first paragraph that continues the line sets nothing. Each run is
/// `InsertText`, then `FormatRun` over it, then `SetLink` for a linked run (Word's link look
/// included). Where the caret's run is formatted, the pasted text is made explicitly plain
/// where the source is silent, so bold text at the caret does not bleed into it. The text
/// after the caret ends up in the last pasted paragraph: when that one is formatted, the text
/// is split off and given the destination's paragraph formatting back.
pub fn paste_ops(
    dest: &DocxParagraph,
    para: usize,
    char: usize,
    paste: &RichPaste,
    rels: &[Relationship],
) -> Result<PastePlan, DocOpError> {
    let paragraphs = &paste.paragraphs;
    if paragraphs.is_empty() {
        return Err(DocOpError::Invalid("nothing to paste".to_string()));
    }
    let dest_len: usize = dest.runs.iter().map(|r| r.text.chars().count()).sum();
    if char > dest_len {
        return Err(DocOpError::OutOfRange(format!(
            "char index {char} in paragraph {para} (total: {dest_len})"
        )));
    }
    let link_ids = link_ids(paste, rels);
    let mut ops = Vec::new();
    let mut cur = para;
    let mut off = char;
    // Text after the caret: it ends up in the paste's last paragraph.
    let trailing = char < dest_len;
    // The first paragraph goes into the caret's paragraph itself unless it is formatted and
    // the line has text — then the line is split and the paste starts a paragraph of its own.
    let mut in_line = !(paragraphs[0].formatted() && dest_len > 0);
    // The run InsertText inserts into, whose formatting the text takes over: at the caret
    // while the paste continues the line; after a split, the tail the split made (the text
    // after the caret, when there is any) — an empty paragraph has none.
    let mut context = run_at(dest, char);
    if !in_line {
        ops.push(DocOp::SplitParagraph { para, char });
        cur += 1;
        off = 0;
        context = if trailing { tail_run(dest, char) } else { None };
    }
    for (k, block) in paragraphs.iter().enumerate() {
        if k > 0 {
            ops.push(DocOp::SplitParagraph {
                para: cur,
                char: off,
            });
            cur += 1;
            off = 0;
            in_line = false;
            context = if trailing { tail_run(dest, char) } else { None };
        }
        // The paragraph mark. A paragraph of its own takes everything the source says, so
        // nothing leaks from the paragraph before (the split copied its properties); the first
        // one, when it continues the line, says only what it has — a plain one keeps the line's
        // mark, a formatted one in an empty line lays its own over what the line had.
        let plain_in_line = in_line && !block.formatted();
        if !plain_in_line {
            let props = if in_line {
                // An empty line: what Enter left there stays where the source is silent.
                let mut props = dest.properties.clone();
                props.alignment = block.props.alignment.or(props.alignment);
                props.indent_left = block.props.indent_left.or(props.indent_left);
                props.indent_right = block.props.indent_right.or(props.indent_right);
                props.indent_first_line = block.props.indent_first_line.or(props.indent_first_line);
                props.indent_hanging = block.props.indent_hanging.or(props.indent_hanging);
                props
            } else {
                block.props.clone()
            };
            ops.push(DocOp::SetParagraphStyle {
                para: cur,
                style_id: block.style_id.clone(),
            });
            ops.push(DocOp::SetParagraphProps { para: cur, props });
            // `SetParagraphProps` replaced the properties wholesale, so an inherited list
            // membership is gone; the paragraph's own list starts here.
            if let Some((list, level)) = block.list {
                ops.push(DocOp::SetList {
                    para: cur,
                    list,
                    level,
                });
            }
        }
        // The text, as one insertion; the runs are then split and formatted where they differ.
        if block.is_empty() {
            continue;
        }
        ops.push(DocOp::InsertText {
            para: cur,
            char: off,
            text: block.text(),
        });
        // InsertText inserts into the context run, and the text takes its formatting and its
        // link over: where the context has any, what the source leaves unsaid is made
        // explicitly off, so nothing bleeds into the pasted text.
        let takes_format =
            context.is_some_and(|r| r.bold || r.italic || r.underline.is_some() || r.strikethrough);
        let takes_link = context.is_some_and(|r| r.hyperlink_rid.is_some());
        let mut at = off;
        for run in &block.runs {
            let len = run.text.chars().count();
            if len == 0 {
                continue;
            }
            let plain = RunAttrs {
                bold: Some(run.attrs.bold.unwrap_or(false)),
                italic: Some(run.attrs.italic.unwrap_or(false)),
                underline: Some(run.attrs.underline.unwrap_or(UnderlineType::None)),
                strikethrough: Some(run.attrs.strikethrough.unwrap_or(false)),
                ..run.attrs.clone()
            };
            // An unlinked run in a linked context is unlinked first (the op clears the look
            // the link gave the text; a format of its own follows).
            if takes_link && run.link.is_none() {
                ops.push(DocOp::SetLink {
                    para: cur,
                    start_char: at,
                    end_char: at + len,
                    rid: None,
                    url: String::new(),
                    underline: None,
                    color: None,
                });
            }
            if takes_format || run.attrs != RunAttrs::default() {
                ops.push(DocOp::FormatRun {
                    para: cur,
                    start_char: at,
                    end_char: at + len,
                    attrs: if takes_format {
                        plain
                    } else {
                        run.attrs.clone()
                    },
                });
            }
            if let Some(url) = &run.link {
                let rid = link_ids
                    .iter()
                    .find(|(u, _)| u == url)
                    .map(|(_, r)| r.clone())
                    .unwrap_or_default();
                ops.push(DocOp::SetLink {
                    para: cur,
                    start_char: at,
                    end_char: at + len,
                    rid: Some(rid),
                    url: url.clone(),
                    underline: Some(UnderlineType::Single),
                    color: Some(LINK_COLOR.to_string()),
                });
            }
            at += len;
        }
        off += block.len();
    }
    // The text after the caret keeps the paragraph formatting it had: when it ended up in a
    // formatted paragraph, split it off and give the destination's mark back.
    if trailing && paragraphs.last().is_some_and(PasteParagraph::formatted) {
        ops.push(DocOp::SplitParagraph {
            para: cur,
            char: off,
        });
        ops.push(DocOp::SetParagraphStyle {
            para: cur + 1,
            style_id: dest.style_id.clone(),
        });
        ops.push(DocOp::SetParagraphProps {
            para: cur + 1,
            props: dest.properties.clone(),
        });
    }
    Ok(PastePlan {
        ops,
        caret: (cur, off),
    })
}

/// Apply a plan's ops to a body in order; the inverses come back in the order they did — what
/// one history entry holds. An op that fails leaves the ops before it applied, exactly as any
/// edit does; the error says which.
pub fn apply_plan(
    body: &mut wo_ooxml::model::DocxBody,
    plan: &PastePlan,
) -> Result<Vec<DocOp>, DocOpError> {
    let mut model = DocModel { body };
    let mut inverses = Vec::with_capacity(plan.ops.len());
    for op in &plan.ops {
        inverses.push(model.apply(op)?);
    }
    Ok(inverses)
}

/// The run `InsertText` at `char` inserts into — the first run whose end is at or past `char`
/// (the engine's rule), `None` in a paragraph without runs.
fn run_at(dest: &DocxParagraph, char: usize) -> Option<&DocxRun> {
    let mut end = 0usize;
    dest.runs.iter().find(|r| {
        end += r.text.chars().count();
        char <= end
    })
}

/// The run that starts a paragraph [`DocOp::SplitParagraph`] makes at `char`: the rest of the
/// run the caret is inside (it keeps that run's formatting and link), else the run that starts
/// at the caret, else nothing (the caret was at the paragraph's end: the new paragraph is
/// empty).
fn tail_run(dest: &DocxParagraph, char: usize) -> Option<&DocxRun> {
    let mut at = 0usize;
    for r in &dest.runs {
        let end = at + r.text.chars().count();
        if at < char && char < end {
            return Some(r);
        }
        if at == char && !r.text.is_empty() {
            return Some(r);
        }
        at = end;
    }
    None
}

/// A relationship id for every distinct address of the paste: the document's own relationship
/// to that address when it has one, else the first free `rIdLinkN` after the document's and
/// the ones minted here — two addresses never share an id, one address twice gets one.
fn link_ids(paste: &RichPaste, rels: &[Relationship]) -> Vec<(String, String)> {
    let mut used: Vec<String> = rels.iter().map(|r| r.id.clone()).collect();
    let mut ids: Vec<(String, String)> = Vec::new();
    for run in paste.paragraphs.iter().flat_map(|p| p.runs.iter()) {
        let Some(url) = &run.link else { continue };
        if url.is_empty() || ids.iter().any(|(u, _)| u == url) {
            continue;
        }
        let id = rels
            .iter()
            .find(|r| r.rel_type == HYPERLINK_REL_TYPE && r.target == *url)
            .map(|r| r.id.clone())
            .unwrap_or_else(|| {
                let id = (1u32..)
                    .map(|n| format!("rIdLink{n}"))
                    .find(|id| !used.contains(id))
                    .unwrap_or_else(|| "rIdLink".to_string());
                used.push(id.clone());
                id
            });
        ids.push((url.clone(), id));
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_ooxml::model::{DocxBlock, DocxBody, TextAlignment};

    fn para(text: &str) -> DocxParagraph {
        DocxParagraph {
            runs: vec![DocxRun {
                text: text.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn body_of(paras: Vec<DocxParagraph>) -> DocxBody {
        let mut body = DocxBody::new();
        body.blocks = paras.into_iter().map(DocxBlock::Paragraph).collect();
        body
    }

    fn texts(body: &DocxBody) -> Vec<String> {
        body.blocks
            .iter()
            .map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.as_str()).collect(),
                _ => String::new(),
            })
            .collect()
    }

    fn paras(body: &DocxBody) -> Vec<&DocxParagraph> {
        body.blocks
            .iter()
            .map(|b| match b {
                DocxBlock::Paragraph(p) => p,
                _ => panic!("expected a paragraph"),
            })
            .collect()
    }

    fn bold(text: &str) -> PasteRun {
        PasteRun {
            text: text.into(),
            attrs: RunAttrs {
                bold: Some(true),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn run(text: &str) -> PasteRun {
        PasteRun {
            text: text.into(),
            ..Default::default()
        }
    }

    fn item(level: u8, run: PasteRun) -> PasteParagraph {
        PasteParagraph {
            list: Some((ListKind::Bullet, level)),
            runs: vec![run],
            ..Default::default()
        }
    }

    fn web_snippet() -> RichPaste {
        RichPaste {
            paragraphs: vec![PasteParagraph {
                runs: vec![
                    bold("Bold"),
                    run(" and "),
                    PasteRun {
                        link: Some("https://example.com/".into()),
                        ..run("a link")
                    },
                    run("."),
                ],
                ..Default::default()
            }],
        }
    }

    fn heading_and_list() -> RichPaste {
        RichPaste {
            paragraphs: vec![
                PasteParagraph {
                    style_id: Some("Heading1".into()),
                    runs: vec![run("Title")],
                    ..Default::default()
                },
                item(0, bold("first")),
                item(0, run("second")),
            ],
        }
    }

    fn pasted(
        body: &DocxBody,
        para: usize,
        char: usize,
        paste: &RichPaste,
    ) -> (DocxBody, Vec<DocOp>, PastePlan) {
        let mut body = body.clone();
        let dest = match &body.blocks[para] {
            DocxBlock::Paragraph(p) => p.clone(),
            _ => panic!("not a paragraph"),
        };
        let plan = paste_ops(&dest, para, char, paste, &body.hyperlink_rels).expect("plan");
        let inverses = apply_plan(&mut body, &plan).expect("apply");
        (body, inverses, plan)
    }

    /// Undo as the editor does it: one history entry, the inverses back to front.
    fn undo(body: &DocxBody, inverses: &[DocOp]) -> DocxBody {
        let mut body = body.clone();
        let mut model = DocModel { body: &mut body };
        for op in inverses.iter().rev() {
            model.apply(op).expect("undo op applies");
        }
        body
    }

    #[test]
    fn bold_and_link_land_in_an_empty_paragraph() {
        let (body, inverses, plan) = pasted(&body_of(vec![para("")]), 0, 0, &web_snippet());
        assert_eq!(texts(&body), ["Bold and a link."]);
        let p = paras(&body)[0];
        // Bold only on "Bold".
        let bold_text: String = p
            .runs
            .iter()
            .filter(|r| r.bold)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(bold_text, "Bold");
        // The link: its runs point at a listed relationship to the address, in Word's look.
        let linked: Vec<&DocxRun> = p
            .runs
            .iter()
            .filter(|r| r.hyperlink_rid.is_some())
            .collect();
        assert_eq!(
            linked.iter().map(|r| r.text.as_str()).collect::<String>(),
            "a link"
        );
        let rid = linked[0].hyperlink_rid.clone().unwrap();
        let rel = body
            .hyperlink_rels
            .iter()
            .find(|r| r.id == rid)
            .expect("rel listed");
        assert_eq!(rel.target, "https://example.com/");
        assert_eq!(rel.target_mode.as_deref(), Some("External"));
        assert_eq!(linked[0].underline, Some(UnderlineType::Single));
        assert_eq!(linked[0].color.as_deref(), Some(LINK_COLOR));
        // The caret is at the end of the paste.
        assert_eq!(plan.caret, (0, 16));
        // One history entry takes the whole paste back.
        let undone = undo(&body, &inverses);
        assert_eq!(texts(&undone), [""]);
        assert!(paras(&undone)[0]
            .runs
            .iter()
            .all(|r| r.hyperlink_rid.is_none()));
    }

    #[test]
    fn a_plain_first_paragraph_continues_the_line() {
        let (body, _, plan) = pasted(&body_of(vec![para("X")]), 0, 1, &RichPaste::plain("a\nb"));
        // Pasting at the end of a line continues that line; the line breaks start the
        // paragraphs after it — exactly what the plain-text paste does.
        assert_eq!(texts(&body), ["Xa", "b"]);
        assert_eq!(plan.caret, (1, 1));
    }

    #[test]
    fn a_plain_paste_in_the_middle_of_a_line_keeps_the_line() {
        let (body, inverses, _) =
            pasted(&body_of(vec![para("XY")]), 0, 1, &RichPaste::plain("a\nb"));
        assert_eq!(texts(&body), ["Xa", "bY"]);
        assert_eq!(texts(&undo(&body, &inverses)), ["XY"]);
    }

    #[test]
    fn a_formatted_first_paragraph_starts_its_own_paragraph() {
        // A heading pasted into a line: the line keeps its text and style, the heading is a
        // paragraph of its own, and the text after the caret keeps the line's formatting.
        let mut dest = para("XY");
        dest.properties.alignment = Some(TextAlignment::Center);
        let (body, inverses, plan) = pasted(&body_of(vec![dest]), 0, 1, &heading_and_list());
        assert_eq!(texts(&body), ["X", "Title", "first", "second", "Y"]);
        let marks: Vec<Option<&str>> = paras(&body).iter().map(|p| p.style_id.as_deref()).collect();
        assert_eq!(marks, [None, Some("Heading1"), None, None, None]);
        let items: Vec<bool> = paras(&body)
            .iter()
            .map(|p| p.properties.num_id.is_some())
            .collect();
        assert_eq!(items, [false, false, true, true, false]);
        assert_eq!(
            paras(&body)[4].properties.alignment,
            Some(TextAlignment::Center)
        );
        assert_eq!(paras(&body)[4].properties.num_id, None);
        assert_eq!(plan.caret, (3, 6));
        // The list definition was created in the document's numbering.
        assert!(body.numbering.as_ref().is_some_and(|n| !n.nums.is_empty()));
        // One history entry takes it all back.
        let undone = undo(&body, &inverses);
        assert_eq!(texts(&undone), ["XY"]);
        assert_eq!(
            paras(&undone)[0].properties.alignment,
            Some(TextAlignment::Center)
        );
        assert_eq!(paras(&undone)[0].properties.num_id, None);
    }

    #[test]
    fn a_heading_pasted_into_an_empty_paragraph_fills_it() {
        let (body, inverses, plan) = pasted(&body_of(vec![para("")]), 0, 0, &heading_and_list());
        assert_eq!(texts(&body), ["Title", "first", "second"]);
        assert_eq!(plan.caret, (2, 6));
        assert_eq!(paras(&body)[0].style_id.as_deref(), Some("Heading1"));
        assert_eq!(texts(&undo(&body, &inverses)), [""]);
    }

    #[test]
    fn a_formatted_paste_after_a_list_item_ends_the_list() {
        // A plain paragraph after a bullet in the paste is not a bullet: the split copied the
        // item's numbering, the paragraph's own properties replace them.
        let paste = RichPaste {
            paragraphs: vec![
                PasteParagraph {
                    list: Some((ListKind::Number, 0)),
                    runs: vec![run("one")],
                    ..Default::default()
                },
                PasteParagraph {
                    runs: vec![run("after")],
                    ..Default::default()
                },
            ],
        };
        let (body, _, _) = pasted(&body_of(vec![para("")]), 0, 0, &paste);
        assert_eq!(texts(&body), ["one", "after"]);
        let items: Vec<bool> = paras(&body)
            .iter()
            .map(|p| p.properties.num_id.is_some())
            .collect();
        assert_eq!(items, [true, false]);
    }

    #[test]
    fn a_plain_paste_into_a_list_item_stays_in_the_list() {
        let mut dest = para("X");
        dest.properties.num_id = Some(3);
        dest.properties.ilvl = Some(0);
        let (body, _, _) = pasted(&body_of(vec![dest]), 0, 1, &RichPaste::plain("a\nb"));
        assert_eq!(texts(&body), ["Xa", "b"]);
        assert_eq!(paras(&body)[0].properties.num_id, Some(3));
        assert_eq!(
            paras(&body)[1].properties.num_id,
            None,
            "the second paragraph is a paragraph of its own"
        );
    }

    #[test]
    fn plain_text_at_a_bold_caret_is_not_bold() {
        // The engine's InsertText inserts into the caret's run, so the pasted text would
        // inherit its bold — the plan makes it explicitly plain.
        let dest = DocxParagraph {
            runs: vec![
                DocxRun {
                    text: "X".into(),
                    bold: true,
                    ..Default::default()
                },
                DocxRun {
                    text: "Y".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (body, inverses, _) = pasted(&body_of(vec![dest]), 0, 1, &RichPaste::plain("a"));
        let p = paras(&body)[0];
        assert!(
            !p.runs
                .iter()
                .find(|r| r.text == "a")
                .expect("pasted run")
                .bold
        );
        assert!(p.runs.iter().find(|r| r.text == "X").unwrap().bold);
        assert!(!p.runs.iter().find(|r| r.text == "Y").unwrap().bold);
        let undone = undo(&body, &inverses);
        assert_eq!(texts(&undone), ["XY"]);
        assert!(paras(&undone)[0].runs.iter().all(|r| r.text != "a"));
    }

    #[test]
    fn links_reuse_the_document_relationship_and_mint_one_per_address() {
        let mut body = body_of(vec![para("")]);
        body.hyperlink_rels.push(Relationship {
            id: "rId7".into(),
            rel_type: HYPERLINK_REL_TYPE.into(),
            target: "https://example.com/".into(),
            target_mode: Some("External".into()),
        });
        let paste = RichPaste {
            paragraphs: vec![PasteParagraph {
                runs: vec![
                    PasteRun {
                        link: Some("https://example.com/".into()),
                        ..run("one")
                    },
                    PasteRun {
                        link: Some("https://example.com/".into()),
                        ..run("two")
                    },
                    PasteRun {
                        link: Some("https://other.example/".into()),
                        ..run("three")
                    },
                    PasteRun {
                        link: Some("https://third.example/".into()),
                        ..run("four")
                    },
                ],
                ..Default::default()
            }],
        };
        let (body, inverses, _) = pasted(&body, 0, 0, &paste);
        let rids: Vec<&str> = paras(&body)[0]
            .runs
            .iter()
            .filter_map(|r| r.hyperlink_rid.as_deref())
            .collect();
        assert_eq!(rids, ["rId7", "rId7", "rIdLink1", "rIdLink2"]);
        assert_eq!(body.hyperlink_rels.len(), 3);
        // Undo unlinks the text; the relationships stay listed (the engine never drops one).
        let undone = undo(&body, &inverses);
        assert_eq!(texts(&undone), [""]);
        assert!(paras(&undone)[0]
            .runs
            .iter()
            .all(|r| r.hyperlink_rid.is_none()));
    }

    #[test]
    fn a_paste_survives_save_and_reopen() {
        // Through the real serializer and parser: the heading style, the numbering and the
        // hyperlink relationship all reach the file.
        let mut paste = heading_and_list();
        paste.paragraphs[1].runs[0].link = Some("https://example.com/first".into());
        let (body, _, _) = pasted(&body_of(vec![para("")]), 0, 0, &paste);
        let doc = wo_ooxml::model::OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: vec![],
            main_part: Some("word/document.xml".into()),
            shared_strings: vec![],
            part_count: 0,
            core_properties: Default::default(),
            relationships: vec![],
            docx_body: Some(body),
            xlsx_workbook: None,
        };
        let bytes = wo_ooxml::OoxmlSerializer::new()
            .serialize(&doc)
            .expect("serialize");
        let reopened = wo_ooxml::OoxmlParser::new()
            .parse(&bytes)
            .expect("reparse")
            .docx_body
            .expect("body");
        assert_eq!(texts(&reopened), ["Title", "first", "second"]);
        assert_eq!(paras(&reopened)[0].style_id.as_deref(), Some("Heading1"));
        assert!(paras(&reopened)[1].properties.num_id.is_some());
        assert!(paras(&reopened)[2].properties.num_id.is_some());
        assert!(paras(&reopened)[1]
            .runs
            .iter()
            .all(|r| r.hyperlink_rid.is_some()));
        assert_eq!(reopened.hyperlink_rels.len(), 1);
    }

    #[test]
    fn errors_for_a_bad_caret_or_an_empty_paste() {
        let dest = para("XY");
        let err = paste_ops(&dest, 0, 3, &RichPaste::plain("a"), &[]).unwrap_err();
        assert_eq!(
            err,
            DocOpError::OutOfRange("char index 3 in paragraph 0 (total: 2)".to_string())
        );
        let err = paste_ops(&dest, 0, 1, &RichPaste::default(), &[]).unwrap_err();
        assert!(matches!(err, DocOpError::Invalid(_)));
    }

    #[test]
    fn plain_text_helpers() {
        let paste = RichPaste::plain("a\nbb");
        assert_eq!(paste.text(), "a\nbb");
        assert_eq!(paste.chars(), 3);
        assert_eq!(paste.paragraphs.len(), 2);
        assert!(!paste.paragraphs[0].formatted());
        assert!(!paste.paragraphs[0].is_empty());
        assert!(RichPaste::plain("").paragraphs[0].is_empty());
    }
}

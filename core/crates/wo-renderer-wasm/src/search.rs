//! Text search over the document model (DD-SEARCH, dialog D1 "Find and replace").
//!
//! [`find_matches`] is the one pure search: it walks the FLAT paragraphs (the caret's unit —
//! `cursor.para` indexes `flat_paragraphs`, body blocks and table cells in layout order),
//! concatenates each paragraph's run texts and reports char-offset matches. Every consumer
//! (the `search_document` / `replace_matches` wasm exports, the ribbon dialog) goes through
//! it, so counting, navigation and replacement can never disagree.
//!
//! Matches are non-overlapping, left-to-right, in paragraph order. `whole_words` requires
//! both neighbours of a match to be non-alphanumeric (paragraph edges count as boundaries).

use wo_ooxml::model::{DocxBlock, DocxBody, DocxParagraph, DocxRun};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::layout::flat_paragraphs;
use crate::{paragraph_at, paragraph_at_mut};

/// Collapse the active selection to its head (the caret stays where it is, the anchor is
/// dropped) — the find dialog's Escape. VISUAL ONLY: no text is deleted. It lives here, not
/// in lib.rs, because the crate-internal `collapse_selection(doc_handle, &mut body)` of the
/// EDIT path already owns that name there (it deletes the selected range).
#[wasm_bindgen]
pub fn collapse_selection(doc_handle: u32) {
    if crate::selection_active(doc_handle) {
        crate::clear_anchor(doc_handle);
    }
}

/// One hit: flat paragraph `para`, char offsets `[start, end)` in the paragraph's
/// concatenated run text (the caret's indexing unit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Match {
    pub para: usize,
    pub start: u32,
    pub end: u32,
}

/// Case-insensitive char equality that PRESERVES the 1:1 char mapping (unlike
/// `str::to_lowercase`, which can change the char count): each pair is folded on its own.
fn chars_eq(a: char, b: char, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

fn slice_eq(hay: &[char], needle: &[char], at: usize, case_sensitive: bool) -> bool {
    hay[at..at + needle.len()]
        .iter()
        .zip(needle.iter())
        .all(|(a, b)| chars_eq(*a, *b, case_sensitive))
}

/// Both neighbours outside the match are non-alphanumeric (or the paragraph edge).
fn is_whole_word(hay: &[char], start: usize, end: usize) -> bool {
    let before_ok = start == 0 || !hay[start - 1].is_alphanumeric();
    let after_ok = end >= hay.len() || !hay[end].is_alphanumeric();
    before_ok && after_ok
}

/// Non-overlapping, left-to-right matches of `query` over the whole body. Empty query → none.
pub(crate) fn find_matches(
    body: &DocxBody,
    query: &str,
    case_sensitive: bool,
    whole_words: bool,
) -> Vec<Match> {
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (para, path) in flat_paragraphs(body).into_iter().enumerate() {
        let Some(p) = paragraph_at(body, path) else {
            continue;
        };
        let hay: Vec<char> = p.runs.iter().flat_map(|r| r.text.chars()).collect();
        let mut i = 0usize;
        while i + needle.len() <= hay.len() {
            if slice_eq(&hay, &needle, i, case_sensitive) {
                if !whole_words || is_whole_word(&hay, i, i + needle.len()) {
                    out.push(Match {
                        para,
                        start: i as u32,
                        end: (i + needle.len()) as u32,
                    });
                }
                i += needle.len(); // non-overlapping: jump past the match
            } else {
                i += 1;
            }
        }
    }
    out
}

/// The flat paragraph at `flat_idx` as a mutable model paragraph (None for out-of-range).
fn para_mut<'a>(body: &'a mut DocxBody, flat_idx: usize) -> Option<&'a mut DocxParagraph> {
    let path = *flat_paragraphs(body).get(flat_idx)?;
    paragraph_at_mut(body, path)
}

/// Replace `[start, end)` in ONE paragraph's runs with `replacement`, keeping the run
/// formats: the untouched head/tail of boundary runs survive, and the replacement text
/// inherits the format of the run that owns `start`. Never touches neighbouring paragraphs —
/// a paragraph stays a paragraph (the select-all+insert trick is forbidden).
pub(crate) fn replace_range_in_para(
    para: &mut DocxParagraph,
    start: usize,
    end: usize,
    replacement: &str,
) {
    let mut out: Vec<DocxRun> = Vec::new();
    let mut pos = 0usize; // char offset of the current run's start
    let mut donor: Option<DocxRun> = None; // format of the run owning `start`
    let mut donor_is_current = false; // donor taken from the run being cut (→ merge rep+tail)
    let mut inserted = replacement.is_empty();

    for mut run in std::mem::take(&mut para.runs) {
        let chars: Vec<char> = run.text.chars().collect();
        let len = chars.len();
        let (rs, re) = (pos, pos + len);
        pos = re;

        if donor.is_none() && re > start {
            donor = Some(run.clone());
            donor_is_current = true;
        } else if donor.is_none() {
            donor_is_current = false;
        }
        if re <= start {
            out.push(run); // entirely before the range
            continue;
        }
        if rs >= end {
            if !inserted {
                // range ended before this run: splice the replacement in front of it
                inserted = true;
                if let Some(mut d) = donor.take() {
                    d.text = replacement.to_string();
                    out.push(d);
                }
            }
            out.push(run); // entirely after the range
            continue;
        }

        // The range overlaps this run: keep its head/tail around the cut.
        let head_end = start.saturating_sub(rs).min(len);
        let tail_start = end.saturating_sub(rs).min(len);
        let mut head_run = run.clone();
        head_run.text = chars[..head_end].iter().collect();
        if !head_run.text.is_empty() {
            out.push(head_run);
        }
        let mut tail_run = run.clone();
        tail_run.text = chars[tail_start..].iter().collect();
        let has_tail = !tail_run.text.is_empty();
        if !inserted {
            inserted = true;
            let mut d = donor.take().expect("overlap implies a format donor");
            if donor_is_current && has_tail {
                // the replacement and the kept tail share THIS run's format: one run
                d.text = format!("{replacement}{}", tail_run.text);
                out.push(d);
            } else {
                d.text = replacement.to_string();
                out.push(d);
                if has_tail {
                    out.push(tail_run);
                }
            }
        } else if has_tail {
            out.push(tail_run);
        }
    }
    if !inserted {
        // the range ran to the paragraph's end: the replacement lands last
        if let Some(mut d) = donor {
            d.text = replacement.to_string();
            out.push(d);
        }
    }
    if out.is_empty() {
        out.push(DocxRun::default());
    }
    para.runs = out;
}

/// Replace ONE match in the body. `match_start`/`match_end` are the char offsets REPORTED BY
/// [`find_matches`] for `flat_idx` — the caller re-searches on the current body first, so the
/// offsets are always fresh. Returns the caret position past the replacement.
pub(crate) fn replace_match_in_body(
    body: &mut DocxBody,
    flat_idx: usize,
    start: u32,
    end: u32,
    replacement: &str,
) -> usize {
    if let Some(p) = para_mut(body, flat_idx) {
        replace_range_in_para(p, start as usize, end as usize, replacement);
    }
    flat_idx // caller advances the caret to (flat_idx, start + replacement.chars().count())
}

/// Body paragraphs' concatenated texts (test + caller convenience).
#[allow(dead_code)]
pub(crate) fn para_texts(body: &DocxBody) -> Vec<String> {
    body.blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(
                p.runs
                    .iter()
                    .flat_map(|r| r.text.chars())
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect()
}

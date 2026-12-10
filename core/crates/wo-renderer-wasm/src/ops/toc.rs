//! Toc — engine ops of the toc family (`crate::ops`).
//!
//! Scope: the reference fields, all as complex fields (begin / instruction / separate /
//! cached result / end — the form wo-ooxml parses and serializes verbatim).
//! ` TOC \o "1-3" \h ` is the table of contents, collected from the paragraphs' outline
//! levels (exactly what the Heading buttons set), cached result one line per entry.
//! ` TOC \c "Figure" \h ` is the table of figures, collected from the caption paragraphs
//! (those carrying a ` SEQ ` field), which it also NUMBERS: every matching SEQ field's
//! cached result becomes its 1-based caption number, so the caption line reads "Figure 1".
//! ` XE "term" ` is an index entry mark at the caret (a "term:sub" term nests under the
//! main entry); invisible, like Word's (no separate, no cached result, nothing renders).
//! ` INDEX ` is the compiled index, terms grouped under their first letter, one line each,
//! sub-entries indented under their term.
//! The cached result between `separate` and `end` is what renders until a consumer
//! recalculates; `update-toc` / `update-index` rewrite exactly that span from the document.
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! (`paragraph_at_mut`, `split_run_at`, …) through [`OpCtx`]. `lib.rs` stores the body, clears
//! a consumed selection and re-lays out after you return.
//! Contract: a bare caret / missing value is an `Err` whose text does NOT start with the op
//! name; unit tests live in [`toc_tests`] (inline — a separate `toc_tests.rs` would not be
//! this family's file).
use super::OpCtx;
use crate::toc_pages::{self, RowEntry, RowOpts};
use crate::{flat_paragraphs, paragraph_at_mut, split_run_at};
use std::collections::{BTreeMap, HashSet};
use wo_ooxml::model::{
    DocxBlock, DocxBody, DocxField, DocxParagraph, DocxRun, FieldKind, FieldMarker,
};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-toc",
    "add-toc-text",
    "update-toc",
    "insert-index",
    "insert-index-entry",
    "update-index",
    "insert-table-of-figures",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-toc" => insert_toc(value, ctx),
        "add-toc-text" => add_toc_text(value, ctx),
        "update-toc" => update_toc(value, ctx),
        "insert-index" => insert_index(ctx),
        "insert-index-entry" => insert_index_entry(value, ctx),
        "update-index" => update_index(ctx),
        "insert-table-of-figures" => insert_table_of_figures(value, ctx),
        _ => Err(format!("unknown op for the toc family: `{op}`")),
    }
}

// ── the pieces ──────────────────────────────────────────────────────────────────────────

/// The plain text of `para` (marker runs carry none, so a field's plumbing never shows).
fn para_text(para: &DocxParagraph) -> String {
    para.runs
        .iter()
        .flat_map(|r| r.text.chars())
        .collect::<String>()
}

/// A complex field with the cached result `shown` (what renders until updated).
fn make_field(instruction: &str, shown: &str) -> DocxField {
    DocxField {
        cached_result: Some(shown.to_string()),
        complex: true,
        ..DocxField::new(instruction)
    }
}

/// The runs of a complex field: begin / instruction / separate / result / end — or, with
/// `shown` `None` (an XE mark), just begin / instruction / end: invisible, like Word's.
fn field_runs(instruction: &str, shown: Option<&str>) -> Vec<DocxRun> {
    let mut runs = vec![
        DocxRun {
            field: Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            ..Default::default()
        },
        DocxRun {
            field: Some(FieldMarker::Instruction(instruction.to_string())),
            ..Default::default()
        },
    ];
    if let Some(text) = shown {
        runs.push(DocxRun {
            field: Some(FieldMarker::Separate),
            ..Default::default()
        });
        runs.push(DocxRun {
            text: text.to_string(),
            ..Default::default()
        });
    }
    runs.push(DocxRun {
        field: Some(FieldMarker::End),
        ..Default::default()
    });
    runs
}

/// The complex field in `runs` whose instruction satisfies `is_it`:
/// `(instruction run index, separate run index, end run index)` of the FIRST match
/// (`separate` `None` when the field carries no result — an XE mark). `None` without an end
/// marker (an unterminated instruction is nobody's field to rewrite).
fn field_span(
    runs: &[DocxRun],
    is_it: impl Fn(&str) -> bool,
) -> Option<(usize, Option<usize>, usize)> {
    let instr = runs.iter().position(
        |run| matches!(&run.field, Some(FieldMarker::Instruction(text)) if is_it(text)),
    )?;
    let mut separate = None;
    for (j, run) in runs.iter().enumerate().skip(instr + 1) {
        match &run.field {
            Some(FieldMarker::Separate) => separate = Some(j),
            Some(FieldMarker::End) => return Some((instr, separate, j)),
            _ => {}
        }
    }
    None
}

/// Put the new cached result `text` into the field at `span`: the runs between `separate`
/// and `end` become one result run (a field without a separate gains one before its end).
fn rewrite_result(para: &mut DocxParagraph, span: (usize, Option<usize>, usize), text: &str) {
    rewrite_result_runs(
        para,
        span,
        vec![DocxRun {
            text: text.to_string(),
            ..Default::default()
        }],
    );
}

/// [`rewrite_result`] for a MULTI-run result — the TOC rows (an entry run and its page
/// number run each) the two-pass builder writes; the runs land between `separate` and
/// `end` verbatim, hyperlinks included.
fn rewrite_result_runs(
    para: &mut DocxParagraph,
    span: (usize, Option<usize>, usize),
    runs: Vec<DocxRun>,
) {
    let (instr, separate, end) = span;
    match separate {
        Some(sep) => {
            para.runs.splice(sep + 1..end, runs);
        }
        None => {
            let separate = DocxRun {
                field: Some(FieldMarker::Separate),
                ..Default::default()
            };
            para.runs.splice(instr + 1..end, [separate]);
            para.runs.splice(instr + 2..instr + 2, runs);
        }
    }
}

/// The quoted value of the `\sw "…"` switch in a field instruction (`\o "1-3"`, `\c "Figure"`).
fn quoted_switch(instruction: &str, sw: char) -> Option<String> {
    let mut rest = instruction;
    while let Some(at) = rest.find('\\') {
        let after = &rest[at + 1..];
        if let Some(after) = after.strip_prefix(sw) {
            let tail = after.trim_start().strip_prefix('"')?;
            let end = tail.find('"')?;
            return Some(tail[..end].to_string());
        }
        rest = after;
    }
    None
}

/// The heading range a TOC instruction collects (`\o "1-3"`; default and clamped 1..=3).
fn toc_range(instruction: &str) -> (u32, u32) {
    let (lo, hi) = match quoted_switch(instruction, 'o') {
        Some(range) => range
            .split_once('-')
            .and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?)))
            .unwrap_or((1, 3)),
        None => (1, 3),
    };
    if !(1..=9).contains(&lo) || lo > hi {
        return (1, 3);
    }
    (lo, hi.min(9))
}

/// The document's headings in `lo..=hi`, in order: `(level, text)` of every paragraph whose
/// outline level is in range (the Heading buttons set it) — skipping the paragraphs that
/// carry a TOC themselves (an updated TOC must never collect its own lines as entries).
fn collect_headings(body: &DocxBody, lo: u32, hi: u32) -> Vec<(u32, String)> {
    collect_headings_with_blocks(body, lo, hi)
        .into_iter()
        .map(|(_, level, text)| (level, text))
        .collect()
}

/// [`collect_headings`] with the block index each heading lives at — the bookmark mint
/// and the page measurement are block-indexed.
fn collect_headings_with_blocks(body: &DocxBody, lo: u32, hi: u32) -> Vec<(usize, u32, String)> {
    body.blocks
        .iter()
        .enumerate()
        .filter_map(|(bi, b)| {
            let DocxBlock::Paragraph(p) = b else {
                return None;
            };
            if p.fields.iter().any(|f| f.kind == FieldKind::Toc) {
                return None;
            }
            let level = p.properties.outline_level?;
            (lo <= level && level <= hi).then_some({ (bi, level, para_text(p).trim().to_string()) })
        })
        .collect()
}

/// The cached result for a TOC of `headings`: one line per entry, sub-levels indented two
/// spaces per level below `lo`; Word's placeholder when there is nothing to collect.
fn toc_result(headings: &[(u32, String)], lo: u32) -> String {
    if headings.is_empty() {
        return "No table of contents entries found.".into();
    }
    headings
        .iter()
        .map(|(level, text)| format!("{}{}", "  ".repeat(level.saturating_sub(lo) as usize), text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `(instruction, separate, end)` run spans of `para`'s TOC fields — one per catalogue
/// Toc field, matched by its exact instruction.
fn toc_spans(para: &DocxParagraph) -> Vec<(usize, Option<usize>, usize)> {
    para.fields
        .iter()
        .filter(|f| f.kind == FieldKind::Toc)
        .filter_map(|f| {
            let instruction = f.instruction.clone();
            field_span(&para.runs, |t| t == instruction.as_str())
        })
        .collect()
}

/// The block indexes of the paragraphs carrying a TOC field — update-toc and add-toc-text
/// rebuild through them.
fn toc_paras(body: &DocxBody) -> Vec<usize> {
    body.blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match b {
            DocxBlock::Paragraph(p) => p
                .fields
                .iter()
                .any(|f| f.kind == FieldKind::Toc)
                .then_some(i),
            _ => None,
        })
        .collect()
}

/// Number the captions: every paragraph carrying a ` SEQ ` field that names `label`
/// (case-insensitive, the way the field dialog writes it) gets its SEQ's cached result set
/// to its 1-based number — the caption line then reads "Figure 1 …" — and is returned in
/// order, the lines a table of figures lists.
pub(super) fn number_captions(body: &mut DocxBody, label: &str) -> Vec<String> {
    number_captions_with_blocks(body, label)
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// [`number_captions`] with the caption paragraph's block index (the bookmark mint and
/// the two-pass page measurement are block-indexed). The numbers follow each SEQ field's
/// own switches: ` \r <n> ` restarts the running counter at `n` (the chapter-numbered
/// captions the caption dialog composes) and ` \* <fmt> ` spells it (ARABIC / alphabetic /
/// ALPHABETIC / roman / ROMAN — Word's numbering choices; missing = ARABIC).
pub(super) fn number_captions_with_blocks(
    body: &mut DocxBody,
    label: &str,
) -> Vec<(usize, String)> {
    let want = label.trim().to_ascii_uppercase();
    let names_it = |f: &DocxField| {
        f.kind == FieldKind::Seq && f.instruction.to_ascii_uppercase().contains(&want)
    };
    let mut captions = Vec::new();
    // The running SEQ counter of `label` (document order), honouring ` \r ` restarts.
    let mut counter: u32 = 0;
    for (bi, block) in body.blocks.iter_mut().enumerate() {
        let DocxBlock::Paragraph(para) = block else {
            continue;
        };
        if !para.fields.iter().any(names_it) {
            continue;
        }
        let span = field_span(&para.runs.clone(), |t| {
            t.trim_start().to_ascii_uppercase().starts_with("SEQ")
        });
        let Some((instr, separate, end)) = span else {
            continue;
        };
        // The instruction lives in the marker carry (marker runs carry no text) — the
        // switches are read from there, not from the run text.
        let instruction = match &para.runs[instr].field {
            Some(FieldMarker::Instruction(t)) => t.clone(),
            _ => String::new(),
        };
        counter = match numeric_switch(&instruction, 'r') {
            Some(n) => n,
            None => counter + 1,
        };
        let number = crate::list_settings::format_counter(
            counter,
            match format_switch(&instruction).unwrap_or("ARABIC") {
                "alphabetic" => "lowerLetter",
                "ALPHABETIC" => "upperLetter",
                "roman" => "lowerRoman",
                "ROMAN" => "upperRoman",
                _ => "decimal",
            },
        );
        // The result run between separate and end becomes the number (a SEQ without one
        // gains it before the end marker) — the number is what renders.
        match separate {
            Some(sep) if end > sep + 1 => para.runs[sep + 1].text = number.clone(),
            Some(sep) => para.runs.insert(
                sep + 1,
                DocxRun {
                    text: number.clone(),
                    ..Default::default()
                },
            ),
            None => rewrite_result(para, (instr, separate, end), &number),
        }
        if let Some(f) = para.fields.iter_mut().find(|f| names_it(f)) {
            f.cached_result = Some(number);
        }
        captions.push((bi, para_text(para).trim().to_string()));
    }
    captions
}

/// The ` \<sw> <n> ` numeric switch of a field instruction (` \r 2 ` — Word's restart):
/// the FIRST `\sw` occurrence's value, `None` when absent (or not numeric).
fn numeric_switch(instruction: &str, sw: char) -> Option<u32> {
    let mut rest = instruction;
    while let Some(at) = rest.find('\\') {
        let after = &rest[at + 1..];
        if after.starts_with(sw) {
            let tail = after[1..].trim_start();
            let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                return digits.parse().ok();
            }
        }
        rest = after;
    }
    None
}

/// The ` \* <token> ` general-format switch of a field instruction (` \* ARABIC `),
/// `None` when the field carries no ` \* `.
fn format_switch(instruction: &str) -> Option<&str> {
    let mut rest = instruction;
    while let Some(at) = rest.find('\\') {
        let after = &rest[at + 1..];
        if let Some(tail) = after.strip_prefix('*') {
            let tail = tail.trim_start();
            let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
            return Some(&tail[..end]);
        }
        rest = after;
    }
    None
}

/// The index entries of the document, from the catalogue's `XE` fields, in document order:
/// `(term, sub-entry)` — `XE "Rust:borrow checker"` nests under "Rust".
fn collect_xe_entries(body: &DocxBody) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for para in body.paragraphs() {
        for f in &para.fields {
            let instr = f.instruction.trim();
            if !instr.to_ascii_uppercase().starts_with("XE") {
                continue;
            }
            let Some(start) = instr.find('"') else {
                continue;
            };
            let quoted = &instr[start + 1..];
            let term = match quoted.find('"') {
                Some(end) => &quoted[..end],
                None => quoted,
            };
            let (term, sub) = match term.split_once(':') {
                Some((t, s)) => (t.trim().to_string(), s.trim().to_string()),
                None => (term.trim().to_string(), String::new()),
            };
            if !term.is_empty() {
                entries.push((term, sub));
            }
        }
    }
    entries
}

/// The compiled index of `entries`: terms sorted under their first letter, one line each,
/// sub-entries indented under their term; the placeholder when nothing is marked.
fn index_result(entries: &[(String, String)]) -> String {
    if entries.is_empty() {
        return "No index entries found.".into();
    }
    // BTreeMap: the letters and the terms come out sorted; repeated marks collapse (Word
    // lists a term once), the sub-entries sort too.
    let mut groups: BTreeMap<char, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for (term, sub) in entries {
        let letter = term
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .unwrap_or('#');
        if !seen.insert((term.clone(), sub.clone())) {
            continue;
        }
        groups
            .entry(letter)
            .or_default()
            .entry(term.clone())
            .or_default()
            .push(sub.clone());
    }
    let mut lines = Vec::new();
    for (letter, terms) in groups {
        lines.push(letter.to_string());
        for (term, mut subs) in terms {
            lines.push(term);
            subs.sort();
            subs.dedup();
            for sub in subs.into_iter().filter(|s| !s.is_empty()) {
                lines.push(format!("  {sub}"));
            }
        }
    }
    lines.join("\n")
}

/// A complex field for `field` at the caret. A TABLE field (a TOC, the figures table, the
/// index) goes into a NEW empty paragraph inserted after the caret's block — Word inserts
/// them as blocks, the caret paragraph (often the last heading itself) keeps its level, and
/// the container never collects foreign text. An INLINE field (an XE mark) splices its runs
/// in at the caret, after any zero-width marker runs already there (a second field lands
/// AFTER the first one's end, never inside it). The typed catalogue gains the field either
/// way; the block container is never a heading. The cached result is the plain text
/// ([`FieldResult::Text`], one result run) or the builder's multi-run rows
/// ([`FieldResult::Rows`]).
pub(super) enum FieldResult<'a> {
    Text(&'a str),
    Rows(Vec<DocxRun>),
    /// No result at all (an XE mark — invisible, like Word's).
    Mark,
}

impl FieldResult<'_> {
    /// The complete run sequence of a complex field with this result.
    fn runs_of(self, instruction: &str) -> Vec<DocxRun> {
        let mut runs = vec![
            DocxRun {
                field: Some(FieldMarker::Begin {
                    dirty: false,
                    locked: false,
                }),
                ..Default::default()
            },
            DocxRun {
                field: Some(FieldMarker::Instruction(instruction.to_string())),
                ..Default::default()
            },
        ];
        match self {
            FieldResult::Text(text) => {
                runs.push(DocxRun {
                    field: Some(FieldMarker::Separate),
                    ..Default::default()
                });
                runs.push(DocxRun {
                    text: text.to_string(),
                    ..Default::default()
                });
            }
            FieldResult::Rows(rows) => {
                runs.push(DocxRun {
                    field: Some(FieldMarker::Separate),
                    ..Default::default()
                });
                runs.extend(rows);
            }
            FieldResult::Mark => {}
        }
        runs.push(DocxRun {
            field: Some(FieldMarker::End),
            ..Default::default()
        });
        runs
    }
}

pub(super) fn insert_field_at_caret(
    ctx: &mut OpCtx,
    field: DocxField,
    shown: FieldResult<'_>,
    block: bool,
) -> Result<(), String> {
    let runs = shown.runs_of(&field.instruction);
    insert_field_runs_at_caret(ctx, field, runs, block)
}

/// [`insert_field_at_caret`] with the run sequence already built (the rows' shape).
pub(super) fn insert_field_runs_at_caret(
    ctx: &mut OpCtx,
    field: DocxField,
    runs: Vec<DocxRun>,
    block: bool,
) -> Result<(), String> {
    let missing = || "there is no paragraph at the caret".to_string();
    let flat = flat_paragraphs(ctx.body);
    let Some(path) = flat.get(ctx.cursor.para).copied() else {
        return Err(missing());
    };
    if block {
        if let crate::BlockPath::BodyBlock(b) = path {
            let at = (b + 1).min(ctx.body.blocks.len());
            let mut para = DocxParagraph {
                runs,
                fields: vec![field],
                ..Default::default()
            };
            para.properties.outline_level = None;
            ctx.body.blocks.insert(at, DocxBlock::Paragraph(para));
            return Ok(());
        }
    }
    let Some(para) = paragraph_at_mut(ctx.body, path) else {
        return Err(missing());
    };
    let at = split_run_at(para, ctx.cursor.char_idx, true);
    para.runs.splice(at..at, runs);
    para.fields.push(field);
    if block {
        para.properties.outline_level = None;
    }
    Ok(())
}

// ── the ops ─────────────────────────────────────────────────────────────────────────────

/// The dialog's composed value (DD-TOC): the settings JSON the Table-of-contents dialog
/// sends on OK. The legacy string values (`"1-3"`, a caption label) stay `None` — the
/// panel's old shape, exactly today's behaviour (text-only rows, links per ` \h `).
#[derive(Debug, Clone)]
struct TocSpec {
    /// ` TOC \o ` heading range (a plain TOC).
    levels: Option<(u32, u32)>,
    /// Rows carry the two-pass page numbers.
    pages: bool,
    /// The number is a right-aligned cell (tab) — the layout draws the leader.
    right_align: bool,
    /// Entry runs are internal hyperlinks (` \h `).
    links: bool,
    /// A figures table: the caption label + whether rows carry label and number (` \c `
    /// vs ` \a `, the real Word pair the dialog's "Include label and number" picks).
    caption: Option<(String, bool)>,
    /// The leader between entry text and page number: dots (the default band the layout
    /// paints) or none (` \p "none" ` — the one private spelling, Word's separator
    /// switch, read back by the layout and the rebuilds so an OFF leader survives them).
    leader_none: bool,
}

/// Parse the op value: `None` for the legacy string shapes, `Some(spec)` for the dialog's
/// JSON. A `{`-shaped value that is not valid JSON is an honest `Err`.
fn parse_spec(value: &str) -> Result<Option<TocSpec>, String> {
    let t = value.trim();
    if t.is_empty() || !t.starts_with('{') {
        return Ok(None);
    }
    let j: serde_json::Value = serde_json::from_str(t)
        .map_err(|_| "the settings look like {\"levels\":\"1-3\", …} (JSON)".to_string())?;
    let levels = match j.get("levels") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => match parse_range(s) {
            Ok(range) => Some(range),
            Err(e) => return Err(e),
        },
        Some(_) => {
            return Err("the heading levels look like \"1-3\" (two numbers, low first)".into())
        }
    };
    let caption = match j.get("caption") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some((
            s.clone(),
            j.get("fullCaption")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        )),
        Some(_) => return Err("the caption label is a string (Figure, Table …)".into()),
    };
    // The figures table's Leader ("dots" — the default band — or "none") and the "Build
    // table of figures from" radio: `caption` is the branch the engine honours; the
    // style branch is refused loudly instead of building a table from nothing.
    let leader_none = match j.get("leader") {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::String(s)) => match s.as_str() {
            "dots" => false,
            "none" => true,
            other => {
                return Err(format!("the leader is \"dots\" or \"none\" (got \"{other}\")"))
            }
        },
        Some(_) => return Err("the leader is \"dots\" or \"none\"".into()),
    };
    match j.get("buildFrom") {
        None | Some(serde_json::Value::Null) => {}
        Some(serde_json::Value::String(s)) => match s.as_str() {
            "" | "caption" => {}
            "style" => {
                return Err(
                    "collecting the table of figures from a named style is not implemented — build it from a caption label".into(),
                )
            }
            other => {
                return Err(format!(
                    "the table is built from \"caption\" or \"style\" (got \"{other}\")"
                ))
            }
        },
        Some(_) => return Err("buildFrom is \"caption\" or \"style\"".into()),
    }
    Ok(Some(TocSpec {
        levels,
        pages: j.get("pages").and_then(|v| v.as_bool()).unwrap_or(false),
        right_align: j
            .get("rightAlign")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        links: j.get("links").and_then(|v| v.as_bool()).unwrap_or(false),
        caption,
        leader_none,
    }))
}

/// The heading range "1-3" (two numbers, low first, both 1..=9).
fn parse_range(s: &str) -> Result<(u32, u32), String> {
    let parsed = s
        .split_once('-')
        .and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?)));
    match parsed {
        Some((lo, hi)) if (1..=9).contains(&lo) && lo <= hi && hi <= 9 => Ok((lo, hi)),
        _ => Err("the heading levels look like \"1-3\" (two numbers, low first)".into()),
    }
}

/// The instruction the spec spells — the real Word switches and nothing else. The
/// instruction is the field's persisted definition; the rows are rebuilt from it.
fn compose_instruction(spec: &TocSpec) -> String {
    let links = if spec.links { r#" \h"# } else { "" };
    // The leader is not a Word switch (Word's TOC styles carry the tab leader): an OFF
    // leader spells the one private ` \p "none" ` — Word's separator switch, read back by
    // the layout and the rebuilds. Dots (the default) spell nothing.
    let leader = if spec.leader_none { r#" \p "none""# } else { "" };
    match (&spec.caption, spec.levels) {
        (Some((label, true)), _) => format!(r#" TOC \c "{label}"{links}{leader} "#),
        (Some((label, false)), _) => format!(r#" TOC \a "{label}"{links}{leader} "#),
        (None, Some((lo, hi))) => format!(r#" TOC \o "{lo}-{hi}"{links}{leader} "#),
        (None, None) => format!(r#" TOC \o "1-3"{links}{leader} "#),
    }
}

/// The TOC entries for a plain TOC over `lo..=hi` — headings with their two-pass page
/// numbers and the ` \h ` bookmark anchors minted as `opts` asks (Word's hidden `_Toc…`
/// marks; see `toc_pages`).
fn heading_entries(
    body: &mut DocxBody,
    doc_handle: u32,
    lo: u32,
    hi: u32,
    opts: RowOpts,
) -> Vec<RowEntry> {
    let blocks = collect_headings_with_blocks(body, lo, hi);
    let bis: Vec<usize> = blocks.iter().map(|(bi, _, _)| *bi).collect();
    let anchors = if opts.links {
        toc_pages::ensure_heading_bookmarks(body, &bis)
    } else {
        Vec::new()
    };
    let pages = if opts.pages {
        toc_pages::block_pages(body, doc_handle)
    } else {
        BTreeMap::new()
    };
    blocks
        .into_iter()
        .enumerate()
        .map(|(i, (bi, level, text))| RowEntry {
            level,
            text,
            page: pages.get(&bi).copied(),
            anchor: anchors.get(i).cloned(),
        })
        .collect()
}

/// The figures entries: the captions of `label`, numbered by
/// [`number_captions_with_blocks`], their `Label N ` prefix stripped when `full` is false
/// (the ` TOC \a ` shape). `pages` on (`opts.pages`) measures each caption's 1-based page
/// through the SAME two-pass layout the plain TOC's rows get
/// ([`toc_pages::block_pages`] — the body AS IT IS, after the renumbering). Returns the
/// entries and the caption count (0 = the placeholder).
fn figure_entries(
    body: &mut DocxBody,
    doc_handle: u32,
    label: &str,
    full: bool,
    opts: RowOpts,
) -> (Vec<RowEntry>, usize) {
    let numbered = number_captions_with_blocks(body, label);
    // A caption with no text after its "Label N " lists nothing in the ` \a ` shape.
    let numbered: Vec<(usize, String)> = numbered
        .into_iter()
        .filter(|(_, line)| full || !strip_caption_label(line, label).is_empty())
        .collect();
    let count = numbered.len();
    let bis: Vec<usize> = numbered.iter().map(|(bi, _)| *bi).collect();
    let anchors = if opts.links {
        toc_pages::ensure_heading_bookmarks(body, &bis)
    } else {
        Vec::new()
    };
    // The two-pass page numbers (the dialog's "Show page numbers"): measured after the
    // renumbering and the bookmarks, so the layout sees the body as it will render.
    let pages = if opts.pages {
        toc_pages::block_pages(body, doc_handle)
    } else {
        BTreeMap::new()
    };
    let entries = numbered
        .into_iter()
        .enumerate()
        .map(|(i, (bi, line))| RowEntry {
            level: 0,
            text: if full {
                line
            } else {
                strip_caption_label(&line, label)
            },
            page: pages.get(&bi).copied(),
            anchor: anchors.get(i).cloned(),
        })
        .collect();
    (entries, count)
}

/// The caption line without its `Label N ` prefix (the ` TOC \a ` row shape — Word's
/// "include caption label and number" unchecked).
fn strip_caption_label(line: &str, label: &str) -> String {
    let trimmed = line.trim_start();
    let rest = trimmed
        .strip_prefix(label)
        .map(|r| r.trim_start())
        .unwrap_or(trimmed);
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        // "Label N" consumed — the row text is whatever follows, possibly nothing (a
        // bare caption lists nothing in the \a shape).
        return rest[digits.len()..].trim_start().to_string();
    }
    rest.to_string()
}

/// `insert-toc`: the table of contents at the caret. `value` carries the heading range as
/// "1-3" (the panel's default; anything malformed is refused — the instruction must say what
/// it collects) or the dialog's settings JSON: with it the rows carry the two-pass page
/// numbers (`pages`), the right-aligned number cells (`rightAlign`) and the `\h` bookmark
/// hyperlinks (`links`). The cached result spells exactly what renders.
fn insert_toc(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let spec = parse_spec(value)?;
    // The dialog's figures tab (DD-TOC): a caption spec IS a table of figures — the same
    // landing `insert-table-of-figures` uses, not a heading table with a ` \c ` instruction.
    if let Some(s) = &spec {
        if let Some((label, full)) = &s.caption {
            check_figure_label(label)?;
            let opts = RowOpts {
                pages: s.pages,
                right_align: s.right_align,
                links: s.links,
                leader: !s.leader_none,
            };
            return insert_figures_rows(label, *full, opts, &compose_instruction(s), ctx);
        }
    }
    let (lo, hi) = match &spec {
        None => match value.trim() {
            "" => (1, 3),
            range => parse_range(range)?,
        },
        Some(s) => s.levels.unwrap_or((1, 3)),
    };
    let opts = match &spec {
        Some(s) => RowOpts {
            pages: s.pages,
            right_align: s.right_align,
            links: s.links,
            leader: !s.leader_none,
        },
        // The legacy shape: the instruction always carried ` \h `, no numbers.
        None => RowOpts {
            pages: false,
            right_align: false,
            links: true,
            leader: true,
        },
    };
    let entries = heading_entries(ctx.body, ctx.doc_handle, lo, hi, opts);
    let (cached, rows) = if entries.is_empty() {
        (
            "No table of contents entries found.".to_string(),
            FieldResult::Text("No table of contents entries found."),
        )
    } else {
        let (text, runs) = toc_pages::build_rows(&entries, lo, opts);
        (text, FieldResult::Rows(runs))
    };
    let instruction = match &spec {
        Some(s) => compose_instruction(s),
        None => format!(r#" TOC \o "{lo}-{hi}" \h "#),
    };
    insert_field_at_caret(ctx, make_field(&instruction, &cached), rows, true)
}

/// `add-toc-text`: append one line to the table of contents' cached result — the text the
/// user wants in it without making a heading of its paragraph. The TOC must exist.
fn add_toc_text(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let text = value.trim();
    if text.is_empty() {
        return Err("type the text to add to the table of contents".into());
    }
    let without =
        || "insert the table of contents first — there is nothing to add the text to".to_string();
    let index = toc_paras(ctx.body).into_iter().next().ok_or_else(without)?;
    let Some(DocxBlock::Paragraph(para)) = ctx.body.blocks.get_mut(index) else {
        return Err(without());
    };
    let span = toc_spans(para).into_iter().next().ok_or_else(without)?;
    let old = para
        .fields
        .iter()
        .find(|f| f.kind == FieldKind::Toc)
        .and_then(|f| f.cached_result.clone())
        .unwrap_or_default();
    let text = if old.is_empty() || old == "No table of contents entries found." {
        text.to_string()
    } else {
        format!("{old}\n{text}")
    };
    rewrite_result(para, span, &text);
    if let Some(f) = para.fields.iter_mut().find(|f| f.kind == FieldKind::Toc) {
        f.cached_result = Some(text);
    }
    Ok(())
}

/// `update-toc`: rebuild every TOC's cached result from the document. With the legacy
/// empty value each field keeps its own instruction — a plain TOC re-collects the headings
/// of its `\o` range (page numbers kept when the rows spell them), a `\c` table re-numbers
/// the captions; with the dialog's JSON the FIRST field is rebuilt to the composed spec
/// (instruction switches included). Nothing to update is an honest `Err`.
fn update_toc(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let spec = parse_spec(value)?;
    let indexes = toc_paras(ctx.body);
    if indexes.is_empty() {
        return Err("there is no table of contents to update".into());
    }
    let mut first = true;
    for index in indexes {
        let instructions: Vec<String> = match ctx.body.blocks.get(index) {
            Some(DocxBlock::Paragraph(p)) => p
                .fields
                .iter()
                .filter(|f| f.kind == FieldKind::Toc)
                .map(|f| f.instruction.clone())
                .collect(),
            _ => continue,
        };
        for instruction in instructions {
            // The dialog's JSON targets the FIRST toc field; the rest keep their own.
            let apply_spec = if first {
                first = false;
                spec.clone()
            } else {
                None
            };
            // What the rebuild keeps: the spec's flags, or — legacy update — the links
            // switch of the instruction and the row shape the CURRENT result spells (a
            // field that never had page numbers keeps none).
            let (opts, full, figures, label, new_instruction, levels) = match &apply_spec {
                Some(s) => match &s.caption {
                    Some((label, full)) => (
                        RowOpts {
                            pages: s.pages,
                            right_align: s.right_align,
                            links: s.links,
                            leader: !s.leader_none,
                        },
                        *full,
                        true,
                        label.clone(),
                        compose_instruction(s),
                        None,
                    ),
                    None => (
                        RowOpts {
                            pages: s.pages,
                            right_align: s.right_align,
                            links: s.links,
                            leader: !s.leader_none,
                        },
                        true,
                        false,
                        String::new(),
                        compose_instruction(s),
                        s.levels,
                    ),
                },
                None => {
                    let links = instruction.contains(r"\h");
                    let current_cached = match ctx.body.blocks.get(index) {
                        Some(DocxBlock::Paragraph(p)) => p
                            .fields
                            .iter()
                            .find(|f| f.kind == FieldKind::Toc && f.instruction == instruction)
                            .and_then(|f| f.cached_result.clone())
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    let row = toc_pages::flags_from_result(&current_cached);
                    // The leader is not text-detectable: the instruction's ` \p "none" `
                    // (compose_instruction's private spelling) is the persisted truth.
                    let leader = quoted_switch(&instruction, 'p').as_deref() != Some("none");
                    let opts = RowOpts { links, leader, ..row };
                    if let Some(label) = quoted_switch(&instruction, 'c') {
                        (opts, true, true, label, instruction.clone(), None)
                    } else if let Some(label) = quoted_switch(&instruction, 'a') {
                        (opts, false, true, label, instruction.clone(), None)
                    } else {
                        (opts, true, false, String::new(), instruction.clone(), None)
                    }
                }
            };
            // Build the rows (this may re-number the captions and mint the bookmarks —
            // both body mutations, done before the field rewrite below).
            let levels = levels.unwrap_or_else(|| toc_range(&instruction));
            let (cached, rows) = if figures {
                let (entries, count) = figure_entries(ctx.body, ctx.doc_handle, &label, full, opts);
                if count == 0 {
                    (
                        "No table of figures entries found.".to_string(),
                        FieldResult::Text("No table of figures entries found."),
                    )
                } else {
                    let (text, runs) = toc_pages::build_rows(&entries, 0, opts);
                    (text, FieldResult::Rows(runs))
                }
            } else {
                let (lo, hi) = levels;
                let entries = heading_entries(ctx.body, ctx.doc_handle, lo, hi, opts);
                if entries.is_empty() {
                    (
                        "No table of contents entries found.".to_string(),
                        FieldResult::Text("No table of contents entries found."),
                    )
                } else {
                    let (text, runs) = toc_pages::build_rows(&entries, lo, opts);
                    (text, FieldResult::Rows(runs))
                }
            };
            let Some(DocxBlock::Paragraph(para)) = ctx.body.blocks.get_mut(index) else {
                continue;
            };
            if let Some(span) = field_span(&para.runs.clone(), |t| *t == instruction) {
                rewrite_result_runs(
                    para,
                    span,
                    match rows {
                        FieldResult::Text(t) => vec![DocxRun {
                            text: t.to_string(),
                            ..Default::default()
                        }],
                        FieldResult::Rows(runs) => runs,
                        FieldResult::Mark => Vec::new(),
                    },
                );
            }
            if let Some(f) = para
                .fields
                .iter_mut()
                .find(|f| f.kind == FieldKind::Toc && f.instruction == instruction)
            {
                f.instruction = new_instruction;
                f.cached_result = Some(cached);
            }
        }
    }
    Ok(())
}

/// `insert-index`: the INDEX field at the caret, cached result the placeholder until
/// `update-index` compiles the XE marks.
fn insert_index(ctx: &mut OpCtx) -> Result<(), String> {
    let result = "No index entries found.";
    insert_field_at_caret(
        ctx,
        make_field(" INDEX ", result),
        FieldResult::Text(result),
        true,
    )
}

/// `insert-index-entry`: an `XE "term"` mark at the caret (the panel's term; a "term:sub"
/// term nests under its main entry). Invisible — no separate, no result, nothing renders.
fn insert_index_entry(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let term = value.trim();
    if term.is_empty() {
        return Err("type a term to mark for the index (or select it first)".into());
    }
    let instruction = format!(" XE \"{}\" ", term.replace('"', "\"\""));
    let field = DocxField {
        complex: true,
        ..DocxField::new(&instruction)
    };
    insert_field_at_caret(ctx, field, FieldResult::Mark, false)
}

/// `update-index`: recompile the first INDEX's cached result from the document's XE marks —
/// terms under their first letter, sub-entries indented. Nothing to update is an honest `Err`.
fn update_index(ctx: &mut OpCtx) -> Result<(), String> {
    let is_index = |f: &DocxField| {
        f.instruction
            .trim()
            .to_ascii_uppercase()
            .starts_with("INDEX")
    };
    let result = index_result(&collect_xe_entries(ctx.body));
    let Some(para) = ctx
        .body
        .paragraphs_mut()
        .into_iter()
        .find(|p| p.fields.iter().any(is_index))
    else {
        return Err("there is no index to update".into());
    };
    let Some(span) = field_span(&para.runs.clone(), |t| {
        t.trim().to_ascii_uppercase().starts_with("INDEX")
    }) else {
        return Err("there is no index to update".into());
    };
    rewrite_result(para, span, &result);
    if let Some(f) = para.fields.iter_mut().find(|f| is_index(f)) {
        f.cached_result = Some(result);
    }
    Ok(())
}

/// `insert-table-of-figures`: the ` TOC \c "label" ` field at the caret over the captions
/// (the ` SEQ <label> ` fields), which it numbers first — the captions' numbering. The
/// cached result lists the numbered caption lines; the dialog's JSON shapes them
/// (`caption`, `fullCaption` — ` \c ` vs ` \a `, `links`, the two-pass page numbers
/// (`pages`, right-aligned cells (`rightAlign`) and the leader (`leader`).
fn insert_table_of_figures(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    const NO_LABEL: &str = "type the caption label the table collects (Figure, Table …)";
    let spec = parse_spec(value)?;
    let Some(s) = &spec else {
        // The legacy string shape (the panel's label): rows without numbers, ` \h ` on —
        // exactly yesterday's behaviour.
        let label = value.trim();
        if label.is_empty() || label.contains('"') || label.contains('\\') {
            return Err(NO_LABEL.into());
        }
        let opts = RowOpts {
            pages: false,
            right_align: false,
            links: true,
            leader: true,
        };
        return insert_figures_rows(
            &label,
            true,
            opts,
            &format!(r#" TOC \c "{label}" \h "#),
            ctx,
        );
    };
    let (label, full) = s
        .caption
        .clone()
        .ok_or("the table of figures needs a caption label (Figure, Table …)")?;
    check_figure_label(&label)?;
    let opts = RowOpts {
        pages: s.pages,
        right_align: s.right_align,
        links: s.links,
        leader: !s.leader_none,
    };
    insert_figures_rows(&label, full, opts, &compose_instruction(s), ctx)
}

/// The caption label the figures table collects (a bare label — it lands inside ` \c "…" `).
fn check_figure_label(label: &str) -> Result<(), String> {
    if label.is_empty() || label.contains('"') || label.contains('\\') {
        return Err("type the caption label the table collects (Figure, Table …)".into());
    }
    Ok(())
}

/// The shared figures-table landing (the dialog's spec path and the legacy label string):
/// number the captions, build the rows (`opts.pages` measures the two-pass page numbers)
/// and insert the field at the caret.
fn insert_figures_rows(
    label: &str,
    full: bool,
    opts: RowOpts,
    instruction: &str,
    ctx: &mut OpCtx,
) -> Result<(), String> {
    let (entries, count) = figure_entries(ctx.body, ctx.doc_handle, label, full, opts);
    let (cached, rows) = if count == 0 {
        (
            "No table of figures entries found.".to_string(),
            FieldResult::Text("No table of figures entries found."),
        )
    } else {
        let (text, runs) = toc_pages::build_rows(&entries, 0, opts);
        (text, FieldResult::Rows(runs))
    };
    insert_field_at_caret(ctx, make_field(instruction, &cached), rows, true)
}

#[cfg(test)]
mod toc_tests {
    //! Unit tests of the toc family engine ops.

    use super::*;
    use crate::set_cursor;
    use crate::{CursorPos, DOC_MODEL_STORE, NEXT_DOC_HANDLE};
    use std::collections::HashMap;
    use std::sync::{atomic::Ordering, Mutex};
    use wo_ooxml::model::{BookmarkMarker, DocxParagraphProperties, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// Seed `body` into the model store under a fresh handle — the export path
    /// (`toc_page_numbers`) reads DOC_STORE, the ops take a body directly.
    fn seed_model(body: DocxBody) -> u32 {
        let handle = NEXT_DOC_HANDLE.fetch_add(1, Ordering::Relaxed);
        let doc = OoxmlDocument {
            format: OoxmlFormat::Unknown,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body),
            xlsx_workbook: None,
        };
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, doc);
        set_cursor(handle, CursorPos::default());
        handle
    }

    /// A body of `(text, outline level)` paragraphs — level `None` is a plain one.
    fn body_of(paras: &[(&str, Option<u32>)]) -> DocxBody {
        DocxBody {
            blocks: paras
                .iter()
                .map(|(text, level)| {
                    DocxBlock::Paragraph(DocxParagraph {
                        runs: vec![DocxRun {
                            text: (*text).into(),
                            ..Default::default()
                        }],
                        properties: DocxParagraphProperties {
                            outline_level: *level,
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                })
                .collect(),
            ..Default::default()
        }
    }

    /// The op context over `body`, the caret at `para` / `char_idx`.
    fn ctx_at(body: &mut DocxBody, para: usize, char_idx: usize) -> OpCtx<'_> {
        OpCtx {
            doc_handle: u32::MAX,
            body,
            cursor: CursorPos {
                para,
                char_idx,
                ..Default::default()
            },
            ranged: None,
        }
    }

    /// Block `i` as a paragraph.
    fn para(body: &DocxBody, i: usize) -> &DocxParagraph {
        match &body.blocks[i] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("block {i} is a paragraph"),
        }
    }

    /// The markers of the field `para` carries, in run order.
    fn markers(para: &DocxParagraph) -> Vec<&'static str> {
        para.runs
            .iter()
            .filter_map(|r| {
                r.field.as_ref().map(|f| match f {
                    FieldMarker::Begin { .. } => "Begin",
                    FieldMarker::Separate => "Separate",
                    FieldMarker::End => "End",
                    FieldMarker::Instruction(_) => "Instruction",
                })
            })
            .collect()
    }

    /// The text a complete complex field renders: the result runs between the separate
    /// and the end marker, joined (the rows are one run per entry since DD-TOC's links).
    fn result_of(para: &DocxParagraph) -> String {
        let Some(instr) = para
            .runs
            .iter()
            .position(|r| matches!(r.field, Some(FieldMarker::Separate)))
        else {
            return String::new();
        };
        let end = para
            .runs
            .iter()
            .position(|r| matches!(r.field, Some(FieldMarker::End)))
            .unwrap_or(para.runs.len());
        para.runs[instr + 1..end]
            .iter()
            .map(|r| r.text.as_str())
            .collect()
    }

    /// The docx bytes of `body`, unzipped: word/document.xml.
    fn serialized(body: &DocxBody) -> String {
        use std::io::Read;
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut s = String::new();
        zip.by_name("word/document.xml")
            .expect("document.xml")
            .read_to_string(&mut s)
            .expect("utf-8");
        s
    }

    /// A "Figure " caption paragraph carrying a SEQ field with the cached (unnumbered) name.
    fn caption_para(label_text: &str) -> DocxParagraph {
        let seq = make_field(" SEQ FIGURE ", "SEQ FIGURE");
        let mut runs = vec![DocxRun {
            text: label_text.into(),
            ..Default::default()
        }];
        runs.extend(field_runs(&seq.instruction, Some("SEQ FIGURE")));
        DocxParagraph {
            runs,
            fields: vec![seq],
            ..Default::default()
        }
    }

    #[test]
    fn the_toc_collects_the_headings() {
        let mut body = body_of(&[
            ("Alpha", Some(1)),
            ("Mid", None),
            ("Beta", Some(2)),
            ("Gamma", Some(3)),
            ("Deep", Some(4)),
        ]);
        let mut ctx = ctx_at(&mut body, 1, 2);
        apply("insert-toc", "1-3", &mut ctx).expect("insert");
        drop(ctx);
        // The table is a BLOCK: a new paragraph after the caret's, the caret's text whole.
        assert_eq!(para_text(para(&body, 1)), "Mid");
        assert_eq!(body.blocks.len(), 6, "one paragraph added");
        let p = para(&body, 2);
        assert_eq!(
            markers(p),
            vec!["Begin", "Instruction", "Separate", "End"],
            "{p:?}"
        );
        // The cached result: one line per heading, sub-levels indented; level 4 is out of
        // the collected range.
        assert_eq!(result_of(p), "Alpha\n  Beta\n    Gamma", "{p:?}");
        // The catalogue knows the field, and the container is never a heading.
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].kind, FieldKind::Toc);
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("Alpha\n  Beta\n    Gamma")
        );
        assert_eq!(p.fields[0].instruction, r#" TOC \o "1-3" \h "#);
        assert_eq!(p.properties.outline_level, None);
        // The caret paragraph keeps its level (nothing was cleared or split).
        assert_eq!(para(&body, 1).properties.outline_level, None);
    }

    #[test]
    fn an_update_refreshes_the_collected_text() {
        let mut body = body_of(&[("Alpha", Some(1)), ("Beta", Some(2))]);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("insert-toc", "", &mut ctx).expect("insert");
        drop(ctx);
        // Beta becomes plain — the update must drop it from the cached result.
        body.paragraphs_mut()[1].properties.outline_level = None;
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("update-toc", "", &mut ctx).expect("update");
        drop(ctx);
        let p = para(&body, 2);
        assert_eq!(result_of(p), "Alpha");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("Alpha"));
    }

    #[test]
    fn the_toc_never_collects_itself() {
        let mut body = body_of(&[("Alpha", Some(1)), ("", None)]);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("insert-toc", "", &mut ctx).expect("insert");
        // The container's lines are heading-like, but it carries the TOC field — an update
        // must answer the same entries, not fold the TOC into itself.
        apply("update-toc", "", &mut ctx).expect("update");
        let p = para(&body, 2);
        assert_eq!(result_of(p), "Alpha");
        assert_eq!(p.fields.len(), 1, "no second field");
    }

    #[test]
    fn a_bad_range_is_refused() {
        let mut body = body_of(&[("Alpha", Some(1))]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("insert-toc", "3-1", &mut ctx).expect_err("high first is refused");
        assert!(e.contains("1-3"), "{e}");
        assert!(!e.starts_with("insert-toc"), "{e}");
        assert!(!e.contains(" ok "), "{e}");
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("insert-toc", "abc", &mut ctx).expect_err("letters are refused");
        assert!(e.contains("1-3"), "{e}");
        assert!(para(&body, 0).fields.is_empty(), "nothing landed");
    }

    #[test]
    fn no_headings_makes_the_placeholder() {
        let mut body = body_of(&[("plain", None)]);
        let mut ctx = ctx_at(&mut body, 0, 5);
        apply("insert-toc", "", &mut ctx).expect("insert");
        assert_eq!(
            para(&body, 1).fields[0].cached_result.as_deref(),
            Some("No table of contents entries found.")
        );
    }

    #[test]
    fn add_toc_text_appends_a_line() {
        let mut body = body_of(&[("Alpha", Some(1)), ("", None)]);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("insert-toc", "", &mut ctx).expect("insert");
        apply("add-toc-text", "Appendix", &mut ctx).expect("add");
        let p = para(&body, 2);
        assert_eq!(result_of(p), "Alpha\nAppendix");
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("Alpha\nAppendix")
        );
        // The placeholder is replaced, not appended to.
        let mut body = body_of(&[("", None)]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        apply("insert-toc", "", &mut ctx).expect("insert");
        apply("add-toc-text", "Only", &mut ctx).expect("add");
        assert_eq!(result_of(para(&body, 1)), "Only");
    }

    #[test]
    fn add_toc_text_without_a_toc_is_refused() {
        let mut body = body_of(&[("Alpha", Some(1))]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("add-toc-text", "X", &mut ctx).expect_err("no TOC yet");
        assert!(e.contains("insert the table of contents first"), "{e}");
        let mut ctx = ctx_at(&mut body, 0, 0);
        apply("insert-toc", "", &mut ctx).expect("insert");
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("add-toc-text", "   ", &mut ctx).expect_err("blank is refused");
        assert!(e.contains("type the text"), "{e}");
    }

    #[test]
    fn update_toc_without_a_toc_is_refused() {
        let mut body = body_of(&[("Alpha", Some(1))]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("update-toc", "", &mut ctx).expect_err("no TOC yet");
        assert!(e.contains("no table of contents"), "{e}");
        assert!(!e.starts_with("update-toc"), "{e}");
    }

    #[test]
    fn an_index_entry_marks_the_term_invisibly() {
        let mut body = body_of(&[("Rust grows", None)]);
        let mut ctx = ctx_at(&mut body, 0, 4);
        apply("insert-index-entry", "Rust:borrow checker", &mut ctx).expect("mark");
        let p = para(&body, 0);
        // INLINE: begin / instruction / end spliced at the caret — no separate, no result,
        // nothing to render, one paragraph only.
        assert_eq!(markers(p), vec!["Begin", "Instruction", "End"], "{p:?}");
        assert_eq!(
            p.runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            vec!["Rust", "", "", "", " grows"],
            "the text is untouched"
        );
        assert_eq!(p.fields[0].cached_result, None);
        assert_eq!(p.properties.outline_level, None, "the mark never un-heads");
        // The instruction carries the quoted term, and the mark round-trips.
        assert_eq!(p.fields[0].instruction, " XE \"Rust:borrow checker\" ");
        let xml = serialized(&body);
        assert!(
            xml.contains(
                r#"<w:instrText xml:space="preserve"> XE &quot;Rust:borrow checker&quot; </w:instrText>"#
            ),
            "{xml}"
        );
    }

    #[test]
    fn a_blank_term_is_refused() {
        let mut body = body_of(&[("Rust", None)]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("insert-index-entry", "   ", &mut ctx).expect_err("blank is refused");
        assert!(e.contains("term"), "{e}");
        assert!(!e.starts_with("insert-index-entry"), "{e}");
    }

    #[test]
    fn update_index_compiles_the_marks() {
        let mut body = body_of(&[
            ("Rust", Some(1)),
            ("borrowing", None),
            ("again", None),
            ("", None),
        ]);
        let mut ctx = ctx_at(&mut body, 0, 4);
        apply("insert-index-entry", "Rust", &mut ctx).expect("mark 1");
        ctx.cursor = CursorPos {
            para: 1,
            char_idx: 9,
            ..Default::default()
        };
        apply("insert-index-entry", "Rust:borrow checker", &mut ctx).expect("mark 2");
        ctx.cursor = CursorPos {
            para: 2,
            char_idx: 5,
            ..Default::default()
        };
        apply("insert-index-entry", "Rust", &mut ctx).expect("mark 3 (duplicate)");
        ctx.cursor = CursorPos {
            para: 3,
            char_idx: 0,
            ..Default::default()
        };
        apply("insert-index", "", &mut ctx).expect("index field");
        drop(ctx);
        // The INDEX is a block after the caret's (empty) paragraph — block 4.
        assert_eq!(result_of(para(&body, 4)), "No index entries found.");
        let mut ctx = ctx_at(&mut body, 3, 0);
        apply("update-index", "", &mut ctx).expect("update");
        drop(ctx);
        // The compiled index: terms under their first letter, the sub-entry indented, the
        // duplicate collapsed.
        let p = para(&body, 4);
        assert_eq!(result_of(p), "R\nRust\n  borrow checker", "{p:?}");
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("R\nRust\n  borrow checker")
        );
        // It serializes as a complex field with the result.
        let xml = serialized(&body);
        assert!(
            xml.contains(r#"<w:instrText xml:space="preserve"> INDEX </w:instrText>"#),
            "{xml}"
        );
        assert!(xml.contains("borrow checker"), "{xml}");
    }

    #[test]
    fn update_index_without_an_index_is_refused() {
        let mut body = body_of(&[("Rust", None)]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("update-index", "", &mut ctx).expect_err("no index yet");
        assert!(e.contains("no index"), "{e}");
        assert!(!e.starts_with("update-index"), "{e}");
    }

    #[test]
    fn the_table_of_figures_numbers_the_captions() {
        let mut body = body_of(&[
            ("Alpha", Some(1)),
            ("", None),
            ("Figure ", None),
            ("", None),
        ]);
        if let DocxBlock::Paragraph(p) = &mut body.blocks[2] {
            *p = caption_para("Figure ");
        }
        let mut ctx = ctx_at(&mut body, 3, 0);
        apply("insert-table-of-figures", "Figure", &mut ctx).expect("figures");
        // The caption's SEQ now carries its number — the line reads "Figure 1".
        let caption = para(&body, 2);
        assert_eq!(para_text(caption), "Figure 1", "{caption:?}");
        assert_eq!(caption.fields[0].cached_result.as_deref(), Some("1"));
        assert_eq!(caption.fields[0].kind, FieldKind::Seq);
        // The table (block 4) lists the numbered caption line.
        let p = para(&body, 4);
        assert_eq!(result_of(p), "Figure 1", "{p:?}");
        assert_eq!(p.fields[0].instruction, r#" TOC \c "Figure" \h "#);
        // And it round-trips: the numbered result survives serialization.
        let xml = serialized(&body);
        assert!(
            xml.contains(r#"<w:instrText xml:space="preserve"> SEQ FIGURE </w:instrText>"#),
            "{xml}"
        );
        assert!(xml.contains(">Figure 1<"), "{xml}");
    }

    /// The dialog's settings JSON (R-FIGURES): the figures table honours the two-pass page
    /// numbers, the right-aligned leader cells and the Leader switch — a `style`
    /// buildFrom is refused loudly instead of building a table from nothing — and the
    /// plain `insert-toc` op lands the same table for the dialog's figures tab.
    #[test]
    fn the_figures_dialog_json_builds_numbered_leader_rows() {
        let mut body = body_of(&[
            ("Alpha", Some(1)),
            ("", None),
            ("Figure ", None),
            ("", None),
            ("Figure ", None),
            ("", None),
        ]);
        if let DocxBlock::Paragraph(p) = &mut body.blocks[2] {
            *p = caption_para("Figure ");
        }
        if let DocxBlock::Paragraph(p) = &mut body.blocks[4] {
            *p = caption_para("Figure ");
        }
        let mut ctx = ctx_at(&mut body, 5, 0);
        let spec = r#"{"caption":"Figure","fullCaption":true,"links":true,"pages":true,"rightAlign":true,"leader":"dots","buildFrom":"caption"}"#;
        apply("insert-table-of-figures", spec, &mut ctx).expect("figures");
        drop(ctx);
        let p = para(&body, 6);
        assert_eq!(p.fields[0].instruction, r#" TOC \c "Figure" \h "#);
        // The two-pass page numbers: both captions measure onto page 1 (a one-page body),
        // right-aligned behind a tab, the entries hyperlinked to their minted bookmarks.
        assert_eq!(result_of(p), "Figure 1\t1\nFigure 2\t1", "{p:?}");
        assert!(p.runs.iter().any(|r| r.hyperlink_anchor.is_some()));

        // The rebuild to Leader "none" (the dialog's other Leader value): the instruction
        // spells the one private ` \p "none" ` and the rebuild keeps the switch shape.
        let mut ctx = ctx_at(&mut body, 0, 0);
        let spec_none = r#"{"caption":"Figure","fullCaption":true,"links":true,"pages":true,"rightAlign":true,"leader":"none","buildFrom":"caption"}"#;
        apply("update-toc", spec_none, &mut ctx).expect("update");
        drop(ctx);
        let p = para(&body, 6);
        assert_eq!(p.fields[0].instruction, r#" TOC \c "Figure" \h \p "none" "#);
        assert_eq!(result_of(p), "Figure 1\t1\nFigure 2\t1");

        // The LEGACY rebuild (the bare Update button) reads the instruction back: the
        // numbers and the tab cells survive, and so does the OFF leader.
        let mut ctx = ctx_at(&mut body, 0, 0);
        apply("update-toc", "", &mut ctx).expect("legacy update");
        drop(ctx);
        let p = para(&body, 6);
        assert_eq!(
            p.fields[0].instruction,
            r#" TOC \c "Figure" \h \p "none" "#,
            "the legacy rebuild keeps the instruction"
        );
        assert_eq!(result_of(p), "Figure 1\t1\nFigure 2\t1");

        // A `style` buildFrom is refused honestly — nothing lands.
        let mut ctx = ctx_at(&mut body, 5, 0);
        let e = apply(
            "insert-table-of-figures",
            r#"{"caption":"Figure","buildFrom":"style"}"#,
            &mut ctx,
        )
        .expect_err("style collection is not implemented");
        assert!(e.contains("style"), "{e}");
        // A bad Leader value is refused too.
        let e = apply(
            "insert-table-of-figures",
            r#"{"caption":"Figure","leader":"dash"}"#,
            &mut ctx,
        )
        .expect_err("no dash leader");
        assert!(e.contains("leader"), "{e}");
    }

    /// The dialog's figures tab with NO table in the document yet: its OK runs
    /// `insert-toc`, and a caption spec lands the same figures table (the ` \a ` entries
    /// shape strips the labels), not a heading table with a ` \c ` instruction.
    #[test]
    fn insert_toc_with_a_caption_spec_lands_the_figures_table() {
        let mut body = body_of(&[("", None), ("Figure ", None), ("", None)]);
        if let DocxBlock::Paragraph(p) = &mut body.blocks[1] {
            *p = caption_para("Figure ");
        }
        let mut ctx = ctx_at(&mut body, 2, 0);
        let spec = r#"{"caption":"Figure","fullCaption":false,"links":true}"#;
        apply("insert-toc", spec, &mut ctx).expect("figures");
        let p = para(&body, 3);
        assert_eq!(p.fields[0].instruction, r#" TOC \a "Figure" \h "#);
        // The ` \a ` row: the caption's text without its "Label N " prefix — here the
        // bare caption carries no text after the number, so the row lists nothing and the
        // entry is dropped (the ` \a ` shape).
        assert_eq!(result_of(p), "No table of figures entries found.", "{p:?}");
    }

    /// The caption dialog's SEQ switches: ` \r 2 ` restarts the running counter at 2 (the
    /// next plain caption of the label continues at 3) and ` \* ` spells the number
    /// (alphabetic a, b / ROMAN I, II / roman i, ii — missing = ARABIC).
    #[test]
    fn caption_seq_switches_restart_and_reformat_the_counter() {
        let mk = |instr: &str| {
            DocxBlock::Paragraph(DocxParagraph {
                runs: field_runs(instr, Some("1")),
                fields: vec![make_field(instr, "1")],
                ..Default::default()
            })
        };
        let mut body = DocxBody {
            blocks: vec![
                mk(" SEQ Table \\r 2 \\* alphabetic "),
                mk(" SEQ Table \\* ARABIC "),
                mk(" SEQ Table \\* ROMAN "),
                mk(" SEQ Table \\* roman "),
            ],
            ..Default::default()
        };
        let got: Vec<String> = number_captions_with_blocks(&mut body, "Table")
            .into_iter()
            .map(|(_, line)| line)
            .collect();
        // The ` \r 2 ` restarts AT 2; the plain captions continue 3, 4, 5 — each spelled
        // by its own ` \* ` (the test paragraphs carry no label run of their own).
        assert_eq!(got, ["b", "3", "IV", "v"], "{got:?}");
        for (i, want) in ["b", "3", "IV", "v"].iter().enumerate() {
            let p = para(&body, i);
            assert_eq!(p.fields[0].cached_result.as_deref(), Some(*want));
            assert_eq!(&p.runs[3].text, want, "{p:?}");
        }
    }

    #[test]
    fn a_blank_caption_label_is_refused() {
        let mut body = body_of(&[("", None)]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("insert-table-of-figures", "  ", &mut ctx).expect_err("blank is refused");
        assert!(e.contains("caption label"), "{e}");
        assert!(!e.starts_with("insert-table-of-figures"), "{e}");
        assert!(para(&body, 0).fields.is_empty(), "nothing landed");
    }

    #[test]
    fn figures_without_captions_make_the_placeholder() {
        let mut body = body_of(&[("", None)]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        apply("insert-table-of-figures", "Figure", &mut ctx).expect("figures");
        assert_eq!(
            para(&body, 1).fields[0].cached_result.as_deref(),
            Some("No table of figures entries found.")
        );
    }

    #[test]
    fn update_toc_refreshes_a_table_of_figures_too() {
        let mut body = body_of(&[("", None), ("Figure ", None), ("", None)]);
        if let DocxBlock::Paragraph(p) = &mut body.blocks[1] {
            *p = caption_para("Figure ");
        }
        let mut ctx = ctx_at(&mut body, 2, 0);
        apply("insert-table-of-figures", "Figure", &mut ctx).expect("figures");
        drop(ctx);
        // A second caption appears after the table — the update numbers it "2".
        body.blocks
            .push(DocxBlock::Paragraph(caption_para("Growth ")));
        let mut ctx = ctx_at(&mut body, 2, 0);
        apply("update-toc", "", &mut ctx).expect("update");
        drop(ctx);
        assert_eq!(result_of(para(&body, 3)), "Figure 1\nGrowth 2");
        // The second caption's SEQ carries its number too.
        assert_eq!(para(&body, 4).fields[0].cached_result.as_deref(), Some("2"));
    }

    // ── DD-TOC: two-pass page numbers + row links (the dialog's settings JSON) ──────────

    /// A body whose headings land on different pages: each heading followed by enough
    /// one-line filler to overflow the page (A4 at 72 pt margins fits ~46 lines).
    fn multi_page_body() -> DocxBody {
        let mut blocks = vec![DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Alpha".into(),
                ..Default::default()
            }],
            properties: DocxParagraphProperties {
                outline_level: Some(1),
                ..Default::default()
            },
            ..Default::default()
        })];
        for i in 0..55 {
            blocks.push(DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: format!("filler {i}"),
                    ..Default::default()
                }],
                ..Default::default()
            }));
        }
        blocks.push(DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Beta".into(),
                ..Default::default()
            }],
            properties: DocxParagraphProperties {
                outline_level: Some(2),
                ..Default::default()
            },
            ..Default::default()
        }));
        DocxBody {
            blocks,
            ..Default::default()
        }
    }

    /// The dialog's settings JSON: pages ON, right-aligned cells, links — the rows carry
    /// "text\tN", the entry runs point at the minted `_Toc…` bookmarks, the cached result
    /// spells exactly the rows, and `toc_page_numbers` measures the same pages.
    #[test]
    fn the_dialog_value_builds_page_numbers_and_links() {
        let mut body = multi_page_body();
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply(
            "insert-toc",
            r#"{"levels":"1-3","pages":true,"rightAlign":true,"links":true}"#,
            &mut ctx,
        )
        .expect("insert");
        drop(ctx);
        let p = para(&body, 2); // the table right after the caret's paragraph
        assert_eq!(
            p.fields[0].instruction, r#" TOC \o "1-3" \h "#,
            "links on spells the real switch"
        );
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("Alpha\t1\n  Beta\t2")
        );
        // The rows: one anchored entry run + one number run per heading.
        let texts: Vec<&str> = p
            .runs
            .iter()
            .filter(|r| r.field.is_none())
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(texts, vec!["Alpha\t", "1\n", "  Beta\t", "2"], "{texts:?}");
        let anchors: Vec<Option<&str>> = p
            .runs
            .iter()
            .filter(|r| r.field.is_none())
            .map(|r| r.hyperlink_anchor.as_deref())
            .collect();
        assert_eq!(
            anchors,
            vec![Some("_Toc1000000"), None, Some("_Toc1000056"), None],
            "the entry runs carry the heading bookmarks: {anchors:?}"
        );
        // The bookmarks exist in the catalogue AND on the heading paragraphs.
        assert_eq!(body.bookmarks.len(), 2);
        if let DocxBlock::Paragraph(h) = &body.blocks[0] {
            assert!(matches!(h.runs[0].bookmark, Some(BookmarkMarker::Start(_))));
        }

        // The export measures the same pages the rows spell.
        let handle = seed_model(body.clone());
        let out = crate::toc_pages::toc_page_numbers(handle).expect("export");
        let v: serde_json::Value = serde_json::from_str(&out).expect("json");
        assert_eq!(v[0]["text"], "Alpha");
        assert_eq!(v[0]["page"], 1);
        assert_eq!(v[1]["text"], "Beta");
        assert_eq!(v[1]["page"], 2, "{v}");
    }

    /// "Format as links" off = plain rows, and the instruction loses ` \h `.
    #[test]
    fn links_off_spells_plain_rows_without_the_switch() {
        let mut body = body_of(&[("Alpha", Some(1)), ("Beta", Some(2))]);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply(
            "insert-toc",
            r#"{"levels":"1-3","pages":true,"rightAlign":false,"links":false}"#,
            &mut ctx,
        )
        .expect("insert");
        drop(ctx);
        let p = para(&body, 2);
        assert_eq!(p.fields[0].instruction, r#" TOC \o "1-3" "#);
        assert_eq!(
            result_of(p),
            "Alpha  1\n  Beta  1",
            "inline numbers (one page), no links"
        );
        assert!(
            p.runs.iter().all(|r| r.hyperlink_anchor.is_none()),
            "no anchors when links are off"
        );
        assert!(body.bookmarks.is_empty(), "no bookmarks minted");
    }

    /// A bare update (the panel's Update Table button) keeps the row shape the field
    /// already spells and re-measures the numbers after the document moved.
    #[test]
    fn a_bare_update_keeps_the_numbers_and_refreshes_them() {
        let mut body = multi_page_body();
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply(
            "insert-toc",
            r#"{"levels":"1-3","pages":true,"rightAlign":true,"links":true}"#,
            &mut ctx,
        )
        .expect("insert");
        drop(ctx);
        // The heading moves one page down: filler before it pushes Beta off page 2.
        let more: Vec<DocxBlock> = (0..60)
            .map(|i| {
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: format!("extra {i}"),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
            })
            .collect();
        body.blocks.splice(1..1, more);
        // Bare update: no value — the legacy path. The instruction keeps ` \h `, the rows
        // keep the tab cells, the numbers re-measure (Beta is now on page 3).
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("update-toc", "", &mut ctx).expect("update");
        drop(ctx);
        // The table sits right after the caret paragraph (block 2 at insert time), now
        // pushed down by the 60 extras.
        let toc_at = body
            .blocks
            .iter()
            .position(|b| matches!(b, DocxBlock::Paragraph(p) if p.fields.iter().any(|f| f.kind == FieldKind::Toc)))
            .expect("the table is still there");
        let p = para(&body, toc_at);
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("Alpha\t1\n  Beta\t3"),
            "the refresh re-measured Beta's page"
        );
        assert_eq!(p.fields[0].instruction, r#" TOC \o "1-3" \h "#);
    }

    /// The dialog's OK on an EXISTING table rewrites the field to the composed spec —
    /// switches included (` \h ` dropped when links go off).
    #[test]
    fn the_dialog_update_rewrites_the_switches() {
        let mut body = body_of(&[("Alpha", Some(1)), ("Beta", Some(2))]);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("insert-toc", "1-3", &mut ctx).expect("legacy insert");
        drop(ctx);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply(
            "update-toc",
            r#"{"levels":"1-9","pages":true,"rightAlign":true,"links":false}"#,
            &mut ctx,
        )
        .expect("dialog update");
        drop(ctx);
        let p = para(&body, 2);
        assert_eq!(p.fields[0].instruction, r#" TOC \o "1-9" "#);
        assert_eq!(
            result_of(p),
            "Alpha\t1\n  Beta\t1",
            "right-aligned tab cells, no anchors"
        );
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("Alpha\t1\n  Beta\t1")
        );
    }

    /// "Include label and number" off turns the figures table into the ` \a ` shape —
    /// the rows spell the caption text without its "Label N " prefix.
    #[test]
    fn full_caption_off_uses_the_a_switch_and_strips_the_label() {
        let mut body = body_of(&[("", None), ("Figure ", None), ("", None)]);
        if let DocxBlock::Paragraph(p) = &mut body.blocks[1] {
            *p = caption_para("Figure ");
        }
        body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "the growth chart".into(),
                ..Default::default()
            }],
            ..Default::default()
        }));
        if let DocxBlock::Paragraph(p) = &mut body.blocks[2] {
            let mut seq = caption_para("Figure ");
            seq.runs.push(DocxRun {
                text: " the growth chart".into(),
                ..Default::default()
            });
            *p = seq;
        }
        let mut ctx = ctx_at(&mut body, 3, 0);
        apply(
            "insert-table-of-figures",
            r#"{"caption":"Figure","fullCaption":false,"links":false}"#,
            &mut ctx,
        )
        .expect("figures");
        drop(ctx);
        let p = para(&body, 4);
        assert_eq!(
            p.fields[0].instruction, r#" TOC \a "Figure" "#,
            "label+number off spells the real \\a switch"
        );
        assert_eq!(result_of(p), "the growth chart");
    }

    /// A malformed settings JSON is refused (the dialog always composes valid JSON —
    /// a corrupted value must not silently become a legacy insert).
    #[test]
    fn a_malformed_settings_json_is_refused() {
        let mut body = body_of(&[("Alpha", Some(1))]);
        let mut ctx = ctx_at(&mut body, 0, 0);
        let e = apply("insert-toc", "{\"pages\": tru", &mut ctx).expect_err("bad JSON");
        assert!(!e.starts_with("insert-toc"), "{e}");
        assert!(e.contains("JSON"), "{e}");
    }

    #[test]
    fn every_op_needs_a_paragraph_at_the_caret() {
        let mut body = DocxBody::default();
        let mut ctx = ctx_at(&mut body, 0, 0);
        for op in OPS {
            let e = apply(op, "1-3", &mut ctx).expect_err("an empty body has no caret");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(!e.contains(" ok "), "{op}: {e}");
        }
    }

    #[test]
    fn the_fields_serialize_as_complex_field_runs() {
        let mut body = body_of(&[("Alpha", Some(1)), ("", None)]);
        let mut ctx = ctx_at(&mut body, 1, 0);
        apply("insert-toc", "", &mut ctx).expect("insert");
        let xml = serialized(&body);
        assert!(
            xml.contains(r#"<w:fldChar w:fldCharType="begin"/>"#),
            "{xml}"
        );
        assert!(
            xml.contains(
                r#"<w:instrText xml:space="preserve"> TOC \o &quot;1-3&quot; \h </w:instrText>"#
            ),
            "{xml}"
        );
        assert!(
            xml.contains(r#"<w:fldChar w:fldCharType="separate"/>"#),
            "{xml}"
        );
        assert!(xml.contains(r#"<w:fldChar w:fldCharType="end"/>"#), "{xml}");
    }
}

//! Text → table (`crate::ops`): the engine half of ONLYOFFICE's Insert ▸ Table ▾
//! "Convert Text to Table" (DocumentServer `view/TextToTableDialog.js`) — one op,
//! `convert-text-to-table`, plus the dialog's preview export [`text_to_table_shape`].
//!
//! The op replaces the body paragraphs touched by the selection (a bare caret = its
//! paragraph, Word's rule — OO disables its menu item without selected text, the ribbon
//! has no disabled button) with ONE `w:tbl` built from their text. `value` is the host's
//! JSON `{separator, custom?, columns, autofit, width_twips?, heading_rows?}`
//! (`heading_rows: true` marks the FIRST row `w:tblHeader` — the model's `is_header`):
//! * `separator: "paragraphs"` — every paragraph is one cell; `columns: N` distributes them
//!   row by row (N paragraphs per row, the last row padded), Word's "Separate text at:
//!   Paragraphs" + "Number of columns";
//! * `separator: "tabs" | "semicolons" | "other"` (`custom` = the one char) — every
//!   paragraph is a ROW, its runs split at the separator (the run formatting travels with
//!   the text); the column count is the widest row unless `columns: N` is given, which pads
//!   short rows and folds a long row's tail into its last cell (no text is lost).
//! * `autofit: "fixed"` + `width_twips: W` writes `w:tblW` = N × W, a `w:tblGrid` of equal
//!   `w:gridCol`s and every cell's `w:tcW`; `"fixed"` without a width ("Auto") and
//!   `"window"` both leave the table unsized — the layout then fills the content box with
//!   equal columns (its one table layout); `"contents"` is an honest Err: the layout has
//!   no content-sized columns.
//!
//! Canonical mutate shape: push_history → (the caller's extract) → mutate → store →
//! cursor → layout (`lib.rs` clears the consumed selection and re-lays out after `apply`
//! returns). A run or paragraph carrying fields, revisions, bookmarks, drawings, comment
//! anchors or math is ATOMIC — a separator inside it does not split (nothing is silently
//! re-homed). Nothing here invents a model field the serializer would drop: `raw_tbl_grid`
//! is the model's grid representation and the serializer re-emits it verbatim.

use serde_json::json;
use wasm_bindgen::prelude::wasm_bindgen;
use wo_ooxml::model::{
    DocxBlock, DocxParagraph, DocxRun, DocxTable, DocxTableCell, DocxTableProperties, DocxTableRow,
};

use super::OpCtx;
use crate::layout::{flat_paragraphs, BlockPath};
use crate::{advance_cursor, extract_body, push_history, selection_bounds};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &["convert-text-to-table"];

/// OO's Columns spinner range (`TextToTableDialog.js`: `minValue: 1, maxValue: 63`).
pub const MAX_COLUMNS: usize = 63;

/// Apply one op of the family. `value` is the host's JSON (see the module docs).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "convert-text-to-table" => convert(value, ctx),
        other => Err(format!(
            "unknown op for the text_to_table family: `{other}`"
        )),
    }
}

// ── the spec ──────────────────────────────────────────────────────────────────────────────

/// How the selected text is cut into cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Separator {
    Paragraphs,
    Char(char),
}

/// OO's "Autofit Behavior" radios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Autofit {
    Fixed,
    Contents,
    Window,
}

/// The parsed host JSON — everything the op and the preview need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spec {
    pub sep: Separator,
    /// `None` = the detected column count (the dialog always sends a number).
    pub columns: Option<usize>,
    pub autofit: Autofit,
    /// "Fixed column width" in twips; `None` = "Auto".
    pub width_twips: Option<i32>,
    /// OO's "Heading rows" checkbox: the FIRST row becomes `w:tblHeader` (the model's
    /// `DocxTableRow::is_header` — repeat-on-every-page furniture, the parser and the
    /// serializer both carry it).
    pub heading_rows: bool,
}

/// Parse the host's value. A malformed value refuses honestly and touches nothing.
pub(crate) fn parse_spec(value: &str) -> Result<Spec, String> {
    let v: serde_json::Value =
        serde_json::from_str(value).map_err(|e| format!("the convert value is not JSON: {e}"))?;
    if !v.is_object() {
        return Err("the convert value must be a JSON object".to_string());
    }
    let sep = match v["separator"].as_str().unwrap_or("") {
        "paragraphs" => Separator::Paragraphs,
        "tabs" => Separator::Char('\t'),
        "semicolons" => Separator::Char(';'),
        "other" => {
            let custom = v["custom"].as_str().unwrap_or("");
            let mut chars = custom.chars();
            let c = chars
                .next()
                .ok_or_else(|| "the custom separator is empty".to_string())?;
            if chars.next().is_some() {
                return Err("the custom separator must be one character".to_string());
            }
            if c == '\n' || c == '\r' {
                return Err("a paragraph mark is not a separator — use \"paragraphs\"".to_string());
            }
            Separator::Char(c)
        }
        other => return Err(format!("unknown separator `{other}`")),
    };
    let columns = match v.get("columns") {
        None | Some(serde_json::Value::Null) => None,
        Some(c) => {
            let n = c.as_u64().ok_or("the column count is not a number")? as usize;
            if n == 0 {
                None
            } else if n > MAX_COLUMNS {
                return Err(format!(
                    "the column count is above the maximum of {MAX_COLUMNS}"
                ));
            } else {
                Some(n)
            }
        }
    };
    let autofit = match v["autofit"].as_str().unwrap_or("fixed") {
        "fixed" => Autofit::Fixed,
        "contents" => Autofit::Contents,
        "window" => Autofit::Window,
        other => return Err(format!("unknown autofit `{other}`")),
    };
    let width_twips = match v.get("width_twips") {
        None | Some(serde_json::Value::Null) => None,
        Some(w) => {
            let n = w.as_i64().ok_or("the column width is not a number")? as i32;
            if n <= 0 {
                return Err("the column width must be positive".to_string());
            }
            Some(n)
        }
    };
    Ok(Spec {
        sep,
        columns,
        autofit,
        width_twips,
        heading_rows: v
            .get("heading_rows")
            .and_then(|h| h.as_bool())
            .unwrap_or(false),
    })
}

// ── the plan (pure: texts in, rows of cell texts out) ────────────────────────────────────

/// One paragraph's text, the way the selection readers concatenate runs.
pub(crate) fn text_of(p: &DocxParagraph) -> String {
    p.runs.iter().flat_map(|r| r.text.chars()).collect()
}

/// Split one paragraph's text at a separator: `"a,b"` → `["a", "b"]`, `""` → `[""]`,
/// `"a,,b"` → `["a", "", "b"]` (consecutive separators delimit empty cells — OO's dialog
/// has no "treat consecutive delimiters as one", so neither has the op).
pub(crate) fn split_text(text: &str, sep: char) -> Vec<String> {
    text.split(sep).map(str::to_string).collect()
}

/// Fit a row to exactly `n` cells: pad short rows with empty cells; a long row keeps its
/// first `n - 1` cells and its tail folds into the last cell, separators restored.
pub(crate) fn fit_row(mut row: Vec<String>, n: usize, sep: char) -> Vec<String> {
    if row.len() > n {
        let tail = row.split_off(n - 1);
        row.push(tail.join(&sep.to_string()));
    } else {
        row.resize(n, String::new());
    }
    row
}

/// The rows of cell texts `spec` produces from `texts` (one per selected paragraph).
/// Every row has the same width; `texts` is never empty (the caller guarantees ≥ 1).
pub(crate) fn plan(texts: &[String], spec: &Spec) -> Vec<Vec<String>> {
    match spec.sep {
        Separator::Paragraphs => {
            let n = spec.columns.unwrap_or(1).max(1);
            let mut rows: Vec<Vec<String>> = texts
                .chunks(n)
                .map(|chunk| {
                    let mut row: Vec<String> = chunk.to_vec();
                    row.resize(n, String::new());
                    row
                })
                .collect();
            if rows.is_empty() {
                rows.push(vec![String::new(); n]);
            }
            rows
        }
        Separator::Char(c) => {
            let split: Vec<Vec<String>> = texts.iter().map(|t| split_text(t, c)).collect();
            let detected = split.iter().map(Vec::len).max().unwrap_or(1);
            let n = spec.columns.unwrap_or(detected).max(1);
            split.into_iter().map(|row| fit_row(row, n, c)).collect()
        }
    }
}

// ── selection → paragraphs ──────────────────────────────────────────────────────────────

/// The body block range `[a, b]` of consecutive body-paragraph blocks the selection
/// touches (a bare caret: its paragraph). Anything else — a table cell, an image between
/// the paragraphs, a caret outside the body — is an honest Err: the op converts body
/// paragraphs only.
pub(crate) fn selected_block_range(
    flat: &[BlockPath],
    cursor_para: usize,
    ranged_para: Option<usize>,
) -> Result<(usize, usize), String> {
    if flat.is_empty() {
        return Err("the document body is empty".to_string());
    }
    let last = flat.len() - 1;
    let (first, last) = match ranged_para {
        Some(a) => {
            let (sp, _, ep, _) = selection_bounds(
                crate::CursorPos {
                    para: a,
                    ..Default::default()
                },
                crate::CursorPos {
                    para: cursor_para,
                    ..Default::default()
                },
            );
            (sp.min(last), ep.min(last))
        }
        None => (cursor_para.min(last), cursor_para.min(last)),
    };
    let blocks: Vec<usize> = flat[first..=last]
        .iter()
        .map(|p| match p {
            BlockPath::BodyBlock(b) => Ok(*b),
            BlockPath::TableCell { .. } => {
                Err("the selection spans a table — convert body paragraphs only".to_string())
            }
        })
        .collect::<Result<_, _>>()?;
    let (a, b) = (blocks[0], *blocks.last().expect("≥ 1 block"));
    if b - a != last - first {
        return Err(
            "the selection spans a block that is not a paragraph (an image) — convert body paragraphs only"
                .to_string(),
        );
    }
    Ok((a, b))
}

/// A run the splitter must never cut: it carries a field, revision, bookmark, comment
/// anchor, drawing, math or footnote marker whose halves would be re-homed.
fn atomic(run: &DocxRun) -> bool {
    run.field.is_some()
        || run.revision.is_some()
        || run.bookmark.is_some()
        || run.comment_anchor.is_some()
        || run.drawing.is_some()
        || run.pict.is_some()
        || run.alternate_content.is_some()
        || run.sdt.is_some()
        || run.math.is_some()
        || run.footnote_rid.is_some()
        || run.image_rid.is_some()
}

/// A fresh paragraph shaped like `p` (style, properties, verbatim pPr) with no runs.
fn empty_like(p: &DocxParagraph) -> DocxParagraph {
    DocxParagraph {
        style_id: p.style_id.clone(),
        properties: p.properties.clone(),
        raw_ppr: p.raw_ppr.clone(),
        ..Default::default()
    }
}

/// One empty paragraph (an empty cell / the paragraph after a trailing table).
pub(crate) fn empty_paragraph() -> DocxParagraph {
    DocxParagraph {
        runs: vec![DocxRun::default()],
        ..Default::default()
    }
}

/// Split one paragraph into cell paragraphs at `sep`, the run formatting travelling with
/// the text. A paragraph carrying fields (`fields` / `raw_flds`) is atomic, and so is a
/// run that carries markers: a separator inside either does not split.
pub(crate) fn split_paragraph(p: &DocxParagraph, sep: char) -> Vec<DocxParagraph> {
    if !p.fields.is_empty() || !p.raw_flds.is_empty() {
        return vec![p.clone()];
    }
    let mut cells: Vec<DocxParagraph> = vec![empty_like(p)];
    for run in &p.runs {
        if atomic(run) || !run.text.contains(sep) {
            cells.last_mut().expect("≥ 1 cell").runs.push(run.clone());
            continue;
        }
        for (i, piece) in run.text.split(sep).enumerate() {
            if i > 0 {
                cells.push(empty_like(p));
            }
            if !piece.is_empty() {
                let mut r = run.clone();
                r.text = piece.to_string();
                cells.last_mut().expect("≥ 1 cell").runs.push(r);
            }
        }
    }
    for cell in &mut cells {
        if cell.runs.is_empty() {
            cell.runs.push(DocxRun::default());
        }
    }
    cells
}

/// The rows of cell paragraphs for the plan: whole paragraphs moved (the `paragraphs`
/// separator) or split runs (a character separator), padded / folded like [`plan`].
fn cell_rows(paras: Vec<DocxParagraph>, spec: &Spec) -> Vec<Vec<DocxParagraph>> {
    match spec.sep {
        Separator::Paragraphs => {
            let n = spec.columns.unwrap_or(1).max(1);
            let mut rows: Vec<Vec<DocxParagraph>> = Vec::new();
            for chunk in paras.chunks(n) {
                let mut row: Vec<DocxParagraph> = chunk.to_vec();
                row.resize_with(n, empty_paragraph);
                rows.push(row);
            }
            if rows.is_empty() {
                rows.push(vec![empty_paragraph(); n]);
            }
            rows
        }
        Separator::Char(c) => {
            let split: Vec<Vec<DocxParagraph>> =
                paras.iter().map(|p| split_paragraph(p, c)).collect();
            let detected = split.iter().map(Vec::len).max().unwrap_or(1);
            let n = spec.columns.unwrap_or(detected).max(1);
            split
                .into_iter()
                .map(|row| {
                    if row.len() > n {
                        // the first `n - 1` cells stay; the nth cell opens with the n-th
                        // split cell and absorbs the tail, a separator run between
                        let mut kept: Vec<DocxParagraph> = row;
                        let mut tail = kept.split_off(n - 1);
                        let mut last = tail.remove(0);
                        for cell in tail {
                            let sep_run = DocxRun {
                                text: c.to_string(),
                                ..Default::default()
                            };
                            last.runs.push(sep_run);
                            let mut cell = cell;
                            if cell.runs.len() == 1 && cell.runs[0].text.is_empty() {
                                continue; // an empty cell contributes only its separator
                            }
                            last.runs.append(&mut cell.runs);
                        }
                        kept.push(last);
                        kept
                    } else {
                        let mut row = row;
                        row.resize_with(n, empty_paragraph);
                        row
                    }
                })
                .collect()
        }
    }
}

/// The table's width facts for the autofit mode: (`properties`, `tblGrid`, per-cell width).
fn width_facts(spec: &Spec, cols: usize) -> (DocxTableProperties, Option<String>, Option<i32>) {
    match (spec.autofit, spec.width_twips) {
        (Autofit::Fixed, Some(w)) => {
            let grid = format!(
                "<w:tblGrid>{}</w:tblGrid>",
                (0..cols)
                    .map(|_| format!("<w:gridCol w:w=\"{w}\"/>"))
                    .collect::<String>()
            );
            (
                DocxTableProperties {
                    width: Some(w.saturating_mul(cols as i32)),
                    ..Default::default()
                },
                Some(grid),
                Some(w),
            )
        }
        _ => (DocxTableProperties::default(), None, None),
    }
}

// ── the op ───────────────────────────────────────────────────────────────────────────────

/// `convert-text-to-table`: see the module docs. The caller stores the body, clears the
/// consumed selection and re-lays out; this pushes the undo snapshot BEFORE the caller's
/// store (the store still holds the pre-op body) and parks the caret in the first cell.
fn convert(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let spec = parse_spec(value)?;
    if spec.autofit == Autofit::Contents {
        return Err(
            "the engine's table layout sizes every column equally — autofit to contents is not available"
                .to_string(),
        );
    }
    let flat = flat_paragraphs(ctx.body);
    let (a, b) = selected_block_range(&flat, ctx.cursor.para, ctx.ranged.map(|r| r.para))?;
    let paras: Vec<DocxParagraph> = ctx.body.blocks[a..=b]
        .iter()
        .map(|block| match block {
            DocxBlock::Paragraph(p) => p.clone(),
            _ => unreachable!("selected_block_range admitted body paragraphs only"),
        })
        .collect();
    if paras.iter().any(|p| p.section_properties.is_some()) {
        return Err(
            "a selected paragraph ends a section — convert plain paragraphs instead".to_string(),
        );
    }
    let rows = cell_rows(paras, &spec);
    let cols = rows[0].len();
    let (properties, raw_tbl_grid, cell_width) = width_facts(&spec, cols);
    // `heading_rows` is OO's "Heading rows": the FIRST row becomes `w:tblHeader`
    // (repeat-on-every-page furniture) — not every row.
    let table = DocxTable {
        rows: rows
            .into_iter()
            .enumerate()
            .map(|(ri, row)| DocxTableRow {
                cells: row
                    .into_iter()
                    .map(|paragraphs| DocxTableCell {
                        paragraphs: vec![paragraphs],
                        column_span: 1,
                        row_span: 1,
                        width: cell_width,
                        shading: None,
                        raw_tc_pr: None,
                    })
                    .collect(),
                height: None,
                is_header: spec.heading_rows && ri == 0,
            })
            .collect(),
        properties,
        raw_tbl_pr: None,
        raw_tbl_grid,
    };

    push_history(ctx.doc_handle);
    ctx.body
        .blocks
        .splice(a..=b, std::iter::once(DocxBlock::Table(table)));
    // Word leaves an empty paragraph after a table that ends the body (OOXML wants one).
    if matches!(ctx.body.blocks.last(), Some(DocxBlock::Table(_))) {
        ctx.body
            .blocks
            .push(DocxBlock::Paragraph(empty_paragraph()));
    }
    // The caret goes to the first cell; the consumed selection goes.
    let flat_after = flat_paragraphs(ctx.body);
    let first_cell = flat_after
        .iter()
        .position(|p| matches!(p, BlockPath::TableCell { table, row: 0, cell: 0, para: 0 } if *table == a))
        .unwrap_or(0);
    advance_cursor(ctx.doc_handle, first_cell, 0);
    Ok(())
}

// ── the dialog's preview (one wasm export) ───────────────────────────────────────────────

/// The shape `{"rows":R,"cols":C,"paragraphs":P}` the op WOULD build from the current
/// selection with `value` — the dialog's Rows field and the host's status line. The same
/// parser and plan as the op (one truth); the document is read, never touched.
#[wasm_bindgen]
pub fn text_to_table_shape(doc_handle: u32, value: &str) -> Result<String, String> {
    let spec = parse_spec(value)?;
    let body = extract_body(doc_handle)?;
    let flat = flat_paragraphs(&body);
    let cursor = crate::get_cursor(doc_handle);
    let ranged = crate::get_anchor(doc_handle);
    let (a, b) = selected_block_range(&flat, cursor.para, ranged.map(|r| r.para))?;
    let texts: Vec<String> = body.blocks[a..=b]
        .iter()
        .map(|block| match block {
            DocxBlock::Paragraph(p) => text_of(p),
            _ => String::new(),
        })
        .collect();
    let rows = plan(&texts, &spec);
    Ok(json!({
        "rows": rows.len(),
        "cols": rows.first().map_or(0, Vec::len),
        "paragraphs": texts.len(),
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(json: &str) -> Spec {
        parse_spec(json).expect("spec")
    }

    fn rows_of(texts: &[&str], json: &str) -> Vec<Vec<String>> {
        let texts: Vec<String> = texts.iter().map(|s| s.to_string()).collect();
        plan(&texts, &spec(json))
    }

    #[test]
    fn paragraphs_separator_one_paragraph_per_row_by_default() {
        let rows = rows_of(&["alpha", "beta", "gamma"], r#"{"separator":"paragraphs"}"#);
        assert_eq!(rows, vec![vec!["alpha"], vec!["beta"], vec!["gamma"]]);
    }

    #[test]
    fn paragraphs_separator_columns_distribute_row_by_row_and_pad() {
        let rows = rows_of(
            &["a", "b", "c", "d", "e"],
            r#"{"separator":"paragraphs","columns":2}"#,
        );
        assert_eq!(
            rows,
            vec![vec!["a", "b"], vec!["c", "d"], vec!["e", ""]],
            "2 paragraphs per row, the last row padded"
        );
    }

    #[test]
    fn character_separator_splits_each_paragraph_into_a_row() {
        let rows = rows_of(&["a\tb\tc", "d\te", "f"], r#"{"separator":"tabs"}"#);
        assert_eq!(
            rows,
            vec![vec!["a", "b", "c"], vec!["d", "e", ""], vec!["f", "", ""]],
            "the widest row sets the detected column count; short rows pad"
        );
        assert_eq!(
            rows_of(&["x;y", "z"], r#"{"separator":"semicolons"}"#),
            vec![vec!["x", "y"], vec!["z", ""]]
        );
        assert_eq!(
            rows_of(&["a-b", "c"], r#"{"separator":"other","custom":"-"}"#),
            vec![vec!["a", "b"], vec!["c", ""]]
        );
    }

    #[test]
    fn consecutive_separators_delimit_empty_cells() {
        assert_eq!(split_text("a,,b", ','), vec!["a", "", "b"]);
        assert_eq!(split_text("", ','), vec![""]);
    }

    #[test]
    fn an_explicit_column_count_pads_and_folds_without_losing_text() {
        let rows = rows_of(
            &["a,b,c", "d"],
            r#"{"separator":"other","custom":",","columns":4}"#,
        );
        assert_eq!(
            rows,
            vec![vec!["a", "b", "c", ""], vec!["d", "", "", ""]],
            "short rows pad to N"
        );
        let folded = rows_of(
            &["a,b,c,d,e", "f"],
            r#"{"separator":"other","custom":",","columns":2}"#,
        );
        assert_eq!(
            folded,
            vec![vec!["a", "b,c,d,e"], vec!["f", ""]],
            "a long row's tail folds into its last cell, separators restored"
        );
    }

    #[test]
    fn spec_refuses_what_it_cannot_mean() {
        assert!(parse_spec("not json").is_err());
        assert!(parse_spec("[1]").is_err());
        assert!(parse_spec(r#"{"separator":"pipes"}"#).is_err());
        assert!(
            parse_spec(r#"{"separator":"other"}"#).is_err(),
            "no custom char"
        );
        assert!(parse_spec(r#"{"separator":"other","custom":"ab"}"#).is_err());
        assert!(parse_spec(r#"{"separator":"other","custom":"\n"}"#).is_err());
        assert!(parse_spec(r#"{"separator":"tabs","columns":64}"#).is_err());
        assert!(
            parse_spec(r#"{"separator":"tabs","columns":0}"#).is_ok(),
            "0 = detected"
        );
        assert!(parse_spec(r#"{"separator":"tabs","autofit":"contents"}"#).is_ok());
        assert!(parse_spec(r#"{"separator":"tabs","autofit":"elastic"}"#).is_err());
        assert!(parse_spec(r#"{"separator":"tabs","width_twips":0}"#).is_err());
        assert_eq!(
            spec(r#"{"separator":"other","custom":"|","columns":3}"#),
            Spec {
                sep: Separator::Char('|'),
                columns: Some(3),
                autofit: Autofit::Fixed,
                width_twips: None,
                heading_rows: false,
            }
        );
        assert!(spec(r#"{"separator":"semicolons","heading_rows":true}"#).heading_rows);
    }

    /// X4-WIRE: OO's "Heading rows" checkbox — the FIRST row becomes `w:tblHeader`
    /// (repeat-on-every-page furniture); the later rows never do.
    #[test]
    fn heading_rows_marks_only_the_first_row() {
        use crate::CursorPos;
        use wo_ooxml::model::{DocxBlock, DocxBody};
        let body = Box::leak(Box::new(DocxBody {
            blocks: ["a;b", "c;d", "e;f"]
                .into_iter()
                .map(|t| {
                    DocxBlock::Paragraph(DocxParagraph {
                        runs: vec![DocxRun {
                            text: t.to_string(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })
                })
                .collect(),
            ..Default::default()
        }));
        let at = |char_idx| CursorPos {
            para: 0,
            char_idx,
            ..Default::default()
        };
        let mut ctx = OpCtx {
            doc_handle: u32::MAX,
            body,
            cursor: at(0),
            ranged: Some(at(0)),
        };
        // a 3-paragraph selection (the caret at 0 through the last) converts all three.
        ctx.ranged = Some(CursorPos {
            para: 2,
            char_idx: 0,
            ..Default::default()
        });
        apply(
            "convert-text-to-table",
            r#"{"separator":"semicolons","columns":2,"heading_rows":true}"#,
            &mut ctx,
        )
        .expect("convert");
        let table = match &body.blocks[0] {
            DocxBlock::Table(t) => t,
            other => panic!(
                "the paragraphs became a table, got {:?}",
                std::mem::discriminant(other)
            ),
        };
        assert_eq!(table.rows.len(), 3);
        assert!(table.rows[0].is_header, "the FIRST row is the heading row");
        assert!(
            !table.rows[1].is_header && !table.rows[2].is_header,
            "heading rows never mark the body rows"
        );
        // Off (the default), no row is a heading row — the old shape.
        let body2 = Box::leak(Box::new(DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "a;b".to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "c;d".to_string(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        }));
        let mut ctx2 = OpCtx {
            doc_handle: u32::MAX,
            body: body2,
            cursor: at(0),
            ranged: Some(CursorPos {
                para: 1,
                char_idx: 0,
                ..Default::default()
            }),
        };
        apply(
            "convert-text-to-table",
            r#"{"separator":"semicolons","columns":2}"#,
            &mut ctx2,
        )
        .expect("convert");
        let table2 = match &body2.blocks[0] {
            DocxBlock::Table(t) => t,
            _ => panic!("the paragraphs became a table"),
        };
        assert!(table2.rows.iter().all(|r| !r.is_header));
    }

    #[test]
    fn split_paragraph_keeps_run_formatting_and_never_cuts_a_marker_run() {
        let run = |t: &str, bold: bool| DocxRun {
            text: t.to_string(),
            bold,
            ..Default::default()
        };
        let p = DocxParagraph {
            runs: vec![run("a,b", true), run(",c", false)],
            ..Default::default()
        };
        let cells = split_paragraph(&p, ',');
        let texts: Vec<String> = cells.iter().map(text_of).collect();
        assert_eq!(texts, vec!["a", "b", "c"]);
        assert!(
            cells[0].runs[0].bold,
            "the first piece keeps its run's formatting"
        );
        assert!(
            cells[1].runs[0].bold,
            "so does the second piece of that run"
        );
        assert!(
            !cells[2].runs[0].bold,
            "the second run's piece keeps ITS formatting"
        );
        // a field-carrying paragraph (a verbatim fldSimple) is atomic
        let fieldy = DocxParagraph {
            raw_flds: vec!["<w:fldSimple w:instr=\" PAGE\"/>".to_string()],
            runs: vec![run("a,b", false)],
            ..Default::default()
        };
        assert_eq!(split_paragraph(&fieldy, ',').len(), 1);
        // a bookmark-carrying run is atomic: the separator inside it stays text
        let marked = DocxParagraph {
            runs: vec![DocxRun {
                text: "x,y".to_string(),
                bookmark: Some(wo_ooxml::model::BookmarkMarker::End("1".to_string())),
                ..Default::default()
            }],
            ..Default::default()
        };
        let cells = split_paragraph(&marked, ',');
        assert_eq!(cells.len(), 1);
        assert_eq!(text_of(&cells[0]), "x,y");
        // an empty paragraph yields one empty cell with one default run
        let empty = split_paragraph(&DocxParagraph::default(), ',');
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].runs.len(), 1);
        assert_eq!(empty[0].runs[0].text, "");
    }

    #[test]
    fn cell_rows_fold_a_long_rows_tail_with_the_separator_restored() {
        let p = DocxParagraph {
            runs: vec![DocxRun {
                text: "a,b,c".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let s = spec(r#"{"separator":"other","custom":",","columns":2}"#);
        let rows = cell_rows(vec![p], &s);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].len(), 2);
        assert_eq!(text_of(&rows[0][0]), "a");
        assert_eq!(text_of(&rows[0][1]), "b,c");
        assert_eq!(
            rows[0][1]
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>(),
            vec!["b", ",", "c"],
            "the nth cell opens with the nth split cell b, the separator, c"
        );
    }

    #[test]
    fn width_facts_write_the_grid_only_for_a_fixed_width() {
        let s = spec(r#"{"separator":"tabs","width_twips":2000}"#);
        let (props, grid, cell) = width_facts(&s, 3);
        assert_eq!(props.width, Some(6000));
        assert_eq!(
            grid.as_deref(),
            Some("<w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid>")
        );
        assert_eq!(cell, Some(2000));
        for json in [
            r#"{"separator":"tabs"}"#,
            r#"{"separator":"tabs","autofit":"window"}"#,
            r#"{"separator":"tabs","autofit":"window","width_twips":2000}"#,
        ] {
            let (props, grid, cell) = width_facts(&spec(json), 3);
            assert_eq!(props, DocxTableProperties::default(), "{json}");
            assert_eq!(grid, None, "{json}");
            assert_eq!(cell, None, "{json}");
        }
    }

    #[test]
    fn block_range_admits_consecutive_body_paragraphs_only() {
        use crate::layout::BlockPath::*;
        let flat = |ps: &[BlockPath]| ps.to_vec();
        assert_eq!(
            selected_block_range(
                &flat(&[BodyBlock(0), BodyBlock(1), BodyBlock(2)]),
                1,
                Some(0)
            ),
            Ok((0, 1))
        );
        assert_eq!(
            selected_block_range(&flat(&[BodyBlock(0), BodyBlock(1), BodyBlock(2)]), 2, None),
            Ok((2, 2)),
            "a bare caret = its paragraph"
        );
        assert_eq!(
            selected_block_range(&flat(&[BodyBlock(0), BodyBlock(1)]), 9, None),
            Ok((1, 1)),
            "a stale caret index clamps to the last paragraph"
        );
        let with_table = flat(&[
            BodyBlock(0),
            TableCell {
                table: 1,
                row: 0,
                cell: 0,
                para: 0,
            },
            BodyBlock(2),
        ]);
        assert!(
            selected_block_range(&with_table, 0, Some(2).map(|_| 2)).is_err(),
            "a selection across a table cell refuses"
        );
        // an image block between two paragraphs: flat indices consecutive, blocks not
        let with_image = flat(&[BodyBlock(0), BodyBlock(2)]);
        assert!(selected_block_range(&with_image, 0, Some(1)).is_err());
        assert!(selected_block_range(&[], 0, None).is_err());
    }
}

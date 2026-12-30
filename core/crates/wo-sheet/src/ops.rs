//! Spreadsheet operation application and inversion.
//!
//! This module implements the `apply` and `invert` methods for `SheetOp`
//! as required by the SS-2 task in the engine rebuild execution plan.
//! Each operation is invertible, enabling undo functionality.

use std::collections::BTreeMap;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use wo_formula::ast::CellValue;

use super::model::{
    Cell, CellStyle, EditRange, MergeRange, Range2d, Sheet, SheetOp, SheetPrint, ShiftDirection,
    SortKey, SortOrder, Workbook,
};
use crate::conditional::apply_conditional_format;
use crate::pivot::create_pivot;

/// Error type for SheetOp execution.
#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum SheetOpError {
    #[error("sheet not found: {name}")]
    SheetNotFound { name: String },
    #[error("sheet index {index} out of range (max: {max})")]
    SheetIndexOutOfRange { index: usize, max: usize },
    #[error("cell not found at ({row}, {col}) in sheet '{sheet}'")]
    CellNotFound { sheet: String, row: u32, col: u32 },
    #[error(
        "invalid range: start ({start_row}, {start_col}) must be <= end ({end_row}, {end_col})"
    )]
    InvalidRange {
        start_row: u32,
        start_col: u32,
        end_row: u32,
        end_col: u32,
    },
    #[error("cannot insert before row 0")]
    InvalidInsertRow,
    #[error("cannot insert before column 0")]
    InvalidInsertCol,
    #[error("delete range exceeds sheet bounds")]
    DeleteOutOfBounds,
    #[error("merge range invalid: {reason}")]
    InvalidMerge { reason: String },
    #[error("merge range overlaps with existing merge")]
    MergeOverlap,
    #[error("cannot unmerge: range is not merged")]
    NotMerged,
    #[error("cannot delete the only sheet")]
    CannotDeleteOnlySheet,
    #[error("duplicate sheet name: {name}")]
    DuplicateSheetName { name: String },
    #[error("sort range invalid: {reason}")]
    InvalidSort { reason: String },
    #[error("operation not allowed: cell/range is protected")]
    Protected,
}

/// Result type for SheetOp operations.
pub type SheetOpResult<T = ()> = Result<T, SheetOpError>;

/// Internal helper to shift cells in a sheet.
/// Used by InsertRow, DeleteRow, InsertCol, DeleteCol.
fn shift_cells_horizontal(
    cells: &mut FxHashMap<(u32, u32), Cell>,
    start_col: u32,
    _count: u32,
    delta: i64,
) {
    // delta: +1 for insert (shift right), -1 for delete (shift left)
    let mut new_cells: Vec<((u32, u32), Cell)> = Vec::new();
    let mut keys_to_remove: Vec<(u32, u32)> = Vec::new();

    // Collect cells that need to be moved
    for ((row, col), cell) in cells.iter() {
        if *col >= start_col {
            let new_col = ((*col as i64) + delta) as u32;
            if new_col != *col {
                new_cells.push(((new_col, *row), cell.clone()));
                keys_to_remove.push((*row, *col));
            }
        }
    }

    // Remove old cells
    for key in keys_to_remove {
        cells.remove(&key);
    }

    // Add new cells
    for ((new_col, row), cell) in new_cells {
        cells.insert((row, new_col), cell);
    }
}

fn shift_cells_vertical(
    cells: &mut FxHashMap<(u32, u32), Cell>,
    start_row: u32,
    _count: u32,
    delta: i64,
) {
    // delta: positive for insert (shift down), negative for delete (shift up)
    let mut new_cells: Vec<((u32, u32), Cell)> = Vec::new();
    let mut keys_to_remove: Vec<(u32, u32)> = Vec::new();

    // Collect cells that need to be moved
    for ((row, col), cell) in cells.iter() {
        if *row >= start_row {
            let new_row = ((*row as i64) + delta) as u32;
            if new_row != *row {
                new_cells.push(((new_row, *col), cell.clone()));
                keys_to_remove.push((*row, *col));
            }
        }
    }

    // Remove old cells
    for key in keys_to_remove {
        cells.remove(&key);
    }

    // Add new cells
    for ((new_row, col), cell) in new_cells {
        cells.insert((new_row, col), cell);
    }
}

/// Check if a merge range is valid.
fn validate_merge_range(range: &MergeRange) -> SheetOpResult<()> {
    if range.start_row > range.end_row || range.start_col > range.end_col {
        return Err(SheetOpError::InvalidMerge {
            reason: format!(
                "start ({},{}) must be <= end ({},{})",
                range.start_row, range.start_col, range.end_row, range.end_col
            ),
        });
    }
    Ok(())
}

/// Check if a merge range overlaps with existing merges.
fn check_merge_overlap(existing: &[MergeRange], new_range: &MergeRange) -> bool {
    for existing in existing {
        // Check if rectangles overlap
        if new_range.start_row <= existing.end_row
            && new_range.end_row >= existing.start_row
            && new_range.start_col <= existing.end_col
            && new_range.end_col >= existing.start_col
        {
            return true;
        }
    }
    false
}

/// The (row, col) of the last used cell (max over occupied cells; 0 when empty).
fn used_extent(sheet: &Sheet) -> (u32, u32) {
    let mut max_row = 0u32;
    let mut max_col = 0u32;
    for &(r, c) in sheet.cells.keys() {
        max_row = max_row.max(r);
        max_col = max_col.max(c);
    }
    (max_row, max_col)
}

/// Does any existing merge intersect `range`? (Excel refuses insert/delete
/// cells that would cut a merged cell.)
fn merges_intersect(sheet: &Sheet, range: &Range2d) -> bool {
    sheet.merges.iter().any(|m| {
        m.start_row <= range.end_row
            && m.end_row >= range.start_row
            && m.start_col <= range.end_col
            && m.end_col >= range.start_col
    })
}

/// Insert empty cells over `range`, shifting the cells beyond the range's far
/// edge further out (Excel's "Insert cells"). Only Down/Right are legal.
fn apply_insert_cells(
    sheet: &mut Sheet,
    range: &Range2d,
    shift: ShiftDirection,
) -> SheetOpResult<()> {
    if range.start_row > range.end_row || range.start_col > range.end_col {
        return Err(SheetOpError::InvalidRange {
            start_row: range.start_row,
            start_col: range.start_col,
            end_row: range.end_row,
            end_col: range.end_col,
        });
    }
    if merges_intersect(sheet, range) {
        return Err(SheetOpError::InvalidMerge {
            reason: "insert cells would cut through a merged cell (unmerge first)".to_string(),
        });
    }
    let height = range.end_row - range.start_row + 1;
    let width = range.end_col - range.start_col + 1;
    match shift {
        // Every cell from the range's top edge down slides down by the range
        // height (Excel semantics: the selection's own content is displaced,
        // not destroyed) — like InsertRow but scoped to the range's columns.
        ShiftDirection::Down => {
            let (max_row, _) = used_extent(sheet);
            for col in range.start_col..=range.end_col {
                let moved: Vec<((u32, u32), Cell)> = (range.start_row..=max_row)
                    .filter_map(|r| {
                        sheet
                            .cells
                            .remove(&(r, col))
                            .map(|c| ((r + height, col), c))
                    })
                    .collect();
                for (key, cell) in moved {
                    sheet.cells.insert(key, cell);
                }
            }
        }
        // Every cell from the range's left edge rightward slides right by width.
        ShiftDirection::Right => {
            let (_, max_col) = used_extent(sheet);
            for row in range.start_row..=range.end_row {
                let moved: Vec<((u32, u32), Cell)> = (range.start_col..=max_col)
                    .filter_map(|c| {
                        sheet
                            .cells
                            .remove(&(row, c))
                            .map(|cell| ((row, c + width), cell))
                    })
                    .collect();
                for (key, cell) in moved {
                    sheet.cells.insert(key, cell);
                }
            }
        }
        ShiftDirection::Up | ShiftDirection::Left => {
            return Err(SheetOpError::InvalidRange {
                start_row: range.start_row,
                start_col: range.start_col,
                end_row: range.end_row,
                end_col: range.end_col,
            });
        }
    }
    Ok(())
}

/// Delete the cells in `range`, sliding the cells beyond the range's far edge
/// into the gap (Excel's "Delete cells"). Only Up/Left are legal.
fn apply_delete_cells(
    sheet: &mut Sheet,
    range: &Range2d,
    shift: ShiftDirection,
) -> SheetOpResult<()> {
    if range.start_row > range.end_row || range.start_col > range.end_col {
        return Err(SheetOpError::InvalidRange {
            start_row: range.start_row,
            start_col: range.start_col,
            end_row: range.end_row,
            end_col: range.end_col,
        });
    }
    if merges_intersect(sheet, range) {
        return Err(SheetOpError::InvalidMerge {
            reason: "delete cells would cut through a merged cell (unmerge first)".to_string(),
        });
    }
    let height = range.end_row - range.start_row + 1;
    let width = range.end_col - range.start_col + 1;
    match shift {
        // The gap closes upward: cells below the range slide up by the range height.
        ShiftDirection::Up => {
            clear_range(sheet, range);
            let (max_row, _) = used_extent(sheet);
            for col in range.start_col..=range.end_col {
                let moved: Vec<((u32, u32), Cell)> = (range.end_row + 1..=max_row)
                    .filter_map(|r| {
                        sheet
                            .cells
                            .remove(&(r, col))
                            .map(|c| ((r - height, col), c))
                    })
                    .collect();
                for (key, cell) in moved {
                    sheet.cells.insert(key, cell);
                }
            }
        }
        // The gap closes leftward: cells right of the range slide left.
        ShiftDirection::Left => {
            clear_range(sheet, range);
            let (_, max_col) = used_extent(sheet);
            for row in range.start_row..=range.end_row {
                let moved: Vec<((u32, u32), Cell)> = (range.end_col + 1..=max_col)
                    .filter_map(|c| {
                        sheet
                            .cells
                            .remove(&(row, c))
                            .map(|cell| ((row, c - width), cell))
                    })
                    .collect();
                for (key, cell) in moved {
                    sheet.cells.insert(key, cell);
                }
            }
        }
        ShiftDirection::Down | ShiftDirection::Right => {
            return Err(SheetOpError::InvalidRange {
                start_row: range.start_row,
                start_col: range.start_col,
                end_row: range.end_row,
                end_col: range.end_col,
            });
        }
    }
    Ok(())
}

/// Remove every cell inside `range` (helper for the cell-shift ops).
fn clear_range(sheet: &mut Sheet, range: &Range2d) {
    let keys: Vec<(u32, u32)> = sheet
        .cells
        .keys()
        .filter(|(r, c)| {
            *r >= range.start_row
                && *r <= range.end_row
                && *c >= range.start_col
                && *c <= range.end_col
        })
        .cloned()
        .collect();
    for key in keys {
        sheet.cells.remove(&key);
    }
}

/// The destination range a pivot would write, computed from the sheet's current
/// source data (used by the F-146 protection check before applying).
fn pivot_destination_range(
    sheet: &Sheet,
    source: &Range2d,
    config: &crate::pivot::PivotTableConfig,
    at_row: u32,
    at_col: u32,
) -> Range2d {
    let mut data: Vec<Vec<CellValue>> = Vec::new();
    for row in source.start_row..=source.end_row {
        let mut row_vals = Vec::new();
        for col in source.start_col..=source.end_col {
            row_vals.push(
                sheet
                    .cells
                    .get(&(row, col))
                    .map(|c| c.value.clone())
                    .unwrap_or(CellValue::Empty),
            );
        }
        data.push(row_vals);
    }
    let result = create_pivot(config, &data);
    let (height, width) = pivot_grid_extent(&result);
    Range2d::new(
        at_row,
        at_col,
        at_row.saturating_add(height.saturating_sub(1)),
        at_col.saturating_add(width.saturating_sub(1)),
    )
}

/// The (height, width) of the pivot result grid the engine produces.
fn pivot_grid_extent(result: &crate::pivot::PivotResult) -> (u32, u32) {
    let height = result.column_headers.len() + result.data.len() + 1; // + col grand-total row
    let row_levels = result.row_headers.first().map(|h| h.len()).unwrap_or(0) as u32;
    let data_cols = result.data.first().map(|r| r.len()).unwrap_or(0) as u32;
    (height as u32, row_levels + data_cols + 1) // + grand-total column
}

/// Write a pivot result grid at `at` (top-left), grand totals included:
/// the row-field names head the label columns, then the column headers,
/// one row per row-key with its grand total, and a final grand-total row.
/// Plain values — the pivot result is static, not formulas.
fn write_pivot_grid(
    sheet: &mut Sheet,
    at: (u32, u32),
    result: &crate::pivot::PivotResult,
    config: &crate::pivot::PivotTableConfig,
) {
    let raw_of = |v: &CellValue| -> Option<String> {
        match v {
            CellValue::Empty => None,
            other => Some(other.to_string()),
        }
    };
    let put = |sheet: &mut Sheet, r: u32, c: u32, raw: Option<String>| {
        if let Some(raw) = raw {
            let (value, formula) = parse_raw_value(&raw);
            sheet.cells.insert(
                (r, c),
                Cell {
                    raw,
                    value,
                    formula,
                    style: CellStyle::default(),
                },
            );
        }
    };
    let (_, width) = pivot_grid_extent(result);
    let row_levels = result.row_headers.first().map(|h| h.len()).unwrap_or(0);
    let field_names: Vec<&String> = config
        .row_fields
        .iter()
        .take(row_levels)
        .map(|f| &f.name)
        .collect();
    let mut r = at.0;
    let mut names_written = false;
    // column header rows (indented over the row-label columns); the FIRST one
    // also carries the row-field names in its label columns (the corner cell)
    for header_row in &result.column_headers {
        if !names_written {
            for (j, name) in field_names.iter().enumerate() {
                put(sheet, r, at.1 + j as u32, Some((*name).clone()));
            }
            names_written = true;
        }
        for (i, label) in header_row.iter().enumerate() {
            put(
                sheet,
                r,
                at.1 + row_levels as u32 + i as u32,
                Some(label.clone()),
            );
        }
        r += 1;
    }
    if !names_written {
        for (j, name) in field_names.iter().enumerate() {
            put(sheet, r, at.1 + j as u32, Some((*name).clone()));
        }
        r += 1;
    }
    // data rows: row labels + values + row grand total
    for (i, (labels, values)) in result.row_headers.iter().zip(&result.data).enumerate() {
        for (j, label) in labels.iter().enumerate() {
            put(sheet, r, at.1 + j as u32, Some(label.clone()));
        }
        for (j, v) in values.iter().enumerate() {
            put(sheet, r, at.1 + row_levels as u32 + j as u32, raw_of(v));
        }
        put(
            sheet,
            r,
            at.1 + width - 1,
            raw_of(result.row_grand_totals.get(i).unwrap_or(&CellValue::Empty)),
        );
        r += 1;
    }
    // grand-total row: labels under the row-label columns, totals under the data columns
    for j in 0..row_levels {
        let label = if j == 0 { "Grand Total" } else { "" };
        put(sheet, r, at.1 + j as u32, Some(label.to_string()));
    }
    for (j, v) in result.col_grand_totals.iter().enumerate() {
        put(sheet, r, at.1 + row_levels as u32 + j as u32, raw_of(v));
    }
    put(sheet, r, at.1 + width - 1, raw_of(&result.grand_total));
}

/// Apply a SheetOp to a specific Sheet.
pub fn apply_to_sheet(sheet: &mut Sheet, op: &SheetOp) -> SheetOpResult<()> {
    match op {
        SheetOp::SetCell { row, col, raw } => {
            // Create a new cell with the raw value
            // Parse the value if possible, otherwise treat as text
            let (value, formula) = parse_raw_value(raw);
            let cell = Cell {
                raw: raw.clone(),
                value,
                formula,
                style: CellStyle::default(),
            };
            sheet.cells.insert((*row, *col), cell);
            Ok(())
        }
        SheetOp::InsertRow { after, count } => {
            if *count == 0 {
                return Ok(());
            }
            // Shift all cells below the insertion point down
            shift_cells_vertical(&mut sheet.cells, *after + 1, *count, *count as i64);

            // Shift row heights
            let mut new_heights = BTreeMap::new();
            for (row, height) in &sheet.row_heights {
                if *row >= *after {
                    new_heights.insert(row + count, *height);
                }
            }
            for (row, height) in new_heights {
                sheet.row_heights.insert(row, height);
            }

            // Shift merge ranges
            shift_merge_ranges(&mut sheet.merges, after + 1, 0, *count, 0);

            Ok(())
        }
        SheetOp::DeleteRow { row, count } => {
            if *count == 0 {
                return Ok(());
            }
            // Remove all cells in the deleted rows
            let keys: Vec<(u32, u32)> = sheet
                .cells
                .keys()
                .filter(|(r, _)| *r >= *row && *r < *row + *count)
                .cloned()
                .collect();
            for key in keys {
                sheet.cells.remove(&key);
            }

            // Shift cells above the deletion up
            shift_cells_vertical(&mut sheet.cells, *row + *count, *count, -(*count as i64));

            // Shift row heights (only rows BELOW the deleted span move up)
            let mut new_heights = BTreeMap::new();
            for (r, height) in &sheet.row_heights {
                if *r >= *row + *count {
                    new_heights.insert(r - count, *height);
                }
            }
            for (row, height) in new_heights {
                sheet.row_heights.insert(row, height);
            }
            for r in *row..(*row + *count) {
                sheet.row_heights.remove(&r);
            }

            // Shift merge ranges
            shift_merge_ranges(&mut sheet.merges, *row, 0, *count, -(*count as i32));

            Ok(())
        }
        SheetOp::InsertCol { after, count } => {
            if *count == 0 {
                return Ok(());
            }
            // Shift all cells to the right of the insertion point
            shift_cells_horizontal(&mut sheet.cells, after + 1, *count, *count as i64);

            // Shift column widths
            let mut new_widths = BTreeMap::new();
            for (col, width) in &sheet.col_widths {
                if *col >= *after {
                    new_widths.insert(col + count, *width);
                }
            }
            for (col, width) in new_widths {
                sheet.col_widths.insert(col, width);
            }

            // Shift merge ranges
            shift_merge_ranges(&mut sheet.merges, 0, after + 1, 0, *count as i32);

            Ok(())
        }
        SheetOp::DeleteCol { col, count } => {
            if *count == 0 {
                return Ok(());
            }
            // Remove all cells in the deleted columns
            let keys: Vec<(u32, u32)> = sheet
                .cells
                .keys()
                .filter(|(_, c)| *c >= *col && *c < *col + *count)
                .cloned()
                .collect();
            for key in keys {
                sheet.cells.remove(&key);
            }

            // Shift cells to the left
            shift_cells_horizontal(&mut sheet.cells, *col + *count, *count, -(*count as i64));

            // Shift column widths (only columns RIGHT of the deleted span move left)
            let mut new_widths = BTreeMap::new();
            for (c, width) in &sheet.col_widths {
                if *c >= *col + *count {
                    new_widths.insert(c - count, *width);
                }
            }
            for (col, width) in new_widths {
                sheet.col_widths.insert(col, width);
            }
            for c in *col..(*col + *count) {
                sheet.col_widths.remove(&c);
            }

            // Shift merge ranges
            shift_merge_ranges(&mut sheet.merges, 0, *col, 0, -(*count as i32));

            Ok(())
        }
        SheetOp::Merge(range) => {
            validate_merge_range(range)?;

            // Check for overlapping merges
            if check_merge_overlap(&sheet.merges, range) {
                return Err(SheetOpError::MergeOverlap);
            }

            // Check that we're not merging an already merged range
            for existing in &sheet.merges {
                if existing.start_row == range.start_row
                    && existing.start_col == range.start_col
                    && existing.end_row == range.end_row
                    && existing.end_col == range.end_col
                {
                    return Ok(()); // Already merged, no-op
                }
            }

            sheet.merges.push(range.clone());
            Ok(())
        }
        SheetOp::Unmerge(range) => {
            // Find and remove the merge range
            let index = sheet.merges.iter().position(|m| {
                m.start_row == range.start_row
                    && m.start_col == range.start_col
                    && m.end_row == range.end_row
                    && m.end_col == range.end_col
            });

            if let Some(idx) = index {
                sheet.merges.remove(idx);
                Ok(())
            } else {
                Err(SheetOpError::NotMerged)
            }
        }
        SheetOp::SetStyle { range, style } => {
            // Apply style to all cells in the range
            for row in range.start_row..=range.end_row {
                for col in range.start_col..=range.end_col {
                    if let Some(cell) = sheet.cells.get_mut(&(row, col)) {
                        // Merge the new style with existing
                        if style.font_family.is_some() {
                            cell.style.font_family = style.font_family.clone();
                        }
                        if style.font_size.is_some() {
                            cell.style.font_size = style.font_size;
                        }
                        if style.bold.is_some() {
                            cell.style.bold = style.bold;
                        }
                        if style.italic.is_some() {
                            cell.style.italic = style.italic;
                        }
                        if style.underline.is_some() {
                            cell.style.underline = style.underline;
                        }
                        if style.strikethrough.is_some() {
                            cell.style.strikethrough = style.strikethrough;
                        }
                        if style.color.is_some() {
                            cell.style.color = style.color.clone();
                        }
                        if style.background_color.is_some() {
                            cell.style.background_color = style.background_color.clone();
                        }
                        if style.horizontal_align.is_some() {
                            cell.style.horizontal_align = style.horizontal_align.clone();
                        }
                        if style.vertical_align.is_some() {
                            cell.style.vertical_align = style.vertical_align.clone();
                        }
                        if style.border.is_some() {
                            cell.style.border = style.border.clone();
                        }
                        if style.number_format.is_some() {
                            cell.style.number_format = style.number_format.clone();
                        }
                    }
                }
            }
            Ok(())
        }
        SheetOp::Sort { range, keys } => apply_sort(sheet, range, keys),
        SheetOp::ApplyConditionalFormat { range, rule } => {
            apply_conditional_format(sheet, range, rule)?;
            Ok(())
        }
        SheetOp::Clear { range } => {
            // Remove all cells in the range
            let keys: Vec<(u32, u32)> = sheet
                .cells
                .keys()
                .filter(|(r, c)| {
                    r >= &range.start_row
                        && r <= &range.end_row
                        && c >= &range.start_col
                        && c <= &range.end_col
                })
                .cloned()
                .collect();
            for key in keys {
                sheet.cells.remove(&key);
            }
            Ok(())
        }
        SheetOp::Copy { from, to } => {
            // Copy cells from one range to another
            let (dest_row, dest_col) = *to;
            let mut copied_cells = Vec::new();

            for row in from.start_row..=from.end_row {
                for col in from.start_col..=from.end_col {
                    if let Some(cell) = sheet.cells.get(&(row, col)) {
                        copied_cells.push((
                            (
                                dest_row + (row - from.start_row),
                                dest_col + (col - from.start_col),
                            ),
                            cell.clone(),
                        ));
                    }
                }
            }

            for ((r, c), cell) in copied_cells {
                sheet.cells.insert((r, c), cell);
            }

            Ok(())
        }
        SheetOp::Paste { at, data } => {
            let (start_row, start_col) = *at;
            for (row_offset, row) in data.iter().enumerate() {
                for (col_offset, cell) in row.iter().enumerate() {
                    sheet.cells.insert(
                        (start_row + row_offset as u32, start_col + col_offset as u32),
                        cell.clone(),
                    );
                }
            }
            Ok(())
        }
        SheetOp::SetColWidth { col, width } => {
            sheet.col_widths.insert(*col, *width);
            Ok(())
        }
        SheetOp::SetRowHeight { row, height } => {
            sheet.row_heights.insert(*row, *height);
            Ok(())
        }
        SheetOp::FreezePanes { row, col } => {
            sheet.frozen = Some((*row, *col));
            Ok(())
        }
        SheetOp::UnfreezePanes => {
            sheet.frozen = None;
            Ok(())
        }
        SheetOp::InsertCells { range, shift } => apply_insert_cells(sheet, range, *shift),
        SheetOp::DeleteCells { range, shift } => apply_delete_cells(sheet, range, *shift),
        SheetOp::SetAutoFilter { filter } => {
            if filter.range.start_row > filter.range.end_row
                || filter.range.start_col > filter.range.end_col
            {
                return Err(SheetOpError::InvalidRange {
                    start_row: filter.range.start_row,
                    start_col: filter.range.start_col,
                    end_row: filter.range.end_row,
                    end_col: filter.range.end_col,
                });
            }
            sheet.autofilter = Some(filter.clone());
            Ok(())
        }
        SheetOp::ClearAutoFilter => {
            sheet.autofilter = None;
            Ok(())
        }
        SheetOp::ApplyPivot { source, config, at } => {
            if source.start_row > source.end_row || source.start_col > source.end_col {
                return Err(SheetOpError::InvalidRange {
                    start_row: source.start_row,
                    start_col: source.start_col,
                    end_row: source.end_row,
                    end_col: source.end_col,
                });
            }
            // Read the source grid (row 0 = headers) from the sheet's current values.
            let mut data: Vec<Vec<CellValue>> = Vec::new();
            for row in source.start_row..=source.end_row {
                let mut row_vals =
                    Vec::with_capacity((source.end_col - source.start_col + 1) as usize);
                for col in source.start_col..=source.end_col {
                    row_vals.push(
                        sheet
                            .cells
                            .get(&(row, col))
                            .map(|c| c.value.clone())
                            .unwrap_or(CellValue::Empty),
                    );
                }
                data.push(row_vals);
            }
            if data.len() < 2 {
                return Err(SheetOpError::InvalidSort {
                    reason: "pivot source has a header row but no data rows".to_string(),
                });
            }
            let result = create_pivot(config, &data);
            write_pivot_grid(sheet, *at, &result, config);
            Ok(())
        }
        SheetOp::RenameSheet { .. } => {
            // Cannot rename from SheetOp context (needs Workbook)
            Err(SheetOpError::InvalidMerge {
                reason: "RenameSheet must be applied to Workbook".to_string(),
            })
        }
        SheetOp::AddSheet { .. } => {
            // Cannot add sheet from SheetOp context (needs Workbook)
            Err(SheetOpError::InvalidMerge {
                reason: "AddSheet must be applied to Workbook".to_string(),
            })
        }
        SheetOp::RemoveSheet { .. } => {
            // Cannot remove sheet from SheetOp context (needs Workbook)
            Err(SheetOpError::InvalidMerge {
                reason: "RemoveSheet must be applied to Workbook".to_string(),
            })
        }
        SheetOp::SetSheetVisibility { .. } => {
            // Cannot set visibility from SheetOp context (needs Workbook)
            Err(SheetOpError::InvalidMerge {
                reason: "SetSheetVisibility must be applied to Workbook".to_string(),
            })
        }
        SheetOp::SetPageSetup { print } => {
            sheet.print = Some(*print);
            Ok(())
        }
        SheetOp::SetValidation { rule } => {
            // Same type over the same range = a re-author, not a duplicate.
            sheet
                .validations
                .retain(|r| r.range != rule.range || r.validation_type != rule.validation_type);
            sheet.validations.push(rule.clone());
            Ok(())
        }
        SheetOp::ClearValidations { range } => {
            sheet.validations.retain(|r| !r.range.overlaps(range));
            Ok(())
        }
        SheetOp::SetTable { table } => {
            if table.range.start_row > table.range.end_row
                || table.range.start_col > table.range.end_col
            {
                return Err(SheetOpError::InvalidRange {
                    start_row: table.range.start_row,
                    start_col: table.range.start_col,
                    end_row: table.range.end_row,
                    end_col: table.range.end_col,
                });
            }
            // Same id or same range = a re-author, not a duplicate (the
            // validation rules' rule); a name collision is refused, never renamed.
            if sheet
                .tables
                .iter()
                .any(|t| t.id != table.id && t.name == table.name)
            {
                return Err(SheetOpError::InvalidSort {
                    reason: format!("a table named {} already exists", table.name),
                });
            }
            let replaced = sheet
                .tables
                .iter()
                .find(|t| t.id == table.id || t.range == table.range)
                .cloned();
            sheet
                .tables
                .retain(|t| t.id != table.id && t.range != table.range);
            sheet.tables.push(table.clone());
            // Un-paint what the replaced table imposed, then paint the new look.
            if let Some(old) = replaced {
                crate::table::clear_table_style(sheet, &old);
            }
            crate::table::apply_table_style(sheet, table);
            Ok(())
        }
        SheetOp::RemoveTable { id } => {
            let Some(pos) = sheet.tables.iter().position(|t| &t.id == id) else {
                return Err(SheetOpError::InvalidSort {
                    reason: format!("no table with id {id} on this sheet"),
                });
            };
            let table = sheet.tables.remove(pos);
            crate::table::clear_table_style(sheet, &table);
            Ok(())
        }
    }
}

/// Representation of the region(s) touched by a SheetOp.
/// For most ops this is a single Range2d, but Copy touches both source and destination.
#[derive(Debug, Clone)]
enum OpTouchedRegion {
    /// Operation touches a single cell
    SingleCell(u32, u32),
    /// Operation touches a range of cells
    Range(Range2d),
    /// Operation touches both a source range and a destination position (for Copy)
    Copy { from: Range2d, to: (u32, u32) },
    /// Structural operation (InsertRow, DeleteRow, InsertCol, DeleteCol, Merge, Unmerge)
    /// These modify the structure but for F-146 minimal enforcement we allow them through
    /// as they don't write cell VALUES directly
    Structural,
    /// A pivot writes a computed grid at `at` — its extent depends on the sheet's
    /// source data, so the destination range is computed on demand.
    Pivot {
        source: Range2d,
        config: crate::pivot::PivotTableConfig,
        at: (u32, u32),
    },
}

/// Compute the region of cells that a SheetOp would touch.
/// Returns None for operations that don't touch cells (like FreezePanes, SetColWidth, etc.)
fn op_touched_region(op: &SheetOp) -> Option<OpTouchedRegion> {
    match op {
        SheetOp::SetCell { row, col, .. } => Some(OpTouchedRegion::SingleCell(*row, *col)),
        SheetOp::InsertRow { .. } => Some(OpTouchedRegion::Structural),
        SheetOp::DeleteRow { .. } => Some(OpTouchedRegion::Structural),
        SheetOp::InsertCol { .. } => Some(OpTouchedRegion::Structural),
        SheetOp::DeleteCol { .. } => Some(OpTouchedRegion::Structural),
        SheetOp::Merge(_range) => Some(OpTouchedRegion::Structural),
        SheetOp::Unmerge(_range) => Some(OpTouchedRegion::Structural),
        SheetOp::SetStyle { range, .. } => Some(OpTouchedRegion::Range(range.clone())),
        SheetOp::Sort { range, .. } => Some(OpTouchedRegion::Range(range.clone())),
        SheetOp::ApplyConditionalFormat { range, .. } => {
            Some(OpTouchedRegion::Range(range.clone()))
        }
        SheetOp::Clear { range } => Some(OpTouchedRegion::Range(range.clone())),
        SheetOp::Copy { from, to } => Some(OpTouchedRegion::Copy {
            from: from.clone(),
            to: *to,
        }),
        SheetOp::Paste { at, data } => {
            // Calculate the range covered by the paste operation
            let rows = data.len() as u32;
            let cols = data.first().map(|row| row.len() as u32).unwrap_or(0);
            if rows == 0 || cols == 0 {
                None
            } else {
                Some(OpTouchedRegion::Range(Range2d::new(
                    at.0,
                    at.1,
                    at.0 + rows - 1,
                    at.1 + cols - 1,
                )))
            }
        }
        // These operations don't modify cell values, so they don't need protection checks
        SheetOp::SetColWidth { .. } => None,
        SheetOp::SetRowHeight { .. } => None,
        SheetOp::FreezePanes { .. } => None,
        SheetOp::UnfreezePanes => None,
        SheetOp::RenameSheet { .. } => None,
        SheetOp::AddSheet { .. } => None,
        SheetOp::RemoveSheet { .. } => None,
        SheetOp::SetSheetVisibility { .. } => None,
        SheetOp::SetPageSetup { .. } => None,
        SheetOp::InsertCells { range, .. } => Some(OpTouchedRegion::Range(range.clone())),
        SheetOp::DeleteCells { range, .. } => Some(OpTouchedRegion::Range(range.clone())),
        SheetOp::SetAutoFilter { .. } => None,
        SheetOp::ClearAutoFilter => None,
        SheetOp::SetValidation { .. } => None,
        SheetOp::ClearValidations { .. } => None,
        SheetOp::SetTable { table, .. } => Some(OpTouchedRegion::Range(table.range.clone())),
        // RemoveTable un-paints styles; its extent lives in the sheet's table
        // list (not in the op), so like the validation verbs it takes no
        // protection check here — the sheet is reachable only at apply time.
        SheetOp::RemoveTable { .. } => None,
        SheetOp::ApplyPivot { source, config, at } => Some(OpTouchedRegion::Pivot {
            source: source.clone(),
            config: config.clone(),
            at: *at,
        }),
    }
}

/// Check if an operation is allowed given sheet protection and edit ranges.
/// Returns true if protection is disabled or if all touched cells are allowed.
fn is_op_allowed(sheet: &Sheet, edit_ranges: &[EditRange], region: &OpTouchedRegion) -> bool {
    // If protection is disabled, everything is allowed
    if !sheet.protection.enabled {
        return true;
    }

    // If there are no edit ranges, everything is blocked when protection is enabled
    if edit_ranges.is_empty() {
        return false;
    }

    match region {
        OpTouchedRegion::SingleCell(row, col) => {
            // Use the existing is_edit_allowed function
            super::model::is_edit_allowed(&sheet.protection, edit_ranges, (*row, *col))
        }
        OpTouchedRegion::Range(range) => {
            // Use the existing range_is_fully_allowed function
            super::model::range_is_fully_allowed(&sheet.protection, edit_ranges, range)
        }
        OpTouchedRegion::Copy { from, to } => {
            // Both source and destination must be allowed
            // Check source range
            let source_range = from;
            if !super::model::range_is_fully_allowed(&sheet.protection, edit_ranges, source_range) {
                return false;
            }
            // Check destination - we need to calculate the destination range
            let dest_rows = source_range.end_row - source_range.start_row + 1;
            let dest_cols = source_range.end_col - source_range.start_col + 1;
            let dest_range = Range2d::new(to.0, to.1, to.0 + dest_rows - 1, to.1 + dest_cols - 1);
            super::model::range_is_fully_allowed(&sheet.protection, edit_ranges, &dest_range)
        }
        OpTouchedRegion::Structural => {
            // For F-146 minimal enforcement: allow structural ops through
            // They modify structure but don't write cell VALUES directly
            // This is the "minimal honest slice" decision documented in the task
            true
        }
        OpTouchedRegion::Pivot { source, config, at } => {
            // The pivot destination depends on the source data — compute its extent.
            let dest = pivot_destination_range(sheet, source, config, at.0, at.1);
            super::model::range_is_fully_allowed(&sheet.protection, edit_ranges, &dest)
        }
    }
}

/// Like is_op_allowed but with user/group exemptions (F-146).
fn is_op_allowed_for_user(
    sheet: &Sheet,
    edit_ranges: &[EditRange],
    region: &OpTouchedRegion,
    user: Option<&str>,
    groups: &[&str],
) -> bool {
    if !sheet.protection.enabled {
        return true;
    }
    // Exempt user bypasses all restrictions
    if sheet.protection.is_exempt_for(user, groups) {
        return true;
    }
    if edit_ranges.is_empty() {
        return false;
    }
    match region {
        OpTouchedRegion::SingleCell(row, col) => super::model::is_edit_allowed_for_user(
            &sheet.protection,
            edit_ranges,
            (*row, *col),
            user,
            groups,
        ),
        OpTouchedRegion::Range(range) => super::model::range_is_fully_allowed_for_user(
            &sheet.protection,
            edit_ranges,
            range,
            user,
            groups,
        ),
        OpTouchedRegion::Copy { from, to } => {
            let source_range = from;
            if !super::model::range_is_fully_allowed_for_user(
                &sheet.protection,
                edit_ranges,
                source_range,
                user,
                groups,
            ) {
                return false;
            }
            let dest_rows = source_range.end_row - source_range.start_row + 1;
            let dest_cols = source_range.end_col - source_range.start_col + 1;
            let dest_range = Range2d::new(to.0, to.1, to.0 + dest_rows - 1, to.1 + dest_cols - 1);
            super::model::range_is_fully_allowed_for_user(
                &sheet.protection,
                edit_ranges,
                &dest_range,
                user,
                groups,
            )
        }
        OpTouchedRegion::Structural => true,
        OpTouchedRegion::Pivot { source, config, at } => {
            let dest = pivot_destination_range(sheet, source, config, at.0, at.1);
            super::model::range_is_fully_allowed_for_user(
                &sheet.protection,
                edit_ranges,
                &dest,
                user,
                groups,
            )
        }
    }
}

/// Apply a SheetOp to a Sheet with protection enforcement.
///
/// This function checks if the operation is allowed based on:
/// - The sheet's protection settings
/// - The workbook's edit ranges
///
/// If protection is disabled or the operation touches only allowed cells,
/// it delegates to `apply_to_sheet`. Otherwise, returns a Protected error.
///
/// # Arguments
/// * `sheet` - The sheet to apply the operation to
/// * `workbook_edit_ranges` - The edit ranges from the containing workbook
/// * `op` - The operation to apply
///
/// # Returns
/// * `Ok(())` if the operation was applied successfully
/// * `Err(SheetOpError::Protected)` if the operation would modify protected cells
// F-146
pub fn apply_to_sheet_protected(
    sheet: &mut Sheet,
    workbook_edit_ranges: &[EditRange],
    op: &SheetOp,
) -> SheetOpResult<()> {
    // Compute the region touched by this operation
    if let Some(region) = op_touched_region(op) {
        // Check if the operation is allowed
        if !is_op_allowed(sheet, workbook_edit_ranges, &region) {
            return Err(SheetOpError::Protected);
        }
    }

    // Operation is allowed, delegate to the original apply_to_sheet
    apply_to_sheet(sheet, op)
}

/// Apply a SheetOp to a Sheet with user-aware protection enforcement (F-146).
/// Like apply_to_sheet_protected but uses is_edit_allowed_for_user so exempt
/// users/groups bypass edit-range restrictions.
pub fn apply_to_sheet_protected_for_user(
    sheet: &mut Sheet,
    workbook_edit_ranges: &[EditRange],
    op: &SheetOp,
    user: Option<&str>,
    groups: &[&str],
) -> SheetOpResult<()> {
    if let Some(region) = op_touched_region(op)
        && !is_op_allowed_for_user(sheet, workbook_edit_ranges, &region, user, groups)
    {
        return Err(SheetOpError::Protected);
    }
    apply_to_sheet(sheet, op)
}

/// Apply a SheetOp to a Workbook with protection enforcement.
/// This applies protection checks using the sheet's protection and the workbook's edit ranges.
/// // F-146
pub fn apply_to_workbook_protected(
    wb: &mut Workbook,
    sheet_name: Option<&str>,
    op: &SheetOp,
) -> SheetOpResult<()> {
    // Find the target sheet - use active sheet if not specified
    // First, determine the sheet name without borrowing wb mutably
    let target_sheet_name = if let Some(name) = sheet_name {
        name.to_string()
    } else {
        wb.sheets
            .get(wb.active_sheet)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Sheet1".to_string())
    };

    let sheet = wb
        .sheets
        .iter_mut()
        .find(|s| s.name == target_sheet_name)
        .ok_or(SheetOpError::SheetNotFound {
            name: target_sheet_name,
        })?;

    apply_to_sheet_protected(sheet, &wb.edit_ranges, op)
}

/// Apply a SheetOp to a Workbook with user-aware protection enforcement (F-146).
pub fn apply_to_workbook_protected_for_user(
    wb: &mut Workbook,
    sheet_name: Option<&str>,
    op: &SheetOp,
    user: Option<&str>,
    groups: &[&str],
) -> SheetOpResult<()> {
    let target_sheet_name = if let Some(name) = sheet_name {
        name.to_string()
    } else {
        wb.sheets
            .get(wb.active_sheet)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Sheet1".to_string())
    };
    let sheet = wb
        .sheets
        .iter_mut()
        .find(|s| s.name == target_sheet_name)
        .ok_or(SheetOpError::SheetNotFound {
            name: target_sheet_name,
        })?;
    apply_to_sheet_protected_for_user(sheet, &wb.edit_ranges, op, user, groups)
}

/// Apply a SheetOp to a Workbook.
/// This applies the operation to the active sheet by default,
/// or to a specific sheet if the operation targets one.
pub fn apply_to_workbook(wb: &mut Workbook, op: &SheetOp) -> SheetOpResult {
    match op {
        SheetOp::RenameSheet { old_name, new_name } => {
            // Check if new name already exists
            if wb.sheets.iter().any(|s| s.name == *new_name) {
                return Err(SheetOpError::DuplicateSheetName {
                    name: new_name.clone(),
                });
            }

            if let Some(sheet) = wb.sheets.iter_mut().find(|s| s.name == *old_name) {
                sheet.name = new_name.clone();
                // Excel semantics: a rename rewrites every formula that references
                // the old name, so other sheets' refs stay intact (=Sheet1!A1 →
                // =Budget!A1) instead of dangling on a sheet that no longer exists.
                rewrite_sheet_refs(wb, old_name, new_name);
                wb.revision += 1;
                Ok(())
            } else {
                Err(SheetOpError::SheetNotFound {
                    name: old_name.clone(),
                })
            }
        }
        SheetOp::AddSheet { name } => {
            // Check if name already exists
            if wb.sheets.iter().any(|s| s.name == *name) {
                return Err(SheetOpError::DuplicateSheetName { name: name.clone() });
            }

            wb.add_sheet(Sheet::new(name.clone()));
            wb.revision += 1;
            Ok(())
        }
        SheetOp::RemoveSheet { name } => {
            if wb.sheets.len() <= 1 {
                return Err(SheetOpError::CannotDeleteOnlySheet);
            }

            let index = wb.sheets.iter().position(|s| s.name == *name);
            if let Some(idx) = index {
                wb.remove_sheet(idx);
                wb.revision += 1;
                Ok(())
            } else {
                Err(SheetOpError::SheetNotFound { name: name.clone() })
            }
        }
        SheetOp::SetSheetVisibility { name, visible } => {
            if let Some(sheet) = wb.sheets.iter_mut().find(|s| s.name == *name) {
                sheet.visible = *visible;
                wb.revision += 1;
                Ok(())
            } else {
                Err(SheetOpError::SheetNotFound { name: name.clone() })
            }
        }
        _ => {
            // Apply to active sheet
            if let Some(sheet) = wb.sheets.get_mut(wb.active_sheet) {
                apply_to_sheet(sheet, op)?;
                wb.revision += 1;
                Ok(())
            } else if !wb.sheets.is_empty() {
                // Fallback to first sheet
                apply_to_sheet(&mut wb.sheets[0], op)?;
                wb.revision += 1;
                Ok(())
            } else {
                Err(SheetOpError::SheetIndexOutOfRange {
                    index: wb.active_sheet,
                    max: 0,
                })
            }
        }
    }
}

/// Rewrite every formula reference from `old` to `new` across the workbook's
/// cells (`=Sheet1!A1` → `=Budget!A1`, `'Old Name'!A1:B2` → `'New Name'!A1:B2`).
/// Best-effort, like Excel: the bare form only fires when `old` is a whole
/// token (it must be followed by `!` and preceded by nothing that extends a
/// longer name), so renaming `Sheet1` never touches `Sheet10!`, and a quoted
/// reference is matched exactly. A rewritten cell is re-parsed so its stored
/// formula AST carries the new name too.
fn rewrite_sheet_refs(wb: &mut Workbook, old: &str, new: &str) {
    let quoted_old = format!("'{old}'!");
    let bare_old = format!("{old}!");
    let ref_new = if new.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && new.chars().all(|c| c.is_alphanumeric() || c == '_')
    {
        format!("{new}!")
    } else {
        format!("'{new}'!")
    };
    for sheet in &mut wb.sheets {
        let keys: Vec<(u32, u32)> = sheet.cells.keys().copied().collect();
        for key in keys {
            let Some(cell) = sheet.cells.get_mut(&key) else {
                continue;
            };
            if !cell.raw.contains(old) {
                continue;
            }
            let raw = cell.raw.clone();
            let mut out = String::with_capacity(raw.len());
            let mut prev: Option<char> = None;
            let mut i = 0usize;
            let mut changed = false;
            while i < raw.len() {
                if raw[i..].starts_with(&quoted_old) {
                    // A simple new name loses the quotes, exactly like Excel.
                    out.push_str(&ref_new);
                    i += quoted_old.len();
                    changed = true;
                    prev = Some('!');
                    continue;
                }
                let prev_extendable = match prev {
                    Some(c) => c.is_alphanumeric() || c == '_' || c == '\'',
                    None => false,
                };
                if raw[i..].starts_with(&bare_old) && !prev_extendable {
                    out.push_str(&ref_new);
                    i += bare_old.len();
                    changed = true;
                    prev = Some('!');
                    continue;
                }
                let ch = raw[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                prev = Some(ch);
                i += ch.len_utf8();
            }
            if changed {
                let (value, formula) = parse_raw_value(&out);
                cell.raw = out;
                cell.value = value;
                cell.formula = formula;
            }
        }
    }
}

/// Invert a SheetOp to create the undo operation.
pub fn invert_sheetop(op: &SheetOp, _sheet: &Sheet) -> SheetOp {
    match op {
        SheetOp::SetCell { row, col, .. } => {
            // Inverse of SetCell is SetCell with the previous value
            // Since we don't have the previous value in the op, we return Clear
            SheetOp::Clear {
                range: Range2d::new(*row, *col, *row, *col),
            }
        }
        SheetOp::InsertRow { after, count } => {
            // Inverse of InsertRow is DeleteRow at the same position
            SheetOp::DeleteRow {
                row: after + 1,
                count: *count,
            }
        }
        SheetOp::DeleteRow { row, count } => {
            // Inverse of DeleteRow is InsertRow before the deleted rows
            SheetOp::InsertRow {
                after: row - 1,
                count: *count,
            }
        }
        SheetOp::InsertCol { after, count } => {
            // Inverse of InsertCol is DeleteCol at the same position
            SheetOp::DeleteCol {
                col: after + 1,
                count: *count,
            }
        }
        SheetOp::DeleteCol { col, count } => {
            // Inverse of DeleteCol is InsertCol before the deleted columns
            SheetOp::InsertCol {
                after: col - 1,
                count: *count,
            }
        }
        SheetOp::Merge(range) => {
            // Inverse of Merge is Unmerge
            SheetOp::Unmerge(range.clone())
        }
        SheetOp::Unmerge(range) => {
            // Inverse of Unmerge is Merge
            SheetOp::Merge(range.clone())
        }
        SheetOp::SetStyle { range, .. } => {
            // Inverse of SetStyle is SetStyle with a default (empty) style
            // This resets the style to default
            SheetOp::SetStyle {
                range: range.clone(),
                style: CellStyle::default(),
            }
        }
        SheetOp::Sort { range, keys } => {
            // Sort is its own inverse if we sort again with the same keys
            SheetOp::Sort {
                range: range.clone(),
                keys: keys.clone(),
            }
        }
        SheetOp::ApplyConditionalFormat { range, .. } => {
            // Inverse is to remove conditional format (would need a RemoveConditionalFormat op)
            // For now, we'll use Clear which removes the formatting
            SheetOp::Clear {
                range: range.clone(),
            }
        }
        SheetOp::Clear { range } => {
            // Inverse of Clear would be to restore the cleared cells
            // Since we don't have the old data, we can't fully invert this
            // For now, we return a no-op SetStyle
            SheetOp::SetStyle {
                range: range.clone(),
                style: CellStyle::default(),
            }
        }
        SheetOp::Copy { from, to } => {
            // Inverse of Copy is Clear
            let (dest_row, dest_col) = *to;
            SheetOp::Clear {
                range: Range2d::new(
                    dest_row,
                    dest_col,
                    dest_row + (from.end_row - from.start_row),
                    dest_col + (from.end_col - from.start_col),
                ),
            }
        }
        SheetOp::Paste { at, data } => {
            // Inverse of Paste is Clear
            let (start_row, start_col) = *at;
            let rows = data.len() as u32;
            let cols = data.first().map(|row| row.len() as u32).unwrap_or(0);
            SheetOp::Clear {
                range: Range2d::new(
                    start_row,
                    start_col,
                    start_row + rows - 1,
                    start_col + cols - 1,
                ),
            }
        }
        SheetOp::SetColWidth { col, .. } => {
            // Inverse doesn't restore previous width, but we can't know it
            // Return a no-op
            SheetOp::SetColWidth {
                col: *col,
                width: 8.43f32, // Default column width
            }
        }
        SheetOp::SetRowHeight { row, .. } => {
            // Inverse doesn't restore previous height, but we can't know it
            SheetOp::SetRowHeight {
                row: *row,
                height: 15.0, // Default row height
            }
        }
        SheetOp::FreezePanes { .. } => {
            // Inverse of FreezePanes is UnfreezePanes
            SheetOp::UnfreezePanes
        }
        SheetOp::UnfreezePanes => {
            // Inverse of UnfreezePanes is to restore freeze (but we don't know the position)
            SheetOp::FreezePanes { row: 0, col: 0 }
        }
        SheetOp::RenameSheet { old_name, new_name } => {
            // Inverse is to rename back
            SheetOp::RenameSheet {
                old_name: new_name.clone(),
                new_name: old_name.clone(),
            }
        }
        SheetOp::AddSheet { name } => {
            // Inverse is to remove the sheet
            SheetOp::RemoveSheet { name: name.clone() }
        }
        SheetOp::RemoveSheet { name } => {
            // Inverse is to add the sheet back (but we don't have the data)
            // This is a limitation - we'd need to store the sheet data
            SheetOp::AddSheet { name: name.clone() }
        }
        SheetOp::SetSheetVisibility { name, visible } => {
            // Inverse is to toggle visibility back
            SheetOp::SetSheetVisibility {
                name: name.clone(),
                visible: !*visible,
            }
        }
        SheetOp::SetPageSetup { .. } => {
            // The inverse would restore the previous setup; the app's undo uses
            // serialized snapshots, so the engine keeps a best-effort default.
            SheetOp::SetPageSetup {
                print: SheetPrint::default(),
            }
        }
        SheetOp::InsertCells { range, shift } => {
            // Inverse: delete the same extent with the opposite shift — the gap
            // closes and the displaced content slides back exactly.
            SheetOp::DeleteCells {
                range: range.clone(),
                shift: shift.inverse(),
            }
        }
        SheetOp::DeleteCells { range, shift } => {
            // Inverse: re-insert the same extent with the opposite shift.
            SheetOp::InsertCells {
                range: range.clone(),
                shift: shift.inverse(),
            }
        }
        SheetOp::SetAutoFilter { .. } => SheetOp::ClearAutoFilter,
        SheetOp::ClearAutoFilter => {
            // The previous filter's range isn't recorded in the op; the
            // placeholder is over an empty range (byte-snapshot undo in the app
            // restores the real filter).
            SheetOp::SetAutoFilter {
                filter: super::model::AutoFilter {
                    range: Range2d::new(0, 0, 0, 0),
                    filters: BTreeMap::new(),
                },
            }
        }
        SheetOp::SetValidation { rule } => SheetOp::ClearValidations {
            range: rule.range.clone(),
        },
        SheetOp::ClearValidations { range } => {
            // The removed rules aren't recorded in the op; the placeholder rule
            // covers nothing the app relies on (byte-snapshot undo in the app
            // restores the real rules).
            SheetOp::SetValidation {
                rule: super::validation::DataValidation::whole_number(
                    range.clone(),
                    super::validation::ValidationOperator::Between,
                    "0",
                    Some("0"),
                ),
            }
        }
        SheetOp::SetTable { table } => SheetOp::RemoveTable {
            id: table.id.clone(),
        },
        SheetOp::RemoveTable { id } => {
            // The removed table isn't recorded in the op; the placeholder covers
            // nothing the app relies on (byte-snapshot undo in the app restores
            // the real table and its painted styling).
            SheetOp::SetTable {
                table: crate::table::WorksheetTable::new(
                    id.clone(),
                    id.clone(),
                    Range2d::new(0, 0, 0, 0),
                    false,
                ),
            }
        }
        SheetOp::ApplyPivot { source, config, at } => {
            // Inverse would need the source data to size the written grid; clear
            // the target cell (the app's byte-snapshot undo restores fully).
            let _ = (source, config);
            SheetOp::Clear {
                range: Range2d::new(at.0, at.1, at.0, at.1),
            }
        }
    }
}

/// Invert a SheetOp to create the undo operation, using Workbook context.
pub fn invert_sheetop_with_workbook(op: &SheetOp, wb: &Workbook) -> SheetOp {
    // For operations that affect the workbook structure, we can use the workbook context
    // to create better inverses, but for now we just use the sheet version
    invert_sheetop(op, wb.sheets.get(wb.active_sheet).unwrap_or(&wb.sheets[0]))
}

/// Helper function to shift merge ranges vertically or horizontally.
fn shift_merge_ranges(
    merges: &mut [MergeRange],
    shift_row: u32,
    shift_col: u32,
    _row_delta: u32,
    col_delta: i32,
) {
    for merge in merges.iter_mut() {
        if merge.start_row >= shift_row {
            merge.start_row = (merge.start_row as i32 + col_delta) as u32;
            merge.end_row = (merge.end_row as i32 + col_delta) as u32;
        }
        if merge.start_col >= shift_col {
            merge.start_col = (merge.start_col as i32 + col_delta) as u32;
            merge.end_col = (merge.end_col as i32 + col_delta) as u32;
        }
    }
}

/// Helper function to apply sorting to a sheet.
///
/// Sort operation rearranges entire rows within the range based on the values
/// in the specified key column(s). Rows are reordered as whole rows, preserving
/// the column structure within each row.
fn apply_sort(sheet: &mut Sheet, range: &Range2d, keys: &[SortKey]) -> SheetOpResult {
    if keys.is_empty() {
        return Err(SheetOpError::InvalidSort {
            reason: "no sort keys provided".to_string(),
        });
    }

    let num_cols = range.end_col - range.start_col + 1;
    if num_cols == 0 {
        return Ok(());
    }

    // Collect rows from the range. Each row is a map of column -> (cell, raw_value)
    struct SortRow {
        /// Column offset -> cell data for this row within the range
        cells: Vec<Option<Cell>>,
    }

    let mut rows: Vec<SortRow> = Vec::new();
    for r in range.start_row..=range.end_row {
        let mut row_cells: Vec<Option<Cell>> = Vec::new();
        for c in range.start_col..=range.end_col {
            row_cells.push(sheet.cells.remove(&(r, c)));
        }
        rows.push(SortRow { cells: row_cells });
    }

    // Sort rows based on key columns
    rows.sort_by(|a, b| {
        for key in keys {
            let key_col_offset = (key.col - range.start_col) as usize;
            let val_a = a
                .cells
                .get(key_col_offset)
                .and_then(|c| c.as_ref().map(|c| c.raw.as_str()))
                .unwrap_or("");
            let val_b = b
                .cells
                .get(key_col_offset)
                .and_then(|c| c.as_ref().map(|c| c.raw.as_str()))
                .unwrap_or("");

            let cmp = val_a.cmp(val_b);
            if cmp != std::cmp::Ordering::Equal {
                return match key.order {
                    SortOrder::Ascending => cmp,
                    SortOrder::Descending => cmp.reverse(),
                };
            }
        }
        // If all keys compare equal, preserve original order (stable sort)
        std::cmp::Ordering::Equal
    });

    // Write sorted rows back to the range
    for (dest_row_offset, row) in rows.iter().enumerate() {
        let dest_row = range.start_row + dest_row_offset as u32;
        for (col_offset, maybe_cell) in row.cells.iter().enumerate() {
            let dest_col = range.start_col + col_offset as u32;
            if let Some(cell) = maybe_cell {
                sheet.cells.insert((dest_row, dest_col), cell.clone());
            }
        }
    }

    Ok(())
}

/// Parse a raw string value into CellValue and optional formula.
fn parse_raw_value(raw: &str) -> (CellValue, Option<wo_formula::ast::Expr>) {
    // Try to parse as a number
    if let Ok(num) = raw.parse::<f64>() {
        return (CellValue::Num(num), None);
    }

    // Try to parse as boolean
    if raw.eq_ignore_ascii_case("true") {
        return (CellValue::Bool(true), None);
    }
    if raw.eq_ignore_ascii_case("false") {
        return (CellValue::Bool(false), None);
    }

    // Try to parse as formula
    if raw.starts_with('=')
        && let Ok(expr) = wo_formula::parse(&raw[1..])
    {
        // For now, we won't evaluate the formula
        return (CellValue::Text(raw.to_string()), Some(expr));
    }

    // Default to text
    (CellValue::Text(raw.to_string()), None)
}

// ============================================================================
// Tests for SS-2: SheetOp apply + invert
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Orientation, PaperSize, SheetMargins, SheetPrint};

    use crate::model::AutoFilter;
    use crate::model::SheetProtection;

    // Test 1: SetCell apply
    #[test]
    fn test_set_cell_apply() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::SetCell {
            row: 0,
            col: 0,
            raw: "Hello".to_string(),
        };

        apply_to_workbook(&mut wb, &op).unwrap();
        assert_eq!(wb.revision, 1);
        let cell = wb.sheets[0].get_cell(0, 0).unwrap();
        assert_eq!(cell.raw, "Hello");
    }

    // Test 2: SetCell invert
    #[test]
    fn test_set_cell_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::SetCell {
            row: 0,
            col: 0,
            raw: "Hello".to_string(),
        };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::Clear { .. });
    }

    // Test 3: InsertRow apply
    #[test]
    fn test_insert_row_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(1, 0, Cell::with_text("A2"));
        wb.add_sheet(sheet);

        let op = SheetOp::InsertRow { after: 0, count: 1 };

        apply_to_workbook(&mut wb, &op).unwrap();

        // A1 should still exist
        assert!(wb.sheets[0].get_cell(0, 0).is_some());
        // A2 should now be at row 2
        assert!(wb.sheets[0].get_cell(2, 0).is_some());
        assert_eq!(wb.sheets[0].get_cell(2, 0).unwrap().raw, "A2");
    }

    // Test 4: InsertRow invert
    #[test]
    fn test_insert_row_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::InsertRow { after: 0, count: 2 };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::DeleteRow { row: 1, count: 2 });
    }

    // Test 5: DeleteRow apply
    #[test]
    fn test_delete_row_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(1, 0, Cell::with_text("A2"));
        sheet.set_cell(2, 0, Cell::with_text("A3"));
        wb.add_sheet(sheet);

        let op = SheetOp::DeleteRow { row: 1, count: 1 };

        apply_to_workbook(&mut wb, &op).unwrap();

        // A1 should still exist at row 0
        assert!(wb.sheets[0].get_cell(0, 0).is_some());
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "A1");

        // A3 should now be at row 1 (shifted from row 2)
        assert!(wb.sheets[0].get_cell(1, 0).is_some());
        assert_eq!(wb.sheets[0].get_cell(1, 0).unwrap().raw, "A3");

        // Row 2 should now be empty
        assert!(wb.sheets[0].get_cell(2, 0).is_none());
    }

    // Test 6: DeleteRow invert
    #[test]
    fn test_delete_row_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::DeleteRow { row: 5, count: 3 };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::InsertRow { after: 4, count: 3 });
    }

    // Test 7: InsertCol apply
    #[test]
    fn test_insert_col_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(0, 1, Cell::with_text("B1"));
        wb.add_sheet(sheet);

        let op = SheetOp::InsertCol { after: 0, count: 1 };

        apply_to_workbook(&mut wb, &op).unwrap();

        // A1 should still be at col 0
        assert!(wb.sheets[0].get_cell(0, 0).is_some());
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "A1");

        // B1 should now be at col 2
        assert!(wb.sheets[0].get_cell(0, 2).is_some());
        assert_eq!(wb.sheets[0].get_cell(0, 2).unwrap().raw, "B1");
    }

    // Test 8: InsertCol invert
    #[test]
    fn test_insert_col_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::InsertCol { after: 2, count: 1 };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::DeleteCol { col: 3, count: 1 });
    }

    // Test 9: DeleteCol apply
    #[test]
    fn test_delete_col_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(0, 1, Cell::with_text("B1"));
        sheet.set_cell(0, 2, Cell::with_text("C1"));
        wb.add_sheet(sheet);

        let op = SheetOp::DeleteCol { col: 1, count: 1 };

        apply_to_workbook(&mut wb, &op).unwrap();

        // A1 should still exist at col 0
        assert!(wb.sheets[0].get_cell(0, 0).is_some());
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "A1");

        // C1 should now be at col 1 (shifted from col 2)
        assert!(wb.sheets[0].get_cell(0, 1).is_some());
        assert_eq!(wb.sheets[0].get_cell(0, 1).unwrap().raw, "C1");

        // Col 2 should now be empty
        assert!(wb.sheets[0].get_cell(0, 2).is_none());
    }

    // Test 10: DeleteCol invert
    #[test]
    fn test_delete_col_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::DeleteCol { col: 3, count: 2 };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::InsertCol { after: 2, count: 2 });
    }

    // Test 11: Merge apply
    #[test]
    fn test_merge_apply() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let merge_range = MergeRange::new(0, 0, 2, 2);
        let op = SheetOp::Merge(merge_range.clone());

        apply_to_workbook(&mut wb, &op).unwrap();

        assert_eq!(wb.sheets[0].merges.len(), 1);
        assert_eq!(wb.sheets[0].merges[0].start_row, 0);
        assert_eq!(wb.sheets[0].merges[0].start_col, 0);
        assert_eq!(wb.sheets[0].merges[0].end_row, 2);
        assert_eq!(wb.sheets[0].merges[0].end_col, 2);
    }

    // Test 12: Merge invert
    #[test]
    fn test_merge_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let merge_range = MergeRange::new(0, 0, 1, 1);
        let op = SheetOp::Merge(merge_range.clone());

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::Unmerge(range) if range.start_row == 0 && range.start_col == 0);
    }

    // Test 13: Unmerge apply
    #[test]
    fn test_unmerge_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.add_merge(MergeRange::new(0, 0, 2, 2));
        wb.add_sheet(sheet);

        let op = SheetOp::Unmerge(MergeRange::new(0, 0, 2, 2));

        apply_to_workbook(&mut wb, &op).unwrap();

        assert_eq!(wb.sheets[0].merges.len(), 0);
    }

    // Test 14: Unmerge invert
    #[test]
    fn test_unmerge_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let merge_range = MergeRange::new(0, 0, 1, 1);
        let op = SheetOp::Unmerge(merge_range.clone());

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::Merge(range) if range.start_row == 0 && range.start_col == 0);
    }

    // Test 15: SetStyle apply
    #[test]
    fn test_set_style_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(1, 1, Cell::with_text("B2"));
        wb.add_sheet(sheet);

        let style = CellStyle {
            bold: Some(true),
            font_size: Some(14.0),
            ..Default::default()
        };

        let op = SheetOp::SetStyle {
            range: Range2d::new(0, 0, 1, 1),
            style,
        };

        apply_to_workbook(&mut wb, &op).unwrap();

        let cell = wb.sheets[0].get_cell(0, 0).unwrap();
        assert_eq!(cell.style.bold, Some(true));
        assert_eq!(cell.style.font_size, Some(14.0));

        let cell2 = wb.sheets[0].get_cell(1, 1).unwrap();
        assert_eq!(cell2.style.bold, Some(true));
    }

    // Test 16: SetStyle invert
    #[test]
    fn test_set_style_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let style = CellStyle {
            bold: Some(true),
            ..Default::default()
        };

        let op = SheetOp::SetStyle {
            range: Range2d::new(0, 0, 5, 5),
            style,
        };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(
            inverted,
            SheetOp::SetStyle {
                style: CellStyle { .. },
                ..
            }
        );
    }

    // Test 17: Clear apply
    #[test]
    fn test_clear_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(0, 1, Cell::with_text("B1"));
        wb.add_sheet(sheet);

        let op = SheetOp::Clear {
            range: Range2d::new(0, 0, 0, 1),
        };

        apply_to_workbook(&mut wb, &op).unwrap();

        assert!(wb.sheets[0].get_cell(0, 0).is_none());
        assert!(wb.sheets[0].get_cell(0, 1).is_none());
    }

    // Test 18: Clear invert
    #[test]
    fn test_clear_invert() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::Clear {
            range: Range2d::new(0, 0, 10, 10),
        };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        matches!(inverted, SheetOp::SetStyle { .. });
    }

    // Test 19: Copy apply
    #[test]
    fn test_copy_apply() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A1"));
        sheet.set_cell(0, 1, Cell::with_text("B1"));
        wb.add_sheet(sheet);

        let op = SheetOp::Copy {
            from: Range2d::new(0, 0, 0, 1),
            to: (5, 5),
        };

        apply_to_workbook(&mut wb, &op).unwrap();

        // Original should still exist
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "A1");

        // Copied cells should exist at new location
        assert_eq!(wb.sheets[0].get_cell(5, 5).unwrap().raw, "A1");
        assert_eq!(wb.sheets[0].get_cell(5, 6).unwrap().raw, "B1");
    }

    // Test 20: RenameSheet apply + invert round-trip
    #[test]
    fn test_rename_sheet_roundtrip() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("OldName"));

        let op = SheetOp::RenameSheet {
            old_name: "OldName".to_string(),
            new_name: "NewName".to_string(),
        };

        apply_to_workbook(&mut wb, &op).unwrap();
        assert_eq!(wb.sheets[0].name, "NewName");

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        if let SheetOp::RenameSheet { old_name, new_name } = inverted {
            apply_to_workbook(&mut wb, &SheetOp::RenameSheet { old_name, new_name }).unwrap();
            assert_eq!(wb.sheets[0].name, "OldName");
        } else {
            panic!("Expected RenameSheet inversion");
        }
    }

    // Test 21: Sort apply — single column, ascending
    #[test]
    fn test_sort_apply_single_column() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        // Set up 3 rows of data: C, A, B in column 0
        sheet.set_cell(0, 0, Cell::with_text("C"));
        sheet.set_cell(0, 1, Cell::with_text("x"));
        sheet.set_cell(1, 0, Cell::with_text("A"));
        sheet.set_cell(1, 1, Cell::with_text("y"));
        sheet.set_cell(2, 0, Cell::with_text("B"));
        sheet.set_cell(2, 1, Cell::with_text("z"));
        wb.add_sheet(sheet);

        let op = SheetOp::Sort {
            range: Range2d::new(0, 0, 2, 1),
            keys: vec![SortKey {
                col: 0,
                order: SortOrder::Ascending,
            }],
        };

        apply_to_workbook(&mut wb, &op).unwrap();

        // After ascending sort by col 0: A, B, C
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "A");
        assert_eq!(wb.sheets[0].get_cell(0, 1).unwrap().raw, "y");
        assert_eq!(wb.sheets[0].get_cell(1, 0).unwrap().raw, "B");
        assert_eq!(wb.sheets[0].get_cell(1, 1).unwrap().raw, "z");
        assert_eq!(wb.sheets[0].get_cell(2, 0).unwrap().raw, "C");
        assert_eq!(wb.sheets[0].get_cell(2, 1).unwrap().raw, "x");
    }

    // Test 22: Sort apply — descending order
    #[test]
    fn test_sort_apply_descending() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A"));
        sheet.set_cell(1, 0, Cell::with_text("C"));
        sheet.set_cell(2, 0, Cell::with_text("B"));
        wb.add_sheet(sheet);

        let op = SheetOp::Sort {
            range: Range2d::new(0, 0, 2, 0),
            keys: vec![SortKey {
                col: 0,
                order: SortOrder::Descending,
            }],
        };

        apply_to_workbook(&mut wb, &op).unwrap();

        // After descending sort by col 0: C, B, A
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "C");
        assert_eq!(wb.sheets[0].get_cell(1, 0).unwrap().raw, "B");
        assert_eq!(wb.sheets[0].get_cell(2, 0).unwrap().raw, "A");
    }

    // Test 23: Sort invert — returns Sort with same keys (structural self-inverse)
    #[test]
    fn test_sort_invert_returns_sort() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));

        let op = SheetOp::Sort {
            range: Range2d::new(0, 0, 100, 5),
            keys: vec![SortKey {
                col: 1,
                order: SortOrder::Ascending,
            }],
        };

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        match inverted {
            SheetOp::Sort { range, keys } => {
                assert_eq!(range, Range2d::new(0, 0, 100, 5));
                assert_eq!(keys.len(), 1);
                assert_eq!(keys[0].col, 1);
                assert_eq!(keys[0].order, SortOrder::Ascending);
            }
            _ => panic!("Expected Sort operation as inverse of Sort"),
        }
    }

    // Test 24: Sort self-inverse — applying sort, then its inverse (same sort) does not crash
    // and the data remains in sorted order. Sort's inverse is Sort with the same keys.
    #[test]
    fn test_sort_self_inverse() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        // Set up rows with unique values in col 0
        sheet.set_cell(0, 0, Cell::with_text("delta"));
        sheet.set_cell(0, 1, Cell::with_text("first"));
        sheet.set_cell(1, 0, Cell::with_text("alpha"));
        sheet.set_cell(1, 1, Cell::with_text("second"));
        sheet.set_cell(2, 0, Cell::with_text("gamma"));
        sheet.set_cell(2, 1, Cell::with_text("third"));
        sheet.set_cell(3, 0, Cell::with_text("beta"));
        sheet.set_cell(3, 1, Cell::with_text("fourth"));
        wb.add_sheet(sheet);

        let op = SheetOp::Sort {
            range: Range2d::new(0, 0, 3, 1),
            keys: vec![SortKey {
                col: 0,
                order: SortOrder::Ascending,
            }],
        };

        // Apply sort: rows become alpha, beta, delta, gamma
        apply_to_workbook(&mut wb, &op).unwrap();

        // Verify sorted order: alpha (row 1), beta (row 3), delta (row 0), gamma (row 2)
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "alpha");
        assert_eq!(wb.sheets[0].get_cell(1, 0).unwrap().raw, "beta");
        assert_eq!(wb.sheets[0].get_cell(2, 0).unwrap().raw, "delta");
        assert_eq!(wb.sheets[0].get_cell(3, 0).unwrap().raw, "gamma");
        // col1 values stay with their rows
        assert_eq!(wb.sheets[0].get_cell(0, 1).unwrap().raw, "second"); // alpha's pair
        assert_eq!(wb.sheets[0].get_cell(1, 1).unwrap().raw, "fourth"); // beta's pair
        assert_eq!(wb.sheets[0].get_cell(2, 1).unwrap().raw, "first"); // delta's pair
        assert_eq!(wb.sheets[0].get_cell(3, 1).unwrap().raw, "third"); // gamma's pair

        // Get the inverse of sort (should be Sort with same keys)
        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        match &inverted {
            SheetOp::Sort { range: _, keys } => {
                assert_eq!(keys.len(), 1);
                assert_eq!(keys[0].col, 0);
                assert_eq!(keys[0].order, SortOrder::Ascending);
            }
            _ => panic!("Expected Sort inverse"),
        }

        // Apply the inverse (sort ascending again) — should not crash
        // Since data is already sorted, second sort preserves the order
        apply_to_workbook(&mut wb, &inverted).unwrap();

        // Order must remain alpha, beta, delta, gamma (stable sort preserves)
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "alpha");
        assert_eq!(wb.sheets[0].get_cell(1, 0).unwrap().raw, "beta");
        assert_eq!(wb.sheets[0].get_cell(2, 0).unwrap().raw, "delta");
        assert_eq!(wb.sheets[0].get_cell(3, 0).unwrap().raw, "gamma");
        // col1 values: second, fourth, first, third
        assert_eq!(wb.sheets[0].get_cell(0, 1).unwrap().raw, "second");
        assert_eq!(wb.sheets[0].get_cell(1, 1).unwrap().raw, "fourth");
        assert_eq!(wb.sheets[0].get_cell(2, 1).unwrap().raw, "first");
        assert_eq!(wb.sheets[0].get_cell(3, 1).unwrap().raw, "third");
    }

    // Test 25: Sort with empty sort keys returns error
    #[test]
    fn test_sort_empty_keys_error() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A"));
        wb.add_sheet(sheet);

        let op = SheetOp::Sort {
            range: Range2d::new(0, 0, 0, 0),
            keys: vec![],
        };

        let result = apply_to_workbook(&mut wb, &op);
        assert!(result.is_err());
        match result {
            Err(SheetOpError::InvalidSort { .. }) => {} // expected
            _ => panic!("Expected InvalidSort error"),
        }
    }

    // Test 26: Sort preserves column structure within each row
    #[test]
    fn test_sort_preserves_column_structure() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        // Row 0: name=Zoe, age=25
        // Row 1: name=Alice, age=30
        // Row 2: name=Bob, age=20
        sheet.set_cell(0, 0, Cell::with_text("Zoe"));
        sheet.set_cell(0, 1, Cell::with_num(25.0));
        sheet.set_cell(1, 0, Cell::with_text("Alice"));
        sheet.set_cell(1, 1, Cell::with_num(30.0));
        sheet.set_cell(2, 0, Cell::with_text("Bob"));
        sheet.set_cell(2, 1, Cell::with_num(20.0));
        wb.add_sheet(sheet);

        // Sort by name ascending
        let op = SheetOp::Sort {
            range: Range2d::new(0, 0, 2, 1),
            keys: vec![SortKey {
                col: 0,
                order: SortOrder::Ascending,
            }],
        };

        apply_to_workbook(&mut wb, &op).unwrap();

        // After sort: Alice(30), Bob(20), Zoe(25)
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().raw, "Alice");
        assert_eq!(wb.sheets[0].get_cell(0, 1).unwrap().raw, "30");
        assert_eq!(wb.sheets[0].get_cell(1, 0).unwrap().raw, "Bob");
        assert_eq!(wb.sheets[0].get_cell(1, 1).unwrap().raw, "20");
        assert_eq!(wb.sheets[0].get_cell(2, 0).unwrap().raw, "Zoe");
        assert_eq!(wb.sheets[0].get_cell(2, 1).unwrap().raw, "25");

        // Column structure preserved: name at col 0, age at col 1
        // Age values: Alice=30, Bob=20, Zoe=25 (ages stay with their names)
        assert_eq!(
            wb.sheets[0].get_cell(0, 1).unwrap().value,
            CellValue::Num(30.0)
        );
    }

    // ========================================================================
    // F-146 Protection Enforcement Tests
    // ========================================================================

    // Test F-146(a): Protected sheet + SetCell on disallowed cell -> Err
    #[test]
    fn test_protected_set_cell_disallowed() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Try to set a cell outside the allowed range
        let op = SheetOp::SetCell {
            row: 10,
            col: 10,
            raw: "test".to_string(),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));
    }

    // Test F-146(b): Protected sheet + SetCell inside edit range -> Ok and cell changed
    #[test]
    fn test_protected_set_cell_allowed() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Set a cell inside the allowed range
        let op = SheetOp::SetCell {
            row: 2,
            col: 2,
            raw: "test value".to_string(),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_ok());

        // Verify the cell was actually set
        let cell = sheet.get_cell(2, 2).unwrap();
        assert_eq!(cell.raw, "test value");
    }

    // Test F-146(c): Protection disabled -> ops go through (identical to plain apply_to_sheet)
    #[test]
    fn test_protection_disabled_ops_through() {
        // F-146
        use super::super::model::{Sheet, SheetProtection};

        let mut sheet = Sheet::new("UnprotectedSheet");
        sheet.protection = SheetProtection::disabled();
        let edit_ranges = vec![]; // No edit ranges needed when protection is disabled

        // Try to set a cell anywhere
        let op = SheetOp::SetCell {
            row: 100,
            col: 100,
            raw: "test".to_string(),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_ok());

        // Verify the cell was set
        let cell = sheet.get_cell(100, 100).unwrap();
        assert_eq!(cell.raw, "test");
    }

    // Test F-146(d): Empty edit_ranges under protection -> any cell op errors
    #[test]
    fn test_protected_empty_edit_ranges() {
        // F-146
        use super::super::model::{Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![]; // Empty edit ranges

        // Try to set any cell
        let op = SheetOp::SetCell {
            row: 0,
            col: 0,
            raw: "test".to_string(),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));
    }

    // Test F-146(e): Copy where destination is outside but source inside -> errors
    #[test]
    fn test_protected_copy_dest_outside() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        // Set up some cells to copy
        sheet.set_cell(0, 0, super::super::model::Cell::with_text("data"));
        sheet.protection = SheetProtection::enabled();

        // Edit range includes source but not destination
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Copy from (0,0) to (10,10) where destination is outside allowed range
        let op = SheetOp::Copy {
            from: Range2d::new(0, 0, 0, 0),
            to: (10, 10),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));

        // Verify no cell was created at destination
        assert!(sheet.get_cell(10, 10).is_none());
    }

    // Test F-146: SetStyle on locked range should error
    #[test]
    fn test_protected_set_style_disallowed() {
        // F-146
        use super::super::model::{CellStyle, EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Try to set style on a range outside the allowed range
        let op = SheetOp::SetStyle {
            range: Range2d::new(10, 10, 15, 15),
            style: CellStyle::default(),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));
    }

    // Test F-146: Clear on locked range should error
    #[test]
    fn test_protected_clear_disallowed() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.set_cell(10, 10, super::super::model::Cell::with_text("to clear"));
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Try to clear a range outside the allowed range
        let op = SheetOp::Clear {
            range: Range2d::new(10, 10, 15, 15),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));

        // Verify cell still exists
        assert!(sheet.get_cell(10, 10).is_some());
    }

    // Test F-146: Copy where both source and destination are allowed should succeed
    #[test]
    fn test_protected_copy_both_allowed() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.set_cell(0, 0, super::super::model::Cell::with_text("data"));
        sheet.protection = SheetProtection::enabled();

        // Edit range allows both source and destination
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 10, 10))];

        // Copy from (0,0) to (5,5) where both are inside allowed range
        let op = SheetOp::Copy {
            from: Range2d::new(0, 0, 0, 0),
            to: (5, 5),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_ok());

        // Verify cell was copied
        let cell = sheet.get_cell(5, 5).unwrap();
        assert_eq!(cell.raw, "data");
    }

    // Test F-146: Structural ops (InsertRow) should be allowed through
    #[test]
    fn test_protected_insert_row_allowed() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.set_cell(0, 0, super::super::model::Cell::with_text("row0"));
        sheet.set_cell(1, 0, super::super::model::Cell::with_text("row1"));
        sheet.set_cell(2, 0, super::super::model::Cell::with_text("row2"));
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Insert a row after row 0 - this is a structural op and should be allowed
        let op = SheetOp::InsertRow { after: 0, count: 1 };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_ok());

        // Verify cells were shifted: row0 stays, row1 and row2 shift down to row2 and row3
        assert_eq!(sheet.get_cell(0, 0).unwrap().raw, "row0");
        assert!(sheet.get_cell(1, 0).is_none()); // Empty row inserted at position 1
        assert_eq!(sheet.get_cell(2, 0).unwrap().raw, "row1");
        assert_eq!(sheet.get_cell(3, 0).unwrap().raw, "row2");
    }

    // Test F-146: Merge/Unmerge should be allowed through (structural ops)
    #[test]
    fn test_protected_merge_allowed() {
        // F-146
        use super::super::model::{EditRange, MergeRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Merge is a structural op and should be allowed
        let op = SheetOp::Merge(MergeRange::new(0, 0, 2, 2));

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_ok());
        assert_eq!(sheet.merges.len(), 1);
    }

    // Test F-146: apply_to_workbook_protected works correctly
    #[test]
    fn test_apply_to_workbook_protected() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection, Workbook};

        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        wb.add_sheet(sheet);
        wb.edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // Try to set a cell outside the allowed range
        let op = SheetOp::SetCell {
            row: 10,
            col: 10,
            raw: "test".to_string(),
        };

        let result = apply_to_workbook_protected(&mut wb, None, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));
    }

    // Test F-146: Protection with locked_cells takes precedence
    #[test]
    fn test_protected_locked_cells_precedence() {
        // F-146
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        sheet.protection.locked_cells = Some(vec![Range2d::new(2, 2, 4, 4)]);

        // Edit range includes the locked area
        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 10, 10))];

        // Try to set a cell in the locked range (which is in edit range but locked)
        let op = SheetOp::SetCell {
            row: 3,
            col: 3,
            raw: "test".to_string(),
        };

        let result = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));
    }

    // Test F-146: user-aware protection — exempt user bypasses restrictions
    #[test]
    fn test_apply_to_sheet_protected_for_user_exempt() {
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        sheet.protection.add_exempt_user("alice");

        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // alice is exempt — can edit outside the allowed range
        let op = SheetOp::SetCell {
            row: 10,
            col: 10,
            raw: "test".to_string(),
        };
        let result =
            apply_to_sheet_protected_for_user(&mut sheet, &edit_ranges, &op, Some("alice"), &[]);
        assert!(result.is_ok(), "exempt user should bypass protection");
    }

    // Test F-146: user-aware protection — non-exempt user is blocked
    #[test]
    fn test_apply_to_sheet_protected_for_user_blocked() {
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        sheet.protection.add_exempt_user("alice");

        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // bob is NOT exempt — blocked from editing outside the allowed range
        let op = SheetOp::SetCell {
            row: 10,
            col: 10,
            raw: "test".to_string(),
        };
        let result =
            apply_to_sheet_protected_for_user(&mut sheet, &edit_ranges, &op, Some("bob"), &[]);
        assert!(result.is_err());
        assert!(matches!(result, Err(SheetOpError::Protected)));
    }

    // Test F-146: user-aware protection — exempt group bypasses restrictions
    #[test]
    fn test_apply_to_sheet_protected_for_user_exempt_group() {
        use super::super::model::{EditRange, Range2d, Sheet, SheetProtection};

        let mut sheet = Sheet::new("ProtectedSheet");
        sheet.protection = SheetProtection::enabled();
        sheet.protection.add_exempt_group("admins");

        let edit_ranges = vec![EditRange::new("Allowed", Range2d::new(0, 0, 5, 5))];

        // bob is in the "admins" group — exempt
        let op = SheetOp::SetCell {
            row: 10,
            col: 10,
            raw: "test".to_string(),
        };
        let result = apply_to_sheet_protected_for_user(
            &mut sheet,
            &edit_ranges,
            &op,
            Some("bob"),
            &["admins"],
        );
        assert!(result.is_ok(), "exempt group should bypass protection");
    }

    // Test F-146: user-aware protection — protection disabled allows all
    #[test]
    fn test_apply_to_sheet_protected_for_user_disabled() {
        use super::super::model::{EditRange, Sheet};

        let mut sheet = Sheet::new("Sheet");
        // protection disabled by default
        let edit_ranges: Vec<EditRange> = vec![];

        let op = SheetOp::SetCell {
            row: 10,
            col: 10,
            raw: "test".to_string(),
        };
        let result = apply_to_sheet_protected_for_user(&mut sheet, &edit_ranges, &op, None, &[]);
        assert!(result.is_ok(), "protection disabled should allow all");
    }

    // ── print/page-setup model (SheetPrint) ─────────────────────────────────

    #[test]
    fn test_set_page_setup_applies_to_active_sheet() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        assert!(
            wb.sheets[0].print.is_none(),
            "fresh sheet has no print setup"
        );

        let print = SheetPrint {
            paper: PaperSize::A4,
            orientation: Orientation::Landscape,
            margins: SheetMargins::narrow(),
        };
        apply_to_workbook(&mut wb, &SheetOp::SetPageSetup { print }).unwrap();
        assert_eq!(wb.sheets[0].print, Some(print));
        assert_eq!(wb.revision, 1, "the op bumps the revision like every op");

        // A second sheet keeps its own (unset) setup — per-sheet model.
        wb.add_sheet(Sheet::new("Sheet2"));
        assert!(wb.sheets[1].print.is_none());
    }

    #[test]
    fn test_sheet_print_model_helpers() {
        // ECMA-376 paper codes both ways.
        assert_eq!(PaperSize::A4.code(), 9);
        assert_eq!(PaperSize::from_code(9), Some(PaperSize::A4));
        assert_eq!(PaperSize::from_code(1), Some(PaperSize::Letter));
        assert_eq!(PaperSize::from_code(42), None);
        // Names and codes parse; junk does not.
        assert_eq!(PaperSize::parse("a4"), Some(PaperSize::A4));
        assert_eq!(PaperSize::parse("Letter"), Some(PaperSize::Letter));
        assert_eq!(PaperSize::parse("9"), Some(PaperSize::A4));
        assert_eq!(PaperSize::parse("jumbo"), None);
        // Orientation parse + flip + labels.
        assert_eq!(
            Orientation::parse("Landscape"),
            Some(Orientation::Landscape)
        );
        assert_eq!(Orientation::Portrait.flip(), Orientation::Landscape);
        assert_eq!(Orientation::Landscape.label(), "landscape");
        // Default = A4 portrait with Excel's Normal margins.
        let d = SheetPrint::default();
        assert_eq!(d.paper, PaperSize::A4);
        assert_eq!(d.orientation, Orientation::Portrait);
        assert_eq!(d.margins, SheetMargins::normal());
        // describe() follows the orientation: portrait 210×297, landscape 297×210.
        assert_eq!(d.describe(), "A4 portrait (210×297 mm)");
        let land = SheetPrint {
            orientation: Orientation::Landscape,
            ..SheetPrint::default()
        };
        assert_eq!(land.describe(), "A4 landscape (297×210 mm)");
        // serde round trip keeps the whole setup (the undo bytes are xlsx, but
        // the model itself must serde cleanly).
        let json = serde_json::to_string(&land).unwrap();
        assert_eq!(serde_json::from_str::<SheetPrint>(&json).unwrap(), land);
    }

    #[test]
    fn test_delete_row_col_at_origin_does_not_overflow_widths() {
        // the fixture shape: widths/heights set including column/row 0, delete at 0
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("a"));
        sheet.set_col_width(0, 84.0);
        sheet.set_col_width(3, 56.0);
        sheet.set_row_height(0, 24.0);
        wb.add_sheet(sheet);

        apply_to_workbook(&mut wb, &SheetOp::DeleteCol { col: 0, count: 1 })
            .expect("delete column 0 must not panic on the width shift");
        let s = &wb.sheets[0];
        assert!(
            !s.col_widths.contains_key(&0),
            "the deleted column's width is gone"
        );
        assert_eq!(s.col_widths.get(&2), Some(&56.0), "column 3 slid to 2");

        apply_to_workbook(&mut wb, &SheetOp::DeleteRow { row: 0, count: 1 })
            .expect("delete row 0 must not panic on the height shift");
        let s = &wb.sheets[0];
        assert!(
            !s.row_heights.contains_key(&0),
            "the deleted row's height is gone"
        );
    }

    // ── insert/delete cells (the shift-cells range ops) ──────────────────────

    #[test]
    fn test_insert_cells_down_displaces_the_selection() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("h"));
        sheet.set_cell(1, 0, Cell::with_text("a"));
        sheet.set_cell(2, 0, Cell::with_text("b"));
        sheet.set_cell(3, 0, Cell::with_num(4.0));
        wb.add_sheet(sheet);

        // insert 2 empty cells at A2:A3 — everything from A2 down slides down 2
        let op = SheetOp::InsertCells {
            range: Range2d::new(1, 0, 2, 0),
            shift: ShiftDirection::Down,
        };
        apply_to_workbook(&mut wb, &op).unwrap();
        let s = &wb.sheets[0];
        assert_eq!(s.get_cell(0, 0).unwrap().raw, "h");
        assert!(s.get_cell(1, 0).is_none(), "the inserted gap is empty");
        assert!(s.get_cell(2, 0).is_none(), "the inserted gap is empty");
        assert_eq!(s.get_cell(3, 0).unwrap().raw, "a");
        assert_eq!(s.get_cell(4, 0).unwrap().raw, "b");
        assert_eq!(s.get_cell(5, 0).unwrap().value, CellValue::Num(4.0));
        // a column OUTSIDE the range keeps its rows
        assert!(s.cells.keys().all(|(r, c)| *c == 0 || *r == 0));
    }

    #[test]
    fn test_insert_cells_right_scopes_to_the_rows() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("A"));
        sheet.set_cell(0, 1, Cell::with_text("B"));
        sheet.set_cell(0, 2, Cell::with_text("C"));
        sheet.set_cell(1, 0, Cell::with_text("x"));
        wb.add_sheet(sheet);

        let op = SheetOp::InsertCells {
            range: Range2d::new(0, 0, 0, 0),
            shift: ShiftDirection::Right,
        };
        apply_to_workbook(&mut wb, &op).unwrap();
        let s = &wb.sheets[0];
        assert!(s.get_cell(0, 0).is_none(), "gap at A1");
        assert_eq!(s.get_cell(0, 1).unwrap().raw, "A");
        assert_eq!(s.get_cell(0, 2).unwrap().raw, "B");
        assert_eq!(s.get_cell(0, 3).unwrap().raw, "C");
        // row 2 is untouched by a row-1 insert
        assert_eq!(s.get_cell(1, 0).unwrap().raw, "x");
    }

    #[test]
    fn test_delete_cells_up_closes_the_gap() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("a"));
        sheet.set_cell(1, 0, Cell::with_text("GONE"));
        sheet.set_cell(2, 0, Cell::with_text("b"));
        sheet.set_cell(3, 0, Cell::with_text("c"));
        wb.add_sheet(sheet);

        let op = SheetOp::DeleteCells {
            range: Range2d::new(1, 0, 1, 0),
            shift: ShiftDirection::Up,
        };
        apply_to_workbook(&mut wb, &op).unwrap();
        let s = &wb.sheets[0];
        assert_eq!(s.get_cell(0, 0).unwrap().raw, "a");
        assert_eq!(s.get_cell(1, 0).unwrap().raw, "b");
        assert_eq!(s.get_cell(2, 0).unwrap().raw, "c");
        assert!(s.get_cell(3, 0).is_none(), "the tail row emptied out");
    }

    #[test]
    fn test_insert_cells_inverts_exactly() {
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("a"));
        sheet.set_cell(1, 0, Cell::with_text("b"));
        let before = sheet.clone();

        let op = SheetOp::InsertCells {
            range: Range2d::new(0, 0, 0, 1),
            shift: ShiftDirection::Down,
        };
        apply_to_sheet(&mut sheet, &op).unwrap();
        assert_ne!(sheet, before);
        let inv = invert_sheetop(&op, &sheet);
        apply_to_sheet(&mut sheet, &inv).unwrap();
        assert_eq!(sheet, before, "insert + its inverse restores the sheet");
    }

    #[test]
    fn test_insert_cells_refuses_bad_direction_and_merges() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("a"));
        wb.add_sheet(sheet);

        // insert shifting Up is not a valid Excel move — refuse honestly
        let op = SheetOp::InsertCells {
            range: Range2d::new(0, 0, 0, 0),
            shift: ShiftDirection::Up,
        };
        assert!(apply_to_workbook(&mut wb, &op).is_err());

        // a merge intersecting the range refuses (Excel: "can't do that to a
        // merged cell")
        let mut wb2 = Workbook::new();
        let mut sheet2 = Sheet::new("Sheet1");
        sheet2.merges.push(MergeRange::new(0, 0, 1, 1));
        wb2.add_sheet(sheet2);
        let op2 = SheetOp::DeleteCells {
            range: Range2d::new(1, 1, 1, 1),
            shift: ShiftDirection::Up,
        };
        let err = apply_to_workbook(&mut wb2, &op2).unwrap_err();
        assert!(err.to_string().contains("merged cell"), "{err}");
    }

    #[test]
    fn test_delete_cells_is_blocked_by_protection() {
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("a"));
        sheet.protection = SheetProtection::enabled();
        let edit_ranges: Vec<EditRange> = vec![];
        let op = SheetOp::DeleteCells {
            range: Range2d::new(0, 0, 0, 0),
            shift: ShiftDirection::Up,
        };
        let res = apply_to_sheet_protected(&mut sheet, &edit_ranges, &op);
        assert!(matches!(res, Err(SheetOpError::Protected)));
    }

    // ── autofilter (Data → Filter) ───────────────────────────────────────────

    #[test]
    fn test_set_and_clear_autofilter_round_trip() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        let op = SheetOp::SetAutoFilter {
            filter: AutoFilter::over(Range2d::new(0, 0, 3, 2)),
        };
        apply_to_workbook(&mut wb, &op).unwrap();
        let af = wb.sheets[0].autofilter.as_ref().expect("filter installed");
        assert_eq!(af.range, Range2d::new(0, 0, 3, 2));
        apply_to_workbook(&mut wb, &SheetOp::ClearAutoFilter).unwrap();
        assert!(wb.sheets[0].autofilter.is_none());
        // the inverse of SetAutoFilter is ClearAutoFilter
        assert!(matches!(
            invert_sheetop(&op, &wb.sheets[0]),
            SheetOp::ClearAutoFilter
        ));
    }

    #[test]
    fn test_autofilter_row_passes_applies_column_criteria() {
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("Region"));
        sheet.set_cell(1, 0, Cell::with_text("East"));
        sheet.set_cell(2, 0, Cell::with_text("West"));
        sheet.set_cell(3, 0, Cell::with_text("East"));
        let mut af = AutoFilter::over(Range2d::new(0, 0, 3, 0));
        af.filters.insert(
            0,
            super::super::model::AutoFilterCriteria::Values {
                values: vec!["East".to_string()],
            },
        );
        assert!(!af.row_passes(&sheet, 0), "header row is data, not kept");
        assert!(af.row_passes(&sheet, 1));
        assert!(!af.row_passes(&sheet, 2));
        assert!(af.row_passes(&sheet, 3));
        // rows outside the range never pass
        assert!(!af.row_passes(&sheet, 9));
    }

    #[test]
    fn test_set_autofilter_refuses_an_inverted_range() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        let op = SheetOp::SetAutoFilter {
            filter: AutoFilter::over(Range2d::new(5, 0, 2, 2)),
        };
        assert!(apply_to_workbook(&mut wb, &op).is_err());
    }

    // ── data validation (SetValidation stores a real rule; validate_cell enforces it) ──

    #[test]
    fn test_set_validation_stores_the_rule_and_clear_validations_removes_it() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        let rule = crate::validation::DataValidation::whole_number(
            Range2d::new(0, 0, 4, 1),
            crate::validation::ValidationOperator::Between,
            "0",
            Some("100"),
        );
        let describe = rule.describe();
        assert_eq!(describe, "whole number between 0 and 100");
        apply_to_workbook(&mut wb, &SheetOp::SetValidation { rule }).unwrap();
        assert_eq!(
            wb.sheets[0].validations.len(),
            1,
            "the rule is in the model"
        );
        // Re-applying the same type over the same range replaces, not duplicates.
        apply_to_workbook(
            &mut wb,
            &SheetOp::SetValidation {
                rule: crate::validation::DataValidation::whole_number(
                    Range2d::new(0, 0, 4, 1),
                    crate::validation::ValidationOperator::Between,
                    "1",
                    Some("9"),
                ),
            },
        )
        .unwrap();
        assert_eq!(wb.sheets[0].validations.len(), 1);
        // A violating input is rejected BY THE MODEL'S OWN rules.
        let bad = Cell::with_num(150.0);
        assert!(
            !crate::validation::is_valid(Some(&bad), 2, 0, &wb.sheets[0].validations),
            "150 violates whole-number 1..9"
        );
        let good = Cell::with_num(5.0);
        assert!(crate::validation::is_valid(
            Some(&good),
            2,
            0,
            &wb.sheets[0].validations
        ));
        // Clear drops every rule overlapping the range.
        apply_to_workbook(
            &mut wb,
            &SheetOp::ClearValidations {
                range: Range2d::new(0, 0, 1, 0),
            },
        )
        .unwrap();
        assert!(wb.sheets[0].validations.is_empty());
    }

    #[test]
    fn test_set_validation_is_empty_serialization_stable() {
        // A sheet without rules must serialize exactly as before the field existed.
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        let plain = serde_json::to_string(&wb.sheets[0]).unwrap();
        assert!(!plain.contains("validations"), "{plain}");
        wb.sheets[0]
            .validations
            .push(crate::validation::DataValidation::list(
                Range2d::new(0, 0, 0, 0),
                "Yes,No",
            ));
        let with_rules = serde_json::to_string(&wb.sheets[0]).unwrap();
        assert!(with_rules.contains("validations"), "{with_rules}");
        assert!(!with_rules.contains("whole_number"), "{with_rules}");
        assert!(with_rules.contains("\"list\""), "{with_rules}");
    }

    // ── rename rewrites cross-sheet refs (Excel semantics) ────────────────────

    #[test]
    fn test_rename_sheet_rewrites_other_sheets_refs_and_keeps_them_evaluating() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        wb.add_sheet(Sheet::new("Sheet2"));
        wb.sheets[0].set_cell(0, 0, Cell::with_num(6.0));
        // Sheet2 references Sheet1 — bare and quoted and range forms.
        wb.sheets[1].set_cell(0, 0, Cell::with_text("=Sheet1!A1"));
        wb.sheets[1].set_cell(1, 0, Cell::with_text("='Sheet1'!A1"));
        wb.sheets[1].set_cell(2, 0, Cell::with_text("=SUM(Sheet1!A1:A2)"));
        wb.sheets[1].set_cell(3, 0, Cell::with_text("=Sheet10!A1"));
        wb.sheets[1].set_cell(4, 0, Cell::with_text("='MySheet1'!A1"));

        apply_to_workbook(
            &mut wb,
            &SheetOp::RenameSheet {
                old_name: "Sheet1".into(),
                new_name: "Budget".into(),
            },
        )
        .unwrap();
        assert_eq!(wb.sheets[0].name, "Budget");
        let raws: Vec<String> = (0..5)
            .map(|r| wb.sheets[1].cell_value_string(r, 0))
            .collect();
        assert_eq!(raws[0], "=Budget!A1", "bare ref rewritten");
        assert_eq!(raws[1], "=Budget!A1", "quoted ref rewritten");
        assert_eq!(raws[2], "=SUM(Budget!A1:A2)", "range ref rewritten");
        assert_eq!(raws[3], "=Sheet10!A1", "a longer name is NOT rewritten");
        assert_eq!(
            raws[4], "='MySheet1'!A1",
            "a quoted superstring is NOT rewritten"
        );
        // The rewritten cell's stored AST carries the new name, so the formula
        // still evaluates against the renamed sheet (the engine's sheet-aware
        // evaluator resolves `Budget!A1` through the model).
        let ectx = crate::formula_eval::WorkbookEvalContext::with_sheet(&wb, "Sheet2");
        let expr = crate::formula_eval::parse_reference_string("Budget!A1").unwrap();
        let v = crate::formula_eval::eval_with_context(&expr, &ectx).unwrap();
        assert_eq!(
            v,
            wo_formula::ast::CellValue::Num(6.0),
            "the rewritten ref still resolves"
        );
    }

    #[test]
    fn test_rename_to_a_spaced_name_requotes_the_refs() {
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Data"));
        wb.add_sheet(Sheet::new("Calc"));
        wb.sheets[1].set_cell(0, 0, Cell::with_text("=Data!A1"));
        apply_to_workbook(
            &mut wb,
            &SheetOp::RenameSheet {
                old_name: "Data".into(),
                new_name: "My Data".into(),
            },
        )
        .unwrap();
        assert_eq!(wb.sheets[1].cell_value_string(0, 0), "='My Data'!A1");
    }

    // ── pivot (ApplyPivot writes the computed grid) ──────────────────────────

    fn pivot_source_sheet() -> Sheet {
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("Region"));
        sheet.set_cell(0, 1, Cell::with_text("Sales"));
        sheet.set_cell(1, 0, Cell::with_text("East"));
        sheet.set_cell(1, 1, Cell::with_num(10.0));
        sheet.set_cell(2, 0, Cell::with_text("West"));
        sheet.set_cell(2, 1, Cell::with_num(20.0));
        sheet.set_cell(3, 0, Cell::with_text("East"));
        sheet.set_cell(3, 1, Cell::with_num(5.0));
        sheet
    }

    #[test]
    fn test_apply_pivot_writes_a_summarized_grid() {
        let mut wb = Workbook::new();
        wb.add_sheet(pivot_source_sheet());
        let op = SheetOp::ApplyPivot {
            source: Range2d::new(0, 0, 3, 1),
            config: crate::pivot::PivotTableConfig::new(
                vec![crate::pivot::PivotField::new("Region", 0)],
                vec![],
                vec![crate::pivot::PivotValueField::new(
                    crate::pivot::PivotField::new("Sales", 1),
                    crate::pivot::AggFunc::Sum,
                )],
            ),
            at: (10, 0),
        };
        apply_to_workbook(&mut wb, &op).unwrap();
        let s = &wb.sheets[0];
        // header + value label at the anchor
        assert_eq!(s.get_cell(10, 0).unwrap().raw, "Region");
        assert_eq!(s.get_cell(10, 1).unwrap().raw, "Sum of Sales");
        // one row per region, values aggregated
        assert_eq!(s.get_cell(11, 0).unwrap().raw, "East");
        assert_eq!(s.get_cell(11, 1).unwrap().value, CellValue::Num(15.0));
        assert_eq!(s.get_cell(12, 0).unwrap().raw, "West");
        assert_eq!(s.get_cell(12, 1).unwrap().value, CellValue::Num(20.0));
        // grand-total row closes the grid
        assert_eq!(s.get_cell(13, 0).unwrap().raw, "Grand Total");
        assert_eq!(s.get_cell(13, 1).unwrap().value, CellValue::Num(35.0));
    }

    #[test]
    fn test_apply_pivot_refuses_headerless_source() {
        let mut wb = Workbook::new();
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("only one row"));
        wb.add_sheet(sheet);
        let op = SheetOp::ApplyPivot {
            source: Range2d::new(0, 0, 0, 0),
            config: crate::pivot::PivotTableConfig::new(
                vec![crate::pivot::PivotField::new("A", 0)],
                vec![],
                vec![crate::pivot::PivotValueField::new(
                    crate::pivot::PivotField::new("A", 0),
                    crate::pivot::AggFunc::Sum,
                )],
            ),
            at: (5, 5),
        };
        let err = apply_to_workbook(&mut wb, &op).unwrap_err();
        assert!(err.to_string().contains("no data rows"), "{err}");
    }

    // ── worksheet tables (SetTable / RemoveTable — the object layer + its paint) ──

    fn table_test_sheet() -> Sheet {
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, Cell::with_text("Item"));
        sheet.set_cell(0, 1, Cell::with_text("Qty"));
        sheet.set_cell(1, 0, Cell::with_text("Pads"));
        sheet.set_cell(1, 1, Cell::with_num(4.0));
        sheet.set_cell(2, 0, Cell::with_text("Keys"));
        sheet.set_cell(2, 1, Cell::with_num(2.0));
        sheet
    }

    fn table_test_op() -> SheetOp {
        SheetOp::SetTable {
            table: crate::table::WorksheetTable::new(
                "table1",
                "Table1",
                Range2d::new(0, 0, 2, 1),
                true,
            ),
        }
    }

    #[test]
    fn test_set_table_records_the_object_and_paints_the_range() {
        let mut wb = Workbook::new();
        wb.add_sheet(table_test_sheet());
        apply_to_workbook(&mut wb, &table_test_op()).unwrap();

        // the object is in the model
        assert_eq!(wb.sheets[0].tables.len(), 1);
        let t = &wb.sheets[0].tables[0];
        assert_eq!(t.id, "table1");
        assert_eq!(t.name, "Table1");
        assert_eq!(t.range, Range2d::new(0, 0, 2, 1));
        assert!(t.header);

        // the look is in the CELLS (what every export format carries)
        let header = &wb.sheets[0].get_cell(0, 0).unwrap().style;
        assert_eq!(header.bold, Some(true));
        assert_eq!(
            header.background_color.as_deref(),
            Some(crate::table::HEADER_FILL)
        );
        // body banding: row 2 banded, row 1 plain
        assert_eq!(
            wb.sheets[0]
                .get_cell(2, 1)
                .unwrap()
                .style
                .background_color
                .as_deref(),
            Some(crate::table::BAND_FILL)
        );
        assert_eq!(
            wb.sheets[0].get_cell(1, 0).unwrap().style.background_color,
            None
        );
        // the data is untouched by the styling pass
        assert_eq!(
            wb.sheets[0].get_cell(1, 1).unwrap().value,
            CellValue::Num(4.0)
        );
    }

    #[test]
    fn test_set_table_inverts_to_remove_table_and_round_trips_the_state() {
        let mut wb = Workbook::new();
        wb.add_sheet(table_test_sheet());
        let op = table_test_op();
        apply_to_workbook(&mut wb, &op).unwrap();
        let styled = wb.clone();

        let inverted = invert_sheetop(&op, &wb.sheets[0]);
        assert_eq!(
            inverted,
            SheetOp::RemoveTable {
                id: "table1".to_string()
            }
        );
        apply_to_workbook(&mut wb, &inverted).unwrap();
        assert!(
            wb.sheets[0].tables.is_empty(),
            "the object is gone after the inverse"
        );
        assert_eq!(
            wb.sheets[0].get_cell(0, 0).unwrap().style.background_color,
            None,
            "the painted header fill is un-painted too"
        );
        assert_eq!(wb.sheets[0].get_cell(0, 0).unwrap().style.bold, None);
        // the DATA is untouched by the whole insert → invert cycle
        assert_eq!(
            wb.sheets[0].get_cell(1, 1).unwrap().value,
            CellValue::Num(4.0)
        );

        // re-applying the original op restores exactly the styled state (the
        // sheets, cell for cell and style for style — only the revision differs,
        // three engine writes = three revision ticks, the engine's own contract)
        apply_to_workbook(&mut wb, &op).unwrap();
        assert_eq!(
            wb.sheets, styled.sheets,
            "insert → invert → insert is the identity"
        );
        assert_eq!(wb.revision, 3);
    }

    #[test]
    fn test_set_table_reauthores_the_same_range_and_refuses_name_clashes() {
        let mut wb = Workbook::new();
        wb.add_sheet(table_test_sheet());
        apply_to_workbook(&mut wb, &table_test_op()).unwrap();

        // same range, different id/name/header-less: a re-author, not a duplicate
        let reauthored = SheetOp::SetTable {
            table: crate::table::WorksheetTable::new(
                "table9",
                "Table9",
                Range2d::new(0, 0, 2, 1),
                false,
            ),
        };
        apply_to_workbook(&mut wb, &reauthored).unwrap();
        assert_eq!(wb.sheets[0].tables.len(), 1, "re-author replaces");
        assert_eq!(wb.sheets[0].tables[0].name, "Table9");
        assert_eq!(
            wb.sheets[0].get_cell(0, 0).unwrap().style.background_color,
            None,
            "the replaced table's header paint is gone with it"
        );

        // a name that already belongs to ANOTHER range is refused
        let clash = SheetOp::SetTable {
            table: crate::table::WorksheetTable::new(
                "table10",
                "Table9",
                Range2d::new(5, 5, 6, 6),
                true,
            ),
        };
        let err = apply_to_workbook(&mut wb, &clash).unwrap_err();
        assert!(err.to_string().contains("already exists"), "{err}");
    }

    #[test]
    fn test_set_table_refuses_an_inverted_range() {
        let mut wb = Workbook::new();
        wb.add_sheet(table_test_sheet());
        let op = SheetOp::SetTable {
            table: crate::table::WorksheetTable::new("t", "T", Range2d::new(3, 0, 1, 1), true),
        };
        let err = apply_to_workbook(&mut wb, &op).unwrap_err();
        assert!(err.to_string().contains("invalid range"), "{err}");
        assert!(wb.sheets[0].tables.is_empty(), "nothing was recorded");
    }

    #[test]
    fn test_table_survives_the_workbook_serialize_load_round_trip() {
        // The workbook's own format is its serde form (the model derives
        // Serialize/Deserialize — the cell map's tuple keys are JSON-map-hostile,
        // so the round-trip sheet holds the table object, not a cell grid; the
        // painted CellStyle round-trip is its own model test).
        let mut wb = Workbook::new();
        wb.add_sheet(Sheet::new("Sheet1"));
        apply_to_workbook(&mut wb, &table_test_op()).unwrap();

        let json = serde_json::to_string(&wb).unwrap();
        assert!(json.contains("table1"), "the table is IN the bytes");
        let back: Workbook = serde_json::from_str(&json).unwrap();
        assert_eq!(back, wb, "the table object round-trips byte-stable");
        let t = &back.sheets[0].tables[0];
        assert_eq!(t.id, "table1");
        assert_eq!(t.name, "Table1");
        assert_eq!(t.range, Range2d::new(0, 0, 2, 1));
        assert!(t.header);

        // a tableless sheet keeps its bytes (the skip_serializing_if contract)
        let plain = Workbook::new();
        let plain_json = serde_json::to_string(&plain).unwrap();
        assert!(!plain_json.contains("tables"), "no tables → no table bytes");
        let plain_back: Workbook = serde_json::from_str(&plain_json).unwrap();
        assert!(plain_back.sheets.iter().all(|s| s.tables.is_empty()));
        assert_eq!(plain_json, serde_json::to_string(&plain_back).unwrap());
    }

    #[test]
    fn test_remove_table_refuses_an_unknown_id() {
        let mut wb = Workbook::new();
        wb.add_sheet(table_test_sheet());
        let op = SheetOp::RemoveTable { id: "nope".into() };
        let err = apply_to_workbook(&mut wb, &op).unwrap_err();
        assert!(err.to_string().contains("no table with id nope"), "{err}");
    }
}

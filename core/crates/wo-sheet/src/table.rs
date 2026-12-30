//! Worksheet tables — the worksheet-table object layer (Insert ▸ Table).
//!
//! A [`WorksheetTable`] is a NAMED range with a header row and banded body
//! styling. The identity lives in the model ([`crate::model::Sheet::tables`],
//! serde round-trips with the workbook), the LOOK lives in the cells: a table
//! paints a bold header row + alternating body bands into the [`CellStyle`] of
//! the cells it covers ([`apply_table_style`]) — the same `CellStyle` every
//! writer (xlsx, ods) already exports. That split is the degradation contract:
//! a format that cannot carry the table identity (this crate's writers ship no
//! `xl/tables/` part) still exports the data AND the styling, never a broken
//! file; a format that can (the workbook's own serde) round-trips the object.
//!
//! The engine verb is [`crate::model::SheetOp::SetTable`] (inverse
//! [`crate::model::SheetOp::RemoveTable`]); re-authoring a table over the same
//! range — or under the same id — replaces it, exactly like the validation
//! rules' re-author rule.

use serde::{Deserialize, Serialize};

use crate::model::{CellStyle, Range2d, Sheet};

/// The table header row's fill (the xlsx default table-style accent, lowercase
/// like every hex the app's palette holds).
pub const HEADER_FILL: &str = "#4472c4";
/// The table header row's text color (white on the accent fill).
pub const HEADER_INK: &str = "#ffffff";
/// The banded body's alternating fill (every other body row, starting with the
/// second body row — the first body row stays plain).
pub const BAND_FILL: &str = "#eef3fb";

/// A worksheet table: a named range with a header row and banded body styling.
///
/// Minimum honest shape — id (stable, the undo/removal handle), display name
/// (what a name box / structured refs would show), the [`Range2d`] extent, and
/// the header flag (false = the whole range is a plain banded body).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorksheetTable {
    /// Stable identity (the `RemoveTable` handle).
    pub id: String,
    /// Display name ("Table1"…), unique per sheet like a defined name.
    pub name: String,
    /// The table's extent, inclusive.
    pub range: Range2d,
    /// True = the range's first row is a header row (bold, accent fill, white
    /// ink) and banding starts on the second body row.
    pub header: bool,
}

impl WorksheetTable {
    /// Create a table over a range.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        range: Range2d,
        header: bool,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            range,
            header,
        }
    }

    /// The header row's index, when the table has a header row.
    pub fn header_row(&self) -> Option<u32> {
        self.header.then_some(self.range.start_row)
    }

    /// The first body row's index (the row after the header, or the range's top).
    pub fn body_start(&self) -> u32 {
        if self.header {
            self.range.start_row.saturating_add(1)
        } else {
            self.range.start_row
        }
    }

    /// The [`CellStyle`] the table imposes on absolute sheet row `row`, or
    /// `None` when the row is outside the table (or is a plain band-free row).
    /// Header: accent fill + white bold ink. Body: the alternating band fill on
    /// every other body row (1st body row plain, 2nd banded, …).
    pub fn style_for_row(&self, row: u32) -> Option<CellStyle> {
        if !self.range.contains(row, self.range.start_col) {
            return None;
        }
        if Some(row) == self.header_row() {
            return Some(CellStyle {
                bold: Some(true),
                color: Some(HEADER_INK.to_string()),
                background_color: Some(HEADER_FILL.to_string()),
                ..CellStyle::default()
            });
        }
        let band = (row.saturating_sub(self.body_start())) % 2 == 1;
        band.then(|| CellStyle {
            background_color: Some(BAND_FILL.to_string()),
            ..CellStyle::default()
        })
    }

    /// The next free display name for a list of tables ("Table1", "Table2", … —
    /// the first unused suffix, so names never collide).
    pub fn next_name(existing: &[WorksheetTable]) -> String {
        let mut n = existing.len() + 1;
        loop {
            let name = format!("Table{n}");
            if !existing.iter().any(|t| t.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// The next free id for a list of tables (same numbering as [`next_name`],
    /// namespaced so the handle can never collide with a user name).
    pub fn next_id(existing: &[WorksheetTable]) -> String {
        let mut n = existing.len() + 1;
        loop {
            let id = format!("table{n}");
            if !existing.iter().any(|t| t.id == id) {
                return id;
            }
            n += 1;
        }
    }
}

/// Paint a table's header/band styling into the sheet's cells (the merge
/// semantics of `SheetOp::SetStyle`: only cells the sheet already holds are
/// styled, and only the fields the table imposes move — a user's italic inside
/// the band stays).
pub fn apply_table_style(sheet: &mut Sheet, table: &WorksheetTable) {
    for row in table.range.start_row..=table.range.end_row {
        let Some(style) = table.style_for_row(row) else {
            continue;
        };
        for col in table.range.start_col..=table.range.end_col {
            if let Some(cell) = sheet.cells.get_mut(&(row, col)) {
                if style.bold.is_some() {
                    cell.style.bold = style.bold;
                }
                if style.color.is_some() {
                    cell.style.color = style.color.clone();
                }
                if style.background_color.is_some() {
                    cell.style.background_color = style.background_color.clone();
                }
            }
        }
    }
}

/// Drop a table's imposed styling from the sheet's cells: header cells and
/// banded cells lose exactly the fields the table had set (bold/color in the
/// header row, the band fill in banded body rows). The removal half of the
/// styling contract — `RemoveTable` uses it so the inverse undoes the LOOK too,
/// not just the object.
pub fn clear_table_style(sheet: &mut Sheet, table: &WorksheetTable) {
    for row in table.range.start_row..=table.range.end_row {
        let Some(style) = table.style_for_row(row) else {
            continue;
        };
        for col in table.range.start_col..=table.range.end_col {
            if let Some(cell) = sheet.cells.get_mut(&(row, col)) {
                if style.bold.is_some() && cell.style.bold == style.bold {
                    cell.style.bold = None;
                }
                if style.color.is_some() && cell.style.color == style.color {
                    cell.style.color = None;
                }
                if style.background_color.is_some()
                    && cell.style.background_color == style.background_color
                {
                    cell.style.background_color = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled_sheet(rows: u32, cols: u32) -> Sheet {
        let mut sheet = Sheet::new("Sheet1");
        for r in 0..rows {
            for c in 0..cols {
                sheet.set_cell(r, c, crate::model::Cell::with_text(format!("r{r}c{c}")));
            }
        }
        sheet
    }

    #[test]
    fn a_table_paints_a_header_row_and_alternating_bands() {
        let mut sheet = filled_sheet(4, 2);
        let table = WorksheetTable::new("table1", "Table1", Range2d::new(0, 0, 3, 1), true);
        apply_table_style(&mut sheet, &table);
        let header = &sheet.get_cell(0, 0).expect("header cell").style;
        assert_eq!(header.bold, Some(true), "the header row is bold");
        assert_eq!(header.background_color.as_deref(), Some(HEADER_FILL));
        assert_eq!(header.color.as_deref(), Some(HEADER_INK));
        // body rows: 1 plain, 2 banded, 3 plain (band = odd body offset)
        for (row, want) in [(1u32, None), (2, Some(BAND_FILL)), (3, None)] {
            let st = &sheet.get_cell(row, 0).expect("body cell").style;
            assert_eq!(
                st.background_color.as_deref(),
                want,
                "row {row} banding is wrong"
            );
            assert_eq!(st.bold, None, "body rows are not bold");
        }
    }

    #[test]
    fn a_headerless_table_bands_from_the_first_body_row() {
        let mut sheet = filled_sheet(3, 1);
        let table = WorksheetTable::new("t", "T", Range2d::new(0, 0, 2, 0), false);
        assert_eq!(table.header_row(), None, "no header row");
        assert_eq!(table.body_start(), 0, "the body starts at the range top");
        apply_table_style(&mut sheet, &table);
        assert_eq!(
            sheet
                .get_cell(1, 0)
                .unwrap()
                .style
                .background_color
                .as_deref(),
            Some(BAND_FILL),
            "the second body row is banded"
        );
    }

    #[test]
    fn table_style_only_touches_cells_the_sheet_holds() {
        let mut sheet = Sheet::new("Sheet1");
        sheet.set_cell(0, 0, crate::model::Cell::with_text("only"));
        let table = WorksheetTable::new("t", "T", Range2d::new(0, 0, 5, 5), true);
        apply_table_style(&mut sheet, &table);
        assert_eq!(sheet.cells.len(), 1, "no phantom cells invented");
        assert_eq!(
            sheet
                .get_cell(0, 0)
                .unwrap()
                .style
                .background_color
                .as_deref(),
            Some(HEADER_FILL)
        );
    }

    #[test]
    fn clear_table_style_removes_exactly_the_imposed_fields() {
        let mut sheet = filled_sheet(3, 1);
        sheet.get_cell_mut(1, 0).unwrap().style.italic = Some(true);
        let table = WorksheetTable::new("t", "T", Range2d::new(0, 0, 2, 0), true);
        apply_table_style(&mut sheet, &table);
        clear_table_style(&mut sheet, &table);
        for r in 0..3u32 {
            let st = &sheet.get_cell(r, 0).unwrap().style;
            assert_eq!(st.bold, None, "row {r} bold cleared");
            assert_eq!(st.background_color, None, "row {r} fill cleared");
            assert_eq!(st.color, None, "row {r} ink cleared");
        }
        assert_eq!(
            sheet.get_cell(1, 0).unwrap().style.italic,
            Some(true),
            "the user's italic inside the band survives both passes"
        );
    }

    #[test]
    fn names_and_ids_never_collide() {
        let one = WorksheetTable::new("table1", "Table1", Range2d::new(0, 0, 1, 1), true);
        let two = WorksheetTable::new("table2", "Table2", Range2d::new(5, 0, 6, 1), true);
        assert_eq!(WorksheetTable::next_name(&[]), "Table1");
        assert_eq!(
            WorksheetTable::next_name(&[one.clone(), two.clone()]),
            "Table3"
        );
        assert_eq!(WorksheetTable::next_id(&[one.clone(), two]), "table3");
        // a hole in the numbering is skipped, never reused
        let three = WorksheetTable::new("table3", "Table3", Range2d::new(9, 0, 9, 0), false);
        assert_eq!(WorksheetTable::next_name(&[one, three]), "Table4");
    }
}

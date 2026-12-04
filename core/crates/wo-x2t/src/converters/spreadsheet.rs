//! Spreadsheet bridge converters (WoSpreadsheet <-> XLSX/ODS, XLS/XLSB -> WoSpreadsheet).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;



use crate::converter::FormatConverter;
use crate::error::ConversionError;




use wo_odf::model::{
    CellType, OdfContent, OdfDocument, OdfMetadata, OdfType, SpreadsheetCell as OdfSpreadsheetCell,
    SpreadsheetRow as OdfSpreadsheetRow, SpreadsheetSheet as OdfSpreadsheetSheet,
};
use wo_odf::OdfSerializer;
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

use wo_formula::ast::CellValue;
use wo_formula::eval::eval_str;



use crate::spreadsheet_model::{WoCell, WoRow, WoSheet, WoSpreadsheet};
use wo_ooxml::model::{
    CellType as XlsxCellType, XlsxCell, XlsxCol, XlsxMergeCell, XlsxRow, XlsxSheet,
    XlsxSheetProperties, XlsxStyles, XlsxWorkbook, XlsxWorkbookProperties,
};

/// Converts XLSX bytes → frontend WoSpreadsheet JSON.
pub struct XlsxToWoSpreadsheetConverter;

impl FormatConverter for XlsxToWoSpreadsheetConverter {
    fn source_format(&self) -> &str {
        "xlsx"
    }
    fn target_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let parser = OoxmlParser::new();
        let ooxml = parser
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let wb = ooxml
            .xlsx_workbook
            .ok_or_else(|| ConversionError::Parse("Not a valid XLSX file".to_string()))?;

        // sheet_order MUST match WoSheet.id (the sheets map keys): Univer's
        // createWorkbook looks up sheets by these IDs, so using sheet names
        // here (when they differ from sheet_id) breaks every workbook.
        let sheet_order: Vec<String> = wb.sheets.iter().map(|s| s.sheet_id.to_string()).collect();

        let sheets: Vec<WoSheet> = wb
            .sheets
            .iter()
            .map(|sheet| {
                let rows: Vec<WoRow> = sheet
                    .rows
                    .iter()
                    .map(|row| {
                        let cells: Vec<WoCell> = row
                            .cells
                            .iter()
                            .map(|cell| {
                                let t = match cell.t {
                                    XlsxCellType::N => "n",
                                    XlsxCellType::S => "s",
                                    XlsxCellType::Str | XlsxCellType::InlineStr => "str",
                                    XlsxCellType::B => "b",
                                    XlsxCellType::E => "e",
                                    XlsxCellType::D => "d",
                                };
                                // wo-ooxml's parse_xlsx_cell already resolves
                                // t="s" indices to literal strings (parser.rs).
                                // Re-resolving here corrupts data: "Beta".parse::<usize>()
                                // fails -> unwrap_or(0) -> sharedStrings[0]. One
                                // resolution authority: the parser. (F-201)
                                let v = cell.v.clone();
                                WoCell {
                                    r: cell.r.clone(),
                                    t: t.to_string(),
                                    v,
                                    s: cell.s,
                                    f: cell.f.clone(),
                                }
                            })
                            .collect();
                        WoRow { r: row.r, cells }
                    })
                    .collect();

                let merges: Vec<String> =
                    sheet.merges.iter().map(|m| m.ref_range.clone()).collect();

                let max_col = sheet.cols.iter().map(|c| c.max).max().unwrap_or(26);

                WoSheet {
                    id: sheet.sheet_id.to_string(),
                    name: sheet.name.clone(),
                    row_count: sheet.rows.last().map(|r| r.r).unwrap_or(0).max(1),
                    column_count: max_col,
                    rows,
                    merges,
                }
            })
            .collect();

        let wo = WoSpreadsheet {
            version: 1,
            name: "Spreadsheet".to_string(),
            sheet_order,
            sheets,
            shared_strings: wb.shared_strings,
            extra_parts: collect_xlsx_extra_parts(data),
        };

        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── ODS → WoSpreadsheet Converter ───────────────────────────────────

/// Converts ODS (OpenDocument Spreadsheet) bytes → frontend WoSpreadsheet JSON.
/// Uses the wo-odf parser to read the ODS ZIP archive and extract sheet/row/cell data.
pub struct OdsToWoSpreadsheetConverter;

/// Converts legacy XLS bytes → frontend WoSpreadsheet JSON (F-208).
///
/// Uses the wo-msbinary OLE/CFB reader to open the `Workbook` stream and the
/// minimal BIFF8 reader to extract cells + shared strings. Read-only: formulas
/// yield their cached value, formatting is not carried over.
pub struct XlsToWoSpreadsheetConverter;

impl FormatConverter for XlsToWoSpreadsheetConverter {
    fn source_format(&self) -> &str {
        "xls"
    }
    fn target_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        use wo_msbinary::ole::OleCompoundDoc;

        let ole = OleCompoundDoc::parse(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid XLS (OLE): {e}")))?;
        // BIFF8 stores the main workbook in the "Workbook" stream; older
        // BIFF5/7 use "Book".
        let stream_name = if ole.list_streams().iter().any(|s| s == "Workbook") {
            "Workbook"
        } else {
            "Book"
        };
        let wb_stream = ole.read_stream_by_name(stream_name).map_err(|e| {
            ConversionError::Parse(format!("XLS has no '{stream_name}' stream: {e}"))
        })?;
        let wb = wo_msbinary::parse_biff8_workbook(&wb_stream)
            .map_err(|e| ConversionError::Parse(format!("BIFF8 parse: {e}")))?;

        let mut sheets: Vec<WoSheet> = Vec::new();
        let mut sheet_order: Vec<String> = Vec::new();
        for (i, bs) in wb.sheets.iter().enumerate() {
            // Group cells by row, preserving BIFF8 stream order.
            let mut by_row: Vec<(u32, Vec<WoCell>)> = Vec::new();
            let mut max_col = 0u32;
            for c in &bs.cells {
                max_col = max_col.max(c.col);
                // rows always carry cells, keys are u32 in stream order.
                let row1 = c.row + 1;
                match by_row.iter_mut().find(|(r, _)| *r == row1) {
                    Some((_, cells)) => cells.push(cell_to_wo(c)),
                    None => by_row.push((row1, vec![cell_to_wo(c)])),
                }
            }
            by_row.sort_by_key(|(r, _)| *r);
            let rows: Vec<WoRow> = by_row
                .into_iter()
                .map(|(r, cells)| WoRow { r, cells })
                .collect();
            let id = format!("sheet{}", i + 1);
            sheet_order.push(id.clone());
            sheets.push(WoSheet {
                id,
                name: bs.name.clone(),
                row_count: rows.len() as u32,
                column_count: max_col + 1,
                rows,
                merges: Vec::new(),
            });
        }

        let wo = WoSpreadsheet {
            version: 3,
            name: "Book1".to_string(),
            sheet_order,
            sheets,
            shared_strings: Vec::new(), // values resolved into cell v
            extra_parts: Vec::new(),
        };
        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// XLSB (Excel Binary Workbook) → wo-spreadsheet.
///
/// XLSB is a ZIP package with binary parts; this converter reads the
/// workbook part for sheet names, the shared-strings part for the SST,
/// then each sheet part's records (read-only, value-level — F-209).
pub struct XlsbToWoSpreadsheetConverter;

impl FormatConverter for XlsbToWoSpreadsheetConverter {
    fn source_format(&self) -> &str {
        "xlsb"
    }
    fn target_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        use wo_msbinary::{parse_xlsb_sheet, parse_xlsb_sst, parse_xlsb_workbook};

        let cursor = std::io::Cursor::new(data);
        let mut zip = zip::ZipArchive::new(cursor)
            .map_err(|e| ConversionError::Parse(format!("Invalid XLSB (zip): {e}")))?;
        let mut entry_reader = |name: &str| -> Result<Vec<u8>, ConversionError> {
            let mut e = zip
                .by_name(name)
                .map_err(|e| ConversionError::Parse(format!("XLSB missing part '{name}': {e}")))?;
            let mut v = Vec::new();
            std::io::Read::read_to_end(&mut e, &mut v)
                .map_err(|e| ConversionError::Parse(format!("XLSB part '{name}' read: {e}")))?;
            Ok(v)
        };

        let wb_bytes = entry_reader("xl/workbook.bin")?;
        let sheets = parse_xlsb_workbook(&wb_bytes)
            .map_err(|e| ConversionError::Parse(format!("XLSB workbook parse: {e}")))?;
        if sheets.is_empty() {
            return Err(ConversionError::Parse("XLSB has no sheets".to_string()));
        }
        // RelId → sheet part target via the package rels.
        let rels: std::collections::HashMap<String, String> =
            match entry_reader("xl/_rels/workbook.bin.rels") {
                Ok(xml) => parse_xlsb_rels(&xml),
                Err(_) => std::collections::HashMap::new(),
            };
        // Shared strings are optional.
        let sst = entry_reader("xl/sharedStrings.bin")
            .map(|b| parse_xlsb_sst(&b))
            .unwrap_or_default();

        let mut out_sheets: Vec<WoSheet> = Vec::new();
        let mut sheet_order: Vec<String> = Vec::new();
        for (i, sh) in sheets.iter().enumerate() {
            let target = rels
                .get(&sh.rel_id)
                .cloned()
                .unwrap_or_else(|| format!("worksheets/sheet{}.bin", i + 1));
            let part = format!("xl/{target}");
            let bytes = entry_reader(&part)?;
            let cells = parse_xlsb_sheet(&bytes, &sst);

            let mut by_row: Vec<(u32, Vec<WoCell>)> = Vec::new();
            let mut max_col = 0u32;
            for c in &cells {
                max_col = max_col.max(c.col);
                // frontend rows are 1-based.
                let row1 = c.row + 1;
                let wc = xlsb_cell_to_wo(c);
                match by_row.iter_mut().find(|(r, _)| *r == row1) {
                    Some((_, cells)) => cells.push(wc),
                    None => by_row.push((row1, vec![wc])),
                }
            }
            by_row.sort_by_key(|(r, _)| *r);
            let rows: Vec<WoRow> = by_row
                .into_iter()
                .map(|(r, cells)| WoRow { r, cells })
                .collect();
            let id = format!("sheet{}", i + 1);
            sheet_order.push(id.clone());
            out_sheets.push(WoSheet {
                id,
                name: sh.name.clone(),
                row_count: rows.len() as u32,
                column_count: max_col + 1,
                rows,
                merges: Vec::new(),
            });
        }

        let wo = WoSpreadsheet {
            version: 3,
            name: "Book1".to_string(),
            sheet_order,
            sheets: out_sheets,
            shared_strings: Vec::new(), // values resolved into cell v
            extra_parts: Vec::new(),
        };
        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts frontend WoSpreadsheet JSON → XLSX bytes.
pub struct WoSpreadsheetToXlsxConverter;

impl FormatConverter for WoSpreadsheetToXlsxConverter {
    fn source_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn target_format(&self) -> &str {
        "xlsx"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoSpreadsheet = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoSpreadsheet JSON: {}", e)))?;

        let mut shared_strings: Vec<String> = Vec::new();
        let mut ss_index: std::collections::HashMap<String, u32> = std::collections::HashMap::new();

        for sheet in &wo.sheets {
            for row in &sheet.rows {
                for cell in &row.cells {
                    if cell.t == "s" && !ss_index.contains_key(&cell.v) {
                        let idx = shared_strings.len() as u32;
                        shared_strings.push(cell.v.clone());
                        ss_index.insert(cell.v.clone(), idx);
                    }
                }
            }
        }

        // calcChain.xml: omitted on rewrite — spreadsheet apps rebuild it lazily (F-203 decision documented 2026-10-10)

        let xlsx_sheets: Vec<XlsxSheet> = wo
            .sheets
            .iter()
            .enumerate()
            .map(|(i, sheet)| {
                let mut value_map: std::collections::HashMap<(u32, u32), CellValue> =
                    std::collections::HashMap::new();
                for row in &sheet.rows {
                    for cell in &row.cells {
                        if let Some((row_idx, col_idx)) = parse_cell_ref_a1(&cell.r) {
                            value_map.insert((row_idx, col_idx), wo_cell_to_cell_value(cell));
                        }
                    }
                }
                let value_sheet = ValueSheet { values: value_map };

                let recalc_map: std::collections::HashMap<String, Result<String, String>> = sheet
                    .rows
                    .iter()
                    .flat_map(|r| &r.cells)
                    .filter_map(|cell| {
                        cell.f.as_ref().map(|f| {
                            let result = match eval_str(f, &value_sheet) {
                                Ok(CellValue::Err(e)) => Err(e.to_string()),
                                Ok(v) => Ok(cell_value_to_string(&v)),
                                Err(e) => Err(formula_error_str(&e)),
                            };
                            (cell.r.clone(), result)
                        })
                    })
                    .collect();

                let rows: Vec<XlsxRow> = sheet
                    .rows
                    .iter()
                    .map(|row| {
                        let cells: Vec<XlsxCell> = row
                            .cells
                            .iter()
                            .map(|cell| {
                                let mut cell_type = match cell.t.as_str() {
                                    "n" => XlsxCellType::N,
                                    "s" => XlsxCellType::S,
                                    "str" => XlsxCellType::Str,
                                    "b" => XlsxCellType::B,
                                    "e" => XlsxCellType::E,
                                    "d" => XlsxCellType::D,
                                    _ => XlsxCellType::N,
                                };

                                let (v, has_formula) = if let Some(ref _f) = cell.f {
                                    match recalc_map.get(&cell.r) {
                                        Some(Ok(value)) => (value.clone(), true),
                                        Some(Err(error)) => {
                                            cell_type = XlsxCellType::E;
                                            (error.clone(), true)
                                        }
                                        None => (cell.v.clone(), true),
                                    }
                                } else {
                                    (cell.v.clone(), false)
                                };

                                let final_v = if cell_type == XlsxCellType::S && !has_formula {
                                    ss_index.get(&v).map(|i| i.to_string()).unwrap_or_default()
                                } else {
                                    v
                                };

                                XlsxCell {
                                    r: cell.r.clone(),
                                    t: cell_type,
                                    v: final_v,
                                    s: cell.s,
                                    f: cell.f.clone(),
                                }
                            })
                            .collect();
                        XlsxRow {
                            r: row.r,
                            ht: None,
                            hidden: false,
                            s: None,
                            cells,
                            spans: None,
                        }
                    })
                    .collect();

                let merges: Vec<XlsxMergeCell> = sheet
                    .merges
                    .iter()
                    .map(|m| XlsxMergeCell {
                        ref_range: m.clone(),
                    })
                    .collect();

                let cols: Vec<XlsxCol> = if sheet.column_count > 0 {
                    vec![XlsxCol {
                        min: 1,
                        max: sheet.column_count.max(1),
                        width: None,
                        style: None,
                        hidden: false,
                        best_fit: false,
                        custom_width: false,
                    }]
                } else {
                    vec![]
                };

                XlsxSheet {
                    name: sheet.name.clone(),
                    sheet_id: (i + 1) as u32,
                    state: wo_ooxml::model::SheetState::Visible,
                    rows,
                    cols,
                    merges,
                    properties: XlsxSheetProperties::default(),
                }
            })
            .collect();

        let workbook = XlsxWorkbook {
            properties: XlsxWorkbookProperties::default(),
            sheets: xlsx_sheets,
            shared_strings,
            styles: XlsxStyles::default(),
            defined_names: vec![],
        };

        let serializer = OoxmlSerializer::new();
        let serialized = serializer
            .serialize_xlsx(&workbook)
            .map_err(|e| ConversionError::Serialize(e.to_string()))?;
        // F-200/206/207: byte-faithful passthrough of non-core parts
        // (charts, pivots, media, ...) that the sheet model cannot edit.
        if !wo.extra_parts.is_empty() {
            return rewrite_xlsx_with_extra_parts(&serialized, &wo.extra_parts)
                .map_err(ConversionError::Serialize);
        }
        Ok(serialized)
    }
}

/// Converts frontend WoSpreadsheet JSON → ODS (OpenDocument Spreadsheet) bytes.
/// Builds an ODF document with spreadsheet content and serializes it using OdfSerializer.
pub struct WoSpreadsheetToOdsConverter;

impl FormatConverter for WoSpreadsheetToOdsConverter {
    fn source_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn target_format(&self) -> &str {
        "ods"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoSpreadsheet = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoSpreadsheet JSON: {}", e)))?;

        // Convert WoSpreadsheet sheets → ODF SpreadsheetSheet
        let odf_sheets: Vec<OdfSpreadsheetSheet> = wo
            .sheets
            .iter()
            .map(|sheet| {
                let rows: Vec<OdfSpreadsheetRow> = sheet
                    .rows
                    .iter()
                    .map(|row| {
                        let cells: Vec<OdfSpreadsheetCell> = row
                            .cells
                            .iter()
                            .map(|cell| {
                                // Parse cell reference (e.g., "A1") to get column and row
                                let (col, cell_row) = parse_wo_cell_ref(&cell.r);
                                let cell_type = match cell.t.as_str() {
                                    "n" => CellType::Number,
                                    "b" => CellType::Boolean,
                                    "d" => CellType::Date,
                                    "s" | "str" => CellType::String,
                                    _ => CellType::String,
                                };
                                let value = if cell_type == CellType::Number {
                                    cell.v.parse::<f64>().ok()
                                } else {
                                    None
                                };
                                OdfSpreadsheetCell {
                                    column: col,
                                    row: cell_row,
                                    text: cell.v.clone(),
                                    value,
                                    formula: cell.f.clone(),
                                    cell_type,
                                    col_span: None,
                                    row_span: None,
                                    style_name: None,
                                }
                            })
                            .collect();
                        OdfSpreadsheetRow {
                            row_num: row.r,
                            cells,
                        }
                    })
                    .collect();

                let max_col = sheet.column_count as usize;
                OdfSpreadsheetSheet {
                    name: sheet.name.clone(),
                    rows,
                    max_column: max_col,
                    col_widths: None,
                    row_heights: None,
                }
            })
            .collect();

        let odf_doc = OdfDocument {
            doc_type: OdfType::Spreadsheet,
            version: "1.2".to_string(),
            metadata: OdfMetadata {
                title: Some(wo.name.clone()),
                ..Default::default()
            },
            content: OdfContent::Spreadsheet { sheets: odf_sheets },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: vec![],
        };

        let serializer = OdfSerializer::new();
        serializer
            .serialize(&odf_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

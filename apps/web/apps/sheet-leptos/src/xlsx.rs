//! The xlsx adapter — LOCAL to this app, never in the shell or the engine.
//!
//! `wo-sheet` is the spreadsheet ENGINE (cell model, `SheetOp`s, sort/merge/…); `wo-ooxml`
//! is the OOXML PACKAGING (`parse_xlsx_book` / `serialize_xlsx_book`). Neither converts to
//! the other, so THIS module is the small bridge, the same job visio-leptos's `raster.rs`
//! does on the drawing side: `xlsx bytes → wo_sheet::Workbook` on open, `Workbook → xlsx
//! bytes` on save/undo. Pure host code, zero DOM — every claim here is unit-tested.
//!
//! Honest fidelity notes (all asserted or documented in tests):
//! * formula cells keep their raw text (`=SUM(A1:B2)`) plus the cached value; `wo-sheet`
//!   re-parses formulas on `SetCell`, this adapter never invents results.
//! * styles round-trip for the fields `wo_sheet::CellStyle` models (font, color, fill,
//!   number format, alignment). Charts / pivot tables / drawings are NOT preserved.
//!   The Edit tab's six chart inserts hold their charts in the SESSION model
//!   (`src/charts.rs`) — an xlsx chart is a drawing part (`xl/drawings/` +
//!   `xl/charts/`) and this writer still ships `charts: vec![]`, so save/reload
//!   honestly drops them. That loss is DECLARED and pinned by a test
//!   (`charts::tests::undo_keeps_the_session_chart_but_save_reload_loses_it`); the
//!   drawing-part writer leg is the follow-up, not a hidden gap.
//! * column widths: xlsx stores character widths, `wo-sheet` points — 1 char ≈ 7 pt.

use wo_formula::ast::CellValue;
use wo_ooxml::model::{
    CellType as XlsxType, XlsxBook, XlsxCell, XlsxCellXf, XlsxCol, XlsxFont, XlsxHeaderFooter,
    XlsxMergeCell, XlsxNumFmt, XlsxPageMargins, XlsxPageSetup, XlsxRow, XlsxSheet,
    XlsxSheetProperties, XlsxStyles, XlsxWorkbook, XlsxWorkbookProperties,
};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};
use wo_sheet::model::{Cell, CellStyle, MergeRange, Sheet, Workbook};

use crate::ops::PageHeaderFooter;

/// Parse an A1-style reference ("B3") → 0-based `(row, col)`. `Err` on garbage.
pub fn a1_to_rc(r: &str) -> Result<(u32, u32), String> {
    let mut col = 0u32;
    let mut rest = r;
    let mut letters = 0usize;
    for ch in r.chars() {
        if ch.is_ascii_alphabetic() {
            col = col
                .checked_mul(26)
                .and_then(|acc| {
                    acc.checked_add(u32::from(ch.to_ascii_uppercase()) - u32::from('A') + 1)
                })
                .ok_or_else(|| format!("column in \"{r}\" overflows"))?;
            letters += 1;
        } else {
            break;
        }
    }
    if letters == 0 || letters > 3 {
        return Err(format!("\"{r}\" is not an A1-style cell reference"));
    }
    rest = &r[letters..];
    let row: u32 = rest
        .parse()
        .map_err(|_| format!("\"{r}\" is not an A1-style cell reference"))?;
    if row == 0 {
        return Err(format!("\"{r}\" is not an A1-style cell reference"));
    }
    Ok((row - 1, col - 1))
}

/// 0-based `(row, col)` → an A1-style reference ("B3").
pub fn rc_to_a1(row: u32, col: u32) -> String {
    let mut col = col + 1;
    let mut letters = String::new();
    while col > 0 {
        letters.insert(
            0,
            char::from_u32(u32::from(b'A') + (col - 1) % 26).expect("a-z"),
        );
        col = (col - 1) / 26;
    }
    format!("{letters}{}", row + 1)
}

/// `wo_sheet::CellValue` → the cell's xlsx display string (the `<v>` text).
fn value_text(v: &CellValue) -> String {
    match v {
        CellValue::Empty => String::new(),
        CellValue::Num(n) => format!("{n}"),
        CellValue::Text(s) => s.clone(),
        CellValue::Bool(b) => (if *b { "1" } else { "0" }).to_string(),
        CellValue::Err(e) => e.to_string(),
        CellValue::Date(d) => d.format("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

/// xlsx bytes → the engine workbook PLUS the sheets' print text: the workbook and one
/// `PageHeaderFooter` per sheet that carries `<headerFooter>` text (keyed by sheet
/// name, non-empty entries only). The open path uses this so a save/reload keeps the
/// page header/footer.
pub fn parse_workbook_hf(
    bytes: &[u8],
) -> Result<
    (
        Workbook,
        std::collections::BTreeMap<String, PageHeaderFooter>,
    ),
    String,
> {
    let mut book: XlsxBook = OoxmlParser::new()
        .parse_xlsx_book(bytes)
        .map_err(|e| format!("not a readable XLSX ({e})"))?;
    // The engine's xlsx parse carries the CELLS but drops the style table (its
    // `cell_xfs` comes back empty), so the adapter reads xl/styles.xml itself — bold
    // headers, fills, number formats and alignment must survive an open, or the first
    // save would silently strip every style in the book.
    book.workbook.styles = parse_styles_xml(bytes).unwrap_or_default();
    book_to_workbook_hf(book)
}

/// xlsx bytes → the engine workbook. `Err` carries a human sentence.
pub fn parse_workbook(bytes: &[u8]) -> Result<Workbook, String> {
    parse_workbook_hf(bytes).map(|(wb, _)| wb)
}

/// `xl/styles.xml` → the OOXML style table: fonts (b/i/u/sz/name/color), solid fills,
/// number formats, cellXfs (numFmtId/fontId/fillId/alignment). A missing or malformed
/// styles part yields the empty table — a workbook without styles still opens.
fn parse_styles_xml(bytes: &[u8]) -> Result<XlsxStyles, String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("invalid zip: {e}"))?;
    let xml = match archive.by_name("xl/styles.xml") {
        Ok(mut part) => {
            let mut s = String::new();
            use std::io::Read;
            part.read_to_string(&mut s)
                .map_err(|e| format!("styles.xml is not text: {e}"))?;
            s
        }
        Err(_) => return Ok(XlsxStyles::default()),
    };
    let doc =
        roxmltree::Document::parse(&xml).map_err(|e| format!("styles.xml is not XML: {e}"))?;
    let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut styles = XlsxStyles::default();
    let root = doc.root_element();
    let attr = |n: roxmltree::Node, name: &str| -> Option<String> {
        n.attribute(name)
            .or_else(|| n.attribute((ns, name)))
            .map(|s| s.to_string())
    };
    for node in root.descendants() {
        match node.tag_name().name() {
            "font" => {
                let mut f = XlsxFont::default();
                for child in node.children() {
                    match child.tag_name().name() {
                        "b" => f.b = true,
                        "i" => f.i = true,
                        "strike" => f.strike = true,
                        "u" => f.u = Some(attr(child, "val").unwrap_or_else(|| "single".into())),
                        "sz" => f.sz = attr(child, "val").and_then(|v| v.parse().ok()),
                        "name" => f.name = attr(child, "val"),
                        "color" => f.color = color_of(&child, &attr),
                        _ => {}
                    }
                }
                styles.fonts.push(f);
            }
            "fill" => {
                let mut fill = wo_ooxml::model::XlsxFill::default();
                if let Some(pf) = node
                    .children()
                    .find(|c| c.tag_name().name() == "patternFill")
                {
                    fill.pattern_type = attr(pf, "patternType");
                    // Both spellings exist in the wild: the OOXML `<fgColor rgb="…"/>`
                    // child element and this repo's serializer `fgColor="#…"` attribute.
                    fill.fg_color = attr(pf, "fgColor").or_else(|| {
                        pf.children()
                            .find(|c| c.tag_name().name() == "fgColor")
                            .and_then(|c| color_of(&c, &attr))
                    });
                }
                styles.fills.push(fill);
            }
            "numFmt" => {
                if let (Some(code), Some(id)) = (
                    attr(node, "formatCode"),
                    attr(node, "numFmtId").and_then(|v| v.parse().ok()),
                ) {
                    styles.num_fmts.push(XlsxNumFmt {
                        format_code: code,
                        num_fmt_id: id,
                    });
                }
            }
            "xf" if node
                .parent()
                .map(|p| p.tag_name().name() == "cellXfs")
                .unwrap_or(false) =>
            {
                let mut xf = XlsxCellXf::default();
                xf.num_fmt_id = attr(node, "numFmtId").and_then(|v| v.parse().ok());
                xf.font_id = attr(node, "fontId").and_then(|v| v.parse().ok());
                xf.fill_id = attr(node, "fillId").and_then(|v| v.parse().ok());
                if let Some(al) = node.children().find(|c| c.tag_name().name() == "alignment") {
                    let mut alignment = wo_ooxml::model::XlsxAlignment::default();
                    alignment.horizontal = attr(al, "horizontal");
                    alignment.vertical = attr(al, "vertical");
                    alignment.wrap_text = attr(al, "wrapText").as_deref() == Some("1");
                    xf.alignment = Some(alignment);
                }
                styles.cell_xfs.push(xf);
            }
            _ => {}
        }
    }
    Ok(styles)
}

/// A color node → `#rrggbb` (from `rgb="FFxxxxxx"` ARGB, a literal `#rrggbb`, or the
/// legacy `fgColor="#..."` form this app's serializer writes). Theme/indexed colors are
/// skipped — an unparsed color paints with the default ink rather than a wrong one.
fn color_of(
    node: &roxmltree::Node,
    attr: &dyn Fn(roxmltree::Node, &str) -> Option<String>,
) -> Option<String> {
    let raw = attr(*node, "rgb").or_else(|| attr(*node, "color"))?;
    let hex = raw.trim_start_matches('#');
    let hex = if hex.len() == 8 { &hex[2..] } else { hex };
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{hex}"));
    }
    None
}

/// The parsed OOXML book → the engine workbook (cells, merges, widths, heights, names).
pub fn book_to_workbook(book: XlsxBook) -> Result<Workbook, String> {
    book_to_workbook_hf(book).map(|(wb, _)| wb)
}

/// The workbook builder plus the sheets' print text: one `PageHeaderFooter` per sheet
/// whose xlsx part carries `<headerFooter>` (keyed by sheet NAME, non-empty only).
pub fn book_to_workbook_hf(
    book: XlsxBook,
) -> Result<
    (
        Workbook,
        std::collections::BTreeMap<String, PageHeaderFooter>,
    ),
    String,
> {
    let xw = book.workbook;
    let mut wb = Workbook::default();
    let mut hf: std::collections::BTreeMap<String, PageHeaderFooter> = Default::default();
    for (i, xs) in xw.sheets.iter().enumerate() {
        let mut sheet = Sheet::new(xs.name.clone());
        sheet.id = xs.sheet_id.to_string();
        sheet.visible = xs.state == wo_ooxml::model::SheetState::Visible;
        for row in &xs.rows {
            for cell in &row.cells {
                let (r, c) = a1_to_rc(&cell.r)?;
                sheet.set_cell(r, c, engine_cell(cell, &xw.shared_strings, &xw.styles)?);
            }
        }
        for m in &xs.merges {
            let (r1, c1) = a1_to_rc(split_ref(m).0)?;
            let (r2, c2) = a1_to_rc(split_ref(m).1)?;
            sheet.add_merge(MergeRange::new(r1, c1, r2, c2));
        }
        for col in &xs.cols {
            if let Some(w) = col.width {
                // xlsx column width is in ~7pt characters; the engine stores points.
                for c in col.min.saturating_sub(1)..col.max.min(col.max.saturating_sub(1) + 1) {
                    sheet.set_col_width(c, (w * 7.0) as f32);
                }
            }
        }
        for row in &xs.rows {
            if let Some(ht) = row.ht {
                sheet.set_row_height(row.r.saturating_sub(1), ht as f32);
            }
        }
        sheet.print = sheet_print(&xs.properties);
        if let Some(text) = sheet_header_footer(&xs.properties) {
            hf.insert(xs.name.clone(), text);
        }
        wb.add_sheet(sheet);
    }
    if wb.sheets.is_empty() {
        return Err("the XLSX holds no worksheet".into());
    }
    wb.active_sheet = xw
        .properties
        .active_tab
        .unwrap_or(0)
        .min(wb.sheets.len().saturating_sub(1));
    wb.defined_names = xw
        .defined_names
        .iter()
        .map(|d| wo_sheet::model::DefinedName::new(d.name.clone(), d.ref_range.clone()))
        .collect();
    Ok((wb, hf))
}

/// Split an xlsx merge ref "A1:B2" → ("A1", "B2"); a single ref maps to itself twice.
fn split_ref(m: &XlsxMergeCell) -> (&str, &str) {
    match m.ref_range.split_once(':') {
        Some((a, b)) => (a, b),
        None => (m.ref_range.as_str(), m.ref_range.as_str()),
    }
}

/// One xlsx cell → an engine cell: typed value, raw text, formula raw, mapped style.
fn engine_cell(x: &XlsxCell, shared: &[String], styles: &XlsxStyles) -> Result<Cell, String> {
    let value = engine_value(x, shared)?;
    // Formula cells keep the `=…` raw plus the cached value; text cells keep their text.
    let raw = match &x.f {
        Some(f) => format!("={f}"),
        None => value_text(&value),
    };
    Ok(Cell {
        raw,
        value,
        formula: None, // wo-sheet re-parses `raw` formulas on SetCell; no Expr is invented here
        style: engine_style(&x.s, styles),
    })
}

/// The typed value behind an xlsx cell (shared strings resolved, numbers parsed).
fn engine_value(x: &XlsxCell, shared: &[String]) -> Result<CellValue, String> {
    Ok(match x.t {
        XlsxType::N => {
            x.v.parse::<f64>()
                .map(CellValue::Num)
                .unwrap_or_else(|_| CellValue::Text(x.v.clone()))
        }
        // wo-ooxml's parse_xlsx_cell already resolves the shared-string index into `v`
        // (its parser keeps the type flag but hands back the literal text).
        XlsxType::S => CellValue::Text(x.v.clone()),
        XlsxType::Str | XlsxType::InlineStr => CellValue::Text(x.v.clone()),
        XlsxType::B => CellValue::Bool(x.v == "1" || x.v.eq_ignore_ascii_case("true")),
        // Error values (#DIV/0! …) and dates keep their literal text — never invented data.
        XlsxType::E | XlsxType::D => CellValue::Text(x.v.clone()),
    })
}

/// The xlsx style index → the engine's `CellStyle` (only the fields the engine models).
fn engine_style(s: &Option<u32>, styles: &XlsxStyles) -> CellStyle {
    let Some(idx) = s else {
        return CellStyle::default();
    };
    let Some(xf) = styles.cell_xfs.get(*idx as usize) else {
        return CellStyle::default();
    };
    let mut st = CellStyle::default();
    if let Some(fid) = xf.font_id.and_then(|f| styles.fonts.get(f as usize)) {
        let XlsxFont {
            name,
            sz,
            b,
            i,
            u,
            strike,
            color,
        } = fid;
        st.font_family = name.clone();
        st.font_size = sz.map(|v| v as f32);
        st.bold = (*b).then_some(true);
        st.italic = (*i).then_some(true);
        st.underline = u
            .as_deref()
            .filter(|u| !u.is_empty() && *u != "none")
            .map(|_| true);
        st.strikethrough = (*strike).then_some(true);
        st.color = color.clone();
    }
    if let Some(fill_id) = xf.fill_id.and_then(|f| styles.fills.get(f as usize)) {
        if fill_id.pattern_type.as_deref() == Some("solid") {
            st.background_color = fill_id.fg_color.clone();
        }
    }
    if let Some(fmt_id) = xf.num_fmt_id {
        if fmt_id > 0 {
            st.number_format = styles
                .num_fmts
                .iter()
                .find(|n| n.num_fmt_id == fmt_id)
                .map(|n| n.format_code.clone());
        }
    }
    if let Some(al) = &xf.alignment {
        st.horizontal_align = al.horizontal.clone();
        st.vertical_align = al.vertical.clone();
    }
    st
}

/// The engine workbook → xlsx bytes (save / export / the undo snapshots' format),
/// WITH the app-side print text: each sheet whose name maps to a `PageHeaderFooter`
/// gets its `<headerFooter>` element in the sheet part. A sheet with no text (or an
/// empty record) serializes exactly as before — byte-identical output for
/// header/footer-less books.
pub fn serialize_workbook_hf(
    wb: &Workbook,
    hf: &std::collections::BTreeMap<String, PageHeaderFooter>,
) -> Result<Vec<u8>, String> {
    let mut shared: Vec<String> = vec![];
    let mut styles = BuiltStyles::default();
    let mut sheets: Vec<XlsxSheet> = vec![];
    for (i, sheet) in wb.sheets.iter().enumerate() {
        // Row-major grouping of the engine's (row, col) hashmap.
        let mut rows: std::collections::BTreeMap<u32, Vec<XlsxCell>> = Default::default();
        let mut keys: Vec<(u32, u32)> = sheet.cells.keys().copied().collect();
        keys.sort_unstable();
        for (r, c) in keys {
            let cell = &sheet.cells[&(r, c)];
            let style_idx = styles.index_of(&cell.style);
            let (t, v) = match &cell.value {
                CellValue::Empty => (XlsxType::InlineStr, String::new()),
                CellValue::Num(n) => (XlsxType::N, format!("{n}")),
                CellValue::Text(s) => (XlsxType::S, intern(&mut shared, s)),
                CellValue::Bool(b) => (XlsxType::B, (if *b { "1" } else { "0" }).into()),
                CellValue::Err(e) => (XlsxType::E, e.to_string()),
                CellValue::Date(_) => (XlsxType::D, cell.raw.clone()),
            };
            let formula = cell.raw.strip_prefix('=').map(|f| f.to_string());
            rows.entry(r).or_default().push(XlsxCell {
                r: rc_to_a1(r, c),
                t,
                v,
                s: (style_idx > 0).then_some(style_idx),
                f: formula,
            });
        }
        let xrows: Vec<XlsxRow> = rows
            .into_iter()
            .map(|(r, cells)| XlsxRow {
                r: r + 1,
                ht: sheet.get_row_height(r).map(|h| f64::from(h)),
                hidden: false,
                s: None,
                cells,
                spans: None,
            })
            .collect();
        let mut cols: Vec<XlsxCol> = vec![];
        for (c, pts) in &sheet.col_widths {
            cols.push(XlsxCol {
                min: c + 1,
                max: c + 1,
                width: Some(f64::from(*pts) / 7.0),
                style: None,
                hidden: false,
                best_fit: false,
                custom_width: true,
            });
        }
        sheets.push(XlsxSheet {
            name: sheet.name.clone(),
            sheet_id: (i + 1) as u32,
            state: if sheet.visible {
                wo_ooxml::model::SheetState::Visible
            } else {
                wo_ooxml::model::SheetState::Hidden
            },
            rows: xrows,
            cols,
            merges: sheet
                .merges
                .iter()
                .map(|m| XlsxMergeCell {
                    ref_range: format!(
                        "{}:{}",
                        rc_to_a1(m.start_row, m.start_col),
                        rc_to_a1(m.end_row, m.end_col)
                    ),
                })
                .collect(),
            properties: sheet_properties_hf(sheet, hf.get(&sheet.name)),
        });
    }
    let xw = XlsxWorkbook {
        properties: XlsxWorkbookProperties {
            active_tab: Some(wb.active_sheet),
            ..Default::default()
        },
        sheets,
        shared_strings: shared,
        styles: styles.finish(),
        defined_names: vec![],
    };
    let book = XlsxBook {
        workbook: xw,
        charts: vec![],
        rich_values: vec![],
    };
    OoxmlSerializer::new()
        .serialize_xlsx_book(&book)
        .map_err(|e| format!("xlsx serialize: {e}"))
}

/// The engine workbook → xlsx bytes with NO print text (the plain form the engine-only
/// tests and the blank-workbook reset use).
pub fn serialize_workbook(wb: &Workbook) -> Result<Vec<u8>, String> {
    serialize_workbook_hf(wb, &Default::default())
}

/// The engine sheet's print/page-setup → the xlsx sheet properties' print model.
/// `None` print serializes to NO page-setup elements at all (a sheet never touched
/// by a page-setup command keeps the byte-exact output it always had). `hf` — the
/// app-side print TEXT — rides as the `<headerFooter>` element of the same print
/// model, exactly where the xlsx format keeps it.
fn sheet_properties_hf(sheet: &Sheet, hf: Option<&PageHeaderFooter>) -> XlsxSheetProperties {
    let mut props = XlsxSheetProperties::default();
    if let Some(p) = &sheet.print {
        props.print.page_setup = Some(XlsxPageSetup {
            paper_size: Some(p.paper.code()),
            orientation: Some(p.orientation.label().to_string()),
            ..Default::default()
        });
        props.print.page_margins = Some(XlsxPageMargins {
            left: p.margins.left,
            right: p.margins.right,
            top: p.margins.top,
            bottom: p.margins.bottom,
            header: p.margins.header,
            footer: p.margins.footer,
        });
    }
    if let Some(text) = hf.filter(|t| !t.is_empty()) {
        props.print.header_footer = Some(XlsxHeaderFooter {
            odd_header: (!text.header.is_empty()).then(|| text.header.clone()),
            odd_footer: (!text.footer.is_empty()).then(|| text.footer.clone()),
            ..Default::default()
        });
    }
    props
}

/// The xlsx sheet properties' `<headerFooter>` text → the app-side print record.
/// `None` when the part carries no header/footer text at all (the common sheet).
fn sheet_header_footer(props: &XlsxSheetProperties) -> Option<PageHeaderFooter> {
    let hf = props.print.header_footer.as_ref()?;
    let text = PageHeaderFooter {
        header: hf.odd_header.clone().unwrap_or_default(),
        footer: hf.odd_footer.clone().unwrap_or_default(),
    };
    (!text.is_empty()).then_some(text)
}

/// The xlsx sheet properties' print model → the engine sheet's print/page-setup.
/// Either element present is enough to mark the setup as set (a pageMargins-only
/// sheet keeps its margins; paper/orientation fall back to the A4-portrait default).
fn sheet_print(props: &XlsxSheetProperties) -> Option<wo_sheet::model::SheetPrint> {
    use wo_sheet::model::{Orientation, PaperSize, SheetMargins, SheetPrint};
    let print = &props.print;
    if print.page_setup.is_none() && print.page_margins.is_none() {
        return None;
    }
    let ps = print.page_setup.clone().unwrap_or_default();
    let pm = print.page_margins.clone().unwrap_or_default();
    Some(SheetPrint {
        paper: ps
            .paper_size
            .and_then(PaperSize::from_code)
            .unwrap_or_default(),
        orientation: ps
            .orientation
            .as_deref()
            .and_then(Orientation::parse)
            .unwrap_or_default(),
        margins: SheetMargins {
            left: pm.left,
            right: pm.right,
            top: pm.top,
            bottom: pm.bottom,
            header: pm.header,
            footer: pm.footer,
        },
    })
}

/// Intern a shared string, returning its index.
fn intern(shared: &mut Vec<String>, s: &str) -> String {
    if let Some(i) = shared.iter().position(|x| x == s) {
        return i.to_string();
    }
    shared.push(s.to_string());
    (shared.len() - 1).to_string()
}

/// Style-dedup builder: distinct `CellStyle`s → xlsx fonts/fills/numFmts/cellXfs indices.
/// xlsx reserves index 0 of fonts/fills (the "none" font/fill), so real entries start at 1
/// and a default slot 0 is emitted — self-consistent with this module's own parse.
struct BuiltStyles {
    fonts: Vec<XlsxFont>,
    fills: Vec<(String, u32)>, // (color, index), real fills from 1
    num_fmts: Vec<XlsxNumFmt>,
    xfs: Vec<XlsxCellXf>,
    keys: Vec<CellStyle>,
}

impl Default for BuiltStyles {
    fn default() -> Self {
        Self {
            fonts: vec![XlsxFont::default()], // slot 0: the "none" font
            fills: vec![],                    // slot 0 ("none") is prepended on finish
            num_fmts: vec![],
            xfs: vec![XlsxCellXf::default()], // slot 0: the default xf
            keys: vec![],
        }
    }
}

impl BuiltStyles {
    /// Index 0 is the default style (no font, no fill); every distinct style gets one xf.
    fn index_of(&mut self, st: &CellStyle) -> u32 {
        if *st == CellStyle::default() {
            return 0;
        }
        if let Some(i) = self.keys.iter().position(|k| k == st) {
            return (i + 1) as u32;
        }
        self.keys.push(st.clone());
        self.fonts.push(XlsxFont {
            name: st.font_family.clone(),
            sz: st.font_size.map(|f| f64::from(f)),
            b: st.bold.unwrap_or(false),
            i: st.italic.unwrap_or(false),
            u: st.underline.unwrap_or(false).then_some("single".into()),
            strike: st.strikethrough.unwrap_or(false),
            color: st.color.clone(),
        });
        let fill_id = match &st.background_color {
            None => 0,
            Some(color) => {
                if let Some((_, i)) = self.fills.iter().find(|(c, _)| c == color) {
                    *i
                } else {
                    let i = (self.fills.len() + 1) as u32;
                    self.fills.push((color.clone(), i));
                    i
                }
            }
        };
        let font_id = (self.fonts.len() - 1) as u32; // slot 0 is the dummy font
        let num_fmt_id = match &st.number_format {
            None => 0,
            Some(code) => match self.num_fmts.iter().find(|n| &n.format_code == code) {
                Some(n) => n.num_fmt_id,
                None => {
                    let id = 164 + self.num_fmts.len() as u32;
                    self.num_fmts.push(XlsxNumFmt {
                        format_code: code.clone(),
                        num_fmt_id: id,
                    });
                    id
                }
            },
        };
        let xf = XlsxCellXf {
            num_fmt_id: (num_fmt_id > 0).then_some(num_fmt_id),
            font_id: Some(font_id),
            fill_id: (fill_id > 0).then_some(fill_id),
            border_id: None,
            alignment: (st.horizontal_align.is_some() || st.vertical_align.is_some()).then(|| {
                wo_ooxml::model::XlsxAlignment {
                    horizontal: st.horizontal_align.clone(),
                    vertical: st.vertical_align.clone(),
                    text_rotation: None,
                    wrap_text: false,
                    indent: None,
                    shrink_to_fit: false,
                }
            }),
            protection: None,
        };
        self.xfs.push(xf);
        (self.xfs.len() - 1) as u32 // slot 0 is the default xf
    }

    fn finish(self) -> XlsxStyles {
        let mut fonts = self.fonts;
        // (defensive) the dummy slot-0 font is seeded in Default; keep it if empty.
        if fonts.is_empty() {
            fonts.push(XlsxFont::default());
        }
        XlsxStyles {
            num_fmts: self.num_fmts,
            fonts,
            fills: std::iter::once(wo_ooxml::model::XlsxFill::default()) // slot 0: "none" fill
                .chain(
                    self.fills
                        .into_iter()
                        .map(|(color, _)| wo_ooxml::model::XlsxFill {
                            pattern_type: Some("solid".into()),
                            fg_color: Some(color),
                            bg_color: None,
                        }),
                )
                .collect(),
            borders: vec![],
            cell_style_xfs: vec![],
            cell_xfs: self.xfs,
            dxfs: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_workbook() -> Workbook {
        let mut wb = Workbook::default();
        let mut s1 = Sheet::new("Budget");
        let mut header = CellStyle::default();
        header.bold = Some(true);
        header.background_color = Some("#cfe0f5".into());
        for (c, t) in ["Item", "Qty", "Price"].iter().enumerate() {
            let mut cell = Cell::with_text(*t);
            cell.style = header.clone();
            s1.set_cell(0, c as u32, cell);
        }
        s1.set_cell(1, 0, Cell::with_text("Pens"));
        s1.set_cell(1, 1, Cell::with_num(12.0));
        s1.set_cell(1, 2, Cell::with_num(1.2));
        let mut f = Cell::with_text("=B2*C2");
        f.value = CellValue::Num(14.4);
        s1.set_cell(1, 3, f);
        let mut m = Cell::with_text("Merged title");
        m.style.horizontal_align = Some("center".into());
        s1.set_cell(3, 0, m);
        s1.add_merge(MergeRange::new(3, 0, 3, 2));
        s1.set_col_width(0, 84.0);
        s1.set_row_height(0, 24.0);
        wb.add_sheet(s1);
        let mut s2 = Sheet::new("Notes");
        s2.set_cell(0, 0, Cell::with_text("World-Office sheet fixture"));
        s2.set_cell(2, 1, Cell::with_num(7.0));
        wb.add_sheet(s2);
        wb.active_sheet = 0;
        wb
    }

    #[test]
    fn a1_references_round_trip() {
        assert_eq!(a1_to_rc("A1"), Ok((0, 0)));
        assert_eq!(a1_to_rc("B3"), Ok((2, 1)));
        assert_eq!(a1_to_rc("AA10"), Ok((9, 26)));
        assert_eq!(rc_to_a1(0, 0), "A1");
        assert_eq!(rc_to_a1(9, 26), "AA10");
        assert!(a1_to_rc("3B").is_err());
        assert!(a1_to_rc("A0").is_err());
        assert!(a1_to_rc("").is_err());
        assert!(
            a1_to_rc("AAAA1").is_err(),
            "more than 3 column letters refuses"
        );
    }

    #[test]
    fn workbook_survives_an_xlsx_round_trip_cell_for_cell() {
        let wb = sample_workbook();
        let bytes = serialize_workbook(&wb).expect("serializes");
        assert!(bytes.len() < 50_000, "fixture-sized: {} B", bytes.len());
        let back = parse_workbook(&bytes).expect("re-parses");
        assert_eq!(back.sheets.len(), 2);
        assert_eq!(back.sheets[0].name, "Budget");
        assert_eq!(back.sheets[1].name, "Notes");
        let s = &back.sheets[0];
        assert_eq!(
            s.get_cell(0, 0).map(|c| c.value.clone()),
            Some(CellValue::Text("Item".into()))
        );
        assert_eq!(
            s.get_cell(1, 1).map(|c| c.value.clone()),
            Some(CellValue::Num(12.0))
        );
        let f = s.get_cell(1, 3).expect("formula cell");
        assert_eq!(f.raw, "=B2*C2");
        assert_eq!(f.value, CellValue::Num(14.4));
        assert_eq!(
            s.get_cell(0, 0).map(|c| c.style.bold),
            Some(Some(true)),
            "the header bold flag survives"
        );
        assert_eq!(
            s.get_cell(0, 0).map(|c| c.style.background_color.clone()),
            Some(Some("#cfe0f5".into()))
        );
        assert_eq!(s.merges.len(), 1);
        assert_eq!(s.get_col_width(0), Some(84.0));
        assert_eq!(s.get_row_height(0), Some(24.0));
    }

    #[test]
    fn parse_refuses_non_xlsx_bytes_honestly() {
        let err = parse_workbook(b"not a zip at all").expect_err("must refuse");
        assert!(err.contains("not a readable XLSX"), "{err}");
    }

    #[test]
    fn parse_rejects_a_workbook_without_worksheets() {
        let book = XlsxBook {
            workbook: XlsxWorkbook {
                properties: Default::default(),
                sheets: vec![],
                shared_strings: vec![],
                styles: XlsxStyles::default(),
                defined_names: vec![],
            },
            charts: vec![],
            rich_values: vec![],
        };
        let bytes = OoxmlSerializer::new()
            .serialize_xlsx_book(&book)
            .expect("serializes empty");
        let err = parse_workbook(&bytes).expect_err("must refuse");
        assert!(err.contains("no worksheet"), "{err}");
    }

    #[test]
    fn the_engine_can_keep_editing_a_reparsed_workbook() {
        let wb = sample_workbook();
        let bytes = serialize_workbook(&wb).expect("serializes");
        let mut back = parse_workbook(&bytes).expect("re-parses");
        let op = wo_sheet::SheetOp::SetCell {
            row: 1,
            col: 1,
            raw: "99".into(),
        };
        wo_sheet::apply_to_workbook(&mut back, &op).expect("engine op applies");
        assert_eq!(
            back.sheets[0].get_cell(1, 1).map(|c| c.value.clone()),
            Some(CellValue::Num(99.0))
        );
    }
}

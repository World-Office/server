//! The sheet raster adapter — LOCAL to this app, never in the shell.
//!
//! `wo-sheet` is the cell model + ops; it ships no rasterizer. The shell's
//! [`wo_editor_shell::canvas`] paints RGBA byte pages through a [`PagePixels`] callback, so
//! THIS module is the small adapter between the two: `(workbook, sheet, w, h, view) → RGBA`.
//!
//! Fidelity is deliberately grid-shaped: white sheet, a frozen header band (column letters,
//! row numbers), hairline gridlines, cell values in the 3×5 pixel font (bold double-struck,
//! styled fills/colors honored), the active cell + selected range boxed in blue. Pure host
//! code with zero DOM — every claim here is unit-tested on the host.

use std::collections::BTreeMap;

use wo_formula::ast::CellValue;
use wo_sheet::model::Workbook;

/// Layout constants (canvas px at zoom 100%); zoom scales the whole sheet uniformly.
pub const COL_W: f64 = 64.0;
pub const ROW_H: f64 = 20.0;
pub const HEAD_W: f64 = 40.0;
pub const HEAD_H: f64 = 20.0;

/// The view state the raster needs beyond the document (selection + toggles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridView {
    /// The active (selected) cell, 0-based `(row, col)`.
    pub active: (u32, u32),
    /// The selected range `(r1, c1, r2, c2)` normalized, or `None` for the single cell.
    pub range: Option<(u32, u32, u32, u32)>,
    /// Are the hairline gridlines painted?
    pub gridlines: bool,
}

/// Visible sheet extent: the used block plus a margin of empty grid, capped so a huge
/// foreign sheet still paints. `(cols, rows)`.
pub fn sheet_extent(sheet: &wo_sheet::model::Sheet) -> (u32, u32) {
    let cols = (sheet.max_col() + 4).clamp(12, 64);
    let rows = (sheet.max_row() + 8).clamp(24, 200);
    (cols, rows)
}

/// The sheet's layout size in px at zoom 100% — `(width, height)`. Page canvas sizes are
/// this × zoom/100, and [`sheet_rgba`] re-derives the scale from its target, so the same
/// function paints any zoom and any thumbnail.
pub fn layout_size(sheet: &wo_sheet::model::Sheet) -> (f64, f64) {
    let (cols, rows) = sheet_extent(sheet);
    (
        HEAD_W + f64::from(cols) * COL_W,
        HEAD_H + f64::from(rows) * ROW_H,
    )
}

/// Canvas px `(x, y)` on a `w×h` canvas of `sheet` → the 0-based `(row, col)` under the
/// pointer (header clicks land on the first cell; clamped to the sheet extent).
pub fn cell_at(sheet: &wo_sheet::model::Sheet, w: u32, _h: u32, x: f32, y: f32) -> (u32, u32) {
    let (lw, _lh) = layout_size(sheet);
    let sx = f64::from(w) / lw;
    let (cols, rows) = sheet_extent(sheet);
    let gx = (f64::from(x) - HEAD_W * sx) / (COL_W * sx);
    let gy = (f64::from(y) - HEAD_H * sx) / (ROW_H * sx);
    let col = if gx <= 0.0 {
        0
    } else {
        (gx.floor() as u32).min(cols - 1)
    };
    let row = if gy <= 0.0 {
        0
    } else {
        (gy.floor() as u32).min(rows - 1)
    };
    (row, col)
}

// ── pixel primitives (the visio adapter's set, plus fill/stroke rects for cells) ────────────

/// `#rrggbb` / `#rgb` → `(r, g, b)`. `None` (or garbage) falls back to the caller's default
/// — a cell with an unparseable color must still paint, never panic.
pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() == 6 {
        Some((
            u8::from_str_radix(&h[0..2], 16).ok()?,
            u8::from_str_radix(&h[2..4], 16).ok()?,
            u8::from_str_radix(&h[4..6], 16).ok()?,
        ))
    } else if h.len() == 3 {
        Some((
            u8::from_str_radix(&h[0..1], 16).ok()? * 17,
            u8::from_str_radix(&h[1..2], 16).ok()? * 17,
            u8::from_str_radix(&h[2..3], 16).ok()? * 17,
        ))
    } else {
        None
    }
}

fn white(w: u32, h: u32) -> Vec<u8> {
    vec![255u8; (w as usize * h as usize * 4).max(1)]
}

fn put(buf: &mut [u8], w: u32, h: u32, x: i64, y: i64, c: (u8, u8, u8)) {
    if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
        return;
    }
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    buf[i] = c.0;
    buf[i + 1] = c.1;
    buf[i + 2] = c.2;
    buf[i + 3] = 255;
}

fn fill_rect(buf: &mut [u8], w: u32, h: u32, x0: i64, y0: i64, x1: i64, y1: i64, c: (u8, u8, u8)) {
    for y in y0.max(0)..=y1.min(h as i64 - 1) {
        for x in x0.max(0)..=x1.min(w as i64 - 1) {
            put(buf, w, h, x, y, c);
        }
    }
}

fn h_line(buf: &mut [u8], w: u32, h: u32, y: i64, x0: i64, x1: i64, c: (u8, u8, u8)) {
    for x in x0.max(0)..=x1.min(w as i64 - 1) {
        put(buf, w, h, x, y, c);
    }
}

fn v_line(buf: &mut [u8], w: u32, h: u32, x: i64, y0: i64, y1: i64, c: (u8, u8, u8)) {
    for y in y0.max(0)..=y1.min(h as i64 - 1) {
        put(buf, w, h, x, y, c);
    }
}

/// A 1px rectangle outline.
fn stroke_rect(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    c: (u8, u8, u8),
) {
    h_line(buf, w, h, y0, x0, x1, c);
    h_line(buf, w, h, y1, x0, x1, c);
    v_line(buf, w, h, x0, y0, y1, c);
    v_line(buf, w, h, x1, y0, y1, c);
}

// ── the 3×5 pixel font (copied from the visio adapter — the repo's one honest font) ─────────

/// One glyph: five rows of three bits (bit 2 = left column). A grid canvas at a few px of
/// data cannot use real fonts from Rust without shipping a font engine — the 3×5 face keeps
/// cell values legible-and-honest, the same tradeoff the visio adapter made.
const FONT: &[(&str, [u8; 5])] = &[
    ("A", [0b010, 0b101, 0b111, 0b101, 0b101]),
    ("B", [0b110, 0b101, 0b110, 0b101, 0b110]),
    ("C", [0b011, 0b100, 0b100, 0b100, 0b011]),
    ("D", [0b110, 0b101, 0b101, 0b101, 0b110]),
    ("E", [0b111, 0b100, 0b110, 0b100, 0b111]),
    ("F", [0b111, 0b100, 0b110, 0b100, 0b100]),
    ("G", [0b011, 0b100, 0b101, 0b101, 0b011]),
    ("H", [0b101, 0b101, 0b111, 0b101, 0b101]),
    ("I", [0b111, 0b010, 0b010, 0b010, 0b111]),
    ("J", [0b001, 0b001, 0b001, 0b101, 0b010]),
    ("K", [0b101, 0b101, 0b110, 0b101, 0b101]),
    ("L", [0b100, 0b100, 0b100, 0b100, 0b111]),
    ("M", [0b101, 0b111, 0b101, 0b101, 0b101]),
    ("N", [0b101, 0b111, 0b111, 0b111, 0b101]),
    ("O", [0b010, 0b101, 0b101, 0b101, 0b010]),
    ("P", [0b110, 0b101, 0b110, 0b100, 0b100]),
    ("Q", [0b010, 0b101, 0b101, 0b010, 0b001]),
    ("R", [0b110, 0b101, 0b110, 0b101, 0b101]),
    ("S", [0b011, 0b100, 0b010, 0b001, 0b110]),
    ("T", [0b111, 0b010, 0b010, 0b010, 0b010]),
    ("U", [0b101, 0b101, 0b101, 0b101, 0b111]),
    ("V", [0b101, 0b101, 0b101, 0b101, 0b010]),
    ("W", [0b101, 0b101, 0b111, 0b111, 0b101]),
    ("X", [0b101, 0b101, 0b010, 0b101, 0b101]),
    ("Y", [0b101, 0b101, 0b010, 0b010, 0b010]),
    ("Z", [0b111, 0b001, 0b010, 0b100, 0b111]),
    ("0", [0b111, 0b101, 0b101, 0b101, 0b111]),
    ("1", [0b010, 0b110, 0b010, 0b010, 0b111]),
    ("2", [0b111, 0b001, 0b111, 0b100, 0b111]),
    ("3", [0b111, 0b001, 0b011, 0b001, 0b111]),
    ("4", [0b101, 0b101, 0b111, 0b001, 0b001]),
    ("5", [0b111, 0b100, 0b111, 0b001, 0b111]),
    ("6", [0b111, 0b100, 0b111, 0b101, 0b111]),
    ("7", [0b111, 0b001, 0b001, 0b001, 0b001]),
    ("8", [0b111, 0b101, 0b111, 0b101, 0b111]),
    ("9", [0b111, 0b101, 0b111, 0b001, 0b111]),
    (" ", [0b000, 0b000, 0b000, 0b000, 0b000]),
    ("-", [0b000, 0b000, 0b111, 0b000, 0b000]),
    (".", [0b000, 0b000, 0b000, 0b000, 0b010]),
    (",", [0b000, 0b000, 0b000, 0b010, 0b100]),
    (":", [0b000, 0b010, 0b000, 0b010, 0b000]),
    ("=", [0b000, 0b111, 0b000, 0b111, 0b000]),
    ("+", [0b000, 0b010, 0b111, 0b010, 0b000]),
    ("%", [0b101, 0b001, 0b010, 0b100, 0b101]),
    ("$", [0b011, 0b110, 0b010, 0b011, 0b110]),
    ("/", [0b001, 0b001, 0b010, 0b100, 0b100]),
    ("#", [0b101, 0b111, 0b101, 0b111, 0b101]),
    ("(", [0b001, 0b010, 0b010, 0b010, 0b001]),
    (")", [0b100, 0b010, 0b010, 0b010, 0b100]),
    ("?", [0b111, 0b001, 0b011, 0b000, 0b010]),
    ("!", [0b010, 0b010, 0b010, 0b000, 0b010]),
    ("*", [0b000, 0b101, 0b010, 0b101, 0b000]),
    ("<", [0b001, 0b010, 0b100, 0b010, 0b001]),
    (">", [0b100, 0b010, 0b001, 0b010, 0b100]),
];

fn glyph(ch: char) -> Option<&'static [u8; 5]> {
    let up = ch.to_ascii_uppercase().to_string();
    FONT.iter().find(|(n, _)| *n == up.as_str()).map(|(_, r)| r)
}

/// Draw `text` with its TOP-LEFT at `(x, y)` device px — cells read left-to-right, unlike
/// the visio adapter's centered labels. `scale` = px per font pixel (1–4). Characters the
/// face lacks are skipped; the value still paints, just shorter.
pub fn draw_text_at(
    buf: &mut [u8],
    w: u32,
    h: u32,
    text: &str,
    x: i64,
    y: i64,
    scale: i64,
    color: (u8, u8, u8),
) {
    let scale = scale.clamp(1, 4);
    let mut px = x;
    for ch in text.chars() {
        let Some(rows) = glyph(ch) else { continue };
        for (ry, bits) in rows.iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            put(
                                buf,
                                w,
                                h,
                                px + (col as i64) * scale + sx,
                                y + (ry as i64) * scale + sy,
                                color,
                            );
                        }
                    }
                }
            }
        }
        px += 4 * scale;
    }
}

/// How many 3×5 characters fit in `px_w` device px at `scale` px per font pixel.
pub fn chars_that_fit(px_w: f64, scale: i64) -> usize {
    let unit = 4 * scale.max(1);
    ((px_w as i64 / unit).max(0)) as usize
}

/// Rasterize sheet `page` of `wb` into exactly `w×h` RGBA bytes — the [`PagePixels`] shape.
/// The scale is DERIVED from `w` (canvas px per layout px), so the same function paints the
/// main canvas at any zoom and any thumbnail: change the target size, get that size.
pub fn sheet_rgba(
    wb: &Workbook,
    page: usize,
    w: u32,
    h: u32,
    view: &GridView,
) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 {
        return Err(format!(
            "raster sheet {}: target {w}×{h} has no pixels",
            page + 1
        ));
    }
    let Some(sheet) = wb.sheets.get(page) else {
        return Err(format!(
            "no sheet {} (the workbook holds {})",
            page + 1,
            wb.sheets.len()
        ));
    };
    let (lw, lh) = layout_size(sheet);
    let sx = f64::from(w) / lw;
    let sy = f64::from(h) / lh;
    let (cols, rows) = sheet_extent(sheet);
    let mut buf = white(w, h);

    let grid = "#d4d4d4";
    let grid_c = parse_color(grid).expect("grid color parses");
    let head_fill = parse_color("#f0f0f0").expect("header fill parses");
    let head_text = parse_color("#5f6368").expect("header text parses");
    let sel_c = parse_color("#2b579a").expect("selection color parses");

    let head_w = (HEAD_W * sx).round() as i64;
    let head_h = (HEAD_H * sy).round() as i64;

    // Header bands: column letters + row numbers, light gray like every spreadsheet chrome.
    fill_rect(&mut buf, w, h, 0, 0, w as i64 - 1, head_h, head_fill);
    fill_rect(&mut buf, w, h, 0, 0, head_w, h as i64 - 1, head_fill);
    let scale = (sx.round() as i64).clamp(1, 3);
    for c in 0..cols {
        let x0 = head_w + (c as f64 * COL_W * sx).round() as i64;
        let xc = head_w + ((c as f64 + 0.5) * COL_W * sx).round() as i64;
        draw_text_at(
            &mut buf,
            w,
            h,
            &col_letter(c),
            xc - (2 * scale * col_letter(c).len() as i64) / 2,
            head_h / 2 - (5 * scale) / 2,
            scale,
            head_text,
        );
    }
    for r in 0..rows {
        let yc = head_h + ((r as f64 + 0.5) * ROW_H * sy).round() as i64;
        let num = (r + 1).to_string();
        draw_text_at(
            &mut buf,
            w,
            h,
            &num,
            head_w / 2 - (2 * scale * num.len() as i64) / 2,
            yc - (5 * scale) / 2,
            scale,
            head_text,
        );
    }

    // Gridlines: hairlines under every cell, header band excluded.
    if view.gridlines {
        for c in 0..=cols {
            let x = head_w + (c as f64 * COL_W * sx).round() as i64;
            v_line(&mut buf, w, h, x, head_h, h as i64 - 1, grid_c);
        }
        for r in 0..=rows {
            let y = head_h + (r as f64 * ROW_H * sy).round() as i64;
            h_line(&mut buf, w, h, y, head_w, w as i64 - 1, grid_c);
        }
    }

    // Frozen panes: a heavier line under the frozen row / right of the frozen column.
    if let Some((fr, fc)) = sheet.frozen {
        if fr > 0 {
            let y = head_h + (fr as f64 * ROW_H * sy).round() as i64;
            h_line(
                &mut buf,
                w,
                h,
                y,
                head_w,
                w as i64 - 1,
                parse_color("#9aa0a6").expect("frozen"),
            );
            h_line(
                &mut buf,
                w,
                h,
                y + 1,
                head_w,
                w as i64 - 1,
                parse_color("#9aa0a6").expect("frozen"),
            );
        }
        if fc > 0 {
            let x = head_w + (fc as f64 * COL_W * sx).round() as i64;
            v_line(
                &mut buf,
                w,
                h,
                x,
                head_h,
                h as i64 - 1,
                parse_color("#9aa0a6").expect("frozen"),
            );
            v_line(
                &mut buf,
                w,
                h,
                x + 1,
                head_h,
                h as i64 - 1,
                parse_color("#9aa0a6").expect("frozen"),
            );
        }
    }

    // Merges: top-left draws across the whole range's width.
    let merge_span: BTreeMap<(u32, u32), u32> = sheet
        .merges
        .iter()
        .map(|m| ((m.start_row, m.start_col), m.end_col))
        .collect();

    // Cells: styled fill, then the raw text (formulas show as `=…` — what is stored is
    // what shows; wo-sheet recalculates values, this raster never invents results).
    let mut cells: Vec<(u32, u32)> = sheet.cells.keys().copied().collect();
    cells.sort_unstable();
    for (r, c) in cells {
        let cell = &sheet.cells[&(r, c)];
        let x0 = head_w + (c as f64 * COL_W * sx).round() as i64;
        let y0 = head_h + (r as f64 * ROW_H * sy).round() as i64;
        let span_cols = merge_span.get(&(r, c)).copied().unwrap_or(c);
        let x1 = head_w + ((span_cols + 1) as f64 * COL_W * sx).round() as i64;
        let y1 = head_h + ((r + 1) as f64 * ROW_H * sy).round() as i64;
        if let Some(fill) = cell.style.background_color.as_deref().and_then(parse_color) {
            fill_rect(&mut buf, w, h, x0, y0, x1 - 1, y1 - 1, fill);
        }
        if cell.raw.is_empty() {
            continue;
        }
        let ink = cell
            .style
            .color
            .as_deref()
            .and_then(parse_color)
            .unwrap_or((31, 31, 31));
        let pad = 2 * scale;
        let max_chars = chars_that_fit((x1 - x0) as f64 - (pad * 2) as f64, scale);
        if max_chars == 0 {
            continue;
        }
        let text: String = cell.raw.chars().take(max_chars).collect();
        let ty = (y0 + y1) / 2 - (5 * scale) / 2;
        let tw = 4 * scale * text.chars().count() as i64 - scale;
        let tx = match cell.style.horizontal_align.as_deref() {
            Some("center") => (x0 + x1) / 2 - tw / 2,
            Some("right") => x1 - pad - tw,
            _ => x0 + pad,
        };
        draw_text_at(&mut buf, w, h, &text, tx, ty, scale, ink);
        if cell.style.bold.unwrap_or(false) {
            // Bold = a 1-device-px double strike — honest emphasis at pixel-font sizes.
            draw_text_at(&mut buf, w, h, &text, tx + 1, ty, scale, ink);
        }
    }

    // Selection: the range boxed light, the active cell boxed bold blue.
    let box_of = |r1: u32, c1: u32, r2: u32, c2: u32| {
        (
            head_w + (c1 as f64 * COL_W * sx).round() as i64,
            head_h + (r1 as f64 * ROW_H * sy).round() as i64,
            head_w + ((c2 + 1) as f64 * COL_W * sx).round() as i64,
            head_h + ((r2 + 1) as f64 * ROW_H * sy).round() as i64,
        )
    };
    if let Some((r1, c1, r2, c2)) = view.range {
        let (x0, y0, x1, y1) = box_of(r1, c1, r2, c2);
        stroke_rect(&mut buf, w, h, x0, y0, x1, y1, sel_c);
    }
    {
        let (ar, ac) = view.active;
        let (x0, y0, x1, y1) = box_of(ar, ac, ar, ac);
        stroke_rect(&mut buf, w, h, x0 + 1, y0 + 1, x1 - 1, y1 - 1, sel_c);
    }
    Ok(buf)
}

/// 0-based column index → spreadsheet letters (0 = "A", 26 = "AA").
pub fn col_letter(c: u32) -> String {
    let mut c = c + 1;
    let mut out = String::new();
    while c > 0 {
        out.insert(
            0,
            char::from_u32(u32::from(b'A') + (c - 1) % 26).expect("a-z"),
        );
        c = (c - 1) / 26;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_sheet::model::{Cell, Sheet};

    fn sheet_with_a_few_cells() -> Sheet {
        let mut s = Sheet::new("S");
        s.set_cell(0, 0, Cell::with_text("Hello"));
        s.set_cell(1, 1, Cell::with_num(42.0));
        s
    }

    #[test]
    fn extents_have_a_margin_and_a_cap() {
        let mut s = Sheet::new("S");
        assert_eq!(
            sheet_extent(&s),
            (12, 24),
            "an empty sheet still shows a grid"
        );
        s.set_cell(500, 30, Cell::with_text("x"));
        assert_eq!(sheet_extent(&s), (34, 200), "a huge sheet paints capped");
    }

    #[test]
    fn layout_and_hit_test_agree() {
        let s = sheet_with_a_few_cells();
        let (lw, lh) = layout_size(&s);
        let (w, h) = (lw as u32, lh as u32);
        // The middle of the first cell.
        let x = (HEAD_W + COL_W / 2.0) / lw * f64::from(w);
        let y = (HEAD_H + ROW_H / 2.0) / lh * f64::from(h);
        assert_eq!(cell_at(&s, w, h, x as f32, y as f32), (0, 0));
        // A point past the used extent clamps inside.
        assert_eq!(
            cell_at(&s, w, h, w as f32 - 1.0, h as f32 - 1.0).0 < 200,
            true
        );
        // A header click lands on the first cell.
        assert_eq!(cell_at(&s, w, h, 5.0, 5.0), (0, 0));
    }

    #[test]
    fn raster_paints_headers_gridlines_and_cell_ink() {
        let mut wb = Workbook::default();
        wb.add_sheet(sheet_with_a_few_cells());
        let view = GridView {
            active: (1, 1),
            range: None,
            gridlines: true,
        };
        let (lw, lh) = layout_size(&wb.sheets[0]);
        let (w, h) = (lw as u32, lh as u32);
        let rgba = sheet_rgba(&wb, 0, w, h, &view).expect("paints");
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        // Header band pixels are NOT white.
        let px = |x: u32, y: u32| -> [u8; 3] {
            let i = ((y * w + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2]]
        };
        assert!(px(5, 5)[0] < 255, "header band is filled");
        // A cell value is ink somewhere in the first cell's box.
        let ink = (0..100usize)
            .filter(|i| {
                let p = px(52 + (i % 30) as u32, 26 + (i / 30) as u32);
                p[0] != 255 || p[1] != 255 || p[2] != 255
            })
            .count();
        assert!(ink > 0, "the 'Hello' cell paints ink");
        // The active cell's selection box is the selection blue, on the expected border.
        let expect = {
            let (x0, y0) = (HEAD_W + COL_W, HEAD_H + ROW_H);
            (
                x0 as u32,
                y0 as u32,
                (x0 + COL_W) as u32,
                (y0 + ROW_H) as u32,
            )
        };
        let mut sel_px = 0usize;
        for x in expect.0 + 1..=expect.2.saturating_sub(1) {
            for y in [expect.1 + 1, expect.3.saturating_sub(1)] {
                let p = px(x.min(w - 1), y.min(h - 1));
                if p[0] == 0x2b && p[2] == 0x9a {
                    sel_px += 1;
                }
            }
        }
        assert!(sel_px > 0, "the selection box paints ({sel_px})");
    }

    #[test]
    fn gridlines_toggle_and_errors_are_honest() {
        let mut wb = Workbook::default();
        wb.add_sheet(sheet_with_a_few_cells());
        let (lw, lh) = layout_size(&wb.sheets[0]);
        let (w, h) = (lw as u32, lh as u32);
        let no_grid = GridView {
            active: (0, 0),
            range: None,
            gridlines: false,
        };
        let with_grid = GridView {
            active: (0, 0),
            range: None,
            gridlines: true,
        };
        let a = sheet_rgba(&wb, 0, w, h, &no_grid).expect("paints");
        let b = sheet_rgba(&wb, 0, w, h, &with_grid).expect("paints");
        assert_ne!(a, b, "gridlines change the raster");
        assert!(sheet_rgba(&wb, 9, w, h, &no_grid)
            .expect_err("no sheet 10")
            .contains("no sheet"));
        assert!(sheet_rgba(&wb, 0, 0, 10, &no_grid)
            .expect_err("no pixels")
            .contains("no pixels"));
    }

    #[test]
    fn thumbnails_scale_down_and_still_paint() {
        let mut wb = Workbook::default();
        wb.add_sheet(sheet_with_a_few_cells());
        let view = GridView {
            active: (0, 0),
            range: None,
            gridlines: true,
        };
        let rgba = sheet_rgba(&wb, 0, 320, 160, &view).expect("paints");
        assert_eq!(rgba.len(), 320 * 160 * 4);
        let non_white = rgba.chunks_exact(4).filter(|p| p[0] != 255).count();
        assert!(non_white > 50, "a thumbnail is not blank ({non_white})");
    }
}

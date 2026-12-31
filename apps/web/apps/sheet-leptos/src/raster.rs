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

use std::collections::{BTreeMap, BTreeSet};

use wo_formula::ast::CellValue;
use wo_sheet::model::Workbook;

use crate::ops::SparkKind;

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
    /// Is the frozen header band (column letters / row numbers) painted? The
    /// spec's layout `headings` checkbox toggles it.
    pub headings: bool,
}

/// The app's render layer: wrapped cells + sparklines + the chart object layer.
/// `wo-sheet` has no field for any of these (no wrap on `CellStyle`, no
/// sparkline model, no drawing part), so the app carries them and hands them to
/// the raster here — one borrow per paint, no state of the raster's own.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct GridLayer {
    /// Cells `(sheet, row, col)` whose values re-flow onto the lines that fit.
    pub wrapped: BTreeSet<(usize, u32, u32)>,
    /// The sparklines to draw inside their cells.
    pub sparks: Vec<crate::ops::Spark>,
    /// The sheet's object layer: the session charts, in the session list's
    /// order — THE LIST ORDER IS THE DRAW ORDER (index 0 paints first = back).
    pub charts: Vec<crate::charts::SheetChart>,
    /// The selected chart ids (the arrange selection — a double border).
    pub chart_sel: Vec<u64>,
    /// The formula-audit trace arrows (`Formula ▸ Trace Precedents/Dependents`),
    /// painted over the grid: blue shafts for precedents, red for dependents.
    pub trace: Option<crate::ops::TraceOverlay>,
}

/// The per-kind accent the chart box paints in (the glyph + border). Distinct
/// per kind so the z-order tests can tell WHICH chart won an overlap.
fn chart_accent(kind: crate::wo_chart_model::ChartKind) -> (u8, u8, u8) {
    use crate::wo_chart_model::ChartKind as K;
    match kind {
        K::Column => (0x2e, 0x75, 0xb6), // blue
        K::Bar => (0x70, 0x30, 0xa0),    // purple
        K::Line => (0x54, 0x82, 0x35),   // green
        K::Area => (0xbf, 0x8f, 0x00),   // dark gold
        K::Pie => (0xc5, 0x5a, 0x11),    // orange
        K::Scatter => (0x00, 0x70, 0xc0), // sky
        // Radar/Doughnut have no sheet verb; they still paint (radar as a line
        // glyph, doughnut as a pie) so every ChartKind renders.
        K::Radar => (0x37, 0x5e, 0x97),   // steel
        K::Doughnut => (0x9d, 0x4a, 0x0e), // deep orange
    }
}

/// One floating chart, painted into its `CHART_COLS × CHART_ROWS` box from the
/// anchor: opaque white fill (a floating object COVERS the cells it floats
/// over), an accent border (double when selected), and a real kind glyph of the
/// chart's first series. The caller paints in list order — later charts cover
/// earlier ones where boxes overlap, which is exactly the z-order the arrange
/// verbs permute.
fn paint_chart(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    chart: &crate::charts::SheetChart,
    selected: bool,
    sel_c: (u8, u8, u8),
) {
    if x1 <= x0 + 1 || y1 <= y0 + 1 {
        return; // a thumbnail sliver still paints the rest of the layer honestly
    }
    let white = (255, 255, 255);
    fill_rect(buf, w, h, x0, y0, x1, y1, white);
    let accent = chart_accent(chart.kind());
    let border_c = if selected { sel_c } else { accent };
    stroke_rect(buf, w, h, x0, y0, x1, y1, border_c);
    if selected {
        stroke_rect(buf, w, h, x0 + 1, y0 + 1, x1 - 1, y1 - 1, border_c);
    }
    // The glyph: the first series' values (a chart without series paints its
    // box honestly — the border alone is the object).
    let values: Vec<f64> = chart
        .chart
        .series
        .first()
        .map(|s| s.data.iter().map(|p| p.value).collect::<Vec<_>>())
        .unwrap_or_default();
    if values.is_empty() {
        return;
    }
    let pad = 3i64;
    let (gx0, gy0, gx1, gy1) = (x0 + pad, y0 + pad, x1 - pad, y1 - pad);
    if gx1 <= gx0 || gy1 <= gy0 {
        return;
    }
    use crate::wo_chart_model::ChartKind as K;
    match chart.kind() {
        K::Column => draw_spark_columns(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Bar => draw_chart_bars(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Line => draw_spark_line(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Area => draw_chart_area(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Pie => draw_chart_pie(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Scatter => draw_chart_scatter(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Radar => draw_spark_line(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
        K::Doughnut => draw_chart_pie(buf, w, h, gx0, gy0, gx1, gy1, &values, accent),
    }
}

/// A bar chart's glyph: horizontal bars, one per value (OO's `bar` = horizontal).
fn draw_chart_bars(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    c: (u8, u8, u8),
) {
    let n = values.len();
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let scale = if max > 0.0 { max } else { 1.0 };
    let band = (y1 - y0) as f64 / n as f64;
    for (i, v) in values.iter().enumerate() {
        let by = y0 + (band * i as f64).round() as i64;
        let bh = (band.round() as i64).max(1).saturating_sub(1);
        let bw = ((x1 - x0) as f64 * (v / scale)).round() as i64;
        fill_rect(buf, w, h, x0, by, x0 + bw.max(1), (by + bh).min(y1), c);
    }
}

/// An area chart's glyph: the line, plus the fill under it (the series is the
/// region, not just the polyline).
fn draw_chart_area(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    c: (u8, u8, u8),
) {
    draw_spark_line(buf, w, h, x0, y0, x1, y1, values, c);
    let n = values.len();
    let min = values.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let span = (max - min).max(1.0);
    let iw = (x1 - x0) as f64;
    for px in 0..=(x1 - x0) {
        let t = if n <= 1 {
            0.0
        } else {
            px as f64 / iw * (n - 1) as f64
        };
        let i = t.floor() as usize;
        let j = (i + 1).min(n - 1);
        let frac = t - i as f64;
        let v = values[i] * (1.0 - frac) + values[j] * frac;
        let y = y1 - ((y1 - y0) as f64 * ((v - min) / span)).round() as i64;
        fill_rect(buf, w, h, x0 + px, y.max(y0), x0 + px, y1, c);
    }
}

/// A pie chart's glyph: a filled disc, wedges sized by the value shares
/// (alternating the accent and a lighter tint so the slices read).
fn draw_chart_pie(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    c: (u8, u8, u8),
) {
    let total: f64 = values.iter().sum();
    if total <= 0.0 {
        return;
    }
    let cx = (x0 + x1) as f64 / 2.0;
    let cy = (y0 + y1) as f64 / 2.0;
    let r = ((x1 - x0).min(y1 - y0)) as f64 / 2.0;
    let tint = (c.0.min(255 - 60) + 60, c.1.min(255 - 60) + 60, c.2.min(255 - 60) + 60);
    let two_pi = std::f64::consts::TAU;
    let mut bounds = Vec::new();
    let mut acc = 0.0;
    for v in values {
        bounds.push((acc / total, (acc + v) / total));
        acc += v;
    }
    let ri = r.round() as i64;
    for dy in -ri..=ri {
        for dx in -ri..=ri {
            let d2 = (dx * dx + dy * dy) as f64;
            if d2 > r * r {
                continue;
            }
            let mut ang = (-dy as f64).atan2(dx as f64); // 12 o'clock start, clockwise
            if ang < 0.0 {
                ang += two_pi;
            }
            let frac = ang / two_pi;
            let color = bounds
                .iter()
                .find(|(a, b)| frac >= *a && frac < *b)
                .map(|_| c)
                .unwrap_or(tint);
            let px = cx.round() as i64 + dx;
            let py = cy.round() as i64 + dy;
            put(buf, w, h, px, py, color);
        }
    }
}

/// A scatter chart's glyph: one 2×2 dot per value at its (index, value) spot.
fn draw_chart_scatter(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    c: (u8, u8, u8),
) {
    let n = values.len();
    let min = values.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let span = (max - min).max(1.0);
    let iw = (x1 - x0) as f64;
    for (i, v) in values.iter().enumerate() {
        let px = x0 + (if n <= 1 { iw / 2.0 } else { iw * i as f64 / (n - 1) as f64 }).round() as i64;
        let py = y1 - ((y1 - y0) as f64 * ((v - min) / span)).round() as i64;
        fill_rect(buf, w, h, px - 1, py - 1, px + 1, py + 1, c);
    }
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

/// An arbitrary 1px line (Bresenham) — the trace-arrow overlay's shafts. Inclusive in
/// both endpoints; clipping is `put`'s job.
fn line(buf: &mut [u8], w: u32, h: u32, x0: i64, y0: i64, x1: i64, y1: i64, c: (u8, u8, u8)) {
    let mut x = x0;
    let mut y = y0;
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        put(buf, w, h, x, y, c);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// The trace-arrow overlay: one arrow FROM a precedent/dependent cell TO the active
/// cell — a solid shaft with a solid arrowhead at the `to` end (Excel's audit arrows,
/// blue for precedents / red for dependents). Pure pixels: the arrows are the app's
/// render state ([`crate::ops::TraceOverlay`]); the DEPENDENCY GRAPH behind them is the
/// engine's (`wo_formula::dep_graph::DepGraph`, see `ops::trace_arrows`).
fn paint_trace_arrow(
    buf: &mut [u8],
    w: u32,
    h: u32,
    fx: i64,
    fy: i64,
    tx: i64,
    ty: i64,
    c: (u8, u8, u8),
) {
    if (fx, fy) == (tx, ty) {
        return;
    }
    // Shrink the shaft a little off each cell centre so the dot of the `from` cell and
    // the head of the arrow stay inside their cells.
    let (dx, dy) = (tx - fx, ty - fy);
    let len = ((dx * dx + dy * dy) as f64).sqrt().max(1.0);
    let (ux, uy) = (dx as f64 / len, dy as f64 / len);
    let sx = fx + (ux * 3.0).round() as i64;
    let sy = fy + (uy * 3.0).round() as i64;
    let ex = tx - (ux * 3.0).round() as i64;
    let ey = ty - (uy * 3.0).round() as i64;
    if (sx, sy) != (ex, ey) {
        line(buf, w, h, sx, sy, ex, ey, c);
    }
    // The head: two short barbs at ±135° off the shaft direction.
    let head = 5.0_f64;
    for sign in [-1.0, 1.0] {
        let hx = (ux * -0.7071 + uy * sign * 0.7071) * head;
        let hy = (uy * -0.7071 - ux * sign * 0.7071) * head;
        line(
            buf,
            w,
            h,
            ex,
            ey,
            ex + hx.round() as i64,
            ey + hy.round() as i64,
            c,
        );
    }
    // A 2×2 dot at the `from` end — the audited cell's anchor.
    fill_rect(buf, w, h, sx - 1, sy - 1, sx, sy, c);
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

/// Greedy word-wrap: split `text` into lines of at most `width` characters, breaking at
/// spaces when one exists, else mid-word (a URL has no mercy). The value always paints,
/// wrapped or hard-split — never silently dropped.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let mut word = word;
        // A word longer than the line fills whole lines by itself.
        while word.chars().count() > width {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            let cut_at = word
                .char_indices()
                .nth(width)
                .map(|(i, _)| i)
                .unwrap_or(word.len());
            lines.push(word[..cut_at].to_string());
            word = &word[cut_at..];
        }
        if cur.is_empty() {
            cur = word.to_string();
        } else if cur.chars().count() + 1 + word.chars().count() <= width {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    lines.push(cur);
    lines
}

/// An integer line from `(x0,y0)` to `(x1,y1)` — Bresenham, the raster's only curve.
fn line_seg(buf: &mut [u8], w: u32, h: u32, x0: i64, y0: i64, x1: i64, y1: i64, c: (u8, u8, u8)) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let (mut x, mut y) = (x0, y0);
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        put(buf, w, h, x, y, c);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// Map `value` within `[min,max]` to a pixel in `[lo,hi]` (reversed so max plots at `lo`).
fn plot_y(value: f64, min: f64, max: f64, lo: i64, hi: i64) -> i64 {
    if max <= min {
        return (lo + hi) / 2;
    }
    let k = (value - min) / (max - min);
    (hi as f64 - k * (hi - lo) as f64).round() as i64
}

/// A line sparkline: one polyline through the values, edge-to-edge across the cell.
fn draw_spark_line(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    c: (u8, u8, u8),
) {
    let n = values.len();
    let min = values.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let span = (x1 - x0).max(1);
    let mut prev: Option<(i64, i64)> = None;
    for (i, v) in values.iter().enumerate() {
        let px = x0 + if n == 1 {
            span / 2
        } else {
            (span as f64 * i as f64 / (n - 1) as f64).round() as i64
        };
        let py = plot_y(*v, min, max, y0, y1).clamp(y0, y1);
        if let Some((qx, qy)) = prev {
            line_seg(buf, w, h, qx, qy, px, py, c);
        }
        prev = Some((px, py));
    }
}

/// A column sparkline: one thin bar per value, height scaled to the value range.
fn draw_spark_columns(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    c: (u8, u8, u8),
) {
    let n = values.len() as i64;
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max).max(0.0);
    let min = values.iter().cloned().fold(f64::INFINITY, f64::min).min(0.0);
    let slot = ((x1 - x0 + 1) as f64 / n as f64).max(1.0);
    let bar = (slot as i64).max(1).min(4);
    let span = (y1 - y0).max(1);
    for (i, v) in values.iter().enumerate() {
        let bx = x0 + (slot * i as f64).round() as i64;
        let hh = if max > min {
            (((v - min) / (max - min)) * span as f64).round() as i64
        } else {
            span
        };
        let hh = hh.max(1);
        fill_rect(buf, w, h, bx, y1 - hh + 1, bx + bar - 1, y1, c);
    }
}

/// A win/loss sparkline: full-height bars, green above zero, red below, a mid-tick at zero.
fn draw_spark_winloss(
    buf: &mut [u8],
    w: u32,
    h: u32,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    values: &[f64],
    up: (u8, u8, u8),
    down: (u8, u8, u8),
) {
    let n = values.len() as i64;
    let slot = ((x1 - x0 + 1) as f64 / n as f64).max(1.0);
    let bar = (slot as i64).max(1).min(4);
    let mid = (y0 + y1) / 2;
    for (i, v) in values.iter().enumerate() {
        let bx = x0 + (slot * i as f64).round() as i64;
        if *v > 0.0 {
            fill_rect(buf, w, h, bx, y0, bx + bar - 1, mid, up);
        } else if *v < 0.0 {
            fill_rect(buf, w, h, bx, mid, bx + bar - 1, y1, down);
        } else {
            h_line(buf, w, h, mid, bx, bx + bar - 1, up);
        }
    }
}

/// Rasterize sheet `page` of `wb` into exactly `w×h` RGBA bytes — the [`PagePixels`]' shape.
/// The scale is DERIVED from `w` (canvas px per layout px), so the same function paints the
/// main canvas at any zoom and any thumbnail: change the target size, get that size.
pub fn sheet_rgba(
    wb: &Workbook,
    page: usize,
    w: u32,
    h: u32,
    view: &GridView,
    layer: &GridLayer,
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

    // Header bands: column letters + row numbers, light gray like every spreadsheet
    // chrome. The spec's layout `headings` checkbox hides them (the cells paint from the
    // top-left like a printout).
    if view.headings {
        fill_rect(&mut buf, w, h, 0, 0, w as i64 - 1, head_h, head_fill);
        fill_rect(&mut buf, w, h, 0, 0, head_w, h as i64 - 1, head_fill);
    }
    let scale = (sx.round() as i64).clamp(1, 3);
    if view.headings {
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
        let wrapped = layer.wrapped.contains(&(page, r, c));
        let ty = (y0 + y1) / 2 - (5 * scale) / 2;
        if wrapped {
            // Wrap: re-flow the value onto the lines that fit the cell's width, then draw
            // them from the top down (lines past the cell's height clip honestly — the
            // cell is only so tall, exactly like a real grid without row auto-fit).
            let lines = wrap_text(&cell.raw, max_chars);
            for (i, line) in lines.iter().enumerate() {
                let ly = y0 + pad + (i as i64) * (6 * scale);
                if ly + 5 * scale > y1 {
                    break;
                }
                let lx = match cell.style.horizontal_align.as_deref() {
                    Some("center") => (x0 + x1) / 2 - (4 * scale * line.chars().count() as i64 - scale) / 2,
                    Some("right") => x1 - pad - (4 * scale * line.chars().count() as i64 - scale),
                    _ => x0 + pad,
                };
                draw_text_at(&mut buf, w, h, line, lx, ly, scale, ink);
                if cell.style.bold.unwrap_or(false) {
                    draw_text_at(&mut buf, w, h, line, lx + 1, ly, scale, ink);
                }
            }
            continue;
        }
        let text: String = cell.raw.chars().take(max_chars).collect();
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

    // Sparklines: the app's value charts, drawn INSIDE their target cell (over the cell's
    // own text — the chart is the point of the cell), before the selection boxes.
    let spark_c = parse_color("#2e75b6").expect("spark line color parses");
    let up_c = parse_color("#548235").expect("spark up color parses");
    let down_c = parse_color("#c00000").expect("spark down color parses");
    for spark in &layer.sparks {
        if spark.sheet != page {
            continue;
        }
        let values = crate::ops::spark_values(sheet, spark.src);
        if values.is_empty() {
            continue;
        }
        let (r, c) = spark.at;
        let x0 = head_w + (c as f64 * COL_W * sx).round() as i64 + 1;
        let y0 = head_h + (r as f64 * ROW_H * sy).round() as i64 + 1;
        let x1 = head_w + ((c + 1) as f64 * COL_W * sx).round() as i64 - 2;
        let y1 = head_h + ((r + 1) as f64 * ROW_H * sy).round() as i64 - 2;
        if x1 <= x0 || y1 <= y0 {
            continue; // a thumbnail too small to chart still paints the rest honestly
        }
        match spark.kind {
            SparkKind::Line => draw_spark_line(&mut buf, w, h, x0, y0, x1, y1, &values, spark_c),
            SparkKind::Column => {
                draw_spark_columns(&mut buf, w, h, x0, y0, x1, y1, &values, spark_c)
            }
            SparkKind::WinLoss => {
                draw_spark_winloss(&mut buf, w, h, x0, y0, x1, y1, &values, up_c, down_c)
            }
        }
    }

    // The sheet's object layer: the session charts float at their anchors,
    // painted in LIST order — the list order IS the draw order (index 0 = back).
    // Each box fills opaquely, so where boxes overlap the higher z covers the
    // lower: a z-move is a pixel claim, pinned by the host tests below.
    let page_charts: Vec<&crate::charts::SheetChart> = layer
        .charts
        .iter()
        .filter(|c| c.sheet == page)
        .collect();
    for chart in page_charts {
        let (r1, c1, r2, c2) = crate::charts::chart_box(chart.anchor);
        let x0 = head_w + (c1 as f64 * COL_W * sx).round() as i64;
        let y0 = head_h + (r1 as f64 * ROW_H * sy).round() as i64;
        let x1 = head_w + ((c2 + 1) as f64 * COL_W * sx).round() as i64;
        let y1 = head_h + ((r2 + 1) as f64 * ROW_H * sy).round() as i64;
        let selected = layer.chart_sel.contains(&chart.id);
        paint_chart(&mut buf, w, h, x0, y0, x1, y1, chart, selected, sel_c);
    }

    // The formula-audit overlay (Formula ▸ Trace Precedents / Trace Dependents): one
    // arrow per dependency edge of the ACTIVE cell, painted on the sheet it was traced
    // on and nowhere else. Blue = precedents (the cells the formula reads), red =
    // dependents (the formulas that read the cell) — Excel's audit convention.
    if let Some(trace) = &layer.trace {
        if trace.sheet == page {
            let c = match trace.kind {
                crate::ops::TraceKind::Precedents => parse_color("#1a73e8"),
                crate::ops::TraceKind::Dependents => parse_color("#c00000"),
            }
            .expect("trace color parses");
            let centre = |(r, c0): (u32, u32)| {
                (
                    head_w + ((c0 as f64 + 0.5) * COL_W * sx).round() as i64,
                    head_h + ((r as f64 + 0.5) * ROW_H * sy).round() as i64,
                )
            };
            let (tx, ty) = centre(trace.anchor);
            for arrow in &trace.arrows {
                let (fx, fy) = centre(arrow.from);
                paint_trace_arrow(&mut buf, w, h, fx, fy, tx, ty, c);
            }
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
            headings: true,
        };
        let (lw, lh) = layout_size(&wb.sheets[0]);
        let (w, h) = (lw as u32, lh as u32);
        let rgba = sheet_rgba(&wb, 0, w, h, &view, &GridLayer::default()).expect("paints");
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
            headings: true,
        };
        let with_grid = GridView {
            active: (0, 0),
            range: None,
            gridlines: true,
            headings: true,
        };
        let a = sheet_rgba(&wb, 0, w, h, &no_grid, &GridLayer::default()).expect("paints");
        let b = sheet_rgba(&wb, 0, w, h, &with_grid, &GridLayer::default()).expect("paints");
        assert_ne!(a, b, "gridlines change the raster");
        assert!(sheet_rgba(&wb, 9, w, h, &no_grid, &GridLayer::default())
            .expect_err("no sheet 10")
            .contains("no sheet"));
        assert!(sheet_rgba(&wb, 0, 0, 10, &no_grid, &GridLayer::default())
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
            headings: true,
        };
        let rgba = sheet_rgba(&wb, 0, 320, 160, &view, &GridLayer::default()).expect("paints");
        assert_eq!(rgba.len(), 320 * 160 * 4);
        let non_white = rgba.chunks_exact(4).filter(|p| p[0] != 255).count();
        assert!(non_white > 50, "a thumbnail is not blank ({non_white})");
    }

    // ── the chart object layer ──────────────────────────────────────────────

    use crate::wo_chart_model::{Chart, ChartKind};

    /// A numeric sheet + one chart (the object layer's fixture).
    fn chart_at(kind: ChartKind, anchor: (u32, u32)) -> crate::charts::SheetChart {
        let mut s = Sheet::new("S");
        s.set_cell(0, 0, Cell::with_text("v"));
        for r in 1..4u32 {
            s.set_cell(r, 0, Cell::with_num(f64::from(r + 1)));
        }
        crate::charts::SheetChart::for_range(&s, 0, kind, anchor, (0, 0, 3, 0), "t")
    }

    /// The pixel at device `(x, y)` of a full-scale paint (sx = sy = 1).
    fn px_at(rgba: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as u32 * w + x as u32) as usize * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    fn cell_x(c: u32) -> i64 {
        (HEAD_W + f64::from(c) * COL_W).round() as i64
    }

    fn cell_y(r: u32) -> i64 {
        (HEAD_H + f64::from(r) * ROW_H).round() as i64
    }

    fn full_scale(wb: &Workbook, layer: &GridLayer) -> (Vec<u8>, u32, u32) {
        let (lw, lh) = layout_size(&wb.sheets[0]);
        let (w, h) = (lw as u32, lh as u32);
        let view = GridView { active: (20, 10), range: None, gridlines: false, headings: true };
        (sheet_rgba(wb, 0, w, h, &view, layer).expect("paints"), w, h)
    }

    #[test]
    fn a_chart_paints_opaquely_at_its_anchor_and_each_kind_paints_its_glyph() {
        let mut wb = Workbook::default();
        wb.add_sheet(Sheet::new("S"));
        for (kind, label) in [
            (ChartKind::Column, "column"),
            (ChartKind::Bar, "bar"),
            (ChartKind::Line, "line"),
            (ChartKind::Area, "area"),
            (ChartKind::Pie, "pie"),
            (ChartKind::Scatter, "scatter"),
        ] {
            let chart = chart_at(kind, (0, 0));
            let layer = GridLayer { charts: vec![chart.clone()], chart_sel: vec![], ..Default::default() };
            let (rgba, w, _h) = full_scale(&wb, &layer);
            let accent = chart_accent(kind);
            // The border: the box's top edge at the anchor is the accent.
            let border = px_at(&rgba, w, cell_x(0) + 10, cell_y(0));
            assert_eq!(
                [border[0], border[1], border[2]],
                [accent.0, accent.1, accent.2],
                "{label}: the chart box border is the kind accent at the anchor"
            );
            // The glyph: accent ink INSIDE the box (pad from the border).
            let ink = (1..(COL_W as i64 * 4) - 2)
                .flat_map(|dx| (1..(ROW_H as i64 * 8) - 2).map(move |dy| (dx, dy)))
                .filter(|(dx, dy)| {
                    let p = px_at(&rgba, w, cell_x(0) + dx, cell_y(0) + dy);
                    [p[0], p[1], p[2]] == [accent.0, accent.1, accent.2]
                })
                .count();
            assert!(ink > 10, "{label}: the glyph paints accent ink inside the box ({ink})");
        }
    }

    #[test]
    fn the_draw_order_is_the_paint_order_where_boxes_overlap_a_z_move_flips_ink() {
        let mut wb = Workbook::default();
        wb.add_sheet(Sheet::new("S"));
        let col = chart_at(ChartKind::Column, (0, 0)); // box A1:D8
        let line = chart_at(ChartKind::Line, (2, 2)); // box C3:F10 — overlaps C3:D8
        let line_accent = chart_accent(ChartKind::Line);
        // The overlap sample: C3's TOP border over column D — inside A1's box.
        let (x, y) = (cell_x(3) + 10, cell_y(2));
        // Line chart on top (later in the list): its border shows there.
        let top = GridLayer { charts: vec![col.clone(), line.clone()], chart_sel: vec![], ..Default::default() };
        let (rgba, w, _) = full_scale(&wb, &top);
        let sample = px_at(&rgba, w, x, y);
        assert_eq!(
            [sample[0], sample[1], sample[2]],
            [line_accent.0, line_accent.1, line_accent.2],
            "the LATER list entry paints over the earlier one in the overlap"
        );
        // The z-order flipped (a send-backward on the line chart): the column
        // chart paints LAST now, its opaque box erases the line chart's border
        // from the overlap.
        let flipped = GridLayer { charts: vec![line.clone(), col.clone()], chart_sel: vec![], ..Default::default() };
        let (rgba, w, _) = full_scale(&wb, &flipped);
        let p = px_at(&rgba, w, x, y);
        assert_ne!(
            [p[0], p[1], p[2]],
            [line_accent.0, line_accent.1, line_accent.2],
            "after the flip the line chart's border is COVERED in the overlap"
        );
        assert_eq!([p[0], p[1], p[2]], [255, 255, 255], "the column chart's opaque box won");
    }

    #[test]
    fn charts_on_other_pages_do_not_paint_here_and_a_selection_gets_a_double_border() {
        let mut wb = Workbook::default();
        wb.add_sheet(Sheet::new("S"));
        wb.add_sheet(Sheet::new("T"));
        let chart = chart_at(ChartKind::Column, (0, 0));
        let id = chart.id;
        let sel_blue = parse_color("#2b579a").expect("sel color parses");
        // A sheet-2 chart never paints page 1.
        let elsewhere = GridLayer {
            charts: vec![{
                let mut c = chart.clone();
                c.sheet = 1;
                c
            }],
            chart_sel: vec![id],
            ..Default::default()
        };
        let (rgba, w, _) = full_scale(&wb, &elsewhere);
        let interior = px_at(&rgba, w, cell_x(1) + 30, cell_y(1) + 10);
        assert_eq!(
            [interior[0], interior[1], interior[2]],
            [255, 255, 255],
            "sheet 2's chart is not on page 1 (where its box would be: blank grid)"
        );
        // Selected: the double border — both the box edge and its inset are the
        // selection blue.
        let selected = GridLayer { charts: vec![chart.clone()], chart_sel: vec![id], ..Default::default() };
        let (rgba, w, _) = full_scale(&wb, &selected);
        let outer = px_at(&rgba, w, cell_x(0) + 10, cell_y(0));
        let inner = px_at(&rgba, w, cell_x(0) + 10, cell_y(0) + 1);
        assert_eq!([outer[0], outer[1], outer[2]], [sel_blue.0, sel_blue.1, sel_blue.2], "the selected chart's outer border");
        assert_eq!([inner[0], inner[1], inner[2]], [sel_blue.0, sel_blue.1, sel_blue.2], "the selected chart's inner border");
        // Unselected: the inset is the white fill, not a border.
        let plain = GridLayer { charts: vec![chart.clone()], chart_sel: vec![], ..Default::default() };
        let (rgba, w, _) = full_scale(&wb, &plain);
        let inner = px_at(&rgba, w, cell_x(0) + 10, cell_y(0) + 1);
        let outer = px_at(&rgba, w, cell_x(0) + 10, cell_y(0));
        assert_eq!(
            [inner[0], inner[1], inner[2]],
            [255, 255, 255],
            "an unselected chart has a single border"
        );
        let ca = chart_accent(ChartKind::Column);
        assert_eq!([outer[0], outer[1], outer[2]], [ca.0, ca.1, ca.2]);
    }
}

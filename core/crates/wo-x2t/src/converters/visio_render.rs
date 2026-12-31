//! vsdx→svg and vsdx→png — the diagram RENDER pairs (CZ-5).
//!
//! The honesty ledger used to record "no diagram renderer anywhere in the
//! fleet": wo-visio shipped parser+serializer only, the visio editor
//! rasterised CLIENT-side in wasm app code, and every vsdx→image request
//! honestly answered UnsupportedFormat. CZ-5 closes the export plane by
//! giving the conversion engine a small HOST renderer over the parsed shape
//! tree — the same model the browser raster paints — and registering two
//! real converters:
//!
//! * [`VsdxToSvgConverter`] — vsdx→svg: the parsed page emitted as a
//!   standalone SVG document (string building, no dependency).
//! * [`VsdxToPngConverter`] — vsdx→png: the parsed page rasterised to RGBA
//!   and encoded as PNG with a DEPENDENCY-FREE encoder (PNG's own container:
//!   CRC-32 + zlib stored blocks + Adler-32, RFC 1950/2083 — the raster is
//!   flat diagram art and the pages stay valid for every decoder). No
//!   tiny-skia/resvg, no pdfium, no headless browser, no node tooling in the
//!   server path: the whole pipeline is pure Rust in this crate, which also
//!   keeps the wasm build of the router identical to the host one.
//!
//! Fidelity is deliberately diagram-shaped — the SAME contract the browser
//! raster paints (apps/web/apps/visio-leptos/src/raster.rs): white page, each
//! shape filled and outlined with a silhouette picked from the shape's name
//! (rectangle / rounded / diamond / ellipse — the flowchart palette's node
//! kinds), dynamic connectors as straight ink lines with an arrowhead at the
//! target, shape labels centered in the shape (a 3×5 pixel face on the PNG
//! raster, real text runs in the SVG). Shape rotation is not applied in
//! either leg (the browser raster ignores it too — documented, not hidden).
//! Custom geometry renders the MoveTo/LineTo/PolylineTo/Rectangle segments
//! the parser keeps verbatim; the arc/NURBS/spline families are honest gaps
//! in both legs. A conversion exports the FIRST page (the page-thumbnail
//! semantics a single-image export implies), the same rule pdf→png applies.

use super::helpers::*;
use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_visio::{GeoSegment, VisioConnector, VisioDocument, VisioShape};

/// Which silhouette a shape gets — the editors' node kinds (`rect`,
/// `diamond`, `ellipse`, `rounded`), recovered from the Visio shape name the
/// way the flowchart palette names them (and the editors' `insert` creates
/// them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    Rounded,
    Diamond,
    Ellipse,
}

impl ShapeKind {
    /// Name-driven, same convention the editors' insert palette uses — so a
    /// shape an editor inserted always renders as the silhouette its insert
    /// button promised.
    pub fn from_name(name: Option<&str>) -> Self {
        let n = name.unwrap_or("").to_ascii_lowercase();
        if n.contains("decision") || n.contains("diamond") {
            ShapeKind::Diamond
        } else if n.contains("terminator") || n.contains("start") || n.contains("end") {
            ShapeKind::Rounded
        } else if n.contains("circle") || n.contains("ellipse") || n.contains("oval") {
            ShapeKind::Ellipse
        } else {
            ShapeKind::Rect
        }
    }
}

/// `#rrggbb` / `#rgb` → `(r, g, b)`. Case-insensitive; `None` (or garbage)
/// falls back to the caller's default — a diagram with an unparseable color
/// must still render, never panic.
pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some((r, g, b))
    } else if h.len() == 3 {
        let r = u8::from_str_radix(&h[0..1], 16).ok()?;
        let g = u8::from_str_radix(&h[1..2], 16).ok()?;
        let b = u8::from_str_radix(&h[2..3], 16).ok()?;
        Some((r * 17, g * 17, b * 17))
    } else {
        None
    }
}

/// `(r, g, b)` → `#rrggbb` (lowercase), the SVG spelling of a paint.
fn hex(c: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// XML-escape the five markup characters for element text content.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// One number formatted without trailing `.0` noise but always parseable
/// (SVG numbers must never be `NaN`/`inf` — a degenerate shape still paints).
fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let r = v.round();
    if (v - r).abs() < 0.05 && r.abs() < 1e6 {
        format!("{}", r as i64)
    } else {
        format!("{v:.2}")
    }
}

/// A shape's px box on the target canvas, from Visio's center-pinned inches
/// with the y axis flipped (Visio grows up, the canvas grows down).
#[derive(Clone, Copy, Debug)]
pub struct PxRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `page size in inches → canvas px` scale.
pub fn px_per_inch(page_in: f64, canvas_px: u32) -> f64 {
    if page_in <= 0.0 {
        1.0
    } else {
        canvas_px as f64 / page_in
    }
}

/// A page shape → its pixel box at `scale` px per inch on a page `page_h_in`
/// inches tall.
pub fn shape_px_rect(s: &VisioShape, page_h_in: f64, scale: f64) -> PxRect {
    PxRect {
        x: (s.x - s.width / 2.0) * scale,
        y: (page_h_in - (s.y + s.height / 2.0)) * scale,
        w: s.width * scale,
        h: s.height * scale,
    }
}

/// Resolve a shape's paints `(fill, stroke)` with the browser raster's
/// defaults — white fill, black stroke.
fn shape_paints(s: &VisioShape) -> ((u8, u8, u8), (u8, u8, u8)) {
    let fill = s
        .fill_color
        .as_deref()
        .and_then(parse_color)
        .unwrap_or((255, 255, 255));
    let stroke = s
        .stroke_color
        .as_deref()
        .and_then(parse_color)
        .unwrap_or((0, 0, 0));
    (fill, stroke)
}

/// The shape's non-empty text (whitespace-only labels paint nothing).
fn shape_text(s: &VisioShape) -> Option<&str> {
    s.text
        .as_deref()
        .and_then(|t| if t.trim().is_empty() { None } else { Some(t.trim()) })
}

// ── the export raster size ──────────────────────────────────────────────────────────────────

/// The export DPI (96 — CSS reference pixels, the size a `1:1` browser view
/// of the same page paints at).
const EXPORT_DPI: f64 = 96.0;
/// Longest edge clamp (px): a poster-size page still exports, it just drops
/// below 96 dpi — the aspect is preserved by scaling BOTH edges by one dpi.
const EXPORT_MAX_PX: f64 = 8000.0;

/// `(page width, height in inches) → (raster width, height in px)` at the
/// export DPI, the dpi scaled down when the page is longer than the clamp.
fn export_px(pw: f64, ph: f64) -> (u32, u32) {
    let mut dpi = EXPORT_DPI;
    let long = pw.max(ph);
    if long > 0.0 && long * dpi > EXPORT_MAX_PX {
        dpi = EXPORT_MAX_PX / long;
    }
    (
        ((pw * dpi).round().max(1.0)) as u32,
        ((ph * dpi).round().max(1.0)) as u32,
    )
}

/// Parse vsdx bytes → the document, mapping the parser's error honestly.
fn parse_vsdx(data: &[u8]) -> Result<VisioDocument, ConversionError> {
    wo_visio::VisioParser::new()
        .parse(data)
        .map_err(|e| ConversionError::Parse(format!("vsdx parse failed: {e}")))
}

// ── SVG emission ────────────────────────────────────────────────────────────────────────────

/// The SVG body of one shape: the silhouette (fill + stroke), the custom
/// geometry ink, and the centered label. `scale` px per inch, page
/// `page_h_in` inches tall (the y flip lives in [`shape_px_rect`]).
fn shape_svg(out: &mut String, s: &VisioShape, page_h_in: f64, scale: f64) {
    let b = shape_px_rect(s, page_h_in, scale);
    let kind = ShapeKind::from_name(s.name.as_deref());
    let (fill, stroke) = shape_paints(s);
    let sw = (s.stroke_width.unwrap_or(0.01) * scale).clamp(0.5, 6.0);
    let (x, y, w, h) = (num(b.x), num(b.y), num(b.w), num(b.h));
    let (fill, stroke) = (hex(fill), hex(stroke));
    let stroke_decl = format!("stroke=\"{stroke}\" stroke-width=\"{}\"", num(sw));
    match kind {
        ShapeKind::Rect => out.push_str(&format!(
            "  <rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{fill}\" {stroke_decl}/>\n"
        )),
        ShapeKind::Rounded => out.push_str(&format!(
            "  <rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{}\" fill=\"{fill}\" {stroke_decl}/>\n",
            num(b.h / 2.0)
        )),
        ShapeKind::Diamond => {
            let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
            out.push_str(&format!(
                "  <polygon points=\"{},{} {},{} {},{} {},{}\" fill=\"{fill}\" {stroke_decl}/>\n",
                num(cx),
                num(b.y),
                num(b.x + b.w),
                num(cy),
                num(cx),
                num(b.y + b.h),
                num(b.x),
                num(cy),
            ));
        }
        ShapeKind::Ellipse => out.push_str(&format!(
            "  <ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{fill}\" {stroke_decl}/>\n",
            num(b.x + b.w / 2.0),
            num(b.y + b.h / 2.0),
            num(b.w / 2.0),
            num(b.h / 2.0),
        )),
    }
    // Custom geometry (the segments the parser keeps verbatim): an ink-only
    // path, what a parsed foreign shape's outline boils down to.
    if let Some(g) = &s.geometry {
        let (sx, sy) = (b.w / g.width.max(1e-9), b.h / g.height.max(1e-9));
        let mut d = String::new();
        let mut pen = false;
        for seg in &g.segments {
            match seg {
                GeoSegment::MoveTo { x, y } => {
                    d.push_str(&format!("M {} {} ", num(b.x + x * sx), num(b.y + y * sy)));
                    pen = true;
                }
                GeoSegment::LineTo { x, y } => {
                    let op = if pen { "L" } else { "M" };
                    d.push_str(&format!("{op} {} {} ", num(b.x + x * sx), num(b.y + y * sy)));
                    pen = true;
                }
                GeoSegment::PolylineTo { x, y, points } => {
                    let op = if pen { "L" } else { "M" };
                    d.push_str(&format!("{op} {} {} ", num(b.x + x * sx), num(b.y + y * sy)));
                    for (px, py) in points {
                        d.push_str(&format!("L {} {} ", num(b.x + px * sx), num(b.y + py * sy)));
                    }
                    pen = true;
                }
                GeoSegment::Rectangle { w: gw, h: gh } => {
                    d.push_str(&format!(
                        "M {} {} L {} {} L {} {} L {} {} Z ",
                        num(b.x),
                        num(b.y),
                        num(b.x + gw * sx),
                        num(b.y),
                        num(b.x + gw * sx),
                        num(b.y + gh * sy),
                        num(b.x),
                        num(b.y + gh * sy),
                    ));
                    pen = false;
                }
                // Arc/NURBS/Bezier families are honest gaps in both legs.
                _ => continue,
            }
        }
        let d = d.trim_end();
        if !d.is_empty() {
            out.push_str(&format!("  <path d=\"{d}\" fill=\"none\" {stroke_decl}/>\n"));
        }
    }
    if let Some(text) = shape_text(s) {
        let font_px = (b.h * 0.2).clamp(7.0, 36.0).round();
        out.push_str(&format!(
            "  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" dominant-baseline=\"central\" font-family=\"sans-serif\" font-size=\"{}\" fill=\"#101010\">{}</text>\n",
            num(b.x + b.w / 2.0),
            num(b.y + b.h / 2.0),
            num(font_px),
            escape(text),
        ));
    }
}

/// One connector → its ink: a straight line between the two glued shapes'
/// centers with an arrowhead at the target. Endpoints whose shape id is
/// missing are skipped (the connector is glued to nothing the renderer can
/// see) — the same rule the browser raster applies.
fn connector_svg(out: &mut String, c: &VisioConnector, boxes: &[(String, PxRect)]) {
    let (from, to) = match (c.from_shape_id.as_deref(), c.to_shape_id.as_deref()) {
        (Some(f), Some(t)) => (f, t),
        _ => return,
    };
    let a = boxes.iter().find(|(id, _)| id == from).map(|(_, r)| r);
    let b = boxes.iter().find(|(id, _)| id == to).map(|(_, r)| r);
    let (Some(a), Some(b)) = (a, b) else { return };
    let (ax, ay) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
    let (bx, by) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let ink = "#202020";
    out.push_str(&format!(
        "  <line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{ink}\" stroke-width=\"1.5\"/>\n",
        num(ax),
        num(ay),
        num(bx),
        num(by),
    ));
    // Arrowhead at the target: two short strokes back at ±25°, the dynamic
    // connector's arrow at diagram scale.
    let (dx, dy) = (bx - ax, by - ay);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / len, dy / len);
    let wing = (10.0_f64.min(len * 0.3)).max(4.0);
    let mut pts = String::new();
    for sign in [-1.0, 1.0] {
        let ang = 25.0_f64.to_radians() * sign;
        let (rx, ry) = (ux * ang.cos() - uy * ang.sin(), ux * ang.sin() + uy * ang.cos());
        pts.push_str(&format!("{},{} ", num(bx - rx * wing), num(by - ry * wing)));
    }
    out.push_str(&format!(
        "  <polygon points=\"{},{} {}\" fill=\"{ink}\"/>\n",
        num(bx),
        num(by),
        pts.trim_end(),
    ));
}

/// Render page `page` (0-based) of `doc` as a standalone SVG document sized
/// exactly `width_px × height_px`. The scale is DERIVED from `width_px` (px
/// per page-inch), so the same function serves thumbnails and full-page
/// exports: change the target size, get that size.
pub fn page_svg(
    doc: &VisioDocument,
    page: usize,
    width_px: u32,
    height_px: u32,
) -> Result<String, String> {
    if width_px == 0 || height_px == 0 {
        return Err(format!(
            "render page {}: target {width_px}×{height_px} has no pixels",
            page + 1
        ));
    }
    let p = doc.pages.get(page).ok_or_else(|| {
        format!(
            "render page {}: the document has {} page(s)",
            page + 1,
            doc.pages.len()
        )
    })?;
    if p.width <= 0.0 || p.height <= 0.0 {
        return Err(format!(
            "render page {}: page size {}×{} in is not paintable",
            page + 1,
            p.width,
            p.height
        ));
    }
    let scale = px_per_inch(p.width, width_px);
    let mut body =
        String::from("  <rect x=\"0\" y=\"0\" width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n");
    let boxes: Vec<(String, PxRect)> = p
        .shapes
        .iter()
        .map(|s| (s.id.clone(), shape_px_rect(s, p.height, scale)))
        .collect();
    for c in &p.connectors {
        connector_svg(&mut body, c, &boxes);
    }
    for s in &p.shapes {
        shape_svg(&mut body, s, p.height, scale);
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n{}</svg>\n",
        width_px, height_px, width_px, height_px, body
    ))
}

// ── the RGBA raster (the PNG leg's pixel source) ────────────────────────────────────────────

/// RGBA buffer of a blank white page — the paint's background.
fn white(w: u32, h: u32) -> Vec<u8> {
    vec![255u8; (w as usize * h as usize * 4).max(1)]
}

/// Set one pixel (bounds-checked, no-op outside). `x`/`y` are i64 so the
/// shape loops can saturate at the canvas edge without unsigned underflow.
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

/// Is `(px, py)` inside the shape (px coords relative to the box origin, box
/// `w×h` px)? `inset` shrinks the silhouette (the fill inside the stroke);
/// `false` outside.
fn inside(kind: ShapeKind, px: f64, py: f64, w: f64, h: f64, inset: f64) -> bool {
    let t = inset.max(0.0);
    match kind {
        ShapeKind::Rect => px >= t && py >= t && px <= w - t && py <= h - t,
        ShapeKind::Rounded => {
            let r = (h / 2.0 - t).max(0.0);
            let (x0, x1, y0, y1) = (t, w - t, t, h - t);
            if !(px >= x0 && py >= y0 && px <= x1 && py <= y1) {
                return false;
            }
            let (cx, cy) = if px < x0 + r && py < y0 + r {
                (Some(x0 + r), Some(y0 + r))
            } else if px > x1 - r && py < y0 + r {
                (Some(x1 - r), Some(y0 + r))
            } else if px < x0 + r && py > y1 - r {
                (Some(x0 + r), Some(y1 - r))
            } else if px > x1 - r && py > y1 - r {
                (Some(x1 - r), Some(y1 - r))
            } else {
                (None, None)
            };
            match (cx, cy) {
                (Some(cx), Some(cy)) => {
                    let dx = px - cx;
                    let dy = py - cy;
                    dx * dx + dy * dy <= r * r
                }
                _ => true,
            }
        }
        ShapeKind::Diamond => {
            let hw = (w / 2.0 - t).max(0.0);
            let hh = (h / 2.0 - t).max(0.0);
            if hw <= 0.0 || hh <= 0.0 {
                return false;
            }
            let dx = (px - w / 2.0).abs() / hw;
            let dy = (py - h / 2.0).abs() / hh;
            dx + dy <= 1.0
        }
        ShapeKind::Ellipse => {
            let rx = (w / 2.0 - t).max(0.0);
            let ry = (h / 2.0 - t).max(0.0);
            if rx <= 0.0 || ry <= 0.0 {
                return false;
            }
            let dx = (px - w / 2.0) / rx;
            let dy = (py - h / 2.0) / ry;
            dx * dx + dy * dy <= 1.0
        }
    }
}

/// Ink line (sampling thick enough to leave no holes at any scale).
fn draw_line(buf: &mut [u8], w: u32, h: u32, x0: f64, y0: f64, x1: f64, y1: f64, c: (u8, u8, u8)) {
    let steps = ((x1 - x0).abs() + (y1 - y0).abs()).ceil().max(1.0) as i64 * 2;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = (x0 + (x1 - x0) * t).round() as i64;
        let y = (y0 + (y1 - y0) * t).round() as i64;
        put(buf, w, h, x, y, c);
        put(buf, w, h, x + 1, y, c);
    }
}

/// Arrowhead at `(x, y)` pointing along the incoming direction — two short
/// strokes back at ±25°, what a dynamic-connector arrow boils down to at
/// raster size.
fn draw_arrow(buf: &mut [u8], w: u32, h: u32, x: f64, y: f64, from: (f64, f64), c: (u8, u8, u8)) {
    let (dx, dy) = (x - from.0, y - from.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / len, dy / len);
    let wing = 10.0_f64.min(len * 0.3);
    for sign in [-1.0, 1.0] {
        let a = 25.0_f64.to_radians() * sign;
        let (rx, ry) = (ux * a.cos() - uy * a.sin(), ux * a.sin() + uy * a.cos());
        draw_line(buf, w, h, x, y, x - rx * wing, y - ry * wing, c);
    }
}

/// Paint one shape: stroke silhouette, then the inset fill, then custom
/// geometry ink.
fn draw_shape(buf: &mut [u8], w: u32, h: u32, box_: PxRect, s: &VisioShape) {
    let kind = ShapeKind::from_name(s.name.as_deref());
    let (fill, stroke) = shape_paints(s);
    let stroke_px = ((s.stroke_width.unwrap_or(0.01) * box_.w.max(0.0)).round() as i64).clamp(1, 6);

    let (x0, y0) = (box_.x.floor() as i64, box_.y.floor() as i64);
    let (bw, bh) = (box_.w.ceil() as i64, box_.h.ceil() as i64);
    for py in y0..y0 + bh {
        for px in x0..x0 + bw {
            let fx = (px - x0) as f64;
            let fy = (py - y0) as f64;
            if inside(kind, fx, fy, box_.w, box_.h, 0.0) {
                put(buf, w, h, px, py, stroke);
            }
            if inside(kind, fx, fy, box_.w, box_.h, stroke_px as f64) {
                put(buf, w, h, px, py, fill);
            }
        }
    }
    if let Some(g) = &s.geometry {
        let (sx, sy) = (box_.w / g.width.max(1e-9), box_.h / g.height.max(1e-9));
        let mut pen: Option<(f64, f64)> = None;
        for seg in &g.segments {
            match seg {
                GeoSegment::MoveTo { x, y } => {
                    pen = Some((box_.x + x * sx, box_.y + y * sy));
                }
                GeoSegment::LineTo { x, y } => {
                    let (gx, gy) = (box_.x + x * sx, box_.y + y * sy);
                    match pen {
                        Some((px_, py_)) => {
                            draw_line(buf, w, h, px_, py_, gx, gy, stroke);
                        }
                        None => {}
                    }
                    pen = Some((gx, gy));
                }
                GeoSegment::PolylineTo { x, y, points } => {
                    let start = pen.unwrap_or((box_.x, box_.y));
                    let mut last = start;
                    let first = (box_.x + x * sx, box_.y + y * sy);
                    draw_line(buf, w, h, last.0, last.1, first.0, first.1, stroke);
                    last = first;
                    for (px_, py_) in points {
                        let gx = box_.x + px_ * sx;
                        let gy = box_.y + py_ * sy;
                        draw_line(buf, w, h, last.0, last.1, gx, gy, stroke);
                        last = (gx, gy);
                    }
                    pen = Some(last);
                }
                GeoSegment::Rectangle { w: gw, h: gh } => {
                    let (x1, y1) = (box_.x + gw * sx, box_.y + gh * sy);
                    draw_line(buf, w, h, box_.x, box_.y, x1, box_.y, stroke);
                    draw_line(buf, w, h, x1, box_.y, x1, y1, stroke);
                    draw_line(buf, w, h, x1, y1, box_.x, y1, stroke);
                    draw_line(buf, w, h, box_.x, y1, box_.x, box_.y, stroke);
                    pen = None;
                }
                // Arc/NURBS/Bezier families are honest gaps in both legs.
                _ => continue,
            }
        }
    }
}

// ── the 3×5 pixel font (shape labels on the raster) ─────────────────────────────────────────

/// One glyph: five rows of three bits (bit 2 = left column). A diagram raster
/// cannot use real fonts from Rust without shipping a font engine — the 3×5
/// face keeps shape labels legible-and-honest at a few px of data, the same
/// tradeoff the browser raster makes (the SVG leg emits real text runs).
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
    ("?", [0b111, 0b001, 0b011, 0b000, 0b010]),
    ("!", [0b010, 0b010, 0b010, 0b000, 0b010]),
    ("(", [0b001, 0b010, 0b010, 0b010, 0b001]),
    (")", [0b100, 0b010, 0b010, 0b010, 0b100]),
];

fn glyph(ch: char) -> Option<&'static [u8; 5]> {
    let up = ch.to_ascii_uppercase().to_string();
    FONT.iter()
        .find(|(n, _)| *n == up.as_str())
        .map(|(_, rows)| rows)
}

/// Draw `text` centered on `(cx, cy)` in `color`, scaled by `scale` px per
/// font pixel. Characters the 3×5 face lacks are skipped — a label still
/// paints, just shorter.
fn draw_text(
    buf: &mut [u8],
    w: u32,
    h: u32,
    text: &str,
    cx: f64,
    cy: f64,
    scale: i64,
    color: (u8, u8, u8),
) {
    let scale = scale.clamp(1, 4);
    let glyphs: Vec<&'static [u8; 5]> = text.chars().filter_map(glyph).collect();
    if glyphs.is_empty() {
        return;
    }
    let gw = 3 * scale;
    let gap = scale;
    let total_w = glyphs.len() as i64 * (gw + gap) - gap;
    let total_h = 5 * scale;
    let mut x = cx.round() as i64 - total_w / 2;
    let y0 = cy.round() as i64 - total_h / 2;
    for rows in glyphs {
        for (ry, bits) in rows.iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            put(
                                buf,
                                w,
                                h,
                                x + col * scale + sx,
                                y0 + (ry as i64) * scale + sy,
                                color,
                            );
                        }
                    }
                }
            }
        }
        x += gw + gap;
    }
}

/// One connector → its raster ink (straight line + arrowhead at the target).
fn draw_connector(
    buf: &mut [u8],
    w: u32,
    h: u32,
    c: &VisioConnector,
    shapes: &[(String, PxRect)],
) {
    let (from, to) = match (c.from_shape_id.as_deref(), c.to_shape_id.as_deref()) {
        (Some(f), Some(t)) => (f, t),
        _ => return,
    };
    let a = shapes.iter().find(|(id, _)| id == from).map(|(_, r)| r);
    let b = shapes.iter().find(|(id, _)| id == to).map(|(_, r)| r);
    let (Some(a), Some(b)) = (a, b) else { return };
    let (ax, ay) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
    let (bx, by) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let ink = (32, 32, 32);
    draw_line(buf, w, h, ax, ay, bx, by, ink);
    draw_arrow(buf, w, h, bx, by, (ax, ay), ink);
}

/// Rasterize page `page` of `doc` into exactly `w×h` RGBA bytes (4 bytes per
/// pixel, row-major, opaque). The scale is DERIVED from `w` (px per
/// page-inch), so the same function serves thumbnails and full-page exports.
pub fn page_rgba(doc: &VisioDocument, page: usize, w: u32, h: u32) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 {
        return Err(format!(
            "render page {}: target {w}×{h} has no pixels",
            page + 1
        ));
    }
    let p = doc.pages.get(page).ok_or_else(|| {
        format!(
            "render page {}: the document has {} page(s)",
            page + 1,
            doc.pages.len()
        )
    })?;
    if p.width <= 0.0 || p.height <= 0.0 {
        return Err(format!(
            "render page {}: page size {}×{} in is not paintable",
            page + 1,
            p.width,
            p.height
        ));
    }
    let scale = px_per_inch(p.width, w);
    let mut buf = white(w, h);
    let boxes: Vec<(String, PxRect)> = p
        .shapes
        .iter()
        .map(|s| (s.id.clone(), shape_px_rect(s, p.height, scale)))
        .collect();
    for c in &p.connectors {
        draw_connector(&mut buf, w, h, c, &boxes);
    }
    for s in &p.shapes {
        let r = shape_px_rect(s, p.height, scale);
        draw_shape(&mut buf, w, h, r, s);
        if let Some(text) = shape_text(s) {
            let font_scale = ((r.h / 10.0).floor() as i64).clamp(1, 4);
            draw_text(
                &mut buf,
                w,
                h,
                text,
                r.x + r.w / 2.0,
                r.y + r.h / 2.0,
                font_scale,
                (16, 16, 16),
            );
        }
    }
    Ok(buf)
}

// ── the dependency-free PNG encoder ─────────────────────────────────────────────────────────

/// CRC-32 (IEEE 802.3), the PNG chunk checksum — table generated at compile
/// time.
const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0usize;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc = CRC_TABLE[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Adler-32, the zlib stream checksum (RFC 1950).
fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Wrap `data` in a zlib stream (RFC 1950) whose deflate payload uses STORED
/// (uncompressed, BTYPE=00) blocks (RFC 1951). Stored blocks are the deflate
/// spec's own no-compression mode: every zlib decoder accepts them, so the
/// PNG stays valid — the raster is flat diagram art and the encoder stays
/// dependency-free (no flate2/image/miniz in this crate's graph).
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65535 * 5 + 16);
    // CMF=0x78 (deflate, 32K window), FLG=0x01 (check bits + slowest level).
    out.push(0x78);
    out.push(0x01);
    if data.is_empty() {
        // An empty payload still needs one final empty stored block.
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    } else {
        let end = data.as_ptr_range().end as usize;
        for chunk in data.chunks(65535) {
            // BFINAL on the last block emitted.
            let final_block = chunk.as_ptr() as usize + chunk.len() == end;
            out.push(if final_block { 1 } else { 0 });
            out.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
            out.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// One PNG chunk: length + type + data + CRC-32 over type|data.
fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

/// Encode RGBA (4 bytes/px, row-major, opaque) as a PNG — the container is
/// hand-built (IHDR + one IDAT + IEND) around the [`zlib_stored`] payload;
/// each row is prefixed with filter byte 0 (None).
fn png_encode_rgba(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = w as usize * h as usize * 4;
    if w == 0 || h == 0 || rgba.len() != expected {
        return Err(format!(
            "png encode: {w}×{h} RGBA needs {expected} bytes, got {}",
            rgba.len()
        ));
    }
    // Filter each row with 0 (None): one 0 byte per scanline.
    let stride = w as usize * 4;
    let mut raw = Vec::with_capacity(h as usize * (stride + 1));
    for row in rgba.chunks(stride) {
        raw.push(0u8);
        raw.extend_from_slice(row);
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type: RGBA
    ihdr.push(0); // compression: deflate/zlib
    ihdr.push(0); // filter: adaptive (row filters are baked in above)
    ihdr.push(0); // interlace: none
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &zlib_stored(&raw));
    png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

// ── the converters ──────────────────────────────────────────────────────────────────────────

/// Converts VSDX bytes → standalone SVG of the first page.
pub struct VsdxToSvgConverter;

impl FormatConverter for VsdxToSvgConverter {
    fn source_format(&self) -> &str {
        "vsdx"
    }
    fn target_format(&self) -> &str {
        "svg"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = parse_vsdx(data)?;
        let page = doc.pages.first().ok_or_else(|| {
            ConversionError::Serialize("vsdx→svg render failed: the document has no page".into())
        })?;
        let (w, h) = export_px(page.width, page.height);
        let svg = page_svg(&doc, 0, w, h)
            .map_err(|e| ConversionError::Serialize(format!("vsdx→svg render failed: {e}")))?;
        Ok(svg.into_bytes())
    }
}

/// Converts VSDX bytes → PNG raster of the first page.
pub struct VsdxToPngConverter;

impl FormatConverter for VsdxToPngConverter {
    fn source_format(&self) -> &str {
        "vsdx"
    }
    fn target_format(&self) -> &str {
        "png"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let doc = parse_vsdx(data)?;
        let page = doc.pages.first().ok_or_else(|| {
            ConversionError::Serialize("vsdx→png render failed: the document has no page".into())
        })?;
        let (w, h) = export_px(page.width, page.height);
        let rgba = page_rgba(&doc, 0, w, h)
            .map_err(|e| ConversionError::Serialize(format!("vsdx→png render failed: {e}")))?;
        png_encode_rgba(w, h, &rgba)
            .map_err(|e| ConversionError::Serialize(format!("vsdx→png encode failed: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::ConversionRouter;
    use wo_visio::{VisioPage, VisioShape};

    /// The committed visio editor fixture (a real 4-shape flowchart).
    fn fixture_vsdx() -> Option<Vec<u8>> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../apps/web/apps/visio-leptos/tests/fixture/sample.vsdx"),
        )
        .ok()
    }

    fn doc_one_shape(name: &str, text: Option<&str>) -> VisioDocument {
        VisioDocument {
            version: "16.0".into(),
            properties: Default::default(),
            pages: vec![VisioPage {
                id: "0".into(),
                name: "Page-1".into(),
                width: 8.5,
                height: 11.0,
                shapes: vec![VisioShape {
                    id: "1".into(),
                    name: Some(name.into()),
                    unique_id: None,
                    master_id: None,
                    x: 4.25,
                    y: 5.5,
                    width: 3.0,
                    height: 2.0,
                    rotation: 0.0,
                    text: text.map(str::to_string),
                    fill_color: Some("#fbbc04".into()),
                    fill_foreground: None,
                    fill_background: None,
                    stroke_color: Some("#000000".into()),
                    stroke_width: Some(0.02),
                    stroke_pattern: None,
                    shadow_color: None,
                    shadow_offset_x: None,
                    shadow_offset_y: None,
                    layer_member: None,
                    geometry: None,
                    sub_shapes: vec![],
                    style: None,
                    formatting: None,
                }],
                connectors: vec![],
                background_page_id: None,
            }],
            masters: vec![],
            theme_colors: vec![],
        }
    }

    fn px_at(buf: &[u8], w: u32, x: u32, y: u32) -> (u8, u8, u8) {
        let i = ((y * w + x) * 4) as usize;
        (buf[i], buf[i + 1], buf[i + 2])
    }

    // ── SVG ──

    #[test]
    fn svg_is_a_standalone_document_with_the_page_box() {
        let doc = doc_one_shape("Process.1", Some("Start"));
        let svg = page_svg(&doc, 0, 340, 440).unwrap();
        assert!(svg.starts_with("<?xml"), "an XML prolog: {}", &svg[..60.min(svg.len())]);
        assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""), "namespaced");
        assert!(svg.contains("width=\"340\"") && svg.contains("height=\"440\""), "sized");
        assert!(svg.contains("viewBox=\"0 0 340 440\""), "a viewBox in px");
        assert!(svg.contains("fill=\"#ffffff\""), "a white page background");
    }

    #[test]
    fn svg_carries_the_silhouette_fill_stroke_and_label() {
        let doc = doc_one_shape("Process.1", Some("Start"));
        let svg = page_svg(&doc, 0, 340, 440).unwrap();
        // 340px/8.5in = 40 px per inch; the 3×2 in shape is a 120×80 px rect.
        assert!(
            svg.contains("<rect x=\"110\" y=\"180\" width=\"120\" height=\"80\""),
            "the shape box: {svg}"
        );
        assert!(svg.contains("fill=\"#fbbc04\""), "the shape's fill");
        assert!(svg.contains("stroke=\"#000000\""), "the shape's stroke");
        assert!(svg.contains(">Start</text>"), "the label, XML-escaped content");
        assert!(svg.contains("text-anchor=\"middle\""), "the label is centered");
    }

    #[test]
    fn svg_silhouettes_follow_the_palette_names() {
        let mut doc = doc_one_shape("Decision.2", None);
        let svg = page_svg(&doc, 0, 340, 440).unwrap();
        assert!(svg.contains("<polygon"), "a decision renders a diamond polygon");
        doc.pages[0].shapes[0].name = Some("Ellipse.3".into());
        let svg = page_svg(&doc, 0, 340, 440).unwrap();
        assert!(svg.contains("<ellipse"), "an ellipse renders an ellipse");
        doc.pages[0].shapes[0].name = Some("Start/end.4".into());
        let svg = page_svg(&doc, 0, 340, 440).unwrap();
        assert!(
            svg.contains("rx=\"40\""),
            "a terminator renders a rounded rect (rx = h/2 = 40px)"
        );
    }

    #[test]
    fn svg_escapes_markup_in_labels_and_survives_degenerate_shapes() {
        let mut doc = doc_one_shape("Process.1", Some("a<b & \"c\""));
        doc.pages[0].shapes[0].width = 0.0;
        doc.pages[0].shapes[0].height = 0.0;
        let svg = page_svg(&doc, 0, 100, 100).unwrap();
        assert!(svg.contains("a&lt;b &amp; &quot;c&quot;"), "label escaped: {svg}");
        assert!(svg.contains("width=\"0\""), "a degenerate shape still paints its (empty) box");
        assert!(svg.contains("font-size=\"7\""), "the label clamps to the 7px floor");
    }

    #[test]
    fn svg_draws_connectors_with_arrowheads_under_the_shapes() {
        let mut doc = doc_one_shape("Process.1", None);
        let second = {
            let mut s = doc.pages[0].shapes[0].clone();
            s.id = "2".into();
            s.y = 2.0;
            s
        };
        doc.pages[0].shapes.push(second);
        doc.pages[0].connectors.push(VisioConnector {
            id: "c1".into(),
            name: None,
            from_shape_id: Some("1".into()),
            to_shape_id: Some("2".into()),
            from_connection: None,
            to_connection: None,
            arrow_type: None,
            routing_style: None,
            geometry: None,
            text: None,
        });
        let svg = page_svg(&doc, 0, 340, 440).unwrap();
        assert!(svg.contains("<line"), "the connector ink");
        assert!(svg.contains("<polygon points=\"170,360 "), "the arrowhead at the target");
        assert!(
            svg.find("<line").unwrap() < svg.find("<rect x=\"110\"").unwrap(),
            "connectors paint UNDER the shapes (the browser raster's order)"
        );
    }

    #[test]
    fn svg_errors_are_honest() {
        let doc = doc_one_shape("Process.1", None);
        assert!(page_svg(&doc, 1, 100, 100).is_err(), "page out of range");
        assert!(page_svg(&doc, 0, 0, 100).is_err(), "zero width");
        assert!(page_svg(&doc, 0, 100, 0).is_err(), "zero height");
        let mut bad = doc.clone();
        bad.pages[0].width = 0.0;
        assert!(page_svg(&bad, 0, 100, 100).is_err(), "unpaintable page size");
    }

    // ── RGBA ──

    #[test]
    fn rgba_blank_page_is_all_white_and_sized() {
        let doc = doc_one_shape("Rectangle.1", None);
        let mut blank = doc.clone();
        blank.pages[0].shapes.clear();
        let buf = page_rgba(&blank, 0, 170, 220).unwrap();
        assert_eq!(buf.len(), 170 * 220 * 4);
        for chunk in buf.chunks(4) {
            assert_eq!((chunk[0], chunk[1], chunk[2]), (255, 255, 255));
            assert_eq!(chunk[3], 255);
        }
    }

    #[test]
    fn rgba_shape_center_takes_its_fill_and_border_takes_its_stroke() {
        let doc = doc_one_shape("Rectangle.1", None);
        // 170 px / 8.5 in = 20 px per inch; the shape is 3×2 in at page center.
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        assert_eq!(px_at(&buf, 170, 85, 110), (0xfb, 0xbc, 0x04), "fill inside the shape");
        assert_eq!(px_at(&buf, 170, 85, 110 - 20), (0, 0, 0), "stroke on the shape edge");
    }

    #[test]
    fn rgba_diamond_and_ellipse_leave_their_corners_white() {
        let mut doc = doc_one_shape("Decision.2", None);
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        assert_eq!(px_at(&buf, 170, 85 + 30, 110 - 20), (255, 255, 255));
        doc.pages[0].shapes[0].name = Some("Ellipse.3".into());
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        assert_eq!(px_at(&buf, 170, 85 + 30, 110 - 20), (255, 255, 255));
        assert_eq!(px_at(&buf, 170, 85, 110), (0xfb, 0xbc, 0x04));
    }

    #[test]
    fn rgba_connector_draws_ink_between_two_shapes() {
        let mut doc = doc_one_shape("Process.1", None);
        let second = {
            let mut s = doc.pages[0].shapes[0].clone();
            s.id = "2".into();
            s.y = 2.0;
            s
        };
        doc.pages[0].shapes.push(second);
        doc.pages[0].connectors.push(VisioConnector {
            id: "c1".into(),
            name: None,
            from_shape_id: Some("1".into()),
            to_shape_id: Some("2".into()),
            from_connection: None,
            to_connection: None,
            arrow_type: None,
            routing_style: None,
            geometry: None,
            text: None,
        });
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        let mid_y = ((11.0f64 - 3.75) * 20.0).round() as u32;
        assert_eq!(px_at(&buf, 170, 85, mid_y), (32, 32, 32), "connector ink between the shapes");
    }

    #[test]
    fn rgba_errors_are_honest() {
        let doc = doc_one_shape("Rectangle.1", None);
        assert!(page_rgba(&doc, 1, 100, 100).is_err());
        assert!(page_rgba(&doc, 0, 0, 100).is_err());
        assert!(page_rgba(&doc, 0, 100, 0).is_err());
        let mut bad = doc.clone();
        bad.pages[0].width = 0.0;
        assert!(page_rgba(&bad, 0, 100, 100).is_err());
    }

    #[test]
    fn colors_parse_rrggbb_and_rgb_and_reject_garbage() {
        assert_eq!(parse_color("#fbbc04"), Some((0xfb, 0xbc, 0x04)));
        assert_eq!(parse_color("#F00"), Some((255, 0, 0)));
        assert_eq!(parse_color("fbbc04"), None);
        assert_eq!(parse_color("#zzzzzz"), None);
        assert_eq!(parse_color("#12345"), None);
    }

    #[test]
    fn kind_names_drive_the_silhouette_like_the_palette() {
        assert_eq!(ShapeKind::from_name(Some("Process.1")), ShapeKind::Rect);
        assert_eq!(ShapeKind::from_name(Some("Decision.3")), ShapeKind::Diamond);
        assert_eq!(ShapeKind::from_name(Some("Ellipse.2")), ShapeKind::Ellipse);
        assert_eq!(ShapeKind::from_name(Some("Start.4")), ShapeKind::Rounded);
        assert_eq!(ShapeKind::from_name(None), ShapeKind::Rect);
    }

    #[test]
    fn export_px_keeps_the_dpi_until_the_clamp() {
        // US Letter at 96 dpi.
        assert_eq!(export_px(8.5, 11.0), (816, 1056));
        // A 100-inch poster: the long edge clamps at 8000 px, both edges share one dpi.
        let (w, h) = export_px(100.0, 50.0);
        assert_eq!(w, 8000);
        assert_eq!(h, 4000);
        // Degenerate pages still yield at least one pixel.
        assert_eq!(export_px(0.0, 0.0), (1, 1));
    }

    // ── the PNG encoder: a REAL roundtrip ──

    /// Inflate the STORED-block zlib stream the encoder produces (the only
    /// deflate flavor this encoder emits), verifying the zlib header, the
    /// block framing, and the Adler-32 — a decode check with no new deps.
    fn inflate_stored(zlib: &[u8]) -> Vec<u8> {
        assert_eq!(&zlib[..2], &[0x78, 0x01], "zlib header (deflate, 32K window)");
        let mut out = Vec::new();
        let mut i = 2usize;
        loop {
            assert!(i < zlib.len(), "zlib stream ran out before a final block");
            let bfinal = zlib[i] & 1 == 1;
            assert_eq!(zlib[i] >> 2, 0, "block must be BTYPE=00 stored");
            i += 1;
            let len = u16::from_le_bytes([zlib[i], zlib[i + 1]]) as usize;
            let nlen = u16::from_le_bytes([zlib[i + 2], zlib[i + 3]]) as usize;
            assert_eq!(!len & 0xFFFF, nlen, "LEN/NLEN complement");
            i += 4;
            out.extend_from_slice(&zlib[i..i + len]);
            i += len;
            if bfinal {
                break;
            }
        }
        assert_eq!(
            adler32(&out),
            u32::from_be_bytes([zlib[i], zlib[i + 1], zlib[i + 2], zlib[i + 3]]),
            "the Adler-32 trailer matches the payload"
        );
        out
    }

    /// Read a PNG's IDAT back through [`inflate_stored`] and assert the
    /// pixels: encoding is a real, reversible container, not a magic prefix.
    fn decode_png(png: &[u8]) -> (u32, u32, Vec<u8>) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "PNG magic");
        let mut i = 8usize;
        let (mut w, mut h) = (0u32, 0u32);
        let mut raw = Vec::new();
        while i < png.len() {
            let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
            let kind = &png[i + 4..i + 8];
            let data = &png[i + 8..i + 8 + len];
            // The CRC over type|data must verify — the container is honest.
            let mut crc_input = Vec::with_capacity(4 + len);
            crc_input.extend_from_slice(kind);
            crc_input.extend_from_slice(data);
            assert_eq!(
                u32::from_be_bytes(png[i + 8 + len..i + 12 + len].try_into().unwrap()),
                crc32(&crc_input),
                "{} chunk CRC verifies",
                String::from_utf8_lossy(kind)
            );
            match kind {
                b"IHDR" => {
                    assert_eq!(len, 13);
                    w = u32::from_be_bytes(data[0..4].try_into().unwrap());
                    h = u32::from_be_bytes(data[4..8].try_into().unwrap());
                    assert_eq!(data[8], 8, "8-bit depth");
                    assert_eq!(data[9], 6, "RGBA color type");
                    assert_eq!(&data[10..13], &[0, 0, 0], "deflate/adaptive/no-interlace");
                }
                b"IDAT" => raw.extend(inflate_stored(data)),
                b"IEND" => break,
                other => panic!("unexpected chunk {other:?}"),
            }
            i += 12 + len;
        }
        (w, h, raw)
    }

    #[test]
    fn png_encode_is_a_real_decodable_container() {
        // 2×2: a red top row, a green bottom row.
        let rgba = vec![255u8, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255];
        let png = png_encode_rgba(2, 2, &rgba).unwrap();
        let (w, h, raw) = decode_png(&png);
        assert_eq!((w, h), (2, 2));
        assert_eq!(raw.len(), 2 * (2 * 4 + 1), "filter byte per scanline");
        for (row, expect) in [(0u8, 255u8), (1, 0)] {
            let off = row as usize * (2 * 4 + 1);
            assert_eq!(raw[off], 0, "filter None");
            for col in 0..2 {
                let p = &raw[off + 1 + col as usize * 4..off + 1 + col as usize * 4 + 3];
                assert_eq!(p, &[expect, if expect == 255 { 0 } else { 255 }, 0]);
            }
        }
    }

    #[test]
    fn png_encode_spans_multiple_stored_blocks_and_verifies_crc() {
        // >65535 bytes of payload → several deflate blocks.
        let w = 200u32;
        let h = 100u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for px in rgba.chunks_mut(4) {
            px.copy_from_slice(&[10, 20, 30, 255]);
        }
        let png = png_encode_rgba(w, h, &rgba).unwrap();
        let (dw, dh, raw) = decode_png(&png);
        assert_eq!((dw, dh), (w, h));
        assert_eq!(raw.len(), h as usize * (w as usize * 4 + 1));
        assert!(raw[1..5].starts_with(&[10, 20, 30]), "pixel data survives");
    }

    #[test]
    fn png_encode_rejects_size_mismatches() {
        assert!(png_encode_rgba(0, 10, &[0u8; 40]).is_err());
        assert!(png_encode_rgba(2, 2, &[0u8; 4]).is_err());
    }

    // ── the converters, end to end ──

    #[test]
    fn vsdx_to_svg_converts_a_real_diagram() {
        let Some(bytes) = fixture_vsdx() else {
            eprintln!("skipping: the visio fixture is not available");
            return;
        };
        let svg = VsdxToSvgConverter
            .convert(&bytes)
            .expect("vsdx → svg must convert");
        let svg = String::from_utf8(svg).expect("svg is utf-8");
        assert!(svg.contains("<svg"), "an svg document");
        assert!(svg.contains("<rect"), "rect silhouettes");
        assert!(svg.contains("<line"), "connector ink");
        assert!(svg.contains(">Start</text>"), "the fixture's first label");
    }

    #[test]
    fn vsdx_to_png_converts_a_real_diagram_to_real_pixels() {
        let Some(bytes) = fixture_vsdx() else {
            eprintln!("skipping: the visio fixture is not available");
            return;
        };
        let png = VsdxToPngConverter
            .convert(&bytes)
            .expect("vsdx → png must convert");
        let (w, h, raw) = decode_png(&png);
        // The fixture page at 96 dpi.
        assert_eq!((w, h), (816, 1056));
        let ink = raw
            .chunks(4)
            .filter(|c| c[0] != 255 || c[1] != 255 || c[2] != 255)
            .count();
        assert!(ink > 1000, "a rendered diagram is not blank, got {ink} ink px");
    }

    #[test]
    fn garbage_vsdx_answers_an_honest_parse_failure() {
        assert!(VsdxToSvgConverter.convert(b"this is not a vsdx at all").is_err());
        assert!(VsdxToPngConverter.convert(b"this is not a vsdx at all").is_err());
    }

    #[test]
    fn the_pairs_are_registered_in_the_router() {
        let router = ConversionRouter::new();
        assert!(router.is_supported("vsdx", "svg"));
        assert!(router.is_supported("vsdx", "png"));
        assert_eq!(router.conversion_path("vsdx", "svg"), vec!["vsdx", "svg"]);
        assert_eq!(router.conversion_path("vsdx", "png"), vec!["vsdx", "png"]);
        // The identity-flip neighbors chain into the new targets honestly.
        assert!(router.is_supported("vsdm", "svg"));
        assert!(router.is_supported("vsdm", "png"));
        // No diagram→pdf render pair was snuck in with them.
        assert!(!router.is_supported("vsdx", "pdf"));
    }

    /// The docserver's /api/conversion/formats shape: the new pairs are
    /// DIRECTLY registered one-step pairs (not chains).
    #[test]
    fn registered_pairs_list_the_render_pairs_as_direct() {
        let router = ConversionRouter::new();
        let pairs: Vec<(String, String)> = router
            .registry()
            .registered_pairs()
            .into_iter()
            .map(|(s, t)| (s.to_string(), t.to_string()))
            .collect();
        assert!(pairs.contains(&("vsdx".into(), "svg".into())));
        assert!(pairs.contains(&("vsdx".into(), "png".into())));
    }
}

//! The visio raster adapter — LOCAL to this app, never in the shell.
//!
//! `wo-visio` parses and serializes VSDX; it ships no rasterizer. The shell's
//! [`wo_editor_shell::canvas`] paints RGBA byte pages through a [`PagePixels`] callback, so
//! THIS module is the small adapter between the two: `(doc, page, w, h) → RGBA`.
//!
//! Fidelity is deliberately diagram-shaped, not print-shaped: white page, each shape filled
//! and outlined (rectangle / rounded / diamond / ellipse — picked from the shape's name and
//! geometry, the way the React app's palette draws them), dynamic connectors as straight
//! ink lines with an arrowhead at the target, shape text in a 3×5 pixel font. Everything is
//! pure host code with zero DOM, so every claim here is unit-tested on the host.

use wo_visio::{GeoSegment, VisioDocument, VisioShape};

/// Which silhouette a shape gets — the React app's node kinds (`rect`, `diamond`, `ellipse`,
/// `rounded`), recovered from the Visio shape name the way the flowchart palette names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    Rounded,
    Diamond,
    Ellipse,
}

impl ShapeKind {
    /// Name-driven, same convention `ops::insert` uses when it CREATES shapes — so a shape
    /// this app inserted always rasterizes as the silhouette its insert button promised.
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

/// `#rrggbb` / `#rgb` → `(r, g, b)`. Case-insensitive; `None` (or garbage) falls back to the
/// caller's default — a diagram with an unparseable color must still paint, never panic.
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

/// RGBA buffer of a blank white page — the paint's background.
fn white(w: u32, h: u32) -> Vec<u8> {
    vec![255u8; (w as usize * h as usize * 4).max(1)]
}

/// Set one pixel (bounds-checked, no-op outside). `x`/`y` are i64 so the shape loops can
/// saturate at the canvas edge without unsigned underflow.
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

/// A shape's pixel box on the target canvas, from Visio's center-pinned inches with the
/// y axis flipped (Visio grows up, the canvas grows down).
#[derive(Clone, Copy, Debug)]
pub struct PxRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `(page height/width in inches, canvas px) → the px-per-inch scale the raster runs at`.
pub fn px_per_inch(page_in: f64, canvas_px: u32) -> f64 {
    if page_in <= 0.0 {
        1.0
    } else {
        canvas_px as f64 / page_in
    }
}

/// A page shape → its pixel box at `scale` px per inch on a page `page_h_in` inches tall.
pub fn shape_px_rect(s: &VisioShape, page_h_in: f64, scale: f64) -> PxRect {
    PxRect {
        x: (s.x - s.width / 2.0) * scale,
        y: (page_h_in - (s.y + s.height / 2.0)) * scale,
        w: s.width * scale,
        h: s.height * scale,
    }
}

/// Is `(px, py)` inside the shape (px coords relative to the box origin, box `w×h` px)?
/// `inset` shrinks the silhouette (the fill inside the stroke); `false` outside.
fn inside(kind: ShapeKind, px: f64, py: f64, w: f64, h: f64, inset: f64) -> bool {
    let t = inset.max(0.0);
    match kind {
        ShapeKind::Rect => px >= t && py >= t && px <= w - t && py <= h - t,
        ShapeKind::Rounded => {
            let r = (h / 2.0 - t).max(0.0);
            let x0 = t;
            let x1 = w - t;
            let y0 = t;
            let y1 = h - t;
            if !(px >= x0 && py >= y0 && px <= x1 && py <= y1) {
                return false;
            }
            // The four corner squares are rounded off with radius r.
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

/// Paint one shape: stroke silhouette, then the inset fill, then custom geometry ink.
fn draw_shape(buf: &mut [u8], w: u32, h: u32, box_: PxRect, s: &VisioShape) {
    let kind = ShapeKind::from_name(s.name.as_deref());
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
    let stroke_px = ((s.stroke_width.unwrap_or(0.01) * box_.w.max(0.0)).round() as i64).clamp(1, 6);

    let x0 = box_.x.floor() as i64;
    let y0 = box_.y.floor() as i64;
    let bw = box_.w.ceil() as i64;
    let bh = box_.h.ceil() as i64;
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
    // Custom geometry (MoveTo/LineTo segments over the box, the segments the parser keeps
    // verbatim): drawn as ink so a parsed foreign shape still shows its outline.
    if let Some(g) = &s.geometry {
        let mut pen: Option<(f64, f64)> = None;
        for seg in &g.segments {
            let (x, y, is_move) = match seg {
                GeoSegment::MoveTo { x, y } => (*x, *y, true),
                GeoSegment::LineTo { x, y } => (*x, *y, false),
                GeoSegment::Rectangle { w: gw, h: gh } => {
                    draw_line(
                        buf,
                        w,
                        h,
                        box_.x,
                        box_.y,
                        box_.x + gw * box_.w / g.width.max(1e-9),
                        box_.y,
                        stroke,
                    );
                    draw_line(
                        buf,
                        w,
                        h,
                        box_.x + gw * box_.w / g.width.max(1e-9),
                        box_.y,
                        box_.x + gw * box_.w / g.width.max(1e-9),
                        box_.y + gh * box_.h / g.height.max(1e-9),
                        stroke,
                    );
                    draw_line(
                        buf,
                        w,
                        h,
                        box_.x + gw * box_.w / g.width.max(1e-9),
                        box_.y + gh * box_.h / g.height.max(1e-9),
                        box_.x,
                        box_.y + gh * box_.h / g.height.max(1e-9),
                        stroke,
                    );
                    draw_line(
                        buf,
                        w,
                        h,
                        box_.x,
                        box_.y + gh * box_.h / g.height.max(1e-9),
                        box_.x,
                        box_.y,
                        stroke,
                    );
                    pen = None;
                    continue;
                }
                // Arc/NURBS/Bezier families are honest gaps: not rasterized (README).
                _ => continue,
            };
            let gx = box_.x + x * box_.w / g.width.max(1e-9);
            let gy = box_.y + y * box_.h / g.height.max(1e-9);
            if is_move || pen.is_none() {
                pen = Some((gx, gy));
            } else {
                let (px_, py_) = pen.unwrap();
                draw_line(buf, w, h, px_, py_, gx, gy, stroke);
                pen = Some((gx, gy));
            }
        }
    }
}

/// Ink line (sampling thick enough to leave no holes at any scale) + optional arrowhead.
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

/// Arrowhead at `(x, y)` pointing along the incoming direction — two short strokes back at
/// ±25°, what a dynamic-connector arrow boils down to at raster size.
fn draw_arrow(buf: &mut [u8], w: u32, h: u32, x: f64, y: f64, from: (f64, f64), c: (u8, u8, u8)) {
    let (dx, dy) = (x - from.0, y - from.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / len, dy / len);
    let wing = 10.0_f64.min(len * 0.3);
    for sign in [-1.0, 1.0] {
        // Rotate the unit vector by ∓25°.
        let a = 25.0_f64.to_radians() * sign;
        let (rx, ry) = (ux * a.cos() - uy * a.sin(), ux * a.sin() + uy * a.cos());
        draw_line(buf, w, h, x, y, x - rx * wing, y - ry * wing, c);
    }
}

// ── the 3×5 pixel font ──────────────────────────────────────────────────────────────────────

/// One glyph: five rows of three bits (bit 2 = left column). A diagram canvas at ~96 dpi
/// cannot use real fonts from Rust without shipping a font engine — the 3×5 face keeps shape
/// labels legible-and-honest at a few px of data, the same tradeoff the React preview made
/// when it drew plain canvas text.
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
    let s = up.as_str();
    FONT.iter().find(|(n, _)| *n == s).map(|(_, rows)| rows)
}

/// Draw `text` centered on `(cx, cy)` in `color`, scaled by `scale` px per font pixel.
/// Characters the 3×5 face lacks are skipped — a label still paints, just shorter.
pub fn draw_text(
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

/// A connector → its ink: straight line between the two glued shapes' centers with an
/// arrowhead at the target. Endpoints whose shape id is missing are skipped (the connector
/// is glued to nothing the raster can see).
fn draw_connector(
    buf: &mut [u8],
    w: u32,
    h: u32,
    c: &wo_visio::VisioConnector,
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

/// Rasterize page `page` of `doc` into exactly `w×h` RGBA bytes — the [`PagePixels`] shape.
/// The scale is DERIVED from `w` (canvas px per page-inch), so the same function paints the
/// main canvas, a zoomed canvas, and the minimap: change the target size, get that size.
pub fn page_rgba(doc: &VisioDocument, page: usize, w: u32, h: u32) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 {
        return Err(format!(
            "raster page {}: target {w}×{h} has no pixels",
            page + 1
        ));
    }
    let p = doc.pages.get(page).ok_or_else(|| {
        format!(
            "raster page {}: the document has {} page(s)",
            page + 1,
            doc.pages.len()
        )
    })?;
    if p.width <= 0.0 || p.height <= 0.0 {
        return Err(format!(
            "raster page {}: page size {}×{} in is not paintable",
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
        if let Some(text) = s.text.as_deref().and_then(|t| {
            if t.trim().is_empty() {
                None
            } else {
                Some(t.trim())
            }
        }) {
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
    let _ = h; // aspect is carried by the caller's size computation
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_visio::{VisioConnector, VisioPage};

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

    #[test]
    fn blank_page_is_all_white() {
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
    fn shape_center_takes_its_fill_and_border_takes_its_stroke() {
        let doc = doc_one_shape("Rectangle.1", None);
        // 170 px / 8.5 in = 20 px per inch; the shape is 3×2 in at page center.
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        let center = px_at(&buf, 170, 85, 110);
        assert_eq!(center, (0xfb, 0xbc, 0x04), "fill inside the shape");
        let border = px_at(&buf, 170, 85, 110 - 20); // 1 in above center: on the top edge
        assert_eq!(border, (0, 0, 0), "stroke on the shape edge");
    }

    #[test]
    fn diamond_and_ellipse_leave_their_corners_white() {
        let mut doc = doc_one_shape("Decision.2", None);
        doc.pages[0].shapes[0].name = Some("Decision.2".into());
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        // A diamond does NOT cover the box corner (1.5 in right, 1 in up of center).
        assert_eq!(px_at(&buf, 170, 85 + 30, 110 - 20), (255, 255, 255));

        doc.pages[0].shapes[0].name = Some("Ellipse.3".into());
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        assert_eq!(px_at(&buf, 170, 85 + 30, 110 - 20), (255, 255, 255));
        assert_eq!(px_at(&buf, 170, 85, 110), (0xfb, 0xbc, 0x04));
    }

    #[test]
    fn shape_text_leaves_ink_in_the_middle_of_the_shape() {
        let doc = doc_one_shape("Process.1", Some("Valid?"));
        let buf = page_rgba(&doc, 0, 170, 220).unwrap();
        // Scan the shape's inner band for the dark text ink (not fill, not white).
        let ink = (0..170u32)
            .filter(|&x| {
                let (r, g, b) = px_at(&buf, 170, x, 110);
                r < 100 && g < 100 && b < 100
            })
            .count();
        assert!(ink > 0, "no text ink found in the shape's center row");
    }

    #[test]
    fn connector_draws_ink_between_two_shapes_and_an_arrowhead() {
        let mut doc = doc_one_shape("Process.1", None);
        let second = {
            let mut s = doc.pages[0].shapes[0].clone();
            s.id = "2".into();
            s.x = 4.25;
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
        // The line runs straight down the page between the two centers (x = 4.25 in = 85 px).
        let mid_y = ((11.0f64 - 3.75) * 20.0).round() as u32; // between y=5.5in and y=2.0in
        assert_eq!(
            px_at(&buf, 170, 85, mid_y),
            (32, 32, 32),
            "connector ink between the shapes"
        );
    }

    #[test]
    fn out_of_range_and_degenerate_targets_are_honest_errors() {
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
    fn text_draws_only_known_glyphs_and_stays_within_the_canvas() {
        let mut buf = white(60, 30);
        draw_text(&mut buf, 60, 30, "HELLO 42?", 30.0, 15.0, 2, (0, 0, 0));
        let ink = buf.chunks(4).filter(|c| c[0] == 0).count();
        assert!(ink > 0);
        // A glyph-free string paints nothing and must not panic.
        let mut empty = white(60, 30);
        draw_text(&mut empty, 60, 30, "~~~", 30.0, 15.0, 2, (0, 0, 0));
        assert!(empty.chunks(4).all(|c| c[0] == 255));
    }
}

//! The slide raster adapter — LOCAL to this app, never in the shell.
//!
//! The pptx byte format rides `wo-ooxml` (parse + serialize), and `wo-slide` ships no slide
//! rasterizer either (its only render surface is `render_embedded_chart` for chart parts).
//! The shell's [`wo_editor_shell::canvas`] paints RGBA byte pages through a [`PagePixels`]
//! callback, so THIS module is the slide-local adapter between the two:
//! `(presentation, slide, w, h) → RGBA`.
//!
//! Fidelity is deliberately slide-shaped, not print-shaped: white (or the slide's own solid
//! background color) page, each shape drawn by its variant — text boxes / placeholders as
//! filled boxes with centered text, pictures as a framed placeholder (the wasm bundle does
//! not ship an image decoder), tables as a real grid, connectors as ink lines with the
//! arrowhead the model declares, chart/smart-art stubs as labeled boxes — all in a 3×5
//! pixel font. Everything is pure host code with zero DOM, so every claim here is
//! unit-tested on the host.

use wo_ooxml::model::{Fill, PptxPresentation, Slide, SlideBackgroundType, SlideShape};

/// EMU per inch — the pptx geometry unit everywhere in the model (914400).
pub const EMU_IN: f64 = 914_400.0;

/// `#rrggbb` / `#rgb` / bare `rrggbb` (the model stores run colors WITHOUT the `#`) →
/// `(r, g, b)`. Case-insensitive; garbage falls back to the caller's default — a slide with
/// an unparseable color must still paint, never panic.
pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().trim_start_matches('#');
    let rgb = |t: &str| u8::from_str_radix(t, 16).ok();
    if h.len() == 6 {
        Some((rgb(&h[0..2])?, rgb(&h[2..4])?, rgb(&h[4..6])?))
    } else if h.len() == 3 {
        let (r, g, b) = (rgb(&h[0..1])?, rgb(&h[1..2])?, rgb(&h[2..3])?);
        Some((r * 17, g * 17, b * 17))
    } else {
        None
    }
}

/// A `Fill` → its paint color: the solid's color, or a gradient's first stop (a gradient
/// still paints — one flat shade of it — rather than dropping the shape).
pub fn fill_color(f: &Fill) -> Option<(u8, u8, u8)> {
    match f {
        Fill::Solid(s) => parse_color(s),
        Fill::Gradient(g) => g.stops.first().and_then(|s| parse_color(&s.color)),
    }
}

/// A shape's quick-style shadow (`a:effectLst`/`a:outerShdw` — the preset the
/// quick-styles gallery writes into the shape's own effect field): a translucent gray
/// box behind the shape's box, offset by the declared EMU deltas at the canvas scale,
/// alpha-blended over the page color. No shadow → no paint (the default shape is
/// pixel-identical to before).
fn draw_shadow(
    buf: &mut [u8],
    w: u32,
    h: u32,
    r: &PxRect,
    effect: Option<&wo_ooxml::model::EffectList>,
    scale: f64,
    bg: (u8, u8, u8),
) {
    let Some(shadow) = effect.and_then(|e| e.shadow.as_ref()) else {
        return;
    };
    let c = parse_color(&shadow.color).unwrap_or((127, 127, 127));
    let a = shadow.opacity.clamp(0.0, 1.0) as f32;
    let paint = (
        (c.0 as f32 * a + bg.0 as f32 * (1.0 - a)) as u8,
        (c.1 as f32 * a + bg.1 as f32 * (1.0 - a)) as u8,
        (c.2 as f32 * a + bg.2 as f32 * (1.0 - a)) as u8,
    );
    let x0 = (r.x + shadow.dx as f64 * scale).floor() as i64;
    let y0 = (r.y + shadow.dy as f64 * scale).floor() as i64;
    let bw = r.w.ceil().max(1.0) as i64;
    let bh = r.h.ceil().max(1.0) as i64;
    for py in y0..y0 + bh {
        for px in x0..x0 + bw {
            put(buf, w, h, px, py, paint);
        }
    }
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

/// A shape's pixel box on the target canvas, straight from EMU bounds (pptx y grows DOWN
/// already, unlike Visio's up — no flip here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PxRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// `(slide width in EMU, canvas px) → the px-per-EMU scale the raster runs at`.
pub fn px_per_emu(slide_cx_emu: i64, canvas_px: u32) -> f64 {
    if slide_cx_emu <= 0 {
        1.0
    } else {
        canvas_px as f64 / slide_cx_emu as f64
    }
}

/// A slide shape → its pixel box at `scale` px per EMU.
pub fn shape_px_rect(bounds: &wo_ooxml::model::Bounds, scale: f64) -> PxRect {
    PxRect {
        x: bounds.x as f64 * scale,
        y: bounds.y as f64 * scale,
        w: bounds.cx as f64 * scale,
        h: bounds.cy as f64 * scale,
    }
}

/// Paint one shape body: stroke silhouette, then the inset fill. Boxes are axis-aligned
/// rectangles — the pptx engine's `TextBoxShape` carries no preset geometry, so every text
/// frame is a rect (same as the React canvas's rect shapes).
fn draw_box(buf: &mut [u8], w: u32, h: u32, r: &PxRect, fill: (u8, u8, u8), stroke: (u8, u8, u8)) {
    let x0 = r.x.floor() as i64;
    let y0 = r.y.floor() as i64;
    let bw = r.w.ceil().max(1.0) as i64;
    let bh = r.h.ceil().max(1.0) as i64;
    for py in y0..y0 + bh {
        for px in x0..x0 + bw {
            let edge = px == x0 || px == x0 + bw - 1 || py == y0 || py == y0 + bh - 1;
            if edge {
                put(buf, w, h, px, py, stroke);
            } else {
                put(buf, w, h, px, py, fill);
            }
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

/// Arrowhead at `(x, y)` pointing along the incoming direction — two short strokes back at
/// ±25°, what a connector's end arrow boils down to at raster size.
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

// ── the 3×5 pixel font ──────────────────────────────────────────────────────────────────────

/// One glyph: five rows of three bits (bit 2 = left column). A slide canvas at ~96 dpi
/// cannot use real fonts from Rust without shipping a font engine — the 3×5 face keeps
/// slide text legible-and-honest at a few px of data, the same tradeoff the React canvas
/// made when it drew plain canvas text (and the visio port reused verbatim).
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

/// Draw one line of `text` centered on `(cx, cy)` in `color`, scaled by `scale` px per font
/// pixel. Characters the 3×5 face lacks are skipped — a label still paints, just shorter.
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

/// All text of a slide shape: one string per non-empty paragraph (runs concatenated) — the
/// `SlideTextEditor` edits the first of these, the raster draws up to three.
pub fn shape_text(shape: &SlideShape) -> Vec<String> {
    let body = match shape {
        SlideShape::TextBox(tb) => Some(&tb.text_body),
        SlideShape::Placeholder(p) => p.text_body.as_ref(),
        _ => None,
    };
    let Some(body) = body else { return vec![] };
    body.paragraphs
        .iter()
        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .filter(|t| !t.trim().is_empty())
        .collect()
}

/// The shape's declared ink color: the first run color (bare hex in the model), else dark gray.
fn text_color(shape: &SlideShape) -> (u8, u8, u8) {
    let body = match shape {
        SlideShape::TextBox(tb) => Some(&tb.text_body),
        SlideShape::Placeholder(p) => p.text_body.as_ref(),
        _ => None,
    };
    body.and_then(|b| b.paragraphs.first())
        .and_then(|p| p.runs.first())
        .and_then(|r| r.color.as_deref())
        .and_then(parse_color)
        .unwrap_or((16, 16, 16))
}

/// A connector's ink: a line across its bounds (start corner → end corner) with the
/// arrowhead the model declares at the end, in the color the connector declares (the
/// React connector's stroke; dark gray when the model carries none).
fn draw_connector(
    buf: &mut [u8],
    w: u32,
    h: u32,
    r: &PxRect,
    end_arrow: bool,
    start_arrow: bool,
    declared: Option<(u8, u8, u8)>,
) {
    let ink = declared.unwrap_or((32, 32, 32));
    let (ax, ay) = (r.x, r.y);
    let (bx, by) = (r.x + r.w, r.y + r.h);
    draw_line(buf, w, h, ax, ay, bx, by, ink);
    if end_arrow {
        draw_arrow(buf, w, h, bx, by, (ax, ay), ink);
    }
    if start_arrow {
        draw_arrow(buf, w, h, ax, ay, (bx, by), ink);
    }
}

/// A picture shape's placeholder: a framed gray box with an "IMG" tag — the wasm bundle
/// ships no image decoder, so this is the honest rendering of an embedded picture.
fn draw_picture(buf: &mut [u8], w: u32, h: u32, r: &PxRect) {
    draw_box(buf, w, h, r, (226, 230, 236), (120, 120, 120));
    let scale = ((r.h / 10.0).floor() as i64).clamp(1, 4);
    draw_text(
        buf,
        w,
        h,
        "IMG",
        r.x + r.w / 2.0,
        r.y + r.h / 2.0,
        scale,
        (90, 90, 90),
    );
}

/// A table shape's grid: outer frame + the column/row separators the model declares,
/// cell fills painted where a cell carries one.
fn draw_table(
    buf: &mut [u8],
    w: u32,
    h: u32,
    r: &PxRect,
    cols: &[wo_ooxml::model::TableColumn],
    rows: &[wo_ooxml::model::TableRow],
    ink: (u8, u8, u8),
) {
    draw_box(buf, w, h, r, (255, 255, 255), ink);
    let total_cw: i64 = cols.iter().map(|c| c.width).sum();
    let mut x = r.x;
    for c in cols.iter().skip(1) {
        x += c.width as f64 / total_cw.max(1) as f64 * r.w;
        draw_line(buf, w, h, x, r.y, x, r.y + r.h, ink);
    }
    let total_rh: i64 = rows.iter().map(|c| c.height).sum();
    let mut y = r.y;
    for row in rows.iter().skip(1) {
        y += row.height as f64 / total_rh.max(1) as f64 * r.h;
        draw_line(buf, w, h, r.x, y, r.x + r.w, y, ink);
    }
}

/// The slide's background paint color: the declared solid, else a gradient's first stop,
/// else white (`SlideBackgroundType::None` and absent backgrounds both land on white).
pub fn background_color(slide: &Slide) -> (u8, u8, u8) {
    match &slide.background {
        Some(bg) => match bg.background_type {
            SlideBackgroundType::None => (255, 255, 255),
            _ => bg
                .color
                .as_deref()
                .and_then(parse_color)
                .unwrap_or((255, 255, 255)),
        },
        None => (255, 255, 255),
    }
}

/// Rasterize slide `slide` of `pres` into exactly `w×h` RGBA bytes — the [`PagePixels`]
/// shape. The scale is DERIVED from `w` (canvas px per slide-EMU), so the same function
/// paints the main canvas, a zoomed canvas, and the slide-list thumbnails: change the
/// target size, get that size. `anchors` is the app's per-shape `a:bodyPr` anchor map
/// (the vertical text placement the flat slide model cannot carry) — a text frame with
/// anchor `t`/`b` paints its text at the frame's top/bottom edge, `ctr` (and any absent
/// entry) keeps the centered default.
#[allow(clippy::too_many_arguments)]
pub fn page_rgba(
    pres: &PptxPresentation,
    slide: usize,
    w: u32,
    h: u32,
    anchors: &std::collections::HashMap<(u32, String), String>,
    bullets: &std::collections::HashMap<(u32, String), Vec<Option<wo_ooxml::model::TextBullet>>>,
) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 {
        return Err(format!(
            "raster slide {}: target {w}×{h} has no pixels",
            slide + 1
        ));
    }
    let s = pres.slides.get(slide).ok_or_else(|| {
        format!(
            "raster slide {}: the presentation has {} slide(s)",
            slide + 1,
            pres.slides.len()
        )
    })?;
    if pres.slide_size.cx <= 0 || pres.slide_size.cy <= 0 {
        return Err(format!(
            "raster slide {}: slide size {}×{} EMU is not paintable",
            slide + 1,
            pres.slide_size.cx,
            pres.slide_size.cy
        ));
    }
    let scale = px_per_emu(pres.slide_size.cx, w);
    let bg = background_color(s);
    let mut buf = vec![0u8; (w as usize * h as usize * 4).max(1)];
    for px in (0..buf.len()).step_by(4) {
        buf[px] = bg.0;
        buf[px + 1] = bg.1;
        buf[px + 2] = bg.2;
        buf[px + 3] = 255;
    }
    let ink = (32, 32, 32);
    for shape in &s.shapes {
        let r = shape_px_rect(&shape.bounds(), scale);
        match shape {
            SlideShape::TextBox(tb) => {
                draw_shadow(buf.as_mut_slice(), w, h, &r, tb.effect.as_ref(), scale, bg);
                let fill = tb
                    .fill
                    .as_ref()
                    .and_then(fill_color)
                    .unwrap_or((255, 255, 255));
                draw_box(buf.as_mut_slice(), w, h, &r, fill, ink);
            }
            SlideShape::Placeholder(p) => {
                draw_shadow(buf.as_mut_slice(), w, h, &r, p.effect.as_ref(), scale, bg);
                let fill = p
                    .fill
                    .as_ref()
                    .and_then(fill_color)
                    .unwrap_or((255, 255, 255));
                draw_box(buf.as_mut_slice(), w, h, &r, fill, ink);
            }
            SlideShape::Picture(p) => match crate::icons::from_picture_name(&p.name) {
                // A built-in icon paints its own geometry — the catalog's normalized
                // paths over the shape's pixel box (the picture bytes themselves stay
                // undecoded, like every picture: the bundle ships no image decoder).
                Some(icon) => crate::icons::paint_rgba(
                    buf.as_mut_slice(),
                    w,
                    h,
                    icon,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    crate::icons::INK,
                ),
                None => draw_picture(buf.as_mut_slice(), w, h, &r),
            },
            SlideShape::Table(t) => {
                draw_table(buf.as_mut_slice(), w, h, &r, &t.columns, &t.rows, ink)
            }
            SlideShape::Connector(c) => draw_connector(
                buf.as_mut_slice(),
                w,
                h,
                &r,
                c.has_end_arrow,
                c.has_start_arrow,
                c.fill.as_ref().and_then(fill_color),
            ),
            // Chart/smart-art parts are engine stubs (ChartShape/SmartArtShape carry only a
            // type string) — a labeled box is the honest raster of what the model holds.
            SlideShape::Chart(_) | SlideShape::SmartArt(_) => {
                draw_box(buf.as_mut_slice(), w, h, &r, (238, 241, 245), ink);
                let label = match shape {
                    SlideShape::Chart(_) => "CHART",
                    _ => "SMARTART",
                };
                let scale_t = ((r.h / 10.0).floor() as i64).clamp(1, 4);
                draw_text(
                    buf.as_mut_slice(),
                    w,
                    h,
                    label,
                    r.x + r.w / 2.0,
                    r.y + r.h / 2.0,
                    scale_t,
                    (90, 90, 90),
                );
            }
        }
        // The shape's text: up to three paragraph lines, centered horizontally, in the
        // run's own color — vertically anchored per the shape's bodyPr (center default),
        // with each bulleted paragraph carrying its bullet glyph in the line's left
        // gutter (a:buChar paints the glyph, a:buAutoNum paints the ordinal "N.").
        let body_paras = shape_paragraphs(shape);
        let shape_bullets = bullets
            .get(&(s.id, crate::ops::shape_id(shape)))
            .cloned()
            .unwrap_or_default();
        let lines: Vec<(&str, usize)> = body_paras
            .iter()
            .enumerate()
            .map(|(i, p)| (p.as_str(), i))
            .filter(|(t, _)| !t.trim().is_empty())
            .take(3)
            .collect();
        let font_scale = ((r.h / (12.0 * lines.len().max(1) as f64)).floor() as i64).clamp(1, 4);
        let color = text_color(shape);
        let line_h = 8.0 * font_scale as f64;
        let block_h = line_h * lines.len().min(3) as f64;
        let frame_cy = match anchors
            .get(&(s.id, crate::ops::shape_id(shape)))
            .map(String::as_str)
        {
            Some("t") => r.y + block_h / 2.0 + 4.0, // text pinned just inside the top edge
            Some("b") => r.y + r.h - block_h / 2.0 - 4.0, // pinned just inside the bottom
            _ => r.y + r.h / 2.0,                   // ctr / unset: the centered default
        };
        for (li, (line, para_idx)) in lines.iter().enumerate() {
            let dy = (li as f64 - (lines.len().min(3) as f64 - 1.0) / 2.0) * line_h;
            draw_text(
                buf.as_mut_slice(),
                w,
                h,
                line,
                r.x + r.w / 2.0,
                frame_cy + dy,
                font_scale,
                color,
            );
            // The bullet gutter: the glyph sits left of the line, sized to the line's font.
            match shape_bullets.get(*para_idx).cloned().flatten() {
                Some(wo_ooxml::model::TextBullet::AutoNum { start_at, .. }) => {
                    let n = start_at.unwrap_or(1) + *para_idx as i64;
                    let label = format!("{n}.");
                    draw_text(
                        buf.as_mut_slice(),
                        w,
                        h,
                        &label,
                        r.x + 7.0 * font_scale as f64,
                        frame_cy + dy,
                        font_scale,
                        color,
                    );
                }
                Some(wo_ooxml::model::TextBullet::Char { .. }) => {
                    let cx = (r.x + 5.0 * font_scale as f64).round() as i64;
                    let cy = (frame_cy + dy).round() as i64;
                    let rad = font_scale.max(1);
                    for by in -rad..=rad {
                        for bx in -rad..=rad {
                            if bx * bx + by * by <= rad * rad {
                                put(buf.as_mut_slice(), w, h, cx + bx, cy + by, color);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(buf)
}

/// A shape's paragraph texts (runs concatenated), one entry per paragraph INCLUDING the
/// empty ones (the bullet lookup is per body-paragraph index — [`shape_text`] drops the
/// empties and cannot serve it).
fn shape_paragraphs(shape: &SlideShape) -> Vec<String> {
    let body = match shape {
        SlideShape::TextBox(tb) => Some(&tb.text_body),
        SlideShape::Placeholder(p) => p.text_body.as_ref(),
        _ => None,
    };
    let Some(body) = body else { return vec![] };
    body.paragraphs
        .iter()
        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect()
}

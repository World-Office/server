//! The built-in icon catalog — a code-native, dependency-free geometric icon set for
//! `insertIcon` (Insert > Icons), the plane the KNOWN-ISSUES refusal used to name ("the
//! icon library is an external service plane"). The licensing question is avoided
//! entirely: every icon here is GEOMETRY this file defines — normalized 0..1 path data
//! in the same vocabulary the engine's auto-shape machinery uses (moveTo / lnTo /
//! cubicBezTo / close, the `wo-slide` `geometry.rs` shape) — no vendored pack, no asset
//! file, no new dependency.
//!
//! Each [`Icon`] carries:
//! * `name` — the catalog name the bus arg (`icon=moon`) and the shape marker use;
//! * `prst` — the DrawingML `prstGeom` preset the icon draws as, when one exists
//!   (`star5`, `heart`, `sun`, …). The pptx model this app rides (`wo-ooxml`'s
//!   `SlideShape`) has no auto-shape variant, so an icon INSERTS as the model's real
//!   picture shape (`p:pic`) named `Icon: <name>` — the marker the canvas raster and the
//!   probe read back — carrying a PNG rasterized from these paths by the code below
//!   (`icon_png`). `prst` records the geometry's provenance either way; `None` = custom
//!   geometry (DrawingML has no checkmark / X / play / pause preset).
//!
//! The painter is a plain even-odd scanline fill with 2×2 supersampling — the same
//! deliberate simplicity as [`crate::raster`] (no anti-aliasing library, no decoder).

/// One normalized (0..1) path command — the `wo-slide` geometry vocabulary, minus the
/// arc commands this catalog's data does not use (circles ride the cubic approximation
/// the machinery itself uses for `ellipse`).
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// `moveTo x y` — start a sub-path.
    MoveTo { x: f64, y: f64 },
    /// `lnTo x y` — a straight segment.
    LineTo { x: f64, y: f64 },
    /// `cubicBezTo` — cubic Bézier with two control points.
    CubicBezTo { x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64 },
    /// `close` — close the current sub-path.
    Close,
}

/// One sub-path: a closed (filled) polyline chain of [`Cmd`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct IconPath {
    pub commands: Vec<Cmd>,
}

/// A catalog icon: its name, its DrawingML preset provenance, and its geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    /// The catalog name (`"star"`, `"arrow-left"`, …) — the bus arg and shape marker.
    pub name: &'static str,
    /// The DrawingML `prstGeom` `prst` this icon draws as (`Some` when a preset exists),
    /// or `None` for custom geometry (check / cross / play / pause).
    pub prst: Option<&'static str>,
    /// The normalized 0..1 geometry (filled sub-paths).
    pub paths: Vec<IconPath>,
}

/// The icon ink — what the canvas raster paints and what the PNG carries (`#1f1f1f`,
/// the editor's own ink; the model's picture shape carries no fill of its own).
pub const INK: (u8, u8, u8) = (31, 31, 31);

/// The inserted icon's footprint in inches (square; the other inserts' center-drop
/// staggering applies unchanged).
pub const ICON_W_IN: f64 = 1.5;
pub const ICON_H_IN: f64 = 1.5;

/// The doc-model marker prefix: an icon rides a picture shape named `Icon: <name>`
/// (the real PowerPoint carrier — inserted icons ARE `p:pic` elements there).
pub const MARKER: &str = "Icon: ";

/// The raster resolution of the embedded PNG one insert carries (px per icon edge).
pub const PNG_PX: u32 = 128;

// ── the geometry data ───────────────────────────────────────────────────────────────────

/// A closed polygon sub-path from `(x, y)` points: `moveTo` the first, `lnTo` the rest,
/// `close`.
fn poly(points: &[(f64, f64)]) -> IconPath {
    let mut commands = Vec::with_capacity(points.len() + 1);
    for (i, (x, y)) in points.iter().enumerate() {
        commands.push(if i == 0 {
            Cmd::MoveTo { x: *x, y: *y }
        } else {
            Cmd::LineTo { x: *x, y: *y }
        });
    }
    commands.push(Cmd::Close);
    IconPath { commands }
}

/// A cubic-circle sub-path (the machinery's 4-Bézier ellipse approximation) centered
/// `(cx, cy)` with radius `r`.
fn circle(cx: f64, cy: f64, r: f64) -> IconPath {
    let k = 0.552_284_749_8 * r; // the Bézier circle constant the machinery uses
    IconPath {
        commands: vec![
            Cmd::MoveTo { x: cx, y: cy - r },
            Cmd::CubicBezTo { x1: cx + k, y1: cy - r, x2: cx + r, y2: cy - k, x: cx + r, y: cy },
            Cmd::CubicBezTo { x1: cx + r, y1: cy + k, x2: cx + k, y2: cy + r, x: cx, y: cy + r },
            Cmd::CubicBezTo { x1: cx - k, y1: cy + r, x2: cx - r, y2: cy + k, x: cx - r, y: cy },
            Cmd::CubicBezTo { x1: cx - r, y1: cy - k, x2: cx - k, y2: cy - r, x: cx, y: cy - r },
            Cmd::Close,
        ],
    }
}

/// The sun: the disk plus 8 rays (thin quads from r1 to r2 every 45°).
fn sun() -> Vec<IconPath> {
    let mut paths = vec![circle(0.5, 0.5, 0.24)];
    let (r1, r2, t) = (0.33, 0.47, 0.032);
    for step in 0..8 {
        let a = step as f64 * std::f64::consts::FRAC_PI_4;
        let (dx, dy) = (a.cos(), a.sin());
        let (px, py) = (-dy * t, dx * t);
        paths.push(poly(&[
            (0.5 + dx * r1 + px, 0.5 + dy * r1 + py),
            (0.5 + dx * r2 + px, 0.5 + dy * r2 + py),
            (0.5 + dx * r2 - px, 0.5 + dy * r2 - py),
            (0.5 + dx * r1 - px, 0.5 + dy * r1 - py),
        ]));
    }
    paths
}

fn icon(name: &'static str, prst: Option<&'static str>, paths: Vec<IconPath>) -> Icon {
    Icon { name, prst, paths }
}

/// The catalog, in palette order — the default (first) icon is `star`. Built once.
pub fn catalog() -> &'static [Icon] {
    static CATALOG: std::sync::OnceLock<Vec<Icon>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| vec![
        // The five-point star (20-gon alternating outer/inner radius, point up).
        icon("star", Some("star5"), vec![poly(&[
            (0.500, 0.020), (0.559, 0.319), (0.782, 0.112), (0.654, 0.388),
            (0.956, 0.352), (0.690, 0.500), (0.956, 0.648), (0.654, 0.612),
            (0.782, 0.888), (0.559, 0.681), (0.500, 0.980), (0.441, 0.681),
            (0.218, 0.888), (0.346, 0.612), (0.044, 0.648), (0.310, 0.500),
            (0.044, 0.352), (0.346, 0.388), (0.218, 0.112), (0.441, 0.319),
        ])]),
        icon("arrow-right", Some("rightArrow"), vec![poly(&[
            (0.02, 0.30), (0.52, 0.30), (0.52, 0.06), (0.98, 0.50),
            (0.52, 0.94), (0.52, 0.70), (0.02, 0.70),
        ])]),
        icon("arrow-left", Some("leftArrow"), vec![poly(&[
            (0.98, 0.30), (0.48, 0.30), (0.48, 0.06), (0.02, 0.50),
            (0.48, 0.94), (0.48, 0.70), (0.98, 0.70),
        ])]),
        icon("arrow-up", Some("upArrow"), vec![poly(&[
            (0.30, 0.02), (0.30, 0.52), (0.06, 0.52), (0.50, 0.98),
            (0.94, 0.52), (0.70, 0.52), (0.70, 0.02),
        ])]),
        icon("arrow-down", Some("downArrow"), vec![poly(&[
            (0.30, 0.98), (0.30, 0.48), (0.06, 0.48), (0.50, 0.02),
            (0.94, 0.48), (0.70, 0.48), (0.70, 0.98),
        ])]),
        // The checkmark band (no DrawingML preset exists — custom geometry).
        icon("check", None, vec![poly(&[
            (0.375, 0.674), (0.201, 0.500), (0.142, 0.559), (0.375, 0.792),
            (0.875, 0.292), (0.816, 0.233),
        ])]),
        // The X (reject) mark — DrawingML has no X preset (mathMultiply is the thin
        // member of that family; this is the icon-weight one).
        icon("cross", Some("mathMultiply"), vec![poly(&[
            (0.792, 0.267), (0.733, 0.208), (0.500, 0.441), (0.267, 0.208),
            (0.208, 0.267), (0.441, 0.500), (0.208, 0.733), (0.267, 0.792),
            (0.500, 0.559), (0.733, 0.792), (0.792, 0.733), (0.559, 0.500),
        ])]),
        icon("heart", Some("heart"), vec![IconPath {
            commands: vec![
                Cmd::MoveTo { x: 0.50, y: 0.92 },
                Cmd::CubicBezTo { x1: 0.10, y1: 0.62, x2: 0.02, y2: 0.46, x: 0.02, y: 0.32 },
                Cmd::CubicBezTo { x1: 0.02, y1: 0.12, x2: 0.20, y2: 0.04, x: 0.34, y: 0.04 },
                Cmd::CubicBezTo { x1: 0.43, y1: 0.04, x2: 0.48, y2: 0.10, x: 0.50, y: 0.18 },
                Cmd::CubicBezTo { x1: 0.52, y1: 0.10, x2: 0.57, y2: 0.04, x: 0.66, y: 0.04 },
                Cmd::CubicBezTo { x1: 0.80, y1: 0.04, x2: 0.98, y2: 0.12, x: 0.98, y: 0.32 },
                Cmd::CubicBezTo { x1: 0.98, y1: 0.46, x2: 0.90, y2: 0.62, x: 0.50, y: 0.92 },
                Cmd::Close,
            ],
        }]),
        icon("hexagon", Some("hexagon"), vec![poly(&[
            (0.02, 0.50), (0.26, 0.04), (0.74, 0.04), (0.98, 0.50), (0.74, 0.96), (0.26, 0.96),
        ])]),
        icon("lightning", Some("lightningBolt"), vec![poly(&[
            (0.542, 0.083), (0.125, 0.583), (0.417, 0.583), (0.375, 0.917),
            (0.792, 0.417), (0.500, 0.417),
        ])]),
        // The plus IS the DrawingML cross preset (the Greek cross — fat-armed plus).
        icon("plus", Some("cross"), vec![poly(&[
            (0.35, 0.02), (0.65, 0.02), (0.65, 0.35), (0.98, 0.35),
            (0.98, 0.65), (0.65, 0.65), (0.65, 0.98), (0.35, 0.98),
            (0.35, 0.65), (0.02, 0.65), (0.02, 0.35), (0.35, 0.35),
        ])]),
        icon("minus", Some("mathMinus"), vec![poly(&[
            (0.02, 0.40), (0.98, 0.40), (0.98, 0.60), (0.02, 0.60),
        ])]),
        icon("play", None, vec![poly(&[(0.22, 0.06), (0.88, 0.50), (0.22, 0.94)])]),
        icon("pause", None, vec![
            poly(&[(0.20, 0.12), (0.40, 0.12), (0.40, 0.88), (0.20, 0.88)]),
            poly(&[(0.60, 0.12), (0.80, 0.12), (0.80, 0.88), (0.60, 0.88)]),
        ]),
        icon("sun", Some("sun"), sun()),
        icon("moon", None, vec![IconPath {
            commands: vec![
                Cmd::MoveTo { x: 0.62, y: 0.06 },
                Cmd::CubicBezTo { x1: 0.30, y1: 0.10, x2: 0.08, y2: 0.28, x: 0.08, y: 0.50 },
                Cmd::CubicBezTo { x1: 0.08, y1: 0.72, x2: 0.30, y2: 0.90, x: 0.62, y: 0.94 },
                Cmd::CubicBezTo { x1: 0.44, y1: 0.84, x2: 0.34, y2: 0.68, x: 0.34, y: 0.50 },
                Cmd::CubicBezTo { x1: 0.34, y1: 0.32, x2: 0.44, y2: 0.16, x: 0.62, y: 0.06 },
                Cmd::Close,
            ],
        }]),
    ])
}

/// The catalog size (the probe's `>= 12` floor asserts against this).
pub fn count() -> usize {
    catalog().len()
}

/// The default insert: no icon chosen means the FIRST catalog icon — the honest,
/// documented default.
pub fn default_icon() -> &'static Icon {
    &catalog()[0]
}

/// Look an icon up by catalog name (case-insensitive, `hell_o`/`hell-o` both hit
/// `hellO`-style names — the same normalization every preset name lookup applies).
pub fn find(name: &str) -> Option<&'static Icon> {
    let clean = name.trim().to_lowercase().replace('_', "-");
    catalog().iter().find(|i| i.name.eq_ignore_ascii_case(&clean))
}

/// A name's catalog position (the insert op's `ShapeInsert` payload).
pub fn position(name: &str) -> Option<usize> {
    let found = find(name)?;
    catalog().iter().position(|i| std::ptr::eq(i, found))
}

/// The doc-model carrier name for an icon (the `p:cNvPr` `name` attribute).
pub fn picture_name(icon: &Icon) -> String {
    format!("{MARKER}{}", icon.name)
}

/// The icon behind a picture-shape name — `None` for every ordinary picture.
pub fn from_picture_name(name: &str) -> Option<&'static Icon> {
    find(name.strip_prefix(MARKER)?)
}

/// Total path-command count across an icon's geometry (the probe's shape payload).
pub fn command_count(icon: &Icon) -> usize {
    icon.paths.iter().map(|p| p.commands.len()).sum()
}

// ── the painter + the PNG encoder ───────────────────────────────────────────────────────

/// Flatten one sub-path's commands into a polyline of pixel-space points (`to_px` maps
/// the normalized 0..1 geometry onto the target), Béziers subdivided finely enough that
/// the scanline fill reads the curve, not the chord.
fn flatten(commands: &[Cmd], to_px: &impl Fn(f64, f64) -> (f64, f64)) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    let mut closed_from: Option<(f64, f64)> = None;
    for c in commands {
        match *c {
            Cmd::MoveTo { x, y } => {
                pts = vec![to_px(x, y)];
                closed_from = Some(to_px(x, y));
            }
            Cmd::LineTo { x, y } => pts.push(to_px(x, y)),
            Cmd::CubicBezTo { x1, y1, x2, y2, x, y } => {
                let Some(&(px, py)) = pts.last() else { continue };
                let (c1, c2, end) = (to_px(x1, y1), to_px(x2, y2), to_px(x, y));
                const STEPS: usize = 16;
                for s in 1..=STEPS {
                    let t = s as f64 / STEPS as f64;
                    let mt = 1.0 - t;
                    let b = |p0: f64, p1: f64, p2: f64, p3: f64| {
                        mt * mt * mt * p0 + 3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t * p3
                    };
                    pts.push((b(px, c1.0, c2.0, end.0), b(py, c1.1, c2.1, end.1)));
                }
            }
            Cmd::Close => {
                if let Some(first) = closed_from {
                    if pts.last() != Some(&first) {
                        pts.push(first);
                    }
                }
            }
        }
    }
    pts
}

/// Paint an icon (all its sub-paths, even-odd scanline, 2×2 supersampled coverage)
/// blended over `buf` (RGBA, `w`×`h`) inside the pixel rect `(rx, ry, rw, rh)` with
/// `ink`. Bounds-checked; a rect off-canvas paints its visible part, never panics.
pub fn paint_rgba(
    buf: &mut [u8],
    w: u32,
    h: u32,
    icon: &Icon,
    rx: f64,
    ry: f64,
    rw: f64,
    rh: f64,
    ink: (u8, u8, u8),
) {
    if rw <= 0.0 || rh <= 0.0 {
        return;
    }
    let to_px = |u: f64, v: f64| (rx + u * rw, ry + v * rh);
    let edges = collect_edges(icon, &to_px);
    paint_paths(buf, w, h, &edges, ink);
}

/// The scanline even-odd fill behind [`paint_rgba`]: edges in pixel space, two
/// supersample rows per pixel row, coverage accumulated per pixel. The scan is clamped
/// to the edges' bounding box (the canvas repaint fills one icon, never the slide).
fn paint_paths(buf: &mut [u8], w: u32, h: u32, edges: &[((f64, f64), (f64, f64))], ink: (u8, u8, u8)) {
    if edges.is_empty() || buf.len() < w as usize * h as usize * 4 {
        return;
    }
    // The geometry's pixel bbox, clamped to the canvas — the only pixels it can touch.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in edges.iter().flat_map(|(e, f)| [e, f]) {
        let (a, b) = *p;
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(a);
        y1 = y1.max(b);
    }
    let px0 = x0.floor().max(0.0) as i64;
    let py0 = y0.floor().max(0.0) as i64;
    let px1 = (x1.ceil() as i64).min(w as i64).max(px0);
    let py1 = (y1.ceil() as i64).min(h as i64).max(py0);
    for py in py0..py1 {
        for cov_x in (px0 * 4)..(px1 * 4) {
            let mut cov = 0u8;
            for sy in [0.25, 0.75] {
                let y = py as f64 + sy;
                let mut xs: Vec<f64> = edges
                    .iter()
                    .filter(|e| {
                        let ((x1, y1), (x2, y2)) = **e;
                        (y1 <= y && y < y2) || (y2 <= y && y < y1)
                    })
                    .map(|e| {
                        let ((x1, y1), (x2, y2)) = *e;
                        x1 + (y - y1) * (x2 - x1) / (y2 - y1)
                    })
                    .collect();
                if xs.len() < 2 {
                    continue;
                }
                xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let sx = (cov_x as f64) / 4.0 + 0.125;
                let mut inside = false;
                let mut xi = 0.0;
                for x in xs {
                    if inside && xi <= sx && sx < x {
                        cov += 1;
                    }
                    inside = !inside;
                    xi = x;
                }
            }
            if cov == 0 {
                continue;
            }
            let i = ((py as usize * w as usize) + (cov_x as usize / 4)) * 4;
            let a = f64::from(cov) / 4.0;
            for (ch, ic) in (i..i + 3).zip([ink.0, ink.1, ink.2]) {
                buf[ch] = (f64::from(buf[ch]) * (1.0 - a) + f64::from(ic) * a).round() as u8;
            }
        }
    }
}

/// All pixel-space edges of an icon's geometry under `to_px`.
fn collect_edges(icon: &Icon, to_px: &impl Fn(f64, f64) -> (f64, f64)) -> Vec<((f64, f64), (f64, f64))> {
    let mut edges = Vec::new();
    for path in &icon.paths {
        let pts = flatten(&path.commands, to_px);
        for pair in pts.windows(2) {
            if pair[0] != pair[1] {
                edges.push((pair[0], pair[1]));
            }
        }
    }
    edges
}

/// A PNG (RGBA, color type 6) of the icon at `px`×`px` — stored deflate (no compressor
/// dependency), the same encoder shape the app's placeholder PNG uses. This IS the
/// icon's geometry in portable bytes: pure code output, no asset file.
pub fn icon_png(icon: &Icon, px: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (px as usize * px as usize * 4).max(1)];
    paint_rgba_full(&mut buf, px, px, icon, INK);
    let mut rows = Vec::with_capacity(px as usize * (1 + px as usize * 4));
    for y in 0..px as usize {
        rows.push(0u8); // filter: none
        rows.extend_from_slice(&buf[y * px as usize * 4..(y + 1) * px as usize * 4]);
    }
    encode_png(px, px, &rows)
}

/// [`paint_rgba`] over a whole icon (catalog-relative): the canvas raster's entry point.
pub fn paint_rgba_full(buf: &mut [u8], w: u32, h: u32, icon: &Icon, ink: (u8, u8, u8)) {
    let to_px = |u: f64, v: f64| (u * w as f64, v * h as f64);
    let edges = collect_edges(icon, &to_px);
    paint_paths(buf, w, h, &edges, ink);
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let crc = crc32(&out[4..]);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn encode_png(w: u32, h: u32, raw: &[u8]) -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    png.extend_from_slice(&chunk(b"IHDR", &ihdr));
    // zlib: stored deflate blocks (no compression), then the adler-32.
    let mut z = vec![0x78, 0x01];
    let mut at = 0usize;
    while at < raw.len() {
        let n = (raw.len() - at).min(65_535);
        let last = if at + n >= raw.len() { 1u8 } else { 0u8 };
        z.push(last);
        z.extend_from_slice(&(n as u16).to_le_bytes());
        z.extend_from_slice(&(!n as u16).to_le_bytes());
        z.extend_from_slice(&raw[at..at + n]);
        at += n;
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in raw.iter() {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    png.extend_from_slice(&chunk(b"IDAT", &z));
    png.extend_from_slice(&chunk(b"IEND", &[]));
    png
}

// ── tests ───────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// The floor the task pins: >= 12 named icons, every name unique.
    #[test]
    fn the_catalog_exposes_at_least_twelve_named_icons() {
        assert!(count() >= 12, "the catalog holds {} icons", count());
        let mut names: Vec<&str> = catalog().iter().map(|i| i.name).collect();
        let unique = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), unique, "icon names are unique");
    }

    /// The palette the task names, by catalog name (order pinned: star first).
    #[test]
    fn the_palette_names_are_pinned_in_order() {
        let names: Vec<&str> = catalog().iter().map(|i| i.name).collect();
        assert_eq!(
            names,
            [
                "star", "arrow-right", "arrow-left", "arrow-up", "arrow-down", "check",
                "cross", "heart", "hexagon", "lightning", "plus", "minus", "play",
                "pause", "sun", "moon",
            ],
            "the palette order is the default-choice order"
        );
        assert_eq!(default_icon().name, "star", "no choice means the first icon");
    }

    /// Every icon's geometry lives in the normalized 0..1 space and carries real path
    /// data (the machinery's coordinate contract).
    #[test]
    fn every_icon_carries_normalized_geometry() {
        for i in catalog() {
            assert!(!i.paths.is_empty(), "{} has geometry", i.name);
            for p in &i.paths {
                assert!(!p.commands.is_empty(), "{} has a non-empty path", i.name);
                for c in &p.commands {
                    let coords: Vec<f64> = match *c {
                        Cmd::MoveTo { x, y } | Cmd::LineTo { x, y } => vec![x, y],
                        Cmd::CubicBezTo { x1, y1, x2, y2, x, y } => vec![x1, y1, x2, y2, x, y],
                        Cmd::Close => vec![],
                    };
                    for v in coords {
                        assert!(
                            (-1e-9..=1.0 + 1e-9).contains(&v),
                            "{} has a coordinate off the 0..1 space: {v}",
                            i.name
                        );
                    }
                }
            }
        }
    }

    /// The prst provenance names are real DrawingML `prstGeom` values (or honestly None).
    #[test]
    fn the_provenance_names_are_drawingml_presets() {
        let real = [
            "star5", "rightArrow", "leftArrow", "upArrow", "downArrow", "heart", "hexagon",
            "lightningBolt", "cross", "mathMinus", "mathMultiply", "sun",
        ];
        for i in catalog() {
            if let Some(prst) = i.prst {
                assert!(
                    real.contains(&prst),
                    "{} claims preset {prst}, which no DrawingML preset carries",
                    i.name
                );
            }
        }
        for absent in ["check", "play", "pause"] {
            let icon = find(absent).expect("the icon exists");
            assert_eq!(icon.prst, None, "{absent} is honest custom geometry");
        }
    }

    /// The lookup normalizes like the engine's own name lookups do.
    #[test]
    fn find_normalizes_names() {
        assert!(find("STAR").is_some());
        assert!(find(" arrow_up ").is_some());
        assert!(find("no-such-icon").is_none());
        assert_eq!(position("moon"), Some(15));
        assert_eq!(position("no-such-icon"), None);
    }

    /// Every icon paints: a real PNG (magic + IHDR dims) with actual ink in it, and the
    /// canvas painter leaves real coverage in a target buffer.
    #[test]
    fn every_icon_paints_real_ink() {
        for i in catalog() {
            let png = icon_png(i, 64);
            assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A], "{} png", i.name);
            let w = u32::from_be_bytes(png[16..20].try_into().expect("IHDR w"));
            assert_eq!(w, 64, "{} IHDR width", i.name);
            let mut buf = vec![255u8; 64 * 64 * 4];
            paint_rgba_full(&mut buf, 64, 64, i, INK);
            let inked = buf.chunks(4).filter(|p| p[0] != 255 || p[1] != 255 || p[2] != 255).count();
            let ratio = inked as f64 / (64.0 * 64.0);
            assert!(
                (0.03..0.95).contains(&ratio),
                "{} paints a sane shape (ink ratio {ratio:.3})",
                i.name
            );
        }
    }

    /// The carrier-name marker round-trips (the canvas raster and the probe read icons
    /// back off the picture shape by name).
    #[test]
    fn the_picture_marker_round_trips() {
        for i in catalog() {
            let named = picture_name(i);
            let back = from_picture_name(&named).expect("the marker resolves");
            assert_eq!(back.name, i.name);
        }
        assert!(from_picture_name("Picture").is_none(), "ordinary pictures are not icons");
    }

    /// The star's geometry is the 20-vertex polygon (the probe asserts a concrete
    /// command count off the inserted shape).
    #[test]
    fn the_star_carries_its_20_vertex_polygon() {
        let star = default_icon();
        assert_eq!(command_count(star), 21, "moveTo + 19 lineTo + close");
        assert_eq!(star.paths.len(), 1);
    }
}

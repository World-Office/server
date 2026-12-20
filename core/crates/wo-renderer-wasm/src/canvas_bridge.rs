//! Canvas bridge module for bridging wo-renderer Canvas to Web Canvas API.
//!
//! This module provides handle-based canvas management, allowing JavaScript
//! code to create and manipulate canvas instances without directly managing
//! Rust Canvas objects. Each canvas is assigned a unique integer handle.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::sync::OnceLock;
use wasm_bindgen::prelude::*;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};
use wo_renderer::{Canvas, Color, FontLibrary};

/// Liberation Sans family — regular, bold, italic, bold-italic. Loaded into BOTH the layout
/// engine (`layout_engine_with_fonts`) and every raster canvas (`create_canvas`): wasm has no
/// system fonts, and a library with only the regular face renders bold/italic as regular.
#[cfg(target_arch = "wasm32")]
pub const LIBERATION_FONTS: &[&[u8]] = &[
    include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Bold.ttf"),
    include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Italic.ttf"),
    include_bytes!("../../../../assets/fonts/liberation/LiberationSans-BoldItalic.ttf"),
];

/// The same family on EVERY target, so a host test can give a layout engine deterministic
/// advances instead of the host's font set. `LayoutEngine::new()` starts with an empty
/// library and measures with a fallback metric, which moves where a word may break — a
/// hyphenation test that asserts an exact break point has to pin the font, or it passes on
/// one machine and fails on the next. `LIBERATION_FONTS` above is wasm-only (the host canvas
/// needs italic/bold-italic too); these two are what layout measures with.
pub const LIBERATION_FONTS_HOST: &[&[u8]] = &[
    include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Bold.ttf"),
];

/// Global canvas instance store.
///
/// Maps canvas handles to Canvas instances. Uses OnceLock for lazy initialization
/// and a Mutex to provide interior mutability for WASM.
static CANVAS_STORE: OnceLock<Mutex<HashMap<u32, Canvas>>> = OnceLock::new();

/// Next available canvas handle. Atomic because host tests run in parallel.
static NEXT_HANDLE: AtomicU32 = AtomicU32::new(1);

/// Generate a new unique canvas handle.
fn next_handle() -> u32 {
    NEXT_HANDLE.fetch_add(1, Ordering::Relaxed)
}

/// Create a new offscreen canvas with the given dimensions.
///
/// # Arguments
/// * `width` - Canvas width in pixels
/// * `height` - Canvas height in pixels
///
/// # Returns
/// * `u32` - Unique handle for the canvas instance
///
/// # Example
/// ```javascript
/// const handle = create_canvas(800, 600);
/// // Use handle for subsequent operations
/// ```
#[wasm_bindgen]
pub fn create_canvas(width: u32, height: u32) -> u32 {
    if width == 0 || height == 0 {
        return 0; // Invalid dimensions
    }

    let mut canvas = Canvas::new(width, height);
    #[cfg(target_arch = "wasm32")]
    {
        let mut font_lib = FontLibrary::new();
        for font in LIBERATION_FONTS {
            font_lib.load_font(font);
        }
        canvas.set_font_library(font_lib);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        canvas.set_font_library(FontLibrary::new());
    }
    let handle = next_handle();

    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(handle, canvas);

    handle
}

/// Render a rectangle on a canvas.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
/// * `x` - Rectangle x coordinate
/// * `y` - Rectangle y coordinate
/// * `w` - Rectangle width
/// * `h` - Rectangle height
/// * `color` - CSS color string (e.g., "#FF0000", "rgb(255,0,0)", "red")
///
/// # Returns
/// * `Result<(), String>` - Ok(()) on success, error message on failure
///
/// # Example
/// ```javascript
/// render_rect(handle, 10, 10, 100, 100, "#FF0000");
/// ```
#[wasm_bindgen]
pub fn render_rect(handle: u32, x: f32, y: f32, w: f32, h: f32, color: &str) -> Result<(), String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    let canvas = store
        .get_mut(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    // Parse color string
    let parsed_color = parse_color(color)?;

    use wo_renderer::color::Paint;
    canvas.set_fill(Paint::Color(parsed_color));
    canvas.fill_rect(x, y, w, h);

    Ok(())
}

/// Render text on a canvas.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
/// * `text` - Text string to render
/// * `x` - Text x coordinate
/// * `y` - Text y coordinate (baseline)
/// * `color` - CSS color string (optional, defaults to black)
/// * `size` - Font size in pixels (optional, defaults to 12)
///
/// # Returns
/// * `Result<(), String>` - Ok(()) on success, error message on failure
///
/// # Example
/// ```javascript
/// render_text(handle, "Hello, World!", 50, 50, "#000000", 16);
/// ```
#[wasm_bindgen]
pub fn render_text(
    handle: u32,
    text: &str,
    x: f32,
    y: f32,
    color: Option<String>,
    size: Option<f32>,
) -> Result<(), String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    let canvas = store
        .get_mut(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    // Parse color (default to black)
    let parsed_color = if let Some(c) = color {
        parse_color(&c)?
    } else {
        Color::BLACK
    };

    let font_size = size.unwrap_or(12.0);

    canvas.draw_text(
        text,
        x as f64,
        y as f64,
        font_size as f64,
        "sans-serif",
        parsed_color,
    );

    Ok(())
}

/// Render an image on a canvas.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
/// * `image_data` - Image bytes (PNG, JPEG, etc.)
/// * `x` - Destination x coordinate
/// * `y` - Destination y coordinate
/// * `w` - Destination width in pixels
/// * `h` - Destination height in pixels
///
/// # Returns
/// * `Result<(), String>` - Ok(()) on success, error message on failure
#[wasm_bindgen]
pub fn render_image(
    handle: u32,
    image_data: &[u8],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Result<(), String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    let canvas = store
        .get_mut(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    canvas.draw_image(image_data, x, y, w, h)
}

/// Flush canvas pixel data to a Web Canvas element.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
/// * `canvas_id` - ID of the HTML canvas element to render to
///
/// # Returns
/// * `Result<(), String>` - Ok(()) on success, error message on failure
///
/// # Example
/// ```javascript
/// flush_to_canvas(handle, "myCanvas");
/// ```
#[wasm_bindgen]
pub fn flush_to_canvas(handle: u32, canvas_id: &str) -> Result<(), String> {
    if canvas_id.is_empty() {
        return Err("Canvas ID is required".to_string());
    }

    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let canvas = store
        .get(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    // Get the browser window and document
    let window = web_sys::window().ok_or_else(|| "Failed to get window object".to_string())?;
    let document = window
        .document()
        .ok_or_else(|| "Failed to get document object".to_string())?;

    // Get the canvas element
    let html_canvas = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| format!("Canvas element '{}' not found", canvas_id))?
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| "Element is not a canvas".to_string())?;

    // Get 2D rendering context
    let ctx = html_canvas
        .get_context("2d")
        .map_err(|e| {
            format!(
                "Failed to get 2d context: {}",
                e.as_string().unwrap_or_default()
            )
        })?
        .ok_or_else(|| "2d context is not available".to_string())?
        .dyn_into::<CanvasRenderingContext2d>()
        .map_err(|_| "Context is not 2d context".to_string())?;

    // Get pixel data from Rust canvas
    let rgba_bytes = canvas.to_rgba_bytes();

    // Create ImageData from the pixel buffer
    let image_data = ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(&rgba_bytes),
        canvas.width,
        canvas.height,
    )
    .map_err(|e| {
        format!(
            "Failed to create ImageData: {}",
            e.as_string().unwrap_or_default()
        )
    })?;

    // Draw the image data to the canvas
    ctx.put_image_data(&image_data, 0.0, 0.0).map_err(|e| {
        format!(
            "Failed to put image data: {}",
            e.as_string().unwrap_or_default()
        )
    })?;

    Ok(())
}

/// Get the raw RGBA pixel data from a canvas.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
///
/// # Returns
/// * `Vec<u8>` - RGBA pixel data (4 bytes per pixel, row-major order)
///
/// # Example
/// ```javascript
/// const pixels = get_pixel_data(handle);
/// // pixels[0] = R, pixels[1] = G, pixels[2] = B, pixels[3] = A
/// ```
#[wasm_bindgen]
pub fn get_pixel_data(handle: u32) -> Result<Vec<u8>, String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let canvas = store
        .get(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    Ok(canvas.to_rgba_bytes())
}

/// Release a canvas and free its memory.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
///
/// # Returns
/// * `Result<(), String>` - Ok(()) on success, error message on failure
#[wasm_bindgen]
pub fn release_canvas(handle: u32) -> Result<(), String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    if store.remove(&handle).is_none() {
        return Err(format!("Canvas handle {} not found", handle));
    }
    Ok(())
}

/// Get canvas dimensions.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
///
/// # Returns
/// * `String` - JSON string with width and height
#[wasm_bindgen]
pub fn get_canvas_size(handle: u32) -> Result<String, String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let canvas = store
        .get(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    let size = serde_json::json!({
        "width": canvas.width,
        "height": canvas.height,
    });

    Ok(size.to_string())
}

/// Clear a canvas to transparent.
///
/// # Arguments
/// * `handle` - Canvas handle from create_canvas()
///
/// # Returns
/// * `Result<(), String>` - Ok(()) on success, error message on failure
#[wasm_bindgen]
pub fn clear_canvas(handle: u32) -> Result<(), String> {
    let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    let canvas = store
        .get_mut(&handle)
        .ok_or_else(|| format!("Canvas handle {} not found", handle))?;

    canvas.clear();
    Ok(())
}

/// Parse a CSS color string to a Color.
///
/// Supports: hex (#RRGGBB, #RGB), rgb(r,g,b), rgba(r,g,b,a), and named colors.
fn parse_color(color: &str) -> Result<Color, String> {
    let color = color.trim();

    // Use Color::from_hex if available for hex colors
    if color.starts_with('#') {
        return Color::from_hex(color).ok_or_else(|| "Invalid hex color format".to_string());
    }

    // rgb() and rgba()
    if color.starts_with("rgb") {
        let (has_alpha, inner) = if color.starts_with("rgba(") {
            (true, color.strip_prefix("rgba(").ok_or("Invalid rgba")?)
        } else {
            (false, color.strip_prefix("rgb(").ok_or("Invalid rgb")?)
        };
        let inner = inner
            .strip_suffix(')')
            .ok_or("Missing closing parenthesis")?;

        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 3 + (has_alpha as usize) {
            return Err("Invalid rgb/rgba format".to_string());
        }

        let r: f32 = parts[0]
            .trim()
            .parse::<f32>()
            .map_err(|_| "Invalid red value".to_string())?
            / 255.0;
        let g: f32 = parts[1]
            .trim()
            .parse::<f32>()
            .map_err(|_| "Invalid green value".to_string())?
            / 255.0;
        let b: f32 = parts[2]
            .trim()
            .parse::<f32>()
            .map_err(|_| "Invalid blue value".to_string())?
            / 255.0;
        let a: f32 = if has_alpha {
            parts[3]
                .trim()
                .parse::<f32>()
                .map_err(|_| "Invalid alpha value".to_string())?
        } else {
            1.0
        };

        return Ok(Color::new(r, g, b, a));
    }

    // Named colors (basic set)
    match color.to_lowercase().as_str() {
        "red" => Ok(Color::RED),
        "green" => Ok(Color::GREEN),
        "blue" => Ok(Color::BLUE),
        "black" => Ok(Color::BLACK),
        "white" => Ok(Color::WHITE),
        "yellow" => Ok(Color::rgb(1.0, 1.0, 0.0)),
        "cyan" => Ok(Color::rgb(0.0, 1.0, 1.0)),
        "magenta" => Ok(Color::rgb(1.0, 0.0, 1.0)),
        "transparent" => Ok(Color::new(0.0, 0.0, 0.0, 0.0)),
        _ => Err(format!("Unknown color: {}", color)),
    }
}

// ── shape rasterization ──────────────────────────────────────────────────────────────────
//
// The layout engine paints a page's images with [`Canvas::draw_image`], which sniffs PNG /
// JPEG bytes. A floating shape is not an image — so the layout engine rasterizes each
// `DocxShape` to a small PNG here (host and wasm, the same code path) and lands it among the
// page's images: the shape APPEARS on the page, behind the text, with its fill, outline,
// selection ring and — where the rasterizer's font library has faces — its text.

use wo_ooxml::model::{DocxChart, DocxShape};

/// Parse a bare `RRGGBB` hex colour (the model's `DocxShape::fill` / `line` form, no `#`).
fn hex_color(hex: &str) -> Option<Color> {
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Color::new(
        byte(0)? as f32 / 255.0,
        byte(2)? as f32 / 255.0,
        byte(4)? as f32 / 255.0,
        1.0,
    ))
}

/// CRC-32 (IEEE, polynomial 0xEDB88320) of `data`, big-endian — a PNG chunk's checksum.
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// One PNG chunk: length (big-endian), type, data, CRC-32 over type + data.
fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// Encode 8-bit RGBA pixel data as a PNG — no dependency, no compression: the IDAT is a zlib
/// stream (0x78 0x01) of STORED deflate blocks over the unfiltered scanlines (one 0 filter
/// byte per row), each block at most 65 535 bytes, closed by the stream's Adler-32. Every
/// PNG decoder — including the `image` crate the tests decode with — accepts stored blocks.
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    assert_eq!(
        rgba.len(),
        (width as usize) * (height as usize) * 4,
        "encode_png: the buffer is width×height RGBA8"
    );
    // The unfiltered scanlines: every row leads with filter type 0 (None).
    let mut raw = Vec::with_capacity((width as usize + 1) * (height as usize));
    let stride = (width as usize) * 4;
    for y in 0..height as usize {
        raw.push(0u8);
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    // zlib stream header (deflate, 32 KiB window, fastest), then the stored blocks.
    let mut idat = vec![0x78u8, 0x01u8];
    let mut blocks = raw.as_slice();
    while !blocks.is_empty() {
        let (chunk, rest) = blocks.split_at(blocks.len().min(65_535));
        let last = rest.is_empty();
        idat.push(if last { 1 } else { 0 });
        idat.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        idat.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        idat.extend_from_slice(chunk);
        blocks = rest;
    }
    idat.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit depth, RGBA, deflate, adaptive, no interlace
    png_chunk(&mut png, b"IHDR", &ihdr);
    png_chunk(&mut png, b"IDAT", &idat);
    png_chunk(&mut png, b"IEND", &[]);
    png
}

/// Adler-32 of `data` (the zlib stream's trailing checksum).
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

/// The shape's default fill / outline — Word's accent blue, when the shape carries no colour.
const SHAPE_DEFAULT_FILL: &str = "2E74B5";
const SHAPE_DEFAULT_LINE: &str = "1F4E79";
/// The selection ring a selected shape rasterizes with — the same accent the caret paints.
const SHAPE_RING: &str = "2F6FED";

/// Rasterize one `DocxShape` to a PNG of `width_px` × `height_px`: the geometry (rect and
/// roundRect as a fill with an outline of fill bands — a stroked axis-aligned rect path
/// floods the whole bounding box; ellipse, diamond and triangle as stroked polygon paths;
/// `line` as a stroked horizontal rule), the selection ring when `selected`, and the shape's
/// text centred where the rasterizer's font library has faces (an empty library draws no
/// glyphs — the geometry still paints). The rasterizer's own `FontLibrary::new()` has system
/// faces on the host; wasm engines load Liberation into the LAYOUT engine's library, which
/// is not clonable — so shape text is best-effort by design, the geometry never is.
pub fn rasterize_shape_png(shape: &DocxShape, width_px: u32, height_px: u32) -> Vec<u8> {
    let w = width_px.clamp(2, 4096);
    let h = height_px.clamp(2, 4096);
    let mut canvas = Canvas::new(w, h);
    canvas.set_font_library(FontLibrary::new());
    let fill = shape
        .fill
        .as_deref()
        .and_then(hex_color)
        .unwrap_or_else(|| hex_color(SHAPE_DEFAULT_FILL).expect("constant hex"));
    let line = shape
        .line
        .as_deref()
        .and_then(hex_color)
        .unwrap_or_else(|| hex_color(SHAPE_DEFAULT_LINE).expect("constant hex"));

    // The geometry lives inside a 2-px outline: fill bands for the boxed kinds (a stroked
    // rect path floods its bounding box), stroked paths for the round ones.
    let band = 2.0f32;
    let (fx, fy) = (band, band);
    let (fw, fh) = (w as f32 - 2.0 * band, h as f32 - 2.0 * band);
    use wo_renderer::color::Paint;
    match shape.shape_type.as_str() {
        "ellipse" | "oval" | "circle" => {
            canvas.set_fill(Paint::Color(fill));
            canvas.begin_path();
            canvas.ellipse(w as f32 / 2.0, h as f32 / 2.0, fw / 2.0, fh / 2.0);
            canvas.fill();
            canvas.set_stroke(Paint::Color(line));
            canvas.stroke();
        }
        "diamond" | "triangle" | "isocelesTriangle" => {
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let points: [(f32, f32); 3] = if shape.shape_type == "diamond" {
                [(cx, fy), (fx + fw, cy), (cx, fy + fh)]
            } else {
                [(cx, fy), (fx + fw, fy + fh), (fx, fy + fh)]
            };
            canvas.set_fill(Paint::Color(fill));
            canvas.begin_path();
            let (first, rest) = points.split_first().expect("three points");
            canvas.move_to(first.0, first.1);
            for (x, y) in rest {
                canvas.line_to(*x, *y);
            }
            canvas.close_path();
            canvas.fill();
            canvas.set_stroke(Paint::Color(line));
            canvas.stroke();
        }
        "line" => {
            canvas.set_stroke(Paint::Color(line));
            canvas.begin_path();
            canvas.move_to(fx, h as f32 / 2.0);
            canvas.line_to(fx + fw, h as f32 / 2.0);
            canvas.stroke();
        }
        // rect, roundRect, text-box shapes and anything boxed: an outline block with the
        // fill inset inside it (a rounded rect's corners paint square — the geometry the
        // hit-test reasons about is the box anyway).
        _ => {
            canvas.set_fill(Paint::Color(line));
            canvas.fill_rect(fx, fy, fw, fh);
            canvas.set_fill(Paint::Color(fill));
            canvas.fill_rect(fx + band, fy + band, fw - 2.0 * band, fh - 2.0 * band);
        }
    }

    // The selection ring: a 2-px band just inside every edge, the overlay's highlight as far
    // as a rasterized shape can carry one.
    if shape.selected {
        canvas.set_fill(Paint::Color(hex_color(SHAPE_RING).expect("constant hex")));
        let edge = 2.0;
        let (rx, ry) = (0.0, 0.0);
        let (rw, rh) = (w as f32, h as f32);
        canvas.fill_rect(rx, ry, rw, edge);
        canvas.fill_rect(rx, ry + rh - edge, rw, edge);
        canvas.fill_rect(rx, ry, edge, rh);
        canvas.fill_rect(rx + rw - edge, ry, edge, rh);
    }

    // The shape's text (its text-box paragraphs joined), drawn when faces exist.
    let text: String = shape
        .text
        .iter()
        .flat_map(|p| p.runs.iter().map(|r| r.text.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    if !text.is_empty() {
        let size = (h as f32 * 0.25).clamp(8.0, 16.0);
        canvas.draw_text(
            &text,
            6.0,
            (h as f32 / 2.0 + size * 0.35) as f64,
            size as f64,
            "sans-serif",
            line,
        );
    }

    encode_png(&canvas.to_rgba_bytes(), w, h)
}

// ── chart rasterization (X-CHART-WIRE) ───────────────────────────────────────────────────
//
// A document chart (`DocxBody::charts`) rides the same image leg: the layout's chart pre-pass
// rasterizes each `DocxChart` to a PNG here and lands it among the page's images, so the chart
// APPEARS on the page behind the text. The painting is the chart renderer's own —
// `wo_chart::render` onto the SAME `wo_renderer::canvas::Canvas` the page painter draws with
// (a 3-D projection through `wo_chart::render_3d` when the chart's rotation angles the plot).

/// A font library for a chart raster: the embedded Liberation family on wasm (no system
/// fonts there — the same faces `create_canvas` loads), the host's set otherwise.
fn raster_font_library() -> FontLibrary {
    let mut lib = FontLibrary::new();
    #[cfg(target_arch = "wasm32")]
    for font in LIBERATION_FONTS {
        lib.load_font(font);
    }
    #[cfg(not(target_arch = "wasm32"))]
    for font in LIBERATION_FONTS_HOST {
        lib.load_font(font);
    }
    lib
}

/// Rasterize one `DocxChart` to a PNG of `width_px` × `height_px`: the renderer paints the
/// chart (title, axes, gridlines, the plot, the legend — the elements the chart shows) over
/// the page white, and a selected chart carries the selection ring (the shape's, so one
/// highlight reads for every floating object). A chart the renderer refuses (its `Err`) still
/// paints — a light frame with the title — never an invisible object the hit-test would
/// still select. The raster's size is the chart's own extent; the painter draws it at the
/// rect the layout placed (`layout.rs` `chart_rect`).
pub fn rasterize_chart_png(chart: &DocxChart, width_px: u32, height_px: u32) -> Vec<u8> {
    use crate::ops::chart_model::{is_3d, view_3d, wo_chart_of, ChartModel};
    let w = width_px.clamp(2, 4096);
    let h = height_px.clamp(2, 4096);
    let mut canvas = Canvas::new(w, h);
    canvas.set_font_library(raster_font_library());
    let model = ChartModel::from_docx(chart);
    let wo = wo_chart_of(&model);
    let rect = wo_chart::Rect::new(0.0, 0.0, w as f32, h as f32);
    let painted = if is_3d(&model.rotation) {
        wo_chart::render::render_3d(&wo, &mut canvas, rect, view_3d(&model.rotation))
    } else {
        wo_chart::render(&wo, &mut canvas, rect)
    };
    if painted.is_err() {
        // The renderer refused this chart: a light frame and the title, so the object is
        // visible and honestly empty (an invisible object the hit-test still selects would be
        // the lie). Nothing else reads the refusal here — the frame IS the message.
        canvas.set_fill(wo_renderer::color::Paint::Color(Color::WHITE));
        canvas.fill_rect(0.0, 0.0, w as f32, h as f32);
        canvas.set_stroke(wo_renderer::color::Paint::Color(Color::new(
            0.75, 0.75, 0.75, 1.0,
        )));
        canvas.stroke_rect(1.0, 1.0, w as f32 - 2.0, h as f32 - 2.0);
        if !chart.title.is_empty() {
            canvas.draw_text(&chart.title, 8.0, 24.0, 14.0, "sans-serif", Color::BLACK);
        }
    }
    if chart.selected {
        canvas.set_fill(wo_renderer::color::Paint::Color(
            hex_color(SHAPE_RING).expect("constant hex"),
        ));
        let edge = 2.0;
        let (rw, rh) = (w as f32, h as f32);
        canvas.fill_rect(0.0, 0.0, rw, edge);
        canvas.fill_rect(0.0, rh - edge, rw, edge);
        canvas.fill_rect(0.0, 0.0, edge, rh);
        canvas.fill_rect(rw - edge, 0.0, edge, rh);
    }
    encode_png(&canvas.to_rgba_bytes(), w, h)
}

/// Public accessor for lib.rs to get the CANVAS_STORE reference.
pub fn get_canvas_store() -> &'static Mutex<HashMap<u32, Canvas>> {
    CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_canvas() {
        let handle = create_canvas(100, 100);
        assert_ne!(handle, 0);

        let store = CANVAS_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let store = store.lock().unwrap();
        assert!(store.contains_key(&handle));
    }

    #[test]
    fn test_create_canvas_zero_dimensions() {
        let handle = create_canvas(0, 100);
        assert_eq!(handle, 0);

        let handle = create_canvas(100, 0);
        assert_eq!(handle, 0);
    }

    #[test]
    fn test_render_rect() {
        let handle = create_canvas(100, 100);
        let result = render_rect(handle, 10.0, 10.0, 50.0, 50.0, "#FF0000");
        assert!(result.is_ok());
    }

    /// The PNG encoder writes a decodable image: the `image` crate reads the exact width,
    /// height and pixel colours back out of the bytes.
    #[test]
    fn encode_png_round_trips_through_the_image_decoder() {
        let (w, h) = (3u32, 2u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for px in rgba.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[0xFF, 0x00, 0x00, 0xFF]);
        }
        let png = encode_png(&rgba, w, h);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        let decoded = image::load_from_memory(&png).expect("a valid PNG");
        assert_eq!((decoded.width(), decoded.height()), (w, h));
        let rgba = decoded.to_rgba8();
        assert_eq!(rgba.get_pixel(1, 1).0, [0xFF, 0x00, 0x00, 0xFF]);
    }

    /// A rect shape rasterizes to its box: the fill inside, the outline band at the inset,
    /// the page-white margin outside — decodable, the right size, the right pixels.
    #[test]
    fn a_rect_shape_rasterizes_with_its_fill_and_outline() {
        let shape = DocxShape {
            shape_type: "rect".into(),
            width_emu: 40 * 9525,
            height_emu: 30 * 9525,
            fill: Some("FF0000".into()),
            line: Some("0000FF".into()),
            ..Default::default()
        };
        let png = rasterize_shape_png(&shape, 40, 30);
        let decoded = image::load_from_memory(&png).expect("a valid PNG");
        assert_eq!((decoded.width(), decoded.height()), (40, 30));
        let px = decoded.to_rgba8();
        assert_eq!(px.get_pixel(20, 15).0[..3], [0xFF, 0x00, 0x00], "the fill");
        assert_eq!(
            px.get_pixel(3, 3).0[..3],
            [0x00, 0x00, 0xFF],
            "the outline band"
        );
        assert_eq!(px.get_pixel(0, 0).0, [255, 255, 255, 255], "the margin");
    }

    /// An ellipse fills its inscribed oval: the centre is the fill, the bounding box's corner
    /// stays page-white (a rect's corner would be fill).
    #[test]
    fn an_ellipse_rasterizes_inside_its_box() {
        let shape = DocxShape {
            shape_type: "ellipse".into(),
            width_emu: 60 * 9525,
            height_emu: 40 * 9525,
            fill: Some("00AA00".into()),
            ..Default::default()
        };
        let decoded =
            image::load_from_memory(&rasterize_shape_png(&shape, 60, 40)).expect("a valid PNG");
        let px = decoded.to_rgba8();
        assert_eq!(
            px.get_pixel(30, 20).0[..3],
            [0x00, 0xAA, 0x00],
            "the centre"
        );
        assert_eq!(
            px.get_pixel(0, 0).0[..3],
            [255, 255, 255],
            "the corner stays outside the oval"
        );
    }

    /// A selected shape rasterizes with the selection ring: the very edge pixels carry the
    /// ring colour, not the fill.
    #[test]
    fn a_selected_shape_carries_the_selection_ring() {
        let shape = DocxShape {
            shape_type: "rect".into(),
            width_emu: 30 * 9525,
            height_emu: 20 * 9525,
            fill: Some("FF0000".into()),
            selected: true,
            ..Default::default()
        };
        let decoded =
            image::load_from_memory(&rasterize_shape_png(&shape, 30, 20)).expect("a valid PNG");
        let px = decoded.to_rgba8();
        let ring = px.get_pixel(0, 10).0;
        assert_ne!(
            &ring[..3],
            [0xFF, 0x00, 0x00],
            "the edge is the ring, not the fill"
        );
        let unselected = DocxShape {
            selected: false,
            ..shape.clone()
        };
        let plain = image::load_from_memory(&rasterize_shape_png(&unselected, 30, 20))
            .expect("a valid PNG")
            .to_rgba8();
        assert_ne!(px.get_pixel(0, 10).0, plain.get_pixel(0, 10).0);
    }

    #[test]
    fn test_render_rect_invalid_handle() {
        let result = render_rect(999, 10.0, 10.0, 50.0, 50.0, "#FF0000");
        assert!(result.is_err());
    }

    #[test]
    fn test_render_text() {
        let handle = create_canvas(100, 100);
        let result = render_text(handle, "Test", 10.0, 50.0, None, None);
        assert!(result.is_ok());
    }

    #[test]
    fn test_get_pixel_data() {
        let handle = create_canvas(100, 100);
        let result = get_pixel_data(handle);
        assert!(result.is_ok());

        let pixels = result.unwrap();
        assert_eq!(pixels.len(), 100 * 100 * 4);
    }

    #[test]
    fn test_release_canvas() {
        let handle = create_canvas(100, 100);
        let result = release_canvas(handle);
        assert!(result.is_ok());

        let result = get_pixel_data(handle);
        assert!(result.is_err());
    }

    #[test]
    fn test_get_canvas_size() {
        let handle = create_canvas(800, 600);
        let result = get_canvas_size(handle);
        assert!(result.is_ok());

        let json = result.unwrap();
        assert!(json.contains("800"));
        assert!(json.contains("600"));
    }

    #[test]
    fn test_clear_canvas() {
        let handle = create_canvas(100, 100);
        render_rect(handle, 0.0, 0.0, 100.0, 100.0, "#FF0000").unwrap();

        let result = clear_canvas(handle);
        assert!(result.is_ok());

        // Canvas should be transparent now
        let pixels = get_pixel_data(handle).unwrap();
        assert_eq!(pixels[3], 0); // Alpha channel is 0 (transparent)
    }

    #[test]
    fn test_parse_color_hex() {
        let color = parse_color("#FF0000").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 0.0);
        assert_eq!(color.b, 0.0);
        assert_eq!(color.a, 1.0);

        let color = parse_color("#F00").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 0.0);
        assert_eq!(color.b, 0.0);

        let color = parse_color("#FF000080").unwrap();
        assert!((color.a - 128.0 / 255.0).abs() < 0.001);
    }

    #[test]
    fn test_parse_color_rgb() {
        let color = parse_color("rgb(255, 0, 0)").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 0.0);
        assert_eq!(color.b, 0.0);

        let color = parse_color("rgba(255, 0, 0, 0.5)").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.a, 0.5);
    }

    #[test]
    fn test_parse_color_named() {
        let color = parse_color("red").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 0.0);
        assert_eq!(color.b, 0.0);

        let color = parse_color("white").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 1.0);
        assert_eq!(color.b, 1.0);

        let color = parse_color("yellow").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 1.0);
        assert_eq!(color.b, 0.0);

        let color = parse_color("cyan").unwrap();
        assert_eq!(color.r, 0.0);
        assert_eq!(color.g, 1.0);
        assert_eq!(color.b, 1.0);

        let color = parse_color("magenta").unwrap();
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 0.0);
        assert_eq!(color.b, 1.0);
    }

    #[test]
    fn test_parse_color_invalid() {
        let result = parse_color("invalid");
        assert!(result.is_err());

        let result = parse_color("#GG0000");
        assert!(result.is_err());
    }
}

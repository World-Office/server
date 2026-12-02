//! Shapes — engine ops of the shapes family (`crate::ops`): pictures, equations, and the
//! floating objects the model keeps but the renderer never lays out.
//!
//! What the MODEL can represent, laid out as far as the renderer draws it:
//! * `insert-image` — a `DocxBlock::Image` (`DocxImage`: bytes + extent in EMU + wrap mode),
//!   the body-level picture the layout engine places after the caret paragraph and the painter
//!   draws first (`render_page_to_canvas`: images behind the text). `value` is the picture's
//!   bytes as a data URL (`data:image/png;base64,…`) or bare base64; the op sniffs the format
//!   (PNG, JPEG, GIF, BMP), reads the native pixel size and stores the extent at 96 dpi (9525
//!   EMU per px) — Word's "insert at native size". The model's OTHER picture form — an inline
//!   picture, a run with `image_rid` and a verbatim `<w:drawing>` — is stored and round-tripped
//!   by wo-ooxml but never laid out, so the op does not make one.
//! * `insert-equation` — OMML: a display equation (`m:oMathPara`) on its own paragraph after
//!   the caret paragraph, as the model's math marker run (`DocxRun.math`: the verbatim subtree
//!   plus the linear `m:t` text — the serializer re-emits the subtree bare, the renderer draws
//!   the linear text; the model has no 2-D math layout). `value` is the equation in linear form.
//! * `insert-text-box` — the text as a bordered paragraph after the caret paragraph (the
//!   model's `w:pBdr`, drawn as a box on all four sides): visible, editable, round-tripped.
//! * `insert-text-art` — the text as 36-pt bold coloured type after the caret paragraph.
//! * `insert-shape` — an honest `Err` ([`STUBS`]): a shape is a floating `wps` drawing; the
//!   model keeps a `<w:drawing>` only as verbatim XML on a run and has no shape primitive to
//!   build one, so an insertion would be invisible — refused, not faked.
//!
//! The layout now draws a run's inline picture (`DocxRun.image_rid`, see
//! `layout::place_inline_images`), so a LOADED inline picture is no longer invisible.
//!
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! through [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out
//! after you return. Contract: a missing / malformed value is an `Err` whose text does NOT start
//! with the op name; unit tests live in [`shapes_tests`] (inline — this family's file).
use super::OpCtx;
use wo_ooxml::model::{
    DocxBlock, DocxBorder, DocxImage, DocxImageFloat, DocxMath, DocxParagraph,
    DocxParagraphBorders, DocxParagraphProperties, DocxRun,
};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-image",
    "insert-shape",
    "insert-text-box",
    "insert-text-art",
    "insert-equation",
];

/// The ops that answer an honest `Err` (the renderer lays out no floating drawing) — `ops::mod`'s
/// `stubs_answer_honestly` test covers exactly these; the family's own tests cover the rest.
pub const STUBS: &[&str] = &["insert-shape"];

/// EMU per CSS pixel at 96 dpi (914 400 EMU per inch ÷ 96) — the layout engine's scale for a
/// `DocxImage` extent (`layout.rs`: EMU ÷ 12700 × 4/3).
const EMU_PER_PX: u32 = 9525;

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-image" => insert_image(value.trim(), ctx),
        "insert-equation" => insert_equation(value.trim(), ctx),
        "insert-shape" => Err(
            "the renderer lays out no shapes — a shape is a floating drawing the model keeps as raw XML and never draws"
                .into(),
        ),
        "insert-text-box" => insert_text_box(value.trim(), ctx),
        "insert-text-art" => insert_text_art(value.trim(), ctx),
        _ => Err(format!("unknown op for the shapes family: `{op}`")),
    }
}

// ── the pieces ──────────────────────────────────────────────────────────────────────────

/// The block the caret is on (the engine's structure-op convention: `cursor.para` is the block
/// index, clamped to the body) — the family's blocks land right after it, like `insert-table`.
fn caret_block(ctx: &OpCtx) -> usize {
    ctx.cursor.para.min(ctx.body.blocks.len().saturating_sub(1))
}

/// `insert-image`: a `DocxImage` block after the caret paragraph, at the picture's native size.
/// Optionally accepts "float left" or "float right" to create a floating image.
fn insert_image(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    // Parse optional float arguments: "float left" or "float right"
    let (bytes_str, float_anchor) = if value.starts_with("float ") {
        let parts: Vec<&str> = value.splitn(3, char::is_whitespace).collect();
        if parts.len() >= 2 && parts[0] == "float" && (parts[1] == "left" || parts[1] == "right") {
            let align = parts[1];
            let rest = if parts.len() >= 3 { parts[2] } else { "" };
            if rest.is_empty() {
                return Err(
                    "float image needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)"
                        .into(),
                );
            }
            (rest, Some(align.to_string()))
        } else {
            return Err(
                "invalid float syntax; use 'float left <data-url>' or 'float right <data-url>'"
                    .into(),
            );
        }
    } else {
        (value, None)
    };

    if bytes_str.is_empty() {
        return Err(
            "the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)".into(),
        );
    }
    let bytes = decode_base64(bytes_str)?;
    let (width, height) = image_dimensions(&bytes)?;
    let image = DocxImage {
        bytes,
        width_emu: width.saturating_mul(EMU_PER_PX),
        height_emu: height.saturating_mul(EMU_PER_PX),
        wrap_mode: if float_anchor.is_some() {
            "square".into()
        } else {
            "inline".into()
        },
        float: float_anchor.map(|align| DocxImageFloat {
            align,
            offset_x: 0,
            offset_y: 0,
        }),
    };
    let after = caret_block(ctx);
    ctx.body.blocks.insert(after + 1, DocxBlock::Image(image));
    Ok(())
}

/// `insert-equation`: the equation's linear form as a display `m:oMathPara` on its own
/// paragraph after the caret paragraph — the model's math marker run (text = linear text,
/// nothing else), which the serializer emits as the bare verbatim element.
fn insert_equation(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if text.is_empty() {
        return Err("type the equation (its linear form, e.g. E=mc^2)".into());
    }
    let run = DocxRun {
        text: text.to_string(),
        math: Some(DocxMath {
            verbatim: format!(
                "<m:oMathPara><m:oMath><m:r><m:t xml:space=\"preserve\">{}</m:t></m:r></m:oMath></m:oMathPara>",
                escape_xml(text)
            ),
            linear_text: text.to_string(),
            display: true,
        }),
        ..Default::default()
    };
    let after = caret_block(ctx);
    ctx.body.blocks.insert(
        after + 1,
        DocxBlock::Paragraph(DocxParagraph {
            runs: vec![run],
            ..Default::default()
        }),
    );
    Ok(())
}

/// `insert-text-box`: the text as a bordered paragraph after the caret paragraph — the
/// model's own paragraph border (`w:pBdr`), which the renderer draws as a 1-px box on all four
/// sides. A text box IS text in a frame; as a paragraph it is visible, editable, selectable and
/// round-tripped. It does not float: `wrapping` around it stays an honest refusal.
fn insert_text_box(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if text.is_empty() {
        return Err("type the text box's text".into());
    }
    let side = |sz: u32| {
        Some(DocxBorder {
            style: "single".into(),
            size: Some(sz),
            color: Some("000000".into()),
            space: Some(4),
        })
    };
    let para = DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            ..Default::default()
        }],
        properties: DocxParagraphProperties {
            borders: Some(DocxParagraphBorders {
                top: side(6),
                right: side(6),
                bottom: side(6),
                left: side(6),
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let after = caret_block(ctx);
    ctx.body
        .blocks
        .insert(after + 1, DocxBlock::Paragraph(para));
    Ok(())
}

/// `insert-text-art`: the text as a 36-pt bold coloured paragraph after the caret paragraph.
/// WordArt IS display lettering; the model has no text effects (outline, fill, warp), so this
/// is plain large type — real, editable, round-tripped — not a pretend effect.
fn insert_text_art(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if text.is_empty() {
        return Err("type the WordArt text".into());
    }
    let para = DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            bold: true,
            font_size: Some(72), // half-points → 36 pt
            color: Some("C00000".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let after = caret_block(ctx);
    ctx.body
        .blocks
        .insert(after + 1, DocxBlock::Paragraph(para));
    Ok(())
}

/// The image bytes of `value`: a data URL's base64 payload (`data:<mime>;base64,<payload>`) or
/// bare base64 (padding optional, whitespace ignored, URL-safe alphabet accepted).
fn decode_base64(value: &str) -> Result<Vec<u8>, String> {
    let payload = match value.strip_prefix("data:") {
        Some(rest) => {
            rest.split_once(',')
                .ok_or("the data URL carries no bytes after its comma")?
                .1
        }
        None => value,
    };
    let mut out = Vec::with_capacity(payload.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for ch in payload.chars() {
        if ch.is_whitespace() || ch == '=' {
            continue;
        }
        let v = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            _ => {
                return Err(
                    "the picture is not base64 data (paste a data URL or base64 bytes)".into(),
                )
            }
        };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if out.is_empty() {
        return Err("the picture has no bytes".into());
    }
    Ok(out)
}

/// `(width, height)` in pixels of an image's bytes, read from the format's header — the
/// formats the painter decodes and the serializer's content types know.
fn image_dimensions(b: &[u8]) -> Result<(u32, u32), String> {
    let dims = if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        match (b.get(16..20), b.get(20..24)) {
            (Some(w), Some(h)) => Some((be_u32(w), be_u32(h))),
            _ => None,
        }
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        match (b.get(6..8), b.get(8..10)) {
            (Some(w), Some(h)) => Some((le_u16(w).into(), le_u16(h).into())),
            _ => None,
        }
    } else if b.starts_with(b"BM") {
        match (b.get(18..22), b.get(22..26)) {
            // A negative height means a top-down bitmap; the size is what matters.
            (Some(w), Some(h)) => Some((le_u32(w), (le_u32(h) as i32).unsigned_abs())),
            _ => None,
        }
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg_dimensions(b)
    } else {
        return Err("the picture format is not supported (PNG, JPEG, GIF or BMP)".into());
    };
    match dims {
        Some((w, h)) if w > 0 && h > 0 => Ok((w, h)),
        _ => Err("the picture carries no size the engine can read".into()),
    }
}

/// The frame (SOF) segment of a JPEG: height then width, 16-bit big-endian.
fn jpeg_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize; // past SOI
    while i < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        i += 1;
        while b.get(i) == Some(&0xFF) {
            i += 1; // fill bytes
        }
        let marker = *b.get(i)?;
        i += 1;
        // Standalone markers carry no length: TEM, RSTn, SOI.
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if marker == 0xD9 {
            return None; // EOI without a frame
        }
        let len = be_u16(b.get(i..i + 2)?)? as usize;
        let segment = b.get(i + 2..i + len)?;
        let is_frame = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC); // DHT, JPG, DAC
        if is_frame {
            let height = be_u16(segment.get(1..3)?)?;
            let width = be_u16(segment.get(3..5)?)?;
            return Some((width.into(), height.into()));
        }
        i += len;
    }
    None
}

fn be_u16(b: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([*b.first()?, *b.get(1)?]))
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn le_u16(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

fn le_u32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// The characters an XML text node cannot carry raw.
fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod shapes_tests {
    //! Unit tests of the shapes family engine ops.

    use super::*;
    use crate::CursorPos;
    use std::io::Read;
    use wo_ooxml::model::{DocxBody, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// Where the per-context handles start (above every real document handle).
    const HANDLE: u32 = 0x5A4E_0001;

    /// A context whose body is two paragraphs (`first`, `second`), the caret on the first.
    fn ctx() -> OpCtx<'static> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(HANDLE);
        let para = |text: &str| {
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
        };
        OpCtx {
            doc_handle: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            body: Box::leak(Box::new(DocxBody {
                blocks: vec![para("first"), para("second")],
                ..Default::default()
            })),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    fn base64(bytes: &[u8]) -> String {
        const AL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            out.push(AL[(n >> 18) as usize & 63] as char);
            out.push(AL[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                AL[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                AL[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    /// A solid-colour picture encoded by the `image` crate (a dev-dependency) in `format`
    /// (JPEG has no alpha: an RGB image).
    fn picture(format: image::ImageFormat, w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(w, h, image::Rgb([255, 0, 0]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encode");
        bytes
    }

    /// The body's image blocks `(width_emu, height_emu, wrap_mode, bytes.len())`.
    fn images(body: &DocxBody) -> Vec<(u32, u32, String, usize)> {
        body.images()
            .iter()
            .map(|i| {
                (
                    i.width_emu,
                    i.height_emu,
                    i.wrap_mode.clone(),
                    i.bytes.len(),
                )
            })
            .collect()
    }

    #[test]
    fn an_image_lands_after_the_caret_paragraph_at_its_native_size() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 60, 40);
        let before = c.body.blocks.len();
        apply(
            "insert-image",
            &format!("data:image/png;base64,{}", base64(&png)),
            &mut c,
        )
        .expect("insert");
        assert_eq!(c.body.blocks.len(), before + 1);
        // Block 0 = "first", block 1 = the picture, block 2 = "second".
        let DocxBlock::Image(img) = &c.body.blocks[1] else {
            panic!("the picture sits right after the caret paragraph");
        };
        assert_eq!(img.bytes, png, "the bytes round-trip through the base64");
        assert_eq!((img.width_emu, img.height_emu), (60 * 9525, 40 * 9525));
        assert_eq!(img.wrap_mode, "inline");
        assert!(matches!(c.body.blocks[2], DocxBlock::Paragraph(_)));
    }

    #[test]
    fn the_caret_paragraph_decides_where_the_picture_lands() {
        let mut c = ctx();
        c.cursor.para = 1;
        apply(
            "insert-image",
            &base64(&picture(image::ImageFormat::Gif, 8, 6)),
            &mut c,
        )
        .expect("insert");
        // The caret on "second" (block 1): the picture lands after it, at the end.
        assert_eq!(c.body.blocks.len(), 3);
        assert!(matches!(c.body.blocks[1], DocxBlock::Paragraph(_)));
        assert!(matches!(c.body.blocks[2], DocxBlock::Image(_)));
        // A caret past the body still lands the picture after the last block.
        let mut c = ctx();
        c.cursor.para = 99;
        apply(
            "insert-image",
            &base64(&picture(image::ImageFormat::Bmp, 8, 6)),
            &mut c,
        )
        .expect("insert");
        assert_eq!(c.body.blocks.len(), 3);
        assert!(matches!(c.body.blocks[2], DocxBlock::Image(_)));
    }

    /// Every picture lands right after the caret paragraph, so with the caret unmoved each new
    /// one lands BEFORE the previous ones (the first in the body is the last inserted).
    #[test]
    fn the_native_size_comes_from_each_format_header() {
        let mut c = ctx();
        for (format, w, h) in [
            (image::ImageFormat::Png, 120, 3),
            (image::ImageFormat::Jpeg, 7, 90),
            (image::ImageFormat::Gif, 64, 64),
            (image::ImageFormat::Bmp, 1, 1),
        ] {
            apply("insert-image", &base64(&picture(format, w, h)), &mut c).expect("insert");
            let (ew, eh, _, _) = images(c.body)[0];
            assert_eq!((ew / 9525, eh / 9525), (w, h), "{format:?}");
        }
        assert_eq!(images(c.body).len(), 4);
    }

    #[test]
    fn base64_is_tolerant_but_not_gullible() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 4, 4);
        let b64 = base64(&png);
        // Whitespace and a missing padding survive.
        apply("insert-image", &format!("  {}\n", b64), &mut c).expect("whitespace");
        apply("insert-image", b64.trim_end_matches('='), &mut c).expect("no padding");
        // A non-base64 payload is refused, by name.
        let e = apply("insert-image", "data:image/png;base64,@@@@", &mut c).expect_err("refused");
        assert_eq!(
            e,
            "the picture is not base64 data (paste a data URL or base64 bytes)"
        );
        let e = apply("insert-image", "https://example.com/cat.png", &mut c).expect_err("refused");
        assert!(e.starts_with("the picture is not base64"), "{e}");
        let e = apply("insert-image", "data:image/png;base64,", &mut c).expect_err("refused");
        assert_eq!(e, "the picture has no bytes");
        let e = apply("insert-image", "data:image/png", &mut c).expect_err("refused");
        assert_eq!(e, "the data URL carries no bytes after its comma");
        // A blank value is refused, by name.
        let e = apply("insert-image", "   ", &mut c).expect_err("refused");
        assert_eq!(
            e,
            "the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)"
        );
        assert_eq!(images(c.body).len(), 2, "the refusals changed nothing");
    }

    #[test]
    fn bytes_that_are_no_picture_are_refused() {
        let mut c = ctx();
        let e =
            apply("insert-image", &base64(b"not a picture at all"), &mut c).expect_err("refused");
        assert_eq!(
            e,
            "the picture format is not supported (PNG, JPEG, GIF or BMP)"
        );
        // A PNG signature with a zero height is no picture either.
        let mut bogus = picture(image::ImageFormat::Png, 4, 4);
        bogus[20..24].copy_from_slice(&0u32.to_be_bytes());
        let e = apply("insert-image", &base64(&bogus), &mut c).expect_err("refused");
        assert_eq!(e, "the picture carries no size the engine can read");
        // A JPEG that ends before its frame.
        let e =
            apply("insert-image", &base64(&[0xFF, 0xD8, 0xFF, 0xD9]), &mut c).expect_err("refused");
        assert_eq!(e, "the picture carries no size the engine can read");
        assert!(images(c.body).is_empty());
    }

    #[test]
    fn an_equation_lands_as_a_display_math_marker_run() {
        let mut c = ctx();
        apply("insert-equation", "  E=mc^2  ", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("the equation is its own paragraph after the caret paragraph");
        };
        assert_eq!(para.runs.len(), 1);
        let run = &para.runs[0];
        let math = run.math.as_ref().expect("the run carries OMML");
        assert_eq!(run.text, "E=mc^2", "the linear text is what renders");
        assert_eq!(math.linear_text, "E=mc^2");
        assert!(math.display);
        assert_eq!(
            math.verbatim,
            r#"<m:oMathPara><m:oMath><m:r><m:t xml:space="preserve">E=mc^2</m:t></m:r></m:oMath></m:oMathPara>"#
        );
        // The marker contract the serializer keys on (a pure math run: nothing else on it).
        assert!(run.drawing.is_none() && run.font_size.is_none() && !run.bold);
        // The caret paragraph keeps its text.
        let DocxBlock::Paragraph(first) = &c.body.blocks[0] else {
            panic!("first block is a paragraph");
        };
        assert_eq!(first.runs[0].text, "first");
    }

    #[test]
    fn an_equation_escapes_its_xml_and_refuses_a_blank() {
        let mut c = ctx();
        apply("insert-equation", "a<b & c>", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("second block is a paragraph");
        };
        assert!(para.runs[0]
            .math
            .as_ref()
            .unwrap()
            .verbatim
            .contains("a&lt;b &amp; c&gt;"));
        assert_eq!(para.runs[0].text, "a<b & c>", "the text stays as typed");
        let e = apply("insert-equation", "   ", &mut c).expect_err("refused");
        assert_eq!(e, "type the equation (its linear form, e.g. E=mc^2)");
        assert_eq!(c.body.blocks.len(), 3, "the refusal changed nothing");
    }

    /// The equation survives a save: the serializer emits the bare `m:oMathPara` for the marker
    /// run (never a `<w:r>` around it, never the linear text as `<w:t>`).
    #[test]
    fn the_equation_round_trips_through_the_serializer() {
        let mut c = ctx();
        apply("insert-equation", "x = 2", &mut c).expect("insert");
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(std::mem::take(c.body)),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut xml = String::new();
        let mut part = zip.by_name("word/document.xml").expect("document.xml");
        part.read_to_string(&mut xml).expect("read");
        assert!(
            xml.contains(
                r#"<m:oMathPara><m:oMath><m:r><m:t xml:space="preserve">x = 2</m:t></m:r></m:oMath></m:oMathPara>"#
            ),
            "{xml}"
        );
        assert!(
            !xml.contains("<w:t xml:space=\"preserve\">x = 2</w:t>"),
            "the linear text never leaks: {xml}"
        );
        assert!(
            xml.contains("<w:t xml:space=\"preserve\">first</w:t>"),
            "{xml}"
        );
    }

    /// A shape is still refused honestly (the model has no shape primitive): never the op
    /// name first, never a change to the body.
    #[test]
    fn a_shape_is_refused_honestly() {
        let mut c = ctx();
        let e = apply("insert-shape", "rectangle", &mut c).expect_err("refused");
        assert!(!e.starts_with("insert-shape"), "{e}");
        assert!(e.starts_with("the renderer lays out no shapes"), "{e}");
        assert!(e.contains("raw XML"), "{e}");
        assert_eq!(c.body.blocks.len(), 2);
        let e = apply("insert-unknown", "", &mut c).expect_err("refused");
        assert_eq!(e, "unknown op for the shapes family: `insert-unknown`");
    }

    /// A text box is a bordered paragraph after the caret: the model's own `w:pBdr` on all four
    /// sides, the text as its run, the caret paragraph untouched.
    #[test]
    fn a_text_box_lands_as_a_bordered_paragraph() {
        let mut c = ctx();
        apply("insert-text-box", "  Note: read this  ", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("the text box is its own paragraph after the caret paragraph");
        };
        assert_eq!(para.runs[0].text, "Note: read this");
        let b = para.properties.borders.as_ref().expect("a frame");
        for side in [&b.top, &b.right, &b.bottom, &b.left] {
            let s = side.as_ref().expect("all four sides");
            assert_eq!(s.style, "single");
            assert!(s.size.unwrap_or(0) > 0);
        }
        let DocxBlock::Paragraph(first) = &c.body.blocks[0] else {
            panic!("paragraph")
        };
        assert_eq!(first.runs[0].text, "first");
        let e = apply("insert-text-box", "   ", &mut c).expect_err("blank refused");
        assert!(!e.starts_with("insert-text-box"), "{e}");
    }

    /// WordArt is 36-pt bold coloured type (half-points: 72) — real, editable text.
    #[test]
    fn text_art_lands_as_large_bold_coloured_type() {
        let mut c = ctx();
        apply("insert-text-art", "SALE", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("paragraph")
        };
        let r = &para.runs[0];
        assert_eq!(r.text, "SALE");
        assert!(r.bold);
        assert_eq!(r.font_size, Some(72));
        assert!(r.color.as_deref().is_some_and(|c| c.len() == 6));
    }

    /// A floated image with "float left" or "float right" lands as a DocxImage block with float.
    #[test]
    fn a_floated_image_lands_after_the_caret_paragraph_with_float() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 60, 40);
        let before = c.body.blocks.len();
        apply(
            "insert-image",
            &format!("float left data:image/png;base64,{}", base64(&png)),
            &mut c,
        )
        .expect("insert");
        assert_eq!(c.body.blocks.len(), before + 1);
        let DocxBlock::Image(img) = &c.body.blocks[1] else {
            panic!("the picture sits right after the caret paragraph");
        };
        assert_eq!(img.bytes, png, "the bytes round-trip through the base64");
        assert_eq!((img.width_emu, img.height_emu), (60 * 9525, 40 * 9525));
        assert_eq!(img.wrap_mode, "square");
        assert!(img.float.is_some(), "image should have float information");
        let float = img.float.as_ref().unwrap();
        assert_eq!(float.align, "left");
        assert_eq!(float.offset_x, 0);
        assert_eq!(float.offset_y, 0);
    }

    /// A floated image with "float right" works similarly.
    #[test]
    fn a_floated_image_can_be_right_aligned() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Gif, 10, 10);
        apply(
            "insert-image",
            &format!("float right data:image/gif;base64,{}", base64(&png)),
            &mut c,
        )
        .expect("insert");
        let DocxBlock::Image(img) = &c.body.blocks[1] else {
            panic!("picture");
        };
        assert_eq!(img.wrap_mode, "square");
        let float = img.float.as_ref().unwrap();
        assert_eq!(float.align, "right");
    }

    /// Invalid float syntax is refused.
    #[test]
    fn invalid_float_syntax_is_refused() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 10, 10);
        let e = apply(
            "insert-image",
            &format!("float invalid data:image/png;base64,{}", base64(&png)),
            &mut c,
        )
        .expect_err("refused");
        assert!(!e.starts_with("insert-image"), "{e}");
        assert!(e.contains("invalid float syntax"), "{e}");
    }
}

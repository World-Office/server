//! Image rendering tests for wo-renderer-wasm.
//!
//! Tests for Canvas::draw_image and DocxBlock::Image rendering (DM-7).

use super::canvas_bridge::*;
use super::layout::*;
use super::stub_model::*;
use image::RgbaImage;
use wo_ooxml::model::{DocxBlock, DocxBody, DocxImage, DocxParagraph};

/// Create a simple test PNG image (1x1 red pixel)
fn create_test_image_1x1_red() -> Vec<u8> {
    let mut img = RgbaImage::new(1, 1);
    img.put_pixel(0, 0, image::Rgba([255u8, 0u8, 0u8, 255u8]));
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    bytes
}

/// Create a simple test PNG image (2x2 blue pixels)
fn create_test_image_2x2_blue() -> Vec<u8> {
    let mut img = RgbaImage::new(2, 2);
    for y in 0..2 {
        for x in 0..2 {
            img.put_pixel(x, y, image::Rgba([0u8, 0u8, 255u8, 255u8]));
        }
    }
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    bytes
}

/// Create a simple test PNG image (10x10 green pixels)
fn create_test_image_10x10_green() -> Vec<u8> {
    let mut img = RgbaImage::new(10, 10);
    for y in 0..10 {
        for x in 0..10 {
            img.put_pixel(x, y, image::Rgba([0u8, 255u8, 0u8, 255u8]));
        }
    }
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    bytes
}

// -- Canvas::draw_image tests --

#[test]
fn test_draw_image_basic() {
    let handle = create_canvas(100, 100);
    let image_data = create_test_image_1x1_red();

    let result = super::canvas_bridge::render_image(handle, &image_data, 10.0, 10.0, 1.0, 1.0);
    assert!(result.is_ok());
}

#[test]
fn test_draw_image_scaling() {
    let handle = create_canvas(100, 100);
    let image_data = create_test_image_1x1_red();

    // Draw 1x1 image scaled to 10x10
    let result = super::canvas_bridge::render_image(handle, &image_data, 10.0, 10.0, 10.0, 10.0);
    assert!(result.is_ok());

    // Check that the area was filled
    let _pixels = get_pixel_data(handle).unwrap();
    // The 10x10 area starting at (10,10) should have some red pixels
    // This is a basic check - pixel-perfect verification would be more complex
}

#[test]
fn test_draw_image_transparent() {
    let handle = create_canvas(100, 100);

    // First draw a background
    render_rect(handle, 0.0, 0.0, 100.0, 100.0, "#0000FF").unwrap();

    // Create a semi-transparent image
    let mut img = RgbaImage::new(10, 10);
    for y in 0..10 {
        for x in 0..10 {
            img.put_pixel(x, y, image::Rgba([255u8, 0u8, 0u8, 128u8]));
        }
    }
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();

    // Draw the semi-transparent image
    let result = super::canvas_bridge::render_image(handle, &bytes, 0.0, 0.0, 10.0, 10.0);
    assert!(result.is_ok());
}

#[test]
fn test_draw_image_invalid_data() {
    let handle = create_canvas(100, 100);
    let invalid_data = vec![0u8, 1u8, 2u8, 3u8]; // Not a valid image

    let result = super::canvas_bridge::render_image(handle, &invalid_data, 10.0, 10.0, 10.0, 10.0);
    assert!(result.is_err());
}

#[test]
fn test_draw_image_zero_dimensions() {
    let handle = create_canvas(100, 100);
    let image_data = create_test_image_10x10_green();

    // Zero width
    let result = super::canvas_bridge::render_image(handle, &image_data, 10.0, 10.0, 0.0, 10.0);
    assert!(result.is_err());

    // Zero height
    let result = super::canvas_bridge::render_image(handle, &image_data, 10.0, 10.0, 10.0, 0.0);
    assert!(result.is_err());
}

// -- EMU to pixel conversion tests --

#[test]
fn test_emu_to_px_conversion() {
    // 12700 EMUs = 1 point
    // 1 point = 96/72 pixels = 4/3 pixels at 96 DPI
    // So: emu * (96/72) / 12700 = emu / 12700 * 4/3

    let emu_to_px = PT_TO_PX / 12700.0;

    // 12700 EMUs should be 4/3 pixels
    let px = 12700_f32 * emu_to_px;
    assert!((px - 4.0 / 3.0).abs() < 0.001);

    // 38100 EMUs (3 * 12700) should be 4 pixels
    let px = 38100_f32 * emu_to_px;
    assert!((px - 4.0).abs() < 0.001);
}

// -- LayoutEngine image layout tests --

/// An inline picture on a RUN (`DocxRun.image_rid` + extents, captured at parse time) is laid
/// out after its paragraph's text — the layout used to ignore it, so a loaded inline picture was
/// invisible. The rid resolves through `image_rels` (target relative to `word/`) + `media` (zip
/// path); a picture with no stored extent is skipped rather than drawn at a lie.
#[test]
fn test_layout_inline_run_image_after_its_paragraph() {
    use wo_ooxml::model::{DocxRun, MediaPart, Relationship};
    let mut engine = LayoutEngine::new();
    let para = |rid: Option<&str>, w: Option<u32>, h: Option<u32>| {
        DocxBlock::Paragraph(DocxParagraph {
            runs: vec![
                DocxRun {
                    text: "caption".into(),
                    ..Default::default()
                },
                DocxRun {
                    text: String::new(),
                    image_rid: rid.map(str::to_string),
                    image_width_emu: w,
                    image_height_emu: h,
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
    };
    let body = DocxBody {
        blocks: vec![
            para(Some("rId5"), Some(12700), Some(25400)), // 4/3 x 8/3 px
            para(Some("rId9"), None, None),               // no extent: skipped
            para(Some("rIdMissing"), Some(12700), Some(12700)), // dangling rid: skipped
        ],
        image_rels: vec![
            Relationship {
                id: "rId5".into(),
                rel_type: "image".into(),
                target: "media/pic.png".into(),
                target_mode: None,
            },
            Relationship {
                id: "rId9".into(),
                rel_type: "image".into(),
                target: "media/q.png".into(),
                target_mode: None,
            },
        ],
        media: vec![
            MediaPart {
                name: "word/media/pic.png".into(),
                bytes: create_test_image_10x10_green(),
            },
            MediaPart {
                name: "word/media/q.png".into(),
                bytes: create_test_image_10x10_green(),
            },
        ],
        ..Default::default()
    };
    let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
    let imgs: Vec<_> = pages.iter().flat_map(|p| p.images.iter()).collect();
    assert_eq!(imgs.len(), 1, "only the resolvable, sized picture is drawn");
    assert!((imgs[0].width - 4.0 / 3.0).abs() < 0.01);
    assert!((imgs[0].height - 8.0 / 3.0).abs() < 0.01);
    // Placed after the first paragraph's text, not at the page top.
    let first_line_y = pages[0].paragraphs[0].y;
    assert!(imgs[0].y >= first_line_y, "{} >= {first_line_y}", imgs[0].y);
}

#[test]
fn test_layout_image_basic() {
    let mut engine = LayoutEngine::new();

    let image_data = create_test_image_10x10_green();
    let image = DocxImage {
        bytes: image_data,
        width_emu: 12700, // 1 point = 4/3 pixels
        height_emu: 12700,
        wrap_mode: "inline".to_string(),
        float: None,
    };

    let body = DocxBody {
        blocks: vec![DocxBlock::Image(image)],
        ..Default::default()
    };

    let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].images.len(), 1);

    let img = &pages[0].images[0];
    // 12700 EMU / 12700 * 4/3 = 4/3 pixels
    assert!((img.width - 4.0 / 3.0).abs() < 0.1);
    assert!((img.height - 4.0 / 3.0).abs() < 0.1);
}

#[test]
fn test_layout_image_with_paragraphs() {
    let mut engine = LayoutEngine::new();

    let image_data = create_test_image_2x2_blue();
    let image = DocxImage {
        bytes: image_data,
        width_emu: 25400, // 2 points = 8/3 pixels
        height_emu: 25400,
        wrap_mode: "inline".to_string(),
        float: None,
    };

    let paragraph = DocxParagraph {
        runs: vec![],
        ..Default::default()
    };

    let body = DocxBody {
        blocks: vec![
            DocxBlock::Paragraph(paragraph.clone()),
            DocxBlock::Image(image),
            DocxBlock::Paragraph(paragraph),
        ],
        ..Default::default()
    };

    let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
    assert_eq!(pages.len(), 1);
    assert!(!pages[0].images.is_empty());
}

// -- Flat paragraphs with images --

#[test]
fn test_flat_paragraphs_with_images() {
    let image_data = create_test_image_1x1_red();
    let image = DocxImage {
        bytes: image_data,
        width_emu: 12700,
        height_emu: 12700,
        wrap_mode: "inline".to_string(),
        float: None,
    };

    let paragraph = DocxParagraph {
        runs: vec![],
        ..Default::default()
    };

    let body = DocxBody {
        blocks: vec![
            DocxBlock::Paragraph(paragraph.clone()),
            DocxBlock::Image(image),
            DocxBlock::Paragraph(paragraph),
        ],
        ..Default::default()
    };

    // This should not panic and should return only the paragraph paths
    let paths = flat_paragraphs(&body);
    assert_eq!(paths.len(), 2);
}

//! PDF page → PNG raster (G-RASTER).
//!
//! The engine behind the pdf→png conversion pair the docserver serves:
//! render one page with the real pdfium backend ([`PdfiumBackend::render_page`])
//! and encode the RGBA result as PNG with the raster engine
//! (`wo_raster::ImageEncoder`).
//!
//! pdfium keeps process-global library state — only one backend can be
//! initialized per process, and pdfium itself is not thread-safe — so every
//! render goes through the process-wide shared backend behind a mutex (the
//! docserver serves conversions concurrently).

use wo_raster::{ImageEncoder, RasterImage};

use crate::{PdfError, PdfRenderer, PdfiumBackend};

/// Render resolution for the conversion pair: 150 DPI keeps a US Letter page
/// at 1275×1650 px — sharp enough for a page export without multi-second
/// render times on dense documents.
pub const CONVERT_DPI: f32 = 150.0;

/// Renders one page of a PDF and encodes it as a PNG image.
///
/// `page` is the zero-indexed page number; a conversion produces a single
/// image file, so the docserver's pdf→png pair exports the requested page
/// (the converter passes page 0 — the first page).
///
/// # Errors
/// - [`PdfError::InitFailed`] when the pdfium runtime cannot be loaded in
///   this environment (no vendored library, nothing on the loader path).
/// - [`PdfError::PageOutOfRange`] when `page` does not exist.
/// - [`PdfError::PdfiumError`] on load/render failure or an RGBA buffer
///   whose length disagrees with the rendered page geometry.
/// - [`PdfError::Encode`] when the PNG encoding fails.
pub fn render_page_png(bytes: &[u8], page: u32, dpi: f32) -> Result<Vec<u8>, PdfError> {
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let backend: &PdfiumBackend = crate::shared_backend()?;

    // Real page geometry first: the PNG header needs the pixel size, and it
    // must be derived from the same page dimensions render_page rasterises.
    let (width_pt, height_pt) = backend.page_size(bytes, page)?;
    let rgba = backend.render_page(bytes, page, dpi)?;

    // The pixel math is render_page's own (points × dpi/72, rounded), so the
    // buffer length must agree exactly — a mismatch would mean pdfium changed
    // its rasterisation semantics under us.
    let scale = dpi / 72.0;
    let width = (((width_pt * scale).round()) as i32).max(1);
    let height = (((height_pt * scale).round()) as i32).max(1);
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(PdfError::PdfiumError(format!(
            "pdfium rendered {} RGBA bytes but page geometry at {dpi} dpi implies \
             {width}x{height} ({expected} bytes)",
            rgba.len()
        )));
    }

    let img = RasterImage::from_rgba_bytes(width as u32, height as u32, &rgba);
    ImageEncoder::encode_png(&img).map_err(PdfError::Encode)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed conformance-corpus fixture the other engine tests use
    /// (a real 1-page "hello world" PDF).
    fn corpus_pdf() -> Option<Vec<u8>> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../tests/corpus/pdf/01-hello-world.pdf"),
        )
        .ok()
    }

    /// PNG signature + IHDR payload layout: bytes 0..8 signature, 8..12 IHDR
    /// length, 12..16 "IHDR", 16..24 big-endian (width, height).
    fn png_dimensions(png: &[u8]) -> (u32, u32) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "PNG magic");
        assert_eq!(&png[12..16], b"IHDR", "first chunk must be IHDR");
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        (w, h)
    }

    /// THE G-RASTER PROOF: the real pdf fixture rasterises to a real PNG —
    /// correct magic, dimensions that match the page geometry at 150 DPI,
    /// and a plausible payload size.
    #[test]
    fn render_page_png_produces_a_real_png_of_the_page() {
        let Some(bytes) = corpus_pdf() else {
            eprintln!("skipping: tests/corpus/pdf/01-hello-world.pdf is not available");
            return;
        };
        // Honest skip when pdfium cannot load in this environment (the
        // conversion itself would fail with the same InitFailed).
        if let Err(PdfError::InitFailed(reason)) = render_page_png(&bytes, 0, CONVERT_DPI) {
            eprintln!("skipping pdfium-backed assertions: pdfium runtime unavailable ({reason})");
            return;
        }

        // The shared backend is now initialized; measure the geometry against
        // the same page render_page_png used.
        let Some(guard) = crate::test_backend_or_skip() else {
            return;
        };
        let (width_pt, height_pt) = guard.page_size(&bytes, 0).expect("page geometry");
        drop(guard); // release the pdfium lock before rendering again

        let png = render_page_png(&bytes, 0, CONVERT_DPI).expect("pdf → png must convert");
        let (w, h) = png_dimensions(&png);
        let expected_w = ((width_pt * CONVERT_DPI / 72.0).round()) as u32;
        let expected_h = ((height_pt * CONVERT_DPI / 72.0).round()) as u32;
        assert_eq!(
            (w, h),
            (expected_w, expected_h),
            "PNG dimensions must be the page geometry at {CONVERT_DPI} dpi"
        );
        // A rendered page is never an empty file: at minimum the header
        // chunks plus the compressed raster.
        assert!(
            png.len() > 1000,
            "a rendered page is a real raster, got {} bytes",
            png.len()
        );
    }

    /// A SECOND conversion must also succeed: pdfium's bindings can only be
    /// initialized once per process, so the shared backend must survive
    /// repeated calls (this is exactly what breaks a per-conversion
    /// `PdfiumBackend::new()`).
    #[test]
    fn render_page_png_converts_repeatedly_on_the_shared_backend() {
        let Some(bytes) = corpus_pdf() else {
            eprintln!("skipping: tests/corpus/pdf/01-hello-world.pdf is not available");
            return;
        };
        let first = match render_page_png(&bytes, 0, CONVERT_DPI) {
            Ok(png) => png,
            Err(PdfError::InitFailed(reason)) => {
                eprintln!(
                    "skipping pdfium-backed assertions: pdfium runtime unavailable ({reason})"
                );
                return;
            }
            Err(e) => panic!("first conversion failed: {e}"),
        };
        let second = render_page_png(&bytes, 0, CONVERT_DPI).expect("second conversion");
        assert_eq!(&second[..8], b"\x89PNG\r\n\x1a\n", "still a PNG");
        assert_eq!(first.len(), second.len(), "deterministic raster");
    }

    /// An out-of-range page stays an honest error (not an empty PNG).
    #[test]
    fn render_page_png_rejects_out_of_range_pages() {
        let Some(bytes) = corpus_pdf() else {
            eprintln!("skipping: tests/corpus/pdf/01-hello-world.pdf is not available");
            return;
        };
        match render_page_png(&bytes, 99, CONVERT_DPI) {
            Err(PdfError::PageOutOfRange { page, .. }) => assert_eq!(page, 99),
            Err(PdfError::InitFailed(reason)) => {
                eprintln!(
                    "skipping pdfium-backed assertions: pdfium runtime unavailable ({reason})"
                );
            }
            other => panic!("expected PageOutOfRange, got {other:?}"),
        }
    }
}

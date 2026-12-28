//! pdf→png conversion — the pdfium raster pair registered into the
//! conversion router at startup (G-RASTER).
//!
//! Why the converter lives HERE and not in wo-x2t: its engine is the pdfium
//! runtime, which is dlopen'd at RUNTIME from a library vendored into the
//! docserver image (`wo-docserver/Dockerfile` copies it into the runtime
//! stage and pins `PDFIUM_BINDINGS_LIBRARY_PATH`). That is a deploy property
//! of the native conversion service — the (also wasm-built) x2t crate must
//! not hard-depend on it. The docserver registers the pair through
//! `ConversionRouter::register`, so it behaves like any built-in pair: the
//! chain finder routes it, `is_supported` answers true, and
//! `/api/conversion/formats` lists it.
//!
//! The conversion itself is REAL: `wo_pdf_render::render_page_png` renders
//! the page with pdfium and encodes the RGBA raster as PNG with the raster
//! engine. A pdf→png conversion produces a single image, so the exported
//! PNG is the document's FIRST page (the page-thumbnail semantics the
//! export verb implies).

use wo_x2t::converter::FormatConverter;
use wo_x2t::error::ConversionError;

/// Converts PDF bytes → PNG raster of the first page (pdfium-backed).
pub struct PdfToPngConverter;

impl FormatConverter for PdfToPngConverter {
    fn source_format(&self) -> &str {
        "pdf"
    }
    fn target_format(&self) -> &str {
        "png"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        wo_pdf_render::render_page_png(data, 0, wo_pdf_render::raster::CONVERT_DPI).map_err(|e| {
            match e {
                // A pdf the renderer cannot even load is a parse failure; every
                // other failure is a render/encode failure of a loaded document.
                wo_pdf_render::PdfError::InitFailed(_) => {
                    ConversionError::Parse(format!("pdfium render backend unavailable: {e}"))
                }
                _ => ConversionError::Serialize(format!("pdf→png render failed: {e}")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_x2t::ConversionRouter;

    /// The committed conformance-corpus fixture (a real 1-page PDF).
    fn corpus_pdf() -> Option<Vec<u8>> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../tests/corpus/pdf/01-hello-world.pdf"),
        )
        .ok()
    }

    /// The docserver's conversion service must SERVE pdf→png: a real PNG of
    /// the first page (correct magic, plausible raster size), end to end
    /// through the same router the /api/conversion endpoints use.
    #[test]
    fn registered_pair_converts_a_real_pdf_to_png_bytes() {
        let Some(bytes) = corpus_pdf() else {
            eprintln!("skipping: tests/corpus/pdf/01-hello-world.pdf is not available");
            return;
        };
        let mut router = ConversionRouter::new();
        router.register(PdfToPngConverter);

        let result = router.convert("pdf", "png", &bytes);
        match result.status {
            wo_x2t::ConversionStatus::Success => {}
            other => panic!("pdf→png must convert end-to-end, got {other:?}"),
        }
        let out = result.output.expect("success carries output");
        assert_eq!(out.format, "png");
        assert_eq!(
            &out.data[..8],
            b"\x89PNG\r\n\x1a\n",
            "the converted bytes are a PNG"
        );
        assert!(
            out.data.len() > 1000,
            "a rendered page is a real raster, got {} bytes",
            out.data.len()
        );
    }

    /// THE REACHABILITY FIX must include the new pair: /api/conversion/
    /// formats reports pdf→png as DIRECTLY registered (not just chained).
    #[test]
    fn formats_response_lists_pdf_png_once_registered() {
        let mut router = ConversionRouter::new();
        router.register(PdfToPngConverter);
        let resp = crate::api_ext::formats_response(&router);

        let pair = ["pdf".to_string(), "png".to_string()];
        assert!(
            resp.direct.contains(&pair),
            "pdf→png is a registered one-step pair — /formats must list it under direct"
        );
        assert!(resp.formats.contains(&pair), "pdf→png must be reachable");
    }

    /// Honesty pin: the BARE registry has no raster pair — it is the
    /// docserver's startup registration that adds it. A service without the
    /// registration (or without the pdfium runtime in the image) must keep
    /// answering the honest UnsupportedFormat, never a fake conversion.
    #[test]
    fn bare_router_still_refuses_pdf_png() {
        let router = ConversionRouter::new();
        assert!(!router.is_supported("pdf", "png"));
        let result = router.convert("pdf", "png", b"%PDF-1.4 nothing");
        assert_eq!(result.status, wo_x2t::ConversionStatus::UnsupportedFormat);
    }

    /// A pdf pdfium cannot load stays an HONEST failure (status Failed with
    /// the renderer's own words), never an empty/fake image.
    #[test]
    fn garbage_pdf_answers_an_honest_failure() {
        let mut router = ConversionRouter::new();
        router.register(PdfToPngConverter);
        let result = router.convert("pdf", "png", b"this is not a pdf at all");
        assert_eq!(result.status, wo_x2t::ConversionStatus::Failed);
        let msg = result.error.expect("failure carries a message");
        assert!(
            msg.contains("pdf→png render failed") || msg.contains("unavailable"),
            "the failure must carry the renderer's reason, got: {msg}"
        );
        assert!(result.output.is_none(), "no fabricated output bytes");
    }
}

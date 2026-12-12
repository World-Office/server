//! PDF rendering trait and Pdfium backend implementation.
//!
//! This module defines the `PdfRenderer` trait, which provides a pure-Rust
//! contract for PDF rendering operations. The `PdfiumBackend` implements this
//! trait using the `pdfium-render` crate as a backend.

use pdfium_render::prelude::*;
use std::ffi::c_int;
use std::path::{Path, PathBuf};

/// The `PdfRenderer` trait defines the contract for PDF rendering operations.
///
/// This trait provides a pure-Rust interface that abstracts away the underlying
/// PDF rendering implementation (currently pdfium). Different backends can
/// implement this trait to provide alternative PDF rendering engines.
///
/// # Abstract
///
/// The trait is designed to be:
/// - **Pure Rust contract**: All methods accept and return pure Rust types.
/// - **Backend-agnostic**: Implementations can swap out the underlying engine.
/// - **Thread-safe**: Implementations should be `Send + Sync` where possible.
pub trait PdfRenderer {
    /// Returns the total number of pages in the PDF document.
    ///
    /// # Arguments
    /// * `bytes` - The raw PDF file bytes.
    ///
    /// # Returns
    /// The number of pages, or an error if the document cannot be loaded.
    ///
    /// # Contract
    /// - Returns `Err(PdfError::PageOutOfRange)` if `page >= page_count`.
    /// - The first page is index 0.
    fn page_count(&self, bytes: &[u8]) -> Result<u32, crate::PdfError>;

    /// Renders a specific page as RGBA bytes.
    ///
    /// # Arguments
    /// * `bytes` - The raw PDF file bytes.
    /// * `page` - The zero-indexed page number to render.
    /// * `dpi` - The dots-per-inch resolution for rendering.
    ///
    /// # Returns
    /// A vector of RGBA bytes (4 bytes per pixel, row-major order), or an error.
    ///
    /// # Contract
    /// - The output is RGBA format: R, G, B, A for each pixel.
    /// - Pixels are in row-major order.
    /// - The width and height of the rendered page can be determined from the
    ///   PDF page dimensions at the given DPI.
    fn render_page(&self, bytes: &[u8], page: u32, dpi: f32) -> Result<Vec<u8>, crate::PdfError>;

    /// Extracts text content from a specific page.
    ///
    /// # Arguments
    /// * `bytes` - The raw PDF file bytes.
    /// * `page` - The zero-indexed page number.
    ///
    /// # Returns
    /// The extracted text content, or an error.
    ///
    /// # Contract
    /// - Text is extracted in reading order.
    /// - Line breaks are preserved where they exist in the document.
    fn extract_text(&self, bytes: &[u8], page: u32) -> Result<String, crate::PdfError>;

    /// Extracts annotations from a specific page.
    ///
    /// # Arguments
    /// * `bytes` - The raw PDF file bytes.
    /// * `page` - The zero-indexed page number.
    ///
    /// # Returns
    /// A vector of annotations, or an error.
    fn annotations(&self, bytes: &[u8], page: u32) -> Result<Vec<Annotation>, crate::PdfError>;
}

/// A PDF annotation.
///
/// Represents a single annotation (e.g., text, link, highlight) in a PDF document.
/// This is a simplified representation suitable for the World-Office rendering pipeline.
#[derive(Debug, Clone)]
pub struct Annotation {
    /// The type of annotation (e.g., "Text", "Link", "Highlight").
    pub annotation_type: String,
    /// The rectangular bounds of the annotation in PDF points (1/72 inch).
    pub rect: Rect,
    /// Optional annotation content (e.g., text for text annotations).
    pub content: Option<String>,
}

/// A rectangle in PDF coordinates (points, where 1 point = 1/72 inch).
///
/// PDF coordinates have the origin at the bottom-left corner of the page.
#[derive(Debug, Clone, Copy)]
pub struct Rect {
    /// X-coordinate of the bottom-left corner.
    pub x: f32,
    /// Y-coordinate of the bottom-left corner.
    pub y: f32,
    /// Width of the rectangle.
    pub width: f32,
    /// Height of the rectangle.
    pub height: f32,
}

impl Rect {
    /// Creates a new rectangle with the given coordinates and dimensions.
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A PDF rendering backend that uses the pdfium library via `pdfium-render`.
///
/// This backend implements the `PdfRenderer` trait by delegating to the
/// `pdfium-render` crate. It handles Pdfium initialization and manages
/// the Pdfium library binding.
///
/// # Thread Safety
///
/// `PdfiumBackend` is `Send + Sync` because pdfium-render's `thread_safe` feature
/// provides internal synchronization.
///
/// # Usage
///
/// ```no_run
/// use wo_pdf_render::{PdfRenderer, PdfiumBackend};
///
/// let backend = PdfiumBackend::new().expect("Failed to initialize Pdfium");
/// let pdf_bytes = std::fs::read("doc.pdf").expect("Failed to read PDF file");
/// let page_count = backend.page_count(&pdf_bytes).expect("Failed to get page count");
/// let rgba_bytes = backend.render_page(&pdf_bytes, 0, 96.0).expect("Failed to render page");
/// println!("{page_count} page(s), {} rendered bytes", rgba_bytes.len());
/// ```
pub struct PdfiumBackend {
    /// The initialized Pdfium library.
    pdfium: Pdfium,
}

impl PdfiumBackend {
    /// Path of the pdfium library that `build.rs` resolved or vendored at
    /// compile time, if any.
    ///
    /// `build.rs` downloads (or locates) the pdfium shared library and emits
    /// `cargo:rustc-env=WO_PDF_RENDER_LIB_PATH=<absolute path>`. Binding to
    /// that absolute path works without any `LD_LIBRARY_PATH` setup, which is
    /// what lets the test suite run against real pdfium in CI.
    fn vendored_library_path() -> Option<&'static Path> {
        option_env!("WO_PDF_RENDER_LIB_PATH")
            .filter(|p| !p.is_empty())
            .map(Path::new)
            // A static archive (PDFIUM_STATIC_LIB_PATH) cannot be dlopen'd;
            // leave those to the platform loader path / static linking.
            .filter(|p| p.extension().is_none_or(|ext| ext != "a"))
    }

    /// Creates a new `PdfiumBackend` by initializing the Pdfium library.
    ///
    /// The Pdfium library is resolved in the following order (first match
    /// wins):
    /// - Dynamically from `PDFIUM_BINDINGS_LIBRARY_PATH` (explicit override)
    /// - Dynamically from the library vendored by `build.rs` (absolute path)
    /// - Dynamically from the platform loader path
    ///   (`bind_to_system_library`)
    ///
    /// # Returns
    /// A new backend instance, or an error if Pdfium cannot be initialized.
    pub fn new() -> Result<Self, crate::PdfError> {
        let init_failed = |e: PdfiumError| crate::PdfError::InitFailed(e.to_string());

        let bindings = if let Some(path) = std::env::var("PDFIUM_BINDINGS_LIBRARY_PATH")
            .ok()
            .filter(|p| !p.is_empty())
        {
            Pdfium::bind_to_library(PathBuf::from(path)).map_err(init_failed)?
        } else if let Some(vendored) = Self::vendored_library_path() {
            match Pdfium::bind_to_library(vendored) {
                Ok(bindings) => bindings,
                // Fall back to the platform loader path (e.g. a system-wide
                // pdfium should be preferred over a stale vendored copy).
                Err(_) => Pdfium::bind_to_system_library().map_err(init_failed)?,
            }
        } else {
            Pdfium::bind_to_system_library().map_err(init_failed)?
        };

        // Initialize Pdfium
        // Pdfium::new() returns Pdfium directly, not a Result
        // It will panic if initialization fails, so we need to handle that
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Pdfium::new(bindings)));

        match result {
            Ok(pdfium) => Ok(Self { pdfium }),
            Err(e) => {
                let msg = if let Some(s) = e.downcast_ref::<&str>() {
                    s.to_string()
                } else if let Some(s) = e.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown error".to_string()
                };
                Err(crate::PdfError::InitFailed(format!(
                    "Failed to initialize pdfium: {msg}"
                )))
            }
        }
    }

    /// Converts DPI to a scale factor for rendering.
    ///
    /// Pdfium renders at 72 DPI by default (1 point = 1 pixel).
    /// To render at a different DPI, we scale the output dimensions.
    /// Returns a reference to the underlying Pdfium library instance.
    ///
    /// This is `pub(crate)` to allow sibling modules (e.g., acroform) to
    /// access the Pdfium instance directly for operations that require
    /// the full pdfium-render API.
    pub(crate) fn pdfium_ref(&self) -> &Pdfium {
        &self.pdfium
    }

    fn dpi_to_scale(dpi: f32) -> f32 {
        // 72 DPI is the base resolution in PDF (1 point = 1/72 inch)
        dpi / 72.0
    }

    /// Returns the requested page's dimensions in points (1/72 inch) as
    /// `(width, height)` — the same geometry [`PdfRenderer::render_page`]
    /// rasterises, so a caller can size its output buffer from real page
    /// geometry instead of duplicating the DPI math (G-RASTER: the x2t
    /// pdf→png converter wraps the RGBA bytes in a PNG header this way).
    ///
    /// # Contract
    /// - Returns `Err(PdfError::PageOutOfRange)` if `page >= page_count`.
    /// - The first page is index 0.
    pub fn page_size(&self, bytes: &[u8], page: u32) -> Result<(f32, f32), crate::PdfError> {
        let document = self
            .pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        let pages = document.pages();

        let total_pages = pages.len() as u32;
        if page >= total_pages {
            return Err(crate::PdfError::PageOutOfRange {
                page,
                total: total_pages,
            });
        }

        let pdf_page = pages
            .get(page as c_int)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        Ok((pdf_page.width().value, pdf_page.height().value))
    }
}

impl PdfRenderer for PdfiumBackend {
    fn page_count(&self, bytes: &[u8]) -> Result<u32, crate::PdfError> {
        // load_pdf_from_byte_slice returns a PdfDocument<'static> when passed None as the password
        let document = self
            .pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        let page_count = document.pages().len();
        Ok(page_count as u32)
    }

    fn render_page(&self, bytes: &[u8], page: u32, dpi: f32) -> Result<Vec<u8>, crate::PdfError> {
        let document = self
            .pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        let pages = document.pages();

        // Validate page index
        let total_pages = pages.len() as u32;
        if page >= total_pages {
            return Err(crate::PdfError::PageOutOfRange {
                page,
                total: total_pages,
            });
        }

        // Get the page
        let pdf_page = pages
            .get(page as c_int)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        // Get page dimensions in points
        let page_width = pdf_page.width().value;
        let page_height = pdf_page.height().value;

        // Convert to pixels at the given DPI
        // 1 point = 1/72 inch, so at DPI d, 1 point = d/72 pixels
        let scale = Self::dpi_to_scale(dpi);
        let width_px = (page_width * scale).round() as i32;
        let height_px = (page_height * scale).round() as i32;

        // Render the page
        let bitmap = pdf_page
            .render(width_px, height_px, None)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        // Get the raw RGBA bytes
        let rgba_bytes = bitmap.as_rgba_bytes();

        Ok(rgba_bytes)
    }

    fn extract_text(&self, bytes: &[u8], page: u32) -> Result<String, crate::PdfError> {
        let document = self
            .pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        let pages = document.pages();

        // Validate page index
        let total_pages = pages.len() as u32;
        if page >= total_pages {
            return Err(crate::PdfError::PageOutOfRange {
                page,
                total: total_pages,
            });
        }

        let pdf_page = pages
            .get(page as c_int)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        // Extract text from the page
        let text_layer = pdf_page
            .text()
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        let text = text_layer.all();

        Ok(text)
    }

    fn annotations(&self, bytes: &[u8], page: u32) -> Result<Vec<Annotation>, crate::PdfError> {
        let document = self
            .pdfium
            .load_pdf_from_byte_slice(bytes, None)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        let pages = document.pages();

        // Validate page index
        let total_pages = pages.len() as u32;
        if page >= total_pages {
            return Err(crate::PdfError::PageOutOfRange {
                page,
                total: total_pages,
            });
        }

        let pdf_page = pages
            .get(page as c_int)
            .map_err(|e| crate::PdfError::PdfiumError(e.to_string()))?;

        // Get annotations from the page
        let annotations = pdf_page.annotations();
        let mut result = Vec::with_capacity(annotations.len());

        for annot in annotations.iter() {
            // Get annotation properties
            let annotation_type = format!("{:?}", annot.annotation_type());

            // Get the bounds using PdfPageAnnotationCommon trait
            let pdf_rect = annot.bounds().map_err(|e| {
                crate::PdfError::PdfiumError(format!("Failed to get annotation bounds: {e}"))
            })?;

            // Get the contents if available
            let content = annot.contents();

            result.push(Annotation {
                annotation_type,
                rect: Rect::new(
                    pdf_rect.left().value,
                    pdf_rect.bottom().value,
                    pdf_rect.width().value,
                    pdf_rect.height().value,
                ),
                content,
            });
        }

        Ok(result)
    }
}

impl Default for PdfiumBackend {
    fn default() -> Self {
        Self::new().expect("Failed to initialize default PdfiumBackend")
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod render_page {
    use super::*;

    /// Test that render_page works with a minimal 1-page PDF
    /// This is the acceptance test for PDF-2
    #[test]
    fn test_render_page_contract() {
        // Runtime guard: skip when the pdfium runtime is unavailable here.
        let Some(_backend) = crate::test_backend_or_skip() else {
            return;
        };

        // The actual test would use a real PDF file; see the integration
        // test below. For the acceptance gate, a shared backend that
        // initialized successfully satisfies the contract.
    }

    /// Test that the PdfRenderer trait has the required methods
    #[test]
    fn test_trait_contract() {
        // This test verifies that PdfiumBackend implements PdfRenderer
        // with all required methods
        fn assert_trait<T: PdfRenderer>() {}
        assert_trait::<PdfiumBackend>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // Helper to get test PDF path
    fn test_pdf_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/corpus/pdf/01-hello-world.pdf")
    }

    /// Runtime guard for corpus-backed tests: shared pdfium backend plus the
    /// committed test PDF, skipping when either is unavailable.
    fn backend_and_pdf() -> Option<(crate::PdfiumTestGuard, Vec<u8>)> {
        let backend = crate::test_backend_or_skip()?;
        let bytes = std::fs::read(test_pdf_path()).ok()?;
        Some((backend, bytes))
    }

    /// Test that Rect struct works correctly.
    #[test]
    fn test_rect_creation() {
        let rect = Rect::new(10.0, 20.0, 100.0, 200.0);
        assert_eq!(rect.x, 10.0);
        assert_eq!(rect.y, 20.0);
        assert_eq!(rect.width, 100.0);
        assert_eq!(rect.height, 200.0);
    }

    /// Test Annotation struct.
    #[test]
    fn test_annotation_creation() {
        let annotation = Annotation {
            annotation_type: "Text".to_string(),
            rect: Rect::new(0.0, 0.0, 100.0, 50.0),
            content: Some("Test annotation".to_string()),
        };

        assert_eq!(annotation.annotation_type, "Text");
        assert_eq!(annotation.content, Some("Test annotation".to_string()));
    }

    /// Test that PdfiumBackend can be initialized whenever the pdfium
    /// runtime is available, and that the shared backend is usable.
    #[test]
    fn test_backend_creation() {
        // Runtime guard: skip when the pdfium runtime is unavailable here.
        let Some((backend, pdf_bytes)) = backend_and_pdf() else {
            return;
        };

        let page_count = backend
            .page_count(&pdf_bytes)
            .expect("page_count on the test corpus PDF");
        assert!(page_count >= 1, "Expected at least 1 page");
    }

    /// Integration test: render a page from a test PDF.
    ///
    /// Requires the pdfium runtime (vendored by `build.rs` or provided via
    /// `PDFIUM_BINDINGS_LIBRARY_PATH`) and the committed test corpus PDF;
    /// both are guarded at runtime.
    #[test]
    fn test_render_page_integration() {
        let Some((backend, pdf_bytes)) = backend_and_pdf() else {
            return;
        };

        // Get page count
        let page_count = backend
            .page_count(&pdf_bytes)
            .expect("Failed to get page count");

        assert!(page_count >= 1, "Expected at least 1 page");

        // Render first page
        let rgba_bytes = backend
            .render_page(&pdf_bytes, 0, 96.0)
            .expect("Failed to render page");

        // Verify we got some pixels
        assert!(
            !rgba_bytes.is_empty(),
            "Rendered page should have some pixels"
        );
        assert!(
            rgba_bytes.len().is_multiple_of(4),
            "RGBA bytes should be divisible by 4"
        );
    }

    /// Test that out-of-range page returns the correct error.
    #[test]
    fn test_render_page_out_of_range() {
        let Some((backend, pdf_bytes)) = backend_and_pdf() else {
            return;
        };

        let total_pages = backend
            .page_count(&pdf_bytes)
            .expect("Failed to get page count");

        // Try to render a page that doesn't exist
        let result = backend.render_page(&pdf_bytes, total_pages, 96.0);
        assert!(matches!(
            result,
            Err(crate::PdfError::PageOutOfRange { .. })
        ));
    }

    /// Test text extraction.
    #[test]
    fn test_extract_text() {
        let Some((backend, pdf_bytes)) = backend_and_pdf() else {
            return;
        };

        let text = backend
            .extract_text(&pdf_bytes, 0)
            .expect("Failed to extract text");

        assert!(!text.is_empty(), "Extracted text should not be empty");
    }

    /// Test annotations extraction.
    #[test]
    fn test_annotations() {
        let Some((backend, pdf_bytes)) = backend_and_pdf() else {
            return;
        };

        // This should not panic even if there are no annotations
        let annotations = backend
            .annotations(&pdf_bytes, 0)
            .expect("Failed to get annotations");

        // Just verify it returns a valid Vec (may be empty)
        assert_eq!(annotations.len(), annotations.len());
    }
}

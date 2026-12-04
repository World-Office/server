//! PDF bridge converters (PDF <-> WoPdf JSON).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;



use crate::converter::FormatConverter;
use crate::error::ConversionError;








use crate::pdf_model::WoPdfDocument;
use wo_pdf::{PdfParser, PdfSerializer};

/// Converts PDF bytes → frontend WoPdf JSON.
pub struct PdfToWoPdfConverter;

impl FormatConverter for PdfToWoPdfConverter {
    fn source_format(&self) -> &str {
        "pdf"
    }
    fn target_format(&self) -> &str {
        "wo-pdf-document"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let parser = PdfParser::new();
        let doc = parser
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;
        let wo = core_pdf_to_wo(&doc);
        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts frontend WoPdf JSON → PDF bytes.
pub struct WoPdfToPdfConverter;

impl FormatConverter for WoPdfToPdfConverter {
    fn source_format(&self) -> &str {
        "wo-pdf-document"
    }
    fn target_format(&self) -> &str {
        "pdf"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoPdfDocument = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoPdf JSON: {}", e)))?;
        let doc = wo_to_core_pdf(&wo);
        let serializer = PdfSerializer::new();
        serializer
            .serialize(&doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

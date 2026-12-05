// wo-x2t -- World-Office format conversion orchestrator
//!
//! Routes conversion requests between format modules and manages
//! the conversion pipeline. Replaces the C++ X2tConverter (38 files).

// The tests/*.rs suites are lib test modules (autotests = false) so the
// whole crate has exactly one test target; they keep referencing the crate
// by its own name via this self-extern.
#[cfg(test)]
extern crate self as wo_x2t;

#[cfg(test)]
#[path = "../tests/convert_docx_to_html.rs"]
mod convert_docx_to_html_it;

#[cfg(test)]
#[path = "../tests/convert_sample_docx_to_html.rs"]
mod convert_sample_docx_to_html_it;

#[cfg(test)]
#[path = "../tests/converter_gaps.rs"]
mod converter_gaps_it;

#[cfg(test)]
#[path = "../tests/hf_real.rs"]
mod hf_real_it;

pub mod converter;
pub mod converters;
pub mod error;
pub mod model;
pub mod odf_bridge;
pub mod pdf_model;
pub mod presentation_model;
pub mod roundtrip;
pub mod router;
pub mod spreadsheet_model;
pub mod visio_model;

pub use converter::{
    error_result, success_result, unsupported_result, ConverterRegistry, FormatConverter,
};
pub use error::ConversionError;
pub use model::{ConversionInput, ConversionOutput, ConversionResult, ConversionStatus};
pub use odf_bridge::{docx_body_to_odf, odf_document_to_odt_bytes, odf_to_docx_body};
pub use roundtrip::X2tRoundtrip;
pub use router::ConversionRouter;

pub const FORMAT_NAME: &str = "x2t";

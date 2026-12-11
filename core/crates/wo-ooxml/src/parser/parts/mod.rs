//! OOXML part readers, grouped by OOXML part.
//!
//! Split out of the former monolithic `parser.rs` (OOXML-PARTS-SPLIT):
//! one module per OOXML part, each adding methods to `OoxmlParser`.

mod charts;
mod comments;
mod document;
mod numbering;
mod package;
mod pptx;
mod settings;
mod styles;
mod theme;
mod xlsx;

pub use package::{
    content_types_declare_docxf, convert_docxf_content_types, docx_to_docxf, docxf_to_docx,
    is_docxf_content_type, is_docxf_package, DOCXF_MAIN_CONTENT_TYPE, DOCX_MAIN_CONTENT_TYPE,
};

//! OOXML part writers, grouped by OOXML part.
//!
//! Split out of the former monolithic `serializer.rs` (OOXML-PARTS-SPLIT):
//! one module per OOXML part, each adding methods to `OoxmlSerializer`.

mod charts;
mod comments;
mod document;
mod headers;
mod numbering;
mod package;
mod pptx;
mod settings;
mod styles;
mod theme;
mod xlsx;

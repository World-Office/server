//! wo-ooxml-ops: Document mutation operations for OOXML (DOCX)
//!
//! This crate provides operation types and a DocModel for mutating DOCX documents
//! via path-addressed operations.

pub mod comment;
pub mod image;
pub mod link;
pub mod list;
pub mod model;
pub mod ops;
pub mod paragraph;
pub mod paste;
pub mod revision;
pub mod section;
pub mod table;
pub mod text;

// Re-export main types for convenience
pub use comment::next_comment_id;
pub use link::{link_url, next_link_id, HYPERLINK_REL_TYPE, LINK_COLOR};
pub use model::{EditableDocxBody, EditableModelError, UnderlineTypeFromStr};
pub use ops::{
    DocModel, DocOp, DocOpError, ListKind, MarginPreset, Orientation, PageSetup, PaperSize,
    RunAttrs, WrapMode, PAGE_BREAK,
};
pub use paste::{PasteParagraph, PastePlan, PasteRun, RichPaste};
pub use revision::{next_revision_id, revision_spans, REVISION_AUTHOR};

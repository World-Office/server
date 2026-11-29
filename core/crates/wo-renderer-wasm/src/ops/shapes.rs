//! Shapes — engine ops of the shapes family (`crate::ops`). STUB: every op answers an honest `Err`.
//!
//! Scope: images (`DocxImage`, `image_rid`), shapes, text boxes, WordArt, equations (`DocxRun.drawing` is raw XML).
//! Fill [`apply`]; add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)`
//! helpers (`paragraph_at_mut`, `insert_marker`, `split_run_at`, `format_runs_in_range`, …) through
//! [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out after you return.
//! Contract: a bare caret / missing value is an `Err` whose text does NOT start with the op name;
//! unit tests live in `shapes_tests.rs` (`#[cfg(test)] mod shapes_tests;` goes in THIS file).
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-image",
    "insert-shape",
    "insert-text-box",
    "insert-text-art",
    "insert-equation",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, _value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    Err(format!(
        "not implemented yet: the shapes family is stubbed (op `{op}`)"
    ))
}

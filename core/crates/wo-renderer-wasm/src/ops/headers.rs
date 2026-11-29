//! Headers — engine ops of the headers family (`crate::ops`). STUB: every op answers an honest `Err`.
//!
//! Scope: headers and footers (`SectionProperties.header/footer/_first/_even` are `HeaderFooter { blocks }`), watermark.
//! Fill [`apply`]; add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)`
//! helpers (`paragraph_at_mut`, `insert_marker`, `split_run_at`, `format_runs_in_range`, …) through
//! [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out after you return.
//! Contract: a bare caret / missing value is an `Err` whose text does NOT start with the op name;
//! unit tests live in `headers_tests.rs` (`#[cfg(test)] mod headers_tests;` goes in THIS file).
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "edit-header",
    "edit-footer",
    "close-header-footer",
    "remove-header",
    "remove-footer",
    "different-first-page",
    "different-odd-even",
    "set-watermark",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, _value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    Err(format!(
        "not implemented yet: the headers family is stubbed (op `{op}`)"
    ))
}

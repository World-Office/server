//! Lang — engine ops of the lang family (`crate::ops`). STUB: every op answers an honest `Err`.
//!
//! Scope: language, hyphenation, line numbering, columns (`SectionProperties.cols`), drop cap.
//! Fill [`apply`]; add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)`
//! helpers (`paragraph_at_mut`, `insert_marker`, `split_run_at`, `format_runs_in_range`, …) through
//! [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out after you return.
//! Contract: a bare caret / missing value is an `Err` whose text does NOT start with the op name;
//! unit tests live in `lang_tests.rs` (`#[cfg(test)] mod lang_tests;` goes in THIS file).
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "set-document-language",
    "set-run-language",
    "set-hyphenation",
    "set-line-numbers",
    "set-columns",
    "insert-drop-cap",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, _value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    Err(format!(
        "not implemented yet: the lang family is stubbed (op `{op}`)"
    ))
}

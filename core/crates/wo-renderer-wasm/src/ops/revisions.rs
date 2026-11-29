//! Revisions — engine ops of the revisions family (`crate::ops`). STUB: every op answers an honest `Err`.
//!
//! Scope: tracked changes: `DocxSettings.track_changes`, `RevisionMarker` Start/End spans, accept/reject.
//! Fill [`apply`]; add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)`
//! helpers (`paragraph_at_mut`, `insert_marker`, `split_run_at`, `format_runs_in_range`, …) through
//! [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out after you return.
//! Contract: a bare caret / missing value is an `Err` whose text does NOT start with the op name;
//! unit tests live in `revisions_tests.rs` (`#[cfg(test)] mod revisions_tests;` goes in THIS file).
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "toggle-track-changes",
    "accept-change",
    "reject-change",
    "accept-all-changes",
    "reject-all-changes",
    "next-change",
    "previous-change",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, _value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    Err(format!(
        "not implemented yet: the revisions family is stubbed (op `{op}`)"
    ))
}

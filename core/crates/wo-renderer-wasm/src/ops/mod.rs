//! Engine ops of the layer-2b families — one file per family, pre-wired so that no family task
//! edits `lib.rs`. [`lib.rs::apply_structure_op_with_value`] delegates every op a family registers
//! in its `OPS` slice to [`dispatch`]; the family mutates the body through [`OpCtx`] and returns
//! `Ok(())` or an honest `Err` (never the op name first — the host prefixes `"<command> failed — "`).
//! `lib.rs` then stores the body, clears a consumed selection and re-lays out, as for its own arms.

use crate::CursorPos;
use wo_ooxml::model::DocxBody;

pub mod comments;
pub mod fields;
pub mod headers;
pub mod lang;
pub mod notes;
// The family file is `page-decor.rs` (a module name cannot carry a hyphen — the `#[path]`
// keeps the file name the family gate and the scope spell).
pub mod chart;
#[path = "page-decor.rs"]
pub mod page_decor;
// The chart model lives OUTSIDE `ops/` at `src/chart/`; the `#[path]` alias wires it into
// this tree (the crate root is pre-wired only for the families). The chart family reads and
// writes it straight as [`crate::ops::chart_model`].
#[path = "../chart/mod.rs"]
pub mod chart_model;
pub mod plugins;
pub mod revisions;
pub mod shapes;
pub mod text_to_table;
// The plugin registry + lifecycle lives OUTSIDE `ops/` at `src/plugins/`; the `#[path]`
// alias wires it into this tree (the crate root is pre-wired only for the families). The
// ribbon reads it straight as `wo_renderer_wasm::ops::plugin_registry`.
#[path = "../plugins/mod.rs"]
pub mod plugin_registry;
pub mod toc;

/// What a family op sees: the handle, the body being edited, the caret and the selection anchor
/// (`None` = a bare caret). `cursor` is `Copy`; `body` is the ONLY mutable access.
pub struct OpCtx<'a> {
    pub doc_handle: u32,
    pub body: &'a mut DocxBody,
    pub cursor: CursorPos,
    pub ranged: Option<CursorPos>,
}

/// (family, ops) — the static registry; `dispatch` routes by it.
pub const FAMILIES: &[(&str, &[&str])] = &[
    ("comments", comments::OPS),
    ("revisions", revisions::OPS),
    ("fields", fields::OPS),
    ("toc", toc::OPS),
    ("notes", notes::OPS),
    ("headers", headers::OPS),
    ("lang", lang::OPS),
    ("page_decor", page_decor::OPS),
    ("shapes", shapes::OPS),
    ("chart", chart::OPS),
    ("plugins", plugins::OPS),
    ("text_to_table", text_to_table::OPS),
];

/// Does any family answer `op`?
pub fn handles(op: &str) -> bool {
    FAMILIES.iter().any(|(_, ops)| ops.contains(&op))
}

/// Route `op` to its family.
pub fn dispatch(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        op if comments::OPS.contains(&op) => comments::apply(op, value, ctx),
        op if revisions::OPS.contains(&op) => revisions::apply(op, value, ctx),
        op if fields::OPS.contains(&op) => fields::apply(op, value, ctx),
        op if toc::OPS.contains(&op) => toc::apply(op, value, ctx),
        op if notes::OPS.contains(&op) => notes::apply(op, value, ctx),
        op if headers::OPS.contains(&op) => headers::apply(op, value, ctx),
        op if lang::OPS.contains(&op) => lang::apply(op, value, ctx),
        op if page_decor::OPS.contains(&op) => page_decor::apply(op, value, ctx),
        op if shapes::OPS.contains(&op) => shapes::apply(op, value, ctx),
        op if chart::OPS.contains(&op) => chart::apply(op, value, ctx),
        op if plugins::OPS.contains(&op) => plugins::apply(op, value, ctx),
        op if text_to_table::OPS.contains(&op) => text_to_table::apply(op, value, ctx),

        _ => Err(format!("Unknown structure op: {}", op)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> OpCtx<'static> {
        OpCtx {
            doc_handle: u32::MAX,
            body: Box::leak(Box::new(DocxBody::default())),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    /// No family registers a name twice (the first route would silently win).
    #[test]
    fn op_names_are_unique_across_families() {
        let mut all: Vec<&str> = FAMILIES
            .iter()
            .flat_map(|(_, ops)| ops.iter().copied())
            .collect();
        all.sort_unstable();
        let n = all.len();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    /// Every registered op is routed, and an unregistered one is refused.
    #[test]
    fn every_registered_op_is_routed() {
        for (family, ops) in FAMILIES {
            for op in *ops {
                assert_eq!(route(op), Some(*family), "{op} routes to the wrong family");
            }
        }
        assert_eq!(route("bullet-list"), None);
    }

    /// A stub answers `Err` naming the family — never a fake `Ok`. Ops a family implemented
    /// (fields: everything but its `STUBS`) succeed instead — their contract is the family's
    /// own tests, so they are exempt here.
    #[test]
    fn stubs_answer_honestly() {
        for (_, ops) in FAMILIES {
            for op in *ops {
                if fields::OPS.contains(op) && !fields::STUBS.contains(op) {
                    continue;
                }
                // The notes family implements both its ops (its own tests hold the contract).
                if notes::OPS.contains(op) {
                    continue;
                }
                // The revisions family implements all its ops (its own tests hold the
                // contract; the toggle succeeds on purpose — the state is the settings).
                if revisions::OPS.contains(op) {
                    continue;
                }
                // The headers family implements all its ops (`close-header-footer` succeeds on
                // purpose — the session it closes is the host's panel, not model state).
                if headers::OPS.contains(op) {
                    continue;
                }
                // The page_decor family implements `insert-content-control`; its remaining
                // stubs (`STUBS`: page color / document colors) stay honest about what the
                // model lacks — page background and theme are not modeled yet.
                if page_decor::OPS.contains(op) && !page_decor::STUBS.contains(op) {
                    continue;
                }
                // The shapes family implements `insert-image` and `insert-equation`; its
                // remaining stubs (`STUBS`: shape / text box / WordArt) stay honest about what
                // the renderer lays out — no floating drawing.
                if shapes::OPS.contains(op) && !shapes::STUBS.contains(op) {
                    continue;
                }
                // The plugins family implements all its ops (registry + lifecycle: the engine
                // state is `src/plugins/`, not the document, so the ops succeed on purpose).
                // Its own tests hold the contract.
                if plugins::OPS.contains(op) {
                    continue;
                }
                // The chart family implements all its ops (the engine chart model in
                // `src/chart/`: every Chart Design control acts on it; the model is per
                // document, not in the body, so the ops succeed on purpose). Its own tests
                // hold the contract.
                if chart::OPS.contains(op) {
                    continue;
                }
                let err = dispatch(op, "", &mut ctx()).expect_err("a stub never succeeds");
                assert!(!err.starts_with(op), "{op}: {err}");
            }
        }
    }

    fn route(op: &str) -> Option<&'static str> {
        FAMILIES
            .iter()
            .find(|(_, ops)| ops.contains(&op))
            .map(|(f, _)| *f)
    }
}

//! Plugins — engine ops of the plugins family (`crate::ops`): the plugin host's lifecycle.
//!
//! The registry itself (id, name, kind, enabled, a `run` stub) lives at `src/plugins/`, wired
//! in as [`crate::ops::plugin_registry`] (the `#[path]` alias — the crate root cannot be edited
//! from this task). The family's three ops are the engine side of the host the ribbon drives:
//!
//! * `plugin-list` — a no-op `Ok`: the registry is read STRAIGHT by the host (one wasm module,
//!   one function call), so listing needs no round-trip; the op exists so "list" is an engine
//!   entry point and a registered family op too.
//! * `plugin-open <id>` — looks `id` up and records it as the session's active plugin
//!   ([`plugin_registry::open`]); the ribbon then opens that plugin's panel. A blank or unknown
//!   id is an honest `Err` (never the op name first — the host prefixes `"<command> failed — "`).
//! * `plugin-toggle <id>` — flips the entry's `enabled` flag ([`plugin_registry::Plugin::toggle`]),
//!   the lifecycle the plugin manager's enable/disable switches drive.
//!
//! Every op leaves the document body untouched (the plugin state is engine-global, not per
//! document) — [`OpCtx`] is accepted for the family's signature, never used.
use super::plugin_registry;
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &["plugin-open", "plugin-toggle", "plugin-list"];

/// Nothing in this family is a stub — all three ops are implemented (their contract is this
/// file's own tests); `ops::mod`'s `stubs_answer_honestly` exempts the family accordingly.
pub const STUBS: &[&str] = &[];

/// Apply one op of the family. `value` is the plugin's registry id (the ribbon command it
/// answers), except for `plugin-list` which ignores it.
pub fn apply(op: &str, value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    let id = value.trim();
    match op {
        "plugin-list" => Ok(()),
        "plugin-open" => match plugin_registry::open(id) {
            Some(_) => Ok(()),
            None => Err(no_such_plugin(id)),
        },
        "plugin-toggle" => match plugin_registry::plugin(id) {
            Some(p) => {
                p.toggle();
                Ok(())
            }
            None => Err(no_such_plugin(id)),
        },
        _ => Err(format!("unknown op for the plugins family: `{op}`")),
    }
}

/// The honest refusal for a blank or unknown plugin id (never the op name first).
fn no_such_plugin(id: &str) -> String {
    if id.is_empty() {
        "which plugin? (the id of a registered plugin, e.g. photoEditor)".into()
    } else {
        format!("no plugin known by the id `{id}`")
    }
}

#[cfg(test)]
mod plugin_ops_tests {
    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::DocxBody;

    fn ctx() -> OpCtx<'static> {
        OpCtx {
            doc_handle: u32::MAX,
            body: Box::leak(Box::new(DocxBody::default())),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    /// `plugin-open` records the id (the value is trimmed) and answers the honest refusals for
    /// a blank or unknown id — never the op name first, never a fake success.
    #[test]
    fn open_records_the_plugin_and_refuses_unknown_ids() {
        apply("plugin-open", " photoEditor ", &mut ctx()).expect("opened");
        assert_eq!(plugin_registry::last_opened(), Some("photoEditor"));
        let e = apply("plugin-open", "nope", &mut ctx()).expect_err("refused");
        assert!(!e.starts_with("plugin-open"), "{e}");
        assert_eq!(e, "no plugin known by the id `nope`");
        let e = apply("plugin-open", "   ", &mut ctx()).expect_err("refused");
        assert!(!e.starts_with("plugin-open"), "{e}");
        assert!(e.starts_with("which plugin?"), "{e}");
    }

    /// `plugin-toggle` flips the registry flag (relative to its value — the registry is
    /// engine-global) and refuses an unknown id.
    #[test]
    fn toggle_flips_the_registry_flag() {
        let p = plugin_registry::plugin("speech").expect("registered");
        let before = p.enabled();
        apply("plugin-toggle", "speech", &mut ctx()).expect("toggled");
        assert_eq!(p.enabled(), !before);
        apply("plugin-toggle", "speech", &mut ctx()).expect("toggled back");
        assert_eq!(p.enabled(), before);
        let e = apply("plugin-toggle", "ghost", &mut ctx()).expect_err("refused");
        assert!(!e.starts_with("plugin-toggle"), "{e}");
        assert_eq!(e, "no plugin known by the id `ghost`");
    }

    /// `plugin-list` is an engine no-op (the host reads the registry directly) and every op
    /// leaves the body untouched.
    #[test]
    fn list_is_an_engine_noop_and_the_body_is_untouched() {
        let mut c = ctx();
        let before = serde_json::to_string(c.body).unwrap();
        assert!(apply("plugin-list", "", &mut c).is_ok());
        apply("plugin-open", "youtube", &mut c).expect("opened");
        assert_eq!(serde_json::to_string(c.body).unwrap(), before);
        let e = apply("plugin-unknown", "", &mut c).expect_err("refused");
        assert_eq!(e, "unknown op for the plugins family: `plugin-unknown`");
    }
}

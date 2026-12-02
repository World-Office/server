//! Plugins — engine ops of the plugins family (`crate::ops`): the plugin host's lifecycle.
//!
//! The registry itself (id, name, kind, enabled, a `run` stub) lives at `src/plugins/`, wired
//! in as [`crate::ops::plugin_registry`] (the `#[path]` alias — the crate root cannot be edited
//! from this task). The family's seven ops are the engine side of the host the ribbon drives:
//!
//! * `plugin-list` — a no-op `Ok`: the registry is read STRAIGHT by the host (one wasm module,
//!   one function call), so listing needs no round-trip; the op exists so "list" is an engine
//!   entry point and a registered family op too.
//! * `plugin-open <id>` — looks `id` up and records it as the session's active plugin
//!   ([`plugin_registry::open`]); the ribbon then opens that plugin's panel. A blank, unknown
//!   or currently unloaded id is an honest `Err` (never the op name first — the host prefixes
//!   `"<command> failed — "`).
//! * `plugin-toggle <id>` — flips the entry's `enabled` flag ([`plugin_registry::Plugin::toggle`]),
//!   the enable/disable switch the plugin manager drives.
//! * `plugin-enable <id>` / `plugin-disable <id>` — the idempotent half-transitions of that
//!   switch: each sets the flag to the named state (on/off) without flipping it.
//! * `plugin-load <id>` / `plugin-unload <id>` — the availability half of the lifecycle: every
//!   registered plugin starts loaded; `plugin-unload` takes an id out of service (an unloaded
//!   plugin cannot be opened) and `plugin-load` puts it back. The loaded set is host state in
//!   this file (the registry literal is immutable).
//!
//! Every op leaves the document body untouched (the plugin state is engine-global, not per
//! document) — [`OpCtx`] is accepted for the family's signature, never used.
use super::plugin_registry;
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`] — the full lifecycle: load,
/// unload, enable, disable, plus the open/toggle/list the ribbon drove before this task.
pub const OPS: &[&str] = &[
    "plugin-load",
    "plugin-unload",
    "plugin-enable",
    "plugin-disable",
    "plugin-open",
    "plugin-toggle",
    "plugin-list",
];

/// Nothing in this family is a stub — all seven ops are implemented (their contract is this
/// file's own tests); `ops::mod`'s `stubs_answer_honestly` exempts the family accordingly.
pub const STUBS: &[&str] = &[];

thread_local! {
    /// The host's *unloaded* set — the ids currently out of service. Starts empty, so every
    /// registered plugin is loaded by default. Per-thread like the registry's own `last_opened`
    /// (wasm is single-threaded; each native test gets its own pristine set).
    static UNLOADED: std::cell::RefCell<Vec<&'static str>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

/// Is `id` currently in service (not in the unloaded set)?
fn is_loaded(id: &str) -> bool {
    !UNLOADED.with(|set| set.borrow().iter().any(|u| *u == id))
}

/// `plugin-load`: take `id` out of the unloaded set (idempotent). `id` is a registry id
/// ([`plugin_registry::Plugin::id`]) — `'static`, so it can live in the thread-local set.
fn unset_unloaded(id: &'static str) {
    UNLOADED.with(|set| set.borrow_mut().retain(|u| *u != id));
}

/// `plugin-unload`: add `id` to the unloaded set (idempotent). `id` is a registry id
/// ([`plugin_registry::Plugin::id`]) — `'static`, so it can live in the thread-local set.
fn set_unloaded(id: &'static str) {
    UNLOADED.with(|set| {
        let mut unloaded = set.borrow_mut();
        if !unloaded.iter().any(|u| *u == id) {
            unloaded.push(id);
        }
    });
}

/// Apply one op of the family. `value` is the plugin's registry id (the ribbon command it
/// answers), except for `plugin-list` which ignores it.
pub fn apply(op: &str, value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    let id = value.trim();
    match op {
        "plugin-list" => Ok(()),
        "plugin-load" => match plugin_registry::plugin(id) {
            Some(p) => {
                unset_unloaded(p.id());
                Ok(())
            }
            None => Err(no_such_plugin(id)),
        },
        "plugin-unload" => match plugin_registry::plugin(id) {
            Some(p) => {
                set_unloaded(p.id());
                Ok(())
            }
            None => Err(no_such_plugin(id)),
        },
        "plugin-enable" => match plugin_registry::plugin(id) {
            Some(p) => {
                if !p.enabled() {
                    p.toggle();
                }
                Ok(())
            }
            None => Err(no_such_plugin(id)),
        },
        "plugin-disable" => match plugin_registry::plugin(id) {
            Some(p) => {
                if p.enabled() {
                    p.toggle();
                }
                Ok(())
            }
            None => Err(no_such_plugin(id)),
        },
        "plugin-open" => {
            if !is_loaded(id) {
                return Err(format!(
                    "the plugin `{id}` is unloaded — load it before opening it"
                ));
            }
            match plugin_registry::open(id) {
                Some(_) => Ok(()),
                None => Err(no_such_plugin(id)),
            }
        }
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

    /// `plugin-enable`/`plugin-disable` set the flag to the named state — idempotently, unlike
    /// `plugin-toggle` — and refuse unknown or blank ids.
    #[test]
    fn enable_and_disable_set_the_flag_idempotently() {
        let p = plugin_registry::plugin("ocr").expect("registered");
        apply("plugin-disable", "ocr", &mut ctx()).expect("disabled");
        assert!(!p.enabled(), "disable turns the flag off");
        apply("plugin-disable", "ocr", &mut ctx()).expect("disabled again");
        assert!(!p.enabled(), "disable is idempotent");
        apply("plugin-enable", "ocr", &mut ctx()).expect("enabled");
        assert!(p.enabled(), "enable turns the flag on");
        apply("plugin-enable", "ocr", &mut ctx()).expect("enabled again");
        assert!(p.enabled(), "enable is idempotent");
        apply("plugin-disable", "ocr", &mut ctx()).expect("disabled");
        let e = apply("plugin-enable", "ghost", &mut ctx()).expect_err("refused");
        assert!(!e.starts_with("plugin-enable"), "{e}");
        assert_eq!(e, "no plugin known by the id `ghost`");
        let e = apply("plugin-disable", "  ", &mut ctx()).expect_err("refused");
        assert!(!e.starts_with("plugin-disable"), "{e}");
        assert!(e.starts_with("which plugin?"), "{e}");
    }

    /// `plugin-unload` takes an id out of service (`plugin-open` then refuses it honestly) and
    /// `plugin-load` puts it back — the availability half of the lifecycle.
    #[test]
    fn load_and_unload_take_a_plugin_in_and_out_of_service() {
        apply("plugin-load", "zotero", &mut ctx()).expect("loaded (already in service)");
        apply("plugin-unload", "zotero", &mut ctx()).expect("unloaded");
        let e = apply("plugin-open", "zotero", &mut ctx()).expect_err("refused while unloaded");
        assert!(!e.starts_with("plugin-open"), "{e}");
        assert!(e.contains("unloaded"), "{e}");
        apply("plugin-unload", "zotero", &mut ctx()).expect("unloading twice is a no-op");
        apply("plugin-load", "zotero", &mut ctx()).expect("loaded again");
        apply("plugin-open", "zotero", &mut ctx()).expect("opened again");
        assert_eq!(plugin_registry::last_opened(), Some("zotero"));
        for op in ["plugin-load", "plugin-unload"] {
            let e = apply(op, "ghost", &mut ctx()).expect_err("refused");
            assert_eq!(e, "no plugin known by the id `ghost`");
        }
    }

    /// The full lifecycle in one sequence — load ⟶ enable ⟶ open ⟶ disable ⟶ unload (open now
    /// refuses) ⟶ load again ⟶ enable again ⟶ open again.
    #[test]
    fn the_full_lifecycle_transition_is_covered() {
        let p = plugin_registry::plugin("thesaurus").expect("registered");
        apply("plugin-load", "thesaurus", &mut ctx()).expect("loaded");
        apply("plugin-enable", "thesaurus", &mut ctx()).expect("enabled");
        assert!(p.enabled(), "enabled after enable");
        apply("plugin-open", "thesaurus", &mut ctx()).expect("opened");
        assert_eq!(plugin_registry::last_opened(), Some("thesaurus"));
        apply("plugin-disable", "thesaurus", &mut ctx()).expect("disabled");
        assert!(!p.enabled(), "disabled after disable");
        apply("plugin-unload", "thesaurus", &mut ctx()).expect("unloaded");
        let e = apply("plugin-open", "thesaurus", &mut ctx()).expect_err("refused while unloaded");
        assert!(e.contains("unloaded"), "{e}");
        apply("plugin-load", "thesaurus", &mut ctx()).expect("reloaded");
        apply("plugin-enable", "thesaurus", &mut ctx()).expect("enabled again");
        apply("plugin-open", "thesaurus", &mut ctx()).expect("opened after reload");
        assert_eq!(plugin_registry::last_opened(), Some("thesaurus"));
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

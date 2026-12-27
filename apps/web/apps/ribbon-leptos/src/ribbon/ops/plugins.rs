//! Plugins ops (`ribbon::ops`): the plugins FAMILY's engine ops — `plugin-list`, `plugin-open`,
//! `plugin-toggle`, `plugin-enable`, `plugin-disable`, `plugin-load`, `plugin-unload`.
//!
//! The engine side of the family is `wo_renderer_wasm::ops::plugins`
//! (`core/crates/wo-renderer-wasm/src/ops/plugins.rs`), which drives the plugin registry
//! (`src/plugins/` — id, name, kind, enabled flag, an honest `run` stub). This module is the
//! ribbon twin: [`OWNED`] is EXACTLY the engine family's `OPS` list (pinned by a test), and
//! [`exec`] runs the same op through `Doc::structure_value` — the real engine round-trip —
//! then says what the registry now says (list/enable/disable state read straight back from
//! `plugin_registry`, one wasm call, no network).
//!
//! The Plugins TAB's 12 controls (`pluginManager`, `ocr`, … — the registry IDS as command
//! names) stay hosted by `tools.rs` (PLUGINS-HOST), which itself drives this family's
//! `plugin-open`/`plugin-toggle`. This module owns the family OPS as first-class ribbon
//! commands, so the dispatch table (`ops::MODULES`) has one row per family — like every other
//! family file in `ops/`.
//!
//! Honesty: the engine's refusals pass through VERBATIM (`no plugin known by the id …`,
//! `which plugin? …`, `… is unloaded …`) — never a fake `Ok`. A command this module does not
//! own answers `None`, which falls through to lib.rs's honest `"(not available — <reason>)"`
//! path — the fallback a plugin without a web build still gets. And every opened plugin's
//! status carries its registry `run` stub, the sentence that names exactly what is and is not
//! wired (`no recognizer is wired`, …) — the plugin's panel is the real UI, no cloud service.

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use wo_renderer_wasm::ops::plugin_registry;

/// The command names this module answers through [`exec`] — the plugins family's engine ops
/// ([`wo_renderer_wasm::ops::plugins::OPS`], pinned 1:1 by a test). Everything else is `None` —
/// the engine, the other modules and the UNAVAILABLE register own their own names, disjoint by
/// contract (asserted in `ops::tests`).
pub const OWNED: &[&str] = &[
    "plugin-list",
    "plugin-open",
    "plugin-toggle",
    "plugin-enable",
    "plugin-disable",
    "plugin-load",
    "plugin-unload",
];

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    let op = cmd.command;
    if !owns(op) {
        return None;
    }
    // `Cmd.value` is the plugin id the op applies to (`plugin-enable` + `ocr`); `plugin-list`
    // takes none. Trimmed like every engine-side op does (`plugins::apply`).
    let id = cmd.value.as_deref().unwrap_or("").trim();
    Some(run(op, id, ui))
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// Run one op through the ENGINE (`Doc::structure_value` → `ops::plugins::apply`) and say what
/// the registry says afterwards. The engine's `Err` IS the answer — passed through verbatim.
fn run(op: &str, id: &str, ui: &Ui) -> Result<String, String> {
    match op {
        // `plugin-list` is an engine no-op Ok (the registry is read straight back here).
        "plugin-list" => {
            ui.doc().structure_value(op, "")?;
            Ok(list_status())
        }
        "plugin-open" => {
            ui.doc().structure_value(op, id)?;
            Ok(open_status(id))
        }
        // The enable/disable switch: toggle flips, enable/disable set the named state.
        "plugin-toggle" | "plugin-enable" | "plugin-disable" => {
            ui.doc().structure_value(op, id)?;
            Ok(state_status(op, id))
        }
        // The availability half of the lifecycle (an unloaded plugin refuses to open).
        "plugin-load" | "plugin-unload" => {
            ui.doc().structure_value(op, id)?;
            Ok(service_status(op, id))
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        _ => Err(format!("internal: `{op}` is owned but not dispatched")),
    }
}

// ── the status texts (registry-read, honest) ─────────────────────────────────────────────────

/// `plugin-list`: the registry's size and how many entries are enabled, read straight back.
fn list_status() -> String {
    let plugins = plugin_registry::plugins();
    let enabled = plugins.iter().filter(|p| p.enabled()).count();
    format!(
        "plugin-list ok ({} plugins registered — {enabled} enabled)",
        plugins.len()
    )
}

/// `plugin-open`: names the registry entry — including its `run` stub, the honest sentence
/// about what the plugin does and does not have a web build for.
fn open_status(id: &str) -> String {
    match plugin_registry::plugin(id) {
        Some(p) => format!("plugin-open ok ({id} — {} — {})", p.name(), p.run()),
        None => format!("plugin-open ok ({id})"),
    }
}

/// The enable/disable ops: the flag's new state, read straight back from the registry.
fn state_status(op: &str, id: &str) -> String {
    match plugin_registry::plugin(id) {
        Some(p) => format!(
            "{op} ok ({id} is {})",
            if p.enabled() { "enabled" } else { "disabled" }
        ),
        None => format!("{op} ok"),
    }
}

/// The load/unload ops: whether the id is in service (an unloaded plugin refuses to open).
fn service_status(op: &str, id: &str) -> String {
    if op == "plugin-load" {
        format!("plugin-load ok ({id} is in service)")
    } else {
        format!("plugin-unload ok ({id} is out of service — opening it now refuses)")
    }
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    // The family has no panel of its own: the manager/plugin panels the TAB opens are
    // `tools.rs`'s `#ops-plugins` (PLUGINS-HOST). This module is dispatch only.
    view! { <div class="ops-panel" id="ops-plugin-ops"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::control::Pressed;
    use crate::ribbon::engine::Doc;

    /// A live UI on a real document (leaked so its handle outlives the `Ui`), like the other
    /// modules' host tests. The engine refuses ops on an EMPTY body, so a real doc it is.
    fn ui() -> Ui {
        let d = Box::leak(Box::new(
            Doc::open(crate::BLANK_DOCX).expect("open the blank docx"),
        ));
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }

    fn cmd(command: &'static str, value: Option<&str>) -> Cmd {
        Cmd {
            id: "",
            command,
            value: value.map(str::to_string),
        }
    }

    fn enabled_count() -> usize {
        plugin_registry::plugins()
            .iter()
            .filter(|p| p.enabled())
            .count()
    }

    /// THE DISPATCH MAPPING: `ops::MODULES` routes every name in [`OWNED`] to exactly this
    /// module's `exec` (one claimant, this function), and `exec` answers them all (`Some`).
    /// The 12 plugin CONTROL names stay `tools.rs`'s — not ours.
    #[test]
    fn the_registry_routes_the_family_to_this_module() {
        for op in OWNED {
            let claimants: Vec<_> = crate::ribbon::ops::MODULES
                .iter()
                .filter(|(owned, _)| owned.contains(op))
                .collect();
            assert_eq!(
                claimants.len(),
                1,
                "`{op}` must be claimed by exactly one registry row"
            );
            let (_, registered) = claimants[0];
            let expected = exec as fn(&Cmd, &Ui) -> Option<Result<String, String>>;
            assert_eq!(
                *registered, expected,
                "`{op}` must dispatch to plugins::exec, not another module"
            );
            // And the command is answered (`plugin-list` Ok; the rest Err on a blank id —
            // still `Some`: the module owns it).
            assert!(
                exec(&cmd(op, None), &ui()).is_some(),
                "`{op}` is answered by this module"
            );
        }
        for foreign in ["pluginManager", "ocr", "bold", "plugin", ""] {
            assert!(
                exec(&cmd(foreign, None), &ui()).is_none(),
                "`{foreign}` is not this module's (it must fall through honestly)"
            );
        }
    }

    /// [`OWNED`] is EXACTLY the engine family's op list — the ribbon twin of
    /// `wo_renderer_wasm::ops::plugins::OPS`, no more, no less, no duplicates.
    #[test]
    fn owned_is_exactly_the_engine_family_ops() {
        let engine = wo_renderer_wasm::ops::plugins::OPS;
        assert_eq!(OWNED.len(), engine.len(), "same op count as the engine");
        for op in engine {
            assert!(owns(op), "`{op}`: the engine family op must be owned here");
        }
        for op in OWNED {
            assert!(
                engine.contains(op),
                "`{op}`: owned here but not an engine family op"
            );
        }
        let mut sorted = OWNED.to_vec();
        sorted.sort_unstable();
        let len = sorted.len();
        sorted.dedup();
        assert_eq!(sorted.len(), len, "a command owned twice");
    }

    /// `plugin-enable`/`plugin-disable` drive the ENGINE registry flag (absolute states,
    /// idempotent) and the status says the flag's new value; unknown and blank ids get the
    /// engine's honest refusal, verbatim — never a fake `Ok`, never the op name first.
    #[test]
    fn enable_and_disable_drive_the_engine_registry_flag() {
        let p = plugin_registry::plugin("mendeley").expect("registered");
        let out = exec(&cmd("plugin-enable", Some(" mendeley ")), &ui())
            .unwrap()
            .expect("enabled");
        assert!(p.enabled(), "the engine flag is on after plugin-enable");
        assert!(out.contains("mendeley is enabled"), "{out}");
        exec(&cmd("plugin-enable", Some("mendeley")), &ui())
            .unwrap()
            .expect("enable is idempotent");
        assert!(p.enabled(), "still on after a second enable");
        let out = exec(&cmd("plugin-disable", Some("mendeley")), &ui())
            .unwrap()
            .expect("disabled");
        assert!(!p.enabled(), "the engine flag is off after plugin-disable");
        assert!(out.contains("mendeley is disabled"), "{out}");
        let e = exec(&cmd("plugin-disable", Some("ghost")), &ui())
            .unwrap()
            .expect_err("refused");
        assert_eq!(e, "no plugin known by the id `ghost`");
        let e = exec(&cmd("plugin-enable", Some("  ")), &ui())
            .unwrap()
            .expect_err("refused");
        assert!(e.starts_with("which plugin?"), "{e}");
    }

    /// `plugin-list` runs the engine op (a no-op Ok — the registry is read straight back) and
    /// lists the registry size with the enabled count.
    #[test]
    fn plugin_list_lists_the_registry() {
        let n = plugin_registry::plugins().len();
        let before = enabled_count();
        let out = exec(&cmd("plugin-list", None), &ui())
            .unwrap()
            .expect("listed");
        let after = enabled_count();
        let expected =
            |enabled: usize| format!("plugin-list ok ({n} plugins registered — {enabled} enabled)");
        assert!(
            out == expected(before) || out == expected(after),
            "{out} does not match the registry ({before}..{after} enabled)"
        );
    }

    /// `plugin-open` runs the engine op (the session's open plugin is recorded) and the status
    /// carries the entry's `run` stub — the honest "no web build for X" sentence. Unknown ids
    /// pass the engine's refusal through verbatim.
    #[test]
    fn plugin_open_runs_the_engine_op_and_passes_refusals_through() {
        let out = exec(&cmd("plugin-open", Some("ocr")), &ui())
            .unwrap()
            .expect("opened");
        assert_eq!(plugin_registry::last_opened(), Some("ocr"));
        let p = plugin_registry::plugin("ocr").expect("registered");
        assert!(out.contains(p.run()), "{out}");
        assert!(p.wired(), "ocr is one of the wired AI plugins");
        assert!(out.contains("vision model"), "{out}");
        let e = exec(&cmd("plugin-open", Some("ghost")), &ui())
            .unwrap()
            .expect_err("refused");
        assert_eq!(e, "no plugin known by the id `ghost`");
        assert!(!e.starts_with("plugin-open"), "{e}");
    }

    /// `plugin-unload`/`plugin-load` relay the engine's availability lifecycle: while
    /// unloaded, `plugin-open` honestly refuses (the engine rule), and after `plugin-load`
    /// it opens again.
    #[test]
    fn load_and_unload_relay_the_engine_lifecycle() {
        let out = exec(&cmd("plugin-unload", Some("speech")), &ui())
            .unwrap()
            .expect("unloaded");
        assert!(out.contains("out of service"), "{out}");
        let e = exec(&cmd("plugin-open", Some("speech")), &ui())
            .unwrap()
            .expect_err("refused while unloaded");
        assert!(e.contains("unloaded"), "{e}");
        let out = exec(&cmd("plugin-load", Some("speech")), &ui())
            .unwrap()
            .expect("loaded");
        assert!(out.contains("in service"), "{out}");
        let out = exec(&cmd("plugin-open", Some("speech")), &ui())
            .unwrap()
            .expect("opened again");
        assert!(out.contains("speech"), "{out}");
    }

    /// `plugin-toggle` flips the registry flag and the status says the new state.
    #[test]
    fn plugin_toggle_flips_the_flag_and_says_the_new_state() {
        let p = plugin_registry::plugin("translator").expect("registered");
        // Absolute start: off (the registry defaults to off, but other tests share the flags).
        if p.enabled() {
            p.toggle();
        }
        let out = exec(&cmd("plugin-toggle", Some("translator")), &ui())
            .unwrap()
            .expect("toggled");
        assert!(p.enabled(), "on after the flip");
        assert!(out.contains("translator is enabled"), "{out}");
        let out = exec(&cmd("plugin-toggle", Some("translator")), &ui())
            .unwrap()
            .expect("toggled back");
        assert!(!p.enabled(), "off after the second flip");
        assert!(out.contains("translator is disabled"), "{out}");
    }
}

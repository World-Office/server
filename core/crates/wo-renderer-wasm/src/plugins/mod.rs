//! The plugin host — the engine's registry of editor plugins and their lifecycle.
//!
//! A plugin is one registry entry: the id the ribbon routes a control to (the command name a
//! Plugins-tab control dispatches), a display name, a kind, an enabled flag and a `run` stub
//! (what the editor faithfully says/does when the plugin is opened — the plugin's panel is the
//! real UI, no cloud service is called). The registry is the host for the 12 plugin controls
//! of the Plugins tab: `plugin-manager`, `background-plugins`, `photo-editor`, `youtube`,
//! `ocr`, `translator`, `mendeley`, `thesaurus`, `highlight-code`, `zotero`, `speech` and
//! `speech-input`.
//!
//! The engine ops that drive the lifecycle live in `crate::ops::plugins` (`plugin-open`,
//! `plugin-toggle`, `plugin-list`); this module is the state they read and write. The ribbon
//! reads the registry straight (same wasm module — one function call) to render the plugin
//! manager and the per-plugin panels.
//!
//! State rules: `enabled` is an `AtomicBool` inside each static entry (wasm is single-threaded;
//! the host tests use the same primitives), and the session's *active* plugin is a thread-local
//! (`last_opened`). No network, no files, no server — the lifecycle is in-process state only.

use std::sync::atomic::{AtomicBool, Ordering};

/// What a plugin is for — the manager groups the registry by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginKind {
    /// The manager itself (lists and toggles the other plugins).
    Manager,
    /// Runs in the background (background add-ins and services).
    Background,
    /// Edits media inside the document (photo editor).
    Editor,
    /// Embeds or fetches online media (YouTube).
    Media,
    /// Analyses the document (OCR, speech input).
    Analysis,
    /// Translates between languages (translator).
    Translation,
    /// Citations and references (Mendeley, Zotero).
    Reference,
    /// Writing aids (thesaurus, code highlighting, speech).
    Writing,
}

impl PluginKind {
    /// The manager's human label for the kind.
    pub fn label(self) -> &'static str {
        match self {
            PluginKind::Manager => "Manager",
            PluginKind::Background => "Background",
            PluginKind::Editor => "Editor",
            PluginKind::Media => "Media",
            PluginKind::Analysis => "Analysis",
            PluginKind::Translation => "Translation",
            PluginKind::Reference => "Reference",
            PluginKind::Writing => "Writing",
        }
    }
}

/// A registered plugin: a read-only id/name/kind, a `run` stub, a mutable enabled flag
/// (atomic — the entries live in a `static`) and the WIRED mark (the panel has a real web
/// build behind it — the AI plugins answer through `POST /ai/generate`).
#[derive(Debug)]
pub struct Plugin {
    id: &'static str,
    name: &'static str,
    kind: PluginKind,
    run: fn() -> &'static str,
    wired: bool,
    enabled: AtomicBool,
}

impl Plugin {
    /// The ribbon command this plugin answers (its registry id).
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// The display name shown in the manager and the plugin's panel.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What the plugin is for (the manager groups by this).
    pub fn kind(&self) -> PluginKind {
        self.kind
    }

    /// The lifecycle flag: `true` when the plugin manager's switch is on.
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Flip [`Plugin::enabled`]; returns the new value (the plugin manager's switch).
    pub fn toggle(&self) -> bool {
        let next = !self.enabled();
        self.enabled.store(next, Ordering::Relaxed);
        next
    }

    /// The plugin's `run` stub: what the editor does when a user opens it. For a WIRED plugin
    /// it names the real action; an unwired one names exactly what is and is not wired.
    pub fn run(&self) -> &'static str {
        (self.run)()
    }

    /// Whether the plugin's panel carries a REAL action. `false` = the manager lists the
    /// plugin `unavailable` and the panel's stub sentence names the gap — never a fake live.
    pub fn wired(&self) -> bool {
        self.wired
    }

    /// A registry literal (an UNWIRED plugin — the honest default).
    const fn new(
        id: &'static str,
        name: &'static str,
        kind: PluginKind,
        run: fn() -> &'static str,
    ) -> Self {
        Self {
            id,
            name,
            kind,
            run,
            wired: false,
            enabled: AtomicBool::new(false),
        }
    }

    /// A registry literal for a WIRED plugin — the panel's action really runs (the AI
    /// plugins: translator, thesaurus, ocr, all through `POST /ai/generate`).
    const fn wired_new(
        id: &'static str,
        name: &'static str,
        kind: PluginKind,
        run: fn() -> &'static str,
    ) -> Self {
        Self {
            id,
            name,
            kind,
            run,
            wired: true,
            enabled: AtomicBool::new(false),
        }
    }
}

/// The registry — one entry per plugin control of the Plugins tab, each id the command the
/// control dispatches. A new plugin is a new literal here and a `run` stub of its own.
static PLUGINS: [Plugin; 12] = [
    Plugin::new(
        "pluginManager",
        "Plugin Manager",
        PluginKind::Manager,
        || "lists every registered plugin with its enable/disable switch",
    ),
    Plugin::new(
        "backgroundPlugins",
        "Background Plugins",
        PluginKind::Background,
        || "opens the background-plugins panel — no background add-in service is wired",
    ),
    Plugin::new("photoEditor", "Photo Editor", PluginKind::Editor, || {
        "edits a picture in place — the editor panel (no image filters are wired)"
    }),
    Plugin::new("youtube", "YouTube", PluginKind::Media, || {
        "embeds a YouTube video — the media panel (embedding is a read-only preview)"
    }),
    Plugin::wired_new("ocr", "OCR", PluginKind::Analysis, || {
        "reads the picture at the selection through the vision model (/ai/generate)"
    }),
    Plugin::wired_new("translator", "Translator", PluginKind::Translation, || {
        "translates the selection through /ai/generate (the litellm gateway)"
    }),
    Plugin::new("mendeley", "Mendeley", PluginKind::Reference, || {
        "queries your Mendeley library — the reference panel (no cloud library is wired)"
    }),
    Plugin::wired_new("thesaurus", "Thesaurus", PluginKind::Writing, || {
        "finds synonyms for the word at the selection (/ai/generate) and applies the pick"
    }),
    Plugin::new(
        "highlightCode",
        "Code Highlighter",
        PluginKind::Writing,
        || "highlights source code — the code panel (the engine stores highlight, not lexing)",
    ),
    Plugin::new("zotero", "Zotero", PluginKind::Reference, || {
        "inserts a Zotero citation — the citation panel (no citation library is wired)"
    }),
    Plugin::new("speech", "Speech", PluginKind::Writing, || {
        "reads the document aloud — the speech panel (no speech engine is wired)"
    }),
    Plugin::new("speechInput", "Dictate", PluginKind::Analysis, || {
        "types what you say — the dictate panel (no speech recognizer is wired)"
    }),
];

/// Every registered plugin, registry order.
pub fn plugins() -> &'static [Plugin] {
    &PLUGINS
}

/// The registered plugin whose id is `id`, if any (`id` is the ribbon command it answers).
pub fn plugin(id: &str) -> Option<&'static Plugin> {
    PLUGINS.iter().find(|p| p.id == id)
}

thread_local! {
    /// The plugin the session has open (the panel that is showing); `None` = none.
    static LAST_OPENED: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Record `id` as the session's open plugin and return its entry; `None` for an unknown id
/// (nothing is recorded then).
pub fn open(id: &str) -> Option<&'static Plugin> {
    let p = plugin(id)?;
    LAST_OPENED.with(|c| c.set(Some(p.id())));
    Some(p)
}

/// The id of the plugin currently open (the panel showing), if any.
pub fn last_opened() -> Option<&'static str> {
    LAST_OPENED.with(|c| c.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every one of the 12 plugin controls has exactly one registry entry, each with a display
    /// name and a run stub.
    #[test]
    fn the_registry_holds_every_plugin_control_once() {
        assert_eq!(PLUGINS.len(), 12);
        let mut ids: Vec<&str> = PLUGINS.iter().map(Plugin::id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PLUGINS.len(), "registered ids are unique");
        for id in [
            "pluginManager",
            "backgroundPlugins",
            "photoEditor",
            "youtube",
            "ocr",
            "translator",
            "mendeley",
            "thesaurus",
            "highlightCode",
            "zotero",
            "speech",
            "speechInput",
        ] {
            assert!(plugin(id).is_some(), "`{id}` is registered");
        }
        for p in &PLUGINS {
            assert!(!p.name().is_empty(), "{}: a display name", p.id());
            assert!(!p.run().is_empty(), "{}: a run stub", p.id());
            assert!(!p.kind().label().is_empty(), "{}: a kind label", p.id());
        }
    }

    /// Lookup answers registered ids and misses everything else.
    #[test]
    fn lookup_finds_registered_ids_only() {
        assert_eq!(plugin("ocr").map(Plugin::id), Some("ocr"));
        assert_eq!(
            plugin("pluginManager").map(Plugin::name),
            Some("Plugin Manager")
        );
        assert!(plugin("").is_none());
        assert!(plugin("nope").is_none());
        assert_eq!(plugins().len(), 12);
    }

    /// toggle flips the lifecycle flag and reports the new value — the manager's switch.
    #[test]
    fn toggle_flips_enabled_and_reports_the_new_value() {
        let p = plugin("mendeley").expect("registered");
        let before = p.enabled();
        assert_eq!(p.toggle(), !before);
        assert_eq!(p.enabled(), !before);
        assert_eq!(p.toggle(), before);
        assert_eq!(p.enabled(), before);
    }

    /// open records the session's active plugin and refuses unknown ids without recording.
    #[test]
    fn open_records_the_active_plugin() {
        assert!(open("zotero").is_some());
        assert_eq!(last_opened(), Some("zotero"));
        assert!(open("does-not-exist").is_none());
        assert_eq!(
            last_opened(),
            Some("zotero"),
            "a refused open changes nothing"
        );
        // A blank id is an unknown id too.
        assert!(open("").is_none());
    }

    /// The WIRED mark: the AI plugins (translator, thesaurus, ocr — the panels with a real
    /// `/ai/generate` action behind them) are wired; every external-surface plugin stays
    /// honestly unwired. The wired entries' run stubs name the real action, never a stale
    /// "no … is wired" sentence.
    #[test]
    fn the_ai_plugins_are_wired_and_the_rest_honest() {
        for id in ["translator", "thesaurus", "ocr"] {
            let p = plugin(id).expect("registered");
            assert!(p.wired(), "`{id}` carries the wired mark");
            assert!(
                p.run().contains("/ai/generate") || p.run().contains("vision model"),
                "`{id}`: the run stub names the real action — {}",
                p.run()
            );
            assert!(!p.run().contains("no translation service"), "{}", p.run());
            assert!(!p.run().contains("no synonym model"), "{}", p.run());
            assert!(!p.run().contains("no recognizer"), "{}", p.run());
        }
        for id in [
            "pluginManager",
            "backgroundPlugins",
            "photoEditor",
            "youtube",
            "mendeley",
            "highlightCode",
            "zotero",
            "speech",
            "speechInput",
        ] {
            let p = plugin(id).expect("registered");
            assert!(!p.wired(), "`{id}` must stay honestly unwired");
        }
        // The count is the manager's live listing floor (X5): exactly the three AI plugins.
        assert_eq!(plugins().iter().filter(|p| p.wired()).count(), 3);
    }
}

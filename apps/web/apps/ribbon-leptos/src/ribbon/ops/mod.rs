//! Ribbon commands beyond the engine's formatting/structure ops (`engine::Doc::exec`). One module
//! per independently buildable feature (a ribbon area or a slice of one); each owns a DISJOINT set
//! of command names and answers `None` for anything
//! else, so modules can be built in parallel without touching shared files. `lib.rs` asks here
//! FIRST (ADR-F3): the engine answers only a name no module owns, and its `Ok(None)` falls
//! through to lib.rs's final arm, which consults [`UNAVAILABLE`] for the honest reason.
//!
//! Module contract — exactly two items per module:
//! * `pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>>` — `Some` means the
//!   module owns the command; the string is the human `#status` text. `Ok` must be TRUE (the
//!   engine call really happened / the view really changed); what the engine cannot do is
//!   reported as `Err("… engine has no … op")`, never as a fake success.
//! * `#[component] pub fn Panel(ui: Ui) -> impl IntoView` — the module's DOM (may be empty).
//!
//! Gates judge pixels and the engine (`window.woProbe`), not the status text.
pub mod ai;
pub mod chart;
pub mod clipboard;
pub mod cloud;
pub mod columns;
pub mod coedit;
pub mod comments;
pub mod docclient;
pub mod fields;
pub mod file;
pub mod find_replace;
pub mod font;
pub mod headers;
pub mod hyphenation;
pub mod insert_text;
pub mod lang;
pub mod links;
pub mod list_settings;
pub mod marks;
pub mod multipage;
pub mod navigation;
pub mod notes;
// The family file is `page-decor.rs` (a module name cannot carry a hyphen — the `#[path]`
// keeps the file name the family gate and the scope spell).
#[path = "page-decor.rs"]
pub mod page_decor;
pub mod page_setup;
pub mod para_deco;
pub mod para_text;
pub mod paragraph;
pub mod plugins;
pub mod presence;
pub mod review;
pub mod revisions;
pub mod ruler;
pub mod shapes;
pub mod spell;
pub mod structure;
pub mod text_to_table;
pub mod theme;
pub mod toc;
pub mod tools;
pub mod view;

use crate::editor::PageView;
use crate::ribbon::control::{Cmd, Pressed};
use crate::ribbon::engine::Doc;
use crate::ribbon::{context_menu, sidebar};
use leptos::prelude::*;

/// Everything a module may touch. `Copy`; all fields are signals or handles.
#[derive(Clone, Copy)]
pub struct Ui {
    /// Engine document handle (`Doc::from_handle`).
    pub doc: u32,
    pub view: PageView,
    /// ids of toggled ribbon buttons, as reported by the engine.
    pub pressed: Pressed,
    pub status: RwSignal<String>,
}

impl Ui {
    pub fn doc(&self) -> Doc {
        Doc::from_handle(self.doc)
    }
    /// Apply what every mutating engine call returns (the new layout JSON), sync the ribbon and
    /// put the keyboard back in the editor. The one way a module lands a document change.
    pub fn refresh(&self, layout: &str) {
        self.view.refresh(&self.pressed, &self.doc(), layout);
        crate::editor::focus_input();
    }
}

/// The dispatch registry: every ribbon module's OWNED command names paired with its `exec`.
/// Table order IS the precedence order — the first entry whose OWNED lists the command answers
/// it (`exec` below walks the table in order, so this is the old or_else chain, flattened).
/// Each module declares `pub const OWNED: &[&str]` next to its `exec`; the sets are disjoint by
/// contract (asserted in `tests`), so at most one entry matches a command. A new module joins by
/// adding ONE row here — the file, the `mod` line and this table (no chain edits).
///
/// `lib.rs` asks this BEFORE the engine: a module may own a name the engine could also apply
/// (`lineSpacing`, `fontSize`) when it has more to say than the engine's generic `ok` — the
/// sanctioned overlaps are exactly [`ENGINE_OVERLAP`], nothing else may shadow the engine.
pub static MODULES: &[(&[&str], fn(&Cmd, &Ui) -> Option<Result<String, String>>)] = &[
    (ai::OWNED, ai::exec),
    (chart::OWNED, chart::exec),
    (clipboard::OWNED, clipboard::exec),
    (find_replace::OWNED, find_replace::exec),
    (page_setup::OWNED, page_setup::exec),
    (para_deco::OWNED, para_deco::exec),
    (para_text::OWNED, para_text::exec),
    (links::OWNED, links::exec),
    (list_settings::OWNED, list_settings::exec),
    (font::OWNED, font::exec),
    (marks::OWNED, marks::exec),
    (multipage::OWNED, multipage::exec),
    (navigation::OWNED, navigation::exec),
    (paragraph::OWNED, paragraph::exec),
    (structure::OWNED, structure::exec),
    (theme::OWNED, theme::exec),
    (review::OWNED, review::exec),
    (ruler::OWNED, ruler::exec),
    (insert_text::OWNED, insert_text::exec),
    (tools::OWNED, tools::exec),
    (plugins::OWNED, plugins::exec),
    (view::OWNED, view::exec),
    (comments::OWNED, comments::exec),
    (revisions::OWNED, revisions::exec),
    (fields::OWNED, fields::exec),
    (toc::OWNED, toc::exec),
    (notes::OWNED, notes::exec),
    (headers::OWNED, headers::exec),
    (columns::OWNED, columns::exec),
    (hyphenation::OWNED, hyphenation::exec),
    (lang::OWNED, lang::exec),
    (page_decor::OWNED, page_decor::exec),
    (shapes::OWNED, shapes::exec),
    (spell::OWNED, spell::exec),
    (file::OWNED, file::exec),
    (cloud::OWNED, cloud::exec),
    (text_to_table::OWNED, text_to_table::exec),
];

/// First module whose OWNED lists the command wins — a lookup over [`MODULES`] in table order.
///
/// Command names are disjoint by contract (`tests`), so at most one entry matches and this is
/// behavior-for-behavior the old or_else chain: same winner, same `None` fallthrough to `lib.rs`
/// (which then consults [`UNAVAILABLE`] for the honest reason). A row here is the module's OWNED
/// constant next to its `exec`, so the table cannot drift from the files it dispatches to.
pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    MODULES
        .iter()
        .find(|(owned, _)| owned.contains(&cmd.command))
        .and_then(|(_, exec)| exec(cmd, ui))
}

/// The register of ribbon commands nothing can answer yet — each with its honest reason.
///
/// `lib.rs`'s final arm (`Ok(None)` from the engine, `None` from every module) looks the command
/// up here and reports `"<command> (not available — <reason>)"` instead of the old dead
/// `"<command> (not an engine op yet)"`: a user clicking *Insert > SmartArt* deserves to learn
/// the plugin has no web build for it, not that the ribbon forgot the command. Sorted by
/// command name (`reason` binary-searches it; asserted in the tests). The register is exactly
/// the sweep's dead set minus what the alive families (page setup, structure, insert-text,
/// shapes, charts, plugins, …) made theirs — a command that comes alive must leave this table
/// in the same commit (the sweep gate fails otherwise).
pub const UNAVAILABLE: &[(&str, &str)] = &[
    ("aboutProduct", "the editor has no About dialog"),
    (
        "formattingAsStyle",
        "the engine has no create-style-from-formatting op",
    ),
    ("printSelection", "the engine has no print op"),
    // The cloud-spec `share` (CR-COMMANDS): the editor cannot share — the docserver exposes
    // no share endpoint (core/crates/wo-docserver has none) and sharing belongs to the WOPI
    // host. cloud::OWNED answers the dispatch with this honest Err; the row keeps the reason
    // on the register so the fallback says the same thing (the alive commands save/download/
    // openHistory are NOT here — an alive command must leave UNAVAILABLE).
    (
        "share",
        "sharing belongs to the WOPI host (OpenCloud) — the editor and the docserver have no share endpoint",
    ),
];

pub fn reason(command: &str) -> Option<&'static str> {
    UNAVAILABLE
        .binary_search_by_key(&command, |e| e.0)
        .ok()
        .map(|i| UNAVAILABLE[i].1)
}

/// Every module's DOM, mounted once by `App`. A module's panel is its own business.
#[component]
pub fn Panels(ui: Ui) -> impl IntoView {
    view! {
        <ai::Panel ui/>
        <chart::Panel ui/>
        <clipboard::Panel ui/>
        <find_replace::Panel ui/>
        <font::Panel ui/>
        <marks::Panel ui/>
        <multipage::Panel ui/>
        <navigation::Panel ui/>
        <paragraph::Panel ui/>
        <structure::Panel ui/>
        <theme::Panel ui/>
        <review::Panel ui/>
        <ruler::Panel ui/>
        <page_setup::Panel ui/>
        <para_deco::Panel ui/>
        <para_text::Panel ui/>
        <links::Panel ui/>
        <list_settings::Panel ui/>
        <tools::Panel ui/>
        <plugins::Panel ui/>
        <insert_text::Panel ui/>
        <view::Panel ui/>
        <comments::Panel ui/>
        <revisions::Panel ui/>
        <fields::Panel ui/>
        <toc::Panel ui/>
        <notes::Panel ui/>
        <headers::Panel ui/>
        <columns::Panel ui/>
        <hyphenation::Panel ui/>
        <lang::Panel ui/>
        <page_decor::Panel ui/>
        <shapes::Panel ui/>
        <spell::Panel ui/>
        <file::Panel ui/>
        <cloud::Panel ui/>
        <text_to_table::Panel ui/>
        // The OO-equivalent surfaces (PARITY-CONTEXT-SIDEBAR): the document right-click menu
        // and the comments/stats sidebar, both fixed-position — DOM order is irrelevant.
        <context_menu::ContextMenu ui/>
        <sidebar::SidebarPanel ui/>
        // The ONE modal dialog host (ribbon::dialog) — every depth dialog renders through it.
        <crate::ribbon::dialog::DialogHost ui/>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::commands::{command_to_format, structure_op_for_command};
    use crate::types::Kind;

    /// True when the ENGINE answers the command (`Doc::exec`): undo/redo, a formatting op or a
    /// structure op. Derived from `commands.rs`, so a new engine op needs no edit here.
    fn is_engine_op(c: &str) -> bool {
        c == "undo"
            || c == "redo"
            || structure_op_for_command(c).is_some()
            || command_to_format(c, Some("x")).is_some()
            || command_to_format(c, None).is_some()
    }

    /// The commands the engine answers BEFORE any module is asked (`Doc::exec`) — the spec
    /// commands filtered through [`is_engine_op`].
    fn engine_commands() -> Vec<&'static str> {
        let mut v: Vec<&'static str> = spec_commands()
            .into_iter()
            .filter(|c| is_engine_op(c))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn module_sets() -> Vec<(&'static str, &'static [&'static str])> {
        vec![
            ("ai", ai::OWNED),
            ("chart", chart::OWNED),
            ("clipboard", clipboard::OWNED),
            ("find_replace", find_replace::OWNED),
            ("page_setup", page_setup::OWNED),
            ("para_deco", para_deco::OWNED),
            ("para_text", para_text::OWNED),
            ("links", links::OWNED),
            ("list_settings", list_settings::OWNED),
            ("font", font::OWNED),
            ("marks", marks::OWNED),
            ("multipage", multipage::OWNED),
            ("navigation", navigation::OWNED),
            ("insert_text", insert_text::OWNED),
            ("paragraph", paragraph::OWNED),
            ("structure", structure::OWNED),
            ("theme", theme::OWNED),
            ("review", review::OWNED),
            ("ruler", ruler::OWNED),
            ("tools", tools::OWNED),
            ("plugins", plugins::OWNED),
            ("view", view::OWNED),
            ("comments", comments::OWNED),
            ("revisions", revisions::OWNED),
            ("fields", fields::OWNED),
            ("toc", toc::OWNED),
            ("notes", notes::OWNED),
            ("headers", headers::OWNED),
            ("columns", columns::OWNED),
            ("hyphenation", hyphenation::OWNED),
            ("lang", lang::OWNED),
            ("page_decor", page_decor::OWNED),
            ("shapes", shapes::OWNED),
            ("spell", spell::OWNED),
            ("file", file::OWNED),
            ("cloud", cloud::OWNED),
            ("text_to_table", text_to_table::OWNED),
        ]
    }

    #[test]
    fn module_command_sets_are_pairwise_disjoint() {
        let sets = module_sets();
        for (i, (na, a)) in sets.iter().enumerate() {
            for (nb, b) in sets.iter().skip(i + 1) {
                let dup: Vec<_> = a.iter().filter(|c| b.contains(c)).collect();
                assert!(
                    dup.is_empty(),
                    "modules `{na}` and `{nb}` both own {dup:?} — ownership must be disjoint (ADR-F3)"
                );
            }
        }
    }

    /// The ONLY command names a module may own that the engine could apply too. Each has a
    /// reason; add here only with one (ADR-F3).
    const ENGINE_OVERLAP: &[(&str, &str)] = &[
        ("font", "fontSize"),   // says the size in pt; the engine says `fontSize ok`
        ("font", "fontFamily"), // says which embedded face / fallback actually rendered
        ("font", "textColor"),  // opens the colour panel on a value-less click
        ("font", "highlight"),  // ditto; says rendered vs stored
        ("paragraph", "lineSpacing"), // says the factor; the engine says `lineSpacing ok`
    ];

    #[test]
    fn only_sanctioned_names_shadow_the_engine() {
        let engine = engine_commands();
        for (name, owned) in module_sets() {
            for c in owned.iter().filter(|c| engine.contains(c)) {
                assert!(
                    ENGINE_OVERLAP.contains(&(name, *c)),
                    "module `{name}` owns `{c}` which the engine also answers — add it to ENGINE_OVERLAP with a reason, or stop owning it (ADR-F3)"
                );
            }
        }
        // And every sanctioned overlap is real (no stale entries).
        for (name, c) in ENGINE_OVERLAP {
            assert!(
                module_sets()
                    .iter()
                    .any(|(n, o)| n == name && o.contains(c)),
                "ENGINE_OVERLAP lists {name}/{c} but that module does not own it"
            );
            assert!(
                engine.contains(c),
                "ENGINE_OVERLAP {name}/{c} is not an engine command"
            );
        }
    }

    #[test]
    fn every_owned_set_is_unique() {
        for (name, owned) in module_sets() {
            let mut sorted = owned.to_vec();
            sorted.sort_unstable();
            assert_eq!(sorted.len(), owned.len(), "`{name}`: a command owned twice");
        }
    }

    /// The UNAVAILABLE register is sorted (reason() binary-searches it) with no duplicate command.
    #[test]
    fn unavailable_register_is_sorted_and_unique() {
        let mut sorted: Vec<&str> = UNAVAILABLE.iter().map(|e| e.0).collect();
        let len = sorted.len();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            len,
            "a command is registered UNAVAILABLE twice"
        );
        assert_eq!(
            sorted,
            UNAVAILABLE.iter().map(|e| e.0).collect::<Vec<_>>(),
            "UNAVAILABLE must stay sorted by command"
        );
    }

    /// Every command name the generated spec can dispatch, exactly as `control::render_control`
    /// dispatches it: a Button/ColorPicker's `command`; a Checkbox/Select's `command` (else its
    /// id — the no-op checkboxes); a Dropdown's FIRST item command (what a click dispatches).
    fn spec_commands() -> Vec<&'static str> {
        let mut v: Vec<&'static str> = Vec::new();
        for tab in crate::ribbon::spec::tabs() {
            for g in tab.groups {
                for c in g.controls {
                    match &c.kind {
                        Kind::Button { command, .. } | Kind::ColorPicker { command, .. } => {
                            v.push(command);
                        }
                        Kind::Checkbox { command, .. } | Kind::Select { command, .. } => {
                            v.push(command.unwrap_or(c.id));
                        }
                        Kind::Dropdown { items, .. } => {
                            if let Some(cmd) = items.iter().find_map(|i| i.command) {
                                v.push(cmd);
                            }
                        }
                        Kind::Separator | Kind::Spacer => {}
                    }
                }
            }
        }
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Every spec command is answered by EXACTLY ONE of: a module's OWNED, the engine's domain
    /// (`command_to_format` / `structure_op_for_command` / undo / redo), or UNAVAILABLE. Zero
    /// would be a command the ribbon dispatches into the void (the DEAD regression the sweep
    /// gate measures); a sanctioned engine overlap (`ENGINE_OVERLAP` — the module says MORE
    /// than the engine's generic `ok`) counts as the module's one answer, never two.
    #[test]
    fn every_spec_command_is_owned_engine_or_unavailable() {
        let engine = engine_commands();
        let owned: Vec<&'static str> = module_sets()
            .iter()
            .flat_map(|(_, o)| o.iter().copied())
            .collect();
        for c in spec_commands() {
            let in_owned = owned.contains(&c);
            let in_engine = engine.contains(&c);
            let in_unavail = reason(c).is_some();
            assert!(
                !in_unavail || (!in_owned && !in_engine),
                "spec command `{c}` is on the UNAVAILABLE register and ALSO answered by {} — the command is alive, remove it from UNAVAILABLE",
                if in_owned { "a module" } else { "the engine" }
            );
            assert!(
                in_owned || in_engine || in_unavail,
                "spec command `{c}` is answered by NOTHING — the ribbon dispatches it into the void; own it in a module, register it in UNAVAILABLE, or map it in commands.rs"
            );
        }
    }
}

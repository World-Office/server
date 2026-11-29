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
pub mod clipboard;
pub mod comments;
pub mod fields;
pub mod file;
pub mod find_replace;
pub mod font;
pub mod headers;
pub mod insert_text;
pub mod lang;
pub mod links;
pub mod marks;
pub mod multipage;
pub mod navigation;
pub mod notes;
pub mod page_decor;
pub mod page_setup;
pub mod para_deco;
pub mod para_text;
pub mod paragraph;
pub mod review;
pub mod revisions;
pub mod ruler;
pub mod shapes;
pub mod spell;
pub mod structure;
pub mod theme;
pub mod toc;
pub mod tools;
pub mod view;

use crate::editor::PageView;
use crate::ribbon::control::{Cmd, Pressed};
use crate::ribbon::engine::Doc;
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

/// First module that owns the command wins. Command names are disjoint by contract (`tests`).
///
/// `lib.rs` asks this BEFORE the engine: a module may own a name the engine could also apply
/// (`lineSpacing`, `fontSize`) when it has more to say than the engine's generic `ok` — the
/// sanctioned overlaps are exactly [`ENGINE_OVERLAP`], nothing else may shadow the engine.
pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    clipboard::exec(cmd, ui)
        .or_else(|| find_replace::exec(cmd, ui))
        .or_else(|| page_setup::exec(cmd, ui))
        .or_else(|| para_deco::exec(cmd, ui))
        .or_else(|| para_text::exec(cmd, ui))
        .or_else(|| links::exec(cmd, ui))
        .or_else(|| font::exec(cmd, ui))
        .or_else(|| marks::exec(cmd, ui))
        .or_else(|| multipage::exec(cmd, ui))
        .or_else(|| navigation::exec(cmd, ui))
        .or_else(|| paragraph::exec(cmd, ui))
        .or_else(|| structure::exec(cmd, ui))
        .or_else(|| theme::exec(cmd, ui))
        .or_else(|| review::exec(cmd, ui))
        .or_else(|| ruler::exec(cmd, ui))
        .or_else(|| insert_text::exec(cmd, ui))
        .or_else(|| tools::exec(cmd, ui))
        .or_else(|| view::exec(cmd, ui))
        .or_else(|| comments::exec(cmd, ui))
        .or_else(|| revisions::exec(cmd, ui))
        .or_else(|| fields::exec(cmd, ui))
        .or_else(|| toc::exec(cmd, ui))
        .or_else(|| notes::exec(cmd, ui))
        .or_else(|| headers::exec(cmd, ui))
        .or_else(|| lang::exec(cmd, ui))
        .or_else(|| page_decor::exec(cmd, ui))
        .or_else(|| shapes::exec(cmd, ui))
        .or_else(|| spell::exec(cmd, ui))
        .or_else(|| file::exec(cmd, ui))
}

/// The register of ribbon commands nothing can answer yet — each with its honest reason.
///
/// `lib.rs`'s final arm (`Ok(None)` from the engine, `None` from every module) looks the command
/// up here and reports `"<command> (not available — <reason>)"` instead of the old dead
/// `"<command> (not an engine op yet)"`: a user clicking *Insert > Chart* deserves to learn the
/// engine has no chart model, not that the ribbon forgot the command. Sorted by command name
/// (`reason` binary-searches it; asserted in the tests). The register is exactly the sweep's
/// dead set minus what PAGE-SETUP / STRUCTURE-OPS / INSERT-TEXT made alive — a command that
/// comes alive must leave this table in the same commit (the sweep gate fails otherwise).
pub const UNAVAILABLE: &[(&str, &str)] = &[
    (
        "addTocText",
        "table of contents needs fields — not in the engine",
    ),
    ("ai-assistant", "ai features are not wired up yet"),
    ("aiChatbot", "ai features are not wired up yet"),
    ("aiGrammarSpelling", "ai features are not wired up yet"),
    ("aiSettings", "ai features are not wired up yet"),
    ("aiSummarization", "ai features are not wired up yet"),
    ("aiTranslation", "ai features are not wired up yet"),
    ("alignObjects", "the engine has no shape model to align"),
    (
        "backgroundPlugins",
        "plugins are not available in the editor",
    ),
    ("bringForward", "the engine has no shape model to reorder"),
    (
        "chart3DRotation",
        "the engine has no chart model (no 3-D view of it)",
    ),
    (
        "chartAdvancedSettings",
        "the engine has no chart model (no settings beyond the type)",
    ),
    (
        "chartElements",
        "the engine has no chart model (no elements to add)",
    ),
    (
        "chartHeight",
        "the engine has no chart model (nothing to size)",
    ),
    (
        "chartType",
        "the engine has no chart model (no type to pick)",
    ),
    (
        "chartWidth",
        "the engine has no chart model (nothing to size)",
    ),
    (
        "chartWrapping",
        "the engine has no chart model (nothing for the text to wrap)",
    ),
    (
        "closeHeaderFooter",
        "headers and footers are not in the engine",
    ),
    ("columns", "the engine has no column layout"),
    (
        "differentFirstPage",
        "headers and footers are not in the engine",
    ),
    (
        "differentOddEven",
        "headers and footers are not in the engine",
    ),
    (
        "documentColors",
        "the engine has no theme model (document colors come from the theme)",
    ),
    (
        "drawEraser",
        "the engine has no ink or shape model to erase",
    ),
    (
        "editChartData",
        "the engine has no chart model (no data to edit)",
    ),
    ("editFooter", "headers and footers are not in the engine"),
    ("editHeader", "headers and footers are not in the engine"),
    ("groupObjects", "the engine has no shape model to group"),
    ("highlightCode", "plugins are not available in the editor"),
    ("hyphenation", "the engine has no hyphenation"),
    ("image", "the engine has no image model"),
    (
        "insertCaption",
        "captions need fields — not in the engine (a caption numbers through a SEQ field)",
    ),
    ("insertChart", "the engine has no chart model"),
    (
        "insertContentControl",
        "the engine has no content-control model",
    ),
    (
        "insertCrossReference",
        "cross-references need bookmarks and fields — not in the engine",
    ),
    ("insertEndnote", "the engine has no endnote model"),
    ("insertFootnote", "the engine has no footnote model"),
    ("insertIndex", "indexes need fields — not in the engine"),
    (
        "insertIndexEntry",
        "indexes need fields — not in the engine",
    ),
    ("insertShape", "the engine has no shape model"),
    (
        "insertSmartArt",
        "the engine has no shape model (SmartArt is a shape diagram)",
    ),
    (
        "insertTableOfFigures",
        "table of contents needs fields — not in the engine",
    ),
    (
        "insertToc",
        "table of contents needs fields — not in the engine",
    ),
    ("lineNumbers", "the engine has no line numbering"),
    ("mendeley", "plugins are not available in the editor"),
    ("mergeShapes", "the engine has no shape model to merge"),
    ("ocr", "plugins are not available in the editor"),
    (
        "openBreaksPanel",
        "the engine has only the page and section break ops (no breaks panel)",
    ),
    ("openTheme", "the engine has no theme model"),
    ("pageColor", "the engine has no page background"),
    ("photoEditor", "plugins are not available in the editor"),
    ("pluginManager", "plugins are not available in the editor"),
    ("removeFooter", "headers and footers are not in the engine"),
    ("removeHeader", "headers and footers are not in the engine"),
    ("sendBackward", "the engine has no shape model to reorder"),
    ("speech", "plugins are not available in the editor"),
    ("speechInput", "plugins are not available in the editor"),
    ("thesaurus", "plugins are not available in the editor"),
    ("translator", "plugins are not available in the editor"),
    (
        "updateChartData",
        "the engine has no chart model (no data to update)",
    ),
    ("updateIndex", "indexes need fields — not in the engine"),
    (
        "updateToc",
        "table of contents needs fields — not in the engine",
    ),
    (
        "watermark",
        "headers and footers are not in the engine (a watermark lives in the header)",
    ),
    (
        "wrapping",
        "the engine has no floating objects for the text to wrap around",
    ),
    ("youtube", "plugins are not available in the editor"),
    ("zotero", "plugins are not available in the editor"),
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
        <tools::Panel ui/>
        <insert_text::Panel ui/>
        <view::Panel ui/>
        <comments::Panel ui/>
        <revisions::Panel ui/>
        <fields::Panel ui/>
        <toc::Panel ui/>
        <notes::Panel ui/>
        <headers::Panel ui/>
        <lang::Panel ui/>
        <page_decor::Panel ui/>
        <shapes::Panel ui/>
        <spell::Panel ui/>
        <file::Panel ui/>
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
            ("clipboard", clipboard::OWNED),
            ("find_replace", find_replace::OWNED),
            ("page_setup", page_setup::OWNED),
            ("para_deco", para_deco::OWNED),
            ("para_text", para_text::OWNED),
            ("links", links::OWNED),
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
            ("view", view::OWNED),
            ("comments", comments::OWNED),
            ("revisions", revisions::OWNED),
            ("fields", fields::OWNED),
            ("toc", toc::OWNED),
            ("notes", notes::OWNED),
            ("headers", headers::OWNED),
            ("lang", lang::OWNED),
            ("page_decor", page_decor::OWNED),
            ("shapes", shapes::OWNED),
            ("spell", spell::OWNED),
            ("file", file::OWNED),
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

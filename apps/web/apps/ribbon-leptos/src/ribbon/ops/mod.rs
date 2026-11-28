//! Ribbon commands beyond the engine's formatting/structure ops (`engine::Doc::exec`). One module
//! per ribbon area; each owns a DISJOINT set of command names and answers `None` for anything
//! else, so modules can be built in parallel without touching shared files. `lib.rs` asks here
//! only after the engine said `Ok(None)`.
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
pub mod find_replace;
// pub mod page_setup; (replace this line with `pub mod page_setup;`)
pub mod font;
pub mod paragraph;
// pub mod structure; (replace this line with `pub mod structure;`)
pub mod review;
// pub mod insert_text; (replace this line with `pub mod insert_text;`)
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
        // page_setup: replace this line with `.or_else(|| page_setup::exec(cmd, ui))`
        .or_else(|| font::exec(cmd, ui))
        .or_else(|| paragraph::exec(cmd, ui))
        // structure: replace this line with `.or_else(|| structure::exec(cmd, ui))`
        .or_else(|| review::exec(cmd, ui))
        // insert_text: replace this line with `.or_else(|| insert_text::exec(cmd, ui))`
        .or_else(|| tools::exec(cmd, ui))
        .or_else(|| view::exec(cmd, ui))
}

/// Every module's DOM, mounted once by `App`. A module's panel is its own business.
#[component]
pub fn Panels(ui: Ui) -> impl IntoView {
    view! {
        <clipboard::Panel ui/>
        <find_replace::Panel ui/>
        <font::Panel ui/>
        // structure::Panel (replace this line with `<structure::Panel ui/>`)
        <paragraph::Panel ui/>
        <review::Panel ui/>
        // page_setup::Panel (replace this line with `<page_setup::Panel ui/>`)
        <tools::Panel ui/>
        // insert_text::Panel (replace this line with `<insert_text::Panel ui/>`)
        <view::Panel ui/>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::commands::{command_to_format, structure_op_for_command};

    /// Every command name the ribbon can dispatch (the generated spec) plus the value-less
    /// forms the panels add. The engine's domain is derived FROM this list, so a new engine
    /// op in `commands.rs` needs no edit here.
    const ALL_RIBBON_COMMANDS: &[&str] = &[
        "bold",
        "italic",
        "underline",
        "strike",
        "strikethrough",
        "subscript",
        "superscript",
        "fontSize",
        "fontFamily",
        "textColor",
        "highlight",
        "highlightColor",
        "lineSpacing",
        "bulletList",
        "orderedList",
        "alignLeft",
        "alignCenter",
        "alignRight",
        "alignJustify",
        "outdent",
        "indent",
        "undo",
        "redo",
        "selectAll",
        "cut",
        "copy",
        "paste",
        "copyStyle",
        "find",
        "replace",
        "line-spacing",
        "zoomIn",
        "zoomOut",
        "zoomTo100",
        "fitToPage",
        "fitToWidth",
        "toggleTrackChanges",
        "protect-document",
    ];

    /// The commands the engine answers BEFORE any module is asked (`Doc::exec`).
    fn engine_commands() -> Vec<&'static str> {
        let mut v: Vec<&'static str> = ["undo", "redo"]
            .into_iter()
            .chain(ALL_RIBBON_COMMANDS.iter().copied().filter(|c| {
                structure_op_for_command(c).is_some()
                    || command_to_format(c, Some("x")).is_some()
                    || command_to_format(c, None).is_some()
            }))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn module_sets() -> Vec<(&'static str, &'static [&'static str])> {
        vec![
            ("clipboard", clipboard::OWNED),
            ("find_replace", find_replace::OWNED),
            ("font", font::OWNED),
            ("paragraph", paragraph::OWNED),
            ("review", review::OWNED),
            ("tools", tools::OWNED),
            ("view", view::OWNED),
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
}

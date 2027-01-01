//! Keyboard shortcuts beyond the engine set (S-WIRE): the OO shortcut combos the census
//! verdicts `matched` (census/census/census-shortcuts.json) that the editor answers itself,
//! wire-by-wire, on its ONE keydown surface — the hidden `#ime-bridge` textarea (`editor.rs`).
//! Before this module the surface shipped only the engine set (`ENGINE_CTRL` /
//! `ENGINE_KEYS`); the toolbar hints said `Ctrl+]`, `Ctrl+Alt+C`… and nothing listened
//! (S-PROBE measured every one of them an honest noop).
//!
//! The rule: a combo here dispatches the SAME ribbon command its button does — through the
//! command bus (`lib.rs`'s dispatch effect) — so a shortcut and a click are ONE op, never a
//! second handler that could drift into a no-op. Each row names the OO type it answers (the
//! census's `type`) and the command the ribbon spec maps that op to; the table is tested
//! against `ribbon::ops`' ownership rules — a name nothing answers would be a FAKE binding,
//! the worst failure here.
//!
//! Combos deliberately NOT in the table (honest records, see the task's summary):
//! * the remaining mac-only bindings (`Meta+O`, `Meta+W`, `Meta+Arrow*` — `Alt+Meta+A` IS
//!   wired below: the lookup folds ⌘ into Ctrl, so the same row answers on Linux too);
//! * `Ctrl+Escape` (CloseMenu), `F1` (OpenHelpMenu — no help surface yet), `Ctrl+T`
//!   (SpecialOptionsKeepTextOnly — the browser owns the paste-only clipboard),
//!   `Ctrl+Alt+Z` (SpeechWorker — no TTS op yet): no op answers them yet;
//! * the Tab family's TABLE lanes (MoveToNext/PreviousCell, AddNewRow, InsertTab — the
//!   literal tab character) stay engine/contextual: Tab itself is wired below as the
//!   paragraph indent (StartIndent), the document op a plain paragraph answers;
//! * the Alt+PageUp/Down / Ctrl+Shift+PageUp/Down page and selection movement rows: engine
//!   navigation keys, no bus command names them.
//!
//! `Alt+;` is reachable on the Linux probe surface (the browser does not consume it); on a
//! mac the layout itself types `…` for Option+; — the IME path commits it, like any glyph.

use crate::ribbon::control::Cmd;

/// One OO shortcut the editor answers: the census combo (evidence — parsed by the tests, not
/// at runtime), the OO type it answers, the key as `KeyboardEvent::key()` reports it (letters
/// lower-cased — the lookup lower-cases, so `Ctrl+Shift+P` arrives as `"P"`), the exact
/// modifiers, whether Viewing mode refuses it, and the bus command it dispatches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Binding {
    /// The OO census spelling (`census-shortcuts.json`'s `combo`).
    pub combo: &'static str,
    /// The OO shortcut type (`census-shortcuts.json`'s `type`) this binding answers.
    pub oo_type: &'static str,
    /// `KeyboardEvent::key()`; ASCII letters lower-case.
    pub key: &'static str,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Viewing mode refuses exactly these (the `edits_document` rule for the engine keys):
    /// a shortcut that writes the document is refused like its button, never silently.
    pub edits: bool,
    /// The bus `Cmd.id` (informational — the dispatcher reads `command`).
    pub id: &'static str,
    /// The ribbon command the spec maps the OO op to (a module's OWNED name or an engine op).
    pub command: &'static str,
    /// The valued form of `command` (the headless seam the modules document).
    pub value: Option<&'static str>,
}

impl Binding {
    /// The bus dispatch for this binding — exactly what the button sends.
    pub fn command(&self) -> Cmd {
        Cmd {
            id: self.id,
            command: self.command,
            value: self.value.map(str::to_string),
        }
    }
}

/// The table. Order is irrelevant to the lookup (the tests prove no two rows share a key +
/// modifier set); rows are grouped by the ribbon area whose op they reach.
pub const BINDINGS: &[Binding] = &[
    // Home > Font: Increment / Decrement font size (the spec ids increase-font-size /
    // decrease-font-size carry the same hints). Engine format ops.
    Binding {
        combo: "Ctrl+BracketRight",
        oo_type: "IncreaseFontSize",
        key: "]",
        ctrl: true,
        alt: false,
        shift: false,
        edits: true,
        id: "shortcut-increase-font-size",
        command: "increaseFontSize",
        value: None,
    },
    Binding {
        combo: "Ctrl+BracketLeft",
        oo_type: "DecreaseFontSize",
        key: "[",
        ctrl: true,
        alt: false,
        shift: false,
        edits: true,
        id: "shortcut-decrease-font-size",
        command: "decreaseFontSize",
        value: None,
    },
    // Home > Clipboard: Select All — the census's EditSelectAll (Ctrl+A). The engine answers
    // Ctrl+A natively (`Doc::key("a", ctrl=true)`); the binding routes the SAME op through the
    // bus — `ops::clipboard`'s `selectAll`, exactly what the Home > Editing > Select all
    // button (spec `shortcut: "Ctrl+A"`) dispatches — so the table carries the combo instead
    // of a second, drifting handler.
    Binding {
        combo: "Ctrl+A",
        oo_type: "EditSelectAll",
        key: "a",
        ctrl: true,
        alt: false,
        shift: false,
        edits: false,
        id: "shortcut-select-all",
        command: "selectAll",
        value: None,
    },
    // Home > Clipboard: PasteFormat — the Format Painter's keyboard twin (`ops::clipboard`
    // pasteStyle paints the copied format onto the current selection).
    Binding {
        combo: "Ctrl+Alt+V",
        oo_type: "PasteFormat",
        key: "v",
        ctrl: true,
        alt: true,
        shift: false,
        edits: true,
        id: "shortcut-paste-style",
        command: "pasteStyle",
        value: None,
    },
    // Home > Clipboard: CopyFormat — the Format Painter's ARM (`ops::clipboard` copyStyle
    // copies the caret run's formatting and arms the painter; its Ctrl+Alt+V twin paints it).
    Binding {
        combo: "Ctrl+Alt+C",
        oo_type: "CopyFormat",
        key: "c",
        ctrl: true,
        alt: true,
        shift: false,
        edits: false,
        id: "shortcut-copy-style",
        command: "copyStyle",
        value: None,
    },
    // Home > Paragraph: the Tab indent family's document op — OO's StartIndent (Tab at the
    // paragraph) is the SAME increase-indent op its ribbon button dispatches (`ops::structure`
    // / the engine's `indent`). The table-contextual Tab lanes (next cell, new row) stay the
    // engine's contextual lanes (module docs) — this is the paragraph answer.
    Binding {
        combo: "Tab",
        oo_type: "StartIndent",
        key: "tab",
        ctrl: false,
        alt: false,
        shift: false,
        edits: true,
        id: "shortcut-indent",
        command: "indent",
        value: None,
    },
    // Home > Paragraph: OO's StartUnIndent (Shift+Tab) — the decrease-indent op.
    Binding {
        combo: "Shift+Tab",
        oo_type: "StartUnIndent",
        key: "tab",
        ctrl: false,
        alt: false,
        shift: true,
        edits: true,
        id: "shortcut-outdent",
        command: "outdent",
        value: None,
    },
    // References > TOC: OO's UpdateFields (F9) — the update-field op the field family answers
    // with is `ops::toc`'s updateToc (the TOC field IS the document's field; F9 on it is
    // Word's update-the-field-at-the-caret).
    Binding {
        combo: "F9",
        oo_type: "UpdateFields",
        key: "f9",
        ctrl: false,
        alt: false,
        shift: false,
        edits: true,
        id: "shortcut-update-fields",
        command: "updateToc",
        value: None,
    },
    // Insert > Text: OO's InsertEquation (Ctrl+Alt+=) — the Equation button's own command
    // (`ops::shapes` `equation`): bare it opens the equation input (the Apply inserts OMML).
    Binding {
        combo: "Ctrl+Alt+Equal",
        oo_type: "InsertEquation",
        key: "=",
        ctrl: true,
        alt: true,
        shift: false,
        edits: false,
        id: "shortcut-insert-equation",
        command: "equation",
        value: None,
    },
    // Review > Comments: OO's OpenCommentField (Alt+⌘A — the lookup folds ⌘ into Ctrl, so the
    // same row answers Ctrl+Alt+A on the Linux probe surface) — the Add Comment button's own
    // command: bare it opens the comment input at the caret (Enter commits the thread).
    Binding {
        combo: "Alt+Meta+A",
        oo_type: "OpenCommentField",
        key: "a",
        ctrl: true,
        alt: true,
        shift: false,
        edits: false,
        id: "shortcut-comment-field",
        command: "addComment",
        value: None,
    },
    // Insert > Text: the horizontal ellipsis — Insert > Symbol's `…` glyph (`ops::insert_text`
    // symbol with a value inserts that glyph).
    Binding {
        combo: "Alt+Semicolon",
        oo_type: "HorizontalEllipsis",
        key: ";",
        ctrl: false,
        alt: true,
        shift: false,
        edits: true,
        id: "shortcut-symbol-ellipsis",
        command: "symbol",
        value: Some("ellipsis"),
    },
    // Insert > Links (both Link buttons hint it — spec `insert-link` / `insert-hyperlink`,
    // `shortcut: "Ctrl+K"`): the census's InsertHyperlink opens the Link dialog
    // (`ops::links` `link`) — Word's Ctrl+K is the dialog, the OK applies the link.
    Binding {
        combo: "Ctrl+K",
        oo_type: "InsertHyperlink",
        key: "k",
        ctrl: true,
        alt: false,
        shift: false,
        edits: false,
        id: "shortcut-insert-hyperlink",
        command: "link",
        value: None,
    },
    // Insert > Header & Footer / References: the PAGE field (`ops::fields`).
    Binding {
        combo: "Ctrl+Shift+P",
        oo_type: "InsertPageNumber",
        key: "p",
        ctrl: true,
        alt: false,
        shift: true,
        edits: true,
        id: "shortcut-insert-page-number",
        command: "insertPageNumber",
        value: None,
    },
    // View > Zoom: back to 100 % (`ops::view`).
    Binding {
        combo: "Ctrl+0",
        oo_type: "Zoom100",
        key: "0",
        ctrl: true,
        alt: false,
        shift: false,
        edits: false,
        id: "shortcut-zoom-to-100",
        command: "zoomTo100",
        value: None,
    },
    // Review > Comments: the comments panel (`ops::comments`).
    Binding {
        combo: "Ctrl+Shift+H",
        oo_type: "OpenCommentsPanel",
        key: "h",
        ctrl: true,
        alt: false,
        shift: true,
        edits: false,
        id: "shortcut-comments-panel",
        command: "toggleComment",
        value: None,
    },
    // Home > Editing: Find — the census's OpenFindDialog (`ops::find_replace` `find`: the
    // ONE shell's Find dialog, the term kept across opens). The Home tab's `find` button
    // (spec `find`, OO label "Find (Ctrl+F)") dispatches the same command.
    Binding {
        combo: "Ctrl+F",
        oo_type: "OpenFindDialog",
        key: "f",
        ctrl: true,
        alt: false,
        shift: false,
        edits: false,
        id: "shortcut-find",
        command: "find",
        value: None,
    },
    // Review > Chat: the chat panel (`ops::review`).
    Binding {
        combo: "Ctrl+Alt+Q",
        oo_type: "OpenChatPanel",
        key: "q",
        ctrl: true,
        alt: true,
        shift: false,
        edits: false,
        id: "shortcut-chat",
        command: "chat",
        value: None,
    },
];

/// The binding for a keydown — exact key (ASCII letters case-insensitive) AND exact
/// modifiers: `Ctrl+Shift+P` is not `Ctrl+P`, `Ctrl+V` is not `Ctrl+Alt+V`. `None` = nobody's
/// (the engine keys and the browser take over as before).
pub fn lookup(key: &str, ctrl: bool, alt: bool, shift: bool) -> Option<&'static Binding> {
    let lower = key.to_ascii_lowercase();
    BINDINGS
        .iter()
        .find(|b| b.ctrl == ctrl && b.alt == alt && b.shift == shift && b.key == lower)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::commands::{command_to_format, structure_op_for_command};

    /// Is `command` answered when it is dispatched — a module's OWNED name or an engine op
    /// (the same rule `ops::every_spec_command_is_owned_engine_or_unavailable` holds the
    /// ribbon's own commands to). A binding nothing answers would be a FAKE binding.
    fn is_answered(command: &str) -> bool {
        let by_module = crate::ribbon::ops::MODULES
            .iter()
            .any(|(owned, _)| owned.contains(&command));
        let by_engine = command == "undo"
            || command == "redo"
            || structure_op_for_command(command).is_some()
            || command_to_format(command, Some("x")).is_some()
            || command_to_format(command, None).is_some();
        by_module || by_engine
    }

    /// The census combo, parsed: modifiers before the final `+`, the key spelled as
    /// `KeyboardEvent::key()` would (BracketRight → `]`, BracketLeft → `[`, Semicolon → `;`,
    /// Equal → `=`, a single letter lower-case). `Meta` is the mac Ctrl — the lookup folds
    /// `meta_key()` into its ctrl flag, so an `Alt+Meta+A` row tests as ctrl+alt.
    fn parts(combo: &str) -> (Vec<&str>, String) {
        let mut t = combo.split('+').collect::<Vec<_>>();
        let key = t.pop().unwrap_or("").to_string();
        let key = match key.as_str() {
            "BracketRight" => "]".to_string(),
            "BracketLeft" => "[".to_string(),
            "Semicolon" => ";".to_string(),
            "Equal" => "=".to_string(),
            k => k.to_ascii_lowercase(),
        };
        (t, key)
    }

    #[test]
    fn every_binding_dispatches_a_command_something_answers() {
        for b in BINDINGS {
            assert!(
                is_answered(b.command),
                "{} → `{}` is answered by NOTHING — a fake binding",
                b.combo,
                b.command
            );
        }
    }

    /// The row's fields ARE its combo: the modifier flags and the key derive from the census
    /// spelling, so the evidence and the lookup cannot drift apart.
    #[test]
    fn every_row_matches_its_census_combo() {
        for b in BINDINGS {
            let (mods, key) = parts(b.combo);
            assert_eq!(b.key, key, "{}: key", b.combo);
            assert_eq!(
                b.ctrl,
                mods.contains(&"Ctrl") || mods.contains(&"Meta"),
                "{}: ctrl",
                b.combo
            );
            assert_eq!(b.alt, mods.contains(&"Alt"), "{}: alt", b.combo);
            assert_eq!(b.shift, mods.contains(&"Shift"), "{}: shift", b.combo);
            for m in &mods {
                assert!(
                    ["Ctrl", "Alt", "Shift", "Meta"].contains(m),
                    "{}: `{m}` is not a modifier this surface can see",
                    b.combo
                );
            }
        }
    }

    /// The OO types are the census's (census-shortcuts.json) — one row per type, no
    /// invention. The wired set is exactly the seventeen below; the other dead combos
    /// are declared in the module docs, not half-wired.
    #[test]
    fn the_table_is_the_wired_seventeen() {
        let mut combos: Vec<&str> = BINDINGS.iter().map(|b| b.combo).collect();
        combos.sort_unstable();
        assert_eq!(
            combos,
            [
                "Alt+Meta+A",
                "Alt+Semicolon",
                "Ctrl+0",
                "Ctrl+A",
                "Ctrl+Alt+C",
                "Ctrl+Alt+Equal",
                "Ctrl+Alt+Q",
                "Ctrl+Alt+V",
                "Ctrl+BracketLeft",
                "Ctrl+BracketRight",
                "Ctrl+F",
                "Ctrl+K",
                "Ctrl+Shift+H",
                "Ctrl+Shift+P",
                "F9",
                "Shift+Tab",
                "Tab",
            ]
        );
        let mut types: Vec<&str> = BINDINGS.iter().map(|b| b.oo_type).collect();
        types.sort_unstable();
        types.dedup();
        assert_eq!(types.len(), BINDINGS.len(), "a type wired twice");
    }

    /// No two rows share a key + modifier set (the lookup's first match would be a lie).
    #[test]
    fn no_two_rows_share_a_key_and_modifiers() {
        for (i, a) in BINDINGS.iter().enumerate() {
            for b in BINDINGS.iter().skip(i + 1) {
                let same = a.key == b.key
                    && a.ctrl == b.ctrl
                    && a.alt == b.alt
                    && a.shift == b.shift;
                assert!(!same, "{} and {} share a keydown", a.combo, b.combo);
            }
        }
    }

    /// The lookup: every wired combo resolves to its command; letters match case-insensitively
    /// (`Ctrl+Shift+P` arrives as `"P"`); modifiers are exact — a near-miss is nobody's.
    #[test]
    fn lookup_resolves_the_wired_combos_and_nothing_else() {
        let cases: [(&str, bool, bool, bool, Option<&str>); 20] = [
            ("]", true, false, false, Some("increaseFontSize")),
            ("[", true, false, false, Some("decreaseFontSize")),
            ("P", true, false, true, Some("insertPageNumber")),
            ("p", true, false, true, Some("insertPageNumber")),
            ("v", true, true, false, Some("pasteStyle")),
            ("c", true, true, false, Some("copyStyle")),
            ("=", true, true, false, Some("equation")),
            ("a", true, true, false, Some("addComment")), // Alt+Meta+A (⌘ folded into Ctrl)
            ("F9", false, false, false, Some("updateToc")),
            ("Tab", false, false, false, Some("indent")),
            ("Tab", false, false, true, Some("outdent")),
            (";", false, true, false, Some("symbol")),
            ("0", true, false, false, Some("zoomTo100")),
            ("H", true, false, true, Some("toggleComment")),
            ("q", true, true, false, Some("chat")),
            ("k", true, false, false, Some("link")),
            ("a", true, false, false, Some("selectAll")),
            // near-misses
            ("v", true, false, false, None), // Ctrl+V: the native clipboard paste
            ("p", true, false, false, None), // Ctrl+P: the browser's print
            (";", false, true, true, None),  // Alt+Shift+; is `:`, not the ellipsis
        ];
        for (key, ctrl, alt, shift, want) in cases {
            let got = lookup(key, ctrl, alt, shift)
                .map(Binding::command)
                .map(|c| c.command);
            assert_eq!(got, want, "{key} ctrl={ctrl} alt={alt} shift={shift}");
        }
        // The valued seam: the ellipsis row names its glyph's slug.
        let sym = lookup(";", false, true, false)
            .map(Binding::command)
            .expect("Alt+; is bound");
        assert_eq!(sym.value.as_deref(), Some("ellipsis"));
        // A multi-character key name never matches (it is not a single key).
        assert!(lookup("ArrowRight", true, false, false).is_none());
        assert!(lookup("Alt", false, true, false).is_none());
        assert!(lookup("Control", true, false, false).is_none());
    }

    /// The ellipsis value is a slug `ops::insert_text` really lists (the glyph it inserts).
    #[test]
    fn the_ellipsis_slug_is_a_listed_symbol() {
        assert!(crate::ribbon::ops::insert_text::SYMBOLS
            .iter()
            .any(|(g, slug)| *slug == "ellipsis" && *g == '…'));
    }

    /// Viewing mode refuses exactly the document-writing rows — the same split
    /// `edits_document` draws for the engine keys (format/insert refuse, view/panels do not).
    #[test]
    fn viewing_mode_refuses_exactly_the_editing_rows() {
        let mut edits: Vec<&str> = BINDINGS.iter().filter(|b| b.edits).map(|b| b.combo).collect();
        edits.sort_unstable();
        assert_eq!(
            edits,
            [
                "Alt+Semicolon",
                "Ctrl+Alt+V",
                "Ctrl+BracketLeft",
                "Ctrl+BracketRight",
                "Ctrl+Shift+P",
                "F9",
                "Shift+Tab",
                "Tab",
            ]
        );
        for b in BINDINGS.iter().filter(|b| b.edits) {
            // An editing row's command is a format/structure engine op or a module op that
            // writes the model — never a panel/view toggle.
            assert!(
                !b.command.starts_with("toggle") && !b.command.starts_with("zoom"),
                "{} edits but dispatches a view toggle",
                b.combo
            );
        }
    }
}

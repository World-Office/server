//! Structure ops (`ribbon::ops`): the Insert tab's `insertTable`.
//!
//! Every OTHER structure command the ribbon can dispatch is ALREADY an engine command:
//! `commands.rs::structure_op_for_command` maps `bulletList`, `orderedList`, `taskList`,
//! `indent`, `outdent`, `insertSectionBreak`, `insertContinuousSectionBreak`, `horizontalRule`,
//! `pageBreak`, `blankPage` (→ the same page-break op), `blockquote` and `codeBlock` onto the
//! engine's `apply_structure_op` arms, and `lib.rs` runs them through `Doc::exec` — those
//! controls are alive, their `#status` is the engine's own `<command> ok`. Per the dead-command
//! register (gate/sweep.cjs → gate/register.json, 2026-11-28) exactly ONE structure control was
//! DEAD: Insert > `#insert-table` (command `insertTable`) — `insertTable` is mapped by nothing.
//! So this module owns that one name and nothing else: owning an engine-mapped name (say
//! `bulletList`) would shadow the engine for no gain and trip
//! `ops::tests::only_sanctioned_names_shadow_the_engine` (ADR-F3).
//!
//! The engine's `insert-table` arm takes NO size parameter — it inserts a FIXED 2×2 table after
//! the cursor paragraph. The panel is still ONLYOFFICE's N×M grid (1..8), but a pick calls the
//! op and the status says what REALLY landed: `insertTable ok (2×2)`, never the picked size.

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None` and falls through to the engine (`Doc::exec`), which owns the other structure ops.
pub const OWNED: &[&str] = &["insertTable"];

/// The engine op a pick dispatches (its arm inserts the table after the cursor paragraph).
pub const TABLE_OP: &str = "insert-table";

/// What the engine's `insert-table` arm inserts: no size parameter, a fixed 2×2.
pub const ENGINE_TABLE: (u32, u32) = (2, 2);

/// The panel's grid span — rows and columns 1..=[`GRID`], like ONLYOFFICE's hover grid.
pub const GRID: u32 = 8;

/// The status after a pick: the truth the engine can deliver (2×2), not the picked size.
pub const TABLE_OK: &str = "insertTable ok (2×2)";

thread_local! {
    static OPEN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// Laid-out paragraphs (all pages) of the layout the ENGINE returned for the last pick,
    /// published as `data-paras` on the panel root. That is the gate's engine-side table
    /// probe: the engine's canvas path does not draw cell borders (`render_laid_out_page`
    /// paints laid-out text only), so the model change is proven through the layout JSON
    /// the op itself returned.
    static PARAS: Cell<Option<RwSignal<u32>>> = const { Cell::new(None) };
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "insertTable" => open_picker(ui),
        // A name in OWNED without an arm above would fall through silently — never fake success.
        _ => Some(Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        ))),
    }
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// The ribbon button: open the N×M picker. The INSERT happens on a pick ([`pick_cell`]), through
/// `Doc::structure(TABLE_OP)` — the same engine call `Doc::exec` makes for the engine-mapped
/// structure commands, so the model, layout and undo history are the engine's own.
fn open_picker(_ui: &Ui) -> Option<Result<String, String>> {
    let Some(open) = OPEN.with(Cell::get) else {
        return Some(Err("panel not mounted".into()));
    };
    open.set(true);
    Some(Ok(format!(
        "insertTable: pick a size (the engine inserts a fixed {}×{})",
        ENGINE_TABLE.0, ENGINE_TABLE.1
    )))
}

/// A grid pick: insert through the engine and report. Returns the status text plus the layout
/// JSON the engine returned (the caller publishes the engine truth it needs from it).
pub fn insert_picked(ui: &Ui) -> Result<(String, String), String> {
    let layout = ui.doc().structure(TABLE_OP)?;
    // refresh = re-raster + overlay + ribbon toggles + the keyboard back in the editor.
    ui.refresh(&layout);
    Ok((TABLE_OK.to_string(), layout))
}

/// Laid-out paragraphs across ALL pages of a layout JSON (`[{paragraphs:[…]}, …]`), 0 on
/// malformed input. The 2×2 table the engine inserts adds exactly 4 of them.
pub fn paragraphs_of(layout: &str) -> u32 {
    serde_json::from_str::<serde_json::Value>(layout)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|p| p["paragraphs"].as_array().map_or(0u32, |a| a.len() as u32))
        .sum()
}

/// Panel click on cell `(r, c)`: dispatch the op, land the status, close the picker on success.
fn pick_cell(ui: &Ui, r: u32, c: u32) {
    let _ = (r, c); // the engine's insert-table arm has no size parameter (module docs)
    match insert_picked(ui) {
        Ok((s, layout)) => {
            if let Some(paras) = PARAS.with(Cell::get) {
                paras.set(paragraphs_of(&layout));
            }
            if let Some(open) = OPEN.with(Cell::get) {
                open.set(false); // ONLYOFFICE closes the grid after a pick
            }
            ui.status.set(s);
        }
        Err(e) => ui.status.set(format!("insertTable failed — {e}")),
    }
}

/// The module's stylesheet. `index.html` links one file per module; this module ships its own
/// so it is in effect regardless of that list (a `<style>` element applies wherever it sits).
const CSS: &str = include_str!("../../../styles/ops-structure.css");

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    OPEN.with(|c| c.set(Some(open)));
    let paras = RwSignal::new(0u32);
    PARAS.with(|c| c.set(Some(paras)));

    // Escape closes; a click outside closes — EXCEPT clicks in the ribbon: the cmd-bus effect
    // that opens the panel runs as a microtask before this bubbling listener, so the ribbon
    // click that opened the panel must not close it again (same contract as insert_text).
    let _ = on_window("keydown", move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    });
    let _ = on_window("click", move |e: web_sys::Event| {
        let el = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok());
        let inside = el
            .as_ref()
            .and_then(|el| el.closest("#ops-structure").ok().flatten())
            .is_some();
        let from_ribbon = el
            .and_then(|el| el.closest("#toolbar").ok().flatten())
            .is_some();
        if !inside && !from_ribbon {
            open.set(false);
        }
    });

    // The 8×8 grid. The cell's id (`structure-cell-R-C`, 1-based) names the pick for gates and
    // tests; the engine result is the same 2×2 for every one of them.
    let cells = (0..GRID)
        .flat_map(move |r| {
            (0..GRID)
                .map(move |c| {
                    view! {
                        <button
                            class="st-cell"
                            id=format!("structure-cell-{}-{}", r + 1, c + 1)
                            title=format!(
                                "{}×{} — the engine inserts a fixed {}×{}",
                                r + 1,
                                c + 1,
                                ENGINE_TABLE.0,
                                ENGINE_TABLE.1
                            )
                            on:click=move |_| pick_cell(&ui, r, c)
                        ></button>
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect_view();

    view! {
        <style>{CSS}</style>
        <div
            class="ops-panel"
            id="ops-structure"
            class:open=move || open.get()
            data-paras=move || paras.get().to_string()
        >
            <div class="st-head">
                <span class="st-title">"Insert table"</span>
                <button class="st-close" title="Close" on:click=move |_| open.set(false)>
                    "×"
                </button>
            </div>
            <div class="st-label">
                "The engine inserts a fixed 2×2 table after the cursor paragraph."
            </div>
            <div class="st-grid" role="grid" aria-label="Table size">
                {cells}
            </div>
        </div>
    }
}

/// A forgotten window listener (the panel lives as long as the page).
fn on_window<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(web_sys::Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(_)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{e:?}"))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::commands::{command_to_format, structure_op_for_command};

    fn dummy_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::new(vec![]),
            status: RwSignal::new(String::new()),
        }
    }

    #[test]
    fn the_module_owns_exactly_the_dead_structure_command() {
        assert_eq!(OWNED, &["insertTable"]);
        // The engine-mapped structure commands must stay with the engine: owning any of them
        // would shadow `Doc::exec` for no gain (`ops::tests` enforces it via ENGINE_OVERLAP).
        for c in [
            "bulletList",
            "orderedList",
            "taskList",
            "indent",
            "outdent",
            "insertSectionBreak",
            "insertContinuousSectionBreak",
            "horizontalRule",
            "pageBreak",
            "blankPage",
            "blockquote",
            "codeBlock",
        ] {
            assert!(!owns(c), "`{c}` is an engine command — do not own it");
            assert!(
                structure_op_for_command(c).is_some(),
                "`{c}` must stay engine-mapped (commands.rs)"
            );
        }
        // And what we own is mapped by nothing: no engine overlap to declare.
        for c in OWNED {
            assert!(structure_op_for_command(c).is_none(), "`{c}`");
            assert!(command_to_format(c, Some("x")).is_none(), "`{c}`");
            assert!(command_to_format(c, None).is_none(), "`{c}`");
        }
    }

    #[test]
    fn the_engine_op_is_a_fixed_two_by_two_and_the_says_so_status_matches() {
        assert_eq!(TABLE_OP, "insert-table");
        assert_eq!(ENGINE_TABLE, (2, 2));
        assert_eq!(TABLE_OK, "insertTable ok (2×2)");
        assert_eq!(GRID, 8, "the picker offers 1..8 per axis");
        // Every status a human can see names the command and the real size — never a pick.
        assert!(TABLE_OK.starts_with("insertTable ok"));
    }

    #[test]
    fn paragraphs_of_counts_every_page_of_the_engine_layout_json() {
        let two_pages = r#"[
            {"width":793,"height":1123,"paragraphs":[{"lines":[]},{"lines":[]}]},
            {"width":793,"height":1123,"paragraphs":[{"lines":[]}]}
        ]"#;
        assert_eq!(paragraphs_of(two_pages), 3);
        assert_eq!(paragraphs_of("[]"), 0);
        assert_eq!(paragraphs_of("not json"), 0, "garbage in → 0, no panic");
        assert_eq!(paragraphs_of("{}"), 0, "not a page array");
    }

    #[test]
    fn exec_opens_the_panel_or_stays_out_of_the_way() {
        // No panel is mounted on the host: the button must say so, never lie.
        assert_eq!(
            exec(
                &Cmd {
                    id: "insert-table",
                    command: "insertTable",
                    value: None,
                },
                &dummy_ui()
            ),
            Some(Err("panel not mounted".into()))
        );
        // Engine commands are NOT ours: exec must answer None so `Doc::exec` gets them.
        for c in [
            "bulletList",
            "pageBreak",
            "blankPage",
            "horizontalRule",
            "bold",
        ] {
            assert!(
                exec(
                    &Cmd {
                        id: "x",
                        command: c,
                        value: None,
                    },
                    &dummy_ui()
                )
                .is_none(),
                "`{c}` must fall through to the engine"
            );
        }
    }
}

/// Real-engine round trips, no browser: the ops this module relies on reach the model. Host
/// fonts are absent, so these prove MODEL and LAYOUT truth, never glyphs.
#[cfg(test)]
mod engine_roundtrip_tests {
    use super::*;
    use crate::ribbon::engine::pages_of;
    use crate::ribbon::engine::Doc;

    fn doc() -> Doc {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        d
    }

    #[test]
    fn the_list_ops_reach_the_model_even_though_the_layout_ignores_numid() {
        let d = doc();
        // Building the DOC_MODEL first (any reader does) gives a pristine serialization.
        let _ = d.run_formatting();
        let pristine = wo_renderer_wasm::serialize_document(d.handle()).expect("serialize");
        let cmd = Cmd {
            id: "bullet-list",
            command: "bulletList",
            value: None,
        };
        let out = d
            .exec(&cmd, &crate::ribbon::control::Pressed::default())
            .expect("bulletList is an engine op");
        assert!(out.is_some(), "bulletList must be an engine op");
        let listed = wo_renderer_wasm::serialize_document(d.handle()).expect("serialize listed");
        assert_ne!(
            pristine, listed,
            "bullet-list must change the model (numPr) — the layout JSON ignores numId"
        );
        // ordered / task overwrite the same numId slot: 1 → 2 → 3, each a real model change.
        for command in ["orderedList", "taskList"] {
            let before = wo_renderer_wasm::serialize_document(d.handle()).expect("serialize");
            let cmd = Cmd {
                id: "task-list",
                command,
                value: None,
            };
            assert!(
                d.exec(&cmd, &crate::ribbon::control::Pressed::default())
                    .expect("list op")
                    .is_some(),
                "{command} must be an engine op"
            );
            assert_ne!(
                wo_renderer_wasm::serialize_document(d.handle()).expect("serialize"),
                before,
                "{command} must change the model"
            );
        }
        // The layout itself carries no list evidence (no numId in the JSON) — that is the
        // engine's known gap the browser gate marks XFAIL, not this test's.
        assert_eq!(paragraphs_of(&out.expect("layout")), 1);
    }

    #[test]
    fn page_break_and_blank_page_add_a_page_each() {
        let d = doc();
        d.insert_text("alpha").expect("type");
        let cmd = Cmd {
            id: "page-break",
            command: "pageBreak",
            value: None,
        };
        let l1 = d
            .exec(&cmd, &crate::ribbon::control::Pressed::default())
            .expect("pageBreak is an engine op")
            .expect("layout");
        assert_eq!(pages_of(&l1).len(), 2, "pageBreak → 2 pages");
        let cmd = Cmd {
            id: "blank-page",
            command: "blankPage",
            value: None,
        };
        let l2 = d
            .exec(&cmd, &crate::ribbon::control::Pressed::default())
            .expect("blankPage is an engine op")
            .expect("layout");
        assert_eq!(pages_of(&l2).len(), 3, "blankPage (same op) → 3 pages");
    }

    #[test]
    fn horizontal_rule_inserts_the_rule_paragraph() {
        let d = doc();
        d.insert_text("alpha").expect("type");
        let cmd = Cmd {
            id: "horizontal-rule",
            command: "horizontalRule",
            value: None,
        };
        let l = d
            .exec(&cmd, &crate::ribbon::control::Pressed::default())
            .expect("horizontalRule is an engine op")
            .expect("layout");
        assert!(
            l.matches('─').count() >= 80,
            "the rule paragraph is a run of ~80 box-drawing chars, got {}",
            l.matches('─').count()
        );
    }

    #[test]
    fn insert_table_adds_the_cell_paragraphs_of_a_two_by_two() {
        let d = doc();
        d.insert_text("alpha").expect("type");
        let layout_now = {
            let cmd = Cmd {
                id: "x",
                command: "bold",
                value: None,
            };
            // bold does not change the paragraph count — this is the "before" count.
            d.exec(&cmd, &crate::ribbon::control::Pressed::default())
                .expect("bold")
                .expect("layout")
        };
        let n0 = paragraphs_of(&layout_now);
        let l = d
            .structure(TABLE_OP)
            .expect("insert-table via Doc::structure");
        let n1 = paragraphs_of(&l);
        assert!(
            n1 >= n0 + 4,
            "a 2×2 table has 4 cell paragraphs: {n0} → {n1}"
        );
        // One page still (the table fits) and the pages geometry is untouched.
        assert_eq!(pages_of(&l).len(), 1);
    }
}

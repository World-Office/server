//! Charts (`ribbon::ops`): the Insert tab's `insertChart` and the Chart Design tab's controls
//! — `chartElements`, `editChartData`, `updateChartData`, `chartType`, `chartAdvancedSettings`,
//! `chartWrapping`, `chart3DRotation`, `chartWidth`, `chartHeight`.
//!
//! Every control is the ribbon half of one engine chart op (`wo_renderer_wasm::ops::chart`,
//! the CHART-MODEL family): the command maps to an op name (`insert-chart`, `chart-type`,
//! `chart-elements`, `edit-chart-data`, `update-chart-data`, `chart-wrapping`,
//! `chart-advanced-settings`, `chart-3d-rotation`, `chart-width`, `chart-height`) and the
//! engine applies it to the document's current chart model (a per-document-handle model kept
//! beside the body, like the plugin registry — the document body has no chart block yet, so
//! `insert-chart` seeds it and every other op edits that). The engine ops succeed even when no
//! chart is selected, by design — the chart is the document's.
//!
//! A bare ribbon button click (no value) still dispatches its engine op with the default a
//! click starts from — a fresh default chart for `insertChart`, the full element set, the
//! chart's default data table (edit) and its in-place refresh (update), the extras panel's
//! legend position, a 3-D view — so every click really runs the engine op and answers `ok`,
//! never a fake. A select dispatches its chosen option's value straight through; the sizes
//! are treated as EMU by the engine (a plain number) exactly as the control intends.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "insertChart",
    "chartType",
    "chartElements",
    "editChartData",
    "updateChartData",
    "chartWrapping",
    "chartAdvancedSettings",
    "chart3DRotation",
    "chartWidth",
    "chartHeight",
];

/// (ribbon command, engine chart op) — the contract the tests pin: every control this module
/// owns maps to an op of `wo_renderer_wasm::ops::chart::OPS` (`cargo test` fails if the engine
/// drops or renames an op the ribbon still dispatches).
const COMMAND_OPS: &[(&str, &str)] = &[
    ("insertChart", "insert-chart"),
    ("chartType", "chart-type"),
    ("chartElements", "chart-elements"),
    ("editChartData", "edit-chart-data"),
    ("updateChartData", "update-chart-data"),
    ("chartWrapping", "chart-wrapping"),
    ("chartAdvancedSettings", "chart-advanced-settings"),
    ("chart3DRotation", "chart-3d-rotation"),
    ("chartWidth", "chart-width"),
    ("chartHeight", "chart-height"),
];

/// The engine op a ribbon command dispatches. Only ever called for a command in [`OWNED`],
/// whose mapping [`COMMAND_OPS`] is asserted exhaustive by the tests.
fn engine_op(command: &str) -> &'static str {
    COMMAND_OPS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, op)| *op)
        .expect("a chart OWNED command is missing from COMMAND_OPS")
}

/// Run the chart engine op and answer the honest `ok` the control deserves. `value` is the
/// dispatched value (empty for a bare button click — each command then starts from the default
/// its click means) and `ok` is what the status says when the engine really applied the op.
fn apply(ui: &Ui, command: &str, value: &str, ok: String) -> Result<String, String> {
    let op = engine_op(command);
    let layout = ui.doc().structure_value(op, value)?;
    // The chart is a real object (X-CHART-WIRE): the op's layout is what lands the change —
    // `ui.refresh` repaints the page (the chart's raster, its selection ring) and syncs the
    // Chart Design tab's `chartSelected` context (a fresh insert selects its chart, the tab
    // appears — Word's fresh-insert selection). Browser only: the view is DOM state (the
    // host tests run the engine op and judge its layout-free contract, exactly how the
    // module's `focus_after_click` below splits).
    #[cfg(target_arch = "wasm32")]
    ui.refresh(&layout);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = ui;
    Ok(ok)
}

/// The default a bare click of `command` dispatches, plus the status it answers with.
/// A select always carries its chosen option as `value`; the defaults below are only the
/// button-click case, each the action a click of that control starts from.
fn click(command: &str, value: &str) -> (String, String) {
    match (command, value) {
        ("insertChart", v) => (
            if v.is_empty() { "Chart" } else { v }.to_string(),
            "insertChart ok (inserted the document's chart — a default column chart)".into(),
        ),
        ("chartElements", v) => (
            if v.is_empty() { "all" } else { v }.to_string(),
            "chartElements ok (switched every chart element on: title, legend, axes, data labels)"
                .into(),
        ),
        ("editChartData", v) => (
            if v.is_empty() {
                ",Q1,Q2\nSales,15,25"
            } else {
                v
            }
            .to_string(),
            "editChartData ok (replaced the data table — categories Q1, Q2 over the Sales series)"
                .into(),
        ),
        ("updateChartData", v) => (
            if v.is_empty() {
                ",Q1,Q2\nSales,30,40"
            } else {
                v
            }
            .to_string(),
            "updateChartData ok (refreshed the chart's series values in place)".into(),
        ),
        ("chartType", v) => {
            let ty = if v.is_empty() { "column" } else { v };
            (
                ty.to_string(),
                format!("chartType ok (the chart is now a {ty} chart)"),
            )
        }
        ("chartWrapping", v) => {
            let mode = if v.is_empty() { "square" } else { v };
            (
                mode.to_string(),
                format!("chartWrapping ok (text {mode} wraps the chart)"),
            )
        }
        ("chartAdvancedSettings", v) => (
            if v.is_empty() {
                "legend-position=right"
            } else {
                v
            }
            .to_string(),
            "chartAdvancedSettings ok (applied the advanced settings: legend at the right)".into(),
        ),
        ("chart3DRotation", v) => {
            let angles = if v.is_empty() { "30 20" } else { v };
            (
                angles.to_string(),
                format!("chart3DRotation ok (projected the 3-D view at rot-x/rot-y {angles}°)"),
            )
        }
        ("chartWidth", v) => {
            let w = if v.is_empty() { "400" } else { v };
            (
                w.to_string(),
                format!("chartWidth ok (the chart is {w} EMU wide)"),
            )
        }
        ("chartHeight", v) => {
            let h = if v.is_empty() { "300" } else { v };
            (
                h.to_string(),
                format!("chartHeight ok (the chart is {h} EMU tall)"),
            )
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        (other, _) => (
            String::new(),
            format!("internal: `{other}` is owned but not dispatched"),
        ),
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    let (value, ok) = click(cmd.command, cmd.value.as_deref().unwrap_or(""));
    let out = apply(ui, cmd.command, &value, ok);
    if out.is_ok() {
        focus_after_click(); // a ribbon control steals focus on click
    }
    Some(out)
}

/// Give the keyboard back to the editor (a ribbon button stole focus). Browser only — there is
/// no DOM under `cargo test`.
#[cfg(target_arch = "wasm32")]
fn focus_after_click() {
    crate::editor::focus_input();
}

/// Host twin of [`focus_after_click`].
#[cfg(not(target_arch = "wasm32"))]
fn focus_after_click() {}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    // No panel: every chart control is a direct engine op (the Chart Design edits the model
    // the engine keeps per document). The empty mount point keeps the module's two-item
    // contract (exec + Panel) like every other module.
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-chart"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::PageView;
    use crate::ribbon::engine::Doc;
    use crate::ribbon::ops::Ui;

    fn cmd(command: &'static str, value: Option<&str>) -> Cmd {
        Cmd {
            id: "x",
            command,
            value: value.map(|v| v.to_string()),
        }
    }

    /// A `Ui` on a real, freshly opened document. The owning `Doc` outlives the `Ui`.
    fn ui() -> (Doc, Ui) {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        let ui = Ui {
            doc: d.handle(),
            view: PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        (d, ui)
    }

    /// OWNED and COMMAND_OPS agree, exhaustively, and every engine op the ribbon dispatches
    /// really exists in the engine's chart family (`wo_renderer_wasm::ops::chart::OPS`) — the
    /// ribbon op → engine op contract this module is built on. `cargo test` fails the moment
    /// a control is owned without a dispatch, or an op is dropped/renamed in the engine while
    /// the ribbon still sends it.
    #[test]
    fn every_chart_control_maps_to_an_existing_engine_chart_op() {
        assert_eq!(
            OWNED.len(),
            COMMAND_OPS.len(),
            "every owned command dispatched"
        );
        assert!(!OWNED.is_empty());
        for (command, op) in COMMAND_OPS.iter().copied() {
            assert!(
                OWNED.contains(&command),
                "`{command}` is dispatched but not owned"
            );
            assert!(
                wo_renderer_wasm::ops::chart::OPS.contains(&op),
                "ribbon `{command}` dispatches `{op}`, which is not an engine chart op ({})",
                wo_renderer_wasm::ops::chart::OPS.join(", ")
            );
        }
        // And the engine has no chart op the ribbon forgot to wire (the Chart Design closes
        // only when every control maps to one).
        for op in wo_renderer_wasm::ops::chart::OPS.iter().copied() {
            assert!(
                COMMAND_OPS.iter().any(|(_, o)| *o == op),
                "engine chart op `{op}` has no ribbon control yet"
            );
        }
    }

    /// Nothing else is our business, and a command not in OWNED is never answered.
    #[test]
    fn exec_returns_none_for_unknown_commands() {
        let (_d, ui) = ui();
        assert!(exec(&cmd("bold", None), &ui).is_none());
        assert!(exec(&cmd("insertShape", None), &ui).is_none());
        assert!(exec(&cmd("", None), &ui).is_none());
    }

    /// The Chart Design closes end to end: the sweep drives `insertChart` first (Insert tab
    /// precedes Chart Design), then each Chart Design control against that document's chart —
    /// every one answers `ok` and really ran its engine op (a missing chart or a bad value
    /// would come back `Err`, never a fake `ok`). `chartAdvancedSettings` appears twice in the
    /// spec (Arrange and Size groups), so it is answered twice.
    #[test]
    fn the_chart_design_closes_end_to_end() {
        let (_d, ui) = ui();
        let sweep = [
            ("insertChart", None),
            ("chartElements", None),
            ("editChartData", None),
            ("updateChartData", None),
            ("chartType", Some("bar")),
            ("chartAdvancedSettings", None),
            ("chartWrapping", Some("inline")),
            ("chart3DRotation", None),
            ("chartAdvancedSettings", None), // the Size group's duplicate
            ("chartWidth", Some("400")),
            ("chartHeight", Some("300")),
        ];
        assert_eq!(sweep.len(), 11, "the 11 chart controls of the ribbon");
        for (command, value) in sweep {
            let out =
                exec(&cmd(command, value), &ui).unwrap_or_else(|| panic!("`{command}` is owned"));
            let text = out.unwrap_or_else(|e| panic!("`{command}` must answer ok, got: {e}"));
            assert!(
                text.contains(" ok "),
                "`{command}` must claim ok, got: {text:?}"
            );
            assert!(text.starts_with(command), "`{command}`: {text:?}");
        }
    }

    /// A value the engine refuses is passed through as the honest reason — never a fake `ok`.
    /// (The default data table and every select option above are accepted; a bad type name or
    /// a nonsense size is refused by the engine first.)
    #[test]
    fn a_bad_value_is_refused_honestly() {
        // The chart must exist first for a bad value to even be judged.
        let (_d, ui) = ui();
        exec(&cmd("insertChart", None), &ui)
            .unwrap()
            .expect("inserted");
        let bad = exec(&cmd("chartType", Some("3d")), &ui)
            .unwrap()
            .expect_err("an unknown chart type is refused");
        assert!(!bad.starts_with("chartType"), "honest reason: {bad}");
        assert!(bad.contains("column"), "{bad}");
        let bad = exec(&cmd("chartWidth", Some("0")), &ui)
            .unwrap()
            .expect_err("a zero width is refused");
        assert!(!bad.starts_with("chartWidth"), "honest reason: {bad}");
    }
}

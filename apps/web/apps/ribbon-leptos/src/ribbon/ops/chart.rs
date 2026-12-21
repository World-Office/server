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
//! extras panel's legend position, a 3-D view — so every click really runs the engine op and
//! answers `ok`, never a fake. A select dispatches its chosen option's value straight through;
//! the sizes are treated as EMU by the engine (a plain number) exactly as the control intends.
//!
//! X-CHART2-WIRE — the Chart Elements checklist and the two contract fixes:
//! * `#chart-elements` is the house dropdown whose eight items all dispatch `chartElements`
//!   with an element token as the value ([`ELEMENT_TOKENS`]): the module reads the chart's
//!   current state from the engine model and sends `name=on` / `name=off` — a toggle that
//!   reflects the document, never its own click count. The ON elements are reported as
//!   "pressed" ids ([`pressed_elements`], chained into the ribbon's pressed set by
//!   `editor::PageView::sync_overlay`) so the menu's ☑/☐ is the engine's truth. The status
//!   says plainly which elements the renderer paints (title, legend, axes) and which it only
//!   carries (axis titles, data labels, error bars, trendline, up/down bars) — never a fake
//!   paint.
//! * `editChartData` / `updateChartData` with no value send the chart's ACTUAL table, read
//!   back from the model ([`chart_table`]) — the data dialog's prefill. The old hardcoded
//!   `,Q1,Q2` table could never pass the engine's category-match check on a fresh chart, so
//!   `updateChartData` always errored; the round trip now lands.
//! * `chartWrapping`'s `tight` choice lands in the engine (it maps to the square wrap); the
//!   status names the wrap that really landed, and only after the engine accepted it.
//! * `chartDataTable` (the object context menu's *Chart data table* row) answers with the
//!   chart's data table read from the model — a read, not a mutation, and it says so.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;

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
    "chartDataTable",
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
    // The context menu's data-table row reads the table the update op refreshes — the pin
    // keeps the row tied to the engine's data contract (it dispatches no op itself).
    ("chartDataTable", "update-chart-data"),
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

/// The Chart Elements checklist's tokens — the dropdown item ids, each an element the
/// engine's `chart-elements` op speaks — with the model's flag for it and whether the renderer
/// paints the element today (X-CHART2-WIRE). The painted three are `wo_chart_of`'s title,
/// legend and axes; the rest are carried by the model and the carrier, bridged into the
/// wo-chart slots, and painted by nothing yet — the status says which, so a toggle is never
/// mistaken for a pixel it did not change.
const ELEMENT_TOKENS: &[(&str, &str, bool)] = &[
    ("axes", "show_axes", true),
    ("axis-titles", "show_axis_titles", false),
    ("title", "show_title", true),
    ("data-labels", "show_data_labels", false),
    ("error-bars", "show_error_bars", false),
    ("legend", "show_legend", true),
    ("trendline", "show_trendline", false),
    ("up-down-bars", "show_up_down_bars", false),
];

thread_local! {
    /// The elements the document's current chart shows (the [`ELEMENT_TOKENS`] ids), as the
    /// last successful chart op read them from the engine model — the checklist's ☑/☐. Module
    /// state like `page_decor`'s panel: written by [`sync_elements`], read by
    /// [`pressed_elements`]. Only chart ops change it, so it is current between them.
    static ELEMENTS_ON: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// The ON element ids — what `editor::PageView::sync_overlay` chains into the ribbon's pressed
/// set, so the Chart Elements menu reads the engine's truth exactly like a Bold button does.
pub fn pressed_elements() -> Vec<&'static str> {
    ELEMENTS_ON.with(|on| on.borrow().clone())
}

/// The element token a checklist item dispatched, if `value` is one.
fn element_token(value: &str) -> Option<(&'static str, &'static str, bool)> {
    ELEMENT_TOKENS
        .iter()
        .find(|(token, _, _)| *token == value.trim())
        .copied()
}

/// The document's current chart as the model's JSON object (the last `charts` entry — the one
/// every chart op edits), `None` when the document has no chart or the model does not read.
fn current_chart(doc: &crate::ribbon::engine::Doc) -> Option<serde_json::Value> {
    let model: serde_json::Value = serde_json::from_str(&doc.model().ok()?).ok()?;
    model.get("charts")?.as_array()?.last().cloned()
}

/// The chart's data table as the CSV the engine's data ops take (the Edit Data dialog's
/// prefill): `,<category>,<category>…` then one `series name,value,value…` row per series.
/// `None` when the document has no chart (the ops' own "insert a chart first" answers then).
fn chart_table(
    doc: &crate::ribbon::engine::Doc,
) -> Option<(Vec<String>, Vec<(String, Vec<f64>)>, String)> {
    let chart = current_chart(doc)?;
    let categories: Vec<String> = chart
        .get("categories")?
        .as_array()?
        .iter()
        .map(|c| c.as_str().unwrap_or_default().to_string())
        .collect();
    let mut rows = Vec::new();
    for series in chart.get("series")?.as_array()? {
        let name = series
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("Series")
            .to_string();
        let values: Vec<f64> = series
            .get("values")?
            .as_array()?
            .iter()
            .map(|v| v.as_f64().unwrap_or(0.0))
            .collect();
        rows.push((name, values));
    }
    let mut csv = String::new();
    for category in &categories {
        csv.push(',');
        csv.push_str(category);
    }
    for (name, values) in &rows {
        csv.push('\n');
        csv.push_str(name);
        for value in values {
            csv.push(',');
            csv.push_str(&value.to_string());
        }
    }
    Some((categories, rows, csv))
}

/// `categories … over series …` — the table as a status phrase.
fn table_phrase(categories: &[String], rows: &[(String, Vec<f64>)]) -> String {
    let series: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
    format!(
        "categories {} over {}",
        categories.join(", "),
        if series.len() == 1 {
            series[0].to_string()
        } else {
            format!("the series {}", series.join(", "))
        }
    )
}

/// Re-read the chart's element set from the engine model after a landed op — the checklist's
/// reflection. No chart (or an unreadable model) clears it.
fn sync_elements(ui: &Ui) {
    let on: Vec<&'static str> = current_chart(&ui.doc())
        .map(|chart| {
            ELEMENT_TOKENS
                .iter()
                .filter(|(_, flag, _)| chart.get(*flag).and_then(|v| v.as_bool()).unwrap_or(false))
                .map(|(token, _, _)| *token)
                .collect()
        })
        .unwrap_or_default();
    ELEMENTS_ON.with(|state| *state.borrow_mut() = on);
}

/// The Chart Elements checklist's dispatch: `token` toggles its element — the chart's current
/// state decides `=on` / `=off` — and the status says what switched and whether the renderer
/// paints it or the model alone carries it.
fn element_toggle(ui: &Ui, token: &'static str, painted: bool) -> (String, String) {
    sync_elements(ui); // the chart's state as the engine has it, not as the last op left it
    let on = !pressed_elements().contains(&token);
    let switch = if on { "on" } else { "off" };
    let label = token.replace('-', " ");
    let status = if painted {
        format!("chartElements ok (the chart's {label} switched {switch} — repainted)")
    } else {
        format!(
            "chartElements ok (the chart's {label} switched {switch} — carried by the chart model; the renderer paints no {label} yet)"
        )
    };
    (format!("{token}={switch}"), status)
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
            "chartElements ok (switched every chart element on: axes, axis titles, title, data labels, error bars, legend, trendline, up/down bars — the renderer paints the title, legend and axes; the rest are carried by the model)"
                .into(),
        ),
        // A VALUED edit/update is the data dialog's table, passed straight through; the bare
        // click is the chart's own table (`table_round_trip`, which this arm only backs up
        // when the document has no chart — the engine's refusal is then the answer).
        ("editChartData", v) => (
            v.to_string(),
            "editChartData ok (replaced the data table with the edited one)".into(),
        ),
        ("updateChartData", v) => (
            v.to_string(),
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
            // The wrap the engine lands for the choice — said only after the engine accepted
            // it (a refused choice never reaches this text): `tight` is the square wrap,
            // `inline` the no-wrap float.
            let landed = match mode {
                "tight" => "wraps the chart tightly (the square wrap)".to_string(),
                "inline" => "does not wrap the chart — it floats in flow".to_string(),
                other => format!("wraps the chart {other}"),
            };
            (
                mode.to_string(),
                format!("chartWrapping ok (text {landed})"),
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

/// `editChartData` / `updateChartData` with no value: the chart's ACTUAL table (the data
/// dialog's prefill, read from the model) is what the op gets — so an Update on a fresh chart
/// passes the engine's category-match check (X-CHART2-WIRE's third cause: the old hardcoded
/// `,Q1,Q2` table never could). The status names the table that was really sent.
fn table_round_trip(doc: &crate::ribbon::engine::Doc, command: &str) -> Option<(String, String)> {
    let (categories, rows, csv) = chart_table(doc)?;
    let phrase = table_phrase(&categories, &rows);
    let status = match command {
        "editChartData" => format!("editChartData ok (the data table holds {phrase} — the chart's own, read back)"),
        _ => format!("updateChartData ok (refreshed the chart's series values in place from its own table: {phrase})"),
    };
    Some((csv, status))
}

/// `chartDataTable` — the object context menu's row: the chart's data table read from the
/// model, answered as it is (a read, not a mutation — the status says so). No chart is the
/// engine's own honest refusal.
fn data_table(ui: &Ui) -> Result<String, String> {
    let (categories, rows, _) = chart_table(&ui.doc()).ok_or_else(|| {
        "insert a chart first — the document has no chart whose data table could be read"
            .to_string()
    })?;
    let mut lines = Vec::new();
    for (name, values) in &rows {
        let values: Vec<String> = values.iter().map(|v| v.to_string()).collect();
        lines.push(format!("{name}: {}", values.join(", ")));
    }
    Ok(format!(
        "chartDataTable ok (the chart's data table, read from the model — categories {}; {})",
        categories.join(", "),
        lines.join("; ")
    ))
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    let dispatched = cmd.value.as_deref().unwrap_or("");
    let (value, ok) = match (cmd.command, dispatched) {
        ("chartElements", v) if element_token(v).is_some() => {
            let (token, _, painted) = element_token(v).expect("a token, just matched");
            element_toggle(ui, token, painted)
        }
        ("editChartData", "") | ("updateChartData", "") => table_round_trip(&ui.doc(), cmd.command)
            .unwrap_or_else(|| click(cmd.command, dispatched)),
        _ => click(cmd.command, dispatched),
    };
    if cmd.command == "chartDataTable" {
        return Some(data_table(ui));
    }
    let out = apply(ui, cmd.command, &value, ok);
    if out.is_ok() {
        sync_elements(ui); // the checklist reflects the chart the op left behind
        // The model-change event fires DURING `apply` — `sync_overlay` chains
        // `pressed_elements()` then, while ELEMENTS_ON still holds the PRE-op set, so
        // the ☑ would lag one op behind. Refresh after the post-op sync — the same
        // post-landing call every other op makes.
        let d = ui.doc();
        ui.view.sync_overlay(&ui.pressed, &d);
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
        // The context menu's data-table row is pinned to the engine's data contract too.
        assert!(OWNED.contains(&"chartDataTable"));
    }

    /// The document's current chart as the model's JSON (the probe's own read).
    fn chart_json(d: &Doc) -> serde_json::Value {
        let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
        model["charts"]
            .as_array()
            .expect("charts")
            .last()
            .cloned()
            .expect("a chart")
    }

    /// X-CHART2-WIRE — the Chart Elements checklist: every item is one element toggle by
    /// name. The dispatch reads the chart's state from the engine model and flips it (never
    /// its own click count), the model really changes, the pressed set reflects it, and the
    /// status says plainly which elements the renderer paints and which it only carries.
    #[test]
    fn the_elements_checklist_toggles_each_element_by_name() {
        let (d, ui) = ui();
        exec(&cmd("insertChart", None), &ui)
            .unwrap()
            .expect("inserted");
        // A fresh chart shows the legend and the axes; nothing else.
        let mut expected: Vec<&'static str> = vec!["axes", "legend"];
        expected.sort_unstable();
        let mut on = pressed_elements();
        on.sort_unstable();
        assert_eq!(on, expected, "the checklist reflects the fresh chart");
        // Legend is ON: the item switches it off (a painted element — the status says so).
        let text = exec(&cmd("chartElements", Some("legend")), &ui)
            .unwrap()
            .expect("the toggle lands");
        assert!(text.starts_with("chartElements ok"), "{text}");
        assert!(
            text.contains("legend switched off") && text.contains("repainted"),
            "{text}"
        );
        assert_eq!(
            chart_json(&d)["show_legend"],
            serde_json::Value::Bool(false)
        );
        assert!(
            !pressed_elements().contains(&"legend"),
            "the pressed set follows"
        );
        // And back on.
        exec(&cmd("chartElements", Some("legend")), &ui)
            .unwrap()
            .expect("on again");
        assert_eq!(chart_json(&d)["show_legend"], serde_json::Value::Bool(true));
        // The four elements the checklist added are engine state now: each toggle lands on
        // the model, and the status is honest that the renderer paints none of them yet.
        for (token, flag) in [
            ("axis-titles", "show_axis_titles"),
            ("error-bars", "show_error_bars"),
            ("trendline", "show_trendline"),
            ("up-down-bars", "show_up_down_bars"),
        ] {
            assert_eq!(
                chart_json(&d)[flag],
                serde_json::Value::Bool(false),
                "{token} off"
            );
            let text = exec(&cmd("chartElements", Some(token)), &ui)
                .unwrap()
                .expect("toggle lands");
            assert!(text.contains(&format!("switched on")), "{text}");
            assert!(
                text.contains("carried by the chart model")
                    && text.contains(&format!("paints no {} yet", token.replace('-', " "))),
                "honest about the unpainted element: {text}"
            );
            assert_eq!(
                chart_json(&d)[flag],
                serde_json::Value::Bool(true),
                "{token} on"
            );
            assert!(pressed_elements().contains(&token), "{token} pressed");
            // Off again by the same item.
            exec(&cmd("chartElements", Some(token)), &ui)
                .unwrap()
                .expect("off again");
            assert_eq!(chart_json(&d)[flag], serde_json::Value::Bool(false));
        }
        // The title is painted: its toggle says so.
        let text = exec(&cmd("chartElements", Some("title")), &ui)
            .unwrap()
            .expect("title on");
        assert!(
            text.contains("title switched on") && text.contains("repainted"),
            "{text}"
        );
        assert_eq!(chart_json(&d)["show_title"], serde_json::Value::Bool(true));
        // A value that is not an element token goes to the engine as written — `all` turns
        // every element on, and the pressed set names all eight.
        exec(&cmd("chartElements", Some("all")), &ui)
            .unwrap()
            .expect("all");
        assert_eq!(pressed_elements().len(), 8, "every element on");
    }

    /// X-CHART2-WIRE — `updateChartData` on a FRESH chart: the bare click sends the chart's
    /// ACTUAL table (read back from the model), so the engine's category-match check passes
    /// and the status is ok — the hardcoded `,Q1,Q2` table it used to send never could. The
    /// same read-back is the Edit Data prefill, so the edit → update round trip lands too.
    #[test]
    fn update_data_round_trips_the_charts_own_table() {
        let (d, ui) = ui();
        exec(&cmd("insertChart", None), &ui)
            .unwrap()
            .expect("inserted");
        assert_eq!(chart_json(&d)["categories"][0], "Category 1");
        let text = exec(&cmd("updateChartData", None), &ui)
            .unwrap()
            .expect("the bare update must land on a fresh chart");
        assert!(text.starts_with("updateChartData ok"), "{text}");
        assert!(
            text.contains("Category 1, Category 2, Category 3"),
            "{text}"
        );
        assert!(!text.contains("failed"), "{text}");
        assert_eq!(
            chart_json(&d)["series"][0]["values"],
            serde_json::json!([10.0, 20.0, 30.0]),
            "the chart's own values, refreshed in place"
        );
        // The edit → update round trip: Edit Data with a NEW table, then a bare Update reads
        // THAT table back (not the default's) — no category error either time.
        exec(&cmd("editChartData", Some(",Q1,Q2\nSales,15,25")), &ui)
            .unwrap()
            .expect("edit lands a new table");
        assert_eq!(
            chart_json(&d)["categories"],
            serde_json::json!(["Q1", "Q2"])
        );
        let text = exec(&cmd("updateChartData", None), &ui)
            .unwrap()
            .expect("the update reads the edited table");
        assert!(text.contains("Q1, Q2 over Sales"), "{text}");
        assert_eq!(
            chart_json(&d)["series"][0]["values"],
            serde_json::json!([15.0, 25.0])
        );
        // A bare Edit Data is the same read-back: the chart's table survives it (it used to
        // replace the data with a hardcoded sample).
        exec(&cmd("editChartData", None), &ui)
            .unwrap()
            .expect("the bare edit lands");
        assert_eq!(
            chart_json(&d)["categories"],
            serde_json::json!(["Q1", "Q2"])
        );
        // The engine's category check is still the engine's: a foreign table is refused
        // honestly, never a fake ok.
        let bad = exec(&cmd("updateChartData", Some(",A,B\nSales,1,2")), &ui)
            .unwrap()
            .expect_err("a changed axis belongs to edit-chart-data");
        assert!(bad.contains("don't match the chart's"), "{bad}");
    }

    /// X-CHART2-WIRE — the wrapping select's `tight` choice LANDS (the engine used to refuse
    /// it, so the control acked while nothing changed): the chart block's wrapping is set to
    /// the square wrap and the status names it — said only after the engine accepted it.
    #[test]
    fn tight_wrapping_lands_and_the_status_is_true() {
        let (d, ui) = ui();
        exec(&cmd("insertChart", None), &ui)
            .unwrap()
            .expect("inserted");
        exec(&cmd("chartWrapping", Some("inline")), &ui)
            .unwrap()
            .expect("inline");
        assert_eq!(chart_json(&d)["wrap_mode"], "none");
        let text = exec(&cmd("chartWrapping", Some("tight")), &ui)
            .unwrap()
            .expect("tight must land");
        assert!(text.starts_with("chartWrapping ok"), "{text}");
        assert!(text.contains("square wrap"), "{text}");
        assert_eq!(
            chart_json(&d)["wrap_mode"],
            "square",
            "tight = the square wrap"
        );
        // A refused choice never reaches an ok text.
        let bad = exec(&cmd("chartWrapping", Some("zigzag")), &ui)
            .unwrap()
            .expect_err("refused");
        assert!(!bad.starts_with("chartWrapping"), "honest reason: {bad}");
        assert_eq!(
            chart_json(&d)["wrap_mode"],
            "square",
            "the refusal changed nothing"
        );
    }

    /// The object context menu's *Chart data table* row answers with the chart's table read
    /// from the model — a read that says it is one — and refuses honestly without a chart.
    #[test]
    fn chart_data_table_answers_with_the_charts_table() {
        let (d, ui) = ui();
        let bad = exec(&cmd("chartDataTable", None), &ui)
            .unwrap()
            .expect_err("no chart yet");
        assert!(!bad.starts_with("chartDataTable"), "honest reason: {bad}");
        assert!(bad.contains("insert a chart first"), "{bad}");
        exec(&cmd("insertChart", None), &ui)
            .unwrap()
            .expect("inserted");
        let text = exec(&cmd("chartDataTable", None), &ui)
            .unwrap()
            .expect("the table reads");
        assert!(text.starts_with("chartDataTable ok"), "{text}");
        assert!(
            text.contains("read from the model"),
            "a read, said to be one: {text}"
        );
        assert!(
            text.contains("Category 1, Category 2, Category 3")
                && text.contains("Series 1: 10, 20, 30"),
            "{text}"
        );
        // Nothing mutated: the model is the same chart.
        assert_eq!(chart_json(&d)["categories"][0], "Category 1");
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

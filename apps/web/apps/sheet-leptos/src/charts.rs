//! Sheet charts — the Edit tab's six chart commands (`insertColumnChart` …
//! `insertScatterChart`) wired for real onto the `wo-chart` model.
//!
//! The holder is a [`SheetChart`]: a real `wo_chart::Chart` (the `ChartKind`,
//! series, title and axes wo-chart has modeled all along) anchored at a cell,
//! remembering the sheet and the source range its series were read from. The
//! series are built from the ENGINE's cells: one series per column of the
//! source range, a text cell at the top of a column names that series, and
//! the numeric cells below (parsed text counts — the sparkline rule) are its
//! points. A column with no numbers is not a series, so an all-text range
//! honestly yields none — the command's refusal signal.
//!
//! SESSION MODEL, THE SAVE LEG DEFERRED (declared, tested, not hidden): the
//! charts live in `AppCtx::charts`, NOT in the workbook, and `src/xlsx.rs`
//! still writes `charts: vec![]` — an xlsx chart is a drawing part
//! (`xl/drawings/` + `xl/charts/`) and that writer leg is not built. Storing
//! them in the workbook instead would be the data-loss shape: undo snapshots
//! travel as serialized xlsx bytes, so every undo/redo would silently drop a
//! workbook-stored chart. The session holder keeps them real for the working
//! session (undo never touches them); a save/reload loses them and the tests
//! pin BOTH facts.

use crate::wo_chart_model::{Chart, ChartKind, ChartTitle, DataPoint, Series};
use leptos::prelude::*;
use wo_editor_shell::command_bus::Command;
use wo_formula::ast::CellValue;
use wo_sheet::model::Sheet;

use crate::ops::AppCtx;

/// The commands this module answers — the Edit tab's six chart inserts, out
/// of `STUB_OWNED` and onto the wo-chart model.
pub const CHART_OWNED: &[&str] = &[
    "insertColumnChart",
    "insertLineChart",
    "insertPieChart",
    "insertBarChart",
    "insertAreaChart",
    "insertScatterChart",
];

/// (command, ChartKind, human label) — the word app's COMMAND_OPS mapping
/// shape: every control this module owns maps onto a REAL chart kind of the
/// wo-chart engine, never a second dialect. The tests pin the mapping
/// exhaustive over [`CHART_OWNED`].
const COMMAND_KINDS: &[(&str, ChartKind, &str)] = &[
    ("insertColumnChart", ChartKind::Column, "Column chart"),
    ("insertLineChart", ChartKind::Line, "Line chart"),
    ("insertPieChart", ChartKind::Pie, "Pie chart"),
    ("insertBarChart", ChartKind::Bar, "Bar chart"),
    ("insertAreaChart", ChartKind::Area, "Area chart"),
    ("insertScatterChart", ChartKind::Scatter, "Scatter chart"),
];

/// The ChartKind (and the human label) a chart command names. Only ever
/// called for a command in [`CHART_OWNED`].
fn command_kind(command: &str) -> Option<(ChartKind, &'static str)> {
    COMMAND_KINDS
        .iter()
        .find(|(name, _, _)| *name == command)
        .map(|(_, kind, label)| (*kind, *label))
}

/// One chart anchored in the workbook: the wo-chart model plus where it sits
/// and which range fed it. The `id` is the object layer's identity: arrange
/// moves anchors (align) and z-positions (the list order), so selection and
/// group membership key on the id, never on the anchor.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetChart {
    /// The object-layer id — unique among the session's charts, stable while
    /// the chart exists (`0` = not yet registered; `charts_exec` stamps the
    /// real id on every insert).
    pub id: u64,
    /// The sheet the chart sits on (an index into the workbook's sheets).
    pub sheet: usize,
    /// The cell the chart is anchored at, 0-based `(row, col)`.
    pub anchor: (u32, u32),
    /// The source range `(r1, c1, r2, c2)` the series were read from.
    pub source: (u32, u32, u32, u32),
    /// The chart model itself: kind, series, title, axes, legend.
    pub chart: Chart,
}

/// The floating-object footprint: a chart floats over `CHART_COLS × CHART_ROWS`
/// cells from its anchor (the on-canvas box the raster paints and the arrange
/// verbs treat as the object's extent — OO Calc's placed charts float the same way).
pub const CHART_COLS: u32 = 4;
pub const CHART_ROWS: u32 = 8;

/// The chart's box `(r1, c1, r2, c2)` — anchor cell through anchor+footprint.
pub fn chart_box(anchor: (u32, u32)) -> (u32, u32, u32, u32) {
    (
        anchor.0,
        anchor.1,
        anchor.0 + CHART_ROWS - 1,
        anchor.1 + CHART_COLS - 1,
    )
}

impl SheetChart {
    /// Read a chart off the sheet: kind + title + anchor + source, with the
    /// series built from the sheet's cells. A range without numbers yields a
    /// chart with NO series — the caller's honest-refusal signal.
    pub fn for_range(
        sheet: &Sheet,
        sheet_idx: usize,
        kind: ChartKind,
        anchor: (u32, u32),
        source: (u32, u32, u32, u32),
        title: &str,
    ) -> Self {
        let mut chart = Chart::new(kind);
        chart.title = Some(ChartTitle::new(title));
        chart.series = chart_series(sheet, source);
        Self {
            id: 0,
            sheet: sheet_idx,
            anchor,
            source,
            chart,
        }
    }

    /// The object-layer id (unique among the session's charts).
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The chart's kind — what a probe reads back. `ChartKind` serializes
    /// snake_case: "bar", "column", "line", "pie", "scatter", "area".
    pub fn kind(&self) -> ChartKind {
        self.chart.kind
    }

    /// Change the kind (the chart-design verb the word app calls chartType).
    pub fn set_kind(&mut self, kind: ChartKind) {
        self.chart.kind = kind;
    }

    /// How many series the chart carries.
    pub fn series_count(&self) -> usize {
        self.chart.series.len()
    }

    /// How many data points across all series.
    pub fn point_count(&self) -> usize {
        self.chart.series.iter().map(|s| s.data.len()).sum()
    }
}

/// The sheet's cells over `source`, read into per-column wo-chart series.
/// A text cell at the very top of a column names that column's series;
/// numeric cells (or numeric-looking text — the sparkline rule) are its
/// points. Columns without numbers produce no series.
pub fn chart_series(sheet: &Sheet, source: (u32, u32, u32, u32)) -> Vec<Series> {
    let (r1, c1, r2, c2) = source;
    let mut out = Vec::new();
    for c in c1..=c2 {
        let mut name = format!("Series {}", c - c1 + 1);
        let mut points: Vec<DataPoint> = Vec::new();
        for r in r1..=r2 {
            let Some(cell) = sheet.get_cell(r, c) else {
                continue;
            };
            match &cell.value {
                CellValue::Num(n) => points.push(DataPoint::new(*n)),
                CellValue::Text(t) => match t.trim().parse::<f64>() {
                    Ok(n) => points.push(DataPoint::new(n)),
                    Err(_) if points.is_empty() && r == r1 => name = t.trim().to_string(),
                    Err(_) => {}
                },
                _ => {}
            }
        }
        if !points.is_empty() {
            out.push(Series::new(name, points));
        }
    }
    out
}

/// The charts module's exec: the six inserts. Source = the selection, or the
/// used data block for a single-cell selection (the sparkline/sort rule);
/// anchor = the active cell. One chart per anchor — inserting over an anchor
/// replaces that anchor's chart, exactly the sparkline contract.
pub fn charts_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    let (kind, label) = command_kind(cmd.name.as_str())?;
    let sheet_idx = ctx
        .doc
        .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
    let at = ctx.active.get_untracked();
    let src = ctx.chart_source();
    let src_label = format!(
        "{}:{}",
        crate::xlsx::rc_to_a1(src.0, src.1),
        crate::xlsx::rc_to_a1(src.2, src.3)
    );
    let at_label = crate::xlsx::rc_to_a1(at.0, at.1);
    let title = format!("{label} — {src_label}");
    // The series are read from the ENGINE's cells — an empty read is a real
    // "nothing to chart", refused before any state changes.
    let built = ctx.doc.with_untracked(|d| {
        d.sheets
            .get(sheet_idx)
            .map(|s| SheetChart::for_range(s, sheet_idx, kind, at, src, &title))
    });
    let Some(mut chart) = built else {
        return Some(Err(format!("sheet {sheet_idx} does not exist — nothing to chart")));
    };
    if chart.point_count() == 0 {
        return Some(Err(format!(
            "no numeric values in {src_label} — a {label} needs numbers to chart"
        )));
    }
    // Stamp the object-layer id: unique among the session's charts (max + 1),
    // stable once stamped — arrange selection and groups key on it.
    chart.id = ctx
        .charts
        .get_untracked()
        .iter()
        .map(|c| c.id)
        .max()
        .unwrap_or(0)
        + 1;
    let (series, points) = (chart.series_count(), chart.point_count());
    let replaced = ctx
        .charts
        .get_untracked()
        .iter()
        .any(|c| c.sheet == sheet_idx && c.anchor == at);
    ctx.charts.update_untracked(|list| {
        list.retain(|c| !(c.sheet == sheet_idx && c.anchor == at));
        list.push(chart);
    });
    Some(Ok(format!(
        "{label} anchored at {at_label} over {src_label} ({series} series, {points} points) — session chart; save/reload drops it (xlsx drawing leg deferred)",
        label = label,
    )))
}

// ── tests ────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use leptos::prelude::RwSignal;
    use wo_editor_shell::command_bus::CommandBus;

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    fn seed(ctx: &AppCtx, r: u32, c: u32, raw: &str) {
        ctx.apply_op(&wo_sheet::model::SheetOp::SetCell {
            row: r,
            col: c,
            raw: raw.to_string(),
        })
        .expect("seed applies");
    }

    fn exec(ctx: &AppCtx, name: &str) -> Result<String, String> {
        crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new(name), ctx)
            .unwrap_or_else(|| panic!("{name} is not owned"))
    }

    #[test]
    fn command_kinds_cover_the_six_owned_commands_exactly() {
        assert_eq!(COMMAND_KINDS.len(), CHART_OWNED.len(), "one row per command");
        for (name, _, _) in COMMAND_KINDS {
            assert!(
                CHART_OWNED.contains(name),
                "{name} maps a kind but is not owned"
            );
            assert!(
                command_kind(name).is_some(),
                "{name} must resolve to a ChartKind"
            );
        }
        for name in CHART_OWNED {
            assert!(
                COMMAND_KINDS.iter().any(|(n, _, _)| n == name),
                "{name} is owned but maps no ChartKind"
            );
        }
        assert!(command_kind("chartType").is_none(), "the word app's command names do not leak in");
    }

    #[test]
    fn series_are_read_from_the_sheet_per_column_with_header_names() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "Sales");
        seed(&ctx, 1, 0, "2");
        seed(&ctx, 2, 0, "3");
        seed(&ctx, 3, 0, "4");
        seed(&ctx, 0, 1, "Costs");
        seed(&ctx, 1, 1, "1");
        seed(&ctx, 2, 1, "5");
        seed(&ctx, 3, 1, "2");
        let sheet = ctx.doc.with_untracked(|d| d.sheets[0].clone());
        let series = chart_series(&sheet, (0, 0, 3, 1));
        assert_eq!(series.len(), 2, "one series per numeric column");
        assert_eq!(series[0].name, "Sales");
        assert_eq!(series[1].name, "Costs");
        let vals: Vec<f64> = series[0].data.iter().map(|p| p.value).collect();
        assert_eq!(vals, vec![2.0, 3.0, 4.0], "the column's numbers are its points");
        // Numeric text charts too (the sparkline rule), and unnamed columns fall
        // back to positional names.
        seed(&ctx, 0, 2, "7");
        let sheet = ctx.doc.with_untracked(|d| d.sheets[0].clone());
        let series = chart_series(&sheet, (0, 2, 0, 2));
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].name, "Series 1", "no header — a positional name");
        assert_eq!(series[0].data[0].value, 7.0, "numeric text is a point");
    }

    #[test]
    fn for_range_creates_the_chart_and_read_back_reports_kind_title_and_counts() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "Q1");
        seed(&ctx, 1, 0, "10");
        seed(&ctx, 2, 0, "20");
        let sheet = ctx.doc.with_untracked(|d| d.sheets[0].clone());
        let chart = SheetChart::for_range(&sheet, 0, ChartKind::Column, (4, 5), (0, 0, 2, 0), "Column chart — A1:A3");
        assert_eq!(chart.kind(), ChartKind::Column, "create carries the kind");
        assert_eq!(chart.anchor, (4, 5));
        assert_eq!(chart.source, (0, 0, 2, 0));
        assert_eq!(chart.series_count(), 1);
        assert_eq!(chart.point_count(), 2);
        assert_eq!(
            chart.chart.title.as_ref().map(|t| t.text.as_str()),
            Some("Column chart — A1:A3"),
            "the title is on the wo-chart model"
        );
        // Read back through the model's own serde — the JSON a probe would read.
        let json = chart.chart.to_bridge_json();
        let back = Chart::from_bridge_json(&json).expect("round trips");
        assert_eq!(back.kind, ChartKind::Column, "the kind reads back through serde");
        assert_eq!(back.series.len(), 1);
        assert_eq!(back.series[0].name, "Q1", "the header names the series after the round trip");
    }

    #[test]
    fn set_kind_flips_the_kind_and_the_read_back_follows() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "1");
        let sheet = ctx.doc.with_untracked(|d| d.sheets[0].clone());
        let mut chart = SheetChart::for_range(&sheet, 0, ChartKind::Bar, (0, 1), (0, 0, 0, 0), "t");
        assert_eq!(chart.kind(), ChartKind::Bar);
        chart.set_kind(ChartKind::Line);
        assert_eq!(chart.kind(), ChartKind::Line);
        assert_eq!(chart.chart.kind, ChartKind::Line, "the flip is on the wo-chart model");
    }

    #[test]
    fn all_six_command_kinds_construct_and_read_back() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "5");
        let sheet = ctx.doc.with_untracked(|d| d.sheets[0].clone());
        for (kind, label) in [
            (ChartKind::Column, "Column chart"),
            (ChartKind::Line, "Line chart"),
            (ChartKind::Pie, "Pie chart"),
            (ChartKind::Bar, "Bar chart"),
            (ChartKind::Area, "Area chart"),
            (ChartKind::Scatter, "Scatter chart"),
        ] {
            let chart = SheetChart::for_range(&sheet, 0, kind, (0, 3), (0, 0, 0, 0), label);
            assert_eq!(chart.kind(), kind, "{label} carries its ChartKind");
            let back = Chart::from_bridge_json(&chart.chart.to_bridge_json())
                .expect("round trips");
            assert_eq!(back.kind, kind, "{label}'s ChartKind survives serde");
        }
    }

    #[test]
    fn every_command_inserts_a_real_chart_of_the_right_kind() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "Sales");
        seed(&ctx, 1, 0, "2");
        seed(&ctx, 2, 0, "3");
        seed(&ctx, 0, 1, "Costs");
        seed(&ctx, 1, 1, "1");
        seed(&ctx, 2, 1, "5");
        for (name, want_kind, want_label) in [
            ("insertColumnChart", ChartKind::Column, "Column chart"),
            ("insertLineChart", ChartKind::Line, "Line chart"),
            ("insertPieChart", ChartKind::Pie, "Pie chart"),
            ("insertBarChart", ChartKind::Bar, "Bar chart"),
            ("insertAreaChart", ChartKind::Area, "Area chart"),
            ("insertScatterChart", ChartKind::Scatter, "Scatter chart"),
        ] {
            let out = exec(&ctx, name).expect("ok");
            assert!(!out.is_empty(), "{name} answers a detail: {out}");
            assert!(out.contains(want_label), "{name} names the chart kind: {out}");
            let charts = ctx.charts.get_untracked();
            assert_eq!(charts.len(), 1, "{name} left exactly one chart");
            let c = &charts[0];
            assert_eq!(c.kind(), want_kind, "{name} produced its ChartKind");
            assert_eq!(c.anchor, (0, 0), "{name} anchored at the active cell");
            assert_eq!(c.source, (0, 0, 2, 1), "{name} read the used data block");
            assert_eq!(c.series_count(), 2, "{name} built both columns' series");
            assert_eq!(c.point_count(), 4, "{name} carried the numbers");
            ctx.charts.set(vec![]);
        }
    }

    #[test]
    fn a_range_without_numbers_is_an_honest_refusal_and_no_chart_lands() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "labels only");
        let out = exec(&ctx, "insertColumnChart").expect_err("must refuse");
        assert!(out.contains("no numeric values"), "{out}");
        assert!(ctx.charts.get_untracked().is_empty(), "a refused insert stores nothing");
        // Text INSIDE the range does not fool it: the used-block read finds only text.
        seed(&ctx, 1, 0, "more text");
        let out = exec(&ctx, "insertLineChart").expect_err("must refuse");
        assert!(out.contains("no numeric values"), "{out}");
    }

    #[test]
    fn inserting_over_an_anchor_replaces_that_anchor_only() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "1");
        seed(&ctx, 0, 2, "2");
        exec(&ctx, "insertColumnChart").expect("first insert");
        // Move the active cell, insert again — two charts now.
        ctx.active.set((0, 2));
        exec(&ctx, "insertLineChart").expect("second insert");
        let charts = ctx.charts.get_untracked();
        assert_eq!(charts.len(), 2, "one chart per anchor");
        assert_eq!(charts[0].kind(), ChartKind::Column);
        assert_eq!(charts[1].kind(), ChartKind::Line);
        // Re-insert over the FIRST anchor: replaced, not appended.
        ctx.active.set((0, 0));
        exec(&ctx, "insertPieChart").expect("replace");
        let charts = ctx.charts.get_untracked();
        assert_eq!(charts.len(), 2, "the anchor's chart was replaced");
        assert_eq!(
            charts.iter().find(|c| c.anchor == (0, 0)).map(|c| c.kind()),
            Some(ChartKind::Pie),
            "the pie took the anchor"
        );
        assert_eq!(
            charts.iter().find(|c| c.anchor == (0, 2)).map(|c| c.kind()),
            Some(ChartKind::Line),
            "the other anchor is untouched"
        );
    }

    #[test]
    fn undo_keeps_the_session_chart_but_save_reload_loses_it() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "1");
        exec(&ctx, "insertColumnChart").expect("insert");
        assert_eq!(ctx.charts.get_untracked().len(), 1);
        // Undo removes the SEED (a workbook state) — the session chart list is
        // render state, exactly like the sparklines, so it survives.
        exec(&ctx, "undo").expect("undo");
        assert_eq!(ctx.charts.get_untracked().len(), 1, "undo does not drop the session chart");
        // THE DECLARED DEFERRAL: save → reload loses the chart. The xlsx writer
        // ships no drawing part (`src/xlsx.rs`: charts: vec![]), so the reopened
        // workbook carries nothing to restore — open_bytes honestly starts
        // chartless. Pinned here so the deferral can never silently regress into
        // a claim of persistence.
        let bytes = ctx.serialize().expect("save serializes");
        ctx.open_bytes(&bytes).expect("reload parses");
        assert!(
            ctx.charts.get_untracked().is_empty(),
            "the chart is LOST on reload — the xlsx drawing leg is deferred"
        );
    }

    #[test]
    fn the_charts_module_is_registered_and_arrange_never_swallowed_the_six() {
        let bus: CommandBus<AppCtx> = crate::ops::build_bus().expect("bus builds");
        for &name in CHART_OWNED {
            assert!(
                !crate::arrange::ARRANGE_OWNED.contains(&name),
                "{name} belongs to the charts module, never to arrange"
            );
            assert!(
                bus.exec(&Command::new(name), &ctx()).is_some(),
                "{name} is owned by some module"
            );
        }
    }
}

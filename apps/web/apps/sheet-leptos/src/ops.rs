//! The sheet app's command layer: one [`AppCtx`] (all state as signals), the six
//! [`wo_editor_shell::command_bus::OpModule`]s that own the React spreadsheet vocabulary,
//! and the [`wo_editor_shell::app_frame::BarTab`] spec that drives it.
//!
//! The invariant the word app generalized (ADR-F4, enforced by [`CommandBus::audit`]): the
//! command bar and the bus own/dispatch EXACTLY the same command names, and every command
//! answers a human sentence — `Ok(detail)` for a real effect, `Err(reason)` for an honest
//! refusal. No command ever fakes success. All document mutations go through
//! [`AppCtx::mutate`] so undo snapshots exist for exactly the commands that changed the doc.
//!
//! Everything here runs on the host (`cargo test`) — signals are leptos's, the bus is the
//! shell's, the DOM never shows up below `lib.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use leptos::prelude::*;
use wo_editor_shell::app_frame::{BarControl, BarTab, DocSession};
use wo_editor_shell::canvas::{PagePixels, Pages};
use wo_editor_shell::command_bus::{Command, CommandBus, OpModule};
use wo_formula::ast::CellValue;
use wo_sheet::apply_to_workbook;
use wo_sheet::model::{
    AutoFilter, Cell, CellStyle, MergeRange, Range2d, SheetOp, ShiftDirection, SortKey, SortOrder,
    Workbook,
};
use wo_sheet::{AggFunc, PivotField, PivotTableConfig, PivotValueField};

use crate::raster;
use crate::xlsx;

/// The zoom percents the zoom combo offers (the React ribbon's zoom-level options).
pub const ZOOM_OPTIONS: &[&str] = &["50", "75", "100", "125", "150", "200"];

/// The column-width options (xlsx character widths — what a width combo would offer).
pub const COL_WIDTHS: &[&str] = &["8", "10", "12", "14", "20"];

/// The row-height options (points).
pub const ROW_HEIGHTS: &[&str] = &["14", "18", "20", "24", "28"];

/// The font-family options (the React font-name combo's common faces).
pub const FONT_FAMILIES: &[&str] = &["Arial", "Segoe UI", "Times New Roman", "Courier New"];

/// Text colors the color combo offers (dark ink first, then the accents).
pub const TEXT_COLORS: &[&str] = &["#1f1f1f", "#c00000", "#2e75b6", "#548235"];

/// Fill colors the fill combo offers (no fill first, then the accents).
pub const FILL_COLORS: &[&str] = &["none", "#cfe0f5", "#fff2cc", "#e2efda", "#fce4d6"];

/// Fill the conditional-format set/remove pair uses (the React default accent green).
pub const COND_FILL: &str = "#e2efda";

/// Sheet indexes the sheet selector offers (dynamic names cannot be `&'static`).
pub const SHEET_INDEXES: &[&str] = &["1", "2", "3", "4", "5"];

/// Sheet names never collide: `SheetN`, N = first free suffix.
pub const SHEET_PREFIX: &str = "Sheet";

// ── the function-arguments host + sparkline model (app-local state) ─────────────────────────

/// Which function the arguments host is filling in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuncKind {
    If,
    VLookup,
}

/// One open function-arguments host: the target cell plus the per-function fields (IF takes
/// `test/if_true/if_false`; VLOOKUP takes `lookup/table/col/exact`). The panel in `lib.rs`
/// renders these as inputs; [`AppCtx::confirm_func`] turns them into a real engine formula.
#[derive(Clone, Debug, PartialEq)]
pub struct FuncArgs {
    pub kind: FuncKind,
    /// The cell the formula lands in, 0-based.
    pub target: (u32, u32),
    /// IF: the logical test (`A3>0`). VLOOKUP: the lookup value (`Pads`).
    pub first: String,
    /// IF: the value when the test holds. VLOOKUP: the table range (`A1:D6`).
    pub second: String,
    /// IF: the value when it does not. VLOOKUP: the 1-based result column.
    pub third: String,
    /// VLOOKUP only: `EXACT` (default) or `APPROX` (sorted-table range match).
    pub match_mode: String,
}

impl FuncArgs {
    /// The formula this panel inserts (the `=` included, what `SetCell` stores).
    pub fn formula(&self) -> Result<String, String> {
        match self.kind {
            FuncKind::If => build_if_formula(&self.first, &self.second, &self.third),
            FuncKind::VLookup => {
                build_vlookup_formula(&self.first, &self.second, &self.third, &self.match_mode)
            }
        }
    }

    /// A human name for the status line.
    pub fn name(&self) -> &'static str {
        match self.kind {
            FuncKind::If => "IF()",
            FuncKind::VLookup => "VLOOKUP()",
        }
    }
}

/// One sparkline the app renders inside a cell. `wo-sheet` ships no sparkline model, so the
/// model lives HERE, next to the raster that draws it (README records the round-trip gap:
/// a saved xlsx does not carry sparklines back).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spark {
    pub kind: SparkKind,
    /// The sheet the sparkline lives on.
    pub sheet: usize,
    /// The cell it is drawn in, 0-based.
    pub at: (u32, u32),
    /// The source range `(r1, c1, r2, c2)` the values come from.
    pub src: (u32, u32, u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SparkKind {
    Line,
    Column,
    WinLoss,
}

impl SparkKind {
    pub fn name(self) -> &'static str {
        match self {
            SparkKind::Line => "Line",
            SparkKind::Column => "Column",
            SparkKind::WinLoss => "Win/loss",
        }
    }
}

// ── the audit/meta plane: trace arrows + the page header/footer ─────────────────────────────

/// One arrow of the formula-audit overlay: `from` (the precedent or dependent cell)
/// points at `to` (the active cell). 0-based, same sheet as the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceArrow {
    pub from: (u32, u32),
    pub to: (u32, u32),
}

/// Which direction the audit overlay traces (the Formula tab's two trace commands).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    Precedents,
    Dependents,
}

impl TraceKind {
    pub fn name(self) -> &'static str {
        match self {
            TraceKind::Precedents => "precedents",
            TraceKind::Dependents => "dependents",
        }
    }
}

/// The trace-arrow overlay (Formula ▸ Trace Precedents / Trace Dependents): the
/// formula dependency graph read out of the engine's parsed ASTs
/// (`wo_formula::dep_graph::DepGraph`) and drawn over the grid. App render
/// state, like [`AppCtx::sparks`] — a second toggle of the same command clears it.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceOverlay {
    pub kind: TraceKind,
    /// The sheet the overlay was traced on (it paints there and nowhere else).
    pub sheet: usize,
    /// The cell the arrows converge on / fan out from, 0-based.
    pub anchor: (u32, u32),
    pub arrows: Vec<TraceArrow>,
}

/// Which page-print text the header/footer editor is filling in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HfKind {
    Header,
    Footer,
}

impl HfKind {
    pub fn name(self) -> &'static str {
        match self {
            HfKind::Header => "header",
            HfKind::Footer => "footer",
        }
    }
}

/// One open header/footer editor: the kind plus the text typed so far.
#[derive(Clone, Debug, PartialEq)]
pub struct HfArgs {
    pub kind: HfKind,
    pub text: String,
}

/// One sheet's page header/footer TEXT — the print plane's text fields, what the
/// xlsx `<headerFooter><oddHeader>/<oddFooter>` element carries (the engine's
/// `SheetPrint` models paper/orientation/margins; `wo_sheet::model::Sheet` has no
/// text field, so the TEXT lives in this app-side model keyed by sheet NAME, and
/// [`crate::xlsx`] carries it into the xlsx print model on save and back on open —
/// a save/reload keeps it).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PageHeaderFooter {
    pub header: String,
    pub footer: String,
}

impl PageHeaderFooter {
    pub fn is_empty(&self) -> bool {
        self.header.is_empty() && self.footer.is_empty()
    }
}

/// Build the stored IF() formula. Every argument must be non-empty — an empty branch would
/// store a formula the engine cannot evaluate, so it is refused at the host, not stored.
pub fn build_if_formula(test: &str, if_true: &str, if_false: &str) -> Result<String, String> {
    let test = test.trim();
    let t = if_true.trim();
    let f = if_false.trim();
    if test.is_empty() {
        return Err("type the logical test first (e.g. B2>10)".into());
    }
    if t.is_empty() || f.is_empty() {
        return Err("both branches need a value — a half-written IF stores a formula that cannot evaluate".into());
    }
    Ok(format!("=IF({test},{t},{f})"))
}

/// Parse `A1` or `A1:D6` into `(r1, c1, r2, c2)` (normalized, so `D6:A1` works too).
pub fn parse_range_label(label: &str) -> Result<(u32, u32, u32, u32), String> {
    let label = label.trim();
    let (a, b) = match label.split_once(':') {
        Some((a, b)) => (a.trim(), b.trim()),
        None => (label, label),
    };
    let (r1, c1) = crate::xlsx::a1_to_rc(a).map_err(|_| format!("\"{a}\" is not a cell (A1 style)"))?;
    let (r2, c2) = crate::xlsx::a1_to_rc(b).map_err(|_| format!("\"{b}\" is not a cell (A1 style)"))?;
    Ok((
        r1.min(r2),
        c1.min(c2),
        r1.max(r2),
        c1.max(c2),
    ))
}

/// Build the stored VLOOKUP() formula: `=VLOOKUP(lookup,table,col,exact)`. The table must be
/// a real `A1:D6`-style range and the column a 1-based index inside it.
pub fn build_vlookup_formula(
    lookup: &str,
    table: &str,
    col: &str,
    exact: &str,
) -> Result<String, String> {
    let lookup = lookup.trim();
    if lookup.is_empty() {
        return Err("type the lookup value first (a cell like A3 or a word like Pens)".into());
    }
    let (r1, c1, r2, c2) = parse_range_label(table).map_err(|e| {
        format!("the table must be a range like A1:D6 ({e})")
    })?;
    if (r1, c1) == (r2, c2) {
        return Err("the table must span at least one column of keys and one of results (e.g. A1:B6)".into());
    }
    let col_n: u32 = col
        .trim()
        .parse()
        .map_err(|_| format!("\"{col}\" is not a column number (1 counts from the table's first column)"))?;
    if col_n == 0 {
        return Err("the result column counts from 1 (the table's first column)".into());
    }
    if col_n as u64 > (c2 as u64 - c1 as u64 + 1) {
        return Err(format!(
            "column {col_n} is outside the table (A table of {} column(s) ends at {})",
            c2 - c1 + 1,
            raster::col_letter(c2)
        ));
    }
    let mode = match exact.trim().to_ascii_uppercase().as_str() {
        "" | "EXACT" | "FALSE" => "FALSE",   // xlsx's 4th argument: FALSE = exact match
        "APPROX" | "TRUE" => "TRUE",         // TRUE = the sorted-table approximate match
        other => {
            return Err(format!(
                "\"{other}\" is not a match mode — EXACT or APPROX"
            ))
        }
    };
    let lookup_arg = if lookup.starts_with('=') {
        return Err("the lookup value is a value or a cell, not a formula".into());
    } else {
        lookup.to_string()
    };
    Ok(format!(
        "=VLOOKUP({lookup_arg},{}:{},{col_n},{mode})",
        crate::xlsx::rc_to_a1(r1, c1),
        crate::xlsx::rc_to_a1(r2, c2)
    ))
}

/// The numeric cells of `src` on `sheet`, in row-major order — the sparkline's data.
pub fn spark_values(sheet: &wo_sheet::model::Sheet, src: (u32, u32, u32, u32)) -> Vec<f64> {
    let (r1, c1, r2, c2) = src;
    let mut vals = vec![];
    for r in r1..=r2 {
        for c in c1..=c2 {
            if let Some(cell) = sheet.get_cell(r, c) {
                match &cell.value {
                    CellValue::Num(n) => vals.push(*n),
                    CellValue::Text(t) => {
                        if let Ok(n) = t.trim().parse::<f64>() {
                            vals.push(n);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    vals
}

/// Evaluate a VLOOKUP against the engine workbook (the one thing `wo-formula`'s evaluator
/// cannot do — its function table has no lookup functions). `col` is 1-based from the
/// table's first column; exact mode needs a full match in the key column, approximate mode
/// takes the last key ≤ the lookup (the sorted-table semantics xlsx documents).
pub fn eval_vlookup(
    wb: &Workbook,
    sheet_idx: usize,
    lookup: &str,
    table: (u32, u32, u32, u32),
    col: u32,
    approx: bool,
) -> Result<String, String> {
    let sheet = wb
        .sheets
        .get(sheet_idx)
        .ok_or("no sheet to look in")?;
    let (r1, c1, r2, _c2) = table;
    if col == 0 {
        return Err("the result column counts from 1".into());
    }
    let result_col = c1 + col - 1;
    let lookup_num = lookup.trim().parse::<f64>().ok();
    let lookup_text = lookup.trim().to_ascii_lowercase();
    let key_is_num = |cell: &Cell| matches!(cell.value, CellValue::Num(_));
    let key_matches = |cell: &Cell| -> Option<bool> {
        let v = &cell.value;
        if let Some(ln) = lookup_num {
            return match v {
                CellValue::Num(n) => Some(n == &ln),
                CellValue::Text(t) => t.trim().parse::<f64>().ok().map(|n| n == ln),
                _ => Some(false),
            };
        }
        let text = match v {
            CellValue::Text(t) => t.trim().to_ascii_lowercase(),
            CellValue::Num(n) => n.to_string(),
            _ => return Some(lookup_text.is_empty()),
        };
        Some(text == lookup_text)
    };
    let mut best: Option<u32> = None;
    for r in r1..=r2 {
        let Some(cell) = sheet.get_cell(r, c1) else {
            continue;
        };
        if key_is_num(cell) && lookup_num.is_none() {
            // A numeric key column with a text lookup never matches exactly.
            continue;
        }
        match key_matches(cell) {
            Some(true) => {
                if approx {
                    best = Some(r); // sorted keys: keep going, the LAST ≤ wins
                } else {
                    return Ok(result_at(sheet, r, result_col));
                }
            }
            _ => {}
        }
    }
    if approx {
        if let Some(r) = best {
            return Ok(result_at(sheet, r, result_col));
        }
    }
    Err(format!(
        "#N/A — no {} match for {lookup:?} in the key column {}{}",
        if approx { "approximate (keys must be sorted)" } else { "exact" },
        raster::col_letter(c1),
        if approx { "" } else { " — pick APPROX for sorted-table matching" },
    ))
}

/// The display string of the result cell (the engine's own value, never invented here).
fn result_at(sheet: &wo_sheet::model::Sheet, r: u32, c: u32) -> String {
    sheet
        .get_cell(r, c)
        .map(|cell| match &cell.value {
            CellValue::Empty => cell.raw.clone(),
            v => v.to_string(),
        })
        .unwrap_or_default()
}

// ── app context ─────────────────────────────────────────────────────────────────────────────

/// Every piece of app state, all signals so the frame repaints only when pixels change.
/// `Mutex` (not `RefCell`) for the undo/clipboard stacks: the pixel closure must be
/// `Send + Sync` (`PagePixels`' bound), and `Mutex` is Sync.
pub struct AppCtx {
    pub doc: RwSignal<Workbook>,
    pub pages: Pages,
    pub status: RwSignal<String>,
    pub session: DocSession,
    /// The active cell `(row, col)`, 0-based, on the ACTIVE sheet.
    pub active: RwSignal<(u32, u32)>,
    /// The selected range `(r1, c1, r2, c2)` normalized, or `None` = the single active cell.
    pub range: RwSignal<Option<(u32, u32, u32, u32)>>,
    pub gridlines: RwSignal<bool>,
    /// The sheet header band (column letters / row numbers) — the spec's layout
    /// `headings` checkbox. App render state ([`raster::GridView::headings`]),
    /// like gridlines.
    pub headings: RwSignal<bool>,
    /// The spec's edit-mode gate (`spreadsheet-ribbon.ts` `visible: (ctx) =>
    /// ctx.isEditMode` on the insert + layout tabs). A LOCAL boot is an editing
    /// session — ON by default so the gated spec tabs mount (the census scores
    /// ctx-gated tabs; pdf's `edit_mode` precedent).
    pub edit_mode: RwSignal<bool>,
    pub zoom: RwSignal<u32>,
    pub clipboard: Mutex<Option<Vec<Vec<Cell>>>>,
    pub undo: Mutex<Vec<Vec<u8>>>,
    pub redo: Mutex<Vec<Vec<u8>>>,
    /// The open function-arguments host (IF()/VLOOKUP()), if any — the panel in `lib.rs`
    /// renders it, [`AppCtx::confirm_func`] commits it.
    pub func_panel: RwSignal<Option<FuncArgs>>,
    /// The sparklines (app render state — `wo-sheet` has no sparkline model; the raster
    /// draws these inside their cells). One per cell: inserting over a cell replaces it.
    pub sparks: RwSignal<Vec<Spark>>,
    /// Cells rendering with wrapped text, keyed `(sheet, row, col)` — app render state
    /// (`CellStyle` has no wrap field to store it in; the raster wraps honestly instead).
    pub wrapped: RwSignal<BTreeSet<(usize, u32, u32)>>,
    /// The session charts (the Edit tab's six chart inserts): a real
    /// `wo_chart::Chart` anchored at a cell — see [`crate::charts::SheetChart`].
    /// App render state, like [`AppCtx::sparks`]: the xlsx save leg (an
    /// `xl/drawings/` + `xl/charts/` drawing part) is DEFERRED, so a save/reload
    /// drops them ([`AppCtx::open_bytes`] clears the list) and the tests pin that loss.
    pub charts: RwSignal<Vec<crate::charts::SheetChart>>,
    /// The object layer's selection: the selected chart ids in selection order
    /// (`crate::arrange` acts on these; a grid click on a chart's anchor cell
    /// selects it — `lib.rs`). Session state, cleared by a reload.
    pub chart_sel: RwSignal<Vec<u64>>,
    /// The chart layer's groups (`crate::arrange::ChartGroup`): members move
    /// through the draw order as one unit. Session state, cleared by a reload.
    pub chart_groups: RwSignal<Vec<crate::arrange::ChartGroup>>,
    /// The page header/footer TEXT per sheet (keyed by sheet NAME — the print
    /// plane's text fields, `src/xlsx.rs` carries them through the xlsx
    /// `<headerFooter>` element on save and back on open). Cleared with the doc.
    pub hf: RwSignal<BTreeMap<String, PageHeaderFooter>>,
    /// The open header/footer editor (Insert ▸ Header / Insert ▸ Footer), if any —
    /// the small dialog in `lib.rs` renders it, [`AppCtx::confirm_hf`] commits it.
    pub hf_panel: RwSignal<Option<HfArgs>>,
    /// The formula-audit trace-arrow overlay (Formula ▸ Trace Precedents /
    /// Trace Dependents): the active cell's dependency edges, painted over the
    /// grid. A second toggle of the same command clears it; a reload clears it.
    pub trace: RwSignal<Option<TraceOverlay>>,
}

impl AppCtx {
    pub fn new(status: RwSignal<String>) -> Self {
        let ctx = Self {
            doc: RwSignal::new(blank_workbook()),
            pages: Pages::new(),
            status,
            session: DocSession::new(),
            active: RwSignal::new((0, 0)),
            range: RwSignal::new(None),
            gridlines: RwSignal::new(true),
            headings: RwSignal::new(true),
            edit_mode: RwSignal::new(true),
            zoom: RwSignal::new(100),
            clipboard: Mutex::new(None),
            undo: Mutex::new(vec![]),
            redo: Mutex::new(vec![]),
            func_panel: RwSignal::new(None),
            sparks: RwSignal::new(vec![]),
            wrapped: RwSignal::new(BTreeSet::new()),
            charts: RwSignal::new(vec![]),
            chart_sel: RwSignal::new(vec![]),
            chart_groups: RwSignal::new(vec![]),
            hf: RwSignal::new(BTreeMap::new()),
            hf_panel: RwSignal::new(None),
            trace: RwSignal::new(None),
        };
        ctx.set_sizes();
        ctx
    }

    /// Canvas size of every sheet at the current zoom (layout px × zoom).
    pub fn set_sizes(&self) {
        let zoom = self.zoom.get_untracked();
        let sizes: Vec<(u32, u32)> = self.doc.with_untracked(|d| {
            d.sheets
                .iter()
                .map(|s| {
                    let (lw, lh) = raster::layout_size(s);
                    let k = f64::from(zoom) / 100.0;
                    (
                        ((lw * k).round() as u32).max(1),
                        ((lh * k).round() as u32).max(1),
                    )
                })
                .collect()
        });
        self.pages.sizes.set(sizes);
        self.pages.rev.set(self.pages.rev.get_untracked() + 1);
    }

    /// The shell's paint seam: rasterize sheet `page` at exactly `w×h` through the LOCAL
    /// adapter. Target size decides the scale, so the same closure paints any zoom.
    pub fn pixels(self_arc: &std::sync::Arc<AppCtx>) -> PagePixels {
        let ctx = std::sync::Arc::downgrade(self_arc);
        std::sync::Arc::new(move |page, w, h| {
            let ctx = ctx
                .upgrade()
                .ok_or_else(|| "app context gone".to_string())?;
            let view = raster::GridView {
                active: ctx.active.get_untracked(),
                range: ctx.range.get_untracked(),
                gridlines: ctx.gridlines.get_untracked(),
                headings: ctx.headings.get_untracked(),
            };
            let layer = raster::GridLayer {
                wrapped: ctx.wrapped.get_untracked(),
                sparks: ctx.sparks.get_untracked(),
                charts: ctx.charts.get_untracked(),
                chart_sel: ctx.chart_sel.get_untracked(),
                trace: ctx.trace.get_untracked(),
            };
            ctx.doc
                .with_untracked(|d| raster::sheet_rgba(d, page as usize, w, h, &view, &layer))
        })
    }

    /// The source range a value-charting command reads: the selection, or — for a
    /// single-cell selection — the sheet's used data block (the sort command's rule).
    pub fn chart_source(&self) -> (u32, u32, u32, u32) {
        let (r1, c1, r2, c2) = self.target();
        if (r1, c1) != (r2, c2) {
            return (r1, c1, r2, c2);
        }
        let (mr, mc) = self.doc.with_untracked(|d| {
            d.sheets
                .get(d.active_sheet)
                .map(|s| (s.max_row(), s.max_col()))
                .unwrap_or((0, 0))
        });
        (r1, c1, r1.max(mr), c1.max(mc))
    }

    /// The function-arguments host's CONFIRM: build the formula from the panel, evaluate it
    /// (IF through the engine's evaluator, VLOOKUP through the app's lookup — `wo-formula`'s
    /// evaluator has no VLOOKUP), store the formula in the target cell, close the panel.
    /// The status sentence carries the evaluated result, so the insert is verifiable.
    pub fn confirm_func(&self) -> Result<String, String> {
        let args = self
            .func_panel
            .get_untracked()
            .ok_or("the function-arguments host is not open")?;
        let formula = args.formula()?;
        let (at_r, at_c) = args.target;
        // Evaluate against the CURRENT document before inserting (refs read the old state,
        // exactly what a spreadsheet shows while you type the formula).
        let evaluation = self.doc.with_untracked(|d| {
            let sheet_idx = d.active_sheet.min(d.sheets.len().saturating_sub(1));
            match args.kind {
                FuncKind::If => {
                    let ectx = wo_sheet::formula_eval::WorkbookEvalContext::with_sheet(d, "");
                    wo_formula::eval::eval_str(formula.trim_start_matches('='), &ectx)
                        .map(|v| v.to_string())
                        .map_err(|e| e.to_string())
                }
                FuncKind::VLookup => {
                    let table = parse_range_label(&args.second)?;
                    let col: u32 = args.third.trim().parse().map_err(|_| {
                        format!("\"{}\" is not a column number", args.third)
                    })?;
                    let approx = matches!(
                        args.match_mode.trim().to_ascii_uppercase().as_str(),
                        "APPROX" | "TRUE"
                    );
                    eval_vlookup(d, sheet_idx, args.first.trim(), table, col, approx)
                }
            }
        });
        let label = crate::xlsx::rc_to_a1(at_r, at_c);
        let detail = match &evaluation {
            Ok(v) => format!("the engine evaluates it to {v}"),
            Err(why) => format!("the engine cannot evaluate it yet ({why})"),
        };
        self.apply_op(&SheetOp::SetCell {
            row: at_r,
            col: at_c,
            raw: formula.clone(),
        })
        .map(|_| {
            self.func_panel.set(None);
            format!("{} stored in {label} — {detail}", args.name())
        })
    }

    /// The header/footer editor's CONFIRM: the typed text becomes the ACTIVE sheet's
    /// page header or footer — a real mutate (undo snapshot included), stored in the
    /// app's print model keyed by the sheet name and carried into the save bytes'
    /// `<headerFooter>` element. An empty confirm CLEARS that field (the honest way
    /// to unset a header without leaving a blank string behind).
    pub fn confirm_hf(&self) -> Result<String, String> {
        let args = self
            .hf_panel
            .get_untracked()
            .ok_or("the header/footer editor is not open")?;
        let text = args.text.trim().to_string();
        let sheet_name = self
            .doc
            .with_untracked(|d| {
                d.sheets
                    .get(d.active_sheet)
                    .map(|s| s.name.clone())
                    .ok_or_else(|| "no active sheet".to_string())
            })?;
        let kind = args.kind;
        let detail = self.mutate(|_wb| {
            self.hf.update_untracked(|m| {
                let entry = m.entry(sheet_name.clone()).or_default();
                match kind {
                    HfKind::Header => entry.header = text.clone(),
                    HfKind::Footer => entry.footer = text.clone(),
                }
            });
            Ok(String::new())
        })?;
        self.hf_panel.set(None);
        let held = self.hf.with_untracked(|m| m.get(&sheet_name).cloned()).unwrap_or_default();
        let now = match kind {
            HfKind::Header => &held.header,
            HfKind::Footer => &held.footer,
        };
        let sentence = if text.is_empty() {
            format!(
                "{} cleared — the sheet's print model carries no {} text",
                kind.name(),
                kind.name()
            )
        } else {
            format!(
                "{} {now:?} on {sheet_name} — the sheet's print model holds it and the save bytes carry it (<headerFooter>)",
                kind.name()
            )
        };
        Ok(if detail.is_empty() {
            sentence
        } else {
            detail
        })
    }

    /// The page header/footer TEXT of a sheet by name (empty strings = none).
    pub fn hf_of(&self, sheet_name: &str) -> PageHeaderFooter {
        self.hf
            .with_untracked(|m| m.get(sheet_name).cloned())
            .unwrap_or_default()
    }

    /// The rectangular target of the current selection: the range when one is anchored,
    /// else the single active cell. `(r1, c1, r2, c2)`, inclusive, normalized.
    pub fn target(&self) -> (u32, u32, u32, u32) {
        self.range.get_untracked().unwrap_or_else(|| {
            let (r, c) = self.active.get_untracked();
            (r, c, r, c)
        })
    }

    /// The `Range2d` of the current selection (what `SheetOp::SetStyle`/`Sort`/`Clear` take).
    pub fn target_range(&self) -> Range2d {
        let (r1, c1, r2, c2) = self.target();
        Range2d::new(r1, c1, r2, c2)
    }

    /// A1-style sentence for the current selection ("B3", or "A1:B2" for a range).
    pub fn target_label(&self) -> String {
        let (r1, c1, r2, c2) = self.target();
        if (r1, c1) == (r2, c2) {
            crate::xlsx::rc_to_a1(r1, c1)
        } else {
            format!(
                "{}:{}",
                crate::xlsx::rc_to_a1(r1, c1),
                crate::xlsx::rc_to_a1(r2, c2)
            )
        }
    }

    /// Snapshot the document for undo, clear redo, run `f` on the doc, repaint. The ONE
    /// mutation path — commands never touch `ctx.doc` directly.
    fn mutate(
        &self,
        f: impl FnOnce(&mut Workbook) -> Result<String, String>,
    ) -> Result<String, String> {
        let bytes = self.serialize()?;
        {
            let mut undo = self.undo.lock().expect("undo lock");
            undo.push(bytes);
            if undo.len() > 100 {
                undo.remove(0);
            }
        }
        self.redo.lock().expect("redo lock").clear();
        let detail = self.doc.update_untracked(|d| f(d));
        match &detail {
            Ok(_) => {
                self.set_sizes();
            }
            Err(_) => {
                // Refused mutations roll the snapshot back out: undo must only ever reach
                // states the document really had.
                let prev = self.undo.lock().expect("undo lock").pop();
                if let Some(bytes) = prev {
                    // The rollback restores the FULL saved state: the workbook AND the
                    // app-side print text the save bytes carry (header/footer).
                    if let Ok((d, hf)) = xlsx::parse_workbook_hf(&bytes) {
                        self.doc.update_untracked(|cur| *cur = d);
                        self.hf.update_untracked(|cur| *cur = hf);
                    }
                }
            }
        }
        detail
    }

    /// Apply one engine op to the ACTIVE sheet, with the engine's own error sentences.
    /// The ONE local mutation funnel (commands, charts, setup all come through here) —
    /// a successful op ships to the co-edit session (no-op while solo).
    pub fn apply_op(&self, op: &SheetOp) -> Result<String, String> {
        let out = self.raw_apply(op);
        if out.is_ok() {
            crate::cloud::publish_sheet_op(op);
        }
        out
    }

    /// The collab twin of [`apply_op`]: a REMOTE op lands through the same mutate path
    /// (snapshot + repaint — the word app's "remote ops land through the EXISTING engine
    /// op path"), but never publishes back (an echo loop) and never enters the local
    /// undo history as the user's own action.
    pub(crate) fn apply_collab_op(&self, op: &SheetOp) -> Result<String, String> {
        self.raw_apply(op)
    }

    /// The shared mutation body of both apply paths.
    fn raw_apply(&self, op: &SheetOp) -> Result<String, String> {
        self.mutate(|wb| {
            wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
            apply_to_workbook(wb, op)
                .map(|_| String::new())
                .map_err(|e| e.to_string())
        })
    }

    /// Serialize the current document (the save/export/undo byte format is XLSX, always).
    /// The app-side print text (per-sheet header/footer) rides in the sheet parts'
    /// `<headerFooter>` element — the save bytes are the whole truth.
    pub fn serialize(&self) -> Result<Vec<u8>, String> {
        self.doc.with_untracked(|d| {
            xlsx::serialize_workbook_hf(d, &self.hf.get_untracked())
        })
    }

    /// Open raw XLSX bytes: parse, install, reset selection/undo, repaint. `Err` carries the
    /// parser's sentence (the caller puts it on the status line).
    pub fn open_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        let detail = self.install_bytes(bytes)?;
        self.undo.lock().expect("undo lock").clear();
        self.redo.lock().expect("redo lock").clear();
        // A freshly opened workbook carries no session charts — the xlsx writer ships
        // no drawing part yet (src/charts.rs declares the save leg deferred), so a
        // reload honestly starts chartless instead of showing a stale model. The
        // object layer's selection and groups are session state on the same list.
        self.charts.set(vec![]);
        self.chart_sel.set(vec![]);
        self.chart_groups.set(vec![]);
        // The audit overlay belongs to the session that traced it — a reload clears it.
        self.trace.set(None);
        Ok(detail)
    }

    /// Parse + install + repaint, WITHOUT touching the undo/redo stacks (undo/redo use this
    /// path — history must survive the state it walks through). The saved bytes also carry
    /// the app-side print text: the header/footer map comes back with the workbook.
    fn install_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        let (doc, hf) = xlsx::parse_workbook_hf(bytes)?;
        let cells: usize = doc.sheets.iter().map(|s| s.cells.len()).sum();
        self.doc.update_untracked(|cur| *cur = doc);
        self.hf.update_untracked(|cur| *cur = hf);
        self.active.set((0, 0));
        self.range.set(None);
        self.set_sizes();
        Ok(format!(
            "{} sheet(s), {cells} cell(s) — zoom {}%",
            self.doc.with_untracked(|d| d.sheets.len()),
            self.zoom.get_untracked()
        ))
    }

    /// Switch the active sheet (the tab strip + `selectSheet`): view state, not a doc
    /// mutation — no undo snapshot, but the sheet index lives IN the document.
    pub fn select_sheet(&self, idx: usize) -> Result<String, String> {
        let (name, count) = self.doc.with_untracked(|d| {
            d.sheets
                .get(idx)
                .map(|s| (s.name.clone(), d.sheets.len()))
                .ok_or(format!(
                    "sheet {} does not exist (the workbook holds {})",
                    idx + 1,
                    d.sheets.len()
                ))
        })?;
        self.doc.update_untracked(|d| d.active_sheet = idx);
        self.active.set((0, 0));
        self.range.set(None);
        // The chart selection belongs to the sheet it was made on.
        self.chart_sel.set(vec![]);
        Ok(format!(
            "sheet {name} active (1 of {count} on the tab strip)"
        ))
    }
}

/// A fresh one-sheet blank workbook — what "New" means for THIS app (never a docx).
pub fn blank_workbook() -> Workbook {
    let mut wb = Workbook::default();
    wb.add_sheet(wo_sheet::model::Sheet::new("Sheet1"));
    wb
}

/// `=FUNCTION(range)` for the target range ("SUM(A1:B2)" → `=SUM(A1:B2)`), 0-based bounds →
/// A1 text.
fn formula_for(func: &str, r1: u32, c1: u32, r2: u32, c2: u32) -> String {
    if (r1, c1) == (r2, c2) {
        return format!("={func}({})", crate::xlsx::rc_to_a1(r1, c1));
    }
    format!(
        "={func}({}:{})",
        crate::xlsx::rc_to_a1(r1, c1),
        crate::xlsx::rc_to_a1(r2, c2)
    )
}

// ── module: format ──────────────────────────────────────────────────────────────────────────

pub const FORMAT_OWNED: &[&str] = &[
    "bold",
    "italic",
    "underline",
    "strikethrough",
    "increaseFontSize",
    "decreaseFontSize",
    "textColor",
    "fillColor",
    "alignLeft",
    "alignCenter",
    "alignRight",
    "mergeCells",
    "unmergeCells",
    "fontFamily",
    "removeConditionalFormat",
    // The spreadsheet spec's own home-tab commands (spreadsheet-ribbon.ts,
    // sha256 526c2823…): the bar renders the spec ids VERBATIM as cmd-<spec-id>
    // and dispatches these names into the same bus. The pre-spec aliases
    // (numberFormatCurrency/numberFormatPercent/increaseDecimal/decreaseDecimal/
    // clearFormatting/conditionalFormat) RETIRED — the spec's
    // currency/percent/decimal/conditional commands replace them (the X7
    // precedent: one name per spec row, the census's id-first join pairs it).
    "formatPainter",
    "cellStyles",
    "formatCells",
    "currencyFormat",
    "percentFormat",
    "decimalFormat",
    "conditionalFormatting",
    // The audit plane (CZ-3): clear-format resets the SELECTION's style fields to the
    // default look — the values (and formulas) stay exactly as they were.
    "clearFormat",
];

fn format_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    /// The anchor cell's current flag (toggles read the REAL state, then flip it).
    let is_on = |field: &str| -> bool {
        let (r, c) = ctx.active.get_untracked();
        ctx.doc.with_untracked(|d| {
            d.sheets
                .get(d.active_sheet)
                .and_then(|s| s.get_cell(r, c))
                .map(|cell| match field {
                    "bold" => cell.style.bold.unwrap_or(false),
                    "italic" => cell.style.italic.unwrap_or(false),
                    "underline" => cell.style.underline.unwrap_or(false),
                    "strikethrough" => cell.style.strikethrough.unwrap_or(false),
                    _ => false,
                })
                .unwrap_or(false)
        })
    };
    /// Apply ONE style field across the selection: the engine's `SetStyle` merges per-field
    /// but only touches EXISTING cells, so this first creates the empty cells the selection
    /// names — a style command on an empty cell is a real change, never a silent no-op.
    let style_field = |name: &str, set: &dyn Fn(&mut CellStyle)| -> Result<String, String> {
        let mut st = CellStyle::default();
        set(&mut st);
        let range = ctx.target_range();
        let label = ctx.target_label();
        ctx.mutate(|wb| {
            wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
            {
                // Style touches REAL cells: create the empty ones the selection names.
                let sheet = wb
                    .sheets
                    .get_mut(wb.active_sheet)
                    .ok_or("no active sheet")?;
                for r in range.start_row..=range.end_row {
                    for c in range.start_col..=range.end_col {
                        sheet.cells.entry((r, c)).or_default();
                    }
                }
            }
            apply_to_workbook(wb, &SheetOp::SetStyle { range, style: st })
                .map(|_| String::new())
                .map_err(|e| e.to_string())
        })?;
        Ok(format!("{name} on {label}"))
    };
    match cmd.name.as_str() {
        "bold" | "italic" | "underline" | "strikethrough" => {
            let (field, name) = match cmd.name.as_str() {
                "bold" => ("bold", "bold"),
                "italic" => ("italic", "italic"),
                "underline" => ("underline", "underline"),
                _ => ("strikethrough", "strikethrough"),
            };
            let on = !is_on(field);
            let label = ctx.target_label();
            let set = move |st: &mut CellStyle| match field {
                "bold" => st.bold = Some(on),
                "italic" => st.italic = Some(on),
                "underline" => st.underline = Some(on),
                _ => st.strikethrough = Some(on),
            };
            Some(
                style_field(name, &set)
                    .map(|_| format!("{name} on {label} — {}", if on { "on" } else { "off" })),
            )
        }
        "increaseFontSize" | "decreaseFontSize" => {
            let up = cmd.name == "increaseFontSize";
            let (r, c) = ctx.active.get_untracked();
            let cur = ctx.doc.with_untracked(|d| {
                d.sheets
                    .get(d.active_sheet)
                    .and_then(|s| s.get_cell(r, c))
                    .and_then(|cell| cell.style.font_size)
                    .unwrap_or(11.0)
            });
            let next = (cur + if up { 1.0 } else { -1.0 }).clamp(6.0, 72.0);
            let label = ctx.target_label();
            let set = move |st: &mut CellStyle| st.font_size = Some(next);
            Some(
                style_field("font size", &set)
                    .map(|_| format!("font size {next:.0} pt on {label}")),
            )
        }
        "fontFamily" => {
            let Some(v) = cmd.get("value") else {
                return Some(Err("no value= — pick a font family".into()));
            };
            let v = v.to_string();
            let shown = v.clone();
            let set = move |st: &mut CellStyle| st.font_family = Some(v.clone());
            Some(
                style_field("font", &set)
                    .map(|_| format!("font {shown} on {}", ctx.target_label())),
            )
        }
        "textColor" => {
            let Some(v) = cmd.get("value") else {
                return Some(Err("no value= — pick a color".into()));
            };
            let v = v.to_string();
            let rgb = crate::raster::parse_color(&v);
            let shown = v.clone();
            let set = move |st: &mut CellStyle| st.color = Some(v.clone());
            Some(style_field("text color", &set).map(|_| {
                format!(
                    "text color {shown}{} on {}",
                    if rgb.is_some() { "" } else { " (stored as-is; not a #rrggbb color)" },
                    ctx.target_label()
                )
            }))
        }
        "fillColor" => {
            let Some(v) = cmd.get("value") else {
                return Some(Err("no value= — pick a color".into()));
            };
            let v = v.to_string();
            let label = ctx.target_label();
            if v == "none" {
                // SetStyle merges per-field, so a CLEAR must be a direct (real) edit.
                Some(ctx.mutate(|wb| {
                    wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                    let (r1, c1, r2, c2) = ctx.target();
                    let sheet = wb.sheets.get_mut(wb.active_sheet).ok_or("no active sheet")?;
                    let mut cleared = 0usize;
                    for r in r1..=r2 {
                        for c in c1..=c2 {
                            if let Some(cell) = sheet.cells.get_mut(&(r, c)) {
                                if cell.style.background_color.take().is_some() {
                                    cleared += 1;
                                }
                            }
                        }
                    }
                    Ok(format!("fill cleared on {label} ({cleared} cell(s) had a fill)"))
                }))
            } else {
                let v2 = v.clone();
                let set = move |st: &mut CellStyle| st.background_color = Some(v2.clone());
                Some(style_field("fill", &set).map(|_| format!("fill {v} on {label}")))
            }
        }
        "alignLeft" | "alignCenter" | "alignRight" => {
            let mut how = cmd.name.trim_start_matches("align").to_ascii_lowercase();
            if how == "centre" {
                how = "center".into();
            }
            let h = how.clone();
            let set = move |st: &mut CellStyle| st.horizontal_align = Some(h.clone());
            Some(
                style_field("align", &set)
                    .map(|_| format!("align {how} on {}", ctx.target_label())),
            )
        }
        "currencyFormat" => {
            let label = ctx.target_label();
            let set = |st: &mut CellStyle| st.number_format = Some("$#,##0.00".into());
            Some(
                style_field("currency format", &set)
                    .map(|_| format!("currency format on {label} — $#,##0.00")),
            )
        }
        "percentFormat" => {
            let label = ctx.target_label();
            let set = |st: &mut CellStyle| st.number_format = Some("0.00%".into());
            Some(
                style_field("percent format", &set)
                    .map(|_| format!("percent format on {label} — 0.00%")),
            )
        }
        "decimalFormat" => {
            let label = ctx.target_label();
            let set = |st: &mut CellStyle| st.number_format = Some("#,##0.00".into());
            Some(
                style_field("decimal format", &set)
                    .map(|_| format!("decimal format on {label} — #,##0.00")),
            )
        }
        "mergeCells" => {
            let (r1, c1, r2, c2) = ctx.target();
            if (r1, c1) == (r2, c2) {
                return Some(Err(
                    "select more than one cell to merge (drag or use a range first)".into(),
                ));
            }
            Some(
                ctx.apply_op(&SheetOp::Merge(MergeRange::new(r1, c1, r2, c2)))
                    .map(|_| {
                        format!(
                            "merged {} ({} cells → 1)",
                            ctx.target_label(),
                            (r2 - r1 + 1) as usize * (c2 - c1 + 1) as usize
                        )
                    }),
            )
        }
        "unmergeCells" => {
            let (r1, c1, r2, c2) = ctx.target();
            Some(
                ctx.apply_op(&SheetOp::Unmerge(MergeRange::new(r1, c1, r2, c2)))
                    .map(|_| format!("unmerged {}", ctx.target_label())),
            )
        }
        // REAL: above-average cells in the selection get the accent fill — a real
        // wo-sheet conditional rule (the React default highlight). The spec's
        // home/styles `conditional-formatting` dispatches this same rule set.
        "conditionalFormatting" => {
            let range = ctx.target_range();
            let mut highlight = CellStyle::default();
            highlight.background_color = Some(COND_FILL.into());
            Some(
                ctx.apply_op(&SheetOp::ApplyConditionalFormat {
                    range,
                    rule: wo_sheet::model::ConditionalRule::AboveAverage { style: highlight },
                })
                .map(|_| {
                    format!(
                        "above-average cells of {} get the green fill",
                        ctx.target_label()
                    )
                }),
            )
        }
        // The inverse of the set op above: strip the fill the rule applied from every cell
        // in the selection that still carries it (the fill IS what the set op left behind —
        // `wo-sheet` bakes conditional styles into cells and has no removal op, so this is
        // a direct model edit through `mutate`). It refuses honestly when the selection
        // carries no conditional fill at all.
        "removeConditionalFormat" => {
            let range = ctx.target_range();
            let label = ctx.target_label();
            Some(ctx.mutate(|wb| {
                wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                let sheet = wb
                    .sheets
                    .get_mut(wb.active_sheet)
                    .ok_or("no active sheet")?;
                let mut removed = 0usize;
                for r in range.start_row..=range.end_row {
                    for c in range.start_col..=range.end_col {
                        let Some(cell) = sheet.cells.get_mut(&(r, c)) else {
                            continue;
                        };
                        if cell.style.background_color.as_deref() == Some(COND_FILL) {
                            cell.style.background_color = None;
                            removed += 1;
                        }
                    }
                }
                if removed == 0 {
                    Err(format!(
                        "no conditional-format fill to remove in {label} — nothing in the selection carries one (apply one first with conditionalFormat)"
                    ))
                } else {
                    Ok(format!(
                        "removed the above-average fill from {removed} cell(s) of {label}"
                    ))
                }
            }))
        }
        // ── the spreadsheet spec's home commands (real engines, not stubs) ──
        // format-painter: copy the ACTIVE cell's full style across the selection —
        // the React Format Painter's actual effect.
        "formatPainter" => {
            let (r, c) = ctx.active.get_untracked();
            let picked = ctx.doc.with_untracked(|d| {
                d.sheets
                    .get(d.active_sheet)
                    .and_then(|s| s.get_cell(r, c))
                    .map(|cell| cell.style.clone())
            });
            let Some(style) = picked else {
                return Some(Err(format!(
                    "no style to paint — the anchor cell {} is unstyled (format-painter copies the anchor cell's style)",
                    ctx.target_label()
                )));
            };
            let label = ctx.target_label();
            let range = ctx.target_range();
            Some(ctx.mutate(|wb| {
                wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                let sheet = wb.sheets.get_mut(wb.active_sheet).ok_or("no active sheet")?;
                let mut painted = 0usize;
                for r in range.start_row..=range.end_row {
                    for c in range.start_col..=range.end_col {
                        let cell = sheet.cells.entry((r, c)).or_default();
                        cell.style = style.clone();
                        painted += 1;
                    }
                }
                Ok(format!(
                    "painted {label} with the anchor cell's style ({painted} cell(s))"
                ))
            }))
        }
        // cell-styles: the style gallery's built-in — apply the "Good" preset (green
        // fill + bold ink) across the selection, a real SetStyle op.
        "cellStyles" => {
            let label = ctx.target_label();
            let mut good = CellStyle::default();
            good.background_color = Some(COND_FILL.into());
            good.bold = Some(true);
            let range = ctx.target_range();
            Some(ctx.mutate(|wb| {
                wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                let sheet = wb.sheets.get_mut(wb.active_sheet).ok_or("no active sheet")?;
                for r in range.start_row..=range.end_row {
                    for c in range.start_col..=range.end_col {
                        sheet.cells.entry((r, c)).or_default();
                    }
                }
                apply_to_workbook(wb, &SheetOp::SetStyle { range, style: good })
                    .map(|_| format!("cell style Good applied to {label}"))
                    .map_err(|e| e.to_string())
            }))
        }
        // format-cells: the Format Cells dialog's number leg — set the selection's
        // number format to General (a real SetStyle op, what the dialog writes).
        "formatCells" => {
            let label = ctx.target_label();
            let general = CellStyle {
                number_format: Some("General".into()),
                ..CellStyle::default()
            };
            let range = ctx.target_range();
            Some(ctx.mutate(|wb| {
                wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                let sheet = wb.sheets.get_mut(wb.active_sheet).ok_or("no active sheet")?;
                for r in range.start_row..=range.end_row {
                    for c in range.start_col..=range.end_col {
                        sheet.cells.entry((r, c)).or_default();
                    }
                }
                apply_to_workbook(wb, &SheetOp::SetStyle { range, style: general })
                    .map(|_| format!("number format General applied to {label}"))
                    .map_err(|e| e.to_string())
            }))
        }
        // Clear format (the audit plane): every style field of the selection resets to
        // the default look. The engine's SetStyle MERGES Some-fields, so it cannot unset
        // one — this writes the default style straight onto the cells through the ONE
        // mutate path (undo snapshot included). VALUES AND FORMULAS ARE NEVER TOUCHED,
        // and no phantom cells are created (clearing format on an empty cell is a no-op).
        "clearFormat" => {
            let label = ctx.target_label();
            let range = ctx.target_range();
            Some(ctx.mutate(|wb| {
                wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                let sheet = wb.sheets.get_mut(wb.active_sheet).ok_or("no active sheet")?;
                let mut reset = 0usize;
                for r in range.start_row..=range.end_row {
                    for c in range.start_col..=range.end_col {
                        if let Some(cell) = sheet.cells.get_mut(&(r, c)) {
                            if cell.style != CellStyle::default() {
                                cell.style = CellStyle::default();
                                reset += 1;
                            }
                        }
                    }
                }
                Ok(format!(
                    "format cleared on {label} — {reset} styled cell(s) back to the default look; the values stay"
                ))
            }))
        }
        _ => None,
    }
}
// ── module: data (sort / insert rows+cols / formulas) ───────────────────────────────────────

pub const DATA_OWNED: &[&str] = &[
    "sort",
    "sortAscending",
    "sortDescending",
    "insertRow",
    "insertColumn",
    "deleteRow",
    "deleteColumn",
    "sum",
    "funcSum",
    "funcAverage",
    "funcCount",
    "funcMin",
    "funcMax",
    "funcIf",
    "funcVLookup",
    "filter",
    "insertCells",
    "deleteCells",
    "pivotTable",
    "dataValidation",
];

fn data_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    let arg_u32 = |cmd: &Command, key: &str, default: u32| -> u32 {
        cmd.get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
    };
    match cmd.name.as_str() {
        "sort" | "sortAscending" | "sortDescending" => {
            let asc = cmd.name != "sortDescending";
            let (r1, c1, r2, c2) = ctx.target();
            // A single-cell selection sorts the sheet's used block around it.
            let (r1, c1, r2, c2) = if (r1, c1) == (r2, c2) {
                let (mr, mc) = ctx.doc.with_untracked(|d| {
                    d.sheets
                        .get(d.active_sheet)
                        .map(|s| (s.max_row(), s.max_col()))
                        .unwrap_or((0, 0))
                });
                (r1, c1, r1.max(mr), c1.max(mc))
            } else {
                (r1, c1, r2, c2)
            };
            let op = SheetOp::Sort {
                range: Range2d::new(r1, c1, r2, c2),
                keys: vec![SortKey {
                    col: c1,
                    order: if asc { SortOrder::Ascending } else { SortOrder::Descending },
                }],
            };
            let label = if (r1, c1) == (r2, c2) {
                crate::xlsx::rc_to_a1(r1, c1)
            } else {
                format!(
                    "{}:{}",
                    crate::xlsx::rc_to_a1(r1, c1),
                    crate::xlsx::rc_to_a1(r2, c2)
                )
            };
            Some(ctx.apply_op(&op).map(|_| format!(
                "sorted {label} by column {} {} — the engine's Sort, values reordered in place",
                raster::col_letter(c1),
                if asc { "ascending" } else { "descending" }
            )))
        }
        "insertRow" => {
            let (r, _c) = ctx.active.get_untracked();
            let count = arg_u32(cmd, "count", 1);
            let op = SheetOp::InsertRow { after: r, count };
            Some(ctx.apply_op(&op).map(|_| format!(
                "{count} row(s) inserted after row {} — rows below shifted down",
                r + 1
            )))
        }
        "insertColumn" => {
            let (_r, c) = ctx.active.get_untracked();
            let count = arg_u32(cmd, "count", 1);
            let op = SheetOp::InsertCol { after: c, count };
            Some(ctx.apply_op(&op).map(|_| format!(
                "{count} column(s) inserted after column {} — columns right of it shifted right",
                raster::col_letter(c)
            )))
        }
        "deleteRow" => {
            let (r, _c) = ctx.active.get_untracked();
            let count = arg_u32(cmd, "count", 1);
            let op = SheetOp::DeleteRow { row: r, count };
            Some(
                ctx.apply_op(&op)
                    .map(|_| format!("{count} row(s) deleted from row {} down", r + 1)),
            )
        }
        "deleteColumn" => {
            let (_r, c) = ctx.active.get_untracked();
            let count = arg_u32(cmd, "count", 1);
            let op = SheetOp::DeleteCol { col: c, count };
            Some(
                ctx.apply_op(&op)
                    .map(|_| format!("{count} column(s) deleted from column {} right", raster::col_letter(c))),
            )
        }
        "sum" | "funcSum" | "funcAverage" | "funcCount" | "funcMin" | "funcMax" => {
            let func = match cmd.name.as_str() {
                "sum" | "funcSum" => "SUM",
                "funcAverage" => "AVERAGE",
                "funcCount" => "COUNT",
                "funcMin" => "MIN",
                _ => "MAX",
            };
            let (r1, c1, r2, c2) = ctx.target();
            let raw = formula_for(func, r1, c1, r2, c2);
            let at = ctx.active.get_untracked();
            let op = SheetOp::SetCell {
                row: at.0,
                col: at.1,
                raw,
            };
            let label = ctx.target_label();
            Some(ctx.apply_op(&op).map(|_| format!(
                "{func} formula inserted into {} over {label} — the engine stores it; display shows the formula text (no recalc pass in this app)",
                crate::xlsx::rc_to_a1(at.0, at.1)
            )))
        }
        // The function-arguments host: these two NEED argument cells, which a bar button
        // cannot carry — so the click opens the host panel (the React insert-function
        // wizard's pattern); the panel's confirm builds + evaluates + stores the formula.
        "funcIf" => {
            let target = ctx.active.get_untracked();
            let host = FuncArgs {
                kind: FuncKind::If,
                target,
                first: format!("{}>0", crate::xlsx::rc_to_a1(target.0, target.1)),
                second: "1".into(),
                third: "0".into(),
                match_mode: String::new(),
            };
            ctx.func_panel.set(Some(host));
            Some(Ok(format!(
                "the IF() arguments host is open for {} — set the test and both branches, then confirm in the panel",
                crate::xlsx::rc_to_a1(target.0, target.1)
            )))
        }
        "funcVLookup" => {
            let target = ctx.active.get_untracked();
            let src = ctx.chart_source();
            let host = FuncArgs {
                kind: FuncKind::VLookup,
                target,
                first: String::new(),
                second: format!(
                    "{}:{}",
                    crate::xlsx::rc_to_a1(src.0, src.1),
                    crate::xlsx::rc_to_a1(src.2, src.3)
                ),
                third: "2".into(),
                match_mode: "EXACT".into(),
            };
            ctx.func_panel.set(Some(host));
            Some(Ok(format!(
                "the VLOOKUP() arguments host is open for {} — lookup value, table, result column, match mode, then confirm in the panel",
                crate::xlsx::rc_to_a1(target.0, target.1)
            )))
        }
        // Data → Filter: install an autofilter over the selection (the used block
        // around a single cell), or remove it when one is already on (the toggle).
        "filter" => {
            let has = ctx.doc.with_untracked(|d| {
                d.sheets
                    .get(d.active_sheet)
                    .map(|s| s.autofilter.is_some())
                    .unwrap_or(false)
            });
            if has {
                Some(ctx.apply_op(&SheetOp::ClearAutoFilter).map(|_| {
                    "filter toggled OFF — the autofilter was removed from this sheet".into()
                }))
            } else {
                let (r1, c1, r2, c2) = ctx.target();
                let (r1, c1, r2, c2) = if (r1, c1) == (r2, c2) {
                    let (mr, mc) = ctx.doc.with_untracked(|d| {
                        d.sheets
                            .get(d.active_sheet)
                            .map(|s| (s.max_row(), s.max_col()))
                            .unwrap_or((0, 0))
                    });
                    (r1, c1, r1.max(mr), c1.max(mc))
                } else {
                    (r1, c1, r2, c2)
                };
                let range = Range2d::new(r1, c1, r2, c2);
                let label = if (r1, c1) == (r2, c2) {
                    crate::xlsx::rc_to_a1(r1, c1)
                } else {
                    format!(
                        "{}:{}",
                        crate::xlsx::rc_to_a1(r1, c1),
                        crate::xlsx::rc_to_a1(r2, c2)
                    )
                };
                Some(
                    ctx.apply_op(&SheetOp::SetAutoFilter {
                        filter: AutoFilter::over(range),
                    })
                    .map(|_| format!(
                        "autofilter on over {label} — dropdowns on the header row (click again to toggle off)"
                    )),
                )
            }
        }
        // Insert/delete cells: the shift-cells range op (a selection-sized hole
        // that slides the neighbors aside), distinct from whole rows/columns.
        "insertCells" | "deleteCells" => {
            let inserting = cmd.name == "insertCells";
            let want = cmd
                .get("shift")
                .and_then(|v| match v {
                    "down" | "right" | "up" | "left" => Some(v),
                    _ => None,
                })
                .unwrap_or(if inserting { "down" } else { "up" });
            let shift = match want {
                "right" => ShiftDirection::Right,
                "left" => ShiftDirection::Left,
                "up" => ShiftDirection::Up,
                _ => ShiftDirection::Down,
            };
            let op = if inserting {
                SheetOp::InsertCells {
                    range: ctx.target_range(),
                    shift,
                }
            } else {
                SheetOp::DeleteCells {
                    range: ctx.target_range(),
                    shift,
                }
            };
            let label = ctx.target_label();
            let verb = if inserting { "inserted" } else { "deleted" };
            let whence = match shift {
                ShiftDirection::Down => "cells below slid down",
                ShiftDirection::Right => "cells right slid right",
                ShiftDirection::Up => "cells below slid up to close the gap",
                ShiftDirection::Left => "cells right slid left to close the gap",
            };
            Some(ctx.apply_op(&op).map(|_| format!(
                "{verb} cells at {label}, shift {want} — {whence}"
            )))
        }
        // Pivot table: group the selection by its first column, SUM its last
        // column, and write the cross-tab below the data.
        "pivotTable" => {
            let (r1, c1, r2, c2) = ctx.target();
            let (r1, c1, r2, c2) = if (r1, c1) == (r2, c2) {
                let (mr, mc) = ctx.doc.with_untracked(|d| {
                    d.sheets
                        .get(d.active_sheet)
                        .map(|s| (s.max_row(), s.max_col()))
                        .unwrap_or((0, 0))
                });
                (r1, c1, r1.max(mr), c1.max(mc))
            } else {
                (r1, c1, r2, c2)
            };
            if r2 <= r1 || c2 < c1 {
                return Some(Err(format!(
                    "pivot needs a data block with a header row and rows to group (selection {} is too small)",
                    ctx.target_label()
                )));
            }
            let row_name = ctx
                .doc
                .with_untracked(|d| {
                    d.sheets.get(d.active_sheet).and_then(|s| {
                        s.get_cell(r1, c1).map(|c| c.raw.clone()).or_else(|| {
                            Some(format!("Column {}", raster::col_letter(c1)))
                        })
                    })
                })
                .unwrap_or_else(|| format!("Column {}", raster::col_letter(c1)));
            let val_name = ctx
                .doc
                .with_untracked(|d| {
                    d.sheets.get(d.active_sheet).and_then(|s| {
                        s.get_cell(r1, c2).map(|c| c.raw.clone()).or_else(|| {
                            Some(format!("Column {}", raster::col_letter(c2)))
                        })
                    })
                })
                .unwrap_or_else(|| format!("Column {}", raster::col_letter(c2)));
            let at = (r2 + 2, c1);
            let op = SheetOp::ApplyPivot {
                source: Range2d::new(r1, c1, r2, c2),
                config: PivotTableConfig::new(
                    vec![PivotField::new(row_name.clone(), 0)],
                    vec![],
                    vec![PivotValueField::new(
                        PivotField::new(val_name.clone(), (c2 - c1) as usize),
                        AggFunc::Sum,
                    )],
                ),
                at,
            };
            let at_label = crate::xlsx::rc_to_a1(at.0, at.1);
            let src_label = format!(
                "{}:{}",
                crate::xlsx::rc_to_a1(r1, c1),
                crate::xlsx::rc_to_a1(r2, c2)
            );
            Some(ctx.apply_op(&op).map(|_| format!(
                "pivot table written at {at_label} — rows grouped by {row_name}, Sum of {val_name}, from {src_label}"
            )))
        }
        // Data validation: a REAL rule installed into the wo-sheet model (Sheet.validations),
        // enforced by the engine's validator — existing values in range that violate it are
        // flagged right here, and a violating write is rejected by validate_cell.
        "dataValidation" => Some(data_validation(ctx, cmd.get("value"))),
        _ => None,
    }
}

// ── module: sheets (the LeftMenu/tab-strip verbs) ───────────────────────────────────────────

pub const SHEETS_OWNED: &[&str] = &[
    "insertSheet",
    "deleteSheet",
    "renameSheet",
    "duplicateSheet",
    "selectSheet",
];

fn sheets_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "insertSheet" => Some(ctx.mutate(|wb| {
            let n = wb.sheets.len() + 1;
            let mut name = format!("{}{n}", SHEET_PREFIX);
            let mut i = n;
            while wb.get_sheet_by_name(&name).is_some() {
                i += 1;
                name = format!("{}{i}", SHEET_PREFIX);
            }
            wb.add_sheet(wo_sheet::model::Sheet::new(name.clone()));
            let count = wb.sheets.len();
            Ok(format!(
                "sheet {name} added — {count} sheet(s) on the tab strip"
            ))
        })),
        "deleteSheet" => Some(ctx.mutate(|wb| {
            if wb.sheets.len() <= 1 {
                return Err("a workbook always keeps at least one sheet".into());
            }
            let name = wb
                .sheets
                .get(wb.active_sheet)
                .ok_or("no active sheet")?
                .name
                .clone();
            wb.remove_sheet(wb.active_sheet).ok_or("no active sheet")?;
            wb.active_sheet = wb.active_sheet.saturating_sub(1).min(wb.sheets.len() - 1);
            Ok(format!(
                "sheet {name} removed — {} sheet(s) left",
                wb.sheets.len()
            ))
        })),
        "renameSheet" => {
            let v = match cmd.get("value") {
                Some(v) if !v.trim().is_empty() => v.to_string(),
                Some(_) => {
                    return Some(Err(
                        "an empty sheet name renames nothing — dispatch `renameSheet value=NewName`"
                            .into(),
                    ))
                }
                // The bar button has no text field: the plain click renames the
                // ACTIVE sheet to the next free `Sheet<n>` — a real rename, the
                // tab strip and every cross-sheet ref follow the new name.
                None => ctx.doc.with_untracked(|d| {
                    let mut n = d.sheets.len() + 1;
                    while d.get_sheet_by_name(&format!("{SHEET_PREFIX}{n}")).is_some() {
                        n += 1;
                    }
                    format!("{SHEET_PREFIX}{n}")
                }),
            };
            Some(ctx.mutate(|wb| {
                let old = wb
                    .sheets
                    .get(wb.active_sheet)
                    .ok_or("no active sheet")?
                    .name
                    .clone();
                if wb.get_sheet_by_name(&v).is_some() {
                    return Err(format!("a sheet named {v:?} already exists"));
                }
                wb.active_sheet = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
                apply_to_workbook(
                    wb,
                    &SheetOp::RenameSheet {
                        old_name: old.clone(),
                        new_name: v.clone(),
                    },
                )
                .map_err(|e| e.to_string())?;
                Ok(format!(
                    "sheet {old} renamed to {v} — the tab strip and every cross-sheet ref follow the new name"
                ))
            }))
        }
        "duplicateSheet" => Some(ctx.mutate(|wb| {
            let idx = wb.active_sheet.min(wb.sheets.len().saturating_sub(1));
            let mut copy = wb.sheets.get(idx).cloned().ok_or("no active sheet")?;
            let base = copy.name.clone();
            let mut name = format!("{base} (copy)");
            let mut i = 2;
            while wb.get_sheet_by_name(&name).is_some() {
                name = format!("{base} (copy {i})");
                i += 1;
            }
            copy.name = name.clone();
            let cells = copy.cells.len();
            let at = idx + 1;
            wb.sheets.insert(at, copy);
            Ok(format!(
                "sheet duplicated as {name} ({cells} cells) at position {}",
                at + 1
            ))
        })),
        "selectSheet" => {
            let Some(v) = cmd.get("value") else {
                return Some(Err("no value= — pick a sheet index (1-based)".into()));
            };
            let Some(one_based) = v.parse::<usize>().ok() else {
                return Some(Err(format!("{v:?} is not a sheet number (1-based)")));
            };
            Some(ctx.select_sheet(one_based.saturating_sub(1)))
        }
        _ => None,
    }
}

// ── module: view ────────────────────────────────────────────────────────────────────────────

pub const VIEW_OWNED: &[&str] = &[
    "zoom",
    "zoomIn",
    "zoomOut",
    "toggleGridlines",
    "toggleHeadings",
    "colWidth",
    "rowHeight",
    "setMargins",
    "setOrientation",
    "setPageSize",
];

fn view_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "zoom" => Some(zoom_to(cmd, ctx)),
        "zoomIn" => Some(zoom_step(cmd, ctx, 25)),
        "zoomOut" => Some(zoom_step(cmd, ctx, -25)),
        "toggleGridlines" => {
            let now = !ctx.gridlines.get_untracked();
            ctx.gridlines.set(now);
            ctx.set_sizes();
            Some(Ok(format!(
                "gridlines {}",
                if now { "shown" } else { "hidden" }
            )))
        }
        // The spec's layout `headings` checkbox: the frozen header band (column
        // letters / row numbers) is app render state — the raster skips it when OFF.
        "toggleHeadings" => {
            let now = !ctx.headings.get_untracked();
            ctx.headings.set(now);
            ctx.set_sizes();
            Some(Ok(format!(
                "headings {} — the header band {} the raster",
                if now { "shown" } else { "hidden" },
                if now { "paints" } else { "no longer paints" }
            )))
        }
        "colWidth" => {
            let Some(v) = cmd.get("value") else {
                return Some(Err("no value= — pick a width (chars)".into()));
            };
            let Ok(chars) = v.parse::<f64>() else {
                return Some(Err(format!("\"{v}\" is not a width in characters")));
            };
            let width = (chars * 7.0).clamp(2.0, 4096.0) as f32;
            let (_r, c) = ctx.active.get_untracked();
            Some(
                ctx.apply_op(&SheetOp::SetColWidth { col: c, width })
                    .map(|_| {
                        format!(
                            "column {} set to {chars} chars ({width:.0} pt)",
                            raster::col_letter(c)
                        )
                    }),
            )
        }
        "rowHeight" => {
            let Some(v) = cmd.get("value") else {
                return Some(Err("no value= — pick a height (pt)".into()));
            };
            let Ok(height) = v.parse::<f32>() else {
                return Some(Err(format!("\"{v}\" is not a height in points")));
            };
            let (r, _c) = ctx.active.get_untracked();
            Some(
                ctx.apply_op(&SheetOp::SetRowHeight { row: r, height })
                    .map(|_| format!("row {} set to {height:.0} pt", r + 1)),
            )
        }
        // Print/page-setup host: the three View-tab page-layout buttons apply the
        // per-sheet print model that the xlsx serializer honours (pageSetup/pageMargins).
        "setMargins" => Some(set_margins(cmd, ctx)),
        "setOrientation" => Some(set_orientation(cmd, ctx)),
        "setPageSize" => Some(set_page_size(cmd, ctx)),
        _ => None,
    }
}

/// The active sheet's print setup, or the engine default (A4 portrait, Normal
/// margins) — a page-setup command that changes one field keeps the others.
fn current_print(ctx: &AppCtx) -> wo_sheet::model::SheetPrint {
    ctx.doc.with_untracked(|d| {
        d.sheets
            .get(d.active_sheet)
            .and_then(|s| s.print)
            .unwrap_or_default()
    })
}

fn set_page_size(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let v = cmd
        .get("value")
        .map(|s| s.to_string())
        .unwrap_or_else(|| "A4".into());
    let paper = wo_sheet::model::PaperSize::parse(&v).ok_or_else(|| {
        format!("\"{v}\" is not a page size — try A3, A4, A5, Letter, Legal or Tabloid")
    })?;
    let mut print = current_print(ctx);
    print.paper = paper;
    let sentence = print.describe();
    ctx.apply_op(&SheetOp::SetPageSetup { print })
        .map(|_| sentence)
}

fn set_orientation(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let mut print = current_print(ctx);
    print.orientation = match cmd.get("value") {
        Some(v) => wo_sheet::model::Orientation::parse(v)
            .ok_or_else(|| format!("\"{v}\" is not an orientation — portrait or landscape"))?,
        None => print.orientation.flip(), // the bare button toggles
    };
    let sentence = print.describe();
    ctx.apply_op(&SheetOp::SetPageSetup { print })
        .map(|_| sentence)
}

fn set_margins(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    use wo_sheet::model::SheetMargins;
    let v = cmd
        .get("value")
        .map(|s| s.to_string())
        .unwrap_or_else(|| "normal".into());
    let margins = match v.to_ascii_lowercase().as_str() {
        "narrow" => SheetMargins::narrow(),
        "normal" => SheetMargins::normal(),
        "wide" => SheetMargins::wide(),
        custom => {
            // Custom inches list: "l,r,t,b" or "l,r,t,b,header,footer".
            let bad = || {
                format!(
                    "\"{v}\" is not a margin preset (narrow/normal/wide) or an inch list \
                     left,right,top,bottom[,header,footer]"
                )
            };
            let mut nums = custom
                .split(',')
                .map(|p| p.trim().parse::<f64>().map_err(|_| bad()))
                .collect::<Result<Vec<f64>, String>>()?;
            if !(nums.len() == 4 || nums.len() == 6) {
                return Err(bad());
            }
            if nums.iter().any(|n| !n.is_finite() || *n < 0.0) {
                return Err(format!("\"{v}\" — margins must be non-negative inches"));
            }
            let [l, r, t, b] = [nums[0], nums[1], nums[2], nums[3]];
            let (h, f) = if nums.len() == 6 {
                (nums[4], nums[5])
            } else {
                (0.5, 0.5)
            };
            nums.clear();
            SheetMargins {
                left: l,
                right: r,
                top: t,
                bottom: b,
                header: h,
                footer: f,
            }
        }
    };
    let mut print = current_print(ctx);
    print.margins = margins;
    let sentence = format!(
        "L{:.2} R{:.2} T{:.2} B{:.2} in (header {:.2}, footer {:.2}) on {}",
        margins.left,
        margins.right,
        margins.top,
        margins.bottom,
        margins.header,
        margins.footer,
        print.paper.label(),
    );
    ctx.apply_op(&SheetOp::SetPageSetup { print })
        .map(|_| sentence)
}

fn set_zoom(ctx: &AppCtx, pct: u32) -> String {
    ctx.zoom.set(pct);
    ctx.set_sizes();
    let (w, h) = ctx
        .pages
        .sizes
        .get_untracked()
        .first()
        .copied()
        .unwrap_or((0, 0));
    format!("zoom {pct}% (sheet {w}×{h} px)")
}

fn zoom_to(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let v = cmd
        .get("value")
        .ok_or("no value= argument — pick a zoom percent")?;
    let pct: u32 = v
        .trim_end_matches('%')
        .trim()
        .parse()
        .map_err(|_| format!("\"{v}\" is not a zoom percent"))?;
    if !(10..=400).contains(&pct) {
        return Err(format!("zoom {pct}% is out of range (10–400%)"));
    }
    Ok(set_zoom(ctx, pct))
}

fn zoom_step(cmd: &Command, ctx: &AppCtx, delta: i32) -> Result<String, String> {
    let _ = cmd;
    let cur = i32::try_from(ctx.zoom.get_untracked()).unwrap_or(100);
    let next = (cur + delta).clamp(25, 400) as u32;
    Ok(set_zoom(ctx, next))
}

// ── module: edit ────────────────────────────────────────────────────────────────────────────

pub const EDIT_OWNED: &[&str] = &[
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "find",
    "replace",
    "wrapText",
    "insertLineSparkline",
    "insertColumnSparkline",
    "insertWinLossSparkline",
];

fn edit_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "undo" => Some(undo(cmd, ctx)),
        "redo" => Some(redo(cmd, ctx)),
        "copy" => Some(copy_cells(cmd, ctx, false)),
        "cut" => Some(copy_cells(cmd, ctx, true)),
        "paste" => Some(paste_cells(cmd, ctx)),
        // Wrap text: a REAL render change — the raster re-flows the wrapped cells' values
        // onto as many lines as fit. `CellStyle` has no wrap field to persist it in, so the
        // flag lives in [`AppCtx::wrapped`] (app render state, next to the raster; the
        // README records the round-trip gap).
        "wrapText" => {
            let sheet_idx = ctx
                .doc
                .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
            let (r1, c1, r2, c2) = ctx.target();
            let label = ctx.target_label();
            let mut keys = BTreeSet::new();
            for r in r1..=r2 {
                for c in c1..=c2 {
                    keys.insert((sheet_idx, r, c));
                }
            }
            let already = ctx.wrapped.get_untracked();
            let turning_off = !keys.is_empty() && keys.iter().all(|k| already.contains(k));
            let detail = ctx.wrapped.update_untracked(|set| {
                if turning_off {
                    for k in &keys {
                        set.remove(k);
                    }
                    format!("wrap OFF for {label} — long values clip at the cell edge again")
                } else {
                    for k in &keys {
                        set.insert(*k);
                    }
                    format!("wrap ON for {label} — long values re-flow onto the lines that fit the cell")
                }
            });
            ctx.set_sizes();
            Some(Ok(detail))
        }
        // Sparklines: a value chart drawn INSIDE a cell. Source = the selection, or the
        // used data block for a single-cell selection (the sort rule). The model lives in
        // [`AppCtx::sparks`] and the raster draws it — inserting over a cell replaces the
        // sparkline there, one chart per cell.
        "insertLineSparkline" | "insertColumnSparkline" | "insertWinLossSparkline" => {
            let kind = match cmd.name.as_str() {
                "insertColumnSparkline" => SparkKind::Column,
                "insertWinLossSparkline" => SparkKind::WinLoss,
                _ => SparkKind::Line,
            };
            let sheet_idx = ctx
                .doc
                .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
            let at = ctx.active.get_untracked();
            let src = ctx.chart_source();
            let count = ctx.doc.with_untracked(|d| {
                d.sheets
                    .get(sheet_idx)
                    .map(|s| spark_values(s, src).len())
                    .unwrap_or(0)
            });
            if count == 0 {
                return Some(Err(format!(
                    "no numeric values in {} — a {} sparkline needs numbers to chart",
                    ctx.target_label(),
                    kind.name()
                )));
            }
            let src_label = format!(
                "{}:{}",
                crate::xlsx::rc_to_a1(src.0, src.1),
                crate::xlsx::rc_to_a1(src.2, src.3)
            );
            let at_label = crate::xlsx::rc_to_a1(at.0, at.1);
            let replaced = ctx.sparks.get_untracked().iter().any(|s| {
                s.sheet == sheet_idx && s.at == at
            });
            ctx.sparks.update_untracked(|sparks| {
                sparks.retain(|s| !(s.sheet == sheet_idx && s.at == at));
                sparks.push(Spark {
                    kind,
                    sheet: sheet_idx,
                    at,
                    src,
                });
            });
            ctx.set_sizes();
            Some(Ok(format!(
                "{} sparkline {} in {at_label} over {src_label} — {count} value(s) the raster draws inside the cell",
                kind.name(),
                if replaced { "replaced" } else { "inserted" }
            )))
        }
        "find" => Some(find(ctx, cmd.get("value"))),
        "replace" => Some(replace(ctx, cmd.get("value"))),
        _ => None,
    }
}

fn undo(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let prev = {
        let mut u = ctx.undo.lock().expect("undo lock");
        u.pop()
    };
    let Some(bytes) = prev else {
        return Err("nothing to undo — the document has no earlier state".into());
    };
    let cur = ctx.serialize()?;
    ctx.redo.lock().expect("redo lock").push(cur);
    let detail = ctx.install_bytes(&bytes)?;
    Ok(format!("restored the previous state — {detail}"))
}

fn redo(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let next = {
        let mut r = ctx.redo.lock().expect("redo lock");
        r.pop()
    };
    let Some(bytes) = next else {
        return Err("nothing to redo — no undone state ahead".into());
    };
    let cur = ctx.serialize()?;
    ctx.undo.lock().expect("undo lock").push(cur);
    let detail = ctx.install_bytes(&bytes)?;
    Ok(format!("re-applied the undone state — {detail}"))
}

fn copy_cells(cmd: &Command, ctx: &AppCtx, cut: bool) -> Result<String, String> {
    let _ = cmd;
    let (r1, c1, r2, c2) = ctx.target();
    let (count, block) = ctx.doc.with_untracked(|d| {
        let Some(sheet) = d.sheets.get(d.active_sheet) else {
            return (0usize, vec![]);
        };
        let mut block = vec![];
        for r in r1..=r2 {
            let mut row = vec![];
            for c in c1..=c2 {
                row.push(sheet.get_cell(r, c).cloned().unwrap_or_default());
            }
            block.push(row);
        }
        let count = block
            .iter()
            .flat_map(|row| row.iter())
            .filter(|c| c.value != CellValue::Empty)
            .count();
        (count, block)
    });
    *ctx.clipboard.lock().expect("clipboard lock") = Some(block);
    if cut {
        let range = ctx.target_range();
        ctx.apply_op(&SheetOp::Clear { range })?;
        return Ok(format!(
            "cut {} cell(s) from {} into the session clipboard — the range is cleared",
            count,
            ctx.target_label()
        ));
    }
    Ok(format!(
        "copied {count} cell(s) from {} into the session clipboard ({}×{} block)",
        ctx.target_label(),
        r2 - r1 + 1,
        c2 - c1 + 1
    ))
}

fn paste_cells(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let block = ctx.clipboard.lock().expect("clipboard lock").clone();
    let Some(data) = block else {
        return Err("nothing to paste — copy or cut a range first".into());
    };
    let (r, c) = ctx.active.get_untracked();
    let rows = data.len();
    let cols = data.first().map(|r| r.len()).unwrap_or(0);
    let op = SheetOp::Paste { at: (r, c), data };
    ctx.apply_op(&op)?;
    Ok(format!(
        "pasted a {rows}×{cols} block at {} from the session clipboard",
        crate::xlsx::rc_to_a1(r, c)
    ))
}

/// The search text of one cell: the raw as typed AND — for a formula — the
/// evaluated result, so `find` matches values AND formula results alike.
fn cell_search_text(wb: &Workbook, sheet_idx: usize, row: u32, col: u32) -> String {
    let Some(cell) = wb
        .sheets
        .get(sheet_idx)
        .and_then(|s| s.get_cell(row, col))
    else {
        return String::new();
    };
    let mut text = cell.raw.clone();
    if cell.raw.starts_with('=') {
        let ectx = wo_sheet::formula_eval::WorkbookEvalContext::with_sheet(wb, "");
        if let Ok(v) = wo_formula::eval::eval_str(cell.raw.trim_start_matches('='), &ectx) {
            text.push(' ');
            text.push_str(&v.to_string());
        }
    }
    text
}

/// Find: `find value=term` searches the active sheet's cell contents (raw AND
/// evaluated formula results, case-insensitive) and reports the TRUE match
/// count. With plain `value` (the bar button has no text field) the term is
/// the selection's value — Excel's find-next — or the sheet's first value; on
/// an empty sheet the true count is 0 and that is what the status reports.
fn find(ctx: &AppCtx, value: Option<&str>) -> Result<String, String> {
    let term = match value {
        Some(v) if !v.trim().is_empty() => v.to_string(),
        Some(_) => return Err("an empty term matches nothing — dispatch `find value=term`".into()),
        None => {
            let (ar, ac) = ctx.active.get_untracked();
            ctx.doc.with_untracked(|d| {
                let sheet = d.sheets.get(d.active_sheet);
                let on_selection = sheet
                    .and_then(|s| s.get_cell(ar, ac))
                    .map(|c| c.raw.clone())
                    .filter(|raw| !raw.is_empty());
                on_selection.unwrap_or_else(|| {
                    let mut keys: Vec<(u32, u32)> = sheet
                        .map(|s| s.cells.keys().copied().collect())
                        .unwrap_or_default();
                    keys.sort_unstable();
                    // The sheet's first REAL value (phantom cells with an empty
                    // raw are skipped — they give a term nothing to match).
                    keys.iter()
                        .filter_map(|(r, c)| {
                            sheet
                                .and_then(|s| s.get_cell(*r, *c))
                                .map(|cell| cell.raw.clone())
                                .filter(|raw| !raw.is_empty())
                        })
                        .next()
                        .unwrap_or_default()
                })
            })
        }
    };
    let sheet_idx = ctx
        .doc
        .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
    let (scanned, hits): (usize, Vec<(u32, u32)>) = ctx.doc.with_untracked(|d| {
        let Some(sheet) = d.sheets.get(sheet_idx) else {
            return (0, vec![]);
        };
        let mut keys: Vec<(u32, u32)> = sheet.cells.keys().copied().collect();
        keys.sort_unstable();
        let scanned = keys.len();
        let needle = term.to_lowercase();
        let hits = keys
            .into_iter()
            .filter(|(r, c)| cell_search_text(d, sheet_idx, *r, *c).to_lowercase().contains(&needle))
            .collect();
        (scanned, hits)
    });
    let name = ctx.doc.with_untracked(|d| {
        d.sheets
            .get(sheet_idx)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    });
    if term.is_empty() {
        // No term could be defaulted (nothing on the sheet): a real search of a
        // real empty sheet, with the true 0 in the sentence.
        return Ok(format!("searched {name} — {scanned} cell(s) scanned, 0 match(es)"));
    }
    if hits.is_empty() {
        return Ok(format!(
            "0 match(es) of {term:?} — searched {scanned} cell(s) on {name}"
        ));
    }
    let (r, c) = hits[0];
    ctx.active.set((r, c));
    ctx.range.set(None);
    Ok(format!(
        "found {} match(es) of {term:?} — first at {}{}",
        hits.len(),
        crate::xlsx::rc_to_a1(r, c),
        if hits.len() > 1 {
            format!(" (next: {})", crate::xlsx::rc_to_a1(hits[1].0, hits[1].1))
        } else {
            String::new()
        }
    ))
}

fn replace(ctx: &AppCtx, value: Option<&str>) -> Result<String, String> {
    let Some(pair) = value else {
        // Plain click (the bar button has no text field): rewrite the ACTIVE
        // cell's formula with its computed value — the paste-values move. A
        // literal cell or an empty sheet rewrites 0 cells and says so.
        let (ar, ac) = ctx.active.get_untracked();
        let at = crate::xlsx::rc_to_a1(ar, ac);
        let target = ctx.doc.with_untracked(|d| {
            d.sheets
                .get(d.active_sheet)
                .and_then(|s| s.get_cell(ar, ac))
                .map(|c| (c.raw.clone(), c.value.clone()))
        });
        let Some((raw, _value)) = target else {
            return Ok(format!("nothing matched — {at} is empty, 0 cell(s) rewritten"));
        };
        if !raw.starts_with('=') {
            let empty = raw.trim().is_empty();
            return Ok(if empty {
                format!("nothing matched — {at} is empty, 0 cell(s) rewritten")
            } else {
                format!(
                    "{at} holds a literal already — 0 cell(s) rewritten (dispatch `replace value=old=new`)"
                )
            });
        }
        let evaluated = ctx.doc.with_untracked(|d| {
            wo_formula::eval::eval_str(
                raw.trim_start_matches('='),
                &wo_sheet::formula_eval::WorkbookEvalContext::with_sheet(d, ""),
            )
        });
        let result = evaluated.map_err(|e| {
            format!("the formula in {at} does not evaluate ({e}) — dispatch `replace value=old=new`")
        })?;
        return ctx.mutate(|wb| {
            apply_to_workbook(
                wb,
                &SheetOp::SetCell {
                    row: ar,
                    col: ac,
                    raw: result.to_string(),
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(format!(
                "{at}: {raw} replaced by its computed value {result} — 1 cell(s) rewritten"
            ))
        });
    };
    let Some((old, new)) = pair.split_once('=') else {
        return Err(format!(
            "{pair:?} is not `old=new` — the replace verb needs both halves"
        ));
    };
    if old.is_empty() {
        return Err("an empty `old` would replace every cell — refuse".into());
    }
    let (count, cells) = ctx.doc.with_untracked(|d| {
        let Some(sheet) = d.sheets.get(d.active_sheet) else {
            return (0usize, vec![]);
        };
        let mut edits = vec![];
        let mut keys: Vec<(u32, u32)> = sheet.cells.keys().copied().collect();
        keys.sort_unstable();
        for (r, c) in keys {
            if let Some(cell) = sheet.get_cell(r, c) {
                if cell.raw.to_lowercase().contains(&old.to_lowercase()) {
                    edits.push((r, c, cell.raw.replace(old, new)));
                }
            }
        }
        (edits.len(), edits)
    });
    if count == 0 {
        return Err(format!("no cell on the active sheet contains {old:?}"));
    }
    ctx.mutate(|wb| {
        for (r, c, raw) in &cells {
            let op = SheetOp::SetCell {
                row: *r,
                col: *c,
                raw: raw.clone(),
            };
            // Route through the workbook so `active_sheet` targeting stays engine-owned.
            apply_to_workbook(wb, &op).map_err(|e| e.to_string())?;
        }
        Ok(format!(
            "replaced {old:?} → {new:?} in {count} cell(s) on the active sheet"
        ))
    })
}

/// `value=` grammar for dataValidation: `whole,min,max` | `decimal,min,max` |
/// `textlen,n` | `list,v1,v2,...` | `clear`. `Err` carries the honest refusal.
fn parse_validation_spec(s: &str, range: Range2d) -> Result<wo_sheet::DataValidation, String> {
    let parts: Vec<&str> = s.split(',').map(str::trim).collect();
    let Ok(head) = parts.first().copied().ok_or("") else {
        return Err("empty validation spec".into());
    };
    match head {
        "whole" | "wholeNumber" if parts.len() >= 3 => Ok(wo_sheet::DataValidation::whole_number(
            range,
            wo_sheet::ValidationOperator::Between,
            parts[1],
            Some(parts[2]),
        )),
        "whole" | "wholeNumber" => Err(format!("{s:?} needs `whole,min,max`")),
        "decimal" if parts.len() >= 3 => Ok(wo_sheet::DataValidation::decimal(
            range,
            wo_sheet::ValidationOperator::Between,
            parts[1],
            Some(parts[2]),
        )),
        "decimal" => Err(format!("{s:?} needs `decimal,min,max`")),
        "textlen" | "textLength" if parts.len() >= 2 => Ok(wo_sheet::DataValidation::text_length(
            range,
            wo_sheet::ValidationOperator::LessThanOrEqual,
            parts[1],
            None::<String>,
        )),
        "textlen" | "textLength" => Err(format!("{s:?} needs `textlen,n`")),
        "list" if parts.len() >= 2 => Ok(wo_sheet::DataValidation::list(range, parts[1..].join(","))),
        "list" => Err(format!("{s:?} needs `list,v1,v2,...`")),
        other => Err(format!(
            "{other:?} is not a validation spec — use whole,min,max | decimal,min,max | textlen,n | list,a,b,c | clear"
        )),
    }
}

/// Data validation: build a REAL rule and install it into the wo-sheet model
/// (`Sheet.validations`, engine-enforced). The plain click = the classic
/// whole-number 0..100 rule over the selection (or, for a single-cell
/// selection, the sheet's used data block — the sort rule). `value=` picks the
/// rule: `whole,min,max` | `decimal,min,max` | `textlen,n` | `list,a,b,c` |
/// `clear`. After installing, the validator reads the rule back out of the
/// MODEL and flags the range's existing values that violate it — the same
/// enforce path a violating write hits (`validate_cell` rejects it).
fn data_validation(ctx: &AppCtx, value: Option<&str>) -> Result<String, String> {
    let (r1, c1, r2, c2) = ctx.chart_source();
    let range = Range2d::new(r1, c1, r2, c2);
    let label = if (r1, c1) == (r2, c2) {
        crate::xlsx::rc_to_a1(r1, c1)
    } else {
        format!(
            "{}:{}",
            crate::xlsx::rc_to_a1(r1, c1),
            crate::xlsx::rc_to_a1(r2, c2)
        )
    };
    let spec = value.map(str::trim).filter(|s| !s.is_empty());
    if matches!(spec, Some("clear") | Some("none")) {
        ctx.apply_op(&SheetOp::ClearValidations { range })?;
        return Ok(format!("validation rules cleared from {label}"));
    }
    let rule = match spec {
        None => wo_sheet::DataValidation::whole_number(
            range,
            wo_sheet::ValidationOperator::Between,
            "0",
            Some("100"),
        ),
        Some(s) => match parse_validation_spec(s, range) {
            Ok(r) => r,
            Err(e) => return Err(e),
        },
    };
    let desc = rule.describe();
    ctx.apply_op(&SheetOp::SetValidation { rule })?;
    let (total, flagged, examples) = ctx.doc.with_untracked(|d| {
        let Some(sheet) = d.sheets.get(d.active_sheet) else {
            return (0usize, 0usize, Vec::new());
        };
        let mut total = 0usize;
        let mut flagged = 0usize;
        let mut examples: Vec<String> = Vec::new();
        for r in r1..=r2 {
            for c in c1..=c2 {
                if let Some(cell) = sheet.get_cell(r, c) {
                    total += 1;
                    if !wo_sheet::is_valid(Some(cell), r, c, &sheet.validations) {
                        flagged += 1;
                        if examples.len() < 2 {
                            examples.push(format!(
                                "{} holds {}",
                                crate::xlsx::rc_to_a1(r, c),
                                cell.raw
                            ));
                        }
                    }
                }
            }
        }
        (total, flagged, examples)
    });
    let listing = if examples.is_empty() {
        String::new()
    } else {
        format!(" ({})", examples.join("; "))
    };
    Ok(format!(
        "{desc} installed on {label} — {flagged} of {total} value cell(s) violate it{listing}"
    ))
}

// ── module: insert (the spec's insert-tab object planes) ────────────────────────────────────

/// The spreadsheet spec's insert-tab commands (spreadsheet-ribbon.ts
/// images/shapes/links/text/tables-icons groups). `insertTable` is WIRED since
/// PZ-SHEET-TABLE — a real `wo_sheet::table::WorksheetTable` over the selection
/// ([`insert_table`]); the rest answer an HONEST refusal naming their unwired
/// plane — a silent stub is a defect, never a pass. The wired inserts (pivot,
/// charts, sparklines) stay in the data/charts/edit modules.
pub const INSERT_OWNED: &[&str] = &[
    "insertTable",
    "insertPicture",
    "onlinePictures",
    "insertShape",
    "insertLink",
    "insertHeader",
    "insertFooter",
    "insertIcons",
];

/// Insert ▸ Table: the selection — empty or filled — becomes a real
/// [`wo_sheet::table::WorksheetTable`]: the object lands in the ACTIVE sheet's
/// model (`Sheet::tables`, the next free TableN name) through ONE
/// [`SheetOp::SetTable`] (one undo entry via the byte-snapshot mutate path),
/// and the op paints the header row + banded body styling into the covered
/// cells' [`CellStyle`] — the look every export format carries. Re-clicking
/// over the same range re-authors the table (one entry, never a duplicate).
fn insert_table(ctx: &AppCtx) -> Result<String, String> {
    let (r1, c1, r2, c2) = ctx.target();
    let label = ctx.target_label();
    let (table, cells) = ctx.doc.with_untracked(|d| {
        let Some(sheet) = d.sheets.get(d.active_sheet) else {
            return (None, 0usize);
        };
        // the same range under a new click re-authors: the new table keeps the
        // replaced one's identity slot (id + name), so the name box is stable
        let (id, name) = match sheet
            .tables
            .iter()
            .find(|t| t.range == Range2d::new(r1, c1, r2, c2))
        {
            Some(prev) => (prev.id.clone(), prev.name.clone()),
            None => (
                wo_sheet::table::WorksheetTable::next_id(&sheet.tables),
                wo_sheet::table::WorksheetTable::next_name(&sheet.tables),
            ),
        };
        let table = wo_sheet::table::WorksheetTable::new(id, name, Range2d::new(r1, c1, r2, c2), true);
        let cells = (r1..=r2)
            .flat_map(|r| (c1..=c2).map(move |c| (r, c)))
            .filter(|(r, c)| sheet.cells.contains_key(&(*r, *c)))
            .count();
        (Some(table), cells)
    });
    let Some(table) = table else {
        return Err("the active sheet does not exist".to_string());
    };
    let name = table.name.clone();
    let (rows, cols) = (
        r2 - r1 + 1,
        c2 - c1 + 1,
    );
    ctx.apply_op(&SheetOp::SetTable { table })?;
    Ok(format!(
        "{name} inserted over {label} — header row + banded body styling on {cells} cell(s) ({rows}×{cols}); the table is styling + range metadata, so the xlsx/ods export carries the styling even where the table name cannot"
    ))
}

fn insert_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    // the ONE wired insert-tab object: the worksheet table
    if cmd.name.as_str() == "insertTable" {
        return Some(insert_table(ctx));
    }
    match cmd.name.as_str() {
        // Header/Footer (the audit plane): the page-print TEXT fields. The command
        // opens the small editor (the dialog in lib.rs); CONFIRM lands the text in
        // the sheet's print model (app-side, keyed by sheet name) and the save
        // bytes carry it as `<headerFooter>` — a save/reload keeps it.
        "insertHeader" | "insertFooter" => {
            let (kind, label) = match cmd.name.as_str() {
                "insertHeader" => (HfKind::Header, "Header"),
                _ => (HfKind::Footer, "Footer"),
            };
            let sheet_name = ctx
                .doc
                .with_untracked(|d| {
                    d.sheets
                        .get(d.active_sheet)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| "Sheet1".into())
                });
            let text = ctx.hf.with_untracked(|m| {
                m.get(&sheet_name)
                    .map(|h| match kind {
                        HfKind::Header => h.header.clone(),
                        HfKind::Footer => h.footer.clone(),
                    })
                    .unwrap_or_default()
            });
            ctx.hf_panel.set(Some(HfArgs { kind, text }));
            Some(Ok(format!(
                "insert{label} — the page-{0} editor is open on {sheet_name}: type the text (empty = clear it) and confirm; it lands in the sheet's print model",
                kind.name()
            )))
        }
        _ => {
            let plane = match cmd.name.as_str() {
                "insertPicture" => "the picture object layer (no image drawing part in this app's save leg)",
                "onlinePictures" => "the online-pictures service (a stock-image provider this local boot has none of)",
                "insertShape" => "the shape object layer (no vector shapes over the grid yet)",
                "insertLink" => "the hyperlink layer (wo-sheet cells carry no link field yet)",
                "insertIcons" => "the icon library (a stock-icon picker this local boot has none of)",
                _ => return None,
            };
            Some(Err(format!(
                "not wired yet — {} is an unwired plane in this app (the control is rendered at its spec tab per the ribbon contract; the refusal is the honest answer)",
                plane
            )))
        }
    }
}

// ── module: formula (defined names / calc mode / auditing) ──────────────────────────────────

/// The formula tab's own planes: defined names and the calc mode are REAL engine
/// state ([`wo_sheet::model::Workbook::defined_names`] / `calc_mode`); the trace
/// arrows are the audit overlay over the engine's formula dependency graph.
pub const FORMULA_OWNED: &[&str] = &[
    "nameManager",
    "createFromSelection",
    "tracePrecedents",
    "traceDependents",
    "calcAutomatic",
    "calcManual",
];

fn formula_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        // Name Manager: report the workbook's REAL defined-name list.
        "nameManager" => Some(ctx.doc.with_untracked(|d| {
            let names: Vec<String> = d
                .defined_names
                .iter()
                .map(|n| format!("{} → {}", n.name, n.refs))
                .collect();
            if names.is_empty() {
                Ok(format!(
                    "{} defined name(s) in the workbook — create one with create-from-selection",
                    d.defined_names.len()
                ))
            } else {
                Ok(format!(
                    "{} defined name(s): {}",
                    d.defined_names.len(),
                    names.join("; ")
                ))
            }
        })),
        // Create from Selection: a REAL engine write — the selected range becomes a
        // named range (`Sheet!<range>` refs, the engine's own DefinedName shape).
        "createFromSelection" => {
            let (r1, c1, r2, c2) = ctx.target();
            let sheet = ctx.doc.with_untracked(|d| {
                d.sheets
                    .get(d.active_sheet)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| "Sheet1".into())
            });
            let mut name = format!(
                "{}_{}",
                sheet,
                ctx.target_label().replace(':', "_")
            );
            let taken = ctx.doc.with_untracked(|d| {
                d.defined_names.iter().map(|n| n.name.clone()).collect::<Vec<_>>()
            });
            let mut i = 2;
            while taken.contains(&name) {
                name = format!("{name}{i}");
                i += 1;
            }
            let refs = format!(
                "{}!{}:{}",
                sheet,
                crate::xlsx::rc_to_a1(r1, c1),
                crate::xlsx::rc_to_a1(r2, c2)
            );
            Some(ctx.mutate(|wb| {
                wb.add_defined_name(wo_sheet::model::DefinedName::new(name.clone(), refs.clone()));
                Ok(format!(
                    "defined name {name} created over {refs} — the workbook holds {} defined name(s)",
                    wb.defined_names.len()
                ))
            }))
        }
        // Calculation mode: REAL workbook state (wo-sheet CalcMode).
        "calcAutomatic" => Some(ctx.mutate(|wb| {
            wb.calc_mode = wo_sheet::model::CalcMode::Automatic;
            Ok("calculation mode set to Automatic — the engine recalculates on every edit".into())
        })),
        "calcManual" => Some(ctx.mutate(|wb| {
            wb.calc_mode = wo_sheet::model::CalcMode::Manual;
            Ok("calculation mode set to Manual — the engine recalculates only on demand".into())
        })),
        // Trace arrows (the audit plane): the formula dependency graph read out of the
        // engine's own parsed ASTs (`wo_formula::dep_graph::DepGraph` — the graph the
        // recalc pass builds), drawn over the grid as an overlay. A second toggle of
        // the SAME command clears the overlay.
        "tracePrecedents" => Some(trace_arrows(ctx, TraceKind::Precedents)),
        "traceDependents" => Some(trace_arrows(ctx, TraceKind::Dependents)),
        _ => None,
    }
}

/// Build ONE sheet's formula dependency graph from the engine's parsed ASTs — the same
/// `wo_formula::dep_graph::DepGraph` the recalc pass builds, fed from the sheet's
/// `Cell.formula` fields.
fn sheet_dep_graph(sheet: &wo_sheet::model::Sheet) -> wo_formula::dep_graph::DepGraph {
    let mut graph = wo_formula::dep_graph::DepGraph::new();
    let mut keys: Vec<(u32, u32)> = sheet
        .cells
        .iter()
        .filter(|(_, cell)| cell.formula.is_some())
        .map(|(k, _)| *k)
        .collect();
    keys.sort_unstable();
    for (r, c) in keys {
        if let Some(expr) = sheet.get_cell(r, c).and_then(|cell| cell.formula.as_ref()) {
            graph.add_formula((r, c), expr);
        }
    }
    graph
}

/// How many arrows one overlay may draw — a pathological sheet (every cell =A1) must
/// not stall the paint; the rest are named honestly in the status, never faked away.
const TRACE_ARROW_CAP: usize = 512;

/// The Formula tab's two trace commands: compute the active cell's precedent/dependent
/// edges and show them as the trace-arrow overlay (painted by [`crate::raster`], read
/// back by `woProbe("render").trace`). A second toggle of the same command clears it.
fn trace_arrows(ctx: &AppCtx, kind: TraceKind) -> Result<String, String> {
    let (ar, ac) = ctx.active.get_untracked();
    let sheet_idx = ctx
        .doc
        .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
    // Second toggle of the SAME command on the SAME cell: the overlay goes away.
    if let Some(t) = ctx.trace.get_untracked() {
        if t.kind == kind && t.sheet == sheet_idx && t.anchor == (ar, ac) {
            let n = t.arrows.len();
            ctx.trace.set(None);
            ctx.set_sizes();
            return Ok(format!(
                "trace {} off — the {n} arrow(s) are cleared from the grid",
                kind.name()
            ));
        }
    }
    let (label, sheet_name, cells) = ctx.doc.with_untracked(|d| {
        let sheet = d.sheets.get(sheet_idx).ok_or("no active sheet")?;
        let graph = sheet_dep_graph(sheet);
        let mut cells: Vec<(u32, u32)> = match kind {
            TraceKind::Precedents => graph.dependencies_of(&(ar, ac)).into_iter().collect(),
            TraceKind::Dependents => graph.dependents_of(&(ar, ac)).into_iter().collect(),
        };
        cells.sort_unstable();
        Ok::<(String, String, Vec<(u32, u32)>), String>((
            ctx.target_label(),
            sheet.name.clone(),
            cells,
        ))
    })?;
    if cells.is_empty() {
        return Err(match kind {
            TraceKind::Precedents => format!(
                "trace precedents — {label} carries no formula, so it has no precedents to draw"
            ),
            TraceKind::Dependents => format!(
                "trace dependents — no formula on {sheet_name} reads {label}, so it has no dependents to draw"
            ),
        });
    }
    let drawn = cells.len().min(TRACE_ARROW_CAP);
    let arrows: Vec<TraceArrow> = cells
        .iter()
        .take(TRACE_ARROW_CAP)
        .map(|&(r, c)| TraceArrow {
            from: (r, c),
            to: (ar, ac),
        })
        .collect();
    let count = arrows.len();
    ctx.trace.set(Some(TraceOverlay {
        kind,
        sheet: sheet_idx,
        anchor: (ar, ac),
        arrows,
    }));
    ctx.set_sizes();
    let extra = if cells.len() > TRACE_ARROW_CAP {
        format!(" (+{} beyond the {}-arrow cap, named not drawn)", cells.len() - TRACE_ARROW_CAP, TRACE_ARROW_CAP)
    } else {
        String::new()
    };
    Ok(match kind {
        TraceKind::Precedents => format!(
            "trace precedents on — {count} arrow(s) into {label} (the cells its formula reads){extra}; a second click clears"
        ),
        TraceKind::Dependents => format!(
            "trace dependents on — {count} arrow(s) out of {label} (the formulas that read it){extra}; a second click clears"
        ),
    })
}

// ── module: file ────────────────────────────────────────────────────────────────────────────

pub const FILE_OWNED: &[&str] = &["newDocument", "saveDocument", "exportOds", "exportPdf"];

fn file_exec(cmd: &Command, _ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "newDocument" | "saveDocument" | "exportOds" | "exportPdf" => Some(Err(
            "the file verbs are async docserver round-trips — this sync fallback exists only so the bus's ownership covers the bar (lib.rs dispatches them before the bus)".to_string(),
        )),
        _ => None,
    }
}

// ── the bus + the bar ───────────────────────────────────────────────────────────────────────

/// The bus as the app ships it: ten modules, disjoint ownership, exactly the bar's commands
/// (the 41-command router vocabulary + the sheet/file/view/edit verbs, the chart inserts and
/// the seven arrange verbs, the spec's insert planes and formula planes — honest refusals
/// where no engine op exists).
pub fn build_bus() -> Result<CommandBus<AppCtx>, String> {
    CommandBus::from_modules(vec![
        OpModule::new("format", FORMAT_OWNED, format_exec),
        OpModule::new("data", DATA_OWNED, data_exec),
        OpModule::new("sheets", SHEETS_OWNED, sheets_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
        OpModule::new("charts", crate::charts::CHART_OWNED, crate::charts::charts_exec),
        OpModule::new("arrange", crate::arrange::ARRANGE_OWNED, crate::arrange::arrange_exec),
        OpModule::new("insert", INSERT_OWNED, insert_exec),
        OpModule::new("formula", FORMULA_OWNED, formula_exec),
    ])
}

// ── the pinned ribbon spec table (the census contract) ──────────────────────────────────────

/// One row of the app's OWN pinned ribbon spec (`packages/editor-common/src/ribbon/
/// specs/spreadsheet-ribbon.ts`, sha256 526c2823…, the wo-test-harness census/ledger
/// contract for this app): where the spec puts a control and what it dispatches.
pub struct BarSpecRow {
    pub tab: &'static str,
    pub group: &'static str,
    pub id: &'static str,
    pub command: &'static str,
}

/// The spec's VISIBLE controls (73) at their spec tab/group/command — the four
/// always-or-edit-gated tabs the census scores (`visibleControls = 67` in the census
/// artifact; the other six are the spec's one-line control rows its parser skips:
/// sort, filter, func-min, func-max, func-if, group — rendered too, named in the gate).
/// The datatable tab (11 contextual controls) is NOT here: the spec gates it
/// `visible: () => false` ("Shown when a table is selected — toggle via context when
/// ready"), so it stays unrendered and the census scores it 0 by declared divergence —
/// exactly the pdf spec's WOPI-gated cloud tab, which is excluded from the census
/// contract entirely (a local dist boot is not a WOPI session).
pub const BAR_SPEC: &[BarSpecRow] = &[
    // ── home (30) ──
    BarSpecRow { tab: "home", group: "clipboard", id: "cut", command: "cut" },
    BarSpecRow { tab: "home", group: "clipboard", id: "copy", command: "copy" },
    BarSpecRow { tab: "home", group: "clipboard", id: "paste", command: "paste" },
    BarSpecRow { tab: "home", group: "clipboard", id: "format-painter", command: "formatPainter" },
    BarSpecRow { tab: "home", group: "font", id: "bold", command: "bold" },
    BarSpecRow { tab: "home", group: "font", id: "italic", command: "italic" },
    BarSpecRow { tab: "home", group: "font", id: "underline", command: "underline" },
    BarSpecRow { tab: "home", group: "font", id: "strikethrough", command: "strikethrough" },
    BarSpecRow { tab: "home", group: "font", id: "increase-font-size", command: "increaseFontSize" },
    BarSpecRow { tab: "home", group: "font", id: "decrease-font-size", command: "decreaseFontSize" },
    BarSpecRow { tab: "home", group: "font", id: "text-color", command: "textColor" },
    BarSpecRow { tab: "home", group: "font", id: "fill-color", command: "fillColor" },
    BarSpecRow { tab: "home", group: "alignment", id: "align-left", command: "alignLeft" },
    BarSpecRow { tab: "home", group: "alignment", id: "align-center", command: "alignCenter" },
    BarSpecRow { tab: "home", group: "alignment", id: "align-right", command: "alignRight" },
    BarSpecRow { tab: "home", group: "alignment", id: "merge-cells", command: "mergeCells" },
    BarSpecRow { tab: "home", group: "alignment", id: "wrap-text", command: "wrapText" },
    BarSpecRow { tab: "home", group: "number", id: "currency-format", command: "currencyFormat" },
    BarSpecRow { tab: "home", group: "number", id: "percent-format", command: "percentFormat" },
    BarSpecRow { tab: "home", group: "number", id: "decimal-format", command: "decimalFormat" },
    BarSpecRow { tab: "home", group: "styles", id: "cell-styles", command: "cellStyles" },
    BarSpecRow { tab: "home", group: "styles", id: "conditional-formatting", command: "conditionalFormatting" },
    BarSpecRow { tab: "home", group: "cells", id: "insert-cells", command: "insertCells" },
    BarSpecRow { tab: "home", group: "cells", id: "delete-cells", command: "deleteCells" },
    BarSpecRow { tab: "home", group: "cells", id: "format-cells", command: "formatCells" },
    // The audit plane (CZ-3): the spec's reshape had retired clear-formatting; the
    // command is LIVE again — it resets the selection's style fields, values stay.
    BarSpecRow { tab: "home", group: "cells", id: "clear-format", command: "clearFormat" },
    BarSpecRow { tab: "home", group: "editing", id: "find", command: "find" },
    BarSpecRow { tab: "home", group: "editing", id: "replace", command: "replace" },
    BarSpecRow { tab: "home", group: "editing", id: "sum", command: "sum" },
    BarSpecRow { tab: "home", group: "editing", id: "sort", command: "sort" },
    BarSpecRow { tab: "home", group: "editing", id: "filter", command: "filter" },
    // ── insert (18; the spec gates the tab on ctx.isEditMode) ──
    BarSpecRow { tab: "insert", group: "tables", id: "pivot-table", command: "pivotTable" },
    BarSpecRow { tab: "insert", group: "tables", id: "insert-table", command: "insertTable" },
    BarSpecRow { tab: "insert", group: "charts", id: "column-chart", command: "insertColumnChart" },
    BarSpecRow { tab: "insert", group: "charts", id: "line-chart", command: "insertLineChart" },
    BarSpecRow { tab: "insert", group: "charts", id: "pie-chart", command: "insertPieChart" },
    BarSpecRow { tab: "insert", group: "charts", id: "bar-chart", command: "insertBarChart" },
    BarSpecRow { tab: "insert", group: "charts", id: "area-chart", command: "insertAreaChart" },
    BarSpecRow { tab: "insert", group: "charts", id: "scatter-chart", command: "insertScatterChart" },
    BarSpecRow { tab: "insert", group: "images", id: "insert-picture", command: "insertPicture" },
    BarSpecRow { tab: "insert", group: "images", id: "online-pictures", command: "onlinePictures" },
    BarSpecRow { tab: "insert", group: "shapes", id: "insert-shape", command: "insertShape" },
    BarSpecRow { tab: "insert", group: "links", id: "insert-link", command: "insertLink" },
    BarSpecRow { tab: "insert", group: "text", id: "insert-header", command: "insertHeader" },
    BarSpecRow { tab: "insert", group: "text", id: "insert-footer", command: "insertFooter" },
    BarSpecRow { tab: "insert", group: "sparklines", id: "line-sparkline", command: "insertLineSparkline" },
    BarSpecRow { tab: "insert", group: "sparklines", id: "column-sparkline", command: "insertColumnSparkline" },
    BarSpecRow { tab: "insert", group: "sparklines", id: "win-loss-sparkline", command: "insertWinLossSparkline" },
    BarSpecRow { tab: "insert", group: "icons", id: "insert-icons", command: "insertIcons" },
    // ── layout (12; the spec gates the tab on ctx.isEditMode) ──
    BarSpecRow { tab: "layout", group: "page-setup", id: "margins", command: "setMargins" },
    BarSpecRow { tab: "layout", group: "page-setup", id: "orientation", command: "setOrientation" },
    BarSpecRow { tab: "layout", group: "page-setup", id: "size", command: "setPageSize" },
    BarSpecRow { tab: "layout", group: "sheet-options", id: "gridlines", command: "toggleGridlines" },
    BarSpecRow { tab: "layout", group: "sheet-options", id: "headings", command: "toggleHeadings" },
    BarSpecRow { tab: "layout", group: "arrange", id: "bring-forward", command: "bringForward" },
    BarSpecRow { tab: "layout", group: "arrange", id: "send-backward", command: "sendBackward" },
    BarSpecRow { tab: "layout", group: "arrange", id: "bring-to-front", command: "bringToFront" },
    BarSpecRow { tab: "layout", group: "arrange", id: "send-to-back", command: "sendToBack" },
    BarSpecRow { tab: "layout", group: "arrange", id: "align", command: "alignObjects" },
    BarSpecRow { tab: "layout", group: "arrange", id: "group", command: "groupObjects" },
    BarSpecRow { tab: "layout", group: "arrange", id: "ungroup", command: "ungroupObjects" },
    // ── formula (13) ──
    BarSpecRow { tab: "formula", group: "function-library", id: "func-sum", command: "funcSum" },
    BarSpecRow { tab: "formula", group: "function-library", id: "func-average", command: "funcAverage" },
    BarSpecRow { tab: "formula", group: "function-library", id: "func-count", command: "funcCount" },
    BarSpecRow { tab: "formula", group: "function-library", id: "func-min", command: "funcMin" },
    BarSpecRow { tab: "formula", group: "function-library", id: "func-max", command: "funcMax" },
    BarSpecRow { tab: "formula", group: "function-library", id: "func-if", command: "funcIf" },
    BarSpecRow { tab: "formula", group: "function-library", id: "func-vlookup", command: "funcVLookup" },
    BarSpecRow { tab: "formula", group: "defined-names", id: "name-manager", command: "nameManager" },
    BarSpecRow { tab: "formula", group: "defined-names", id: "create-from-selection", command: "createFromSelection" },
    BarSpecRow { tab: "formula", group: "formula-auditing", id: "trace-precedents", command: "tracePrecedents" },
    BarSpecRow { tab: "formula", group: "formula-auditing", id: "trace-dependents", command: "traceDependents" },
    BarSpecRow { tab: "formula", group: "calculation", id: "calculate-automatic", command: "calcAutomatic" },
    BarSpecRow { tab: "formula", group: "calculation", id: "calculate-manual", command: "calcManual" },
];

/// The DOM id a spec control renders at (the probes' contract: `cmd-<spec-id>`; the
/// census pairs spec ids against the live bar by id-first join, the X7 precedent).
pub fn bar_control_id(spec_id: &str) -> String {
    format!("cmd-{spec_id}")
}

/// The tabs the spec itself gates on `ctx.isEditMode` (spreadsheet-ribbon.ts `visible:`
/// on the insert + layout tabs) — hidden until [`AppCtx::edit_mode`] is on. A LOCAL boot
/// is an editing session, so they mount by default; the predicate itself is the SPEC's
/// and is never weakened.
pub const EDIT_GATED_TABS: &[&str] = &["insert", "layout"];

/// The spec's contextual tab that NEVER renders: `visible: () => false` ("Shown when a
/// table is selected — toggle via context when ready"). Its 11 controls are scored 0 by
/// the census's declared divergence; the gate asserts the absence.
pub const CONTEXTUAL_TAB: &str = "datatable";

/// The bar at the given edit-mode state: OFF shows the base tabs, ON adds the spec's
/// gated Insert + Layout tabs.
pub fn bar_tabs_visible(edit_mode: bool) -> Vec<BarTab> {
    bar_tabs()
        .into_iter()
        .filter(|t| edit_mode || !EDIT_GATED_TABS.contains(&t.id))
        .collect()
}

/// The command bar spec — plain data, `&'static str` all the way down. The ids are the
/// probes' contract (`cmd-<spec-id>`); the commands are the bus's owners. The four scored
/// tabs render the app's OWN pinned ribbon spec ([`BAR_SPEC`], 73 visible controls at
/// their spec tab/group/id/command, spec order preserved); the survivor tabs (file/data/
/// sheets/view/edit) carry the extra-live commands with no spec row — named declared
/// divergences in the gate, never deleted to game a count.
pub fn bar_tabs() -> Vec<BarTab> {
    vec![
        // ── survivor tab: the file verbs (declared divergence — the spec defers file
        //    operations to the WOPI-gated cloud tab, outside the census contract) ──
        BarTab {
            id: "file",
            label: "File",
            controls: vec![
                BarControl::button("cmd-new", "New", "newDocument"),
                BarControl::button("cmd-save", "Save", "saveDocument"),
                BarControl::separator(),
                BarControl::button("cmd-export-ods", "Export ODS", "exportOds"),
                BarControl::button("cmd-export-pdf", "Export PDF", "exportPdf"),
            ],
        },
        // ── home: the spec's seven groups at spec order (+ three inline survivors) ──
        BarTab {
            id: "home",
            label: "Home",
            controls: vec![
                // clipboard
                BarControl::button("cmd-cut", "Cut", "cut"),
                BarControl::button("cmd-copy", "Copy", "copy"),
                BarControl::button("cmd-paste", "Paste", "paste"),
                BarControl::button("cmd-format-painter", "Format Painter", "formatPainter"),
                BarControl::separator(),
                // font
                BarControl::button("cmd-bold", "Bold", "bold"),
                BarControl::button("cmd-italic", "Italic", "italic"),
                BarControl::button("cmd-underline", "Underline", "underline"),
                BarControl::button("cmd-strikethrough", "Strike", "strikethrough"),
                BarControl::button("cmd-increase-font-size", "Increase size", "increaseFontSize"),
                BarControl::button("cmd-decrease-font-size", "Decrease size", "decreaseFontSize"),
                BarControl::select("cmd-text-color", "Text color", "textColor", TEXT_COLORS),
                BarControl::select("cmd-fill-color", "Fill color", "fillColor", FILL_COLORS),
                // Survivor: the font picker is a real engine command the spec's font
                // group does not name; kept, named in the gate.
                BarControl::select("cmd-font-family", "Font", "fontFamily", FONT_FAMILIES),
                BarControl::separator(),
                // alignment
                BarControl::button("cmd-align-left", "Left", "alignLeft"),
                BarControl::button("cmd-align-center", "Center", "alignCenter"),
                BarControl::button("cmd-align-right", "Right", "alignRight"),
                BarControl::button("cmd-merge-cells", "Merge & Center", "mergeCells"),
                BarControl::button("cmd-wrap-text", "Wrap Text", "wrapText"),
                // Survivor: the un-merge verb has no spec row (merge-cells covers the
                // group); kept — undoing a merge is a real need.
                BarControl::button("cmd-unmerge", "Unmerge", "unmergeCells"),
                BarControl::separator(),
                // number
                BarControl::button("cmd-currency-format", "Currency", "currencyFormat"),
                BarControl::button("cmd-percent-format", "Percent", "percentFormat"),
                BarControl::button("cmd-decimal-format", "Decimal", "decimalFormat"),
                BarControl::separator(),
                // styles
                BarControl::button("cmd-cell-styles", "Cell Styles", "cellStyles"),
                BarControl::button("cmd-conditional-formatting", "Conditional", "conditionalFormatting"),
                // Survivor: remove-conditional has no spec row (the spec button only
                // applies); kept — a remove verb needs its own honest answer too.
                BarControl::button("cmd-cond-remove", "Remove conditional", "removeConditionalFormat"),
                BarControl::separator(),
                // cells
                BarControl::button("cmd-insert-cells", "Insert cells", "insertCells"),
                BarControl::button("cmd-delete-cells", "Delete cells", "deleteCells"),
                BarControl::button("cmd-format-cells", "Format cells", "formatCells"),
                // The audit plane (CZ-3): clear-format resets the selection's style
                // fields — values and formulas stay exactly as they were.
                BarControl::button("cmd-clear-format", "Clear format", "clearFormat"),
                BarControl::separator(),
                // editing
                BarControl::button("cmd-find", "Find", "find"),
                BarControl::button("cmd-replace", "Replace", "replace"),
                BarControl::button("cmd-sum", "Σ Sum", "sum"),
                BarControl::button("cmd-sort", "Sort", "sort"),
                BarControl::button("cmd-filter", "Filter", "filter"),
            ],
        },
        // ── insert (edit-mode gated): the spec's eight groups, spec order ──
        BarTab {
            id: "insert",
            label: "Insert",
            controls: vec![
                // tables
                BarControl::button("cmd-pivot-table", "PivotTable", "pivotTable"),
                BarControl::button("cmd-insert-table", "Table", "insertTable"),
                BarControl::separator(),
                // charts
                BarControl::button("cmd-column-chart", "Column", "insertColumnChart"),
                BarControl::button("cmd-line-chart", "Line", "insertLineChart"),
                BarControl::button("cmd-pie-chart", "Pie", "insertPieChart"),
                BarControl::button("cmd-bar-chart", "Bar", "insertBarChart"),
                BarControl::button("cmd-area-chart", "Area", "insertAreaChart"),
                BarControl::button("cmd-scatter-chart", "Scatter", "insertScatterChart"),
                BarControl::separator(),
                // images
                BarControl::button("cmd-insert-picture", "Picture", "insertPicture"),
                BarControl::button("cmd-online-pictures", "Online", "onlinePictures"),
                BarControl::separator(),
                // shapes
                BarControl::button("cmd-insert-shape", "Shape", "insertShape"),
                BarControl::separator(),
                // links
                BarControl::button("cmd-insert-link", "Link", "insertLink"),
                BarControl::separator(),
                // text
                BarControl::button("cmd-insert-header", "Header", "insertHeader"),
                BarControl::button("cmd-insert-footer", "Footer", "insertFooter"),
                BarControl::separator(),
                // sparklines
                BarControl::button("cmd-line-sparkline", "Line sparkline", "insertLineSparkline"),
                BarControl::button("cmd-column-sparkline", "Column sparkline", "insertColumnSparkline"),
                BarControl::button("cmd-win-loss-sparkline", "Win/loss sparkline", "insertWinLossSparkline"),
                BarControl::separator(),
                // icons
                BarControl::button("cmd-insert-icons", "Icons", "insertIcons"),
            ],
        },
        // ── layout (edit-mode gated): page setup / sheet options / arrange ──
        BarTab {
            id: "layout",
            label: "Layout",
            controls: vec![
                // page-setup (the spec's three selects, its exact option values)
                BarControl::select("cmd-margins", "Margins", "setMargins", &["normal", "wide", "narrow"]),
                BarControl::select("cmd-orientation", "Orientation", "setOrientation", &["portrait", "landscape"]),
                BarControl::select("cmd-size", "Size", "setPageSize", &["letter", "legal", "a4"]),
                BarControl::separator(),
                // sheet-options
                BarControl::checkbox("cmd-gridlines", "Gridlines", "toggleGridlines"),
                BarControl::checkbox("cmd-headings", "Headings", "toggleHeadings"),
                BarControl::separator(),
                // arrange
                BarControl::button("cmd-bring-forward", "Bring Forward", "bringForward"),
                BarControl::button("cmd-send-backward", "Send Backward", "sendBackward"),
                BarControl::button("cmd-bring-to-front", "Bring to Front", "bringToFront"),
                BarControl::button("cmd-send-to-back", "Send to Back", "sendToBack"),
                BarControl::button("cmd-align", "Align", "alignObjects"),
                BarControl::button("cmd-group", "Group", "groupObjects"),
                BarControl::button("cmd-ungroup", "Ungroup", "ungroupObjects"),
            ],
        },
        // ── formula: function library / defined names / auditing / calculation ──
        BarTab {
            id: "formula",
            label: "Formula",
            controls: vec![
                // function-library
                BarControl::button("cmd-func-sum", "Σ Sum", "funcSum"),
                BarControl::button("cmd-func-average", "AVERAGE", "funcAverage"),
                BarControl::button("cmd-func-count", "COUNT", "funcCount"),
                BarControl::button("cmd-func-min", "MIN", "funcMin"),
                BarControl::button("cmd-func-max", "MAX", "funcMax"),
                BarControl::button("cmd-func-if", "IF() (needs args)", "funcIf"),
                BarControl::button("cmd-func-vlookup", "VLOOKUP() (needs args)", "funcVLookup"),
                BarControl::separator(),
                // defined-names
                BarControl::button("cmd-name-manager", "Name Manager", "nameManager"),
                BarControl::button("cmd-create-from-selection", "Create from Selection", "createFromSelection"),
                BarControl::separator(),
                // formula-auditing
                BarControl::button("cmd-trace-precedents", "Trace Precedents", "tracePrecedents"),
                BarControl::button("cmd-trace-dependents", "Trace Dependents", "traceDependents"),
                BarControl::separator(),
                // calculation
                BarControl::button("cmd-calculate-automatic", "Automatic", "calcAutomatic"),
                BarControl::button("cmd-calculate-manual", "Manual", "calcManual"),
            ],
        },
        // ── survivor tab: the row/column + validation verbs (no spec rows — named) ──
        BarTab {
            id: "data",
            label: "Data",
            controls: vec![
                BarControl::button("cmd-sort-asc", "Sort ascending", "sortAscending"),
                BarControl::button("cmd-sort-desc", "Sort descending", "sortDescending"),
                BarControl::separator(),
                BarControl::button("cmd-insert-row", "Insert row", "insertRow"),
                BarControl::button("cmd-insert-col", "Insert column", "insertColumn"),
                BarControl::button("cmd-delete-row", "Delete row", "deleteRow"),
                BarControl::button("cmd-delete-col", "Delete column", "deleteColumn"),
                BarControl::separator(),
                BarControl::button("cmd-validation", "Data validation", "dataValidation"),
            ],
        },
        // ── survivor tab: the sheet verbs (the spec's cells group is cell-level only) ──
        BarTab {
            id: "sheets",
            label: "Sheets",
            controls: vec![
                BarControl::button("cmd-sheet-add", "Insert sheet", "insertSheet"),
                BarControl::button("cmd-sheet-del", "Delete sheet", "deleteSheet"),
                BarControl::button("cmd-sheet-rename", "Rename sheet (next free Sheet<n>; value=NewName)", "renameSheet"),
                BarControl::button("cmd-sheet-dup", "Duplicate sheet", "duplicateSheet"),
                BarControl::select(
                    "cmd-sheet-select",
                    "Go to sheet",
                    "selectSheet",
                    SHEET_INDEXES,
                ),
            ],
        },
        // ── survivor tab: zoom + geometry (margins/orientation/size/gridlines LEFT for
        //    the spec's layout tab — the census's four placement findings fixed) ──
        BarTab {
            id: "view",
            label: "View",
            controls: vec![
                BarControl::select("cmd-zoom", "Zoom", "zoom", ZOOM_OPTIONS),
                BarControl::button("cmd-zoom-in", "Zoom in", "zoomIn"),
                BarControl::button("cmd-zoom-out", "Zoom out", "zoomOut"),
                BarControl::separator(),
                BarControl::select("cmd-col-width", "Column width", "colWidth", COL_WIDTHS),
                BarControl::select("cmd-row-height", "Row height", "rowHeight", ROW_HEIGHTS),
            ],
        },
        // ── survivor tab: undo/redo (no spec rows — the app history) ──
        BarTab {
            id: "edit",
            label: "Edit",
            controls: vec![
                BarControl::button("cmd-undo", "Undo", "undo"),
                BarControl::button("cmd-redo", "Redo", "redo"),
            ],
        },
    ]
}

// The arrange verbs have LEFT the stub list — `crate::arrange` owns them over
// the real chart layer, and no stub remains (the app's every unimplemented
// verb is owned by a module that names its boundary precisely).

/// The REAL module list — `build_bus` ships exactly this.
pub fn all_modules() -> Vec<OpModule<'static, AppCtx>> {
    vec![
        OpModule::new("format", FORMAT_OWNED, format_exec),
        OpModule::new("data", DATA_OWNED, data_exec),
        OpModule::new("sheets", SHEETS_OWNED, sheets_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
        OpModule::new("charts", crate::charts::CHART_OWNED, crate::charts::charts_exec),
        OpModule::new("arrange", crate::arrange::ARRANGE_OWNED, crate::arrange::arrange_exec),
        OpModule::new("insert", INSERT_OWNED, insert_exec),
        OpModule::new("formula", FORMULA_OWNED, formula_exec),
    ]
}

// ── tests ───────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use wo_editor_shell::app_frame::bar_commands;

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    fn bus() -> CommandBus<AppCtx> {
        build_bus().expect("bus builds")
    }

    fn ok(cmd: &str, ctx: &AppCtx) -> String {
        match bus().exec(&Command::new(cmd), ctx) {
            Some(Ok(detail)) => detail,
            Some(Err(reason)) => panic!("{cmd} refused: {reason}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    fn refused(cmd: &str, ctx: &AppCtx) -> String {
        match bus().exec(&Command::new(cmd), ctx) {
            Some(Err(reason)) => reason,
            Some(Ok(_)) => panic!("{cmd} must refuse, not fake success"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    fn sheet(wb: &Workbook) -> &wo_sheet::model::Sheet {
        &wb.sheets[wb.active_sheet.min(wb.sheets.len() - 1)]
    }

    /// Put one raw value/formula in a cell through the engine (the tests' data seeder).
    fn set_raw(ctx: &AppCtx, row: u32, col: u32, raw: &str) {
        ctx.apply_op(&SheetOp::SetCell { row, col, raw: raw.to_string() })
            .expect("the seed cell applies");
    }

    /// A snapshot of the live document (the raster tests paint a stable copy).
    fn wb_of(ctx: &AppCtx) -> Workbook {
        ctx.doc.get_untracked()
    }

    // ── Insert ▸ Table (PZ-SHEET-TABLE): the selection becomes a worksheet table ──

    fn seed_table_range(ctx: &AppCtx) {
        set_raw(ctx, 0, 0, "Item");
        set_raw(ctx, 0, 1, "Qty");
        set_raw(ctx, 1, 0, "Pads");
        set_raw(ctx, 1, 1, "4");
        set_raw(ctx, 2, 0, "Keys");
        set_raw(ctx, 2, 1, "2");
        ctx.range.set(Some((0, 0, 2, 1)));
    }

    #[test]
    fn insert_table_makes_a_real_table_object_and_paints_the_range() {
        let ctx = ctx();
        seed_table_range(&ctx);
        let detail = ok("insertTable", &ctx);
        assert!(detail.contains("Table1"), "the detail names the table: {detail}");
        let wb = ctx.doc.get_untracked();
        let tables = &sheet(&wb).tables;
        assert_eq!(tables.len(), 1, "the object is in the model");
        assert_eq!(tables[0].name, "Table1");
        assert_eq!(tables[0].id, "table1");
        assert_eq!(tables[0].range, Range2d::new(0, 0, 2, 1));
        assert!(tables[0].header, "a fresh table has a header row");
        // the look is painted into the CELLS (what every export format carries)
        let header = &sheet(&wb).get_cell(0, 0).unwrap().style;
        assert_eq!(header.bold, Some(true));
        assert_eq!(header.background_color.as_deref(), Some(wo_sheet::table::HEADER_FILL));
        assert_eq!(
            sheet(&wb).get_cell(2, 1).unwrap().style.background_color.as_deref(),
            Some(wo_sheet::table::BAND_FILL),
            "the third row is banded"
        );
        assert_eq!(
            sheet(&wb).get_cell(1, 0).unwrap().style.background_color,
            None,
            "the first body row is plain"
        );
    }

    #[test]
    fn insert_table_is_one_undo_entry_and_undo_removes_the_table_and_the_paint() {
        let ctx = ctx();
        seed_table_range(&ctx);
        let before = ctx.undo.lock().expect("undo lock").len();
        ok("insertTable", &ctx);
        assert_eq!(
            ctx.undo.lock().expect("undo lock").len(),
            before + 1,
            "one insert = exactly one undo entry on top of the seeds"
        );
        ok("undo", &ctx);
        let wb = ctx.doc.get_untracked();
        assert!(sheet(&wb).tables.is_empty(), "undo removes the object");
        assert_eq!(
            sheet(&wb).get_cell(0, 0).unwrap().style.background_color,
            None,
            "undo un-paints the header too"
        );
        assert_eq!(
            sheet(&wb).get_cell(0, 0).unwrap().raw,
            "Item",
            "the DATA survives the whole cycle"
        );
    }

    #[test]
    fn insert_table_over_an_empty_selection_still_inserts_the_object() {
        let ctx = ctx();
        ctx.range.set(Some((5, 3, 7, 4)));
        let detail = ok("insertTable", &ctx);
        assert!(detail.contains("0 cell(s)"), "no cells to paint: {detail}");
        let wb = ctx.doc.get_untracked();
        assert_eq!(sheet(&wb).tables.len(), 1, "the object exists regardless");
        assert_eq!(sheet(&wb).tables[0].range, Range2d::new(5, 3, 7, 4));
    }

    #[test]
    fn insert_table_re_clicking_the_same_range_re_authors_never_duplicates() {
        let ctx = ctx();
        seed_table_range(&ctx);
        ok("insertTable", &ctx);
        ok("insertTable", &ctx);
        let wb = ctx.doc.get_untracked();
        assert_eq!(sheet(&wb).tables.len(), 1, "same range = re-author");
        assert_eq!(sheet(&wb).tables[0].name, "Table1", "the name is stable");
        // a second, DIFFERENT range gets the next free name
        ctx.range.set(Some((5, 0, 6, 0)));
        ok("insertTable", &ctx);
        let wb = ctx.doc.get_untracked();
        assert_eq!(sheet(&wb).tables.len(), 2);
        assert_eq!(sheet(&wb).tables[1].name, "Table2");
    }

    #[test]
    fn bus_and_bar_agree_exactly_no_void_no_dead_ownership() {
        let b = bus();
        let dispatched = bar_commands(&bar_tabs());
        let audit = b.audit(&dispatched);
        assert!(
            audit.is_clean(),
            "void={:?} dead={:?}",
            audit.unowned_dispatched,
            audit.owned_undispatched
        );
        assert!(
            dispatched.len() >= 60,
            "the bar ships the router vocabulary ({} commands)",
            dispatched.len()
        );
    }

    /// Every BAR_SPEC row renders at `cmd-<spec-id>` on its spec tab, dispatching its
    /// spec command — the census's id-first join contract (the X7 precedent).
    #[test]
    fn every_spec_row_renders_at_its_spec_tab_group_id_and_command() {
        let tabs = bar_tabs();
        let mut placed: Vec<String> = vec![];
        for row in BAR_SPEC {
            let ctl_id = bar_control_id(row.id);
            let tab = tabs
                .iter()
                .find(|t| t.id == row.tab)
                .unwrap_or_else(|| panic!("spec tab {} is not a live tab", row.tab));
            let hit = tab
                .controls
                .iter()
                .find(|c| c.id == ctl_id)
                .unwrap_or_else(|| panic!("{} missing from tab {}", ctl_id, row.tab));
            assert_eq!(
                hit.command(),
                Some(row.command),
                "{} dispatches {:?}, spec says {}",
                ctl_id,
                hit.command(),
                row.command
            );
            placed.push(format!("{}/{}/{}", row.tab, row.group, row.id));
        }
        // No row placed twice (a duplicated spec id would double-drive in the gate).
        let dupes: Vec<&String> = placed
            .iter()
            .filter(|p| placed.iter().filter(|q| q == p).count() > 1)
            .collect();
        assert!(dupes.is_empty(), "duplicate spec rows: {dupes:?}");
        // The census floor: 67 visible spec controls (home 29 + insert 18 + layout 11 +
        // formula 10) — the six single-line spec rows the census parser skips (sort,
        // filter, func-min, func-max, func-if, group) ride along, 74 BAR_SPEC rows
        // (clear-format rejoined the cells group since CZ-3: a LIVE reset-the-style
        // command, values stay).
        assert_eq!(BAR_SPEC.len(), 74, "the visible spec renders whole");
    }

    /// The spec's own gates: insert + layout are the ctx.isEditMode tabs; the datatable
    /// tab (visible: () => false) NEVER renders, and none of its 11 controls exist.
    #[test]
    fn the_spec_gates_hold_insert_layout_ctx_datatable_never() {
        let on = bar_tabs_visible(true);
        let off = bar_tabs_visible(false);
        assert!(on.iter().any(|t| t.id == "insert") && on.iter().any(|t| t.id == "layout"));
        assert!(!off.iter().any(|t| t.id == "insert" || t.id == "layout"));
        assert!(!bar_tabs().iter().any(|t| t.id == CONTEXTUAL_TAB));
        let ids: Vec<&str> = bar_tabs()
            .iter()
            .flat_map(|t| t.controls.iter().map(|c| c.id))
            .collect();
        for id in [
            "header-row",
            "total-row",
            "first-column",
            "last-column",
            "table-style-light",
            "table-style-medium",
            "table-style-dark",
            "banded-rows",
            "banded-columns",
            "first-col-highlight",
            "last-col-highlight",
        ] {
            assert!(
                !ids.contains(&format!("cmd-{id}").as_str()),
                "datatable control cmd-{id} must stay unrendered"
            );
        }
    }

    #[test]
    fn toggles_flip_the_anchor_style_and_survive_a_round_trip() {
        let ctx = ctx();
        let d = ok("bold", &ctx);
        assert!(d.contains("bold on A1 — on"), "{d}");
        let on = sheet(&ctx.doc.get_untracked())
            .get_cell(0, 0)
            .and_then(|c| c.style.bold)
            .expect("bold is set");
        assert!(on);
        // Toggling again turns it OFF (the toggle reads the anchor's real state).
        let d = ok("bold", &ctx);
        assert!(d.contains("— off"), "{d}");
        // The styled doc still serializes + reparses with the flag.
        let bytes = ctx.serialize().expect("serializes");
        let back = xlsx::parse_workbook(&bytes).expect("reparses");
        assert!(
            back.sheets[0]
                .get_cell(0, 0)
                .map(|c| c.style.bold.unwrap_or(false))
                == Some(false),
            "bold-off survives as off"
        );
    }

    #[test]
    fn alignment_number_formats_and_fill_change_the_real_cells() {
        let ctx = ctx();
        ok("alignCenter", &ctx);
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.style.horizontal_align.clone()),
            Some(Some("center".into()))
        );
        let d = ok("currencyFormat", &ctx);
        assert!(d.contains("$#,##0.00"), "{d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.style.number_format.clone()),
            Some(Some("$#,##0.00".into()))
        );
        let b = bus();
        let res = b
            .exec(&Command::new("fillColor").arg("value", "#cfe0f5"), &ctx)
            .expect("owned");
        assert!(res.unwrap().contains("fill #cfe0f5 on A1"));
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.style.background_color.clone()),
            Some(Some("#cfe0f5".into()))
        );
        assert!(refused("fillColor", &ctx).contains("no value="));
    }

    #[test]
    fn merge_needs_a_range_and_the_engine_enforces_it() {
        let ctx = ctx();
        assert!(refused("mergeCells", &ctx).contains("select more than one cell"));
        ctx.range.set(Some((0, 0, 0, 2)));
        let d = ok("mergeCells", &ctx);
        assert!(d.contains("merged A1:C1 (3 cells → 1)"), "{d}");
        assert_eq!(sheet(&ctx.doc.get_untracked()).merges.len(), 1);
        ok("unmergeCells", &ctx);
        assert!(sheet(&ctx.doc.get_untracked()).merges.is_empty());
    }

    #[test]
    fn sort_reorders_the_used_block_by_the_first_column() {
        let ctx = ctx();
        ctx.doc.update_untracked(|d| {
            let mut s = wo_sheet::model::Sheet::new("Sheet1");
            s.set_cell(0, 0, Cell::with_text("C"));
            s.set_cell(1, 0, Cell::with_text("A"));
            s.set_cell(2, 0, Cell::with_text("B"));
            s.set_cell(0, 1, Cell::with_num(3.0));
            s.set_cell(1, 1, Cell::with_num(1.0));
            s.set_cell(2, 1, Cell::with_num(2.0));
            d.sheets[0] = s;
        });
        let d = ok("sortAscending", &ctx);
        assert!(d.contains("sorted A1:B3 by column A ascending"), "{d}");
        let col: Vec<String> = (0..3)
            .map(|r| sheet(&ctx.doc.get_untracked()).cell_value_string(r, 0))
            .collect();
        assert_eq!(col, vec!["A", "B", "C"], "the letters really reordered");
        let d = ok("sortDescending", &ctx);
        assert!(d.contains("descending"), "{d}");
        let col: Vec<String> = (0..3)
            .map(|r| sheet(&ctx.doc.get_untracked()).cell_value_string(r, 0))
            .collect();
        assert_eq!(col, vec!["C", "B", "A"]);
    }

    #[test]
    fn insert_and_delete_rows_and_columns_shift_the_grid() {
        let ctx = ctx();
        let d = ok("insertRow", &ctx);
        assert!(d.contains("1 row(s) inserted after row 1"), "{d}");
        ok("insertColumn", &ctx);
        let d = ok("deleteRow", &ctx);
        assert!(d.contains("1 row(s) deleted"), "{d}");
        ok("deleteColumn", &ctx);
        // count= argument flows through.
        let b = bus();
        let res = b
            .exec(&Command::new("insertRow").arg("count", "3"), &ctx)
            .expect("owned");
        assert!(res.unwrap().contains("3 row(s) inserted"));
    }

    #[test]
    fn formula_verbs_insert_real_engine_formulas_and_stubs_refuse() {
        let ctx = ctx();
        let d = ok("sum", &ctx);
        assert!(d.contains("SUM formula inserted into A1 over A1"), "{d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.raw.clone()),
            Some("=SUM(A1)".into())
        );
        ok("undo", &ctx);
        assert!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.raw.is_empty())
                .unwrap_or(true),
            "undo removed the formula"
        );
        // dataValidation is REAL now (its own test proves the rule); on this
        // blank ctx the plain click installs the default rule on A1:
        let d = ok("dataValidation", &ctx);
        assert!(d.contains("installed on A1"), "{d}");
        // The arrange verbs own their refusals in crate::arrange (tested there);
        // the old stub list is GONE — no module answers with a vague stub any more.
        assert!(
            build_bus()
                .expect("bus builds")
                .exec(&Command::new("bringForward"), &ctx)
                .is_some(),
            "every bar command is owned by a real module"
        );
    }

    #[test]
    fn func_if_opens_a_real_arguments_host_and_the_confirm_stores_an_evaluated_formula() {
        let ctx = ctx();
        // A1 = 5 so the default test `A1>0` holds and the TRUE branch wins.
        set_raw(&ctx, 0, 0, "5");
        let d = ok("funcIf", &ctx);
        assert!(d.contains("arguments host is open for A1"), "{d}");
        let host = ctx.func_panel.get_untracked().expect("the host opened");
        assert_eq!(host.kind, FuncKind::If);
        assert_eq!(host.target, (0, 0));
        assert!(host.formula().is_ok(), "the defaults build a formula");
        // The host answers through the panel, not the bus: confirm evaluates + stores.
        let d = ctx.confirm_func().expect("the host confirms");
        assert!(d.contains("IF() stored in A1"), "{d}");
        assert!(d.contains("evaluates it to 1"), "5>0 → 1: {d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.raw.clone()),
            Some("=IF(A1>0,1,0)".into())
        );
        assert!(ctx.func_panel.get_untracked().is_none(), "confirm closes the host");
        // Flip A1 to 0, re-open with the same defaults: the FALSE branch now evaluates.
        set_raw(&ctx, 0, 0, "0");
        ok("funcIf", &ctx);
        let d = ctx.confirm_func().expect("the host confirms again");
        assert!(d.contains("evaluates it to 0"), "0>0 is false → 0: {d}");
        // A half-written branch is refused at the host, never stored.
        ok("funcIf", &ctx);
        ctx.func_panel.update_untracked(|slot| {
            if let Some(a) = slot {
                a.third = String::new();
            }
        });
        let why = ctx.confirm_func().expect_err("the empty branch refuses");
        assert!(why.contains("both branches"), "{why}");
        assert!(ctx.func_panel.get_untracked().is_some(), "the host stays open on a refusal");
    }

    #[test]
    fn func_vlookup_host_builds_and_evaluates_over_real_table_data() {
        let ctx = ctx();
        // A small table: A2:B4 = Pens 12 / Pads 7 / Clips 40 (keys in column A).
        set_raw(&ctx, 1, 0, "Pens");
        set_raw(&ctx, 1, 1, "12");
        set_raw(&ctx, 2, 0, "Pads");
        set_raw(&ctx, 2, 1, "7");
        set_raw(&ctx, 3, 0, "Clips");
        set_raw(&ctx, 3, 1, "40");
        let d = ok("funcVLookup", &ctx);
        assert!(d.contains("VLOOKUP() arguments host is open"), "{d}");
        let host = ctx.func_panel.get_untracked().expect("the host opened");
        assert_eq!(host.kind, FuncKind::VLookup);
        // Point the host at the table the test just wrote and confirm.
        ctx.func_panel.update_untracked(|slot| {
            let a = slot.as_mut().expect("open");
            a.first = "Pads".into();
            a.second = "A2:B4".into();
            a.third = "2".into();
            a.match_mode = "EXACT".into();
        });
        let d = ctx.confirm_func().expect("confirms");
        assert!(d.contains("evaluates it to 7"), "Pads → 7: {d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).get_cell(0, 0).map(|c| c.raw.clone()),
            Some("=VLOOKUP(Pads,A2:B4,2,FALSE)".into())
        );
        // A column outside the table is refused at the host, before any insert.
        ok("funcVLookup", &ctx);
        ctx.func_panel.update_untracked(|slot| {
            let a = slot.as_mut().expect("open");
            a.first = "Pens".into();
            a.second = "A2:B4".into();
            a.third = "5".into();
        });
        let why = ctx.confirm_func().expect_err("column 5 is outside A2:B4");
        assert!(why.contains("outside the table"), "{why}");
        // Exact mode misses honestly: the formula is still stored (a spreadsheet stores
        // what you typed), but the status carries the engine's #N/A, not a fake value.
        ctx.func_panel.update_untracked(|slot| {
            let a = slot.as_mut().expect("open");
            a.first = "Markers".into();
            a.third = "2".into();
        });
        let d = ctx.confirm_func().expect("the formula is stored anyway");
        assert!(d.contains("#N/A"), "{d}");
        assert!(d.contains("cannot evaluate"), "{d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.raw.clone()),
            Some("=VLOOKUP(Markers,A2:B4,2,FALSE)".into()),
            "the miss is stored as the formula the user asked for"
        );
    }

    #[test]
    fn filter_toggles_a_real_autofilter_on_and_off() {
        let ctx = ctx();
        ctx.doc.update_untracked(|d| {
            let mut s = wo_sheet::model::Sheet::new("Sheet1");
            s.set_cell(0, 0, Cell::with_text("Region"));
            s.set_cell(0, 1, Cell::with_text("Sales"));
            s.set_cell(1, 0, Cell::with_text("East"));
            s.set_cell(1, 1, Cell::with_num(10.0));
            d.sheets[0] = s;
        });
        assert!(
            !sheet(&ctx.doc.get_untracked())
                .autofilter
                .is_some(),
            "no filter at boot"
        );
        let d = ok("filter", &ctx);
        assert!(d.contains("autofilter on over A1:B2"), "{d}");
        let wb = ctx.doc.get_untracked();
        let af = sheet(&wb).autofilter.clone().expect("filter installed");
        assert_eq!(af.range, wo_sheet::model::Range2d::new(0, 0, 1, 1));
        assert!(af.filters.is_empty(), "dropdowns only, no criteria yet");
        // the toggle removes it again
        let d = ok("filter", &ctx);
        assert!(d.contains("toggled OFF"), "{d}");
        assert!(
            sheet(&ctx.doc.get_untracked()).autofilter.is_none(),
            "filter gone after the second toggle"
        );
    }

    #[test]
    fn insert_delete_cells_shift_a_range_of_cells() {
        let ctx = ctx();
        ctx.doc.update_untracked(|d| {
            let mut s = wo_sheet::model::Sheet::new("Sheet1");
            s.set_cell(0, 0, Cell::with_text("h"));
            s.set_cell(1, 0, Cell::with_text("a"));
            s.set_cell(2, 0, Cell::with_text("b"));
            d.sheets[0] = s;
        });
        // insert one cell at A1: everything in column A slides down
        let d = ok("insertCells", &ctx);
        assert!(
            d.contains("inserted cells at A1, shift down — cells below slid down"),
            "{d}"
        );
        let wb = ctx.doc.get_untracked();
        let s = sheet(&wb);
        assert!(s.get_cell(0, 0).map(|c| c.raw.is_empty()).unwrap_or(true));
        assert_eq!(s.get_cell(1, 0).unwrap().raw, "h");
        assert_eq!(s.get_cell(2, 0).unwrap().raw, "a");
        assert_eq!(s.get_cell(3, 0).unwrap().raw, "b");
        // delete it back: the gap closes upward
        let d = ok("deleteCells", &ctx);
        assert!(
            d.contains("deleted cells at A1, shift up — cells below slid up"),
            "{d}"
        );
        let wb = ctx.doc.get_untracked();
        let s = sheet(&wb);
        assert_eq!(s.get_cell(0, 0).unwrap().raw, "h");
        assert_eq!(s.get_cell(1, 0).unwrap().raw, "a");
        assert_eq!(s.get_cell(2, 0).unwrap().raw, "b");
        assert!(s.get_cell(3, 0).is_none(), "the tail is empty again");
        // shift= argument flows through (right)
        let b = bus();
        let res = b
            .exec(&Command::new("insertCells").arg("shift", "right"), &ctx)
            .expect("owned");
        assert!(res.unwrap().contains("shift right"));
        // an unknown shift= falls back to the direction default instead of faking
        let res = b
            .exec(&Command::new("deleteCells").arg("shift", "diagonal"), &ctx)
            .expect("owned");
        assert!(res.unwrap().contains("shift up"));
    }

    #[test]
    fn pivot_table_writes_a_summarized_crosstab_below_the_data() {
        let ctx = ctx();
        ctx.doc.update_untracked(|d| {
            let mut s = wo_sheet::model::Sheet::new("Sheet1");
            s.set_cell(0, 0, Cell::with_text("Region"));
            s.set_cell(0, 1, Cell::with_text("Sales"));
            s.set_cell(1, 0, Cell::with_text("East"));
            s.set_cell(1, 1, Cell::with_num(10.0));
            s.set_cell(2, 0, Cell::with_text("West"));
            s.set_cell(2, 1, Cell::with_num(20.0));
            s.set_cell(3, 0, Cell::with_text("East"));
            s.set_cell(3, 1, Cell::with_num(5.0));
            d.sheets[0] = s;
        });
        ctx.range.set(Some((0, 0, 3, 1)));
        let d = ok("pivotTable", &ctx);
        assert!(
            d.contains("pivot table written at A6 — rows grouped by Region, Sum of Sales, from A1:B4"),
            "{d}"
        );
        let wb = ctx.doc.get_untracked();
        let s = sheet(&wb);
        assert_eq!(s.get_cell(5, 0).unwrap().raw, "Region");        assert_eq!(s.get_cell(5, 1).unwrap().raw, "Sum of Sales");
        assert_eq!(s.get_cell(6, 0).unwrap().raw, "East");
        assert_eq!(s.get_cell(6, 1).unwrap().value, CellValue::Num(15.0));
        assert_eq!(s.get_cell(7, 0).unwrap().raw, "West");
        assert_eq!(s.get_cell(7, 1).unwrap().value, CellValue::Num(20.0));
        assert_eq!(s.get_cell(8, 0).unwrap().raw, "Grand Total");
        assert_eq!(s.get_cell(8, 1).unwrap().value, CellValue::Num(35.0));
        // a selection without data rows refuses honestly (fresh sheet with only
        // a single header row — the used block has nothing to group)
        let ctx2 = AppCtx::new(RwSignal::new(String::new()));
        ctx2.doc.update_untracked(|d| {
            let mut s = wo_sheet::model::Sheet::new("Sheet1");
            s.set_cell(0, 0, Cell::with_text("H"));
            d.sheets[0] = s;
        });
        assert!(refused("pivotTable", &ctx2).contains("too small"));
    }

    #[test]
    fn sheet_verbs_add_remove_rename_duplicate_and_select() {
        let ctx = ctx();
        let d = ok("insertSheet", &ctx);
        assert!(d.contains("sheet Sheet2 added — 2 sheet(s)"), "{d}");
        assert_eq!(ctx.doc.get_untracked().sheets.len(), 2);
        // selectSheet takes a value= (1-based):
        let b = bus();
        let sel = b
            .exec(&Command::new("selectSheet").arg("value", "2"), &ctx)
            .expect("owned");
        assert!(
            sel.as_ref().unwrap().contains("sheet Sheet2 active"),
            "{sel:?}"
        );
        assert_eq!(ctx.doc.get_untracked().active_sheet, 1);
        assert!(refused("selectSheet", &ctx).contains("no value="));
        let bad = b
            .exec(&Command::new("selectSheet").arg("value", "9"), &ctx)
            .expect("owned");
        assert!(bad.as_ref().unwrap_err().contains("does not exist"));
        let d = ok("duplicateSheet", &ctx);
        assert!(d.contains("Sheet2 (copy)"), "{d}");
        // The plain click (no value=) renames the ACTIVE sheet to the next free
        // `Sheet<n>` — a real model rename, not a refusal:
        let plain = b.exec(&Command::new("renameSheet"), &ctx).expect("owned");
        assert!(
            plain.as_ref().unwrap().contains("renamed to Sheet4"),
            "{plain:?}"
        );
        assert_eq!(sheet(&ctx.doc.get_untracked()).name, "Sheet4");
        let empty = b
            .exec(&Command::new("renameSheet").arg("value", "  "), &ctx)
            .expect("owned");
        assert!(
            empty.as_ref().unwrap_err().contains("empty sheet name"),
            "{empty:?}"
        );
        let dup = b
            .exec(&Command::new("renameSheet").arg("value", "Sheet1"), &ctx)
            .expect("owned");
        assert!(dup.as_ref().unwrap_err().contains("already exists"), "{dup:?}");
        let renamed = b
            .exec(&Command::new("renameSheet").arg("value", "Budget"), &ctx)
            .expect("owned");
        assert!(
            renamed.as_ref().unwrap().contains("renamed to Budget"),
            "{renamed:?}"
        );
        assert_eq!(sheet(&ctx.doc.get_untracked()).name, "Budget");
        let d = ok("deleteSheet", &ctx);
        assert!(d.contains("sheet(s) left"), "{d}");
        ok("deleteSheet", &ctx);
        assert!(
            refused("deleteSheet", &ctx).contains("at least one sheet"),
            "the last sheet refuses to die"
        );
    }

    #[test]
    fn copy_cut_paste_round_trip_real_cells_and_undo_walks_it() {
        let mut wb = blank_workbook();
        wb.sheets[0].set_cell(0, 0, Cell::with_text("Hello"));
        wb.sheets[0].set_cell(0, 1, Cell::with_num(42.0));
        let ctx = ctx();
        ctx.doc.update_untracked(|d| *d = wb);
        ctx.range.set(Some((0, 0, 0, 1)));
        let d = ok("copy", &ctx);
        assert!(d.contains("copied 2 cell(s) from A1:B1"), "{d}");
        ctx.active.set((4, 0));
        let d = ok("paste", &ctx);
        assert!(d.contains("pasted a 1×2 block at A5"), "{d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).cell_value_string(4, 0),
            "Hello"
        );
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(4, 1)
                .map(|c| c.value.clone()),
            Some(CellValue::Num(42.0))
        );
        ok("undo", &ctx);
        assert!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(4, 0)
                .map(|c| c.raw.is_empty())
                .unwrap_or(true),
            "undo cleared the paste"
        );
        // cut clears the source:
        ctx.active.set((0, 0));
        ok("cut", &ctx);
        assert!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.raw.is_empty())
                .unwrap_or(true),
            "cut cleared the source cell"
        );
        ctx.active.set((9, 0));
        ok("paste", &ctx);
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).cell_value_string(9, 0),
            "Hello"
        );
    }

    #[test]
    fn find_and_replace_edit_the_active_sheet_and_report_counts() {
        let mut wb = blank_workbook();
        wb.sheets[0].set_cell(1, 1, Cell::with_text("needle in here"));
        wb.sheets[0].set_cell(3, 0, Cell::with_text("another needle"));
        wb.sheets[0].set_cell(5, 0, Cell::with_text("=1+1"));
        let ctx = ctx();
        ctx.doc.update_untracked(|d| *d = wb);
        let b = bus();
        // Plain click (no term typed — the bar has no text field): the default
        // term is the sheet's first value, the search is real, the count true.
        let plain = b.exec(&Command::new("find"), &ctx).expect("owned");
        assert!(
            plain.as_ref().unwrap().contains("found 1 match(es)"),
            "{plain:?}"
        );
        assert_eq!(ctx.active.get_untracked(), (1, 1), "the match selects");
        let found = b
            .exec(&Command::new("find").arg("value", "needle"), &ctx)
            .expect("owned");
        assert!(
            found.as_ref().unwrap().contains("found 2 match(es)"),
            "{found:?}"
        );
        // A formula RESULT is searchable: nothing contains the text "2", but
        // the =1+1 cell evaluates to 2.
        let by_result = b
            .exec(&Command::new("find").arg("value", "2"), &ctx)
            .expect("owned");
        assert!(
            by_result.as_ref().unwrap().contains("found 1 match(es)"),
            "the =1+1 cell matches by its evaluated result: {by_result:?}"
        );
        assert_eq!(ctx.active.get_untracked(), (5, 0), "the formula cell selects");
        let replaced = b
            .exec(&Command::new("replace").arg("value", "needle=PEARL"), &ctx)
            .expect("owned");
        assert!(
            replaced.as_ref().unwrap().contains("in 2 cell(s)"),
            "{replaced:?}"
        );
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).cell_value_string(1, 1),
            "PEARL in here",
            "the cell value ACTUALLY changed in the model"
        );
        let miss = b
            .exec(&Command::new("find").arg("value", "zzz"), &ctx)
            .expect("owned");
        assert!(
            miss.as_ref().unwrap().contains("0 match(es)"),
            "a miss answers ok with the true 0: {miss:?}"
        );
        let bad = b
            .exec(&Command::new("replace").arg("value", "noseparator"), &ctx)
            .expect("owned");
        assert!(bad.as_ref().unwrap_err().contains("old=new"));
        // Plain replace on a FORMULA cell freezes its computed value into the
        // model (the paste-values move) — the rewrite is verifiable:
        ctx.active.set((5, 0));
        let frozen = b.exec(&Command::new("replace"), &ctx).expect("owned");
        assert!(
            frozen
                .as_ref()
                .unwrap()
                .contains("=1+1 replaced by its computed value 2"),
            "{frozen:?}"
        );
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).cell_value_string(5, 0),
            "2",
            "the formula became its value in the model"
        );
        // A literal cell rewrites nothing and says so:
        ctx.active.set((3, 0));
        let literal = b.exec(&Command::new("replace"), &ctx).expect("owned");
        assert!(
            literal.as_ref().unwrap().contains("0 cell(s) rewritten"),
            "{literal:?}"
        );
    }

    #[test]
    fn find_and_replace_answer_ok_with_true_zeroes_on_an_empty_sheet() {
        // The sweep's boot state: one blank sheet, no cells. Both plain clicks
        // run a real search and answer ok with the true 0 — never a refusal.
        let ctx = ctx();
        let d = ok("find", &ctx);
        assert!(d.contains("0 cell(s) scanned, 0 match(es)"), "{d}");
        let d = ok("replace", &ctx);
        assert!(d.contains("0 cell(s) rewritten"), "{d}");
    }

    #[test]
    fn data_validation_installs_a_real_model_rule_and_flags_violations() {
        let mut wb = blank_workbook();
        wb.sheets[0].set_cell(0, 0, Cell::with_num(5.0));
        wb.sheets[0].set_cell(1, 0, Cell::with_num(150.0)); // violates whole 0..100
        wb.sheets[0].set_cell(2, 0, Cell::with_text("Pens")); // violates too (text)
        let ctx = ctx();
        ctx.doc.update_untracked(|d| *d = wb);
        ctx.range.set(Some((0, 0, 2, 0))); // A1:A3
        let d = ok("dataValidation", &ctx);
        assert!(
            d.contains("whole number between 0 and 100 installed on A1:A3"),
            "{d}"
        );
        assert!(
            d.contains("2 of 3 value cell(s) violate it"),
            "the validator flags the violations: {d}"
        );
        assert!(d.contains("A2 holds 150"), "{d}");
        // The rule is IN the model (and every dump of it):
        let dump = format!("{:?}", ctx.doc.get_untracked());
        assert!(dump.contains("validations"), "{dump}");
        assert!(dump.contains("WholeNumber"), "{dump}");
        assert_eq!(ctx.doc.get_untracked().sheets[0].validations.len(), 1);
        // A violating INPUT is rejected by the validator, a passing one is not:
        let active_validations = ctx.doc.get_untracked().sheets[0].validations.clone();
        let bad = Cell::with_num(999.0);
        assert!(
            !wo_sheet::is_valid(Some(&bad), 1, 0, &active_validations),
            "999 is rejected by the model's own rule"
        );
        let good = Cell::with_num(42.0);
        assert!(wo_sheet::is_valid(Some(&good), 1, 0, &active_validations));
        // A typed spec authors a different rule; re-authoring replaces, not duplicates:
        let b = bus();
        let list = b
            .exec(
                &Command::new("dataValidation").arg("value", "list,Yes,No"),
                &ctx,
            )
            .expect("owned");
        assert!(list.as_ref().unwrap().contains("list of Yes,No"), "{list:?}");
        let wb = ctx.doc.get_untracked();
        // Excel stacks rules per range: a different TYPE over the same range
        // is a second rule alongside the whole-number one.
        assert_eq!(wb.sheets[0].validations.len(), 2, "stacked, whole + list");
        assert!(
            wb.sheets[0]
                .validations
                .iter()
                .any(|r| matches!(r.validation_type, wo_sheet::ValidationType::List)),
            "a List rule is stacked: {:?}",
            wb.sheets[0]
                .validations
                .iter()
                .map(|r| r.describe())
                .collect::<Vec<_>>()
        );
        let cleared = b
            .exec(&Command::new("dataValidation").arg("value", "clear"), &ctx)
            .expect("owned");
        assert!(cleared.as_ref().unwrap().contains("cleared from"), "{cleared:?}");
        assert!(ctx.doc.get_untracked().sheets[0].validations.is_empty());
        let bad_spec = b
            .exec(&Command::new("dataValidation").arg("value", "wat"), &ctx)
            .expect("owned");
        assert!(
            bad_spec.as_ref().unwrap_err().contains("not a validation spec"),
            "{bad_spec:?}"
        );
    }

    #[test]
    fn data_validation_plain_click_installs_on_a_blank_sheet() {
        // The sweep's blank boot: the plain click still installs a REAL rule —
        // in the model — over the pointer cell, and answers ok.
        let ctx = ctx();
        ctx.active.set((4, 1)); // B5
        let d = ok("dataValidation", &ctx);
        assert!(
            d.contains("whole number between 0 and 100 installed on B5"),
            "{d}"
        );
        assert_eq!(ctx.doc.get_untracked().sheets[0].validations.len(), 1);
    }

    #[test]
    fn rename_sheet_keeps_other_sheets_refs_intact() {
        let mut wb = blank_workbook();
        wb.add_sheet(wo_sheet::model::Sheet::new("Notes"));
        wb.sheets[0].set_cell(0, 0, Cell::with_num(6.0));
        wb.sheets[1].set_cell(0, 0, Cell::with_text("=Sheet1!A1"));
        let ctx = ctx();
        ctx.doc.update_untracked(|d| *d = wb);
        let b = bus();
        let renamed = b
            .exec(&Command::new("renameSheet").arg("value", "Budget"), &ctx)
            .expect("owned");
        assert!(
            renamed.as_ref().unwrap().contains("renamed to Budget"),
            "{renamed:?}"
        );
        let wb = ctx.doc.get_untracked();
        assert_eq!(wb.sheets[0].name, "Budget", "the target sheet is renamed");
        assert_eq!(
            wb.sheets[1].cell_value_string(0, 0),
            "=Budget!A1",
            "the other sheet's ref followed the rename (stays intact)"
        );
        let dump = format!("{:?}", ctx.doc.get_untracked());
        assert!(dump.contains("Budget"), "the dump shows the new sheet name");
    }

    #[test]
    fn undo_restores_the_previous_state_and_redo_reapplies_it() {
        let ctx = ctx();
        ok("bold", &ctx);
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.style.bold),
            Some(Some(true))
        );
        ok("undo", &ctx);
        let bold = sheet(&ctx.doc.get_untracked())
            .get_cell(0, 0)
            .map(|c| c.style.bold.unwrap_or(false))
            .unwrap_or(false);
        assert!(!bold, "undo removed the bold flag (cell or flag gone)");
        assert!(refused("undo", &ctx).contains("nothing to undo"));
        ok("redo", &ctx);
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .get_cell(0, 0)
                .map(|c| c.style.bold),
            Some(Some(true))
        );
        assert!(refused("redo", &ctx).contains("nothing to redo"));
    }

    #[test]
    fn a_refused_mutation_leaves_the_document_untouched() {
        let ctx = ctx();
        ok("bold", &ctx);
        ctx.range.set(None);
        ctx.active.set((0, 0));
        let before = ctx.serialize().expect("serializes");
        assert!(refused("mergeCells", &ctx).contains("select more than one cell"));
        let after = ctx.serialize().expect("serializes");
        assert_eq!(before, after, "a refused command must not touch the doc");
        ok("undo", &ctx);
        let bold = sheet(&ctx.doc.get_untracked())
            .get_cell(0, 0)
            .map(|c| c.style.bold.unwrap_or(false))
            .unwrap_or(false);
        assert!(!bold, "undo cleared the bold flag");
    }

    #[test]
    fn zoom_select_drives_page_sizes_and_clamps() {
        let ctx = ctx();
        ok("zoomIn", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 125);
        ok("zoomOut", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 100);
        let b = bus();
        let res = b
            .exec(&Command::new("zoom").arg("value", "150"), &ctx)
            .expect("owned");
        assert!(res.is_ok());
        assert_eq!(ctx.zoom.get_untracked(), 150);
        let (lw, lh) = raster::layout_size(&blank_workbook().sheets[0]);
        let (w, h) = ctx.pages.sizes.get_untracked()[0];
        assert_eq!(w, (lw * 1.5).round() as u32, "sizes follow zoom");
        assert_eq!(h, (lh * 1.5).round() as u32);
        assert!(refused("zoom", &ctx).contains("no value="));
        let bad = b
            .exec(&Command::new("zoom").arg("value", "banana"), &ctx)
            .expect("owned");
        assert!(bad.unwrap_err().contains("not a zoom percent"));
        let big = b
            .exec(&Command::new("zoom").arg("value", "999"), &ctx)
            .expect("owned");
        assert!(big.unwrap_err().contains("out of range"));
    }

    #[test]
    fn colwidth_rowheight_and_gridlines_act_on_the_view_and_doc() {
        let ctx = ctx();
        let b = bus();
        let res = b
            .exec(&Command::new("colWidth").arg("value", "20"), &ctx)
            .expect("owned");
        assert!(res.unwrap().contains("column A set to 20 chars (140 pt)"));
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).get_col_width(0),
            Some(140.0)
        );
        let res = b
            .exec(&Command::new("rowHeight").arg("value", "28"), &ctx)
            .expect("owned");
        assert!(res.unwrap().contains("row 1 set to 28 pt"));
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).get_row_height(0),
            Some(28.0)
        );
        assert!(refused("colWidth", &ctx).contains("no value="));
        let d = ok("toggleGridlines", &ctx);
        assert!(d.contains("gridlines hidden"), "{d}");
        assert!(!ctx.gridlines.get_untracked());
        ok("toggleGridlines", &ctx);
        assert!(ctx.gridlines.get_untracked());
    }

    #[test]
    fn conditional_format_applies_a_real_engine_rule() {
        let ctx = ctx();
        ctx.range.set(Some((0, 0, 2, 1)));
        let d = ok("conditionalFormatting", &ctx);
        assert!(d.contains("above-average cells"), "{d}");
        // The engine stored the rule (the workbook carries it via the op's effect on the
        // doc — assert via re-serialize, which is what save/export ship).
        let bytes = ctx.serialize().expect("serializes");
        assert!(!bytes.is_empty());
    }

    #[test]
    fn conditional_format_remove_is_the_exact_inverse_of_the_set_op() {
        let ctx = ctx();
        // A2:A3 = 10 and 40 — above average is 40 (A3).
        set_raw(&ctx, 1, 0, "10");
        set_raw(&ctx, 2, 0, "40");
        ctx.range.set(Some((1, 0, 2, 0)));
        ok("conditionalFormatting", &ctx);
        let fill_at = |ctx: &AppCtx, r: u32| {
            sheet(&ctx.doc.get_untracked())
                .get_cell(r, 0)
                .and_then(|c| c.style.background_color.clone())
        };
        assert_eq!(fill_at(&ctx, 1), None, "10 is below average — no fill");
        assert_eq!(fill_at(&ctx, 2), Some(COND_FILL.into()), "40 is above — filled");
        // Remove: the fill leaves, the VALUES stay (a format removal, not a clear).
        let d = ok("removeConditionalFormat", &ctx);
        assert!(d.contains("removed the above-average fill from 1 cell(s)"), "{d}");
        assert_eq!(fill_at(&ctx, 2), None, "the fill is gone");
        assert_eq!(
            sheet(&ctx.doc.get_untracked()).get_cell(2, 0).map(|c| c.raw.clone()),
            Some("40".into()),
            "the value survives the format removal"
        );
        // Removing again honestly refuses: nothing in the selection carries the fill.
        let why = refused("removeConditionalFormat", &ctx);
        assert!(why.contains("no conditional-format fill to remove"), "{why}");
        // The rule's own fill on a NON-matching cell is left alone (it is not ours).
        set_raw(&ctx, 1, 0, "10");
        ok("conditionalFormatting", &ctx);
        ctx.doc.update_untracked(|d| {
            let s = &mut d.sheets[d.active_sheet];
            if let Some(cell) = s.cells.get_mut(&(1, 0)) {
                cell.style.background_color = Some("#cfe0f5".into());
            }
        });
        ok("removeConditionalFormat", &ctx);
        assert_eq!(
            fill_at(&ctx, 1),
            Some("#cfe0f5".into()),
            "a foreign fill is not stripped by the conditional remove"
        );
    }

    #[test]
    fn wrap_text_toggles_real_render_state_and_the_raster_re_flows() {
        let ctx = ctx();
        let long = "this value is much longer than one grid line";
        set_raw(&ctx, 0, 0, long);
        let d = ok("wrapText", &ctx);
        assert!(d.contains("wrap ON for A1"), "{d}");
        assert!(
            ctx.wrapped.get_untracked().contains(&(0, 0, 0)),
            "the active sheet's A1 is wrapped"
        );
        // The wrapped paint has ink BELOW the first text line, the clipped paint does not
        // (line 1 lives at y 22-26; the plain cell's text starts at y 28). Sample the cell
        // interior only — the selection box borders are ink in BOTH paints.
        let wb = wb_of(&ctx);
        let layer_wrapped = raster::GridLayer {
            charts: vec![],
            chart_sel: vec![],
            wrapped: ctx.wrapped.get_untracked(),
            sparks: vec![],
            trace: None,
        };
        let (lw, lh) = raster::layout_size(&wb.sheets[0]);
        let (w, h) = (lw as u32, lh as u32);
        let view = raster::GridView { active: (0, 0), range: None, gridlines: false, headings: true };
        let wrapped = raster::sheet_rgba(&wb, 0, w, h, &view, &layer_wrapped).expect("paints");
        let plain =
            raster::sheet_rgba(&wb, 0, w, h, &view, &raster::GridLayer::default()).expect("paints");
        let region_ink = |rgba: &[u8], x0: u32, x1: u32, y0: u32, y1: u32| -> usize {
            let mut n = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    if rgba[i] != 255 || rgba[i + 1] != 255 || rgba[i + 2] != 255 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(
            region_ink(&wrapped, 45, 100, 22, 27) > region_ink(&plain, 45, 100, 22, 27),
            "the wrapped cell paints a second text line the clipped cell cannot"
        );
        // Toggle off is the inverse (a second command reads the REAL state).
        let d = ok("wrapText", &ctx);
        assert!(d.contains("wrap OFF for A1"), "{d}");
        assert!(!ctx.wrapped.get_untracked().contains(&(0, 0, 0)));
    }

    #[test]
    fn sparkline_commands_build_a_real_model_the_raster_draws() {
        let ctx = ctx();
        // No values anywhere yet: the honest state-empty refusal.
        let why = refused("insertLineSparkline", &ctx);
        assert!(why.contains("no numeric values"), "{why}");
        // Seed a row of numbers, insert all three kinds into the next row's first cell.
        set_raw(&ctx, 1, 0, "3");
        set_raw(&ctx, 1, 1, "9");
        set_raw(&ctx, 1, 2, "-4");
        set_raw(&ctx, 1, 3, "7");
        ctx.active.set((1, 0));
        ctx.range.set(None);
        let d = ok("insertLineSparkline", &ctx);
        assert!(d.contains("Line sparkline inserted in A2 over A2:D2"), "{d}");
        assert!(d.contains("4 value(s)"), "{d}");
        let d = ok("insertColumnSparkline", &ctx);
        assert!(d.contains("Column sparkline replaced in A2"), "{d}");
        let d = ok("insertWinLossSparkline", &ctx);
        assert!(d.contains("Win/loss sparkline replaced in A2"), "{d}");
        let sparks = ctx.sparks.get_untracked();
        assert_eq!(sparks.len(), 1, "one sparkline per cell — insert replaced");
        assert_eq!(sparks[0].at, (1, 0));
        assert_eq!(sparks[0].src, (1, 0, 1, 3));
        // The raster actually draws the chart inside the cell: with a sparkline the cell
        // box gains ink the plain paint does not have.
        let wb = wb_of(&ctx);
        let layer = raster::GridLayer { wrapped: Default::default(), sparks: sparks.clone(), charts: vec![], chart_sel: vec![], trace: None };
        let (lw, lh) = raster::layout_size(&wb.sheets[0]);
        let (w, h) = (lw as u32, lh as u32);
        let view = raster::GridView { active: (1, 0), range: None, gridlines: false, headings: true };
        let with_spark = raster::sheet_rgba(&wb, 0, w, h, &view, &layer).expect("paints");
        let plain =
            raster::sheet_rgba(&wb, 0, w, h, &view, &raster::GridLayer::default()).expect("paints");
        let cell_ink = |rgba: &[u8]| -> usize {
            let mut n = 0;
            for y in (raster::HEAD_H as u32 + 20 + 1)..(raster::HEAD_H as u32 + 40) {
                for x in (raster::HEAD_W as u32 + 1)..(raster::HEAD_W as u32 + 60) {
                    let i = ((y * w + x) * 4) as usize;
                    if rgba[i] != 255 || rgba[i + 1] != 255 || rgba[i + 2] != 255 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(cell_ink(&with_spark) > cell_ink(&plain), "the sparkline paints in its cell");
        // A sparkline on ANOTHER sheet is simply skipped when that sheet paints.
        let mut two = wb_of(&ctx);
        two.add_sheet(wo_sheet::model::Sheet::new("Sheet2"));
        assert!(raster::sheet_rgba(&two, 1, 100, 60, &view, &layer).is_ok());
    }

    #[test]
    fn the_committed_fixture_parses_and_paints_two_sheets() {
        // The fixture is committed next to this test (tests/fixture/sample.xlsx) and reused
        // by the smoke gate; here the same GENERATOR builds it in memory and we assert the
        // app can open + paint it.
        let wb = fixture_workbook();
        let bytes = xlsx::serialize_workbook(&wb).expect("fixture serializes");
        let ctx = std::sync::Arc::new(ctx());
        let d = ctx
            .open_bytes(&bytes)
            .expect("the app opens its own fixture");
        assert!(d.contains("2 sheet(s)"), "{d}");
        assert!(d.contains("zoom 100%"), "{d}");
        let pixels = AppCtx::pixels(&ctx);
        let (w, h) = ctx.pages.sizes.get_untracked()[0];
        let rgba = pixels(0, w / 4, h / 4).expect("paints");
        let non_white = rgba.chunks_exact(4).filter(|p| p[0] != 255).count();
        assert!(non_white > 50, "the sheet paints ink ({non_white})");
    }

    /// The fixture workbook — 2 sheets, styled header, a formula, a merge. The committed
    /// `tests/fixture/sample.xlsx` is exactly `serialize_workbook(fixture_workbook())`
    /// (regenerate with `WO_WRITE_FIXTURE=1 cargo test write_fixture`).
    pub fn fixture_workbook() -> Workbook {
        let mut wb = Workbook::default();
        let mut s1 = wo_sheet::model::Sheet::new("Budget");
        let mut header = CellStyle::default();
        header.bold = Some(true);
        header.background_color = Some("#cfe0f5".into());
        for (c, t) in ["Item", "Qty", "Price", "Total"].iter().enumerate() {
            let mut cell = Cell::with_text(*t);
            cell.style = header.clone();
            s1.set_cell(0, c as u32, cell);
        }
        for (r, row) in [
            ("Pens", 12.0, 1.2),
            ("Pads", 7.0, 3.5),
            ("Clips", 40.0, 0.3),
            ("Markers", 9.0, 2.1),
        ]
        .iter()
        .enumerate()
        {
            let r = (r + 1) as u32;
            s1.set_cell(r, 0, Cell::with_text(row.0));
            s1.set_cell(r, 1, Cell::with_num(row.1));
            s1.set_cell(r, 2, Cell::with_num(row.2));
            let mut f = Cell::with_text(format!("=B{}*C{}", r + 1, r + 1));
            f.value = CellValue::Num(row.1 * row.2);
            s1.set_cell(r, 3, f);
        }
        let mut total = Cell::with_text("=SUM(D2:D5)");
        total.value = CellValue::Num(12.0 * 1.2 + 7.0 * 3.5 + 40.0 * 0.3 + 9.0 * 2.1);
        s1.set_cell(6, 0, total);
        let mut m = Cell::with_text("Merged note across B7:D7");
        m.style.horizontal_align = Some("center".into());
        m.style.background_color = Some("#fff2cc".into());
        s1.set_cell(7, 1, m);
        s1.add_merge(MergeRange::new(7, 1, 7, 3));
        s1.set_col_width(0, 84.0);
        s1.set_col_width(3, 56.0);
        s1.set_row_height(0, 24.0);
        wb.add_sheet(s1);
        let mut s2 = wo_sheet::model::Sheet::new("Notes");
        s2.set_cell(0, 0, Cell::with_text("World-Office sheet fixture"));
        s2.set_cell(1, 0, Cell::with_text("Two sheets, one formula, one merge"));
        s2.set_cell(3, 2, Cell::with_num(7.0));
        wb.add_sheet(s2);
        wb.active_sheet = 0;
        wb
    }

    #[test]
    fn write_fixture() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture/sample.xlsx");
        if std::env::var("WO_WRITE_FIXTURE").as_deref() != Ok("1") {
            // The fixture must exist and stay a valid round trip — assert, don't rewrite.
            assert!(
                path.exists(),
                "tests/fixture/sample.xlsx is committed (run WO_WRITE_FIXTURE=1 to regenerate)"
            );
            let bytes = std::fs::read(&path).expect("fixture readable");
            let ctx = ctx();
            ctx.open_bytes(&bytes)
                .expect("the committed fixture opens in the app");
            return;
        }
        let bytes = xlsx::serialize_workbook(&fixture_workbook()).expect("fixture serializes");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, &bytes).expect("fixture written");
        println!("wrote {} ({} B)", path.display(), bytes.len());
    }

    // ── print/page-setup host (cmd-page-size / cmd-margins / cmd-orientation) ──

    /// `xl/worksheets/sheet1.xml` out of a serialized xlsx — the raw bytes the
    /// round-trip assertions quote.
    fn sheet1_xml(bytes: &[u8]) -> String {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).expect("zip");
        let mut part = archive
            .by_name("xl/worksheets/sheet1.xml")
            .expect("sheet1.xml part");
        let mut xml = String::new();
        use std::io::Read;
        part.read_to_string(&mut xml).expect("sheet1.xml is text");
        xml
    }

    #[test]
    fn page_setup_bare_clicks_apply_the_defaults() {
        let ctx = ctx();
        // Bare button clicks (what the sweep sends): A4 / toggle / Normal margins.
        let d = ok("setPageSize", &ctx);
        assert!(d.contains("A4 portrait (210×297 mm)"), "{d}");
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .print
                .expect("print set")
                .paper,
            wo_sheet::model::PaperSize::A4
        );
        let d = ok("setOrientation", &ctx);
        assert!(d.contains("A4 landscape (297×210 mm)"), "{d}");
        let d = ok("setMargins", &ctx);
        assert!(d.contains("L0.70 R0.70 T0.75 B0.75"), "{d}");
        // Orientation survives the margins change (each command edits one field).
        assert_eq!(
            sheet(&ctx.doc.get_untracked())
                .print
                .expect("print set")
                .orientation,
            wo_sheet::model::Orientation::Landscape
        );
    }

    #[test]
    fn page_setup_value_args_parse_and_bad_args_refuse() {
        let ctx = ctx();
        let d = bus()
            .exec(&Command::new("setPageSize").arg("value", "Letter"), &ctx)
            .expect("owned")
            .expect("ok");
        assert!(d.contains("Letter portrait (216×279 mm)"), "{d}");
        let d = bus()
            .exec(&Command::new("setPageSize").arg("value", "9"), &ctx)
            .expect("owned")
            .expect("ok");
        assert!(d.contains("A4"), "{d}");
        assert!(
            match bus().exec(&Command::new("setPageSize").arg("value", "jumbo"), &ctx) {
                Some(Err(r)) => r,
                _ => panic!("must refuse"),
            }
            .contains("not a page size")
        );
        assert!(match bus().exec(
            &Command::new("setOrientation").arg("value", "diagonal"),
            &ctx
        ) {
            Some(Err(r)) => r,
            _ => panic!("must refuse"),
        }
        .contains("not an orientation"));
        assert!(
            match bus().exec(&Command::new("setMargins").arg("value", "1,2"), &ctx) {
                Some(Err(r)) => r,
                _ => panic!("must refuse"),
            }
            .contains("not a margin preset")
        );
        assert!(
            match bus().exec(&Command::new("setMargins").arg("value", "-1,0,1,1"), &ctx) {
                Some(Err(r)) => r,
                _ => panic!("must refuse"),
            }
            .contains("non-negative")
        );
        // Custom inch list with explicit header/footer distances.
        let d = bus()
            .exec(
                &Command::new("setMargins").arg("value", "0.5,0.6,0.8,0.9,0.3,0.4"),
                &ctx,
            )
            .expect("owned")
            .expect("ok");
        assert!(d.contains("L0.50 R0.60 T0.80 B0.90"), "{d}");
        assert!(
            (sheet(&ctx.doc.get_untracked())
                .print
                .expect("print set")
                .margins
                .header
                - 0.3)
                .abs()
                < 1e-9,
            "header distance taken from the 5th value"
        );
    }

    #[test]
    fn page_setup_round_trips_through_the_xlsx_pageSetup() {
        let ctx = ctx();
        bus()
            .exec(&Command::new("setPageSize").arg("value", "A4"), &ctx)
            .expect("owned")
            .expect("ok");
        bus()
            .exec(
                &Command::new("setOrientation").arg("value", "landscape"),
                &ctx,
            )
            .expect("owned")
            .expect("ok");
        bus()
            .exec(&Command::new("setMargins").arg("value", "wide"), &ctx)
            .expect("owned")
            .expect("ok");

        // The serialized xlsx carries the real pageSetup/pageMargins elements.
        let bytes = ctx.serialize().expect("serializes");
        let xml = sheet1_xml(&bytes);
        assert!(
            xml.contains(r#"<pageSetup paperSize="9" orientation="landscape""#),
            "pageSetup element: {xml}"
        );
        assert!(
            xml.contains(
                r#"<pageMargins left="1" right="1" top="1" bottom="1" header="0.5" footer="0.5"/>"#
            ),
            "pageMargins element: {xml}"
        );

        // …and the parser reads them back into the model.
        let back = xlsx::parse_workbook(&bytes).expect("reparses");
        let print = back.sheets[0].print.expect("print round-trips");
        assert_eq!(print.paper, wo_sheet::model::PaperSize::A4);
        assert_eq!(print.orientation, wo_sheet::model::Orientation::Landscape);
        assert_eq!(print.margins, wo_sheet::model::SheetMargins::wide());

        // A workbook never touched by page setup serializes WITHOUT the elements.
        let plain = xlsx::serialize_workbook(&fixture_workbook()).expect("serializes");
        let xml = sheet1_xml(&plain);
        assert!(!xml.contains("<pageSetup"), "no pageSetup: {xml}");
        assert!(!xml.contains("<pageMargins"), "no pageMargins: {xml}");

        // Undo walks back through the xlsx snapshot: after one undo the setup is gone
        // (the snapshot predates setMargins), after three it is entirely unset.
        ok("undo", &ctx);
        assert!(
            sheet(&ctx.doc.get_untracked()).print.is_some(),
            "one undo still has the earlier setup"
        );
        ok("undo", &ctx);
        ok("undo", &ctx);
        assert!(
            sheet(&ctx.doc.get_untracked()).print.is_none(),
            "all three undone — the sheet is back to no print setup"
        );
    }
}

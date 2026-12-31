//! Gate hooks for the sheet app — the word app's `woProbe` shape, applied to the grid.
//!
//! Two window functions, registered at boot (the trunk loader is an inline module a
//! probe cannot import, so they land on `window`):
//!
//! * `window.woProbe(what)` — a READ-ONLY view over the wo-sheet engine's real state:
//!   the workbook's cells (raw, evaluated value, formula, style), merges, column widths,
//!   row heights, autofilter, validations, worksheet tables (the Insert ▸ Table object
//!   layer), print setup, the selection/range, the active
//!   sheet, the app's layout/render state, and the session charts (their `ChartKind`
//!   read back through wo-chart's serde). Every arm returns JSON (`{"error":…}` on
//!   a bad arm name). A probe MUST NOT be able to mutate the document — that is what
//!   makes its reads trustworthy.
//! * `window.woSetup(request)` — the gate's SETUP hook (the `woSetEditMode` pattern):
//!   it types cells / anchors a range selection THROUGH the app's own op path
//!   ([`crate::ops::AppCtx::apply_op`]), so undo history and the repaint stay exactly
//!   what a user's typing would leave behind. Setup is not the effect under test — the
//!   effect is always the command-bar click the probe makes afterwards.

use std::collections::BTreeMap;

use leptos::prelude::*;
use serde_json::{json, Value};
use wo_editor_shell::command_bus::Command;

use crate::ops::AppCtx;

/// How many cells a ranged `selected` probe may spell out — a probe read must stay
/// bounded no matter how big the selection is (the summary still tells the truth).
const SELECTED_CELL_CAP: usize = 4096;

/// The evaluated value of a cell as the engine holds it (`CellValue::Display`); an
/// empty cell reports the empty string — `raw` carries what was typed.
fn value_string(cell: &wo_sheet::model::Cell) -> String {
    match &cell.value {
        wo_formula::ast::CellValue::Empty => String::new(),
        v => v.to_string(),
    }
}

/// One cell as JSON: the A1 ref, what was typed (and DISPLAYED — this app has no recalc
/// pass, so a formula cell shows its formula text), the engine's parsed value, the formula
/// source, the engine's EVALUATION of that formula (null when there is none), and the style.
fn cell_json(wb: &wo_sheet::model::Workbook, sheet_idx: usize, row: u32, col: u32) -> Option<Value> {
    let sheet = wb.sheets.get(sheet_idx)?;
    let cell = sheet.get_cell(row, col)?;
    let style = serde_json::to_value(&cell.style).unwrap_or(Value::Null);
    // The engine's evaluator, the same path `find` uses to match formula results — so a
    // probe can assert what a stored formula computes to, not just its formula text.
    let (eval, eval_error) = if cell.formula.is_some() {
        let ectx = wo_sheet::formula_eval::WorkbookEvalContext::with_sheet(wb, "");
        match wo_formula::eval::eval_str(cell.raw.trim_start_matches('='), &ectx) {
            Ok(v) => (Some(v.to_string()), None),
            Err(e) => (None, Some(e.to_string())),
        }
    } else {
        (None, None)
    };
    Some(json!({
        "ref": crate::xlsx::rc_to_a1(row, col),
        "raw": cell.raw,
        "value": value_string(cell),
        "formula": cell.formula.as_ref().map(|_| cell.raw.clone()),
        "eval": eval,
        "eval_error": eval_error,
        "style": style,
    }))
}

/// Cells of a sheet keyed by A1 ref, sorted row-major so a probe read is stable.
fn cells_json(wb: &wo_sheet::model::Workbook, sheet_idx: usize) -> Value {
    let mut map = serde_json::Map::new();
    let keys = wb.sheets.get(sheet_idx).map(|s| {
        let mut keys: Vec<(u32, u32)> = s.cells.keys().copied().collect();
        keys.sort_unstable();
        keys
    });
    for (r, c) in keys.unwrap_or_default() {
        // Phantom cells (created by a style sweep, empty raw AND empty value) are noise —
        // the probe reports the cells that carry something.
        let Some(cj) = cell_json(wb, sheet_idx, r, c) else { continue };
        if cj["raw"] == "" && cj["value"] == "" && cj["formula"] == Value::Null {
            let s = &cj["style"];
            if s == &serde_json::to_value(wo_sheet::model::CellStyle::default()).unwrap_or(Value::Null) {
                continue;
            }
        }
        map.insert(crate::xlsx::rc_to_a1(r, c), cj);
    }
    Value::Object(map)
}

/// `Range2d` → `A1:B2`.
fn range_label(r: &wo_sheet::model::Range2d) -> String {
    format!(
        "{}:{}",
        crate::xlsx::rc_to_a1(r.start_row, r.start_col),
        crate::xlsx::rc_to_a1(r.end_row, r.end_col)
    )
}

/// `MergeRange` → `A1:B2`.
fn merge_label(m: &wo_sheet::model::MergeRange) -> String {
    format!(
        "{}:{}",
        crate::xlsx::rc_to_a1(m.start_row, m.start_col),
        crate::xlsx::rc_to_a1(m.end_row, m.end_col)
    )
}

/// A sheet's STRUCTURE (everything but the cell map): merges, widths, heights, filter,
/// validations, protection, print setup, the print TEXT (header/footer) — what the
/// Sheets/Data/View-tab effects land in. `hf` is the app-side print-text record for
/// THIS sheet's name (None = the sheet carries no header/footer text).
fn sheet_structure(
    sheet: &wo_sheet::model::Sheet,
    index: usize,
    active: usize,
    hf: Option<&crate::ops::PageHeaderFooter>,
) -> Value {
    let merges: Vec<String> = sheet.merges.iter().map(merge_label).collect();
    let col_widths: BTreeMap<String, f32> = sheet
        .col_widths
        .iter()
        .map(|(c, w)| (crate::raster::col_letter(*c), *w))
        .collect();
    let row_heights: BTreeMap<String, f32> = sheet
        .row_heights
        .iter()
        .map(|(r, h)| ((r + 1).to_string(), *h))
        .collect();
    let validations: Vec<Value> = sheet
        .validations
        .iter()
        .map(|v| {
            json!({
                "range": range_label(&v.range),
                "type": format!("{:?}", v.validation_type),
                "operator": format!("{:?}", v.operator),
                "formula1": v.formula1,
                "formula2": v.formula2,
            })
        })
        .collect();
    // The worksheet tables (Insert ▸ Table): the object layer's named ranges —
    // id/name/extent/header flag plus the LOOK the object painted into the
    // range's cells (which is what the export formats carry).
    let tables: Vec<Value> = sheet
        .tables
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "range": range_label(&t.range),
                "header": t.header,
            })
        })
        .collect();
    json!({
        "index": index,
        "active": index == active,
        "name": sheet.name,
        "id": sheet.id,
        "visible": sheet.visible,
        "merges": merges,
        "col_widths": col_widths,
        "row_heights": row_heights,
        "frozen": sheet.frozen,
        "autofilter": sheet.autofilter.as_ref().map(|f| json!({
            "range": range_label(&f.range),
            "criteria": f.filters.len(),
        })),
        "validations": validations,
        "tables": tables,
        "protection": { "enabled": sheet.protection.enabled },
        "print": sheet.print.as_ref().map(|p| serde_json::to_value(p).unwrap_or(Value::Null)),
        "header": hf.map(|h| h.header.clone()).unwrap_or_default(),
        "footer": hf.map(|h| h.footer.clone()).unwrap_or_default(),
        "used": {
            "max_row": sheet.max_row(),
            "max_col": sheet.max_col(),
            "cells": sheet.cells.len(),
        },
    })
}

/// The whole workbook — cells and all. The `model` arm is THE truth every family gate
/// reads; everything else is a focused view over the same document.
fn model_json(ctx: &AppCtx) -> Value {
    ctx.doc.with_untracked(|d| {
        let sheets: Vec<Value> = d
            .sheets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let hf = ctx.hf.with_untracked(|m| m.get(&s.name).cloned());
                let mut v = sheet_structure(s, i, d.active_sheet, hf.as_ref());
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("cells".into(), cells_json(d, i));
                }
                v
            })
            .collect();
        json!({
            "active_sheet": d.active_sheet,
            "revision": d.revision,
            "calc_mode": format!("{:?}", d.calc_mode),
            "defined_names": d.defined_names.iter().map(|n| json!({
                "name": n.name, "refs": n.refs, "scope": n.scope,
            })).collect::<Vec<_>>(),
            "sheets": sheets,
        })
    })
}

/// The selection: active cell, anchored range (or the single-cell form), and the cells
/// the selection covers with their values (capped).
fn selected_json(ctx: &AppCtx) -> Value {
    let sheet_idx = ctx
        .doc
        .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
    let (ar, ac) = ctx.active.get_untracked();
    let range = ctx.range.get_untracked();
    let (r1, c1, r2, c2) = range.unwrap_or((ar, ac, ar, ac));
    let label = match range {
        None => crate::xlsx::rc_to_a1(ar, ac),
        Some(_) => format!(
            "{}:{}",
            crate::xlsx::rc_to_a1(r1, c1),
            crate::xlsx::rc_to_a1(r2, c2)
        ),
    };
    let cells = ctx.doc.with_untracked(|d| {
        let mut out = vec![];
        'rows: for r in r1..=r2 {
            for c in c1..=c2 {
                if out.len() >= SELECTED_CELL_CAP {
                    break 'rows;
                }
                if let Some(cj) = cell_json(d, sheet_idx, r, c) {
                    out.push(cj);
                }
            }
        }
        out
    });
    json!({
        "sheet_index": sheet_idx,
        "active": crate::xlsx::rc_to_a1(ar, ac),
        "range": label,
        "anchored": range.is_some(),
        "cells": cells,
    })
}

/// The app's layout truth: zoom, gridlines, the frozen header band (headings — what the
/// layout tab's headings checkbox flips), and each sheet's layout + canvas pixel size
/// (what the raster actually paints at, and what a zoom/col-width effect must move).
fn layout_json(ctx: &AppCtx) -> Value {
    let zoom = ctx.zoom.get_untracked();
    let gridlines = ctx.gridlines.get_untracked();
    let headings = ctx.headings.get_untracked();
    let sizes = ctx.pages.sizes.get_untracked();
    let pages: Vec<Value> = ctx.doc.with_untracked(|d| {
        d.sheets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let (lw, lh) = crate::raster::layout_size(s);
                let (cw, ch) = sizes.get(i).copied().unwrap_or((0, 0));
                json!({
                    "index": i,
                    "name": s.name,
                    "layout_px": [lw, lh],
                    "canvas_px": [cw, ch],
                })
            })
            .collect()
    });
    json!({ "zoom": zoom, "gridlines": gridlines, "headings": headings, "pages": pages })
}

/// The app's render/session state: sparklines, wrapped cells, the open function host,
/// undo/redo depths, the session clipboard, the docserver session, the status line.
fn render_json(ctx: &AppCtx) -> Value {
    let sparks: Vec<Value> = ctx
        .sparks
        .get_untracked()
        .iter()
        .map(|s| {
            json!({
                "kind": s.kind.name(),
                "sheet": s.sheet,
                "at": crate::xlsx::rc_to_a1(s.at.0, s.at.1),
                "src": format!(
                    "{}:{}",
                    crate::xlsx::rc_to_a1(s.src.0, s.src.1),
                    crate::xlsx::rc_to_a1(s.src.2, s.src.3)
                ),
            })
        })
        .collect();
    let wrapped: Vec<String> = ctx
        .wrapped
        .get_untracked()
        .iter()
        .map(|(sh, r, c)| format!("{}!{}", sh, crate::xlsx::rc_to_a1(*r, *c)))
        .collect();
    let clipboard = ctx.clipboard.lock().expect("clipboard lock").clone();
    let clip = clipboard.map(|block| {
        let filled = block
            .iter()
            .flat_map(|r| r.iter())
            .filter(|c| c.value != wo_formula::ast::CellValue::Empty)
            .count();
        json!({
            "rows": block.len(),
            "cols": block.first().map(|r| r.len()).unwrap_or(0),
            "filled": filled,
            "first": block
                .iter()
                .flat_map(|r| r.iter())
                .find(|c| c.value != wo_formula::ast::CellValue::Empty)
                .map(|c| c.raw.clone())
                .unwrap_or_default(),
        })
    });
    let panel = ctx.func_panel.get_untracked().map(|a| {
        json!({
            "kind": match a.kind { crate::ops::FuncKind::VLookup => "vlookup", _ => "if" },
            "target": crate::xlsx::rc_to_a1(a.target.0, a.target.1),
        })
    });
    json!({
        "sparks": sparks,
        "wrapped": wrapped,
        "func_panel": panel,
        "hf_panel": ctx.hf_panel.get_untracked().map(|a| {
            json!({ "kind": a.kind.name(), "text": a.text })
        }),
        "trace": ctx.trace.get_untracked().map(|t| {
            json!({
                "kind": t.kind.name(),
                "sheet": t.sheet,
                "anchor": crate::xlsx::rc_to_a1(t.anchor.0, t.anchor.1),
                "arrows": t.arrows.iter().map(|a| json!({
                    "from": crate::xlsx::rc_to_a1(a.from.0, a.from.1),
                    "to": crate::xlsx::rc_to_a1(a.to.0, a.to.1),
                })).collect::<Vec<_>>(),
            })
        }),
        "undo_depth": ctx.undo.lock().expect("undo lock").len(),
        "redo_depth": ctx.redo.lock().expect("redo lock").len(),
        "clipboard": clip,
        "session": ctx.session.get(),
        "status": ctx.status.get_untracked(),
    })
}

/// The session charts — the sheet's object layer. Each chart reports its
/// anchor, source range, ChartKind (wo-chart's own serde), title, series and
/// its Z: `z` is the chart's position in ITS SHEET's draw order (0 = painted
/// first/back, last = front — the raster paints in list order, so where boxes
/// overlap the higher z covers the lower). Top level: the active sheet's
/// `draw_order` (the list the arrange verbs permute), the `selected` charts in
/// selection order, the `groups`, and the DECLARED persistence boundary (the
/// xlsx drawing leg is deferred, so save/reload drops the layer — pinned by a
/// host test, not hidden).
fn charts_json(ctx: &AppCtx) -> Value {
    let active = ctx
        .doc
        .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
    let charts_signal = ctx.charts.get_untracked();
    let mut z_counters: BTreeMap<usize, usize> = BTreeMap::new();
    let charts: Vec<Value> = charts_signal
        .iter()
        .map(|c| {
            let z = {
                let counter = z_counters.entry(c.sheet).or_insert(0);
                let z = *counter;
                *counter += 1;
                z
            };
            json!({
                "id": c.id,
                "sheet": c.sheet,
                "anchor": crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1),
                "source": format!(
                    "{}:{}",
                    crate::xlsx::rc_to_a1(c.source.0, c.source.1),
                    crate::xlsx::rc_to_a1(c.source.2, c.source.3)
                ),
                "chartKind": serde_json::to_value(c.chart.kind).unwrap_or(Value::Null),
                "title": c.chart.title.as_ref().map(|t| t.text.clone()),
                "series": c.series_count(),
                "points": c.point_count(),
                "series_names": c.chart.series.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
                "z": z,
                "selected": ctx.chart_sel.get_untracked().contains(&c.id),
                "group": ctx
                    .chart_groups
                    .get_untracked()
                    .iter()
                    .find(|g| g.members.contains(&c.id))
                    .map(|g| format!("g{}", g.id)),
            })
        })
        .collect();
    let draw_order: Vec<String> = charts_signal
        .iter()
        .filter(|c| c.sheet == active)
        .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
        .collect();
    let selected: Vec<String> = {
        let sel = ctx.chart_sel.get_untracked();
        charts_signal
            .iter()
            .filter(|c| c.sheet == active && sel.contains(&c.id))
            .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
            .collect()
    };
    let groups: Vec<Value> = ctx
        .chart_groups
        .get_untracked()
        .iter()
        .map(|g| {
            let members: Vec<String> = charts_signal
                .iter()
                .filter(|c| g.members.contains(&c.id))
                .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
                .collect();
            json!({
                "id": format!("g{}", g.id),
                "members": members,
            })
        })
        .collect();
    json!({
        "persistence": "session-only — the xlsx save leg (xl/drawings + xl/charts) is deferred; save/reload drops charts",
        "object_layer": "the session charts float at their anchors — the list order is the draw order (z 0 = back); arrange reorders it",
        "charts": charts,
        "draw_order": draw_order,
        "selected": selected,
        "groups": groups,
    })
}

/// The live command bar at the CURRENT edit-mode state: each visible tab's control ids +
/// commands in render order, plus the pinned BAR_SPEC rows (tab/group/id/command). The
/// ribbon gate cross-checks this against the DOM — the placement (tab/group) truth the
/// shell's flat panel cannot carry (the pdf app's `bar` arm, same shape).
fn bar_json(ctx: &AppCtx) -> Value {
    let edit_mode = ctx.edit_mode.get_untracked();
    json!({
        "edit_mode": edit_mode,
        "tabs": crate::ops::bar_tabs_visible(edit_mode)
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "label": t.label,
                    "controls": t
                        .controls
                        .iter()
                        .filter(|c| c.command().is_some())
                        .map(|c| json!({ "id": c.id, "command": c.command() }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>(),
        "spec": crate::ops::BAR_SPEC
            .iter()
            .map(|r| json!({
                "tab": r.tab,
                "group": r.group,
                "id": r.id,
                "command": r.command,
            }))
            .collect::<Vec<_>>(),
    })
}

/// `woProbe(what)` — the arms. Unknown arms answer `{"error": …}`, never a guess.
pub fn probe(what: &str, ctx: &AppCtx) -> String {
    let arm = what.trim();
    if let Some(reference) = arm.strip_prefix("cell:") {
        return single_cell(reference, ctx);
    }
    match arm {
        "model" => serde_json::to_string(&model_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "sheet" => serde_json::to_string(&ctx.doc.with_untracked(|d| {
            let sheet = d
                .sheets
                .get(d.active_sheet)
                .expect("a workbook always keeps at least one sheet");
            let hf = ctx.hf.with_untracked(|m| m.get(&sheet.name).cloned());
            sheet_structure(sheet, d.active_sheet, d.active_sheet, hf.as_ref())
        }))
        .unwrap_or_else(|e| err(&e.to_string())),
        "sheets" => serde_json::to_string(&ctx.doc.with_untracked(|d| {
            json!(d
                .sheets
                .iter()
                .enumerate()
                .map(|(i, s)| json!({
                    "index": i,
                    "name": s.name,
                    "active": i == d.active_sheet,
                    "visible": s.visible,
                    "cells": s.cells.len(),
                }))
                .collect::<Vec<_>>())
        }))
        .unwrap_or_else(|e| err(&e.to_string())),
        "selected" => serde_json::to_string(&selected_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "layout" => serde_json::to_string(&layout_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "render" => serde_json::to_string(&render_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "charts" => serde_json::to_string(&charts_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "bar" => serde_json::to_string(&bar_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        // CE-IDENTITY: the boot's presence name ("Demo User" on a plain boot) — the
        // gate can pin what the grid/co-edit claim about the user.
        "user" => serde_json::json!(crate::current_user()).to_string(),
        other => err(&format!("unknown probe {other}")),
    }
}

/// `woProbe("cell:B3")` — one cell's full record (raw, value, formula, style), or
/// `{"ref":…, "empty":true}` when the sheet holds nothing there.
fn single_cell(reference: &str, ctx: &AppCtx) -> String {
    let cell = match crate::xlsx::a1_to_rc(reference.trim()) {
        Ok((r, c)) => ctx.doc.with_untracked(|d| {
            let sheet_idx = d.active_sheet.min(d.sheets.len().saturating_sub(1));
            cell_json(d, sheet_idx, r, c)
        }),
        Err(e) => return err(&e.to_string()),
    };
    let out = cell.unwrap_or_else(|| {
        json!({ "ref": reference.trim().to_uppercase(), "empty": true })
    });
    serde_json::to_string(&out).unwrap_or_else(|e| err(&e.to_string()))
}

fn err(message: &str) -> String {
    serde_json::to_string(&json!({ "error": message })).unwrap_or_else(|_| {
        "{\"error\":\"probe json failed\"}".to_string()
    })
}

// ── the gate's SETUP hook ────────────────────────────────────────────────────────────────

/// `woSetup(request)` verbs — every mutation goes through [`AppCtx::apply_op`] (or the
/// app's own view setters), so the document history and the repaint are the real ones:
///   reset            reopen the blank workbook, clear the app render state
///   set <A1> <raw>   type into a cell (raw may carry a formula, `=SUM(A1:A2)`)
///   range A1:B2      anchor the selection a drag would leave (active = the anchor)
///   active <A1>      move the active cell (keeps any anchored range)
///   sheet <n|name>   switch the active sheet (1-based number, or exact name)
///   chart-sel <A1s>  select the charts anchored at those cells (`A1+E1`,
///                    `A1,A5`, or `none` to clear) — the arrange selection
///   reload           re-open the CURRENT document through the app's own save bytes
///                    (serialize → parse → install) — the static gate's stand-in for
///                    a docserver reload; the effect under test stays the control
///                    click, this is only how the saved state is read back
pub fn setup(request: &str, ctx: &AppCtx) -> String {
    let mut parts = request.split_whitespace();
    let verb = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest = request.trim()[verb.len().min(request.trim().len())..]
        .trim()
        .to_string();
    match verb.as_str() {
        "reset" => {
            let blank = crate::xlsx::serialize_workbook(&crate::ops::blank_workbook())
                .map_err(|e| format!("blank workbook serialize: {e}"));
            match blank {
                Err(e) => format!("setup — {e}"),
                Ok(bytes) => match ctx.open_bytes(&bytes) {
                    Err(e) => format!("setup — reopen failed: {e}"),
                    Ok(detail) => {
                        ctx.sparks.set(vec![]);
                        ctx.charts.set(vec![]);
                        ctx.chart_sel.set(vec![]);
                        ctx.chart_groups.set(vec![]);
                        ctx.wrapped.set(Default::default());
                        ctx.trace.set(None);
                        *ctx.clipboard.lock().expect("clipboard lock") = None;
                        // The view state is app-local (the workbook carries none of it):
                        // restore the boot defaults so every probe starts identical.
                        ctx.zoom.set(100);
                        ctx.gridlines.set(true);
                        ctx.set_sizes();
                        format!("setup ok — blank workbook reopened ({detail})")
                    }
                },
            }
        }
        // RELOAD through the app's own save bytes: serialize the CURRENT document
        // (the exact bytes a save PUTs — `<headerFooter>` print text included) and
        // re-open them through the REAL open path. The save/reload probes' read
        // mechanism on a static gate (no docserver to boot a saved ?doc_id= from):
        // the effect under test is always the CONTROL CLICK before it, this is only
        // how the probe reads the saved state back.
        "reload" => match ctx.serialize() {
            Err(e) => format!("setup — serialize: {e}"),
            Ok(bytes) => match ctx.open_bytes(&bytes) {
                Err(e) => format!("setup — reopen failed: {e}"),
                Ok(detail) => {
                    format!("setup ok — the document re-opened from its own save bytes ({detail})")
                }
            },
        },
        "set" => {
            if rest.is_empty() {
                return "setup — set needs a cell ref and a value (set A1 5)".into();
            }
            let mut it = rest.splitn(2, ' ');
            let Some(reference) = it.next() else {
                return "setup — set needs a cell ref and a value (set A1 5)".into();
            };
            let raw = it.next().unwrap_or("").trim().to_string();
            let Ok((r, c)) = crate::xlsx::a1_to_rc(reference) else {
                return format!("setup — {reference:?} is not an A1 ref");
            };
            match ctx.apply_op(&wo_sheet::model::SheetOp::SetCell {
                row: r,
                col: c,
                raw,
            }) {
                Ok(detail) => format!("setup ok — {detail}"),
                Err(e) => format!("setup — {e}"),
            }
        }
        "range" => match parse_range(&rest) {
            // A single ref is a plain click: fresh selection on that cell.
            Ok(((r, c), _)) if !rest.contains(':') => {
                ctx.active.set((r, c));
                ctx.range.set(None);
                format!("setup ok — selection on {}", ctx.target_label())
            }
            Ok(((r1, c1), (r2, c2))) => {
                ctx.active.set((r1, c1));
                ctx.range.set(Some((r1.min(r2), c1.min(c2), r1.max(r2), c2.max(c2))));
                format!(
                    "setup ok — selection anchored on {}",
                    ctx.target_label()
                )
            }
            Err(e) => format!("setup — {e}"),
        },
        // The chart layer's multi-select (`chart-sel A1+E1`, `chart-sel none`) —
        // the arrange verbs' selection path, the same shape as `range A1:B2`
        // (multi-select is not UI-reachable by a plain grid click; the setup is
        // the accepted probe anchor, never the effect under test).
        "chart-sel" => {
            let wanted = rest.trim();
            if wanted == "none" || wanted.is_empty() {
                let n = ctx.chart_sel.get_untracked().len();
                ctx.chart_sel.set(vec![]);
                return format!("setup ok — chart selection cleared ({n} dropped)");
            }
            let active = ctx
                .doc
                .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)));
            let mut ids = Vec::new();
            for reference in wanted.split(['+', ',']) {
                let Ok((r, c)) = crate::xlsx::a1_to_rc(reference.trim()) else {
                    return format!("setup — {reference:?} is not an A1 ref");
                };
                let found = ctx.charts.get_untracked().iter().find_map(|ch| {
                    (ch.sheet == active && ch.anchor == (r, c)).then_some(ch.id)
                });
                match found {
                    Some(id) => ids.push(id),
                    None => {
                        return format!(
                            "setup — no chart anchored at {} on sheet {} (the layer holds {})",
                            reference.trim(),
                            active + 1,
                            ctx.charts.get_untracked().len()
                        )
                    }
                }
            }
            let count = ids.len();
            ctx.chart_sel.set(ids);
            format!("setup ok — {count} chart(s) selected")
        }
        "active" => match crate::xlsx::a1_to_rc(rest.trim()) {
            Ok((r, c)) => {
                ctx.active.set((r, c));
                format!("setup ok — active cell {}", ctx.target_label())
            }
            Err(_) => format!("setup — {:?} is not an A1 ref", rest.trim()),
        },
        "sheet" => {
            let want = rest.trim();
            let idx = ctx.doc.with_untracked(|d| {
                if let Ok(n) = want.parse::<usize>() {
                    return Some(n.saturating_sub(1));
                }
                d.sheets.iter().position(|s| s.name == want)
            });
            match idx {
                Some(i) if i < ctx.doc.with_untracked(|d| d.sheets.len()) => {
                    match ctx.select_sheet(i) {
                        Ok(detail) => format!("setup ok — {detail}"),
                        Err(e) => format!("setup — {e}"),
                    }
                }
                _ => format!("setup — no sheet {want:?}"),
            }
        }
        other => format!("setup — unknown verb {other:?} (reset/set/range/active/sheet)"),
    }
}

/// `A1` or `A1:B2` → `((r,c),(r,c))` — the setup hook's range grammar.
fn parse_range(s: &str) -> Result<((u32, u32), (u32, u32)), String> {
    let (a, b) = s
        .split_once(':')
        .map(|(a, b)| (a.trim(), Some(b.trim())))
        .unwrap_or((s.trim(), None));
    let from = crate::xlsx::a1_to_rc(a)?;
    let to = match b {
        Some(b) => crate::xlsx::a1_to_rc(b)?,
        None => from,
    };
    Ok((from, to))
}

// ── tests ────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use leptos::prelude::RwSignal;
    use wo_sheet::model::SheetOp;

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    fn seed(ctx: &AppCtx, r: u32, c: u32, raw: &str) {
        ctx.apply_op(&SheetOp::SetCell {
            row: r,
            col: c,
            raw: raw.to_string(),
        })
        .expect("seed applies");
    }

    fn read(what: &str, ctx: &AppCtx) -> Value {
        let out = probe(what, ctx);
        serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("{what} did not return JSON ({e}): {out}"))
    }

    #[test]
    fn model_reports_cells_values_formulas_and_styles() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "5");
        seed(&ctx, 1, 0, "=A1*2");
        ctx.apply_op(&SheetOp::SetStyle {
            range: wo_sheet::model::Range2d::new(0, 0, 0, 0),
            style: wo_sheet::model::CellStyle {
                bold: Some(true),
                ..Default::default()
            },
        })
        .expect("style applies");
        let m = read("model", &ctx);
        let a1 = &m["sheets"][0]["cells"]["A1"];
        assert_eq!(a1["raw"], "5", "model carries the raw");
        assert_eq!(a1["value"], "5", "model carries the evaluated value");
        assert_eq!(a1["style"]["bold"], true, "model carries the style");
        let a2 = &m["sheets"][0]["cells"]["A2"];
        assert_eq!(a2["value"], "=A1*2", "display shows the formula text (no recalc pass)");
        assert_eq!(a2["eval"], "10", "the engine's evaluation of the formula");
        assert_eq!(a2["formula"], "=A1*2", "the formula source is reported");
        assert_eq!(m["sheets"][0]["name"], "Sheet1");
        assert_eq!(m["active_sheet"], 0);
    }

    #[test]
    fn model_is_read_only() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "keep");
        let before = read("model", &ctx).to_string();
        for arm in ["model", "sheet", "sheets", "selected", "layout", "render", "charts"] {
            let _ = probe(arm, &ctx);
        }
        let _ = probe("cell:A1", &ctx);
        assert_eq!(read("model", &ctx).to_string(), before, "no probe arm may mutate");
    }

    #[test]
    fn sheet_reports_structure_not_cells() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "5");
        ctx.apply_op(&SheetOp::Merge(wo_sheet::model::MergeRange::new(0, 0, 1, 1)))
            .expect("merge applies");
        let s = read("sheet", &ctx);
        assert_eq!(s["merges"], json!(["A1:B2"]), "the merge is reported");
        assert!(s.get("cells").is_none(), "the sheet arm carries structure, not the cell map");
        assert_eq!(s["name"], "Sheet1");
    }

    #[test]
    fn sheets_lists_every_sheet_and_marks_the_active_one() {
        let ctx = ctx();
        ok_setup("sheet 1", &ctx); // no-op switch to sheet 1
        ok_setup("sheet Sheet1", &ctx);
        let sheets = read("sheets", &ctx);
        assert_eq!(sheets.as_array().map(Vec::len), Some(1));
        assert_eq!(sheets[0]["active"], true);
    }

    #[test]
    fn selected_reports_the_active_cell_and_the_anchored_range() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "1");
        seed(&ctx, 0, 1, "2");
        let single = read("selected", &ctx);
        assert_eq!(single["active"], "A1");
        assert_eq!(single["anchored"], false);
        ok_setup("range A1:B2", &ctx);
        let ranged = read("selected", &ctx);
        assert_eq!(ranged["range"], "A1:B2");
        assert_eq!(ranged["anchored"], true);
        let cells = ranged["cells"].as_array().expect("cells array");
        assert_eq!(cells.len(), 2, "only the cells that exist are listed");
    }

    #[test]
    fn layout_reports_zoom_gridlines_and_page_pixels() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "x");
        ctx.set_sizes();
        let l = read("layout", &ctx);
        assert_eq!(l["zoom"], 100);
        assert_eq!(l["gridlines"], true);
        let pages = l["pages"].as_array().expect("pages");
        assert_eq!(pages.len(), 1);
        assert!(
            pages[0]["layout_px"][0].as_f64().unwrap_or(0.0) > 0.0,
            "the layout has a real width"
        );
        assert!(
            pages[0]["canvas_px"][0].as_u64().unwrap_or(0) > 0,
            "the canvas has a real width"
        );
    }

    #[test]
    fn render_reports_sparks_wrapped_undo_and_clipboard() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "3");
        seed(&ctx, 1, 0, "4");
        seed(&ctx, 2, 0, "5");
        // The active cell hosts the sparkline; a single-cell selection reads the used block.
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new("insertLineSparkline"), &ctx)
        {
            Some(Ok(_)) => {}
            other => panic!("sparkline should insert over the data block: {other:?}"),
        }
        let r = read("render", &ctx);
        assert_eq!(r["sparks"][0]["kind"], "Line");
        assert_eq!(r["sparks"][0]["at"], "A1");
        assert_eq!(r["undo_depth"], 3, "the seeds are undoable states (sparks are render state)");
        assert!(r["wrapped"].as_array().expect("wrapped").is_empty());
        assert!(r["clipboard"].is_null(), "no clipboard content yet");
    }

    #[test]
    fn charts_arm_reads_the_chart_kind_back_through_the_model() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "Sales");
        seed(&ctx, 1, 0, "2");
        seed(&ctx, 2, 0, "3");
        seed(&ctx, 0, 1, "Costs");
        seed(&ctx, 1, 1, "1");
        seed(&ctx, 2, 1, "5");
        // The empty arm answers honestly first.
        let empty = read("charts", &ctx);
        assert_eq!(empty["charts"].as_array().map(Vec::len), Some(0));
        assert!(
            empty["persistence"].as_str().unwrap_or_default().contains("deferred"),
            "the arm declares the save leg deferred"
        );
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new("insertColumnChart"), &ctx)
        {
            Some(Ok(_)) => {}
            other => panic!("insertColumnChart should work over the data block: {other:?}"),
        }
        let c = read("charts", &ctx);
        let ch = &c["charts"][0];
        assert_eq!(ch["chartKind"], "column", "the ChartKind reads back through wo-chart's serde");
        assert_eq!(ch["anchor"], "A1", "the chart is anchored at the active cell");
        assert_eq!(ch["source"], "A1:B3", "the source range is the used data block");
        assert_eq!(ch["series"], 2);
        assert_eq!(ch["points"], 4);
        assert_eq!(ch["series_names"], json!(["Sales", "Costs"]));
        assert!(ch["title"].as_str().unwrap_or_default().contains("Column chart"));
        // A second command at a DIFFERENT anchor (inside the data, so the used-block
        // read finds numbers) reads back its own kind; reset clears the session list.
        ctx.active.set((1, 0));
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new("insertScatterChart"), &ctx)
        {
            Some(Ok(_)) => {}
            other => panic!("insertScatterChart should work: {other:?}"),
        }
        let two = read("charts", &ctx);
        assert_eq!(two["charts"].as_array().map(Vec::len), Some(2));
        assert_eq!(two["charts"][1]["chartKind"], "scatter");
        assert_eq!(two["charts"][1]["anchor"], "A2");
        ok_setup("reset", &ctx);
        assert_eq!(read("charts", &ctx)["charts"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn charts_arm_reports_the_draw_order_z_selection_and_groups() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "Sales");
        seed(&ctx, 1, 0, "2");
        seed(&ctx, 2, 0, "3");
        let bus = crate::ops::build_bus().expect("bus builds");
        seed(&ctx, 5, 4, "7"); // E6 numbers itself: the anchor's used-block read needs a value
        for (name, at) in [
            ("insertColumnChart", (0u32, 0u32)),
            ("insertLineChart", (5u32, 4u32)),
        ] {
            ctx.active.set(at);
            match bus.exec(&Command::new(name), &ctx) {
                Some(Ok(_)) => {}
                other => panic!("{name} should work over the data block: {other:?}"),
            }
        }
        let c = read("charts", &ctx);
        assert_eq!(c["draw_order"], json!(["A1", "E6"]), "the list order IS the draw order");
        assert_eq!(c["charts"][0]["z"], 0, "z 0 = painted first (back)");
        assert_eq!(c["charts"][1]["z"], 1);
        assert_eq!(c["selected"], json!([]), "nothing selected yet");
        assert!(c["object_layer"].as_str().unwrap_or_default().contains("draw order"));
        // Arrange through the REAL bus: select via the setup arm, bring the back
        // chart forward, read the flipped order back.
        ok_setup("chart-sel A1", &ctx);
        assert_eq!(read("charts", &ctx)["selected"], json!(["A1"]));
        match bus.exec(&Command::new("bringForward"), &ctx) {
            Some(Ok(_)) => {}
            other => panic!("bringForward should move the selected chart: {other:?}"),
        }
        let moved = read("charts", &ctx);
        assert_eq!(moved["draw_order"], json!(["E6", "A1"]), "the z-move is observable");
        assert_eq!(moved["charts"][0]["anchor"], "E6", "the probe lists in draw order");
        assert_eq!(moved["charts"][0]["z"], 0);
        assert_eq!(moved["charts"][1]["z"], 1);
        assert_eq!(moved["charts"][1]["anchor"], "A1");
        // Group + read the group back; the group tag rides each member.
        ok_setup("chart-sel E6+A1", &ctx);
        match bus.exec(&Command::new("groupObjects"), &ctx) {
            Some(Ok(_)) => {}
            other => panic!("groupObjects should group the selection: {other:?}"),
        }
        let grouped = read("charts", &ctx);
        assert_eq!(grouped["groups"][0]["id"], "g1");
        assert_eq!(grouped["groups"][0]["members"], json!(["E6", "A1"]));
        assert_eq!(grouped["charts"][0]["group"], "g1", "the member carries its group");
        // Reset clears the whole object layer state (selection + groups too).
        ok_setup("reset", &ctx);
        let empty = read("charts", &ctx);
        assert_eq!(empty["draw_order"], json!([]));
        assert_eq!(empty["groups"], json!([]));
        assert_eq!(empty["selected"], json!([]));
    }

    #[test]
    fn chart_sel_setup_resolves_anchors_on_the_active_sheet_and_refuses_honestly() {
        let ctx = ctx();
        seed(&ctx, 0, 0, "9");
        ctx.active.set((0, 0));
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new("insertColumnChart"), &ctx)
        {
            Some(Ok(_)) => {}
            other => panic!("insertColumnChart should work: {other:?}"),
        }
        // A chart-less anchor refuses with the reason (never a guess).
        let why = setup("chart-sel C3", &ctx);
        assert!(why.contains("no chart anchored at C3"), "{why}");
        // A bad ref refuses.
        let why = setup("chart-sel 3B", &ctx);
        assert!(why.contains("not an A1"), "{why}");
        // The real anchor selects; `none` clears.
        ok_setup("chart-sel A1", &ctx);
        assert_eq!(read("charts", &ctx)["selected"], json!(["A1"]));
        ok_setup("chart-sel none", &ctx);
        assert_eq!(read("charts", &ctx)["selected"], json!([]));
    }

    #[test]
    fn cell_arm_reads_one_cell_and_reports_empty_cells() {
        let ctx = ctx();
        seed(&ctx, 1, 1, "hello");
        let b2 = read("cell:B2", &ctx);
        assert_eq!(b2["ref"], "B2");
        assert_eq!(b2["value"], "hello");
        let c3 = read("cell:C3", &ctx);
        assert_eq!(c3["empty"], true, "an untouched cell says so");
        let bad = read("cell:3B", &ctx);
        assert!(bad["error"].is_string(), "a bad ref is an error, not a guess");
    }

    #[test]
    fn unknown_arm_is_an_error_not_a_guess() {
        let ctx = ctx();
        let out = probe("nonsense", &ctx);
        let v: Value = serde_json::from_str(&out).expect("json");
        assert!(v["error"].as_str().unwrap_or_default().contains("unknown probe"));
    }

    fn ok_setup(request: &str, ctx: &AppCtx) -> String {
        let out = setup(request, ctx);
        assert!(out.starts_with("setup ok"), "{request:?} → {out}");
        out
    }

    #[test]
    fn setup_set_types_values_and_formulas_through_the_real_op_path() {
        let ctx = ctx();
        ok_setup("set A1 42", &ctx);
        ok_setup("set A2 =A1+8", &ctx);
        let a1 = read("cell:A1", &ctx);
        assert_eq!(a1["value"], "42");
        let a2 = read("cell:A2", &ctx);
        assert_eq!(a2["eval"], "50", "the typed formula evaluates through the engine");
        assert_eq!(a2["formula"], "=A1+8");
        assert_eq!(read("render", &ctx)["undo_depth"], 2, "setup lands in the undo history");
    }

    #[test]
    fn setup_range_anchors_the_selection_the_drag_would_leave() {
        let ctx = ctx();
        ok_setup("range B2:C3", &ctx);
        let s = read("selected", &ctx);
        assert_eq!(s["range"], "B2:C3");
        assert_eq!(s["active"], "B2", "the anchor is the active cell");
        ok_setup("range A1", &ctx);
        let single = read("selected", &ctx);
        assert_eq!(single["range"], "A1", "a single ref is a plain click, not an anchor");
        assert_eq!(single["anchored"], false);
        assert!(setup("range nope", &ctx).contains("not an A1"));
    }

    #[test]
    fn setup_sheet_switches_and_reset_clears_everything() {
        let ctx = ctx();
        ok_setup("set A1 1", &ctx);
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new("insertSheet"), &ctx)
        {
            Some(Ok(_)) => {}
            other => panic!("insertSheet should work: {other:?}"),
        }
        ok_setup("sheet 2", &ctx);
        assert_eq!(read("selected", &ctx)["sheet_index"], 1);
        ok_setup("sheet Sheet1", &ctx);
        assert_eq!(read("selected", &ctx)["sheet_index"], 0);
        ok_setup("reset", &ctx);
        let m = read("model", &ctx);
        assert_eq!(m["sheets"].as_array().map(Vec::len), Some(1), "reset reopens blank");
        assert!(m["sheets"][0]["cells"].as_object().expect("cells").is_empty());
        assert_eq!(read("selected", &ctx)["sheet_index"], 0);
    }

    #[test]
    fn setup_refuses_bad_verbs_and_refs_honestly() {
        let ctx = ctx();
        assert!(setup("explode", &ctx).contains("unknown verb"));
        assert!(setup("set", &ctx).contains("needs a cell ref"));
        assert!(setup("set 3B x", &ctx).contains("not an A1"));
        assert!(setup("sheet 9", &ctx).contains("no sheet"));
    }
}


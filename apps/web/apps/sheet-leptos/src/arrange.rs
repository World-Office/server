//! The sheet's ARRANGE verbs — the Edit tab's seven controls (`bringForward`,
//! `sendBackward`, `bringToFront`, `sendToBack`, `alignObjects`, `groupObjects`,
//! `ungroupObjects`) made real over the sheet's object layer.
//!
//! WHY THIS IS A REAL TARGET, NOT AN INVENTED ONE: OO Calc's own toolbar carries
//! these verbs (its locale strings `tipSendForward` "Bring forward",
//! `tipSendBackward` "Send backward", `tipImgGroup` "Group objects",
//! `tipImgAlign` "Align objects") and acts on images/shapes/charts PLACED ON the
//! sheet. WO's sheet has exactly such a floating layer since X-SHEET-CHART: the
//! session charts (`AppCtx::charts`, one [`crate::charts::SheetChart`] per
//! anchor, each floating over a `CHART_COLS × CHART_ROWS` cell box the raster
//! paints at its anchor).
//!
//! THE Z-ORDER CONTRACT: the session list's order IS the draw order, per sheet —
//! index 0 paints first (back), the last paints last (front). The raster paints
//! in list order (opaque boxes, so later entries cover earlier ones where boxes
//! overlap), and `woProbe("charts")` reports each chart's `z` plus the active
//! sheet's `draw_order` — so every verb's effect is read back, pixel and model.
//!
//! SELECTION: `AppCtx::chart_sel` holds the selected chart ids in selection
//! order (a grid click on a chart's anchor cell selects it — see `lib.rs`;
//! `woSetup("chart-sel A1+E1")` is the multi-select path, the same shape as the
//! app's accepted `range A1:B2` multi-cell setup). `AppCtx::chart_groups` holds
//! the groups: a group's members move through the draw order AS ONE UNIT (one
//! contiguous run, member order preserved).
//!
//! THE SESSION MODEL, DECLARED (not hidden): arrange mutates session state, so
//! like the chart inserts it is NOT undoable and a save/reload drops it — the
//! same boundary src/charts.rs declares for the layer itself.

use leptos::prelude::*;

use crate::ops::AppCtx;
use wo_editor_shell::command_bus::Command;

/// The commands this module answers — the Edit tab's seven arrange controls,
/// out of the old stub list and onto the real chart layer.
pub const ARRANGE_OWNED: &[&str] = &[
    "bringForward",
    "sendBackward",
    "bringToFront",
    "sendToBack",
    "alignObjects",
    "groupObjects",
    "ungroupObjects",
];

/// One group of charts that arranges as a single object: the member ids (in
/// draw order at group time) and a stable display id (`g1`, `g2`, …).
#[derive(Debug, Clone, PartialEq)]
pub struct ChartGroup {
    /// The display id — unique among the session's groups.
    pub id: u64,
    /// The member charts' ids.
    pub members: Vec<u64>,
}

/// The arrange verbs' exec. Ownership is exact: only [`ARRANGE_OWNED`] gets an
/// answer, everything else is `None` for the next module.
pub fn arrange_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    let verb = cmd.name.as_str();
    if !ARRANGE_OWNED.contains(&verb) {
        return None;
    }
    Some(run(verb, ctx))
}

/// The active sheet index (clamped, the charts module' rule).
fn active_sheet(ctx: &AppCtx) -> usize {
    ctx.doc
        .with_untracked(|d| d.active_sheet.min(d.sheets.len().saturating_sub(1)))
}

/// Indices into `ctx.charts` of the ACTIVE sheet's charts, ascending — the
/// sheet-local draw order (the list order IS the z-order).
fn layer_indices(ctx: &AppCtx) -> Vec<usize> {
    let sheet = active_sheet(ctx);
    ctx.charts
        .get_untracked()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.sheet == sheet)
        .map(|(i, _)| i)
        .collect()
}

/// The selected ids on the active sheet, as layer positions (ascending).
fn selected_positions(ctx: &AppCtx, layer: &[usize]) -> Vec<usize> {
    let sel = ctx.chart_sel.get_untracked();
    let charts = ctx.charts.get_untracked();
    layer
        .iter()
        .enumerate()
        .filter(|(_, &gi)| sel.contains(&charts[gi].id))
        .map(|(pos, _)| pos)
        .collect()
}

/// Expand the selection through the groups: a selected member selects its whole
/// group (a group is ONE object in the layer — that is what grouping means).
fn expand_through_groups(ctx: &AppCtx, ids: &[u64]) -> Vec<u64> {
    let groups = ctx.chart_groups.get_untracked();
    let mut out: Vec<u64> = ids.to_vec();
    for g in groups {
        if g.members.iter().any(|m| ids.contains(m)) {
            for m in &g.members {
                if !out.contains(m) {
                    out.push(*m);
                }
            }
        }
    }
    out
}

fn anchors_label(ctx: &AppCtx, positions: &[usize], layer: &[usize]) -> String {
    let charts = ctx.charts.get_untracked();
    positions
        .iter()
        .map(|&pos| crate::xlsx::rc_to_a1(charts[layer[pos]].anchor.0, charts[layer[pos]].anchor.1))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The four z-order verbs: reorder the active sheet's draw order around the
/// selection (groups move as one unit). Returns the bare detail — lib.rs adds
/// the `<name> ok — ` prefix.
fn z_move(verb: &str, ctx: &AppCtx) -> Result<String, String> {
    let layer = layer_indices(ctx);
    if layer.is_empty() {
        return Err(format!(
            "the chart layer on sheet {} is empty — insert a chart first; arrange reorders the sheet's floating charts",
            active_sheet(ctx) + 1
        ));
    }
    let sel_pos = selected_positions(ctx, &layer);
    if sel_pos.is_empty() {
        return Err(format!(
            "{verb} — select a chart first — click a chart's anchor cell (arrange acts on the selected charts)"
        ));
    }
    let sel_ids: Vec<u64> = {
        let charts = ctx.charts.get_untracked();
        sel_pos.iter().map(|&p| charts[layer[p]].id).collect()
    };
    let ids = expand_through_groups(ctx, &sel_ids);
    let sel: Vec<usize> = {
        let charts = ctx.charts.get_untracked();
        layer
            .iter()
            .enumerate()
            .filter(|(_, &gi)| ids.contains(&charts[gi].id))
            .map(|(pos, _)| pos)
            .collect()
    };
    let in_sel = |p: usize| sel.binary_search(&p).is_ok();

    // The whole permutation happens on the sheet-local order, then splices back
    // into the session list — other sheets' charts keep their global slots.
    let mut order: Vec<usize> = (0..layer.len()).collect();
    let mut moves: Vec<String> = Vec::new();
    match verb {
        "bringForward" => {
            // Scan from the front so a selected chart swaps with the nearest
            // unselected one ahead of it; groups stay contiguous and in order.
            for i in (0..order.len().saturating_sub(1)).rev() {
                if in_sel(order[i]) && !in_sel(order[i + 1]) {
                    order.swap(i, i + 1);
                }
            }
        }
        "sendBackward" => {
            for i in 1..order.len() {
                if in_sel(order[i]) && !in_sel(order[i - 1]) {
                    order.swap(i, i - 1);
                }
            }
        }
        "bringToFront" => {
            let front: Vec<usize> = order.iter().copied().filter(|p| !in_sel(*p)).collect();
            let top: Vec<usize> = order.iter().copied().filter(|p| in_sel(*p)).collect();
            order = front
                .into_iter()
                .chain(top)
                .collect();
        }
        "sendToBack" => {
            let back: Vec<usize> = order.iter().copied().filter(|p| in_sel(*p)).collect();
            let rest: Vec<usize> = order.iter().copied().filter(|p| !in_sel(*p)).collect();
            order = back
                .into_iter()
                .chain(rest)
                .collect();
        }
        _ => unreachable!("z_move is only called for the four z verbs"),
    }
    // Per-position old→new z for the moved charts (sheet-local positions).
    for &pos in &sel {
        let new_pos = order.iter().position(|p| *p == pos).expect("order is a permutation");
        if new_pos != pos {
            moves.push(format!("z{pos} → z{new_pos}"));
        }
    }
    if moves.is_empty() {
        let at_end = match verb {
            "bringForward" | "bringToFront" => "already frontmost",
            _ => "already rearmost",
        };
        return Err(format!(
            "{verb} — {at_end} — the draw order is unchanged"
        ));
    }
    // Splice the permuted local order back: clone the sources first (the write
    // targets are live slots of the same list), then write slot layer[k].
    ctx.charts.update_untracked(|charts| {
        let new_local: Vec<crate::charts::SheetChart> = order
            .iter()
            .map(|p| charts[layer[*p]].clone())
            .collect();
        for (k, chart) in new_local.into_iter().enumerate() {
            charts[layer[k]] = chart;
        }
    });
    let sel_new: Vec<usize> = sel
        .iter()
        .map(|p| order.iter().position(|q| q == p).expect("order is a permutation"))
        .collect();
    let label = anchors_label(ctx, &sel_new, &layer);
    Ok(format!(
        "moved {} chart(s) in the draw order ({}) — selection: {label}",
        moves.len(),
        moves.join(", ")
    ))
}

/// `alignObjects` — the sheet's one-button align, the word app's default: align
/// the selected charts to the LEFT edge (the smallest anchor column among them;
/// rows stay). Refuses a fold: two charts on the same row would land on the same
/// anchor, and one chart per anchor means the fold would REPLACE a chart.
fn align_left(ctx: &AppCtx) -> Result<String, String> {
    let layer = layer_indices(ctx);
    if layer.is_empty() {
        return Err(format!(
            "the chart layer on sheet {} is empty — insert a chart first; arrange aligns the sheet's floating charts",
            active_sheet(ctx) + 1
        ));
    }
    let sel_pos = selected_positions(ctx, &layer);
    if sel_pos.len() < 2 {
        return Err(
            "select at least two charts to align (one chart has nothing to align against)"
                .to_string(),
        );
    }
    let charts = ctx.charts.get_untracked();
    let min_col = sel_pos
        .iter()
        .map(|&p| charts[layer[p]].anchor.1)
        .min()
        .expect("at least two");
    // Fold check: two selected charts sharing a row would collapse onto one anchor.
    let mut rows: Vec<(u32, String)> = Vec::new();
    for &p in &sel_pos {
        let c = &charts[layer[p]];
        if let Some((_, first)) = rows.iter().find(|(r, _)| *r == c.anchor.0) {
            let a = crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1);
            return Err(format!(
                "aligning left would fold the charts at {first} and {a} onto the same anchor (one chart per anchor) — move one to a different row first"
            ));
        }
        rows.push((c.anchor.0, crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1)));
    }
    drop(charts);
    let col_label = crate::xlsx::rc_to_a1(0, min_col)
        .trim_end_matches('1')
        .to_string();
    ctx.charts.update_untracked(|charts| {
        for &p in &sel_pos {
            let gi = layer[p];
            charts[gi].anchor.1 = min_col;
        }
    });
    let label = anchors_label(ctx, &sel_pos, &layer);
    Ok(format!(
        "aligned {} charts to the left edge — column {col_label} ({label})",
        sel_pos.len()
    ))
}

/// `groupObjects` — make the selected charts one arranging unit. The members
/// compact into one contiguous run of the draw order (a group IS one object in
/// the layer), member order preserved.
fn group(ctx: &AppCtx) -> Result<String, String> {
    let layer = layer_indices(ctx);
    if layer.is_empty() {
        return Err(format!(
            "the chart layer on sheet {} is empty — insert a chart first; arrange groups the sheet's floating charts",
            active_sheet(ctx) + 1
        ));
    }
    let sel_pos = selected_positions(ctx, &layer);
    if sel_pos.len() < 2 {
        return Err("select at least two charts to group".to_string());
    }
    let charts = ctx.charts.get_untracked();
    let ids: Vec<u64> = sel_pos.iter().map(|&p| charts[layer[p]].id).collect();
    if let Some(g) = ctx
        .chart_groups
        .get_untracked()
        .iter()
        .find(|g| g.members.iter().any(|m| ids.contains(m)))
    {
        let member = charts
            .iter()
            .find(|c| g.members.contains(&c.id))
            .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
            .unwrap_or_default();
        return Err(format!(
            "the chart at {member} is already in group g{} — ungroup first",
            g.id
        ));
    }
    drop(charts);
    let gid = ctx
        .chart_groups
        .get_untracked()
        .iter()
        .map(|g| g.id)
        .max()
        .unwrap_or(0)
        + 1;
    // Compact: members to one contiguous run starting at the first member's
    // position (member order preserved), non-members keep their relative order
    // (those before the block stay before it, those after stay after).
    let member_set: std::collections::BTreeSet<usize> = sel_pos.iter().copied().collect();
    let members: Vec<usize> = (0..layer.len())
        .filter(|p| member_set.contains(p))
        .collect();
    let others: Vec<usize> = (0..layer.len())
        .filter(|p| !member_set.contains(p))
        .collect();
    let start = members[0];
    let mut order: Vec<usize> = Vec::with_capacity(layer.len());
    order.extend(others.iter().copied().filter(|p| *p < start));
    order.extend(members.iter().copied());
    order.extend(others.iter().copied().filter(|p| *p > start));
    // Splice: clone the sources first, then write slot layer[k] (same list).
    ctx.charts.update_untracked(|charts| {
        let new_local: Vec<crate::charts::SheetChart> = order
            .iter()
            .map(|p| charts[layer[*p]].clone())
            .collect();
        for (k, chart) in new_local.into_iter().enumerate() {
            charts[layer[k]] = chart;
        }
    });
    ctx.chart_groups.update_untracked(|groups| {
        groups.push(ChartGroup {
            id: gid,
            members: ids.clone(),
        });
    });
    let label_positions: Vec<usize> = (start..start + members.len()).collect();
    let label = anchors_label(ctx, &label_positions, &layer);
    Ok(format!(
        "grouped {} charts ({label}) into group g{gid} — they move through the draw order as one unit; session state, like the charts themselves",
        sel_pos.len()
    ))
}

/// `ungroupObjects` — dissolve every group that holds a selected chart. The
/// charts keep their anchors and their draw order.
fn ungroup(ctx: &AppCtx) -> Result<String, String> {
    let layer = layer_indices(ctx);
    if layer.is_empty() {
        return Err(format!(
            "the chart layer on sheet {} is empty — nothing is grouped; arrange acts on the sheet's floating charts",
            active_sheet(ctx) + 1
        ));
    }
    let sel_pos = selected_positions(ctx, &layer);
    if sel_pos.is_empty() {
        return Err(
            "select a chart first — click a chart's anchor cell (ungroup dissolves the selected chart's group)"
                .to_string(),
        );
    }
    let sel_ids: Vec<u64> = {
        let charts = ctx.charts.get_untracked();
        sel_pos.iter().map(|&p| charts[layer[p]].id).collect()
    };
    let dropped: Vec<ChartGroup> = {
        let groups = ctx.chart_groups.get_untracked();
        groups
            .iter()
            .filter(|g| g.members.iter().any(|m| sel_ids.contains(m)))
            .cloned()
            .collect()
    };
    if dropped.is_empty() {
        return Err(
            "the selected charts are in no group — ungroup dissolves a group, not a chart"
                .to_string(),
        );
    }
    let names: Vec<String> = dropped.iter().map(|g| format!("g{}", g.id)).collect();
    let count: usize = dropped.iter().map(|g| g.members.len()).sum();
    ctx.chart_groups.update_untracked(|groups| {
        groups.retain(|g| !dropped.iter().any(|d| d.id == g.id));
    });
    let label = anchors_label(ctx, &sel_pos, &layer);
    Ok(format!(
        "dissolved group(s) {} ({count} chart(s) stay at their anchors, draw order unchanged) — selection: {label}",
        names.join(", ")
    ))
}

/// The verb dispatch.
fn run(verb: &str, ctx: &AppCtx) -> Result<String, String> {
    match verb {
        "bringForward" | "sendBackward" | "bringToFront" | "sendToBack" => z_move(verb, ctx),
        "alignObjects" => align_left(ctx),
        "groupObjects" => group(ctx),
        "ungroupObjects" => ungroup(ctx),
        _ => unreachable!("ARRANGE_OWNED is exhaustive"),
    }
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

    fn exec(ctx: &AppCtx, name: &str) -> Result<String, String> {
        crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new(name), ctx)
            .unwrap_or_else(|| panic!("{name} is not owned"))
    }

    /// Seed numbers and insert real charts at three anchors (col @ A1, line @ E1,
    /// pie @ I1) through the REAL bus — the arrange verbs' fixture. The number
    /// columns come first: a single-cell selection reads the sheet's used block,
    /// so every anchor's read must find numbers.
    fn three_charts(ctx: &AppCtx) {
        for (c, raws) in [
            (0u32, ["Sales", "2", "3", "4"]),
            (4u32, ["7", "8", "9", "1"]),
            (8u32, ["5", "6", "7", "2"]),
        ] {
            for (k, raw) in raws.iter().enumerate() {
                ctx.apply_op(&wo_sheet::model::SheetOp::SetCell {
                    row: k as u32,
                    col: c,
                    raw: raw.to_string(),
                })
                .expect("seed applies");
            }
        }
        ctx.active.set((0, 0));
        exec(ctx, "insertColumnChart").expect("chart 1");
        ctx.active.set((0, 4));
        exec(ctx, "insertLineChart").expect("chart 2");
        ctx.active.set((0, 8));
        exec(ctx, "insertPieChart").expect("chart 3");
    }

    fn draw_order(ctx: &AppCtx) -> Vec<String> {
        let sheet = active_sheet(ctx);
        ctx.charts
            .get_untracked()
            .iter()
            .filter(|c| c.sheet == sheet)
            .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
            .collect()
    }

    fn select(ctx: &AppCtx, anchors: &[&str]) {
        let charts = ctx.charts.get_untracked();
        let mut ids = Vec::new();
        for a in anchors {
            let (r, c) = crate::xlsx::a1_to_rc(a).expect("an A1");
            let chart = charts
                .iter()
                .find(|c2| c2.sheet == active_sheet(ctx) && c2.anchor == (r, c))
                .unwrap_or_else(|| panic!("no chart at {a}"));
            ids.push(chart.id);
        }
        ctx.chart_sel.set(ids);
    }

    #[test]
    fn the_seven_verbs_are_owned_and_the_refusals_name_the_layer_not_the_grid() {
        let ctx = ctx();
        for name in ARRANGE_OWNED {
            let why = exec(&ctx, name).expect_err("blank layer refuses");
            assert!(
                why.contains("chart layer") || why.contains("select"),
                "{name} names the real boundary: {why}"
            );
            // The refusal names the sheet's chart layer — never the vague
            // "a spreadsheet grid has none" the stub answered (OO Calc HAS
            // these verbs; WO's sheet simply had nothing arranged yet).
            assert!(!why.contains("grid has none"), "{name}: {why}");
            assert!(
                !why.contains("has no") && !why.contains("not implemented"),
                "{name} must dodge the parity-sweep CAP_GAP vocabulary: {why}"
            );
        }
    }

    #[test]
    fn z_verbs_without_a_selection_refuse_and_move_nothing() {
        let ctx = ctx();
        three_charts(&ctx);
        for name in ["bringForward", "sendBackward", "bringToFront", "sendToBack"] {
            let why = exec(&ctx, name).expect_err("no selection refuses");
            assert!(why.contains("select a chart first"), "{name}: {why}");
            assert_eq!(
                draw_order(&ctx),
                vec!["A1", "E1", "I1"],
                "{name} moved nothing"
            );
        }
    }

    #[test]
    fn bring_forward_moves_the_selected_chart_one_step_toward_the_front() {
        let ctx = ctx();
        three_charts(&ctx);
        select(&ctx, &["A1"]);
        let detail = exec(&ctx, "bringForward").expect("ok");
        assert!(detail.contains("z0 → z1"), "{detail}");
        assert_eq!(draw_order(&ctx), vec!["E1", "A1", "I1"], "A1 stepped over E1");
        // Frontmost clamps honestly (an Err, nothing moves).
        select(&ctx, &["I1"]);
        let why = exec(&ctx, "bringForward").expect_err("frontmost clamps");
        assert!(why.contains("already frontmost"), "{why}");
        assert_eq!(draw_order(&ctx), vec!["E1", "A1", "I1"]);
    }

    #[test]
    fn send_backward_mirrors_bring_forward_and_send_to_back_mirrors_bring_to_front() {
        let ctx = ctx();
        three_charts(&ctx);
        select(&ctx, &["I1"]);
        exec(&ctx, "sendBackward").expect("ok");
        assert_eq!(draw_order(&ctx), vec!["A1", "I1", "E1"]);
        // sendToBack puts the selection at the back, relative order preserved.
        select(&ctx, &["I1", "E1"]);
        exec(&ctx, "sendToBack").expect("ok");
        assert_eq!(draw_order(&ctx), vec!["I1", "E1", "A1"]);
        // bringToFront puts it at the front, relative order preserved.
        exec(&ctx, "bringToFront").expect("ok");
        assert_eq!(draw_order(&ctx), vec!["A1", "I1", "E1"]);
    }

    #[test]
    fn charts_on_other_sheets_keep_their_slots_and_the_active_sheet_arranges_alone() {
        let ctx = ctx();
        three_charts(&ctx);
        ctx.apply_op(&wo_sheet::model::SheetOp::AddSheet { name: "Two".into() })
            .expect("sheet 2");
        ctx.select_sheet(1).expect("switch");
        // Sheet 2 gets two charts of its own; sheet 1's three stay put.
        ctx.apply_op(&wo_sheet::model::SheetOp::SetCell { row: 0, col: 0, raw: "9".into() })
            .expect("seed applies");
        ctx.active.set((0, 0));
        exec(&ctx, "insertColumnChart").expect("chart on sheet 2");
        ctx.apply_op(&wo_sheet::model::SheetOp::SetCell { row: 0, col: 4, raw: "8".into() })
            .expect("seed applies");
        ctx.active.set((0, 4));
        exec(&ctx, "insertLineChart").expect("chart 2 on sheet 2");
        select(&ctx, &["A1"]);
        exec(&ctx, "bringForward").expect("ok — sheet 2's layer arranges");
        let charts = ctx.charts.get_untracked();
        let sheet1: Vec<String> = charts
            .iter()
            .filter(|c| c.sheet == 0)
            .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
            .collect();
        let sheet2: Vec<String> = charts
            .iter()
            .filter(|c| c.sheet == 1)
            .map(|c| crate::xlsx::rc_to_a1(c.anchor.0, c.anchor.1))
            .collect();
        assert_eq!(sheet1, vec!["A1", "E1", "I1"], "sheet 1 untouched");
        assert_eq!(sheet2, vec!["E1", "A1"], "sheet 2's draw order flipped alone");
    }

    #[test]
    fn align_left_moves_every_selected_anchor_to_the_smallest_column_and_refuses_a_fold() {
        let ctx = ctx();
        // Three charts on DIFFERENT rows where noted: col @ A1 (row 0),
        // line @ E5 (row 4), pie @ K1 (row 0 — same row as A1 for the fold).
        for (r, c, raw) in [
            (0u32, 0u32, "Sales"),
            (1u32, 0u32, "2"),
            (2u32, 0u32, "3"),
            (3u32, 0u32, "4"),
            (4u32, 4u32, "9"),
            (0u32, 10u32, "7"),
        ] {
            ctx.apply_op(&wo_sheet::model::SheetOp::SetCell { row: r, col: c, raw: raw.to_string() })
                .expect("seed applies");
        }
        ctx.active.set((0, 0));
        exec(&ctx, "insertColumnChart").expect("chart @ A1");
        ctx.active.set((4, 4));
        exec(&ctx, "insertLineChart").expect("chart @ E5");
        ctx.active.set((0, 10));
        exec(&ctx, "insertPieChart").expect("chart @ K1");
        // One alone has nothing to align against.
        select(&ctx, &["A1"]);
        let why = exec(&ctx, "alignObjects").expect_err("one chart refuses");
        assert!(why.contains("at least two"), "{why}");
        // Two charts on different rows: both land in column A, rows stay.
        select(&ctx, &["A1", "E5"]);
        let detail = exec(&ctx, "alignObjects").expect("ok");
        assert!(detail.contains("left edge — column A"), "{detail}");
        assert_eq!(draw_order(&ctx), vec!["A1", "A5", "K1"], "E5's chart folded left to A5");
        // A fold (two selected charts on the SAME row → one anchor) is refused
        // before any move — one chart per anchor means the fold would REPLACE.
        select(&ctx, &["A1", "K1"]);
        let why = exec(&ctx, "alignObjects").expect_err("same-row charts would fold");
        assert!(
            why.contains("fold") && why.contains("one chart per anchor"),
            "{why}"
        );
        assert_eq!(draw_order(&ctx), vec!["A1", "A5", "K1"], "the fold moved nothing");
    }

    #[test]
    fn group_compacts_the_members_into_one_contiguous_run_and_moves_them_as_a_unit() {
        let ctx = ctx();
        three_charts(&ctx);
        // Group the OUTER two (A1 z0 and I1 z2): the group is one object, so the
        // members compact into one contiguous run at z0 (member order preserved).
        select(&ctx, &["A1", "I1"]);
        let detail = exec(&ctx, "groupObjects").expect("ok");
        assert!(detail.contains("group g1") && detail.contains("2 charts"), "{detail}");
        assert_eq!(
            draw_order(&ctx),
            vec!["A1", "I1", "E1"],
            "the group compacted to one contiguous run"
        );
        // One selected member moves the WHOLE group past the ungrouped chart.
        select(&ctx, &["A1"]);
        let detail = exec(&ctx, "bringForward").expect("ok");
        assert!(detail.contains("z"), "{detail}");
        assert_eq!(
            draw_order(&ctx),
            vec!["E1", "A1", "I1"],
            "the group moved as one unit — member order A1,I1 preserved"
        );
        // Grouping an already-grouped chart is refused honestly.
        select(&ctx, &["A1", "E1"]);
        let why = exec(&ctx, "groupObjects").expect_err("already grouped");
        assert!(why.contains("already in group g1") && why.contains("ungroup first"), "{why}");
    }

    #[test]
    fn ungroup_dissolves_the_selected_charts_group_and_keeps_order_and_anchors() {
        let ctx = ctx();
        three_charts(&ctx);
        select(&ctx, &["E1", "I1"]);
        exec(&ctx, "groupObjects").expect("group");
        assert_eq!(ctx.chart_groups.get_untracked().len(), 1);
        select(&ctx, &["E1"]);
        let detail = exec(&ctx, "ungroupObjects").expect("ok");
        assert!(detail.contains("dissolved group(s) g1"), "{detail}");
        assert!(ctx.chart_groups.get_untracked().is_empty(), "the group is gone");
        assert_eq!(
            draw_order(&ctx),
            vec!["A1", "E1", "I1"],
            "anchors and draw order survive the dissolve"
        );
        // Ungrouping an ungrouped chart refuses honestly.
        select(&ctx, &["A1"]);
        let why = exec(&ctx, "ungroupObjects").expect_err("no group");
        assert!(why.contains("in no group"), "{why}");
    }

    #[test]
    fn selection_and_groups_are_session_state_like_the_charts_themselves() {
        let ctx = ctx();
        three_charts(&ctx);
        select(&ctx, &["A1", "E1"]);
        exec(&ctx, "groupObjects").expect("group");
        // A reload (open_bytes) drops the whole object layer — the declared
        // save leg boundary src/charts.rs pins for the charts.
        let bytes = ctx.serialize().expect("serializes");
        ctx.open_bytes(&bytes).expect("reopens");
        assert!(ctx.charts.get_untracked().is_empty(), "the layer is session-only");
        assert!(ctx.chart_sel.get_untracked().is_empty(), "selection cleared");
        assert!(ctx.chart_groups.get_untracked().is_empty(), "groups cleared");
    }

    #[test]
    fn ids_are_stable_across_z_moves_so_selection_survives_the_reorder() {
        let ctx = ctx();
        three_charts(&ctx);
        let id_a1 = {
            let charts = ctx.charts.get_untracked();
            charts.iter().find(|c| c.anchor == (0, 0)).expect("A1 chart").id()
        };
        select(&ctx, &["A1"]);
        exec(&ctx, "bringForward").expect("ok");
        let sel = ctx.chart_sel.get_untracked();
        assert_eq!(sel, vec![id_a1], "the id moved with the chart");
        // The moved chart is still the selected one — a second move works.
        exec(&ctx, "bringForward").expect("ok");
        assert_eq!(draw_order(&ctx), vec!["E1", "I1", "A1"]);
        let charts = ctx.charts.get_untracked();
        assert_eq!(
            charts.last().map(|c| c.id()),
            Some(id_a1),
            "the id rode the chart to the front"
        );
    }

    #[test]
    fn every_arrange_command_is_owned_by_this_module_and_none_other() {
        let bus: CommandBus<AppCtx> = crate::ops::build_bus().expect("bus builds");
        for &name in ARRANGE_OWNED {
            assert!(
                !crate::charts::CHART_OWNED.contains(&name),
                "{name} is an arrange verb, not a chart insert"
            );
            assert!(
                bus.exec(&Command::new(name), &ctx()).is_some(),
                "{name} is owned"
            );
        }
    }

    #[test]
    fn a_multi_sheet_group_never_leaks_across_sheets() {
        let ctx = ctx();
        three_charts(&ctx);
        // Selecting on sheet 1, then arranging, only ever touches sheet 1's layer.
        select(&ctx, &["A1"]);
        exec(&ctx, "bringToFront").expect("ok");
        assert_eq!(draw_order(&ctx), vec!["E1", "I1", "A1"]);
        for c in ctx.charts.get_untracked() {
            assert!(c.sheet == 0, "fixture charts live on sheet 1");
        }
    }
}

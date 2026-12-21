//! Charts — engine ops of the chart family (`crate::ops`): the Chart Design controls' engine
//! side, acting on the document's chart through the typed model in `crate::ops::chart_model`
//! (`chart/mod.rs`, wired in by the `#[path]` alias — the crate root is pre-wired only for the
//! families).
//!
//! A chart is a DOCUMENT object (X-CHART-WIRE): `insert-chart` appends a
//! `wo_ooxml::model::DocxChart` to `DocxBody::charts` — the carrier the body carries through
//! every op's store and the layout receives, so the chart is laid out (a float at its EMU
//! extent, text wrapping around its rect), PAINTED (`canvas_bridge::rasterize_chart_png` via
//! `wo_chart::render`) and selectable (`lib.rs::select_chart_at`, the click gesture). The
//! document's current chart — the one every other op edits — is the LAST entry; the typed
//! [`ChartModel`] reads off it and writes back to it, so a refused op leaves the document as
//! it was:
//!
//! * `insert-chart [title]` — the chart itself: a default column chart (the `c:barChart` the
//!   ribbon inserts), titled with `title` (or "Chart"), appended to the document AND selected
//!   (Word selects a freshly inserted chart — the Chart Design tab is its contextual tab).
//! * `chart-type <type>` — the gallery: column / bar / line / pie / area / scatter / combo.
//! * `chart-elements <set>` — the element toggles: title, legend, axes, axis titles, data
//!   labels, error bars, trendline, up/down bars; `<set>` is `none`, `all`, or a list of
//!   element names (`title legend data-labels`), each optionally written `name=on|off`.
//! * `edit-chart-data <csv>` — replace the whole data table: the first CSV row heads the
//!   categories (its first cell, the "category" corner label, is ignored), every following row
//!   is `series name, value, value, …`, each with one value per category.
//! * `update-chart-data <csv>` — refresh the values in place: existing series keep their slot,
//!   new series are appended; the category row must match the chart's current categories.
//! * `chart-wrapping <mode>` — how text wraps around the chart: `square`, `tight` (the square
//!   wrap, Word's Tight), `top-and-bottom` or `none` (a floated chart the text pool narrows
//!   around, like a floated image).
//! * `chart-advanced-settings <key=value …>` — the extras panel: `axis-title`, `legend-position`
//!   (`right`/`top`/`bottom`/`left`), `show-percent` (`on`/`off`), `gap-width` (0–500 %).
//! * `chart-3d-rotation <x> <y> [z] [perspective]` — the 3-D view angles in degrees (the
//!   `c:rotX` / `c:rotY` / `c:rotZ` / `c:perspective` of the 3-D plot).
//! * `chart-width <emu|Npx>` / `chart-height <emu|Npx>` — the chart's extent; a plain number
//!   is EMU, `Npx` is pixels at 96 dpi (9525 EMU per px).
//!
//! Every op but `insert-chart` needs the document's chart — without one they answer the
//! honest "insert a chart first" (never the op name first). Parsing a document's existing
//! `<c:chart>` into the carrier is a follow-up (a loaded document starts with no chart).
use super::chart_model::{
    ChartAdvanced, ChartModel, ChartRotation, ChartSeries, ChartType, ChartWrapping,
};
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-chart",
    "chart-elements",
    "edit-chart-data",
    "update-chart-data",
    "chart-type",
    "chart-wrapping",
    "chart-advanced-settings",
    "chart-3d-rotation",
    "chart-width",
    "chart-height",
];

/// Nothing in this family is a stub — all ten ops act on the document's chart (the contract is
/// this file's own tests); `ops::mod`'s `stubs_answer_honestly` exempts the family.
pub const STUBS: &[&str] = &[];

/// EMU per CSS pixel at 96 dpi — the same scale as the model's layout (`emu/12700*4/3`).
const EMU_PER_PX: u32 = 9525;

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
/// Every op but `insert-chart` acts on the document's current chart — a missing chart is the
/// honest refusal, before any value is judged.
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if op == "insert-chart" {
        return insert_chart(value.trim(), ctx);
    }
    edit_current(ctx, op, value.trim())
}

/// Edit the document's current chart (the last `DocxBody::charts` entry): the typed model
/// reads off the carrier, the op mutates it, and only a SUCCESSFUL op writes it back — a
/// refused op leaves the document exactly as it was. The selection flag is view state (the
/// click gesture's), not the op's: it rides through untouched.
fn edit_current(ctx: &mut OpCtx, op: &str, value: &str) -> Result<(), String> {
    let carrier = ctx.body.charts.last_mut().ok_or_else(no_chart)?;
    let mut chart = ChartModel::from_docx(carrier);
    match op {
        "chart-type" => set_chart_type(value, &mut chart),
        "chart-elements" => set_chart_elements(value, &mut chart),
        "edit-chart-data" => edit_chart_data(value, &mut chart),
        "update-chart-data" => update_chart_data(value, &mut chart),
        "chart-wrapping" => set_chart_wrapping(value, &mut chart),
        "chart-advanced-settings" => set_chart_advanced(value, &mut chart),
        "chart-3d-rotation" => set_chart_rotation(value, &mut chart),
        "chart-width" => set_chart_width(value, &mut chart),
        "chart-height" => set_chart_height(value, &mut chart),
        _ => Err(format!("unknown op for the chart family: `{op}`")),
    }?;
    let selected = carrier.selected;
    *carrier = chart.to_docx();
    carrier.selected = selected;
    Ok(())
}

/// `insert-chart`: a fresh default chart (a new chart starts as Word's — a column plot with a
/// placeholder series), titled with `title` (optional), APPENDED to the document as its new
/// current chart and selected — the only selected chart (the others' selection clears, as
/// Word's does). `body` is the document: the chart is a real body object from here on.
fn insert_chart(title: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let mut chart = ChartModel::new();
    if !title.is_empty() {
        chart.title = title.to_string();
    }
    for other in &mut ctx.body.charts {
        other.selected = false;
    }
    let mut carrier = chart.to_docx();
    carrier.selected = true;
    ctx.body.charts.push(carrier);
    Ok(())
}

/// The honest refusal every non-insert op shares — never the op name first.
fn no_chart() -> String {
    "insert a chart first (insert-chart) — the document has no current chart".into()
}

/// `chart-type <type>`: the gallery — column, bar, line, pie, area, scatter or combo.
fn set_chart_type(name: &str, chart: &mut ChartModel) -> Result<(), String> {
    let ty = ChartType::parse(name).ok_or_else(|| {
        "name the chart type from the gallery: column, bar, line, pie, area, scatter or combo"
            .to_string()
    })?;
    chart.chart_type = ty;
    Ok(())
}

/// `chart-elements <set>`: the elements dropdown. `none` hides everything, `all` shows every
/// element, otherwise each token names an element (`axes axis-titles title data-labels
/// error-bars legend trendline up-down-bars` — the eight of
/// [`ChartElements::NAMES`](super::chart_model::ChartElements::NAMES), X-CHART2-WIRE), with an
/// optional `=on|off` suffix to set just that one — the ribbon's Chart Elements checklist
/// dispatches one `name=on` / `name=off` per entry.
fn set_chart_elements(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let tokens: Vec<&str> = value.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(format!(
            "which elements? ({}; `none` or `all` to set every one)",
            super::chart_model::ChartElements::NAMES.join(", ")
        ));
    }
    if tokens == ["none"] {
        chart.elements.set_all(false);
        return Ok(());
    }
    if tokens == ["all"] {
        chart.elements.set_all(true);
        return Ok(());
    }
    for token in tokens {
        let (name, on) = match token.split_once('=') {
            Some((n, "off")) => (n, false),
            Some((n, "on")) => (n, true),
            Some(_) => {
                return Err(format!(
                    "`{token}` is not an element state — write `name`, `name=on` or `name=off`"
                ))
            }
            None => (token, true),
        };
        if chart.elements.set(name, on).is_none() {
            return Err(format!(
                "no chart element named `{name}` (the elements are {})",
                super::chart_model::ChartElements::NAMES.join(", ")
            ));
        }
    }
    Ok(())
}

/// Parse `value` as a CSV data table: row 1 heads the categories (its first cell — the corner
/// header — is ignored), every later row is `name, v1, v2, …` with one value per category.
fn parse_data_table(value: &str) -> Result<(Vec<String>, Vec<ChartSeries>), String> {
    let mut rows: Vec<Vec<&str>> = Vec::new();
    for line in value.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cells: Vec<&str> = trimmed.split(',').map(|c| c.trim()).collect();
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    if rows.len() < 2 {
        return Err(
            "the chart needs a data table: a category row then a series row (name, value, value…)"
                .into(),
        );
    }
    let header = &rows[0];
    let categories: Vec<String> = header.iter().skip(1).map(|c| c.to_string()).collect();
    if categories.is_empty() {
        return Err("the data header names no categories (write ,Category1,Category2…)".into());
    }
    // A completely blank corner cell means the header really is a category row.
    if categories.iter().all(|c| c.is_empty()) {
        return Err("the data header names no categories (write ,Category1,Category2…)".into());
    }
    let mut series = Vec::with_capacity(rows.len() - 1);
    for row in rows.iter().skip(1) {
        let name = if row[0].is_empty() {
            format!("Series {}", series.len() + 1)
        } else {
            row[0].to_string()
        };
        let mut values = Vec::with_capacity(categories.len());
        for cell in row.iter().skip(1) {
            values.push(
                cell.parse::<f64>()
                    .map_err(|_| format!("`{cell}` is not a number in the data table"))?,
            );
        }
        series.push(ChartSeries { name, values });
    }
    Ok((categories, series))
}

/// `edit-chart-data <csv>`: replace the chart's whole data table (the "edit data in Excel"
/// flow's engine side). Every series must fill every category slot.
fn edit_chart_data(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let (categories, series) = parse_data_table(value)?;
    chart.replace_data(categories, series)
}

/// `update-chart-data <csv>`: refresh the values in place — existing series keep their slot
/// and get the new values, brand-new series are appended. The chart's categories must match
/// the table's (a changed axis belongs to `edit-chart-data`).
fn update_chart_data(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let (categories, series) = parse_data_table(value)?;
    if categories != chart.categories {
        return Err(format!(
            "the update's categories ({}: {}) don't match the chart's ({}) — edit-chart-data replaces the axis, update-chart-data only refreshes values",
            categories.len(),
            categories.join(", "),
            chart.categories.join(", ")
        ));
    }
    for s in series {
        chart.update_series(&s.name, s.values)?;
    }
    Ok(())
}

/// `chart-wrapping <mode>`: how the text wraps the chart — `square`, `tight` (the square wrap
/// to the float layout — Word's Tight; X-CHART2-WIRE), `top-and-bottom` or `none` (no wrap).
/// The mode is what the float layout keys the text pool on.
fn set_chart_wrapping(mode: &str, chart: &mut ChartModel) -> Result<(), String> {
    let wrapping = ChartWrapping::parse(mode).ok_or_else(|| {
        "name the wrap mode from the chart-wrapping list: inline, square, tight, top-and-bottom or none"
            .to_string()
    })?;
    chart.wrapping = wrapping;
    Ok(())
}

/// `chart-advanced-settings <key=value …>`: the extras panel — `axis-title`, `legend-position`
/// (`right`/`top`/`bottom`/`left`), `show-percent` (`on`/`off`) and `gap-width` (0–500 %).
fn set_chart_advanced(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let tokens: Vec<&str> = value.split_whitespace().collect();
    if tokens.is_empty() {
        return Err("which advanced setting? (axis-title=…, legend-position=…, show-percent=on|off, gap-width=0–500)".into());
    }
    let mut advanced = ChartAdvanced::default();
    for token in tokens {
        let (key, val) = token
            .split_once('=')
            .ok_or_else(|| format!("`{token}` is not a key=value setting"))?;
        match key.trim().to_ascii_lowercase().as_str() {
            "axis-title" => advanced.axis_title = val.trim().to_string(),
            "legend-position" => {
                let pos = val.trim().to_ascii_lowercase();
                if !["right", "top", "bottom", "left"].contains(&pos.as_str()) {
                    return Err(format!(
                        "legend-position is `{pos}` — choose right, top, bottom or left"
                    ));
                }
                advanced.legend_position = pos;
            }
            "show-percent" => {
                advanced.show_percent = match val.trim().to_ascii_lowercase().as_str() {
                    "on" | "true" | "yes" => true,
                    "off" | "false" | "no" => false,
                    other => return Err(format!("show-percent is `{other}` — say on or off")),
                };
            }
            "gap-width" => {
                let gap = val
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("gap-width is `{}` — a 0–500 percent", val.trim()))?;
                if gap > 500 {
                    return Err(format!("gap-width is {gap}% — the slider goes to 500"));
                }
                advanced.gap_width = gap;
            }
            other => {
                return Err(format!(
                    "no advanced setting named `{other}` (axis-title, legend-position, show-percent, gap-width)"
                ))
            }
        }
    }
    // Naming an axis title IS turning the axis-titles element on (Word: the title exists
    // because it was added) — the Chart Elements checklist reflects it; the text is kept by
    // the panel when the element is toggled off again (`wo_chart_of` decides what is shown).
    if !advanced.axis_title.is_empty() {
        chart.elements.axis_titles = true;
    }
    chart.advanced = advanced;
    Ok(())
}

/// `chart-3d-rotation <x> <y> [z] [perspective]`: the 3-D view, degrees. Two angles (rotX,
/// rotY) is the common 3-D chart case; a third and a perspective follow.
fn set_chart_rotation(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let nums: Vec<&str> = value.split([' ', ',']).collect();
    let nums: Vec<&str> = nums.into_iter().filter(|s| !s.is_empty()).collect();
    if nums.len() < 2 {
        return Err("give the 3-D view at least two angles: `rot-x rot-y [rot-z] [perspective]`, in degrees".into());
    }
    if nums.len() > 4 {
        return Err("the 3-D view takes at most four angles: rot-x rot-y rot-z perspective".into());
    }
    let parse = |s: &str| {
        s.parse::<i32>()
            .map_err(|_| format!("`{s}` is not a whole number of degrees"))
    };
    let rot_x = parse(nums[0])?;
    let rot_y = parse(nums[1])?;
    let rot_z = if nums.len() > 2 { parse(nums[2])? } else { 0 };
    let perspective = if nums.len() > 3 { parse(nums[3])? } else { 0 };
    if !(-180..=180).contains(&rot_x)
        || !(-180..=180).contains(&rot_y)
        || !(-180..=180).contains(&rot_z)
    {
        return Err("rotation angles are degrees between -180 and 180".into());
    }
    if !(0..=360).contains(&perspective) {
        return Err("the 3-D perspective is a degree between 0 and 360".into());
    }
    chart.rotation = ChartRotation {
        rot_x,
        rot_y,
        rot_z,
        perspective,
    };
    Ok(())
}

/// `chart-width <emu|Npx>`: the chart's width. A plain number is EMU; an `Npx` suffix is
/// pixels at 96 dpi (9525 EMU per px) — the ribbon's size spinners' unit.
fn set_chart_width(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let emu = parse_extent(value, "width")?;
    chart.width_emu = emu;
    Ok(())
}

/// `chart-height <emu|Npx>`: the chart's height (same units as [`set_chart_width`]).
fn set_chart_height(value: &str, chart: &mut ChartModel) -> Result<(), String> {
    let emu = parse_extent(value, "height")?;
    chart.height_emu = emu;
    Ok(())
}

/// The EMU an extent control's value means: a plain number is EMU, `Npx` is pixels.
fn parse_extent(value: &str, dim: &str) -> Result<u32, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(format!(
            "give the chart {dim} (EMU or pixels, e.g. 914400 or 300px)"
        ));
    }
    if let Some(px) = value.strip_suffix("px") {
        let n: f32 = px
            .trim()
            .parse()
            .map_err(|_| format!("`{value}` is not a pixel size"))?;
        if n <= 0.0 {
            return Err(format!("the chart {dim} must be more than 0"));
        }
        Ok((n * EMU_PER_PX as f32).round() as u32)
    } else {
        let n: u32 = value
            .parse()
            .map_err(|_| format!("`{value}` is not a size (a number of EMU, or Npx)"))?;
        if n == 0 {
            return Err(format!("the chart {dim} must be more than 0"));
        }
        Ok(n)
    }
}

/// Does the point `(x, y)` (page px) land on a chart? The click gesture's hit-test
/// ([`crate::layout::hit_test_chart`] — the layout's own placement rule, so a click can never
/// select a rect the page does not show). `None` = a miss.
pub(crate) fn chart_at(ctx: &OpCtx, x: f32, y: f32) -> Option<usize> {
    crate::layout::hit_test_chart(&ctx.body.charts, x, y)
}

/// Select the chart `index` (into `DocxBody::charts`) — the click gesture's engine side
/// (`lib.rs::select_chart_at`): the picked chart is the only selected one. `None` clears the
/// selection (a click on empty canvas / text, like Word's). Answers whether the selection
/// CHANGED, so the host re-lays out only when it must.
pub(crate) fn select_chart(ctx: &mut OpCtx, index: Option<usize>) -> bool {
    let mut changed = false;
    for (i, chart) in ctx.body.charts.iter_mut().enumerate() {
        let now = Some(i) == index;
        changed |= chart.selected != now;
        chart.selected = now;
    }
    changed
}

#[cfg(test)]
mod chart_tests {
    //! Unit tests of the chart family engine ops — on the DOCUMENT: the chart the ops edit is
    //! the `DocxBody::charts` entry `insert-chart` appends, read back as the typed model.

    use super::super::chart_model::ChartElements;
    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::{DocxBlock, DocxBody, DocxParagraph, DocxRun};

    /// Where the per-context handles start (above every real document handle).
    const HANDLE: u32 = 0x5C41_0000;

    /// A context whose body is two paragraphs (`first`, `second`) on a fresh unique handle and
    /// a fresh body — each test's chart lives in its own document.
    fn ctx() -> OpCtx<'static> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(HANDLE);
        let para = |text: &str| {
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
        };
        OpCtx {
            doc_handle: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            body: Box::leak(Box::new(DocxBody {
                blocks: vec![para("first"), para("second")],
                ..Default::default()
            })),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    /// The document's current chart (the last `charts` entry), as the typed model.
    fn chart(c: &OpCtx) -> ChartModel {
        ChartModel::from_docx(c.body.charts.last().expect("the document has a chart"))
    }

    /// Every non-insert op refuses honestly on a document with no chart — never the op name.
    #[test]
    fn the_ops_need_a_chart_and_refuse_honestly_without_one() {
        let mut c = ctx();
        for op in [
            "chart-type",
            "chart-elements",
            "edit-chart-data",
            "update-chart-data",
            "chart-wrapping",
            "chart-advanced-settings",
            "chart-3d-rotation",
            "chart-width",
            "chart-height",
        ] {
            let e = apply(op, "", &mut c).expect_err("no chart yet");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(e.starts_with("insert a chart first"), "{op}: {e}");
        }
    }

    /// insert-chart appends a default column chart to the DOCUMENT (`DocxBody::charts` — a real
    /// body object, not a side store), titled with the title, and selects it; a blank title
    /// keeps the default name. Re-inserting appends again: the new chart is the document's
    /// current one (the last entry) and the only selected one.
    #[test]
    fn insert_chart_builds_the_documents_default_chart() {
        let mut c = ctx();
        assert!(c.body.charts.is_empty(), "a fresh document has no chart");
        apply("insert-chart", "  Quarterly sales ", &mut c).expect("insert");
        assert_eq!(c.body.charts.len(), 1, "the chart is a body object");
        let inserted = chart(&c);
        assert_eq!(inserted.title, "Quarterly sales");
        assert_eq!(inserted.chart_type, ChartType::Column);
        assert_eq!(inserted.series[0].name, "Series 1");
        assert_eq!(
            inserted.categories,
            vec!["Category 1", "Category 2", "Category 3"]
        );
        assert!(inserted.is_well_formed());
        assert!(
            c.body.charts[0].selected,
            "a freshly inserted chart is selected"
        );
        // A blank title keeps the default name.
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        assert_eq!(chart(&c).title, "Chart");
        // Re-inserting appends: the new chart is the current, selected one.
        apply("insert-chart", "Forecast", &mut c).expect("re-insert");
        assert_eq!(chart(&c).title, "Forecast");
        assert_eq!(c.body.charts.len(), 2);
        assert!(!c.body.charts[0].selected && c.body.charts[1].selected);
        // The body's blocks are untouched — the chart is not a paragraph.
        assert_eq!(c.body.blocks.len(), 2);
    }

    /// Every edit lands on the document's carrier (what the layout paints) and a refused edit
    /// leaves it exactly as it was — the body is the only store.
    #[test]
    fn edits_land_on_the_body_carrier_and_a_refusal_changes_nothing() {
        let mut c = ctx();
        apply("insert-chart", "Sales", &mut c).expect("insert");
        apply("chart-type", "pie", &mut c).expect("pie");
        let carrier = &c.body.charts[0];
        assert_eq!(carrier.chart_type, "pie");
        assert!(carrier.selected, "an edit keeps the chart selected");
        let before = c.body.charts[0].clone();
        apply("chart-width", "oops", &mut c).expect_err("refused");
        assert_eq!(c.body.charts[0], before, "a refused op changes nothing");
    }

    /// The click gesture's engine side: the hit-test names the chart under the page point
    /// (`layout::hit_test_chart`, the placement the page painted) and `select_chart` makes it
    /// the only selected chart — a miss clears the selection. Both answer honestly when
    /// nothing changes.
    #[test]
    fn a_click_on_the_chart_selects_it_and_a_miss_clears() {
        let mut c = ctx();
        assert_eq!(chart_at(&c, 10.0, 10.0), None, "no chart, no hit");
        assert!(!select_chart(&mut c, None), "nothing to clear");
        apply("insert-chart", "", &mut c).expect("insert");
        assert!(c.body.charts[0].selected, "insert selects");
        let pl = crate::layout::default_page_layout();
        let (x, y, w, h) = crate::layout::chart_rect(&c.body.charts[0], &pl, pl.content_y);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        assert_eq!(chart_at(&c, cx, cy), Some(0), "the chart's centre hits");
        assert_eq!(chart_at(&c, 0.0, 0.0), None, "the page margin misses");
        // A click elsewhere clears the selection (Word's click on empty canvas).
        let miss = chart_at(&c, 0.0, 0.0);
        assert!(select_chart(&mut c, miss));
        assert!(!c.body.charts[0].selected);
        assert!(!select_chart(&mut c, None), "already clear — no change");
        // A click on the chart selects it again.
        let hit = chart_at(&c, cx, cy);
        assert!(select_chart(&mut c, hit));
        assert!(c.body.charts[0].selected);
    }

    /// chart-type switches the gallery entry and refuses names outside it.
    #[test]
    fn chart_type_switches_the_gallery_entry() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-type", "PIE", &mut c).expect("pie");
        assert_eq!(chart(&c).chart_type, ChartType::Pie);
        apply("chart-type", "line", &mut c).expect("line");
        assert_eq!(chart(&c).chart_type, ChartType::Line);
        let e = apply("chart-type", "doughnut", &mut c).expect_err("refused");
        assert!(e.contains("column, bar, line, pie"), "{e}");
        assert_eq!(chart(&c).chart_type, ChartType::Line);
    }

    /// chart-elements toggles the EIGHT elements (X-CHART2-WIRE): `none` and `all` set every
    /// one, a name turns that element on, `name=on|off` sets it, and unknown names are refused.
    #[test]
    fn chart_elements_toggles_every_element() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-elements", "title data-labels", &mut c).expect("add");
        let ch = chart(&c);
        assert!(ch.elements.title);
        assert!(ch.elements.data_labels);
        assert!(ch.elements.legend, "legend stays as it was");
        apply("chart-elements", "legend=off", &mut c).expect("remove");
        assert!(!chart(&c).elements.legend);
        apply("chart-elements", "all", &mut c).expect("all");
        assert_eq!(
            chart(&c).elements,
            ChartElements::all_on(),
            "every element on"
        );
        apply("chart-elements", "none", &mut c).expect("none");
        assert_eq!(
            chart(&c).elements,
            ChartElements::all_off(),
            "every element off"
        );
        let e = apply("chart-elements", "wobble", &mut c).expect_err("unknown name");
        assert!(e.contains("no chart element named `wobble`"), "{e}");
        let e = apply("chart-elements", "title=maybe", &mut c).expect_err("bad state");
        assert!(e.contains("`title=maybe`"), "{e}");
    }

    /// The four elements the Chart Elements checklist added (X-CHART2-WIRE) are engine state
    /// the op really sets — the checklist's `name=on` / `name=off` per entry lands on the
    /// document's chart, and the carrier carries it (the model is what the probe reads).
    #[test]
    fn chart_elements_sets_the_four_new_elements_by_name() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        for name in ["axis-titles", "error-bars", "trendline", "up-down-bars"] {
            assert!(
                !chart(&c).elements.field_value(name).unwrap(),
                "{name} starts off"
            );
            apply("chart-elements", &format!("{name}=on"), &mut c).expect("on");
            assert!(chart(&c).elements.field_value(name).unwrap(), "{name} on");
            apply("chart-elements", &format!("{name}=off"), &mut c).expect("off");
            assert!(
                !chart(&c).elements.field_value(name).unwrap(),
                "{name} off again"
            );
        }
        // A bare name turns the element on, like the checklist's `name` form.
        apply("chart-elements", "trendline error-bars", &mut c).expect("bare names");
        let ch = chart(&c);
        assert!(ch.elements.trendline && ch.elements.error_bars);
        // The element survives the op's write-back: it is on the carrier too.
        let carrier = c.body.charts.last().unwrap();
        assert!(carrier.show_trendline && carrier.show_error_bars);
        assert!(!carrier.show_axis_titles && !carrier.show_up_down_bars);
    }

    /// edit-chart-data replaces the whole table from a CSV; the first row is the category
    /// axis, each later row is a series with one value per category.
    #[test]
    fn edit_chart_data_replaces_the_whole_table_from_csv() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply(
            "edit-chart-data",
            "Category,2023,2024,2025\nNorth,10,20,30\nSouth,5,15,25",
            &mut c,
        )
        .expect("replace");
        let ch = chart(&c);
        assert_eq!(ch.categories, vec!["2023", "2024", "2025"]);
        assert_eq!(ch.series_count(), 2);
        assert_eq!(ch.series[0].name, "North");
        assert_eq!(ch.series[0].values, vec![10.0, 20.0, 30.0]);
        assert_eq!(ch.series[1].name, "South");
        assert_eq!(ch.series[1].values, vec![5.0, 15.0, 25.0]);
        assert!(ch.is_well_formed());
        // A malformed table is refused and leaves the chart alone.
        let e = apply("edit-chart-data", "Category\nNorth,10,20,30", &mut c)
            .expect_err("no categories");
        assert!(e.contains("names no categories"), "{e}");
        // A short series row is refused too.
        let e = apply(
            "edit-chart-data",
            "Category,2023,2024,2025\nNorth,10,20",
            &mut c,
        )
        .expect_err("short row");
        assert!(e.contains("has 2 values for 3 categories"), "{e}");
        let e = apply(
            "edit-chart-data",
            "Category,2023,2024,2025\nNorth,10,oops,30",
            &mut c,
        )
        .expect_err("not a number");
        assert!(e.contains("`oops` is not a number"), "{e}");
        assert_eq!(chart(&c).series_count(), 2, "refusals change nothing");
    }

    /// update-chart-data refreshes values in place and appends new series, and insists the
    /// category axis still matches the chart's.
    #[test]
    fn update_chart_data_refreshes_values_and_appends_series() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply(
            "update-chart-data",
            ",Category 1,Category 2,Category 3\nSeries 1,7,8,9\nWest,1,2,3",
            &mut c,
        )
        .expect("update");
        let ch = chart(&c);
        assert_eq!(
            ch.series[0].values,
            vec![7.0, 8.0, 9.0],
            "refreshed in place"
        );
        assert_eq!(ch.series[1].name, "West", "a new series is appended");
        assert_eq!(ch.series_count(), 2);
        // A changed axis belongs to edit-chart-data, not update.
        let e =
            apply("update-chart-data", ",A,B,C\nSeries 1,7,8,9", &mut c).expect_err("axis changed");
        assert!(e.contains("don't match the chart's"), "{e}");
    }

    /// chart-wrapping sets the float wrap mode (square / tight / top-and-bottom / none).
    #[test]
    fn chart_wrapping_sets_the_float_wrap_mode() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-wrapping", "top-and-bottom", &mut c).expect("wrap");
        assert_eq!(chart(&c).wrapping, ChartWrapping::TopAndBottom);
        apply("chart-wrapping", "none", &mut c).expect("wrap");
        assert_eq!(chart(&c).wrapping, ChartWrapping::None);
        let e = apply("chart-wrapping", "zigzag", &mut c).expect_err("refused");
        assert!(
            e.contains("square, tight, top-and-bottom or none"),
            "the list names every choice the ribbon offers: {e}"
        );
        assert_eq!(chart(&c).wrapping, ChartWrapping::None);
    }

    /// The ribbon's `tight` choice lands (X-CHART2-WIRE — the regression the probe measured:
    /// the select offered `tight`, the op refused it, the status said ok and nothing landed).
    /// Word's Tight is the square wrap to the float layout, so the chart block's wrapping is
    /// set — and the status the ribbon arm answers is true.
    #[test]
    fn chart_wrapping_tight_lands_as_the_square_wrap() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-wrapping", "top-and-bottom", &mut c).expect("a different wrap first");
        assert_eq!(chart(&c).wrapping, ChartWrapping::TopAndBottom);
        apply("chart-wrapping", "tight", &mut c).expect("tight must land");
        assert_eq!(
            chart(&c).wrapping,
            ChartWrapping::Square,
            "tight = square wrap"
        );
        assert_eq!(c.body.charts.last().unwrap().wrap_mode, "square");
        apply("chart-wrapping", "inline", &mut c).expect("inline");
        assert_eq!(chart(&c).wrapping, ChartWrapping::None);
    }

    /// chart-advanced-settings sets the extras panel's keys and refuses typos by name.
    #[test]
    fn chart_advanced_settings_sets_the_extras_panel() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply(
            "chart-advanced-settings",
            "axis-title=Months legend-position=top show-percent=on gap-width=200",
            &mut c,
        )
        .expect("advanced");
        let a = &chart(&c).advanced;
        assert_eq!(a.axis_title, "Months");
        assert_eq!(a.legend_position, "top");
        assert!(a.show_percent);
        assert_eq!(a.gap_width, 200);
        // Naming an axis title turns the axis-titles element on (X-CHART2-WIRE).
        assert!(chart(&c).elements.axis_titles, "the axis title exists now");
        let e = apply(
            "chart-advanced-settings",
            "legend-position=sideways",
            &mut c,
        )
        .expect_err("refused");
        assert!(e.contains("choose right, top, bottom or left"), "{e}");
        let e = apply("chart-advanced-settings", "gap-width=900", &mut c).expect_err("refused");
        assert!(e.contains("goes to 500"), "{e}");
        let e = apply("chart-advanced-settings", "sparkle=yes", &mut c).expect_err("refused");
        assert!(e.contains("no advanced setting named `sparkle`"), "{e}");
    }

    /// chart-3d-rotation sets the view angles — two degrees is enough, four is the full view.
    #[test]
    fn chart_3d_rotation_sets_the_view_angles() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-3d-rotation", "15 30", &mut c).expect("two angles");
        let r = chart(&c).rotation;
        assert_eq!((r.rot_x, r.rot_y), (15, 30));
        apply("chart-3d-rotation", "10,20,5,25", &mut c).expect("four angles");
        let r = chart(&c).rotation;
        assert_eq!((r.rot_x, r.rot_y, r.rot_z, r.perspective), (10, 20, 5, 25));
        let e = apply("chart-3d-rotation", "300 0", &mut c).expect_err("out of range");
        assert!(e.contains("between -180 and 180"), "{e}");
        let e = apply("chart-3d-rotation", "10", &mut c).expect_err("too few");
        assert!(e.contains("at least two angles"), "{e}");
    }

    /// chart-width / chart-height set the extent: a plain number is EMU, an `Npx` suffix is
    /// pixels at 96 dpi.
    #[test]
    fn chart_width_and_height_set_the_extent() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-width", "914400", &mut c).expect("emu width");
        assert_eq!(chart(&c).width_emu, 914_400); // exactly 1 inch
        apply("chart-width", "300px", &mut c).expect("px width");
        assert_eq!(chart(&c).width_emu, 300 * 9525);
        apply("chart-height", "200px", &mut c).expect("px height");
        assert_eq!(chart(&c).height_emu, 200 * 9525);
        apply("chart-height", "1524000", &mut c).expect("emu height");
        assert_eq!(chart(&c).height_emu, 1_524_000);
        let e = apply("chart-width", "furlongs", &mut c).expect_err("not a size");
        assert!(e.contains("is not a size"), "{e}");
        let e = apply("chart-width", "0", &mut c).expect_err("zero");
        assert!(e.contains("must be more than 0"), "{e}");
    }
}

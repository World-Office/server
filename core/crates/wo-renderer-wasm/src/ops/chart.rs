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
//! * `chart-elements <set>` — the title / legend / axes / data-labels toggles; `<set>` is
//!   `none`, `all`, or a list of element names (`title legend data-labels`), each optionally
//!   written `name=off`.
//! * `edit-chart-data <csv>` — replace the whole data table: the first CSV row heads the
//!   categories (its first cell, the "category" corner label, is ignored), every following row
//!   is `series name, value, value, …`, each with one value per category.
//! * `update-chart-data <csv>` — refresh the values in place: existing series keep their slot,
//!   new series are appended; the category row must match the chart's current categories.
//! * `chart-wrapping <mode>` — how text wraps around the chart: `square`, `top-and-bottom`
//!   or `none` (a floated chart the text pool narrows around, like a floated image).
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
use super::chart_model::ChartModel;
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
        assert!(c.body.charts[0].selected, "a freshly inserted chart is selected");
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
        assert!(select_chart(&mut c, chart_at(&c, 0.0, 0.0)));
        assert!(!c.body.charts[0].selected);
        assert!(!select_chart(&mut c, None), "already clear — no change");
        // A click on the chart selects it again.
        assert!(select_chart(&mut c, chart_at(&c, cx, cy)));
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

    /// chart-elements toggles the four elements: `none` and `all` set every one, a name turns
    /// that element on, `name=off` turns it off, and unknown names are refused.
    #[test]
    fn chart_elements_toggles_the_title_legend_axes_and_data_labels() {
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
        let ch = chart(&c);
        assert!(
            ch.elements.title && ch.elements.legend && ch.elements.axes && ch.elements.data_labels
        );
        apply("chart-elements", "none", &mut c).expect("none");
        let ch = chart(&c);
        assert!(
            !ch.elements.title
                && !ch.elements.legend
                && !ch.elements.axes
                && !ch.elements.data_labels
        );
        let e = apply("chart-elements", "wobble", &mut c).expect_err("unknown name");
        assert!(e.contains("no chart element named `wobble`"), "{e}");
        let e = apply("chart-elements", "title=maybe", &mut c).expect_err("bad state");
        assert!(e.contains("`title=maybe`"), "{e}");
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
        assert_eq!(
            chart(&c).series_count(),
            2,
            "refusals change nothing"
        );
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

    /// chart-wrapping sets the float wrap mode (square / top-and-bottom / none).
    #[test]
    fn chart_wrapping_sets_the_float_wrap_mode() {
        let mut c = ctx();
        apply("insert-chart", "", &mut c).expect("insert");
        apply("chart-wrapping", "top-and-bottom", &mut c).expect("wrap");
        assert_eq!(chart(&c).wrapping, ChartWrapping::TopAndBottom);
        apply("chart-wrapping", "none", &mut c).expect("wrap");
        assert_eq!(chart(&c).wrapping, ChartWrapping::None);
        let e = apply("chart-wrapping", "zigzag", &mut c).expect_err("refused");
        assert!(e.contains("square, top-and-bottom or none"), "{e}");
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

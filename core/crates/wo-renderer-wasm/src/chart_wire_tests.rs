//! The chart OBJECT PLANE, end to end on the host API (X-CHART-WIRE): `insert-chart` puts a
//! REAL document chart on the page — the layout JSON carries its rect and selection per page
//! (`charts`) and `render_laid_out_page` paints it (`render_page_to_canvas` draws the page's
//! images, the chart raster among them) — and `select_chart_at` is the click gesture: a click
//! on the chart selects it (the Chart Design tab's `chartSelected` context), a click on empty
//! canvas clears it. The chart family's op-level contract lives in `ops/chart.rs`; this file
//! pins the HOST side — what a probe (and the editor) actually read.
#[cfg(test)]
use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
    const GEOM: (&str, &str, f32) = ("A4", "portrait", 72.0);

    /// A document with two text lines (the chart floats over/beside the flow, the cursor
    /// parked in the text — exactly the state a user's document is in when they insert).
    fn stage(text: &str) -> u32 {
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, text, GEOM.0, GEOM.1, GEOM.2).unwrap();
        h
    }

    fn op(h: u32, name: &str, value: &str) -> Result<String, String> {
        apply_structure_op_with_value(h, name, value, GEOM.0, GEOM.1, GEOM.2)
    }

    /// The layout JSON's page-0 `charts` entries.
    fn charts_of(layout_json: &str) -> Vec<Value> {
        let v: Value = serde_json::from_str(layout_json).expect("layout JSON");
        v.as_array().expect("the layout is a page array")[0]["charts"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// insert-chart puts a REAL chart on the page: the layout JSON's page-0 `charts` entry
    /// carries the rect the pre-pass painted (inside the content box, at the default EMU
    /// extent), the title and the gallery type — and `selected: true`, Word's fresh-insert
    /// selection. The page raster is not blank where the chart sits (the raster painted).
    #[test]
    fn insert_chart_puts_a_real_chart_on_the_page() {
        let h = stage("Quarterly report.");
        let before_layout = op(h, "insert-chart", "Quarterly sales").expect("insert-chart");

        let cs = charts_of(&before_layout);
        assert_eq!(cs.len(), 1, "one chart on page 0: {before_layout}");
        let c = &cs[0];
        assert_eq!(c["title"], "Quarterly sales");
        assert_eq!(c["type"], "column");
        assert_eq!(c["selected"], true, "a fresh insert selects the chart");
        let (x, y, w, hgt) = (
            c["x"].as_f64().unwrap(),
            c["y"].as_f64().unwrap(),
            c["width"].as_f64().unwrap(),
            c["height"].as_f64().unwrap(),
        );
        assert!(
            w > 100.0 && hgt > 100.0,
            "a visible extent: {x},{y} {w}x{hgt}"
        );
        // The chart sits on the page (the content box starts at the margin — 72 pt = 96 px).
        assert!(x >= 0.0 && y >= 0.0);

        // The PAINTED page carries the chart: the raster changed where the chart sits —
        // compare against the same page re-rendered from a chart-less document.
        let bare = stage("Quarterly report.");
        let _ = op(bare, "chart-width", "0").is_err(); // no chart: the honest refusal, no layout change
        let bare_px = render_laid_out_page_px(bare, 0);
        let chart_px = render_laid_out_page_px(h, 0);
        assert_eq!(bare_px.len(), chart_px.len(), "same page size");
        assert_ne!(
            bare_px, chart_px,
            "the chart's raster painted on the page (the bytes differ)"
        );

        release_document(h).unwrap();
        release_document(bare).unwrap();
    }

    /// The click gesture on the host API: a click on the chart's rect selects it (and
    /// re-lays out with `selected: true`), a click on empty canvas clears it, and a miss on
    /// an already-clear canvas changes nothing (`None` — the host keeps its caret path).
    #[test]
    fn select_chart_at_flips_the_selection_on_a_click() {
        let h = stage("Quarterly report.");
        let layout = op(h, "insert-chart", "Quarterly sales").expect("insert-chart");
        let c = &charts_of(&layout)[0];
        let cx = c["x"].as_f64().unwrap() as f32 + c["width"].as_f64().unwrap() as f32 / 2.0;
        let cy = c["y"].as_f64().unwrap() as f32 + c["height"].as_f64().unwrap() as f32 / 2.0;

        // Click elsewhere first: the fresh-insert selection clears (Some — it changed).
        let layout = select_chart_at(h, 5.0, 5.0, GEOM.0, GEOM.1, GEOM.2)
            .expect("hit-test")
            .expect("a clear is a change");
        assert_eq!(charts_of(&layout)[0]["selected"], false);

        // A miss on the already-clear canvas: nothing changed — None, the caret path goes on.
        assert_eq!(
            select_chart_at(h, 5.0, 5.0, GEOM.0, GEOM.1, GEOM.2).expect("hit-test"),
            None,
            "no change, no layout"
        );

        // A click on the chart selects it (Some — it changed), the only selected chart.
        let layout = select_chart_at(h, cx, cy, GEOM.0, GEOM.1, GEOM.2)
            .expect("hit-test")
            .expect("a select is a change");
        assert_eq!(charts_of(&layout)[0]["selected"], true);
        // And the model carries it (save round-trips the selection flag with the chart).
        let body = extract_body(h).unwrap();
        assert!(body.charts[0].selected, "the model chart is selected");

        // A click on the page margin clears again.
        let layout = select_chart_at(h, 0.0, 0.0, GEOM.0, GEOM.1, GEOM.2)
            .expect("hit-test")
            .expect("a clear is a change");
        assert_eq!(charts_of(&layout)[0]["selected"], false);

        release_document(h).unwrap();
    }

    /// The chart family keeps the honest boundary the ops doc states: the chart is a live
    /// SESSION object — `serialize_document` writes no `c:chart` part and the parser models
    /// no loaded chart (wo-ooxml `parser/parts/document.rs`), so a save + reopen starts
    /// chart-less again (the word round-trip leg is a recorded follow-up, X-CHART follow-ups).
    /// What IS pinned: the session's own ops keep working after a save attempt — the chart
    /// (and its edits) stay in the model, laid out and selectable.
    #[test]
    fn the_session_keeps_the_chart_after_a_save_attempt() {
        let h = stage("Quarterly report.");
        op(h, "insert-chart", "Quarterly sales").expect("insert-chart");
        op(h, "chart-type", "pie").expect("pie");
        let _ = serialize_document(h).expect("save");
        // The session model is untouched by the save: the chart is still laid out (the live
        // layout of the EDITED model — the pristine-bytes `layout_document` is init-only).
        let layout = relayout(h, GEOM.0, GEOM.1, GEOM.2).expect("layout");
        let cs = charts_of(&layout);
        assert_eq!(cs.len(), 1, "the chart is a live document object");
        assert_eq!(cs[0]["title"], "Quarterly sales");
        assert_eq!(cs[0]["type"], "pie", "the gallery edit rides the session");
        release_document(h).unwrap();
    }

    /// Page-0 RGBA of a live document (the editor's `page_rgba` path).
    fn render_laid_out_page_px(h: u32, page: u32) -> Vec<u8> {
        let (w, hh) = (794u32, 1123u32);
        let ch = create_canvas(w, hh);
        assert_ne!(ch, 0, "create_canvas");
        render_laid_out_page(h, page, ch).expect("render_laid_out_page");
        let px = get_pixel_data(ch).expect("pixels");
        release_canvas(ch).unwrap();
        px
    }
}

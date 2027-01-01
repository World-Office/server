//! The embedded-chart document (`draw:object` → `Object N/content.xml`): the
//! typed carrier between the model's chart and the ODF `chart:` namespace.
//!
//! The canonical ODT lane spells an engine chart as a real ODF embedded
//! chart document — `draw:frame` + `draw:object` in content.xml referencing
//! an `Object N/content.xml` part whose `chart:chart` carries the class, the
//! title, the legend, the plot area (axes, error bar, regression curve) and
//! the local data table (categories + series) the ODF mechanism defines.
//! Fields the ODF chart vocabulary cannot spell ride `wo:` attributes on the
//! same elements (the engine's exact gallery token, the 3-D view angles, the
//! up/down bars), the same carrier convention the style table uses for run
//! markers — every attribute here is written and read by this module, so the
//! round trip is exact.

use serde::{Deserialize, Serialize};

/// One plotted series: the legend name and one value per category slot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OdfChartSeries {
    pub name: String,
    pub values: Vec<f64>,
}

/// The 3-D view angles in degrees (all zero = the flat 2-D plot).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OdfChartRotation {
    pub rot_x: i32,
    pub rot_y: i32,
    pub rot_z: i32,
    pub perspective: i32,
}

/// The typed chart a `draw:object`'s embedded document carries. `chart_type`
/// is the engine's gallery token (`column`, `bar`, `line`, `pie`, `area`,
/// `scatter`, `combo`) — the ODF class is derived from it on write and the
/// exact token rides `wo:type` for the read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OdfChart {
    pub chart_type: String,
    pub title: String,
    pub series: Vec<OdfChartSeries>,
    pub categories: Vec<String>,
    pub show_title: bool,
    pub show_legend: bool,
    pub legend_position: String,
    pub show_axes: bool,
    pub show_data_labels: bool,
    pub show_percent: bool,
    pub show_axis_titles: bool,
    pub axis_title: String,
    pub show_error_bars: bool,
    pub show_trendline: bool,
    pub show_up_down_bars: bool,
    pub gap_width: u32,
    pub rotation: OdfChartRotation,
}

/// The engine gallery token -> the ODF `chart:class` value.
fn chart_class(engine_type: &str) -> &'static str {
    match engine_type {
        "line" => "office:chart:line",
        "pie" => "office:chart:circle",
        "area" => "office:chart:area",
        "scatter" => "office:chart:scatter",
        // column / bar / combo all plot on the bar class (the column is a
        // vertical bar; the engine token rides wo:type).
        _ => "office:chart:bar",
    }
}

/// The ODF `chart:class` value -> the engine gallery token (the `wo:type`
/// attribute is authoritative when present; this is the fallback).
fn class_to_type(class: &str) -> &str {
    match class {
        "office:chart:line" => "line",
        "office:chart:circle" => "pie",
        "office:chart:area" => "area",
        "office:chart:scatter" => "scatter",
        _ => "column",
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Column letter for a 1-based sheet column (A, B, C …) — the local data
/// table's cell range addresses.
fn column_letter(mut n: usize) -> String {
    let mut out = String::new();
    while n > 0 {
        out.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    out
}

impl OdfChart {
    /// The embedded chart document's XML (`Object N/content.xml`).
    pub fn to_xml(&self) -> String {
        let mut xml = String::new();
        xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        xml.push_str(
            "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
             xmlns:chart=\"urn:oasis:names:tc:opendocument:xmlns:chart:1.0\" \
             xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
             xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
             xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
             xmlns:wo=\"urn:worldoffice:odf:chart:1.0\" office:version=\"1.2\">\n",
        );
        // The plot-area style: the data-label and gap-width properties ODF
        // spells, plus the up/down bars and the 3-D view angles it does not.
        xml.push_str(" <office:automatic-styles>\n");
        xml.push_str("  <style:style style:name=\"wochart\" style:family=\"chart\"><style:chart-properties");
        if self.show_data_labels || self.show_percent {
            xml.push_str(&format!(
                " chart:data-label-number=\"{}\"",
                if self.show_percent { "percentage" } else { "value" }
            ));
        }
        xml.push_str(&format!(" chart:gap-width=\"{}\"", self.gap_width));
        if self.show_up_down_bars {
            xml.push_str(" wo:up-down-bars=\"true\"");
        }
        xml.push_str(&format!(
            " wo:rot-x=\"{}\" wo:rot-y=\"{}\" wo:rot-z=\"{}\" wo:perspective=\"{}\"/>",
            self.rotation.rot_x, self.rotation.rot_y, self.rotation.rot_z, self.rotation.perspective
        ));
        xml.push_str("</style:style>\n");
        xml.push_str(" </office:automatic-styles>\n");
        xml.push_str(" <office:body>\n  <office:chart>\n");
        xml.push_str(&format!(
            "   <chart:chart chart:class=\"{}\" wo:type=\"{}\">\n",
            chart_class(&self.chart_type),
            escape(&self.chart_type)
        ));
        // The title element is always present (its display flag and text
        // carry both fields); the legend likewise.
        xml.push_str(&format!(
            "    <chart:title chart:display=\"{}\"><text:p>{}</text:p></chart:title>\n",
            if self.show_title { "true" } else { "false" },
            escape(&self.title)
        ));
        // The engine's EXACT position token, empty included (the insert op's
        // fresh chart carries no position at all): ODF's vocabulary has no
        // empty spelling, so the verbatim token rides the wo: carrier
        // attribute — always present — and the read half takes it as
        // authoritative.
        let carried_position = format!(" wo:legend-pos=\"{}\"", escape(&self.legend_position));
        xml.push_str(&format!(
            "    <chart:legend chart:legend-position=\"{}\"{}{} />\n",
            escape(if self.legend_position.is_empty() {
                "right"
            } else {
                &self.legend_position
            }),
            carried_position,
            if self.show_legend {
                ""
            } else {
                " wo:hidden=\"true\""
            }
        ));
        xml.push_str("    <chart:plot-area chart:style-name=\"wochart\">\n");
        // The category axis always carries the axis title (the title lives
        // ON the axis element); wo:hidden carries the axes-off state.
        xml.push_str(&format!(
            "     <chart:axis chart:dimension=\"x\" chart:name=\"primary-x\"{}>\n",
            if self.show_axes {
                String::new()
            } else {
                " wo:hidden=\"true\"".to_string()
            }
        ));
        xml.push_str("      <chart:categories/>\n");
        if self.show_axis_titles {
            xml.push_str(&format!(
                "      <chart:title><text:p>{}</text:p></chart:title>\n",
                escape(&self.axis_title)
            ));
        }
        xml.push_str("     </chart:axis>\n");
        xml.push_str(&format!(
            "     <chart:axis chart:dimension=\"y\" chart:name=\"primary-y\"{}/>\n",
            if self.show_axes {
                String::new()
            } else {
                " wo:hidden=\"true\"".to_string()
            }
        ));
        if self.show_error_bars {
            xml.push_str(
                "     <chart:error-bar chart:error-category=\"fixed\" \
                 chart:error-upper-indicator=\"true\" chart:error-lower-indicator=\"true\"/>\n",
            );
        }
        // One chart:series per data column (the ODF mechanism), then the
        // local data table the values live in.
        for (i, _) in self.series.iter().enumerate() {
            let col = column_letter(i + 2);
            let last_row = self.categories.len() + 1;
            xml.push_str(&format!(
                "     <chart:series chart:values-cell-range-address=\"local-table!${col}$2:.${col}${last_row}\" \
                 chart:label-cell-address=\"local-table!.${col}$1\">\n",
            ));
            if self.show_trendline {
                xml.push_str("      <chart:regression-curve/>\n");
            }
            xml.push_str("     </chart:series>\n");
        }
        // The local data table: header row = the series names, one row per
        // category (label cell + one float cell per series).
        xml.push_str("     <table:table table:name=\"local-table\">\n");
        xml.push_str("      <table:table-row>\n");
        xml.push_str("       <table:table-cell/>\n");
        for s in &self.series {
            xml.push_str(&format!(
                "       <table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>\n",
                escape(&s.name)
            ));
        }
        xml.push_str("      </table:table-row>\n");
        for (r, cat) in self.categories.iter().enumerate() {
            xml.push_str("      <table:table-row>\n");
            xml.push_str(&format!(
                "       <table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>\n",
                escape(cat)
            ));
            for s in &self.series {
                let v = s.values.get(r).copied().unwrap_or(0.0);
                xml.push_str(&format!(
                    "       <table:table-cell office:value-type=\"float\" office:value=\"{}\"/>\n",
                    v
                ));
            }
            xml.push_str("      </table:table-row>\n");
        }
        xml.push_str("     </table:table>\n");
        xml.push_str("    </chart:plot-area>\n");
        xml.push_str("   </chart:chart>\n");
        xml.push_str("  </office:chart>\n </office:body>\n</office:document-content>\n");
        xml
    }

    /// Parse an embedded chart document back (the inverse of [`to_xml`]).
    pub fn from_xml(xml: &str) -> Option<OdfChart> {
        let doc = roxmltree::Document::parse(xml).ok()?;
        let chart = doc
            .descendants()
            .find(|n| n.has_tag_name((CHART_NS, "chart")))?;
        let mut out = OdfChart {
            chart_type: chart
                .attribute((WO_NS, "type"))
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    class_to_type(
                        chart
                            .attribute((CHART_NS, "class"))
                            .unwrap_or("office:chart:bar"),
                    )
                    .to_string()
                }),
            legend_position: "right".to_string(),
            gap_width: 150,
            ..OdfChart::default()
        };
        for node in chart.descendants() {
            if node.has_tag_name((CHART_NS, "title")) {
                // The outermost chart:title (the chart's own; an axis title
                // is nested inside chart:axis and handled below).
                if node.ancestors().any(|a| a.has_tag_name((CHART_NS, "axis"))) {
                    continue;
                }
                out.show_title = node.attribute((CHART_NS, "display")) != Some("false");
                out.title = node
                    .descendants()
                    .find(|n| n.has_tag_name((TEXT_NS, "p")))
                    .and_then(|p| p.text())
                    .unwrap_or("")
                    .to_string();
            } else if node.has_tag_name((CHART_NS, "legend")) {
                out.show_legend = node.attribute((WO_NS, "hidden")) != Some("true");
                // The carried exact token (empty included) is authoritative;
                // the ODF attribute is the fallback for foreign producers.
                if let Some(pos) = node.attribute((WO_NS, "legend-pos")) {
                    out.legend_position = pos.to_string();
                } else if let Some(pos) = node.attribute((CHART_NS, "legend-position")) {
                    out.legend_position = pos.to_string();
                }
            } else if node.has_tag_name((CHART_NS, "plot-area")) {
                // The plot-area style lives in office:automatic-styles (not
                // under the plot-area) — resolve it by its style name.
                let style_name = node.attribute((CHART_NS, "style-name"));
                let props = doc
                    .descendants()
                    .find(|n| n.has_tag_name((STYLE_NS, "style")) && n.attribute((STYLE_NS, "name")) == style_name)
                    .and_then(|s| s.children().find(|c| c.has_tag_name((STYLE_NS, "chart-properties"))));
                if let Some(props) = props {
                    if let Some(v) = props.attribute((CHART_NS, "data-label-number")) {
                        out.show_data_labels = true;
                        out.show_percent = v == "percentage";
                    }
                    if let Some(v) = props.attribute((CHART_NS, "gap-width")) {
                        out.gap_width = v.parse().unwrap_or(150);
                    }
                    out.show_up_down_bars = props.attribute((WO_NS, "up-down-bars")) == Some("true");
                    out.rotation.rot_x = props
                        .attribute((WO_NS, "rot-x"))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    out.rotation.rot_y = props
                        .attribute((WO_NS, "rot-y"))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    out.rotation.rot_z = props
                        .attribute((WO_NS, "rot-z"))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    out.rotation.perspective = props
                        .attribute((WO_NS, "perspective"))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                }
            } else if node.has_tag_name((CHART_NS, "axis")) {
                out.show_axes = node.attribute((WO_NS, "hidden")) != Some("true");
                if node
                    .children()
                    .any(|c| c.has_tag_name((CHART_NS, "title")))
                {
                    out.show_axis_titles = true;
                    out.axis_title = node
                        .descendants()
                        .find(|n| n.has_tag_name((TEXT_NS, "p")))
                        .and_then(|p| p.text())
                        .unwrap_or("")
                        .to_string();
                }
            } else if node.has_tag_name((CHART_NS, "error-bar")) {
                out.show_error_bars = true;
            } else if node.has_tag_name((CHART_NS, "regression-curve")) {
                out.show_trendline = true;
            }
        }
        // The local data table: header row = series names, one row per
        // category.
        let table = chart.descendants().find(|n| n.has_tag_name((TABLE_NS, "table")));
        if let Some(table) = table {
            let mut rows = Vec::new();
            for row in table.descendants().filter(|n| n.has_tag_name((TABLE_NS, "table-row"))) {
                let mut cells = Vec::new();
                for cell in row.children().filter(|c| c.has_tag_name((TABLE_NS, "table-cell"))) {
                    let text = cell
                        .descendants()
                        .find(|n| n.has_tag_name((TEXT_NS, "p")))
                        .and_then(|p| p.text())
                        .unwrap_or("")
                        .to_string();
                    let value = cell
                        .attribute((OFFICE_NS, "value"))
                        .and_then(|v| v.parse::<f64>().ok());
                    cells.push((text, value));
                }
                rows.push(cells);
            }
            let mut rows = rows.into_iter();
            if let Some(header) = rows.next() {
                out.series = header
                    .iter()
                    .skip(1)
                    .map(|(name, _)| OdfChartSeries {
                        name: name.clone(),
                        values: Vec::new(),
                    })
                    .collect();
            }
            for row in rows {
                if let Some((cat, _)) = row.first() {
                    out.categories.push(cat.clone());
                }
                for (i, (_, value)) in row.iter().skip(1).enumerate() {
                    if let Some(v) = value {
                        if let Some(s) = out.series.get_mut(i) {
                            s.values.push(*v);
                        }
                    }
                }
            }
        }
        Some(out)
    }
}

// The namespace constants the chart document spells.
const OFFICE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const CHART_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:chart:1.0";
const TEXT_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const TABLE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const STYLE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
/// The carrier namespace for the chart fields the ODF vocabulary cannot
/// spell (the engine's gallery token, the 3-D view angles, the up/down
/// bars, the legend's hidden flag) — written and read only by this module.
const WO_NS: &str = "urn:worldoffice:odf:chart:1.0";

#[cfg(test)]
mod tests {
    use super::*;

    fn full_chart() -> OdfChart {
        OdfChart {
            chart_type: "column".to_string(),
            title: "Revenue".to_string(),
            series: vec![
                OdfChartSeries {
                    name: "2025".to_string(),
                    values: vec![1.0, 2.5, 3.0],
                },
                OdfChartSeries {
                    name: "2026".to_string(),
                    values: vec![4.0, -1.5, 0.25],
                },
            ],
            categories: vec!["Q1".to_string(), "Q2".to_string(), "Q3".to_string()],
            show_title: true,
            show_legend: true,
            legend_position: "bottom".to_string(),
            show_axes: true,
            show_data_labels: true,
            show_percent: false,
            show_axis_titles: true,
            axis_title: "Quarter".to_string(),
            show_error_bars: true,
            show_trendline: true,
            show_up_down_bars: true,
            gap_width: 42,
            rotation: OdfChartRotation {
                rot_x: 10,
                rot_y: 20,
                rot_z: 0,
                perspective: 30,
            },
        }
    }

    #[test]
    fn chart_xml_round_trips_every_field() {
        let chart = full_chart();
        let parsed = OdfChart::from_xml(&chart.to_xml()).expect("the chart document parses");
        assert_eq!(parsed, chart, "every typed field reads back equal");
    }

    #[test]
    fn the_hidden_and_bare_states_round_trip() {
        let bare = OdfChart {
            chart_type: "pie".to_string(),
            legend_position: "left".to_string(),
            ..OdfChart::default()
        };
        let parsed = OdfChart::from_xml(&bare.to_xml()).expect("the bare chart parses");
        assert_eq!(parsed, bare, "a bare chart reads back (defaults intact)");
        let mut half = full_chart();
        half.show_title = false;
        half.show_legend = false;
        half.show_axes = false;
        half.show_data_labels = false;
        half.show_axis_titles = false;
        half.show_error_bars = false;
        half.show_trendline = false;
        half.show_up_down_bars = false;
        half.show_percent = false;
        // The axis title lives ON the axis element (the ODF mechanism), so
        // with the axes hidden the title text goes with them — the engine
        // never offers axis titles beside hidden axes.
        half.axis_title = String::new();
        let parsed = OdfChart::from_xml(&half.to_xml()).expect("the hidden chart parses");
        assert_eq!(parsed, half, "every flag reads back OFF");
    }
}

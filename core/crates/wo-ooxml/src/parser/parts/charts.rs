//! `xl/charts/*` (ORM-06: DrawingML chart parts) plus the whole-package
//! XLSX entry point that pairs the workbook with its typed chart parts.

use std::io::Cursor;

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Result};

use crate::model::*;
use crate::parser::OoxmlParser;

impl OoxmlParser {

    // --- ORM-06: XLSX chart parts (xl/charts/chartN.xml) ---

    pub(crate) const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

    /// Parse a whole XLSX package: the editable workbook model plus the
    /// typed `xl/charts/*` chart parts (ORM-06). Opens the archive once and
    /// parses both from the same ZIP.
    pub fn parse_xlsx_book(&self, data: &[u8]) -> Result<XlsxBook> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP: {}", e),
        })?;
        let workbook = self.parse_xlsx(&mut archive)?;
        let charts = self.parse_xlsx_charts(&mut archive)?;
        let rich_values = self.parse_xlsx_rich_values(&mut archive)?;
        Ok(XlsxBook {
            workbook,
            charts,
            rich_values,
        })
    }

    /// Parse every `xl/charts/chartN.xml` part into the typed ChartSpace
    /// graph, in package (sorted-path) order.
    pub fn parse_xlsx_charts(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<XlsxChartPart>> {
        let mut paths: Vec<String> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(name) = archive.by_index(i).map(|f| f.name().to_string()) {
                if name.starts_with("xl/charts/chart") && name.ends_with(".xml") {
                    paths.push(name);
                }
            }
        }
        paths.sort();

        let mut charts = Vec::new();
        for path in paths {
            let xml = self.read_zip_entry(archive, &path)?;
            let space = self.parse_chart_space_xml(&xml)?;
            charts.push(XlsxChartPart { path, space });
        }
        Ok(charts)
    }

    /// Convenience wrapper that opens `data` (an XLSX ZIP) itself.
    pub fn parse_xlsx_charts_from(&self, data: &[u8]) -> Result<Vec<XlsxChartPart>> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP: {}", e),
        })?;
        self.parse_xlsx_charts(&mut archive)
    }

    pub(crate) fn parse_chart_space_xml(&self, xml: &str) -> Result<ChartSpace> {
        let doc = XmlDoc::parse(xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid chart part: {}", e),
        })?;
        Ok(Self::parse_chart_space(doc.root_element()))
    }

    /// Direct child in the drawingml-chart namespace.
    pub(crate) fn c_child<'a, 'input>(
        node: roxmltree::Node<'a, 'input>,
        name: &str,
    ) -> Option<roxmltree::Node<'a, 'input>> {
        node.children().find(|n| {
            n.is_element() && n.has_tag_name(name) && n.tag_name().namespace() == Some(Self::C_NS)
        })
    }

    /// Direct child in the drawingml (main) namespace.
    pub(crate) fn a_child<'a, 'input>(
        node: roxmltree::Node<'a, 'input>,
        name: &str,
    ) -> Option<roxmltree::Node<'a, 'input>> {
        node.children().find(|n| {
            n.is_element() && n.has_tag_name(name) && n.tag_name().namespace() == Some(Self::A_NS)
        })
    }

    pub(crate) fn c_children<'a, 'input>(
        node: roxmltree::Node<'a, 'input>,
        name: &str,
    ) -> Vec<roxmltree::Node<'a, 'input>> {
        node.children()
            .filter(|n| {
                n.is_element()
                    && n.has_tag_name(name)
                    && n.tag_name().namespace() == Some(Self::C_NS)
            })
            .collect()
    }

    /// Text of the first `c:<name>` child, trimmed.
    pub(crate) fn c_child_text(node: roxmltree::Node, name: &str) -> Option<String> {
        Self::c_child(node, name)
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
    }

    pub(crate) fn attr_f64(node: roxmltree::Node, name: &str) -> Option<f64> {
        node.attribute(name).and_then(|v| v.parse().ok())
    }

    pub(crate) fn attr_u32(node: roxmltree::Node, name: &str) -> Option<u32> {
        node.attribute(name).and_then(|v| v.parse().ok())
    }

    /// OOXML boolean attribute: "1"/"true" vs "0"/"false".
    pub(crate) fn attr_bool(node: roxmltree::Node, name: &str) -> Option<bool> {
        node.attribute(name).map(|v| v == "1" || v == "true")
    }

    /// `val` attribute of the first `c:<name>` child, as f64.
    pub(crate) fn child_val_f64(node: roxmltree::Node, name: &str) -> Option<f64> {
        Self::c_child(node, name).and_then(|n| Self::attr_f64(n, "val"))
    }

    /// `val` attribute of the first `c:<name>` child, as u32.
    pub(crate) fn child_val_u32(node: roxmltree::Node, name: &str) -> Option<u32> {
        Self::c_child(node, name).and_then(|n| Self::attr_u32(n, "val"))
    }

    /// `val` attribute of the first `c:<name>` child, as i64 (signed —
    /// e.g. the bar `overlap` attribute can be negative).
    pub(crate) fn child_val_i64(node: roxmltree::Node, name: &str) -> Option<i64> {
        Self::c_child(node, name)
            .and_then(|n| n.attribute("val"))
            .and_then(|v| v.parse().ok())
    }

    /// `val` attribute of the first `c:<name>` child, as bool.
    pub(crate) fn child_val_bool(node: roxmltree::Node, name: &str) -> Option<bool> {
        Self::c_child(node, name).and_then(|n| Self::attr_bool(n, "val"))
    }

    /// `val` attribute of the first `c:<name>` child, as string.
    pub(crate) fn child_val_str(node: roxmltree::Node, name: &str) -> Option<String> {
        Self::c_child(node, name)
            .and_then(|n| n.attribute("val"))
            .map(|v| v.to_string())
    }

    pub(crate) fn parse_chart_space(root: roxmltree::Node) -> ChartSpace {
        let mut space = ChartSpace::default();
        if root.has_tag_name("chartSpace") {
            space.lang = root
                .attribute("lang")
                .or_else(|| Self::c_child(root, "lang").and_then(|n| n.attribute("val")))
                .map(|v| v.to_string());
            space.date_1904 = Self::child_val_bool(root, "date1904");
            space.rounded_corners = Self::child_val_bool(root, "roundedCorners");
            if let Some(chart) = Self::c_child(root, "chart") {
                space.chart = Self::parse_chart_node(chart);
            }
            if let Some(ext) = Self::c_child(root, "externalData") {
                space.external_data = Some(ChartExternalData {
                    r_id: ext
                        .attribute((Self::R_NS, "id"))
                        .or_else(|| ext.attribute("id"))
                        .unwrap_or_default()
                        .to_string(),
                    auto_update: Self::child_val_bool(ext, "autoUpdate"),
                });
            }
            if let Some(print_elem) = Self::c_child(root, "printSettings") {
                space.print_settings = Some(ChartPrintSettings {
                    page_margins: Self::c_child(print_elem, "pageMargins")
                        .map(Self::parse_xlsx_page_margins),
                    header_footer: Self::c_child(print_elem, "headerFooter")
                        .map(Self::parse_xlsx_header_footer),
                });
            }
        }
        space
    }

    pub(crate) fn parse_chart_node(chart: roxmltree::Node) -> ChartNode {
        ChartNode {
            title: Self::c_child(chart, "title").map(Self::parse_chart_title),
            auto_title_deleted: Self::child_val_bool(chart, "autoTitleDeleted"),
            plot_area: Self::c_child(chart, "plotArea")
                .map(Self::parse_plot_area)
                .unwrap_or_default(),
            legend: Self::c_child(chart, "legend").map(Self::parse_chart_legend),
            plot_vis_only: Self::child_val_bool(chart, "plotVisOnly"),
            disp_blanks_as: Self::child_val_str(chart, "dispBlanksAs"),
            show_dlbls_over_max: Self::child_val_bool(chart, "showDLblsOverMax"),
        }
    }

    pub(crate) fn parse_chart_title(title: roxmltree::Node) -> ChartTitleNode {
        let mut node = ChartTitleNode::default();
        if let Some(tx) = Self::c_child(title, "tx") {
            if let Some(rich) = Self::c_child(tx, "rich") {
                // Concatenate every a:t run of the rich text body.
                let text: String = rich
                    .descendants()
                    .filter(|n| n.has_tag_name("t") && n.tag_name().namespace() == Some(Self::A_NS))
                    .filter_map(|n| n.text())
                    .collect();
                let text = text.trim().to_string();
                if !text.is_empty() {
                    node.text = Some(text);
                }
            } else if let Some(str_ref) = Self::c_child(tx, "strRef") {
                node.ref_formula = Self::c_child_text(str_ref, "f");
                if let Some(cache) = Self::c_child(str_ref, "strCache") {
                    node.text = Self::c_children(cache, "pt").first().and_then(|pt| {
                        pt.children()
                            .find(|n| n.has_tag_name("v"))
                            .and_then(|n| n.text())
                            .map(|t| t.trim().to_string())
                    });
                }
            }
        }
        node.overlay = Self::child_val_bool(title, "overlay");
        node
    }

    pub(crate) fn parse_plot_area(plot_area: roxmltree::Node) -> PlotAreaNode {
        let mut node = PlotAreaNode::default();
        if let Some(layout) = Self::c_child(plot_area, "layout") {
            node.layout = Some(ChartLayout {
                x: Self::child_val_f64(layout, "x"),
                y: Self::child_val_f64(layout, "y"),
                w: Self::child_val_f64(layout, "w"),
                h: Self::child_val_f64(layout, "h"),
            });
            // An empty <c:layout/> means "automatic" — keep it None.
            if node.layout == Some(ChartLayout::default()) {
                node.layout = None;
            }
        }
        for child in plot_area.children() {
            if !child.is_element() || child.tag_name().namespace() != Some(Self::C_NS) {
                continue;
            }
            let name = child.tag_name().name();
            match name {
                "barChart" | "lineChart" | "pieChart" | "doughnutChart" | "scatterChart"
                | "areaChart" | "radarChart" | "bubbleChart" | "surfaceChart"
                | "surface3DChart" | "stockChart" | "ofPieChart" => {
                    node.plots.push(Self::parse_plot(child, name));
                }
                "catAx" | "valAx" | "dateAx" | "serAx" => {
                    node.axes.push(Self::parse_axis(child, name));
                }
                "dTable" => node.show_data_table = Some(true),
                _ => {}
            }
        }
        node
    }

    pub(crate) fn parse_plot_kind(element: &str, node: roxmltree::Node) -> ChartPlotKind {
        match element {
            "barChart" => {
                if Self::child_val_str(node, "barDir").as_deref() == Some("col") {
                    ChartPlotKind::Column
                } else {
                    ChartPlotKind::Bar
                }
            }
            "lineChart" => ChartPlotKind::Line,
            "pieChart" => ChartPlotKind::Pie,
            "doughnutChart" => ChartPlotKind::Doughnut,
            "scatterChart" => ChartPlotKind::Scatter,
            "areaChart" => ChartPlotKind::Area,
            "radarChart" => ChartPlotKind::Radar,
            "bubbleChart" => ChartPlotKind::Bubble,
            "surfaceChart" | "surface3DChart" => ChartPlotKind::Surface,
            "stockChart" => ChartPlotKind::Stock,
            "ofPieChart" => ChartPlotKind::OfPie,
            other => ChartPlotKind::Other(other.to_string()),
        }
    }

    pub(crate) fn parse_plot(plot: roxmltree::Node, element: &str) -> ChartPlot {
        let mut node = ChartPlot {
            kind: Self::parse_plot_kind(element, plot),
            ..Default::default()
        };
        node.bar_dir = Self::child_val_str(plot, "barDir");
        node.grouping = Self::child_val_str(plot, "grouping");
        node.vary_colors = Self::child_val_bool(plot, "varyColors");
        for ser in Self::c_children(plot, "ser") {
            node.series.push(Self::parse_series(ser));
        }
        node.d_lbls = Self::c_child(plot, "dLbls").map(Self::parse_dlbls);
        node.gap_width = Self::child_val_u32(plot, "gapWidth");
        node.overlap = Self::child_val_i64(plot, "overlap");
        node.hole_size = Self::child_val_u32(plot, "holeSize");
        node.first_slice_ang = Self::child_val_u32(plot, "firstSliceAng");
        node.radar_style = Self::child_val_str(plot, "radarStyle");
        node.scatter_style = Self::child_val_str(plot, "scatterStyle");
        node.of_pie_type = Self::child_val_str(plot, "ofPieType");
        node.marker = Self::child_val_bool(plot, "marker");
        node.smooth = Self::child_val_bool(plot, "smooth");
        node.bubble3_d = Self::child_val_bool(plot, "bubble3D");
        node.ser_lines = Some(!Self::c_children(plot, "serLines").is_empty());
        node.ax_ids = Self::c_children(plot, "axId")
            .iter()
            .filter_map(|n| Self::attr_u32(*n, "val"))
            .collect();
        node
    }

    pub(crate) fn parse_series(ser: roxmltree::Node) -> ChartSeries {
        let mut node = ChartSeries {
            idx: Self::child_val_u32(ser, "idx").unwrap_or(0),
            order: Self::child_val_u32(ser, "order").unwrap_or(0),
            ..Default::default()
        };
        if let Some(tx) = Self::c_child(ser, "tx") {
            if let Some(str_ref) = Self::c_child(tx, "strRef") {
                node.name_formula = Self::c_child_text(str_ref, "f");
                if let Some(cache) = Self::c_child(str_ref, "strCache") {
                    node.name = Self::c_children(cache, "pt")
                        .first()
                        .and_then(|pt| pt.children().find(|n| n.has_tag_name("v")))
                        .and_then(|n| n.text())
                        .map(|t| t.trim().to_string());
                }
            } else if let Some(v) = Self::c_child(tx, "v") {
                node.name = v.text().map(|t| t.trim().to_string());
            }
        }
        // spPr: solid shape fill and/or line color (a:solidFill/a:srgbClr).
        if let Some(sp_pr) = Self::c_child(ser, "spPr").or_else(|| Self::a_child(ser, "spPr")) {
            let fill = Self::solid_fill_color(sp_pr, false);
            let line = Self::solid_fill_color(sp_pr, true);
            node.fill_color = fill;
            node.line_color = line;
        }
        node.marker = Self::c_child(ser, "marker").map(Self::parse_marker);
        if let Some(cat) = Self::c_child(ser, "cat") {
            node.categories = Some(Self::parse_categories(cat));
        }
        node.values = Self::c_child(ser, "val").map(Self::parse_num_data);
        node.x_values = Self::c_child(ser, "xVal").map(Self::parse_num_data);
        node.y_values = Self::c_child(ser, "yVal").map(Self::parse_num_data);
        node.bubble_sizes = Self::c_child(ser, "bubbleSize").map(Self::parse_num_data);
        node.bubble3_d = Self::child_val_bool(ser, "bubble3D");
        node.smooth = Self::child_val_bool(ser, "smooth");
        node.d_lbls = Self::c_child(ser, "dLbls").map(Self::parse_dlbls);
        for tl in Self::c_children(ser, "trendline") {
            node.trendlines.push(Self::parse_trendline(tl));
        }
        for eb in Self::c_children(ser, "errBars") {
            node.error_bars.push(Self::parse_err_bar(eb));
        }
        node
    }

    /// Extract a solid `a:srgbClr` color: `into_lines` selects the fill of
    /// the `a:ln` stroke instead of the shape fill.
    pub(crate) fn solid_fill_color(sp_pr: roxmltree::Node, from_line: bool) -> Option<String> {
        let scope = if from_line {
            Self::a_child(sp_pr, "ln")?
        } else {
            sp_pr
        };
        let fill = scope.children().find(|n| {
            n.is_element()
                && n.has_tag_name("solidFill")
                && n.tag_name().namespace() == Some(Self::A_NS)
        })?;
        let srgb = fill.children().find(|n| {
            n.is_element()
                && n.has_tag_name("srgbClr")
                && n.tag_name().namespace() == Some(Self::A_NS)
        })?;
        srgb.attribute("val").map(|v| v.to_string())
    }

    pub(crate) fn parse_marker(marker: roxmltree::Node) -> ChartMarker {
        ChartMarker {
            symbol: Self::child_val_str(marker, "symbol"),
            size: Self::child_val_u32(marker, "size"),
            fill_color: Self::c_child(marker, "spPr")
                .and_then(|sp| Self::solid_fill_color(sp, false)),
        }
    }

    pub(crate) fn parse_categories(cat: roxmltree::Node) -> ChartCategories {
        let mut node = ChartCategories::default();
        if let Some(str_ref) = Self::c_child(cat, "strRef") {
            node.formula = Self::c_child_text(str_ref, "f");
            if let Some(cache) = Self::c_child(str_ref, "strCache") {
                node.pt_count =
                    Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
                node.points = Self::parse_str_points(cache);
            }
        } else if let Some(multi) = Self::c_child(cat, "multiLvlStrRef") {
            node.multi_level = true;
            node.formula = Self::c_child_text(multi, "f");
            if let Some(cache) = Self::c_child(multi, "multiLvlStrCache") {
                node.pt_count =
                    Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
                // Flatten every level's points, keeping document order.
                for lvl in Self::c_children(cache, "lvl") {
                    node.points.extend(Self::parse_str_points(lvl));
                }
            }
        } else if let Some(num_ref) = Self::c_child(cat, "numRef") {
            node.formula = Self::c_child_text(num_ref, "f");
            let cache = Self::c_child(num_ref, "numCache");
            if let Some(cache) = cache {
                node.format_code = Self::c_child_text(cache, "formatCode");
                node.pt_count =
                    Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
                node.points = Self::parse_str_points(cache);
            }
        } else if let Some(lit) = Self::c_child(cat, "strLit") {
            node.pt_count = Self::c_child(lit, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
            node.points = Self::parse_str_points(lit);
        }
        node
    }

    pub(crate) fn parse_str_points(cache: roxmltree::Node) -> Vec<ChartStrPt> {
        Self::c_children(cache, "pt")
            .into_iter()
            .map(|pt| ChartStrPt {
                idx: Self::attr_u32(pt, "idx").unwrap_or(0),
                value: pt
                    .children()
                    .find(|n| n.has_tag_name("v"))
                    .and_then(|n| n.text())
                    .map(|t| t.trim().to_string()),
            })
            .collect()
    }

    /// Parse a `c:numRef` (formula + cache) or `c:numLit` data source.
    pub(crate) fn parse_num_data(src: roxmltree::Node) -> ChartNumData {
        let mut node = ChartNumData::default();
        let cache = if let Some(num_ref) = Self::c_child(src, "numRef") {
            node.formula = Self::c_child_text(num_ref, "f");
            Self::c_child(num_ref, "numCache")
        } else {
            Self::c_child(src, "numLit")
        };
        if let Some(cache) = cache {
            node.format_code = Self::c_child_text(cache, "formatCode");
            node.pt_count = Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
            node.points = Self::c_children(cache, "pt")
                .into_iter()
                .map(|pt| ChartNumPt {
                    idx: Self::attr_u32(pt, "idx").unwrap_or(0),
                    value: pt
                        .children()
                        .find(|n| n.has_tag_name("v"))
                        .and_then(|n| n.text())
                        .and_then(|t| t.trim().parse::<f64>().ok()),
                })
                .collect();
        }
        node
    }

    pub(crate) fn parse_dlbls(dlbls: roxmltree::Node) -> ChartDLbls {
        ChartDLbls {
            deleted: Self::child_val_bool(dlbls, "delete").unwrap_or(false),
            number_format: Self::c_child(dlbls, "numFmt")
                .and_then(|n| n.attribute("formatCode"))
                .map(|v| v.to_string()),
            source_linked: Self::c_child(dlbls, "numFmt")
                .and_then(|n| Self::attr_bool(n, "sourceLinked")),
            position: Self::child_val_str(dlbls, "dLblPos"),
            show_legend_key: Self::child_val_bool(dlbls, "showLegendKey").unwrap_or(false),
            show_val: Self::child_val_bool(dlbls, "showVal").unwrap_or(false),
            show_cat_name: Self::child_val_bool(dlbls, "showCatName").unwrap_or(false),
            show_ser_name: Self::child_val_bool(dlbls, "showSerName").unwrap_or(false),
            show_percent: Self::child_val_bool(dlbls, "showPercent").unwrap_or(false),
            show_bubble_size: Self::child_val_bool(dlbls, "showBubbleSize").unwrap_or(false),
        }
    }

    pub(crate) fn parse_trendline(tl: roxmltree::Node) -> ChartTrendline {
        ChartTrendline {
            trendline_type: Self::child_val_str(tl, "trendlineType")
                .unwrap_or_else(|| "linear".to_string()),
            order: Self::child_val_u32(tl, "order"),
            period: Self::child_val_u32(tl, "period"),
            forward: Self::child_val_f64(tl, "forward"),
            backward: Self::child_val_f64(tl, "backward"),
            intercept: Self::child_val_f64(tl, "intercept"),
            disp_r_sq: Self::child_val_bool(tl, "dispRSqr").unwrap_or(false),
            disp_eq: Self::child_val_bool(tl, "dispEq").unwrap_or(false),
            name: Self::c_child_text(tl, "name"),
        }
    }

    pub(crate) fn parse_err_bar(eb: roxmltree::Node) -> ChartErrBar {
        // c:val is a numDataSource: the magnitude hides in its first
        // c:numRef/c:numLit point value.
        let value = Self::c_child(eb, "val").and_then(|val| {
            let cache = Self::c_child(val, "numRef")
                .and_then(|r| Self::c_child(r, "numCache"))
                .or_else(|| Self::c_child(val, "numLit"));
            cache.and_then(|cache| {
                Self::c_children(cache, "pt")
                    .first()
                    .and_then(|pt| pt.children().find(|n| n.has_tag_name("v")))
                    .and_then(|n| n.text())
                    .and_then(|t| t.trim().parse::<f64>().ok())
            })
        });
        ChartErrBar {
            direction: Self::child_val_str(eb, "errDir").unwrap_or_else(|| "y".to_string()),
            err_bar_type: Self::child_val_str(eb, "errBarType")
                .unwrap_or_else(|| "both".to_string()),
            err_val_type: Self::child_val_str(eb, "errValType")
                .unwrap_or_else(|| "fixedVal".to_string()),
            no_end_cap: Self::child_val_bool(eb, "noEndCap").unwrap_or(false),
            value,
        }
    }

    pub(crate) fn parse_axis(ax: roxmltree::Node, element: &str) -> ChartAxis {
        let mut node = ChartAxis {
            kind: match element {
                "valAx" => ChartAxisKind::Value,
                "dateAx" => ChartAxisKind::Date,
                "serAx" => ChartAxisKind::Series,
                _ => ChartAxisKind::Category,
            },
            ax_id: Self::child_val_u32(ax, "axId").unwrap_or(0),
            cross_ax: Self::child_val_u32(ax, "crossAx").unwrap_or(0),
            ..Default::default()
        };
        if let Some(scaling) = Self::c_child(ax, "scaling") {
            node.scaling = ChartScaling {
                log_base: Self::child_val_f64(scaling, "logBase"),
                orientation: Self::child_val_str(scaling, "orientation"),
                max: Self::child_val_f64(scaling, "max"),
                min: Self::child_val_f64(scaling, "min"),
            };
        }
        node.delete = Self::child_val_bool(ax, "delete");
        node.ax_pos = Self::child_val_str(ax, "axPos");
        node.title = Self::c_child(ax, "title").and_then(|t| Self::parse_chart_title(t).text);
        if let Some(num_fmt) = Self::c_child(ax, "numFmt") {
            node.number_format = num_fmt.attribute("formatCode").map(|v| v.to_string());
            node.number_format_source_linked = Self::attr_bool(num_fmt, "sourceLinked");
        }
        node.major_gridlines = !Self::c_children(ax, "majorGridlines").is_empty();
        node.minor_gridlines = !Self::c_children(ax, "minorGridlines").is_empty();
        node.major_tick_mark = Self::child_val_str(ax, "majorTickMark");
        node.minor_tick_mark = Self::child_val_str(ax, "minorTickMark");
        node.tick_label_position = Self::child_val_str(ax, "tickLblPos");
        node.crosses = Self::child_val_str(ax, "crosses");
        node.crosses_at = Self::child_val_f64(ax, "crossesAt");
        node.cross_between = Self::child_val_str(ax, "crossBetween");
        node.major_unit = Self::child_val_f64(ax, "majorUnit");
        node.minor_unit = Self::child_val_f64(ax, "minorUnit");
        node.auto = Self::child_val_bool(ax, "auto");
        node.label_alignment = Self::child_val_str(ax, "lblAlgn");
        node.label_offset = Self::child_val_u32(ax, "lblOffset");
        node.no_multi_level_labels = Self::child_val_bool(ax, "noMultiLvlLbl");
        node
    }

    pub(crate) fn parse_chart_legend(legend: roxmltree::Node) -> ChartLegendNode {
        let mut node = ChartLegendNode {
            position: Self::child_val_str(legend, "legendPos"),
            overlay: Self::child_val_bool(legend, "overlay"),
            deleted_entries: Vec::new(),
        };
        for entry in Self::c_children(legend, "legendEntry") {
            let idx = Self::child_val_u32(entry, "idx");
            let delete = Self::child_val_bool(entry, "delete").unwrap_or(false);
            if let (Some(idx), true) = (idx, delete) {
                node.deleted_entries.push(idx);
            }
        }
        node
    }
}

//! `xl/charts/*` (ORM-06: DrawingML chart XML emission helpers).

use crate::model::*;

use crate::serializer::escape_xml;

// --- ORM-06: DrawingML chart XML emission helpers ---

/// Render an f64 the way OOXML caches store numbers (no trailing `.0`).
pub(crate) fn chart_num_str(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}

/// `<c:<name> val="<bool>"/>` at the given indent.
pub(crate) fn push_chart_bool(xml: &mut String, indent: usize, name: &str, v: bool) {
    push_chart_str(xml, indent, name, if v { "1" } else { "0" });
}

/// `<c:<name> val="<text>"/>` at the given indent.
pub(crate) fn push_chart_str(xml: &mut String, indent: usize, name: &str, v: &str) {
    let pad = " ".repeat(indent * 2);
    xml.push_str(&format!("\n{}<c:{} val=\"{}\"/>", pad, name, escape_xml(v)));
}

/// `<c:<name> val="<number>"/>` at the given indent.
pub(crate) fn push_chart_num(xml: &mut String, indent: usize, name: &str, v: f64) {
    let pad = " ".repeat(indent * 2);
    xml.push_str(&format!(
        "\n{}<c:{} val=\"{}\"/>",
        pad,
        name,
        chart_num_str(v)
    ));
}

/// A `c:title` with a rich text body (or an auto-title marker when the
/// title text is absent).
pub(crate) fn push_chart_title(xml: &mut String, indent: usize, title: &ChartTitleNode) {
    let pad = " ".repeat(indent * 2);
    xml.push_str(&format!("\n{}<c:title>", pad));
    if title.ref_formula.is_some() || title.text.is_some() {
        xml.push_str("\n    <c:tx>");
        if let Some(ref formula) = title.ref_formula {
            xml.push_str(&format!(
                "\n      <c:strRef>\n        <c:f>{}</c:f>\n        <c:strCache>\n          <c:ptCount val=\"1\"/>\n          <c:pt idx=\"0\"><c:v>{}</c:v></c:pt>\n        </c:strCache>\n      </c:strRef>",
                escape_xml(formula),
                escape_xml(title.text.as_deref().unwrap_or(""))
            ));
        } else {
            xml.push_str(&format!(
                "\n      <c:rich>\n        <a:bodyPr/>\n        <a:lstStyle/>\n        <a:p>\n          <a:r>\n            <a:t>{}</a:t>\n          </a:r>\n        </a:p>\n      </c:rich>",
                escape_xml(title.text.as_deref().unwrap_or(""))
            ));
        }
        xml.push_str("\n    </c:tx>");
    }
    if let Some(v) = title.overlay {
        push_chart_bool(xml, indent + 1, "overlay", v);
    }
    xml.push_str(&format!("\n{}</c:title>", pad));
}

/// A solid `c:spPr` carrying the series fill and/or line color.
pub(crate) fn push_chart_sp_pr(
    xml: &mut String,
    indent: usize,
    fill: &Option<String>,
    line: &Option<String>,
) {
    if fill.is_none() && line.is_none() {
        return;
    }
    let pad = " ".repeat(indent * 2);
    xml.push_str(&format!("\n{}<c:spPr>", pad));
    if let Some(ref color) = fill {
        xml.push_str(&format!(
            "\n    <a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
            escape_xml(color)
        ));
    }
    if let Some(ref color) = line {
        xml.push_str(&format!(
            "\n    <a:ln>\n      <a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>\n    </a:ln>",
            escape_xml(color)
        ));
    }
    xml.push_str(&format!("\n{}</c:spPr>", pad));
}

/// A `c:dLbls` block in schema order.
pub(crate) fn push_chart_dlbls(xml: &mut String, indent: usize, dlbls: &ChartDLbls) {
    let pad = " ".repeat(indent * 2);
    if dlbls.deleted {
        push_chart_bool(xml, indent, "delete", true);
        return;
    }
    xml.push_str(&format!("\n{}<c:dLbls>", pad));
    if let Some(ref code) = dlbls.number_format {
        let linked = if dlbls.source_linked == Some(true) {
            "1"
        } else {
            "0"
        };
        xml.push_str(&format!(
            "\n    <c:numFmt formatCode=\"{}\" sourceLinked=\"{}\"/>",
            escape_xml(code),
            linked
        ));
    }
    if let Some(ref pos) = dlbls.position {
        push_chart_str(xml, indent + 1, "dLblPos", pos);
    }
    push_chart_bool(xml, indent + 1, "showLegendKey", dlbls.show_legend_key);
    push_chart_bool(xml, indent + 1, "showVal", dlbls.show_val);
    push_chart_bool(xml, indent + 1, "showCatName", dlbls.show_cat_name);
    push_chart_bool(xml, indent + 1, "showSerName", dlbls.show_ser_name);
    push_chart_bool(xml, indent + 1, "showPercent", dlbls.show_percent);
    push_chart_bool(xml, indent + 1, "showBubbleSize", dlbls.show_bubble_size);
    xml.push_str(&format!("\n{}</c:dLbls>", pad));
}

/// The cached points of a `c:strCache` / `c:numCache` body.
pub(crate) fn push_chart_cache_points(
    xml: &mut String,
    indent: usize,
    points: &[ChartStrPt],
    values: &[ChartNumPt],
) {
    let pad = " ".repeat(indent * 2);
    // Interleave string and numeric points by their idx so both caches
    // render through one ordered loop.
    let mut idx = 0u32;
    loop {
        let str_pt = points.iter().find(|p| p.idx == idx);
        let num_pt = values.iter().find(|p| p.idx == idx);
        if str_pt.is_none() && num_pt.is_none() {
            break;
        }
        if let Some(pt) = str_pt {
            match pt.value {
                Some(ref v) => xml.push_str(&format!(
                    "\n{}<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                    pad,
                    pt.idx,
                    escape_xml(v)
                )),
                None => xml.push_str(&format!("\n{}<c:pt idx=\"{}\"/>", pad, pt.idx)),
            }
        } else if let Some(pt) = num_pt {
            match pt.value {
                Some(v) => xml.push_str(&format!(
                    "\n{}<c:pt idx=\"{}\"><c:v>{}</c:v></c:pt>",
                    pad,
                    pt.idx,
                    chart_num_str(v)
                )),
                None => xml.push_str(&format!("\n{}<c:pt idx=\"{}\"/>", pad, pt.idx)),
            }
        }
        idx += 1;
    }
}

/// The `c:strCache` / `c:numCache` element body (formatCode, ptCount, pts).
pub(crate) fn push_chart_cache(
    xml: &mut String,
    indent: usize,
    cache_name: &str,
    format_code: &Option<String>,
    pt_count: &Option<u32>,
    points: &[ChartStrPt],
    values: &[ChartNumPt],
) {
    let pad = " ".repeat(indent * 2);
    xml.push_str(&format!("\n{}<{}>", pad, cache_name));
    if let Some(ref code) = format_code {
        xml.push_str(&format!(
            "\n    <c:formatCode>{}</c:formatCode>",
            escape_xml(code)
        ));
    }
    if let Some(count) = pt_count {
        xml.push_str(&format!("\n    <c:ptCount val=\"{}\"/>", count));
    }
    push_chart_cache_points(xml, indent + 1, points, values);
    xml.push_str(&format!("\n{}</{}>", pad, cache_name));
}

/// A `c:cat` data source: strRef/numRef/multiLvlStrRef for ranges and
/// strLit/numLit for literals (chosen from the parsed shape).
pub(crate) fn push_chart_categories(xml: &mut String, indent: usize, cat: &ChartCategories) {
    let pad = " ".repeat(indent * 2);
    let numeric = cat.format_code.is_some();
    xml.push_str(&format!("\n{}<c:cat>", pad));
    match (&cat.formula, cat.multi_level) {
        (Some(formula), true) => {
            xml.push_str(&format!(
                "\n    <c:multiLvlStrRef>\n      <c:f>{}</c:f>",
                escape_xml(formula)
            ));
            push_chart_cache(
                xml,
                3,
                "c:multiLvlStrCache",
                &None,
                &cat.pt_count,
                &cat.points,
                &[],
            );
            xml.push_str("\n    </c:multiLvlStrRef>");
        }
        (Some(formula), false) if numeric => {
            xml.push_str(&format!(
                "\n    <c:numRef>\n      <c:f>{}</c:f>",
                escape_xml(formula)
            ));
            push_chart_cache(
                xml,
                3,
                "c:numCache",
                &cat.format_code,
                &cat.pt_count,
                &cat.points,
                &[],
            );
            xml.push_str("\n    </c:numRef>");
        }
        (Some(formula), false) => {
            xml.push_str(&format!(
                "\n    <c:strRef>\n      <c:f>{}</c:f>",
                escape_xml(formula)
            ));
            push_chart_cache(xml, 3, "c:strCache", &None, &cat.pt_count, &cat.points, &[]);
            xml.push_str("\n    </c:strRef>");
        }
        (None, _) if numeric => {
            push_chart_cache(
                xml,
                2,
                "c:numLit",
                &cat.format_code,
                &cat.pt_count,
                &cat.points,
                &[],
            );
        }
        (None, _) => {
            push_chart_cache(xml, 2, "c:strLit", &None, &cat.pt_count, &cat.points, &[]);
        }
    }
    xml.push_str(&format!("\n{}</c:cat>", pad));
}

/// A numeric data source (`c:val`, `c:xVal`, `c:yVal`, `c:bubbleSize`).
pub(crate) fn push_chart_num_data(
    xml: &mut String,
    indent: usize,
    element: &str,
    data: &ChartNumData,
) {
    let pad = " ".repeat(indent * 2);
    xml.push_str(&format!("\n{}<c:{}>", pad, element));
    let str_points: Vec<ChartStrPt> = Vec::new();
    if let Some(ref formula) = data.formula {
        xml.push_str(&format!(
            "\n    <c:numRef>\n      <c:f>{}</c:f>",
            escape_xml(formula)
        ));
        push_chart_cache(
            xml,
            3,
            "c:numCache",
            &data.format_code,
            &data.pt_count,
            &str_points,
            &data.points,
        );
        xml.push_str("\n    </c:numRef>");
    } else {
        push_chart_cache(
            xml,
            2,
            "c:numLit",
            &data.format_code,
            &data.pt_count,
            &str_points,
            &data.points,
        );
    }
    xml.push_str(&format!("\n{}</c:{}>", pad, element));
}

/// One `c:ser` in schema order for its plot kind.
pub(crate) fn push_chart_series(
    xml: &mut String,
    indent: usize,
    plot: &ChartPlot,
    ser: &ChartSeries,
) {
    let pad = " ".repeat(indent * 2);
    let shows_marker = matches!(
        plot.kind,
        ChartPlotKind::Line | ChartPlotKind::Scatter | ChartPlotKind::Radar
    );
    let scatter_like = matches!(plot.kind, ChartPlotKind::Scatter | ChartPlotKind::Bubble);
    xml.push_str(&format!("\n{}<c:ser>", pad));
    push_chart_num(xml, indent + 1, "idx", f64::from(ser.idx));
    push_chart_num(xml, indent + 1, "order", f64::from(ser.order));
    if ser.name.is_some() || ser.name_formula.is_some() {
        xml.push_str("\n    <c:tx>");
        if let Some(ref formula) = ser.name_formula {
            xml.push_str(&format!(
                "\n      <c:strRef>\n        <c:f>{}</c:f>\n        <c:strCache>\n          <c:ptCount val=\"1\"/>\n          <c:pt idx=\"0\"><c:v>{}</c:v></c:pt>\n        </c:strCache>\n      </c:strRef>",
                escape_xml(formula),
                escape_xml(ser.name.as_deref().unwrap_or(""))
            ));
        } else {
            xml.push_str(&format!(
                "\n      <c:v>{}</c:v>",
                escape_xml(ser.name.as_deref().unwrap_or(""))
            ));
        }
        xml.push_str("\n    </c:tx>");
    }
    push_chart_sp_pr(xml, indent + 1, &ser.fill_color, &ser.line_color);
    if shows_marker {
        if let Some(ref marker) = ser.marker {
            xml.push_str("\n    <c:marker>");
            if let Some(ref symbol) = marker.symbol {
                push_chart_str(xml, 3, "symbol", symbol);
            }
            if let Some(size) = marker.size {
                push_chart_num(xml, 3, "size", f64::from(size));
            }
            if let Some(ref color) = marker.fill_color {
                xml.push_str(&format!(
                    "\n      <c:spPr><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></c:spPr>",
                    escape_xml(color)
                ));
            }
            xml.push_str("\n    </c:marker>");
        }
    }
    if let Some(ref dlbls) = ser.d_lbls {
        push_chart_dlbls(xml, indent + 1, dlbls);
    }
    for tl in &ser.trendlines {
        xml.push_str(&format!("\n{}  <c:trendline>", pad));
        if let Some(ref name) = tl.name {
            push_chart_str(xml, indent + 2, "name", name);
        }
        push_chart_str(xml, indent + 2, "trendlineType", &tl.trendline_type);
        if let Some(order) = tl.order {
            push_chart_num(xml, indent + 2, "order", f64::from(order));
        }
        if let Some(period) = tl.period {
            push_chart_num(xml, indent + 2, "period", f64::from(period));
        }
        if let Some(v) = tl.forward {
            push_chart_num(xml, indent + 2, "forward", v);
        }
        if let Some(v) = tl.backward {
            push_chart_num(xml, indent + 2, "backward", v);
        }
        if let Some(v) = tl.intercept {
            push_chart_num(xml, indent + 2, "intercept", v);
        }
        if tl.disp_r_sq {
            push_chart_bool(xml, indent + 2, "dispRSqr", true);
        }
        if tl.disp_eq {
            push_chart_bool(xml, indent + 2, "dispEq", true);
        }
        xml.push_str(&format!("\n{}  </c:trendline>", pad));
    }
    for eb in &ser.error_bars {
        xml.push_str(&format!("\n{}  <c:errBars>", pad));
        push_chart_str(xml, indent + 2, "errDir", &eb.direction);
        push_chart_str(xml, indent + 2, "errBarType", &eb.err_bar_type);
        push_chart_str(xml, indent + 2, "errValType", &eb.err_val_type);
        if eb.no_end_cap {
            push_chart_bool(xml, indent + 2, "noEndCap", true);
        }
        if let Some(v) = eb.value {
            xml.push_str(&format!(
                "\n{}    <c:val>\n{}      <c:numLit>\n{}        <c:formatCode>General</c:formatCode>\n{}        <c:ptCount val=\"1\"/>\n{}        <c:pt idx=\"0\"><c:v>{}</c:v></c:pt>\n{}      </c:numLit>\n{}    </c:val>",
                pad, pad, pad, pad, pad,
                chart_num_str(v),
                pad, pad
            ));
        }
        xml.push_str(&format!("\n{}  </c:errBars>", pad));
    }
    if let Some(ref cat) = ser.categories {
        push_chart_categories(xml, indent + 1, cat);
    }
    if let Some(ref values) = ser.values {
        push_chart_num_data(xml, indent + 1, "val", values);
    }
    if scatter_like {
        if let Some(ref x) = ser.x_values {
            push_chart_num_data(xml, indent + 1, "xVal", x);
        }
        if let Some(ref y) = ser.y_values {
            push_chart_num_data(xml, indent + 1, "yVal", y);
        }
    }
    if let Some(ref sizes) = ser.bubble_sizes {
        push_chart_num_data(xml, indent + 1, "bubbleSize", sizes);
    }
    if let Some(v) = ser.bubble3_d {
        push_chart_bool(xml, indent + 1, "bubble3D", v);
    }
    if let Some(v) = ser.smooth {
        push_chart_bool(xml, indent + 1, "smooth", v);
    }
    xml.push_str(&format!("\n{}</c:ser>", pad));
}

/// One plot group (`c:barChart`, `c:lineChart`, …) in schema order.
pub(crate) fn push_chart_plot(xml: &mut String, plot: &ChartPlot) {
    let element = plot.element_name();
    xml.push_str(&format!("\n      <c:{}>", element));
    match plot.kind {
        ChartPlotKind::Bar | ChartPlotKind::Column => {
            push_chart_str(xml, 4, "barDir", plot.bar_dir_attr().unwrap_or("bar"));
        }
        ChartPlotKind::OfPie => {
            if let Some(ref t) = plot.of_pie_type {
                push_chart_str(xml, 4, "ofPieType", t);
            }
        }
        ChartPlotKind::Radar => {
            push_chart_str(
                xml,
                4,
                "radarStyle",
                plot.radar_style.as_deref().unwrap_or("standard"),
            );
        }
        ChartPlotKind::Scatter => {
            push_chart_str(
                xml,
                4,
                "scatterStyle",
                plot.scatter_style.as_deref().unwrap_or("lineMarker"),
            );
        }
        _ => {}
    }
    if let Some(ref grouping) = plot.grouping {
        push_chart_str(xml, 4, "grouping", grouping);
    }
    if let Some(v) = plot.vary_colors {
        push_chart_bool(xml, 4, "varyColors", v);
    }
    for ser in &plot.series {
        push_chart_series(xml, 3, plot, ser);
    }
    if let Some(ref dlbls) = plot.d_lbls {
        push_chart_dlbls(xml, 3, dlbls);
    }
    if let Some(v) = plot.gap_width {
        push_chart_num(xml, 3, "gapWidth", f64::from(v));
    }
    if let Some(v) = plot.overlap {
        xml.push_str(&format!("\n        <c:overlap val=\"{}\"/>", v));
    }
    if let Some(v) = plot.first_slice_ang {
        push_chart_num(xml, 3, "firstSliceAng", f64::from(v));
    }
    if let Some(v) = plot.hole_size {
        push_chart_num(xml, 3, "holeSize", f64::from(v));
    }
    if plot.ser_lines == Some(true) {
        xml.push_str("\n        <c:serLines/>");
    }
    // X-CHART3-WIRE: the line plot's up/down bars (CT_LineChart: … hiLowLines, upDownBars, marker …).
    if let Some(v) = plot.up_down_bars {
        if v {
            xml.push_str("\n        <c:upDownBars>");
            push_chart_num(xml, 4, "gapWidth", 150.0);
            xml.push_str("\n        </c:upDownBars>");
        }
    }
    if plot.marker == Some(true) {
        push_chart_bool(xml, 3, "marker", true);
    }
    if plot.smooth == Some(true) {
        push_chart_bool(xml, 3, "smooth", true);
    }
    if let Some(v) = plot.bubble3_d {
        push_chart_bool(xml, 3, "bubble3D", v);
    }
    for ax_id in &plot.ax_ids {
        push_chart_num(xml, 3, "axId", f64::from(*ax_id));
    }
    xml.push_str(&format!("\n      </c:{}>", element));
}

/// One axis (`c:catAx` / `c:valAx` / `c:dateAx` / `c:serAx`).
pub(crate) fn push_chart_axis(xml: &mut String, axis: &ChartAxis) {
    let element = match axis.kind {
        ChartAxisKind::Category => "catAx",
        ChartAxisKind::Value => "valAx",
        ChartAxisKind::Date => "dateAx",
        ChartAxisKind::Series => "serAx",
    };
    xml.push_str(&format!("\n      <c:{}>", element));
    push_chart_num(xml, 4, "axId", f64::from(axis.ax_id));
    xml.push_str("\n        <c:scaling>");
    if let Some(v) = axis.scaling.log_base {
        push_chart_num(xml, 5, "logBase", v);
    }
    if let Some(ref o) = axis.scaling.orientation {
        push_chart_str(xml, 5, "orientation", o);
    }
    if let Some(v) = axis.scaling.max {
        push_chart_num(xml, 5, "max", v);
    }
    if let Some(v) = axis.scaling.min {
        push_chart_num(xml, 5, "min", v);
    }
    xml.push_str("\n        </c:scaling>");
    if let Some(v) = axis.delete {
        push_chart_bool(xml, 4, "delete", v);
    }
    if let Some(ref pos) = axis.ax_pos {
        push_chart_str(xml, 4, "axPos", pos);
    }
    if axis.major_gridlines {
        xml.push_str("\n        <c:majorGridlines/>");
    }
    if axis.minor_gridlines {
        xml.push_str("\n        <c:minorGridlines/>");
    }
    if let Some(ref title) = axis.title {
        push_chart_title(
            xml,
            4,
            &ChartTitleNode {
                text: Some(title.clone()),
                ref_formula: None,
                overlay: Some(false),
            },
        );
    }
    if let Some(ref code) = axis.number_format {
        let linked = if axis.number_format_source_linked == Some(true) {
            "1"
        } else {
            "0"
        };
        xml.push_str(&format!(
            "\n        <c:numFmt formatCode=\"{}\" sourceLinked=\"{}\"/>",
            escape_xml(code),
            linked
        ));
    }
    if let Some(ref mark) = axis.major_tick_mark {
        push_chart_str(xml, 4, "majorTickMark", mark);
    }
    if let Some(ref mark) = axis.minor_tick_mark {
        push_chart_str(xml, 4, "minorTickMark", mark);
    }
    if let Some(ref pos) = axis.tick_label_position {
        push_chart_str(xml, 4, "tickLblPos", pos);
    }
    push_chart_num(xml, 4, "crossAx", f64::from(axis.cross_ax));
    if let Some(ref crosses) = axis.crosses {
        push_chart_str(xml, 4, "crosses", crosses);
    }
    if let Some(v) = axis.crosses_at {
        push_chart_num(xml, 4, "crossesAt", v);
    }
    if let Some(ref v) = axis.cross_between {
        push_chart_str(xml, 4, "crossBetween", v);
    }
    if let Some(v) = axis.major_unit {
        push_chart_num(xml, 4, "majorUnit", v);
    }
    if let Some(v) = axis.minor_unit {
        push_chart_num(xml, 4, "minorUnit", v);
    }
    if let Some(v) = axis.auto {
        push_chart_bool(xml, 4, "auto", v);
    }
    if let Some(ref v) = axis.label_alignment {
        push_chart_str(xml, 4, "lblAlgn", v);
    }
    if let Some(v) = axis.label_offset {
        push_chart_num(xml, 4, "lblOffset", f64::from(v));
    }
    if let Some(v) = axis.no_multi_level_labels {
        push_chart_bool(xml, 4, "noMultiLvlLbl", v);
    }
    xml.push_str(&format!("\n      </c:{}>", element));
}

/// A chart print-settings header/footer (`s:` spreadsheetml namespace).
pub(crate) fn push_chart_header_footer(xml: &mut String, hf: &XlsxHeaderFooter) {
    xml.push_str("\n    <s:headerFooter");
    if hf.different_odd_even {
        xml.push_str(" differentOddEven=\"1\"");
    }
    if hf.different_first {
        xml.push_str(" differentFirst=\"1\"");
    }
    xml.push('>');
    for (name, text) in [
        ("oddHeader", &hf.odd_header),
        ("oddFooter", &hf.odd_footer),
        ("evenHeader", &hf.even_header),
        ("evenFooter", &hf.even_footer),
        ("firstHeader", &hf.first_header),
        ("firstFooter", &hf.first_footer),
    ] {
        if let Some(t) = text {
            xml.push_str(&format!(
                "\n      <s:{}>{}</s:{}>",
                name,
                escape_xml(t),
                name
            ));
        }
    }
    xml.push_str("\n    </s:headerFooter>");
}

// ── X-CHART3-WIRE: the word document path — `DocxBody::charts` → `word/charts/chartN.xml` ─────
//
// The xlsx lane's machinery above (c:ser / c:cat / c:val, c:dLbls, c:trendline, c:errBars, the
// axes, c:legend) writes the word carrier's chart too. What the DrawingML chart schema has NO
// slot for on the chart's plot kind — or cannot carry in its attribute ranges — rides in a
// `c:extLst` extension (the extension list every consumer ignores by contract: Word renders
// the chart from the schema elements alone, a reload restores the carrier verbatim):
//
// * a HIDDEN title's text (`show_title` off writes no `c:title`; the text stays in the carrier)
//   and a HIDDEN axis title's text (`show_axis_titles` off writes no axis `c:title`);
// * `show_percent` while the data labels are off (CT_DLbls is `c:delete` OR the show* group);
// * `gap_width` on a non-bar plot (only CT_BarChart has `c:gapWidth`);
// * `show_up_down_bars` on a non-line plot (only CT_LineChart has `c:upDownBars`);
// * the string category labels of a scatter plot (CT_ScatterSer has `c:xVal`, never `c:cat`:
//   the x values written are the 0-based point indices);
// * the session's exact 3-D angles (`c:view3D` has no `c:rotZ` and narrows the ranges: it
//   carries the same view normalized — angles mod 360, perspective capped at 120).
//
// A chart WITHOUT the extension (a foreign chart) reads through the schema projection
// (`word_chart_from_space` in the parser) — never a guess where the schema is silent. NAMED
// DEFERRALS, never faked: chart styling / colours (`c:spPr` — the carrier has none), the
// embedded workbook (`c:externalData` — the session's data is literal `c:strLit` / `c:numLit`),
// `combo` as a two-plot chart (the carrier holds one kind for every series, so a combo is
// written as the column plot the renderer draws it as, and reads back as `column`).

/// The plot group of a carrier's gallery kind: "bar" → horizontal bars, "line", "pie",
/// "area", "scatter"; "column", "combo" and anything else → the column plot (the gallery's
/// default — the renderer draws a combo as its column base).
pub(crate) fn word_plot_kind(chart_type: &str) -> ChartPlotKind {
    match chart_type {
        "bar" => ChartPlotKind::Bar,
        "line" => ChartPlotKind::Line,
        "pie" => ChartPlotKind::Pie,
        "area" => ChartPlotKind::Area,
        "scatter" => ChartPlotKind::Scatter,
        _ => ChartPlotKind::Column,
    }
}

/// The carrier's legend token → the schema's `c:legendPos`.
fn word_legend_pos(position: &str) -> &'static str {
    match position {
        "top" => "t",
        "bottom" => "b",
        "left" => "l",
        _ => "r",
    }
}

/// The carrier's plot group: every series with its literal name / categories / values, the
/// per-series trendline and error bars, the plot-level data labels (a deleted `c:dLbls` when
/// the labels are off — explicit, as Word writes), the gap width where the kind has a slot.
fn word_chart_plot(chart: &DocxChart) -> ChartPlot {
    let kind = word_plot_kind(&chart.chart_type);
    let scatter = kind == ChartPlotKind::Scatter;
    let bar = matches!(kind, ChartPlotKind::Bar | ChartPlotKind::Column);
    let line = kind == ChartPlotKind::Line;
    let pie = kind == ChartPlotKind::Pie;
    let categories = ChartCategories {
        pt_count: Some(chart.categories.len() as u32),
        points: chart
            .categories
            .iter()
            .enumerate()
            .map(|(i, c)| ChartStrPt {
                idx: i as u32,
                value: Some(c.clone()),
            })
            .collect(),
        ..Default::default()
    };
    let num_data = |values: &[f64]| ChartNumData {
        format_code: Some("General".to_string()),
        pt_count: Some(values.len() as u32),
        points: values
            .iter()
            .enumerate()
            .map(|(i, v)| ChartNumPt {
                idx: i as u32,
                value: Some(*v),
            })
            .collect(),
        ..Default::default()
    };
    let series: Vec<ChartSeries> = chart
        .series
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let indices: Vec<f64> = (0..s.values.len()).map(|n| n as f64).collect();
            ChartSeries {
                idx: i as u32,
                order: i as u32,
                name: Some(s.name.clone()),
                categories: if scatter {
                    None
                } else {
                    Some(categories.clone())
                },
                values: if scatter {
                    None
                } else {
                    Some(num_data(&s.values))
                },
                x_values: scatter.then(|| num_data(&indices)),
                y_values: scatter.then(|| num_data(&s.values)),
                // One linear trendline / one standard-error y error bar per series (Word's
                // defaults for Add Chart Element ▸ Trendline / Error Bars).
                trendlines: if chart.show_trendline {
                    vec![ChartTrendline {
                        trendline_type: "linear".to_string(),
                        ..Default::default()
                    }]
                } else {
                    Vec::new()
                },
                error_bars: if chart.show_error_bars {
                    vec![ChartErrBar {
                        direction: "y".to_string(),
                        err_bar_type: "both".to_string(),
                        err_val_type: "stdErr".to_string(),
                        no_end_cap: false,
                        value: None,
                    }]
                } else {
                    Vec::new()
                },
                ..Default::default()
            }
        })
        .collect();
    ChartPlot {
        kind,
        grouping: if pie || scatter {
            None
        } else {
            Some("clustered".to_string())
        },
        vary_colors: Some(pie),
        series,
        d_lbls: Some(if chart.show_data_labels {
            ChartDLbls {
                show_val: true,
                show_percent: chart.show_percent,
                ..Default::default()
            }
        } else {
            ChartDLbls {
                deleted: true,
                ..Default::default()
            }
        }),
        // c:gapWidth is CT_BarChart's alone; the other kinds' gap width rides the extension.
        gap_width: bar.then_some(chart.gap_width),
        // c:upDownBars is CT_LineChart's alone.
        up_down_bars: if line {
            Some(chart.show_up_down_bars)
        } else {
            None
        },
        // A pie plot has no c:axId; every other plot is drawn against the two axes below.
        ax_ids: if pie { Vec::new() } else { vec![1, 2] },
        ..Default::default()
    }
}

/// The carrier's two axes — the category axis titled with `axis_title` (Word's placeholder
/// when the text is empty), the value axis titled with the placeholder — each titled only
/// while `show_axis_titles` is on, each deleted while `show_axes` is off. A scatter plot's
/// x axis is a value axis (CT_ScatterChart is drawn against two `c:valAx`). The axes are
/// written for every kind (a pie's carrier still holds the flags and the text; the pie
// simply ignores unreferenced axes).
fn word_chart_axes(chart: &DocxChart, plot: &ChartPlot) -> Vec<ChartAxis> {
    let kind = &plot.kind;
    let placeholder = AXIS_TITLE_PLACEHOLDER.to_string();
    let category_title = if chart.axis_title.is_empty() {
        placeholder.clone()
    } else {
        chart.axis_title.clone()
    };
    let axis =
        |kind: ChartAxisKind, ax_id: u32, cross_ax: u32, ax_pos: &str, title: String| ChartAxis {
            kind,
            ax_id,
            cross_ax,
            delete: Some(!chart.show_axes),
            ax_pos: Some(ax_pos.to_string()),
            title: chart.show_axis_titles.then_some(title),
            major_tick_mark: Some("out".to_string()),
            minor_tick_mark: Some("none".to_string()),
            tick_label_position: Some("nextTo".to_string()),
            ..Default::default()
        };
    let x_kind = if *kind == ChartPlotKind::Scatter {
        ChartAxisKind::Value
    } else {
        ChartAxisKind::Category
    };
    vec![
        axis(x_kind, 1, 2, "b", category_title),
        axis(ChartAxisKind::Value, 2, 1, "l", placeholder),
    ]
}

/// `word/charts/chartN.xml` for one [`DocxChart`]: the `c:chartSpace` Word draws (title, the
/// 3-D view, the plot area with its plot group and axes, the legend) plus the carrier
/// extension — the whole of the xlsx lane's `c:chart` shape, in ECMA-376 schema order.
pub(crate) fn build_word_chart_xml(chart: &DocxChart) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
              xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    );
    push_chart_bool(&mut xml, 1, "roundedCorners", false);
    xml.push_str("\n  <c:chart>");
    if chart.show_title {
        push_chart_title(
            &mut xml,
            2,
            &ChartTitleNode {
                text: Some(chart.title.clone()),
                ref_formula: None,
                overlay: Some(false),
            },
        );
    } else {
        push_chart_bool(&mut xml, 2, "autoTitleDeleted", true);
    }
    // c:view3D: the same view, normalized to the schema's ranges; the exact angles ride the
    // extension below. A flat chart (all zero) omits the element, as Word does.
    if chart.rotation != DocxChartRotation::default() {
        let norm = |v: i32| v.rem_euclid(360);
        let r = &chart.rotation;
        xml.push_str("\n    <c:view3D>");
        push_chart_num(&mut xml, 3, "rotX", f64::from(norm(r.rot_x)));
        push_chart_num(&mut xml, 3, "rotY", f64::from(norm(r.rot_y)));
        // Right-angle axes and a perspective view exclude each other.
        push_chart_bool(&mut xml, 3, "rAngAx", r.perspective == 0);
        push_chart_num(
            &mut xml,
            3,
            "perspective",
            f64::from(r.perspective.clamp(0, 120)),
        );
        xml.push_str("\n    </c:view3D>");
    }
    let plot = word_chart_plot(chart);
    xml.push_str("\n    <c:plotArea>");
    xml.push_str("\n      <c:layout/>");
    push_chart_plot(&mut xml, &plot);
    for axis in word_chart_axes(chart, &plot) {
        push_chart_axis(&mut xml, &axis);
    }
    xml.push_str("\n    </c:plotArea>");
    if chart.show_legend {
        xml.push_str("\n    <c:legend>");
        push_chart_str(
            &mut xml,
            3,
            "legendPos",
            word_legend_pos(&chart.legend_position),
        );
        push_chart_bool(&mut xml, 3, "overlay", false);
        xml.push_str("\n    </c:legend>");
    }
    push_chart_bool(&mut xml, 2, "plotVisOnly", true);
    xml.push_str("\n  </c:chart>");

    // The carrier extension (see the module note above): the fields the schema cannot carry.
    let cats: Vec<String> = chart
        .categories
        .iter()
        .map(|c| format!("<wo:cat>{}</wo:cat>", escape_xml(c)))
        .collect();
    xml.push_str(&format!(
        r#"  <c:extLst>
    <c:ext uri="{uri}">
      <wo:carrier xmlns:wo="{ns}" title="{title}" axisTitle="{axis_title}" gapWidth="{gap}" upDownBars="{up_down}" showPercent="{percent}" rotX="{rot_x}" rotY="{rot_y}" rotZ="{rot_z}" persp="{persp}">{cats}</wo:carrier>
    </c:ext>
  </c:extLst>
</c:chartSpace>"#,
        uri = WO_CHART3_EXT_URI,
        ns = WO_CHART3_NS,
        title = escape_xml(&chart.title),
        axis_title = escape_xml(&chart.axis_title),
        gap = chart.gap_width,
        up_down = u8::from(chart.show_up_down_bars),
        percent = u8::from(chart.show_percent),
        rot_x = chart.rotation.rot_x,
        rot_y = chart.rotation.rot_y,
        rot_z = chart.rotation.rot_z,
        persp = chart.rotation.perspective,
        cats = cats.concat(),
    ));
    xml
}

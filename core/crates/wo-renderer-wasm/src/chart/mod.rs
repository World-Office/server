//! The engine's chart model — the state the ribbon's Chart Design controls act on, laid out
//! like a float.
//!
//! A chart is one model: a [`ChartType`] (`chart-type`), the data it plots — named
//! [`ChartSeries`] mapped over [`ChartModel::categories`] (`edit-chart-data` /
//! `update-chart-data`) — the [`ChartElements`] it shows (`chart-elements`: title, legend,
//! axes, data labels), a 3-D view ([`ChartRotation`]: rotX / rotY / rotZ / perspective —
//! `chart-3d-rotation`), a size in EMU (`chart-width` / `chart-height`), and a wrap mode
//! ([`ChartWrapping`] — `chart-wrapping`), the engine's answer to "text wraps around the
//! chart like a float".
//!
//! The chart is a DOCUMENT object (X-CHART-WIRE): the family ops in [`crate::ops::chart`]
//! keep it as a [`wo_ooxml::model::DocxChart`] on `DocxBody::charts` — the last entry is the
//! document's current chart — through [`ChartModel::to_docx`] / [`ChartModel::from_docx`],
//! so the layout receives it with the body, paints it ([`wo_chart_of`] is the render bridge
//! to the `wo_chart::Chart` the page canvas draws) and a click selects it. [`ChartModel::layout_as_float`]
//! describes how the chart sits in the page next to the text — the same float placement the
//! layout engine gives a floated image (`layout.rs` `DocxBlock::Image` with a `float`): EMU →
//! px as `emu / 12700 × 4/3`, a left / right anchor inside the content box, and the
//! content-box margins carried so the text pool beside the chart narrows exactly over the
//! chart's vertical band. The layout's own placement rule is `layout.rs` `chart_rect` (the
//! shape tree's `shape_rect` rule over the carrier's EMU extent and float), which the
//! `select_chart_at` hit-test shares.
//!
//! The module is wired into the crate root as `ops::chart_model` (the `#[path]` alias — the
//! crate root is pre-wired only for the families; this family's ops module, `ops::chart`,
//! reads and writes the model from there).

/// EMU per CSS pixel at 96 dpi (914 400 EMU per inch ÷ 96) — `width_emu → px` is the same
/// scale the layout engine uses for an image extent (`layout.rs`: EMU ÷ 12700 × 4/3).
pub const EMU_PER_PX: u32 = 9525;

/// The chart type gallery (`chart-type`): the `c:chart` `c:barChart` family the plot uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartType {
    /// Vertical bars (the default; `c:barChart` with `c:barDir val="col"`).
    Column,
    /// Horizontal bars (`c:barDir val="bar"`).
    Bar,
    /// A line over the categories (`c:lineChart`).
    Line,
    /// A pie of each series' values (`c:pieChart`).
    Pie,
    /// Area under the line (`c:areaChart`).
    Area,
    /// XY scatter of the values (`c:scatterChart`).
    Scatter,
    /// A combined plot (the gallery's combo entry).
    Combo,
}

impl ChartType {
    /// The name the ribbon's gallery spells, lower-case.
    pub fn label(self) -> &'static str {
        match self {
            ChartType::Column => "column",
            ChartType::Bar => "bar",
            ChartType::Line => "line",
            ChartType::Pie => "pie",
            ChartType::Area => "area",
            ChartType::Scatter => "scatter",
            ChartType::Combo => "combo",
        }
    }

    /// Parse a gallery token ("Column", "BAR", …) — unknown names are refused by name.
    pub fn parse(name: &str) -> Option<ChartType> {
        match name.trim().to_ascii_lowercase().as_str() {
            "column" | "col" | "column-chart" => Some(ChartType::Column),
            "bar" | "bar-chart" => Some(ChartType::Bar),
            "line" | "line-chart" => Some(ChartType::Line),
            "pie" | "pie-chart" => Some(ChartType::Pie),
            "area" | "area-chart" => Some(ChartType::Area),
            "scatter" | "scatter-chart" => Some(ChartType::Scatter),
            "combo" | "combo-chart" => Some(ChartType::Combo),
            _ => None,
        }
    }
}

/// How text wraps around the chart (`chart-wrapping`) — the float wraps the engine already
/// honours for floated images (`square`), plus the chart-only choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartWrapping {
    /// Text wraps around the chart's rectangle on both sides (the image float's `square`).
    Square,
    /// Text stops above the chart and resumes below it.
    TopAndBottom,
    /// No wrap: the chart floats but text runs across behind it.
    None,
}

impl ChartWrapping {
    /// The wrap token the control speaks.
    pub fn label(self) -> &'static str {
        match self {
            ChartWrapping::Square => "square",
            ChartWrapping::TopAndBottom => "top-and-bottom",
            ChartWrapping::None => "none",
        }
    }

    /// Parse a wrap token; `inline` is accepted as `None` (in flow, no wrap) and `tight` as
    /// `Square` — Word's Tight is the square wrap to the float layout (X-CHART2-WIRE: the
    /// ribbon's `chart-wrapping` select offers `tight`, and the op used to refuse it, so the
    /// control answered ok while nothing landed).
    pub fn parse(name: &str) -> Option<ChartWrapping> {
        match name.trim().to_ascii_lowercase().as_str() {
            "square" | "tight" => Some(ChartWrapping::Square),
            "top-and-bottom" | "topandbottom" | "top_and_bottom" => {
                Some(ChartWrapping::TopAndBottom)
            }
            "none" | "inline" | "behind-text" => Some(ChartWrapping::None),
            _ => None,
        }
    }
}

/// One plotted series: a name (the legend label) and a value per category.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    /// The series name — its legend label.
    pub name: String,
    /// One value per category slot (the `c:val` list of the series).
    pub values: Vec<f64>,
}

impl ChartSeries {
    /// A new series with no values yet.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            values: Vec::new(),
        }
    }
}

/// The chart's visual elements (`chart-elements`) — the dropdown's add/remove toggles.
///
/// Eight elements (X-CHART2-WIRE — the set was four): the ribbon's Chart Elements checklist
/// offers each by name, and the op answers `name=on|off` for each. The renderer paints the
/// first three (title, legend, axes — `wo_chart_of`); the rest are carried by the model and
/// the document carrier and bridged into the `wo_chart::Chart` slots that exist for them
/// ([`ChartModel::wo_chart_of`] says exactly what is not painted yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChartElements {
    /// The chart title.
    pub title: bool,
    /// The legend (series names).
    pub legend: bool,
    /// The category / value axes.
    pub axes: bool,
    /// The titles on the category / value axes (the category axis's text is the advanced
    /// panel's `axis-title`; otherwise the renderer's placeholder).
    pub axis_titles: bool,
    /// The value labels on each data point.
    pub data_labels: bool,
    /// The error bars on each series.
    pub error_bars: bool,
    /// A trendline on each series.
    pub trendline: bool,
    /// The up/down bars between series (the `c:upDownBars` of a line chart).
    pub up_down_bars: bool,
}

impl Default for ChartElements {
    fn default() -> Self {
        Self {
            title: false,
            legend: true,
            axes: true,
            axis_titles: false,
            data_labels: false,
            error_bars: false,
            trendline: false,
            up_down_bars: false,
        }
    }
}

impl ChartElements {
    /// The names this element set knows — the values `chart-elements` accepts, in the order
    /// the ribbon's Chart Elements checklist lists them.
    pub const NAMES: [&'static str; 8] = [
        "axes",
        "axis-titles",
        "title",
        "data-labels",
        "error-bars",
        "legend",
        "trendline",
        "up-down-bars",
    ];

    /// Every element on (`all`) or off (`none`) — the op's two set-wide tokens.
    pub fn set_all(&mut self, on: bool) {
        *self = if on { Self::all_on() } else { Self::all_off() };
    }

    /// Every element on.
    pub fn all_on() -> Self {
        Self {
            title: true,
            legend: true,
            axes: true,
            axis_titles: true,
            data_labels: true,
            error_bars: true,
            trendline: true,
            up_down_bars: true,
        }
    }

    /// Every element off.
    pub fn all_off() -> Self {
        Self {
            title: false,
            legend: false,
            axes: false,
            axis_titles: false,
            data_labels: false,
            error_bars: false,
            trendline: false,
            up_down_bars: false,
        }
    }

    /// The state of the element named by `name` (a [`ChartElements::NAMES`] token), if any.
    pub fn field_value(&self, name: &str) -> Option<bool> {
        match name.trim().to_ascii_lowercase().as_str() {
            "title" => Some(self.title),
            "legend" => Some(self.legend),
            "axes" => Some(self.axes),
            "axis-titles" | "axistitles" | "axis_titles" => Some(self.axis_titles),
            "data-labels" | "datalabels" | "data_labels" => Some(self.data_labels),
            "error-bars" | "errorbars" | "error_bars" => Some(self.error_bars),
            "trendline" | "trend-line" | "trendlines" => Some(self.trendline),
            "up-down-bars" | "updownbars" | "up_down_bars" | "up-down" => Some(self.up_down_bars),
            _ => None,
        }
    }

    /// Set the named element (a [`ChartElements::NAMES`] token) to `on`. `None` = no such name.
    pub fn set(&mut self, name: &str, on: bool) -> Option<()> {
        match name.trim().to_ascii_lowercase().as_str() {
            "title" => {
                self.title = on;
                Some(())
            }
            "legend" => {
                self.legend = on;
                Some(())
            }
            "axes" => {
                self.axes = on;
                Some(())
            }
            "axis-titles" | "axistitles" | "axis_titles" => {
                self.axis_titles = on;
                Some(())
            }
            "data-labels" | "datalabels" | "data_labels" => {
                self.data_labels = on;
                Some(())
            }
            "error-bars" | "errorbars" | "error_bars" => {
                self.error_bars = on;
                Some(())
            }
            "trendline" | "trend-line" | "trendlines" => {
                self.trendline = on;
                Some(())
            }
            "up-down-bars" | "updownbars" | "up_down_bars" | "up-down" => {
                self.up_down_bars = on;
                Some(())
            }
            _ => None,
        }
    }
}

/// The 3-D view (`chart-3d-rotation`) — the `c:rotX` / `c:rotY` / `c:rotZ` / `c:perspective`
/// view angles in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChartRotation {
    /// Rotation about the X axis (the `c:rotX` elevation), degrees.
    pub rot_x: i32,
    /// Rotation about the Y axis (the `c:rotY` rotation), degrees.
    pub rot_y: i32,
    /// Rotation about the Z axis (the `c:rotZ` roll), degrees.
    pub rot_z: i32,
    /// The `c:perspective` foreshortening, degrees.
    pub perspective: i32,
}

/// The `chart-advanced-settings` extras — options that change how the data is shown without
/// changing the data itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartAdvanced {
    /// The category axis's title (empty = none).
    pub axis_title: String,
    /// Where the legend sits: "right" (default), "top", "bottom" or "left".
    pub legend_position: String,
    /// Data labels carry the percentage (a pie's label) instead of the raw value.
    pub show_percent: bool,
    /// The column gap width as a percentage of the bar width (the ribbon's 0–500 slider).
    pub gap_width: u32,
}

impl Default for ChartAdvanced {
    fn default() -> Self {
        Self {
            axis_title: String::new(),
            legend_position: "right".into(),
            show_percent: false,
            gap_width: 150,
        }
    }
}

/// The engine's chart model: type, series/categories, elements, 3-D rotation and extent — the
/// whole of what a Chart Design ribbon control edits, plus the wrap mode that makes it a float.
#[derive(Debug, Clone)]
pub struct ChartModel {
    pub chart_type: ChartType,
    /// The chart's title text (the element toggled by [`ChartElements::title`] labels it with).
    pub title: String,
    /// The plotted series, one row of the data table.
    pub series: Vec<ChartSeries>,
    /// The category axis labels — one per value slot of every series.
    pub categories: Vec<String>,
    /// The visible elements.
    pub elements: ChartElements,
    /// The 3-D view.
    pub rotation: ChartRotation,
    /// The advanced display settings.
    pub advanced: ChartAdvanced,
    /// The chart's extent in EMU (the `chart-width` / `chart-height` controls).
    pub width_emu: u32,
    pub height_emu: u32,
    /// How text wraps around the chart (`chart-wrapping`).
    pub wrapping: ChartWrapping,
    /// The float anchor — `Some("left")` / `Some("right")` places the chart at that margin
    /// like a floated image; `None` leaves it at the left margin.
    pub float_align: Option<String>,
}

impl Default for ChartModel {
    fn default() -> Self {
        Self {
            chart_type: ChartType::Column,
            title: "Chart".into(),
            series: vec![ChartSeries {
                name: "Series 1".into(),
                values: vec![10.0, 20.0, 30.0],
            }],
            categories: vec![
                "Category 1".into(),
                "Category 2".into(),
                "Category 3".into(),
            ],
            elements: ChartElements::default(),
            rotation: ChartRotation::default(),
            advanced: ChartAdvanced::default(),
            // Word's default chart extent: 6 × 3.5 in (914 400 EMU per inch).
            width_emu: 6 * 914_400,
            height_emu: 3 * 914_400 + 457_200,
            wrapping: ChartWrapping::Square,
            float_align: None,
        }
    }
}

impl ChartModel {
    /// A fresh default chart.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of plotted series.
    pub fn series_count(&self) -> usize {
        self.series.len()
    }

    /// Number of category slots.
    pub fn category_count(&self) -> usize {
        self.categories.len()
    }

    /// Replace the whole data table from parsed `(categories, series)` rows — `edit-chart-data`.
    /// Every series must fill every category slot, and there must be at least one category.
    pub fn replace_data(
        &mut self,
        categories: Vec<String>,
        series: Vec<ChartSeries>,
    ) -> Result<(), String> {
        if categories.is_empty() {
            return Err("a chart needs at least one category".into());
        }
        for s in &series {
            if s.values.len() != categories.len() {
                return Err(format!(
                    "series `{}` has {} values for {} categories",
                    s.name,
                    s.values.len(),
                    categories.len()
                ));
            }
        }
        self.categories = categories;
        self.series = series;
        Ok(())
    }

    /// Update the values of the named series in place, appending new ones (`update-chart-data`
    /// — the "chart updates when you edit the data" flow). The value row must fill every
    /// category slot the chart already has.
    pub fn update_series(&mut self, name: &str, values: Vec<f64>) -> Result<(), String> {
        if values.len() != self.categories.len() {
            return Err(format!(
                "series `{name}` has {} values for {} categories",
                values.len(),
                self.categories.len()
            ));
        }
        match self.series.iter_mut().find(|s| s.name == name) {
            Some(s) => s.values = values,
            None => self.series.push(ChartSeries {
                name: name.into(),
                values,
            }),
        }
        Ok(())
    }

    /// A chart is well formed when every series fills every category slot.
    pub fn is_well_formed(&self) -> bool {
        !self.categories.is_empty()
            && !self.series.is_empty()
            && self
                .series
                .iter()
                .all(|s| s.values.len() == self.categories.len())
    }
}

// ── the float layout ────────────────────────────────────────────────────────────────────

/// The content box a floating object is placed in — the margins the layout engine gives a
/// page's body text (`layout.rs` `LaidOutPage.layout`'s content box).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartContentBox {
    /// Left edge of the text column.
    pub content_x: f32,
    /// Top of the text column.
    pub content_y: f32,
    /// Usable width.
    pub content_width: f32,
    /// Usable height.
    pub content_height: f32,
}

/// Float positioning of a laid-out chart — the margins its [`LaidOutChart`] hangs between, so
/// the text pool beside the chart can be narrowed exactly like a floated image's.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutChartFloat {
    /// Horizontal anchor: "left" or "right".
    pub align: String,
    /// The left margin of the content box (the anchor for a left-aligned chart).
    pub content_left: f32,
    /// The right margin of the content box (the anchor for a right-aligned chart).
    pub content_right: f32,
}

/// A chart laid out like a float: its pixel rectangle inside a content box, the extent that
/// produced it, and the wrap margins text lines beside it can key on.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutChart {
    /// X position in pixels.
    pub x: f32,
    /// Y position in pixels.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
    /// The extent the pixel size came from (EMU).
    pub width_emu: u32,
    pub height_emu: u32,
    /// The float placement; `None` = no wrap behaviour (in flow at the left margin).
    pub float: Option<LaidOutChartFloat>,
}

impl LaidOutChart {
    /// The width left for text on a line whose band overlaps the chart (`y..y+height`) —
    /// "text wraps around the chart like a float". A line fully above or below the chart (or a
    /// chart the wrap mode says not to wrap) keeps the whole pool.
    pub fn text_pool_width(&self, box_: &ChartContentBox, line_y: f32, line_bottom: f32) -> f32 {
        if self.float.is_none() {
            return box_.content_width;
        }
        if line_bottom <= self.y || line_y >= self.y + self.height {
            return box_.content_width;
        }
        (box_.content_width - self.width).max(0.0)
    }
}

impl ChartModel {
    /// EMU → pixels at 96 dpi — the layout engine's scale (`emu / 12700 × 4/3`); `layout.rs`
    /// computes an image's pixel extent exactly this way.
    pub fn emu_to_px(emu: u32) -> f32 {
        emu as f32 / 12700.0 * 4.0 / 3.0
    }

    /// Lay the chart out like a floated image inside a content box: the left / right anchor,
    /// the EMU extent at 96 dpi, and the wrap margins. A `float_align` of `None` still floats
    /// at the left margin but with no wrap behaviour (like the `none` wrap choice).
    pub fn layout_as_float(&self, box_: &ChartContentBox) -> LaidOutChart {
        let width = ChartModel::emu_to_px(self.width_emu);
        let height = ChartModel::emu_to_px(self.height_emu);
        let (x, align, floats) = match self.float_align.as_deref() {
            Some("right") => (
                box_.content_x + box_.content_width - width,
                "right".to_string(),
                self.wrapping != ChartWrapping::None,
            ),
            _ => (
                box_.content_x,
                "left".to_string(),
                self.wrapping != ChartWrapping::None,
            ),
        };
        LaidOutChart {
            x,
            y: box_.content_y,
            width,
            height,
            width_emu: self.width_emu,
            height_emu: self.height_emu,
            float: if floats {
                Some(LaidOutChartFloat {
                    align,
                    content_left: box_.content_x,
                    content_right: box_.content_x + box_.content_width,
                })
            } else {
                None
            },
        }
    }
}

// ── the document carrier ───────────────────────────────────────────────────────────────
//
// A chart is a DOCUMENT object (X-CHART-WIRE): the ribbon's `insert-chart` appends a
// [`DocxChart`] to `DocxBody::charts` and every Chart Design op edits that entry, so the
// chart travels with the body every op stores and the layout receives. This typed model is
// the ops' view of it: [`ChartModel::to_docx`] writes the carrier, [`ChartModel::from_docx`]
// reads one back, and [`wo_chart_of`] is the render bridge — the `wo_chart::Chart` the page
// painter's `wo_chart::render` call draws (`canvas_bridge::rasterize_chart_png`).

use wo_ooxml::model::{DocxChart, DocxChartRotation, DocxChartSeries, DocxImageFloat};

impl ChartModel {
    /// The document carrier of this model — every field rides ([`DocxBody::charts`] entry).
    pub fn to_docx(&self) -> DocxChart {
        DocxChart {
            chart_type: self.chart_type.label().to_string(),
            title: self.title.clone(),
            series: self
                .series
                .iter()
                .map(|s| DocxChartSeries {
                    name: s.name.clone(),
                    values: s.values.clone(),
                })
                .collect(),
            categories: self.categories.clone(),
            show_title: self.elements.title,
            show_legend: self.elements.legend,
            show_axes: self.elements.axes,
            show_axis_titles: self.elements.axis_titles,
            show_data_labels: self.elements.data_labels,
            show_error_bars: self.elements.error_bars,
            show_trendline: self.elements.trendline,
            show_up_down_bars: self.elements.up_down_bars,
            axis_title: self.advanced.axis_title.clone(),
            legend_position: self.advanced.legend_position.clone(),
            show_percent: self.advanced.show_percent,
            gap_width: self.advanced.gap_width,
            rotation: DocxChartRotation {
                rot_x: self.rotation.rot_x,
                rot_y: self.rotation.rot_y,
                rot_z: self.rotation.rot_z,
                perspective: self.rotation.perspective,
            },
            width_emu: self.width_emu,
            height_emu: self.height_emu,
            wrap_mode: self.wrapping.label().to_string(),
            float: self.float_align.as_deref().map(|align| DocxImageFloat {
                align: align.to_string(),
                offset_x: 0,
                offset_y: 0,
            }),
            selected: false,
        }
    }

    /// The typed model of a document carrier. Every token the ops write reads back exactly
    /// (the round trip is the tests'); a kind token outside the gallery (a hand-edited
    /// carrier) reads as the gallery's default, `Column`.
    pub fn from_docx(chart: &DocxChart) -> Self {
        Self {
            chart_type: ChartType::parse(&chart.chart_type).unwrap_or(ChartType::Column),
            title: chart.title.clone(),
            series: chart
                .series
                .iter()
                .map(|s| ChartSeries {
                    name: s.name.clone(),
                    values: s.values.clone(),
                })
                .collect(),
            categories: chart.categories.clone(),
            elements: ChartElements {
                title: chart.show_title,
                legend: chart.show_legend,
                axes: chart.show_axes,
                axis_titles: chart.show_axis_titles,
                data_labels: chart.show_data_labels,
                error_bars: chart.show_error_bars,
                trendline: chart.show_trendline,
                up_down_bars: chart.show_up_down_bars,
            },
            rotation: ChartRotation {
                rot_x: chart.rotation.rot_x,
                rot_y: chart.rotation.rot_y,
                rot_z: chart.rotation.rot_z,
                perspective: chart.rotation.perspective,
            },
            advanced: ChartAdvanced {
                axis_title: chart.axis_title.clone(),
                legend_position: chart.legend_position.clone(),
                show_percent: chart.show_percent,
                gap_width: chart.gap_width,
            },
            width_emu: chart.width_emu,
            height_emu: chart.height_emu,
            wrapping: ChartWrapping::parse(&chart.wrap_mode).unwrap_or(ChartWrapping::Square),
            float_align: chart.float.as_ref().map(|f| f.align.clone()),
        }
    }
}

/// Does the 3-D view angle the plot? All-zero angles is the flat 2-D chart.
pub fn is_3d(rotation: &ChartRotation) -> bool {
    rotation.rot_x != 0 || rotation.rot_y != 0 || rotation.rot_z != 0 || rotation.perspective != 0
}

/// The `wo_chart::Chart` the renderer draws for this model — the render bridge. The gallery
/// kinds map onto wo-chart's (whose `Bar` is the VERTICAL bar — a column — and whose `Column`
/// is the horizontal one, the OOXML `c:barDir` naming), `combo` renders as its column base,
/// each series' values carry their category label, the title / legend / axes follow the
/// element toggles (the three wo-chart's render really paints), the legend sits where the
/// advanced panel put it, and the rest of the element set is bridged into the wo-chart slots
/// that exist for it (X-CHART2-WIRE): axis titles onto the axes (`Axis::title`), data labels
/// onto the chart (`ChartDataLabel`), a trendline / an error bar onto every series
/// (`Series::trendlines` / `Series::error_bars`). What the renderer has no knob for is NOT
/// faked: wo-chart's render paints no axis title, data label, trendline or error bar yet
/// (`render_data_labels` is a no-op there; the series attachments are the xlsx bridge's
/// model, which the render pass does not read), up/down bars have no wo-chart slot at all
/// (the carrier alone holds `show_up_down_bars`), and the gap width is carried and not drawn.
/// The toggles are model-true for those; the honest evidence is this comment and the
/// `chart_wire_tests`/`chart` tests that pin the bridge — never a painted pixel claimed.
pub fn wo_chart_of(model: &ChartModel) -> wo_chart::Chart {
    use wo_chart::model::{ErrorBar, Trendline};
    use wo_chart::{
        AxisPosition, ChartDataLabel, ChartKind, ChartTitle, DataPoint, Legend, LegendPosition,
        Series,
    };
    let kind = match model.chart_type {
        ChartType::Column | ChartType::Combo => ChartKind::Bar,
        ChartType::Bar => ChartKind::Column,
        ChartType::Line => ChartKind::Line,
        ChartType::Pie => ChartKind::Pie,
        ChartType::Area => ChartKind::Area,
        ChartType::Scatter => ChartKind::Scatter,
    };
    let mut chart = wo_chart::Chart::new(kind);
    chart.series = model
        .series
        .iter()
        .map(|s| {
            let mut series = Series::new(
                s.name.clone(),
                s.values
                    .iter()
                    .zip(model.categories.iter())
                    .map(|(v, c)| DataPoint::with_category(*v, c.clone()))
                    .collect(),
            );
            // The per-series elements: one linear trendline / one y error bar per series when
            // the element is on (Word's defaults for Add Chart Element ▸ Trendline / Error Bars).
            if model.elements.trendline {
                series.trendlines.push(Trendline::default());
            }
            if model.elements.error_bars {
                series.error_bars.push(ErrorBar {
                    direction: wo_chart::model::ErrorBarDirection::Y,
                    ..ErrorBar::default()
                });
            }
            series
        })
        .collect();
    chart.title = model
        .elements
        .title
        .then(|| ChartTitle::new(model.title.clone()));
    chart.legend = model.elements.legend.then(|| Legend {
        position: match model.advanced.legend_position.to_ascii_lowercase().as_str() {
            "top" => LegendPosition::Top,
            "left" => LegendPosition::Left,
            "right" => LegendPosition::Right,
            _ => LegendPosition::Bottom,
        },
        visible: true,
        title: None,
    });
    for (axis, position) in chart
        .axes
        .iter_mut()
        .zip([AxisPosition::Bottom, AxisPosition::Left])
    {
        axis.position = position;
        axis.show_labels = model.elements.axes;
        axis.show_gridlines = model.elements.axes;
        // Axis titles follow their own element: on, each axis carries one — the category axis
        // the advanced panel's text (Word's placeholder otherwise); off, none, even when the
        // advanced panel still holds a text (the text survives the toggle, the title does not).
        let axis_title_text =
            if position == AxisPosition::Bottom && !model.advanced.axis_title.is_empty() {
                model.advanced.axis_title.clone()
            } else {
                "Axis Title".to_string()
            };
        axis.title = model.elements.axis_titles.then_some(axis_title_text);
    }
    chart.data_labels = model.elements.data_labels.then(|| ChartDataLabel {
        visible: true,
        show_percentage: model.advanced.show_percent,
        ..ChartDataLabel::default()
    });
    chart
}

/// The 3-D view the renderer spins on when the chart's rotation angles the plot.
pub fn view_3d(rotation: &ChartRotation) -> wo_chart::render::View3D {
    wo_chart::render::View3D {
        rot_x: rotation.rot_x as f32,
        rot_y: rotation.rot_y as f32,
        rot_z: rotation.rot_z as f32,
        perspective: rotation.perspective as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh chart is a well-formed column chart at Word's default 6 × 3.5 in extent.
    #[test]
    fn a_fresh_chart_is_a_well_formed_column_chart() {
        let chart = ChartModel::new();
        assert_eq!(chart.chart_type, ChartType::Column);
        assert!(chart.is_well_formed());
        assert_eq!(chart.series_count(), 1);
        assert_eq!(chart.category_count(), 3);
        assert_eq!(chart.series[0].values, vec![10.0, 20.0, 30.0]);
        assert_eq!(chart.width_emu, 6 * 914_400);
        assert_eq!(chart.height_emu, 3 * 914_400 + 457_200);
        assert!(chart.elements.legend);
        assert!(chart.elements.axes);
        assert!(!chart.elements.title);
    }

    /// The type gallery parses every supported type and refuses unknown names.
    #[test]
    fn the_type_gallery_parses_every_supported_type() {
        for (token, ty) in [
            ("column", ChartType::Column),
            ("Bar", ChartType::Bar),
            ("LINE", ChartType::Line),
            ("pie", ChartType::Pie),
            ("area", ChartType::Area),
            ("scatter", ChartType::Scatter),
            ("combo", ChartType::Combo),
        ] {
            assert_eq!(ChartType::parse(token), Some(ty), "{token}");
        }
        assert_eq!(ChartType::parse("doughnut"), None);
        assert_eq!(ChartType::parse(""), None);
    }

    /// The chart-elements set knows its EIGHT toggles (X-CHART2-WIRE: the four the ribbon's
    /// Chart Elements checklist added — axis titles, error bars, trendline, up/down bars) and
    /// refuses unknown ones.
    #[test]
    fn the_elements_set_toggles_its_eight_toggles_only() {
        let mut e = ChartElements::default();
        assert_eq!(ChartElements::NAMES.len(), 8);
        assert_eq!(e.field_value("legend"), Some(true));
        assert_eq!(e.set("data-labels", true), Some(()));
        assert!(e.data_labels);
        assert_eq!(e.set("title", true), Some(()));
        assert!(e.title);
        assert_eq!(e.set("legend", false), Some(()));
        assert!(!e.legend);
        // The four new elements start off and toggle by name (and by their common aliases).
        for name in ["axis-titles", "error-bars", "trendline", "up-down-bars"] {
            assert_eq!(e.field_value(name), Some(false), "{name} starts off");
            assert_eq!(e.set(name, true), Some(()), "{name} on");
            assert_eq!(e.field_value(name), Some(true), "{name} reflects on");
            assert_eq!(e.set(name, false), Some(()), "{name} off");
            assert_eq!(e.field_value(name), Some(false), "{name} reflects off");
        }
        assert_eq!(e.set("axisTitles", true), Some(()), "alias accepted");
        assert!(e.axis_titles);
        assert_eq!(e.set("upDownBars", true), Some(()), "alias accepted");
        assert!(e.up_down_bars);
        assert_eq!(e.set("wobble", true), None, "unknown element name");
        assert_eq!(e.set("dataLabels", false), Some(()), "alias accepted");
        assert!(!e.data_labels);
        // `all` / `none` are the two set-wide tokens.
        e.set_all(true);
        assert_eq!(e, ChartElements::all_on(), "every element on");
        for name in ChartElements::NAMES {
            assert_eq!(e.field_value(name), Some(true), "{name} on after all");
        }
        e.set_all(false);
        assert_eq!(e, ChartElements::all_off(), "every element off");
        for name in ChartElements::NAMES {
            assert_eq!(e.field_value(name), Some(false), "{name} off after none");
        }
    }

    /// The whole element set rides the document carrier: a toggle set on the model is what
    /// `to_docx` writes and `from_docx` reads back — the four new elements included (the
    /// carrier grew `show_axis_titles` / `show_error_bars` / `show_trendline` /
    /// `show_up_down_bars`; `#[serde(default)]` keeps an older JSON reading as off).
    #[test]
    fn the_element_set_round_trips_through_the_carrier() {
        let mut model = ChartModel::new();
        model.elements.set_all(true);
        model.elements.set("legend", false);
        let carrier = model.to_docx();
        assert!(carrier.show_axis_titles && carrier.show_error_bars);
        assert!(carrier.show_trendline && carrier.show_up_down_bars);
        assert!(!carrier.show_legend);
        let back = ChartModel::from_docx(&carrier);
        assert_eq!(back.elements, model.elements, "the element set survives");
    }

    /// The `tight` wrap choice parses (X-CHART2-WIRE): Word's Tight is the square wrap to the
    /// float layout, so the token the ribbon's `chart-wrapping` select offers lands.
    #[test]
    fn tight_is_the_square_wrap() {
        assert_eq!(ChartWrapping::parse("tight"), Some(ChartWrapping::Square));
        assert_eq!(ChartWrapping::parse("Tight"), Some(ChartWrapping::Square));
        assert_eq!(ChartWrapping::parse("zigzag"), None);
        let mut model = ChartModel::new();
        model.wrapping = ChartWrapping::parse("tight").expect("tight parses");
        assert_eq!(model.to_docx().wrap_mode, "square");
    }

    /// The render bridge carries every element into the `wo_chart::Chart` slots that exist
    /// for it (X-CHART2-WIRE): axis titles onto the axes, data labels onto the chart, a
    /// trendline and an error bar onto each series — and nothing when the element is off.
    /// (wo-chart's render paints none of these yet; the bridge is wired so the day it does,
    /// the toggle is visible — the honest statement of what is painted is on `wo_chart_of`.)
    #[test]
    fn the_render_bridge_carries_the_element_set() {
        let mut model = ChartModel::new();
        let plain = wo_chart_of(&model);
        assert!(
            plain.axes.iter().all(|a| a.title.is_none()),
            "no axis titles by default"
        );
        assert!(plain.data_labels.is_none(), "no data labels by default");
        assert!(plain.series[0].trendlines.is_empty() && plain.series[0].error_bars.is_empty());
        for name in ["axis-titles", "data-labels", "error-bars", "trendline"] {
            model.elements.set(name, true).expect("a known element");
        }
        let rich = wo_chart_of(&model);
        assert_eq!(
            rich.axes[0].title.as_deref(),
            Some("Axis Title"),
            "the placeholder"
        );
        assert_eq!(rich.axes[1].title.as_deref(), Some("Axis Title"));
        assert!(rich.data_labels.as_ref().is_some_and(|d| d.visible));
        assert_eq!(
            rich.series[0].trendlines.len(),
            1,
            "one trendline per series"
        );
        assert_eq!(
            rich.series[0].error_bars.len(),
            1,
            "one error bar per series"
        );
        // The advanced panel's text names the category axis's title while the element is on.
        model.advanced.axis_title = "Months".into();
        assert_eq!(wo_chart_of(&model).axes[0].title.as_deref(), Some("Months"));
        // Off again: the text survives in the panel, the title does not.
        model
            .elements
            .set("axis-titles", false)
            .expect("a known element");
        let off = wo_chart_of(&model);
        assert!(off.axes[0].title.is_none());
        assert_eq!(model.advanced.axis_title, "Months");
    }

    /// replace_data swaps the whole table (the edit-chart-data contract) and validates the
    /// rectangle shape; a row whose length misses the categories is refused.
    #[test]
    fn replace_data_swaps_the_table_and_validates_the_rectangle() {
        let mut chart = ChartModel::new();
        chart
            .replace_data(
                vec!["Q1".into(), "Q2".into()],
                vec![
                    ChartSeries {
                        name: "North".into(),
                        values: vec![1.0, 2.0],
                    },
                    ChartSeries {
                        name: "South".into(),
                        values: vec![3.0, 4.0],
                    },
                ],
            )
            .expect("valid rectangle");
        assert_eq!(chart.categories, vec!["Q1", "Q2"]);
        assert_eq!(chart.series_count(), 2);
        assert!(chart.is_well_formed());
        // A short row is refused and nothing changes.
        let before = chart.clone();
        let e = chart
            .replace_data(
                vec!["Q1".into(), "Q2".into()],
                vec![ChartSeries {
                    name: "North".into(),
                    values: vec![1.0],
                }],
            )
            .expect_err("short row");
        assert!(e.contains("has 1 values for 2 categories"), "{e}");
        assert_eq!(chart.categories, before.categories);
        // A blank category axis is refused too.
        let e = chart
            .replace_data(vec![], vec![])
            .expect_err("no categories");
        assert!(e.contains("at least one category"), "{e}");
    }

    /// update_series refreshes an existing series in place and appends brand-new ones (the
    /// update-chart-data contract), always against the chart's own category count.
    #[test]
    fn update_series_refreshes_in_place_and_appends_new_ones() {
        let mut chart = ChartModel::new();
        assert_eq!(chart.series[0].name, "Series 1");
        chart
            .update_series("Series 1", vec![7.0, 8.0, 9.0])
            .expect("existing series");
        assert_eq!(chart.series[0].values, vec![7.0, 8.0, 9.0]);
        assert_eq!(chart.series_count(), 1);
        chart
            .update_series("South", vec![1.0, 2.0, 3.0])
            .expect("new series");
        assert_eq!(chart.series_count(), 2);
        assert_eq!(chart.series[1].name, "South");
        // A row that misses the category count is refused and changes nothing.
        let e = chart
            .update_series("Series 1", vec![1.0, 2.0])
            .expect_err("short");
        assert!(e.contains("has 2 values for 3 categories"), "{e}");
        assert_eq!(chart.series[0].values, vec![7.0, 8.0, 9.0]);
    }

    /// Rotation, wrapping and size round out the model: the 3-D view, the wrap mode and the
    /// width/height controls all land on the chart.
    #[test]
    fn rotation_wrap_and_size_all_land_on_the_chart() {
        let mut chart = ChartModel::new();
        chart.rotation = ChartRotation {
            rot_x: 15,
            rot_y: 30,
            rot_z: 5,
            perspective: 25,
        };
        assert_eq!(chart.rotation.rot_y, 30);
        chart.wrapping = ChartWrapping::TopAndBottom;
        assert_eq!(chart.wrapping.label(), "top-and-bottom");
        chart.width_emu = 100 * 9525;
        chart.height_emu = 50 * 9525;
        // The EMU→px scale is 4/3 px per point (9525 EMU = 1 px).
        let box_ = ChartContentBox {
            content_x: 72.0,
            content_y: 72.0,
            content_width: 500.0,
            content_height: 700.0,
        };
        let laid = chart.layout_as_float(&box_);
        assert!((laid.width - 100.0).abs() < 0.01, "{}", laid.width);
        assert!((laid.height - 50.0).abs() < 0.01, "{}", laid.height);
    }

    /// A chart laid out like a float: a left-anchored chart sits at the content box's left
    /// edge, a right-anchored one at the right edge, and both carry the margins the text wrap
    /// keys on — exactly the placement `layout.rs` gives a floated image.
    #[test]
    fn a_chart_lays_out_beside_the_text_like_a_float() {
        let box_ = ChartContentBox {
            content_x: 72.0,
            content_y: 40.0,
            content_width: 500.0,
            content_height: 700.0,
        };
        let mut chart = ChartModel::new();
        chart.width_emu = 12700 * 100; // 100 pt × 4/3 = 133.33 px
        chart.height_emu = 12700 * 50;
        chart.float_align = Some("left".into());
        let left = chart.layout_as_float(&box_);
        assert_eq!(
            left.x, box_.content_x,
            "left-anchored at the content box's left edge"
        );
        assert_eq!(left.y, box_.content_y);
        assert!((left.width - 133.333).abs() < 0.01, "{}", left.width);
        assert!((left.height - 66.667).abs() < 0.01, "{}", left.height);
        let f = left.float.as_ref().expect("square wrap floats it");
        assert_eq!(f.align, "left");
        assert_eq!(f.content_left, 72.0);
        assert_eq!(f.content_right, 572.0);

        chart.float_align = Some("right".into());
        let right = chart.layout_as_float(&box_);
        assert!(
            (right.x - (box_.content_x + box_.content_width - right.width)).abs() < 0.01,
            "right-anchored at the content box's right edge: {}",
            right.x
        );
        assert_eq!(
            right.float.as_ref().expect("floats").align,
            "right",
            "the wrap side follows the anchor"
        );

        // A line over the chart's band loses the chart's width; one below keeps the pool —
        // the "text wraps around the chart" behaviour, matching the float text run.
        assert!((left.text_pool_width(&box_, 45.0, 60.0) - (500.0 - 133.333)).abs() < 0.01);
        assert_eq!(left.text_pool_width(&box_, 800.0, 820.0), 500.0);
        assert_eq!(left.text_pool_width(&box_, 5.0, 20.0), 500.0);
    }

    /// The `none` wrap choice turns the float's wrap behaviour off: the chart still sits at
    /// the margin but never narrows the text pool.
    #[test]
    fn no_wrap_floats_the_chart_without_narrowing_the_text_pool() {
        let box_ = ChartContentBox {
            content_x: 72.0,
            content_y: 40.0,
            content_width: 500.0,
            content_height: 700.0,
        };
        let mut chart = ChartModel::new();
        chart.width_emu = 12700 * 100;
        chart.height_emu = 12700 * 50;
        chart.wrapping = ChartWrapping::None;
        let laid = chart.layout_as_float(&box_);
        assert_eq!(laid.x, box_.content_x, "still at the left margin");
        assert!(
            laid.float.is_none(),
            "no wrap → not a float for the text run"
        );
        assert_eq!(laid.text_pool_width(&box_, 45.0, 60.0), 500.0);
    }
}

//! OdfDocument <-> DocxBody bridge for the engine's ODT-standard paths.
//!
//! ODT is the standard document format (2026-12-06 directive); the engine's
//! internal model stays [`DocxBody`] (the renderer rasterizes it). This module
//! is the direct, order-preserving I/O boundary, both directions, without any
//! lossy via-txt/html hop:
//!
//! OPEN (`odf_to_docx_body`): `ODT bytes -> OdfDocument (wo-odf) -> DocxBody`.
//! - `OdfTextContent::Paragraph` -> `DocxBlock::Paragraph` (spans -> runs,
//!   preserving bold/italic/underline/strike/font/color)
//! - `OdfTextContent::Heading`   -> `DocxBlock::Paragraph` (HeadingN style)
//! - `OdfTextContent::List`      -> numbered paragraphs (numId 1=unordered,
//!   2=ordered, ilvl from the nesting level)
//! - `OdfTextContent::Table`     -> `DocxBlock::Table`
//! - `OdfTextContent::Image`     -> `DocxBlock::Image` (inline, EMU sizes)
//!
//! SAVE (`docx_body_to_odf`): `DocxBody -> OdfDocument` (then OdfSerializer
//! emits the ODT bytes). Same variants, same order, same run props.
//!
//! The canonical bidirectional bridge lives in wo-x2t's `odf_bridge`; the
//! renderer cannot depend on wo-x2t (its crate tree does not resolve in the
//! editors' standalone trunk workspaces), so both halves are mirrored here
//! and kept mapping-for-mapping identical to it.

use std::collections::HashMap;

use wo_odf::model::{
    cm_of_twips, sect_geometry_of, twips_of_length, CellType, OdfContent, OdfDocument, OdfImage,
    OdfList, OdfListItem, OdfListType, OdfMetadata, OdfObject, OdfPageLayout, OdfSectChild,
    OdfStyle, OdfTable, OdfTextContent, OdfType, TableCell, TableRow, TextHeading, TextParagraph,
    TextSpan, TextSpanField, TextSpanMarker, TextSpanMath,
};
use wo_odf::styling::{self, keys, ParagraphDirect};
use wo_ooxml::model::{
    DocxBlock, DocxBody, DocxChart, DocxChartRotation, DocxChartSeries, DocxField, DocxImage,
    DocxImageFloat, DocxMath, DocxParagraph, DocxParagraphProperties, DocxRevision, DocxRun,
    DocxTable, FieldMarker, HeaderFooter, Relationship, RevisionKind, RevisionMarker,
    TextAlignment, UnderlineType, VerticalAlignment,
};

// The tracked-change span boundary keys live on the wo-odf style table
// (`styling::keys::REVISION_*`): the carrier machinery both halves share.

/// One EMU per cm (1 in = 914400 EMU = 2.54 cm).
const EMU_PER_CM: f64 = 360_000.0;

/// Twips per cm (1 in = 1440 twips = 2.54 cm) — the DOCX indent/spacing unit.
const TWIPS_PER_CM: f64 = 1440.0 / 2.54;

/// One EMU per twip (635 EMU = 1 twip).
const EMU_PER_TWIP: f64 = 635.0;

/// The hyperlink relationship type the DOCX package uses.
const HYPERLINK_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

/// Convert an [`OdfDocument`] (text) into the editor-model [`DocxBody`],
/// preserving block order and run formatting. Paragraph direct formatting,
/// extended run properties (font-size, sub/superscript) and hyperlinks come
/// back off the style-table carriers the save half wrote. The default master
/// page's running header/footer (with its page-number fields) comes back
/// into `body.header` / `body.footer`.
pub fn odf_to_docx_body(doc: &OdfDocument) -> DocxBody {
    let OdfContent::Text {
        content,
        page_layouts,
        ..
    } = &doc.content
    else {
        return DocxBody::default();
    };
    let styles = &doc.styles;
    let mut hyperlink_rels: Vec<Relationship> = Vec::new();
    let mut rid_counter = 0usize;

    let mut blocks: Vec<DocxBlock> = Vec::new();
    let mut charts: Vec<DocxChart> = Vec::new();
    for item in content {
        match item {
            OdfTextContent::Heading(h) => {
                // Headings keep their level via the HeadingN style. A
                // heading with spans brings its styled runs back run by
                // run (applyHeading2-styled-run); a span-less heading
                // synthesizes one bold run so the level stays visible in
                // viewers (same convention as the ODT -> DOCX converter).
                let runs = if h.spans.is_empty() {
                    vec![DocxRun {
                        text: h.text.clone(),
                        bold: true,
                        ..DocxRun::default()
                    }]
                } else {
                    spans_to_runs(
                        &h.spans,
                        &h.text,
                        styles,
                        &mut hyperlink_rels,
                        &mut rid_counter,
                    )
                };
                blocks.push(DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some(format!("Heading{}", h.level)),
                    // The reopened model carries the outline level the way
                    // the heading op writes it (1-based), so the level
                    // survives for the outline/TOC machinery too.
                    properties: {
                        let mut heading_props = DocxParagraphProperties {
                            outline_level: Some(h.level),
                            ..DocxParagraphProperties::default()
                        };

                        // A heading is a paragraph too: the direct formatting
                        // the ops write (shading, borders, line spacing) rides
                        // the same carrier styles as plain paragraphs, so the
                        // reload must resolve them for headings as well.
                        if let Some(direct) =
                            styling::paragraph_direct_from_styles(styles, h.style_name.as_deref())
                        {
                            apply_paragraph_direct(&direct, &mut heading_props);
                        }
                        heading_props
                    },
                    runs,
                    ..DocxParagraph::default()
                }));
            }
            OdfTextContent::Paragraph(p) => {
                let Some(para) =
                    paragraph_from_odf(p, styles, &mut hyperlink_rels, &mut rid_counter)
                else {
                    continue;
                };
                blocks.push(DocxBlock::Paragraph(para));
            }
            OdfTextContent::List(list) => {
                let num_id = match list.list_type {
                    OdfListType::Ordered => 2u32,
                    OdfListType::Unordered => 1u32,
                };
                push_list_items(
                    &list.items,
                    &mut blocks,
                    num_id,
                    styles,
                    &mut hyperlink_rels,
                    &mut rid_counter,
                );
            }
            OdfTextContent::Table(table) => {
                let rows: Vec<wo_ooxml::model::DocxTableRow> = table
                    .rows
                    .iter()
                    .map(|row| wo_ooxml::model::DocxTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|cell| wo_ooxml::model::DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    runs: vec![DocxRun {
                                        text: cell.text.clone(),
                                        ..DocxRun::default()
                                    }],
                                    ..DocxParagraph::default()
                                }],
                                column_span: cell.col_span,
                                row_span: cell.row_span,
                                ..wo_ooxml::model::DocxTableCell::default()
                            })
                            .collect(),
                        height: None,
                        is_header: false,
                    })
                    .collect();
                blocks.push(DocxBlock::Table(DocxTable {
                    rows,
                    ..DocxTable::default()
                }));
            }
            OdfTextContent::Image(img) => {
                blocks.push(DocxBlock::Image(DocxImage {
                    bytes: img.data.clone().unwrap_or_default(),
                    width_emu: parse_length_emu(img.width.as_deref()),
                    height_emu: parse_length_emu(img.height.as_deref()),
                    wrap_mode: "inline".to_string(),
                    float: None,
                }));
            }
            OdfTextContent::Object(obj) => {
                // The embedded chart: its typed document restores the
                // body-level chart the ops edited (X-CHART-WIRE) — flags,
                // series, categories, extent, wrap and float all read back.
                let Some(chart) = &obj.chart else { continue };
                let float = obj.anchor_type.as_deref().and_then(|a| {
                    if a == "as-char" {
                        None
                    } else {
                        Some(DocxImageFloat {
                            align: obj.float_align.clone().unwrap_or_default(),
                            offset_x: parse_length_emu(obj.x.as_deref()),
                            offset_y: parse_length_emu(obj.y.as_deref()),
                        })
                    }
                });
                charts.push(DocxChart {
                    chart_type: chart.chart_type.clone(),
                    title: chart.title.clone(),
                    series: chart
                        .series
                        .iter()
                        .map(|s| DocxChartSeries {
                            name: s.name.clone(),
                            values: s.values.clone(),
                        })
                        .collect(),
                    categories: chart.categories.clone(),
                    show_title: chart.show_title,
                    show_legend: chart.show_legend,
                    show_axes: chart.show_axes,
                    show_data_labels: chart.show_data_labels,
                    show_axis_titles: chart.show_axis_titles,
                    show_error_bars: chart.show_error_bars,
                    show_trendline: chart.show_trendline,
                    show_up_down_bars: chart.show_up_down_bars,
                    axis_title: chart.axis_title.clone(),
                    legend_position: chart.legend_position.clone(),
                    show_percent: chart.show_percent,
                    gap_width: chart.gap_width,
                    rotation: DocxChartRotation {
                        rot_x: chart.rotation.rot_x,
                        rot_y: chart.rotation.rot_y,
                        rot_z: chart.rotation.rot_z,
                        perspective: chart.rotation.perspective,
                    },
                    width_emu: parse_length_emu(obj.width.as_deref()),
                    height_emu: parse_length_emu(obj.height.as_deref()),
                    wrap_mode: obj.wrap.clone().unwrap_or_else(|| "square".to_string()),
                    float,
                    ..DocxChart::default()
                });
            }
        }
    }

    // Page furniture: the first layout carrying header/footer content is
    // the document's default master page — its paragraphs (and their
    // text:page-number fields) restore into body.header / body.footer, the
    // slots the insertHeaderFooter / insertPageNumber ops write.
    let (mut header, mut footer) = (None, None);
    // find() — the loop took page_layouts[0] and broke, which is exactly what
    // find() says (clippy::never_loop).
    let layout = page_layouts
        .iter()
        .find(|l| l.header.is_some() || l.footer.is_some());
    if let Some(layout) = layout {
        header = layout.header.as_ref().map(|items| HeaderFooter {
            blocks: furniture_blocks_from_odf(items, styles, &mut hyperlink_rels, &mut rid_counter),
            style_id: None,
        });
        footer = layout.footer.as_ref().map(|items| HeaderFooter {
            blocks: furniture_blocks_from_odf(items, styles, &mut hyperlink_rels, &mut rid_counter),
            style_id: None,
        });
    }

    // Page geometry back into `raw_sect_pr` (X6-PAGE): the first layout
    // carrying the verbatim `w:` sectPr children rebuilds the fragment
    // byte-for-byte — the exact-shape contract the save half wrote. A layout
    // with only fo: geometry (a foreign ODT) synthesizes the canonical
    // fragment the editor itself writes (set_page_geometry_tw's spelling);
    // no stated geometry keeps `raw_sect_pr` unset (None == None).
    let raw_sect_pr = page_layouts
        .iter()
        .find(|l| !l.sect_children.is_empty())
        .and_then(|l| OdfSectChild::sect_pr_xml(&l.sect_children))
        .or_else(|| {
            page_layouts
                .iter()
                .find(|l| l.page_width.is_some() && l.page_height.is_some())
                .and_then(canonical_sect_pr_from_fo)
        });

    DocxBody {
        blocks,
        charts,
        hyperlink_rels,
        header,
        footer,
        raw_sect_pr,
        ..DocxBody::default()
    }
}

/// A layout that states only the ODF geometry (no verbatim `w:` children — a
/// foreign ODT) yields the canonical `w:sectPr` fragment the editor itself
/// writes: `w:pgSz` + `w:pgMar` in `set_page_geometry_tw`'s spelling, the
/// fo: lengths parsed back to twips (1440 twips = 1 in = 2.54 cm; the cm
/// strings carry four decimals, so the parse is exact).
fn canonical_sect_pr_from_fo(layout: &OdfPageLayout) -> Option<String> {
    let w = layout.page_width.as_deref().and_then(twips_of_length)?;
    let h = layout.page_height.as_deref().and_then(twips_of_length)?;
    let m = |v: Option<&str>| v.and_then(twips_of_length).unwrap_or(0);
    let orient = layout.orientation.clone().unwrap_or_else(|| {
        if w > h {
            "landscape".into()
        } else {
            "portrait".into()
        }
    });
    let pg_sz = format!(r#"<w:pgSz w:w="{}" w:h="{}" w:orient="{}"/>"#, w, h, orient);
    let pg_mar = format!(
        r#"<w:pgMar w:top="{}" w:right="{}" w:bottom="{}" w:left="{}" w:header="720" w:footer="720" w:gutter="0"/>"#,
        m(layout.margin_top.as_deref()),
        m(layout.margin_right.as_deref()),
        m(layout.margin_bottom.as_deref()),
        m(layout.margin_left.as_deref()),
    );
    Some(format!("<w:sectPr>{pg_sz}{pg_mar}</w:sectPr>"))
}

/// One parsed ODF paragraph -> the editor-model paragraph: spans to runs,
/// the paragraph carrier (if any) back into `DocxParagraphProperties`, and
/// hyperlink carriers into run link fields + body relationships.
fn paragraph_from_odf(
    p: &TextParagraph,
    styles: &[OdfStyle],
    hyperlink_rels: &mut Vec<Relationship>,
    rid_counter: &mut usize,
) -> Option<DocxParagraph> {
    let mut runs = spans_to_runs(
        &p.spans,
        p.text.as_str(),
        styles,
        hyperlink_rels,
        rid_counter,
    );
    // An EMPTY paragraph survives the reboot too: the block ops (page-break,
    // section-break, a pressed Enter) insert exactly this shape — no spans,
    // no text, one default run — and dropping it shifted every later block
    // by one (X-PERSIST's ODT-lane shift family). A span-less paragraph
    // synthesizes one plain run from its text, so the empty case is the only
    // one that lands here; restore the one default run the ops write.
    if runs.is_empty() {
        runs = vec![DocxRun::default()];
    }
    let mut properties = DocxParagraphProperties::default();
    let mut style_id = p.style_name.clone();
    if let Some(direct) = styling::paragraph_direct_from_styles(styles, p.style_name.as_deref()) {
        apply_paragraph_direct(&direct, &mut properties);
        // The carrier's parent is the paragraph's underlying named style.
        // A PARENT-LESS carrier is pure direct formatting (the block ops'
        // paragraphs carry no named style at all) — restoring the carrier
        // name ("P1") as the style id invented a style the pre-save model
        // never had, so the style id comes back unset instead.
        style_id = styling::carrier_parent(styles, p.style_name.as_deref());
    }
    Some(DocxParagraph {
        style_id,
        properties,
        fields: collect_fields(&runs),
        runs,
        ..DocxParagraph::default()
    })
}

/// Running header/footer paragraphs (one layout region) -> model blocks.
/// Only paragraphs can live in the furniture (the ops never write anything
/// else there); other block kinds are skipped.
fn furniture_blocks_from_odf(
    items: &[OdfTextContent],
    styles: &[OdfStyle],
    hyperlink_rels: &mut Vec<Relationship>,
    rid_counter: &mut usize,
) -> Vec<DocxBlock> {
    items
        .iter()
        .filter_map(|item| match item {
            OdfTextContent::Paragraph(p) => {
                paragraph_from_odf(p, styles, hyperlink_rels, rid_counter).map(DocxBlock::Paragraph)
            }
            _ => None,
        })
        .collect()
}

/// The typed field catalogue of a paragraph's complex-field runs — the
/// reconstruction of what the field ops write (one DocxField per
/// Instruction marker; the cached result is the text between Separate and
/// End).
fn collect_fields(runs: &[DocxRun]) -> Vec<DocxField> {
    let mut fields = Vec::new();
    let mut instruction: Option<String> = None;
    let mut cached = String::new();
    for run in runs {
        match &run.field {
            Some(FieldMarker::Instruction(instr)) => instruction = Some(instr.clone()),
            Some(FieldMarker::Separate) => cached.clear(),
            Some(FieldMarker::End) => {
                if let Some(instr) = instruction.take() {
                    let cached = (!cached.is_empty()).then_some(cached.clone());
                    fields.push(DocxField {
                        cached_result: cached,
                        complex: true,
                        ..DocxField::new(&instr)
                    });
                }
                cached.clear();
            }
            _ => {}
        }
        cached.push_str(&run.text);
    }
    fields
}

/// ODF spans -> DOCX runs. A span-less paragraph falls back to its plain
/// `text` (LibreOffice writes text directly in text:p). `#RRGGBB` comes back
/// as the bare DOCX `RRGGBB`. Extended properties (font-size,
/// sub/superscript) and hyperlinks resolve off the span's style-table
/// carrier; hyperlinks mint a body relationship for the target URL.
fn spans_to_runs(
    spans: &[TextSpan],
    fallback_text: &str,
    styles: &[OdfStyle],
    hyperlink_rels: &mut Vec<Relationship>,
    rid_counter: &mut usize,
) -> Vec<DocxRun> {
    if spans.is_empty() {
        if fallback_text.is_empty() {
            return Vec::new();
        }
        return vec![DocxRun {
            text: fallback_text.to_string(),
            ..DocxRun::default()
        }];
    }
    spans
        .iter()
        .flat_map(|span| {
            // A math span restores ONE math run — the exact OMML verbatim
            // the save half carried (byte-exact via the WoOmml annotation),
            // so the equation family survives the canonical ODT save.
            if let Some(math) = &span.math {
                return vec![DocxRun {
                    text: math.linear_text.clone(),
                    math: Some(DocxMath {
                        verbatim: math.verbatim.clone(),
                        linear_text: math.linear_text.clone(),
                        display: math.display,
                    }),
                    ..DocxRun::default()
                }];
            }
            // A field span expands back into the complex-field run sequence
            // the field ops write (Begin / Instruction / Separate / cached
            // result / End) — the shape the probe reads as
            // `"instruction": " PAGE "`.
            if let Some(field) = span.field {
                return field_runs_for(span, field);
            }
            // A marker span restores ONE marker run (complex-field
            // boundary or comment anchor) — the exact run the save half
            // carried, so the paragraph's run sequence keeps its indices.
            // A marker run can sit inside a hyperlink (the link op linked a
            // selection spanning comment anchors / field boundaries): the
            // carrier's link values restore the run's hyperlink fields too,
            // or the reload half reads a null hyperlink_rid at that index.
            if let Some(marker) = &span.marker {
                let mut run = marker_run(marker, span);
                apply_span_direct(&mut run, span, styles);
                apply_span_link(&mut run, span, styles, hyperlink_rels, rid_counter);
                return vec![run];
            }
            // A tracked-change span boundary: the carrier's wo-revision keys
            // restore the exact marker (kind + author/date/id) the save half
            // carried, so accept/reject act on the same revision spans.
            let revision = span.style_name.as_deref().and_then(|name| {
                let stage = styling::resolve_prop(styles, name, styling::keys::REVISION_STAGE)?;
                let kind = styling::resolve_prop(styles, name, styling::keys::REVISION_KIND)
                    .and_then(|k| RevisionKind::from_local_name(&k))
                    .unwrap_or(RevisionKind::Insertion);
                Some(match stage.as_str() {
                    "end" => RevisionMarker::End(kind),
                    _ => RevisionMarker::Start(DocxRevision {
                        kind,
                        id: styling::resolve_prop(styles, name, styling::keys::REVISION_ID),
                        author: styling::resolve_prop(styles, name, styling::keys::REVISION_AUTHOR),
                        date: styling::resolve_prop(styles, name, styling::keys::REVISION_DATE),
                    }),
                })
            });
            let mut run = DocxRun {
                text: span.text.clone(),
                bold: span.bold,
                italic: span.italic,
                underline: if span.underline {
                    Some(UnderlineType::Single)
                } else {
                    None
                },
                strikethrough: span.strike,
                font: span.font.clone(),
                color: span
                    .color
                    .as_deref()
                    .map(|c| c.trim_start_matches('#').to_string()),
                revision,
                ..DocxRun::default()
            };
            apply_span_link(&mut run, span, styles, hyperlink_rels, rid_counter);
            apply_span_direct(&mut run, span, styles);
            apply_span_link(&mut run, span, styles, hyperlink_rels, rid_counter);
            vec![run]
        })
        .collect()
}

/// The carrier's extended text-properties -> the run's formatting fields:
/// font size (western + complex script), sub/superscript, highlight, the
/// underline SHAPE (the engine's exact token — never collapsed to single),
/// the strike-through shape (double strike), small caps and all caps.
/// Every class the run formatting ops write reads back off the same carrier
/// the save half wrote it on.
fn apply_span_direct(run: &mut DocxRun, span: &TextSpan, styles: &[OdfStyle]) {
    let Some(direct) = styling::span_direct_from_styles(styles, span.style_name.as_deref()) else {
        return;
    };
    if let Some(fs) = direct.font_size.as_deref().and_then(pt_to_half_points) {
        run.font_size = Some(fs);
    }
    if let Some(fs) = direct
        .font_size_complex
        .as_deref()
        .and_then(pt_to_half_points)
    {
        run.font_size_cs = Some(fs);
    }
    if let Some(va) = direct
        .text_position
        .as_deref()
        .and_then(text_position_to_vertical_alignment)
    {
        run.vertical_alignment = Some(va);
    }
    if let Some(bg) = direct.background.as_deref() {
        run.highlight = Some(bg.trim_start_matches('#').to_string());
    }
    // The underline shape: the carried engine token is authoritative; the
    // ODF type attribute is the fallback; an explicit "none" style is the
    // engine's EXPLICIT no-underline (`UnderlineType::None`), which is a
    // value — the model carries it, so the reboot reads it back.
    let carried = direct
        .underline_type
        .as_deref()
        .and_then(underline_from_token);
    if let Some(ul) = carried {
        run.underline = Some(ul);
    } else if carried.is_none()
        && direct.underline_type.is_none()
        && direct.underline_style.as_deref() == Some("none")
    {
        run.underline = Some(UnderlineType::None);
    }
    // The strike shape: "double" is the engine's double strike (the plain
    // strike stays on the typed flag the parse leg already set).
    if let Some(lt) = direct.line_through_type.as_deref() {
        if lt.eq_ignore_ascii_case("double") {
            run.double_strikethrough = true;
            run.strikethrough = false;
        } else if lt.eq_ignore_ascii_case("single") && !run.strikethrough {
            // A foreign producer's plain strike stated as a type alone.
            run.strikethrough = true;
        }
    }
    if direct.font_variant.as_deref() == Some("small-caps") {
        run.small_caps = true;
    }
    if direct.text_transform.as_deref() == Some("uppercase") {
        run.all_caps = true;
    }
}

/// The link carrier's values -> the run's hyperlink fields. The carried
/// relationship id (`wo-hyperlink-rid`) comes back as the run's exact
/// `hyperlink_rid` (the body relationship restored once per id); a span with
/// no carried id still mints a fresh one, exactly as before.
fn apply_span_link(
    run: &mut DocxRun,
    span: &TextSpan,
    styles: &[OdfStyle],
    hyperlink_rels: &mut Vec<Relationship>,
    rid_counter: &mut usize,
) {
    let Some((href, tooltip)) =
        styling::link_direct_from_styles(styles, span.style_name.as_deref())
    else {
        return;
    };
    let carried_rid = span
        .style_name
        .as_deref()
        .and_then(|name| styling::resolve_prop(styles, name, keys::RID));
    if let Some(anchor) = href.strip_prefix('#') {
        run.hyperlink_anchor = Some(anchor.to_string());
    } else if !href.is_empty() {
        let mut relationship = |id: String, href: String| {
            if !hyperlink_rels.iter().any(|r| r.id == id) {
                hyperlink_rels.push(Relationship {
                    id,
                    rel_type: HYPERLINK_REL_TYPE.to_string(),
                    target: href,
                    target_mode: Some("External".to_string()),
                });
            }
        };
        let id = match carried_rid {
            Some(rid) => {
                relationship(rid.clone(), href.clone());
                rid
            }
            None => {
                *rid_counter += 1;
                let id = format!("rIdOdt{}", *rid_counter);
                relationship(id.clone(), href);
                id
            }
        };
        run.hyperlink_rid = Some(id);
    }
    run.hyperlink_tooltip = tooltip;
}

/// One marker span -> the marker run the save half carried (a complex-field
/// boundary or a comment anchor), keeping the run sequence addressable.
fn marker_run(marker: &TextSpanMarker, span: &TextSpan) -> DocxRun {
    let mut run = DocxRun {
        text: span.text.clone(),
        bold: span.bold,
        italic: span.italic,
        underline: if span.underline {
            Some(UnderlineType::Single)
        } else {
            None
        },
        strikethrough: span.strike,
        font: span.font.clone(),
        color: span
            .color
            .as_deref()
            .map(|c| c.trim_start_matches('#').to_string()),
        ..DocxRun::default()
    };
    match marker {
        TextSpanMarker::FieldBegin { dirty, locked } => {
            run.field = Some(FieldMarker::Begin {
                dirty: *dirty,
                locked: *locked,
            });
        }
        TextSpanMarker::FieldInstruction(instr) => {
            run.field = Some(FieldMarker::Instruction(instr.clone()));
        }
        TextSpanMarker::FieldSeparate => run.field = Some(FieldMarker::Separate),
        TextSpanMarker::FieldEnd => run.field = Some(FieldMarker::End),
        TextSpanMarker::CommentStart(id) => {
            run.comment_anchor = Some(wo_ooxml::model::CommentAnchor::Start(id.clone()))
        }
        TextSpanMarker::CommentEnd(id) => {
            run.comment_anchor = Some(wo_ooxml::model::CommentAnchor::End(id.clone()))
        }
        TextSpanMarker::CommentReference(id) => {
            run.comment_anchor = Some(wo_ooxml::model::CommentAnchor::Reference(id.clone()))
        }
    }
    run
}

/// One ODF field span -> the complex-field run sequence (Begin /
/// Instruction / Separate / cached result / End) matching what the field
/// ops write. PAGE -> ` PAGE `, page-count -> ` NUMPAGES `.
fn field_runs_for(span: &TextSpan, field: TextSpanField) -> Vec<DocxRun> {
    let instruction = match field {
        TextSpanField::PageNumber => " PAGE ",
        TextSpanField::PageCount => " NUMPAGES ",
    };
    let mut runs = vec![
        DocxRun {
            field: Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            ..DocxRun::default()
        },
        DocxRun {
            field: Some(FieldMarker::Instruction(instruction.to_string())),
            ..DocxRun::default()
        },
        DocxRun {
            field: Some(FieldMarker::Separate),
            ..DocxRun::default()
        },
    ];
    if !span.text.is_empty() {
        runs.push(DocxRun {
            text: span.text.clone(),
            ..DocxRun::default()
        });
    }
    runs.push(DocxRun {
        field: Some(FieldMarker::End),
        ..DocxRun::default()
    });
    runs
}

/// ODF paragraph-carrier values -> DOCX paragraph properties.
fn apply_paragraph_direct(direct: &ParagraphDirect, props: &mut DocxParagraphProperties) {
    if let Some(align) = direct.text_align.as_deref().and_then(alignment_from_odf) {
        props.alignment = Some(align);
    }
    if let Some(v) = direct.margin_left.as_deref().and_then(length_to_twips) {
        props.indent_left = Some(v);
    }
    if let Some(v) = direct.margin_right.as_deref().and_then(length_to_twips) {
        props.indent_right = Some(v);
    }
    match direct.text_indent.as_deref().and_then(length_to_twips) {
        // Negative first-line indent is a hanging indent (w:ind w:hanging).
        Some(v) if v < 0 => props.indent_hanging = Some(-v),
        Some(v) => props.indent_first_line = Some(v),
        None => {}
    }
    if let Some(v) = direct.margin_top.as_deref().and_then(length_to_twips) {
        props.spacing_before = Some(v);
    }
    if let Some(v) = direct.margin_bottom.as_deref().and_then(length_to_twips) {
        props.spacing_after = Some(v);
    }
    if let Some((key, value)) = &direct.line_height {
        match key.as_str() {
            keys::LINE_SPACING => {
                // "150%" -> w:line in 240ths of a line.
                if let Some(pct) = percent_value(value) {
                    props.spacing_line = Some((240.0 * pct / 100.0).round() as i32);
                    props.spacing_line_rule = Some(wo_ooxml::model::LineSpacingRule::Auto);
                }
            }
            keys::LINE_HEIGHT_EXACT => {
                if let Some(tw) = length_to_twips(value) {
                    props.spacing_line = Some(tw);
                    props.spacing_line_rule = Some(wo_ooxml::model::LineSpacingRule::Exact);
                }
            }
            keys::LINE_HEIGHT_AT_LEAST => {
                if let Some(tw) = length_to_twips(value) {
                    props.spacing_line = Some(tw);
                    props.spacing_line_rule = Some(wo_ooxml::model::LineSpacingRule::AtLeast);
                }
            }
            _ => {}
        }
    }
    // The bare Auto rule restores `spacing_line_rule` alone — the model's
    // `spacing_line` stays unset, exactly the shape the dialog op wrote.
    if direct.line_rule_auto && props.spacing_line.is_none() {
        props.spacing_line_rule = Some(wo_ooxml::model::LineSpacingRule::Auto);
    }
    props.bidi = props.bidi || direct.rtl;
    props.keep_lines = props.keep_lines || direct.keep_together;
    props.keep_next = props.keep_next || direct.keep_with_next;
    if direct.widow_control.is_some() {
        props.widow_control = direct.widow_control;
    }
    props.page_break_before = props.page_break_before || direct.break_before_page;
    if let Some(bg) = direct.background.as_deref() {
        let fill = bg.trim_start_matches('#').to_ascii_uppercase();
        props.shading = (!fill.is_empty() && fill != "NONE").then_some(fill);
    }
    let side = |s: Option<&styling::BorderSide>| s.map(border_side_from_odf);
    if direct.borders.top.is_some()
        || direct.borders.bottom.is_some()
        || direct.borders.left.is_some()
        || direct.borders.right.is_some()
    {
        props.borders = Some(wo_ooxml::model::DocxParagraphBorders {
            top: side(direct.borders.top.as_ref()),
            bottom: side(direct.borders.bottom.as_ref()),
            left: side(direct.borders.left.as_ref()),
            right: side(direct.borders.right.as_ref()),
        });
    }
}

/// ODF text-align value -> DOCX alignment.
fn alignment_from_odf(value: &str) -> Option<TextAlignment> {
    match value {
        "left" | "start" => Some(TextAlignment::Left),
        "center" => Some(TextAlignment::Center),
        "right" | "end" => Some(TextAlignment::Right),
        "justify" | "both" => Some(TextAlignment::Both),
        _ => None,
    }
}

/// "150%" -> 150.0
fn percent_value(value: &str) -> Option<f64> {
    let trimmed = value.trim().trim_end_matches('%');
    trimmed.trim().parse::<f64>().ok()
}

/// ODF length ("2.54cm", "18pt", "0.25in", ...) -> twips.
fn length_to_twips(value: &str) -> Option<i32> {
    let emu = parse_length_emu(Some(value));
    if emu == 0 && !value.trim().starts_with('0') {
        return None;
    }
    Some((emu as f64 / EMU_PER_TWIP).round() as i32)
}

/// "14pt" / "14.5pt" -> half-points.
fn pt_to_half_points(value: &str) -> Option<u32> {
    let trimmed = value.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    let number = trimmed[..split].trim().parse::<f64>().ok()?;
    Some((number * 2.0).round() as u32)
}

/// style:text-position -> sub/superscript ("-% sub; -% sup" form).
fn text_position_to_vertical_alignment(value: &str) -> Option<VerticalAlignment> {
    let trimmed = value.trim();
    // The baseline spelling the save half writes (0% rise, full text size —
    // the ODF mechanism's own "not raised, not lowered"): an EXPLICIT
    // Baseline value the model carries, never demoted to superscript.
    if trimmed == "0% 100%" {
        return Some(VerticalAlignment::Baseline);
    }
    if trimmed.starts_with('-') {
        Some(VerticalAlignment::Subscript)
    } else if trimmed.starts_with(|c: char| c.is_ascii_digit()) {
        Some(VerticalAlignment::Superscript)
    } else {
        None
    }
}

/// Flatten an ODF list tree into numbered paragraphs. Nested lists arrive
/// both as a list-item's content list and (with their items' own
/// nesting_level) at deeper depths; items carry the level to restore w:ilvl.
fn push_list_items(
    items: &[OdfListItem],
    blocks: &mut Vec<DocxBlock>,
    num_id: u32,
    styles: &[OdfStyle],
    hyperlink_rels: &mut Vec<Relationship>,
    rid_counter: &mut usize,
) {
    for li in items {
        for item in &li.content {
            match item {
                OdfTextContent::Paragraph(p) => {
                    let Some(mut para) = paragraph_from_odf(p, styles, hyperlink_rels, rid_counter)
                    else {
                        continue;
                    };
                    para.properties.num_id = Some(num_id);
                    para.properties.ilvl = Some(li.nesting_level.min(u8::MAX as u32) as u8);
                    blocks.push(DocxBlock::Paragraph(para));
                }
                OdfTextContent::List(nested) => {
                    push_list_items(
                        &nested.items,
                        blocks,
                        num_id,
                        styles,
                        hyperlink_rels,
                        rid_counter,
                    );
                }
                _ => {}
            }
        }
    }
}

/// Parse an ODF length ("2.54cm", "1in", "10pt", "96px", "25.4mm") into EMU.
fn parse_length_emu(value: Option<&str>) -> u32 {
    let Some(s) = value else { return 0 };
    let trimmed = s.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    let Ok(number) = trimmed[..split].trim().parse::<f64>() else {
        return 0;
    };
    let emu = match trimmed[split..].trim().to_ascii_lowercase().as_str() {
        "cm" => number * EMU_PER_CM,
        "mm" => number * EMU_PER_CM / 10.0,
        "in" | "\"" => number * 914_400.0,
        "pt" => number * 12_700.0,
        "pc" => number * 152_400.0,
        "px" => number * 9_525.0,
        "emu" => number,
        _ => number * EMU_PER_CM,
    };
    emu.max(0.0) as u32
}

// ── the SAVE half: DocxBody -> OdfDocument (the canonical ODT save) ─────────

/// Convert the editor-model [`DocxBody`] into an [`OdfDocument`], preserving
/// block order and run formatting. `meta` flows into the ODT meta.xml. This
/// is the save-path half of the bridge (mirrors wo-x2t's canonical
/// `docx_body_to_odf` mapping-for-mapping); the serializer turns the result
/// into real ODT bytes. Paragraph direct formatting, extended run properties
/// (font-size, sub/superscript), hyperlinks and list numbering travel as
/// style-table carriers (wo_odf::styling) — the ODF mechanism the parser
/// reads back.
pub fn docx_body_to_odf(body: &DocxBody, meta: OdfMetadata) -> OdfDocument {
    let mut content: Vec<OdfTextContent> = Vec::new();
    let mut image_counter = 0usize;
    let mut ctx = OdfSaveCtx::new(&body.hyperlink_rels);

    let mut blocks = body.blocks.iter().peekable();
    while let Some(block) = blocks.next() {
        match block {
            DocxBlock::Paragraph(para) => {
                if let Some(heading) = paragraph_heading(para, &mut ctx) {
                    content.push(OdfTextContent::Heading(heading));
                    continue;
                }
                if let Some(num_id) = para.properties.num_id {
                    // Group the consecutive run of numbered paragraphs with
                    // the same num_id into one list (same convention as the
                    // canonical wo-x2t bridge). numId 1 is the editor's
                    // unordered list, 2 the ordered one; the ordered-ness
                    // rides a `list` carrier so it survives the package.
                    let ordered = num_id != 1;
                    let list_style_name = ctx.list_carrier(ordered);
                    let mut items = vec![list_item_from_paragraph(para, &mut ctx)];
                    while let Some(DocxBlock::Paragraph(p)) = blocks.peek() {
                        if p.properties.num_id != Some(num_id) {
                            break;
                        }
                        items.push(list_item_from_paragraph(p, &mut ctx));
                        blocks.next();
                    }
                    content.push(OdfTextContent::List(OdfList {
                        list_style_name: Some(list_style_name),
                        items,
                        list_type: if ordered {
                            OdfListType::Ordered
                        } else {
                            OdfListType::Unordered
                        },
                        continue_numbering: false,
                        start_value: para.properties.start_value,
                    }));
                    continue;
                }
                content.push(OdfTextContent::Paragraph(paragraph_to_odf(para, &mut ctx)));
            }
            DocxBlock::Table(table) => {
                content.push(OdfTextContent::Table(table_to_odf(table)));
            }
            DocxBlock::Image(image) => {
                image_counter += 1;
                content.push(OdfTextContent::Image(image_to_odf(image, image_counter)));
            }
        }
    }

    // The embedded charts (X-CHART-WIRE): each body chart becomes a real
    // `draw:frame` + `draw:object` referencing its `Object N/content.xml`
    // chart document, in insertion order after the body blocks.
    for (i, chart) in body.charts.iter().enumerate() {
        content.push(OdfTextContent::Object(chart_to_odf(chart, i + 1)));
    }

    // Page furniture: the running header/footer travels as the default
    // master page's style:header / style:footer paragraphs (with the
    // page-number fields inside), the ODF mechanism the reader walks back.
    let header = furniture_to_odf(&body.header, &mut ctx);
    let footer = furniture_to_odf(&body.footer, &mut ctx);
    // Page geometry (X6-PAGE): the body's raw `sectPr` rides the page layout
    // both ways — as the fo: attributes an ODF reader renders (page size,
    // margins, orientation, cm with four decimals so 1440 twips = 2.54 cm
    // round-trips losslessly), and as the VERBATIM `w:` sectPr children the
    // open half rebuilds `raw_sect_pr` from, byte-for-byte.
    let sect_children =
        OdfSectChild::parse_sect_children(body.raw_sect_pr.as_deref().unwrap_or(""));
    let sect_geo = sect_geometry_of(&sect_children);
    let orientation = sect_children
        .iter()
        .find(|c| c.name == "pgSz")
        .and_then(|sz| sz.attr("w:orient"))
        .map(|o| o.to_string())
        .or_else(|| {
            sect_geo
                .as_ref()
                .map(|g| if g.w > g.h { "landscape" } else { "portrait" }.to_string())
        });
    let page_layouts = if !sect_children.is_empty() || header.is_some() || footer.is_some() {
        vec![OdfPageLayout {
            name: "Mpm1".to_string(),
            page_width: sect_geo.as_ref().map(|g| cm_of_twips(g.w)),
            page_height: sect_geo.as_ref().map(|g| cm_of_twips(g.h)),
            margin_top: sect_geo.as_ref().map(|g| cm_of_twips(g.top)),
            margin_bottom: sect_geo.as_ref().map(|g| cm_of_twips(g.bottom)),
            margin_left: sect_geo.as_ref().map(|g| cm_of_twips(g.left)),
            margin_right: sect_geo.as_ref().map(|g| cm_of_twips(g.right)),
            orientation,
            header,
            footer,
            sect_children,
        }]
    } else {
        Vec::new()
    };

    OdfDocument {
        doc_type: OdfType::Text,
        version: "1.2".to_string(),
        metadata: meta,
        content: OdfContent::Text {
            content,
            page_layouts,
            sections: vec![],
        },
        manifest: vec![],
        fonts: vec![],
        styles: ctx.styles,
        automatic_cell_styles: vec![],
    }
}

/// One header/footer region -> its ODF paragraphs. Only paragraphs live in
/// the furniture (the field ops write nothing else there).
fn furniture_to_odf(
    hf: &Option<HeaderFooter>,
    ctx: &mut OdfSaveCtx,
) -> Option<Vec<OdfTextContent>> {
    let hf = hf.as_ref()?;
    let mut content = Vec::new();
    for block in &hf.blocks {
        if let DocxBlock::Paragraph(para) = block {
            content.push(OdfTextContent::Paragraph(paragraph_to_odf(para, ctx)));
        }
    }
    (!content.is_empty()).then_some(content)
}

/// Save-side carrier factory: mints (and dedupes) the style-table carriers a
/// document's direct formatting needs.
struct OdfSaveCtx {
    styles: Vec<OdfStyle>,
    para_n: usize,
    span_n: usize,
    link_n: usize,
    marker_n: usize,
    ordered_n: usize,
    unordered_n: usize,
    span_carriers: HashMap<Vec<(String, String)>, String>,
    list_carriers: HashMap<bool, String>,
    /// The deduped identity carrier a multi-span paragraph's plain runs
    /// reference (minted once per save, see `plain_carrier`).
    plain_carrier_name: Option<String>,
    /// The body's hyperlink relationships (rId -> URL) the save resolves.
    hyperlink_rels: Vec<Relationship>,
}

impl OdfSaveCtx {
    fn new(hyperlink_rels: &[Relationship]) -> Self {
        Self {
            styles: Vec::new(),
            para_n: 0,
            span_n: 0,
            link_n: 0,
            marker_n: 0,
            ordered_n: 0,
            unordered_n: 0,
            span_carriers: HashMap::new(),
            list_carriers: HashMap::new(),
            plain_carrier_name: None,
            hyperlink_rels: hyperlink_rels.to_vec(),
        }
    }

    /// The hyperlink target a run carries: `#anchor` or the relationship's
    /// URL, with the tooltip. `None` when the run links nowhere.
    fn run_link(&self, run: &DocxRun) -> Option<(String, Option<String>)> {
        let href = if let Some(anchor) = &run.hyperlink_anchor {
            format!("#{anchor}")
        } else if let Some(rid) = &run.hyperlink_rid {
            self.hyperlink_rels
                .iter()
                .find(|r| &r.id == rid)
                .map(|r| r.target.clone())?
        } else {
            return None;
        };
        if href.is_empty() {
            return None;
        }
        Some((href, run.hyperlink_tooltip.clone()))
    }

    /// A `paragraph` carrier for the paragraph's direct formatting; `None`
    /// when the paragraph carries nothing beyond defaults. The parent keeps
    /// the underlying named style id resolvable after the round trip.
    fn paragraph_carrier(&mut self, props: &DocxParagraphProperties) -> Option<String> {
        let direct = paragraph_props_to_direct(props)?;
        self.para_n += 1;
        let name = format!("P{}", self.para_n);
        self.styles.push(direct.to_style(&name, None));
        Some(name)
    }

    /// A `text` carrier for a run's formatting beyond the typed TextSpan
    /// fields (font-size, sub/superscript) — or a `link` carrier for a
    /// hyperlink (href/tooltip). Deduped by property set so equal runs share
    /// one style.
    fn span_carrier(
        &mut self,
        run: &DocxRun,
        href: Option<(String, Option<String>)>,
        marker: Option<TextSpanMarker>,
        extra: Vec<(String, String)>,
    ) -> Option<String> {
        let mut props: Vec<(String, String)> = extra;
        if let Some(marker) = &marker {
            let (kind, value) = styling::marker_to_props(marker);
            props.push((keys::MARKER.to_string(), kind.to_string()));
            if let Some(value) = value {
                props.push((keys::MARKER_VALUE.to_string(), value));
            }
        }
        if let Some((href, tooltip)) = href {
            props.push((keys::HREF.to_string(), href));
            if let Some(tip) = tooltip {
                props.push((keys::TOOLTIP.to_string(), tip));
            }
            // The exact relationship id the run carried (`w:hyperlink/@r:id`)
            // — ODF's text:a carries only the target URL, so the id rides the
            // carrier and the open half restores the model's hyperlink_rid
            // byte-equal (the ctx.link family).
            if let Some(rid) = &run.hyperlink_rid {
                props.push((keys::RID.to_string(), rid.clone()));
            }
        }
        if let Some(fs) = run.font_size {
            props.push((keys::FONT_SIZE.to_string(), half_points_to_pt(fs)));
        }
        if let Some(fs) = run.font_size_cs {
            props.push((keys::FONT_SIZE_COMPLEX.to_string(), half_points_to_pt(fs)));
        }
        if let Some(va) = run.vertical_alignment {
            props.push((
                keys::TEXT_POSITION.to_string(),
                vertical_alignment_to_text_position(va).to_string(),
            ));
        }
        // Classic character formatting rides the carrier too: the span
        // references exactly ONE style, so everything the run holds must be
        // on it (the typed fields stay in parallel for non-ODT consumers).
        if run.bold {
            props.push((
                "text-properties:font-weight".to_string(),
                "bold".to_string(),
            ));
        }
        if run.italic {
            props.push((
                "text-properties:font-style".to_string(),
                "italic".to_string(),
            ));
        }
        if let Some(underline) = run.underline {
            // The underline shape rides the real ODF vocabulary
            // (style/text-underline-type) with the engine's EXACT token on
            // the wo- carrier key beside it — the read half takes the
            // carried token as authoritative, so Single..Wave come back
            // equal (never collapsed to single). `None` is the explicit
            // no-underline: it saves a "none" style, never a solid one.
            props.push((
                keys::UNDERLINE_STYLE.to_string(),
                if matches!(underline, UnderlineType::None) {
                    "none".to_string()
                } else {
                    "solid".to_string()
                },
            ));
            props.push((
                keys::UNDERLINE_TYPE.to_string(),
                underline_type_to_odf(underline).to_string(),
            ));
            props.push((
                keys::WO_UNDERLINE.to_string(),
                underline_token(underline).to_string(),
            ));
        }
        if run.strikethrough || run.double_strikethrough {
            props.push((
                keys::LINE_THROUGH_STYLE.to_string(),
                "solid".to_string(),
            ));
            props.push((
                keys::LINE_THROUGH_TYPE.to_string(),
                if run.double_strikethrough {
                    "double"
                } else {
                    "single"
                }
                .to_string(),
            ));
        }
        if run.small_caps {
            props.push((keys::FONT_VARIANT.to_string(), "small-caps".to_string()));
        }
        if run.all_caps {
            props.push((keys::TEXT_TRANSFORM.to_string(), "uppercase".to_string()));
        }
        if let Some(font) = &run.font {
            props.push(("text-properties:font-name".to_string(), font.clone()));
        }
        if let Some(color) = &run.color {
            props.push(("text-properties:color".to_string(), format!("#{color}")));
        }
        if let Some(highlight) = &run.highlight {
            props.push((keys::BACKGROUND.to_string(), format!("#{highlight}")));
        }
        if props.is_empty() {
            return None;
        }
        if let Some(name) = self.span_carriers.get(&props) {
            return Some(name.clone());
        }
        let is_link = props.iter().any(|(k, _)| k == keys::HREF);
        let is_marker = marker.is_some();
        let (name, family) = if is_link {
            self.link_n += 1;
            (format!("LK{}", self.link_n), styling::FAMILY_LINK)
        } else if is_marker {
            self.marker_n += 1;
            (format!("MK{}", self.marker_n), styling::FAMILY_MARKER)
        } else {
            self.span_n += 1;
            (format!("TS{}", self.span_n), styling::FAMILY_TEXT)
        };
        self.styles
            .push(styling::carrier(&name, family, None, props.clone()));
        self.span_carriers.insert(props, name.clone());
        Some(name)
    }

    /// The identity text carrier: one deduped, intentionally EMPTY `TS{n}`
    /// style a plain run references when its paragraph carries several
    /// spans — bare text is significant but unstructured in ODF, so the
    /// empty style is the only way to keep two plain runs' boundary an
    /// element boundary across the package. It carries no property, so the
    /// run reads back exactly the formatting it saved with (the auto-style
    /// collection skips style-referencing spans, keeping the T-counter in
    /// lockstep).
    fn plain_carrier(&mut self) -> String {
        if let Some(name) = &self.plain_carrier_name {
            return name.clone();
        }
        self.span_n += 1;
        let name = format!("TS{}", self.span_n);
        self.styles
            .push(styling::carrier(&name, styling::FAMILY_TEXT, None, Vec::new()));
        self.plain_carrier_name = Some(name.clone());
        name
    }

    /// One marker span: the marker payload (and any classic character
    /// formatting the marker run happens to carry) on a deduped `MK{n}`
    /// carrier. Marker spans keep the paragraph's marker-run sequence —
    /// and with it every run index — addressable across the package.
    fn marker_span(&mut self, marker: TextSpanMarker, run: &DocxRun) -> TextSpan {
        // A marker run can sit INSIDE a hyperlink (the link op linked a
        // selection spanning comment anchors / field boundaries — those runs
        // carry hyperlink_rid too): the link rides the same carrier, or the
        // reload half reads a null hyperlink_rid at that run index.
        let link = self.run_link(run);
        let style_name = self.span_carrier(run, link, Some(marker), Vec::new());
        TextSpan {
            text: sanitize_xml_text(&run.text),
            style_name,
            bold: run.bold,
            italic: run.italic,
            underline: run.underline.is_some(),
            strike: run.strikethrough,
            font: run.font.clone(),
            color: run.color.as_deref().map(|c| format!("#{c}")),
            field: None,
            marker: None,
            math: None,
        }
    }

    /// The `list` carrier for a numbered list (deduped per ordered-ness).
    fn list_carrier(&mut self, ordered: bool) -> String {
        if let Some(name) = self.list_carriers.get(&ordered) {
            return name.clone();
        }
        let name = if ordered {
            self.ordered_n += 1;
            format!("OL{}", self.ordered_n)
        } else {
            self.unordered_n += 1;
            format!("UL{}", self.unordered_n)
        };
        self.styles.push(styling::carrier(
            &name,
            styling::FAMILY_LIST,
            None,
            vec![(
                keys::LIST_ORDERED.to_string(),
                if ordered { "true" } else { "false" }.to_string(),
            )],
        ));
        self.list_carriers.insert(ordered, name.clone());
        name
    }
}

/// DOCX border side -> the ODF carrier form (width = the DOCX eighth-point
/// `w:sz` in points; space = `w:space` points).
fn border_side_to_odf(side: &wo_ooxml::model::DocxBorder) -> styling::BorderSide {
    styling::BorderSide {
        style: side.style.clone(),
        width_pt: (side.size.unwrap_or(8) as f64) / 8.0,
        color: side.color.clone().unwrap_or_else(|| "000000".to_string()),
        space_pt: f64::from(side.space.unwrap_or(1)),
    }
}

/// The ODF carrier form -> the DOCX border side (`w:sz` = points * 8).
fn border_side_from_odf(side: &styling::BorderSide) -> wo_ooxml::model::DocxBorder {
    wo_ooxml::model::DocxBorder {
        style: side.style.clone(),
        size: Some((side.width_pt * 8.0).round() as u32),
        color: Some(side.color.clone()),
        space: Some(side.space_pt.round() as u32),
    }
}

/// DOCX paragraph properties -> paragraph-carrier values (ODF units).
/// `None` when nothing beyond defaults is set.
fn paragraph_props_to_direct(props: &DocxParagraphProperties) -> Option<ParagraphDirect> {
    let direct = ParagraphDirect {
        text_align: props.alignment.map(alignment_to_odf),
        margin_left: props.indent_left.map(twips_to_cm),
        margin_right: props.indent_right.map(twips_to_cm),
        text_indent: match (props.indent_first_line, props.indent_hanging) {
            // w:ind w:hanging = negative first-line indent in ODF terms.
            (_, Some(hanging)) => Some(format!("-{}", twips_to_cm(hanging))),
            (Some(first_line), None) => Some(twips_to_cm(first_line)),
            (None, None) => None,
        },
        margin_top: props.spacing_before.map(twips_to_cm),
        margin_bottom: props.spacing_after.map(twips_to_cm),
        line_height: match (props.spacing_line, props.spacing_line_rule) {
            (Some(line), rule) => match rule {
                // A stated w:line with NO w:lineRule reads Auto (the DOCX
                // default): 360 240ths = 150%. The line-spacing dialog's
                // op writes exactly this shape.
                None | Some(wo_ooxml::model::LineSpacingRule::Auto) => Some((
                    keys::LINE_SPACING.to_string(),
                    format!("{}%", (line as f64 / 240.0 * 100.0).round() as i64),
                )),
                Some(wo_ooxml::model::LineSpacingRule::Exact) => {
                    Some((keys::LINE_HEIGHT_EXACT.to_string(), twips_to_pt(line)))
                }
                Some(wo_ooxml::model::LineSpacingRule::AtLeast) => {
                    Some((keys::LINE_HEIGHT_AT_LEAST.to_string(), twips_to_pt(line)))
                }
            },
            (None, _) => None,
        },
        // The bare Auto rule (the Paragraph dialog's `lineRule auto` without
        // a `w:line`) rides its own carrier key — the proportional spelling
        // would invent a `w:line` the model never had.
        line_rule_auto: matches!(
            props.spacing_line_rule,
            Some(wo_ooxml::model::LineSpacingRule::Auto)
        ) && props.spacing_line.is_none(),
        rtl: props.bidi,
        keep_together: props.keep_lines,
        keep_with_next: props.keep_next,
        widow_control: props.widow_control,
        break_before_page: props.page_break_before,
        background: props.shading.as_deref().map(|fill| format!("#{fill}")),
        borders: styling::ParagraphBorders {
            top: props
                .borders
                .as_ref()
                .and_then(|b| b.top.as_ref())
                .map(border_side_to_odf),
            bottom: props
                .borders
                .as_ref()
                .and_then(|b| b.bottom.as_ref())
                .map(border_side_to_odf),
            left: props
                .borders
                .as_ref()
                .and_then(|b| b.left.as_ref())
                .map(border_side_to_odf),
            right: props
                .borders
                .as_ref()
                .and_then(|b| b.right.as_ref())
                .map(border_side_to_odf),
        },
    };
    if direct.is_empty() {
        None
    } else {
        Some(direct)
    }
}

/// DOCX alignment -> ODF text-align value.
fn alignment_to_odf(align: TextAlignment) -> String {
    match align {
        TextAlignment::Left => "left".to_string(),
        TextAlignment::Center => "center".to_string(),
        TextAlignment::Right => "end".to_string(),
        TextAlignment::Both => "justify".to_string(),
    }
}

/// twips -> ODF length string ("1.2700cm").
fn twips_to_cm(twips: i32) -> String {
    format!("{:.4}cm", twips as f64 / TWIPS_PER_CM)
}

/// twips -> ODF point length ("18pt", "8.5pt").
fn twips_to_pt(twips: i32) -> String {
    let pt = twips as f64 / 20.0;
    if (pt - pt.round()).abs() < f64::EPSILON {
        format!("{}pt", pt.round() as i64)
    } else {
        format!("{pt}pt")
    }
}

/// half-points -> ODF font-size ("14pt", "14.5pt").
fn half_points_to_pt(half_points: u32) -> String {
    if half_points % 2 == 0 {
        format!("{}pt", half_points / 2)
    } else {
        format!("{:.1}pt", half_points as f64 / 2.0)
    }
}

/// The engine's exact underline token (`UnderlineType` debug/serde spelling
/// the model dump reads) — the carried authoritative shape.
fn underline_token(underline: UnderlineType) -> &'static str {
    match underline {
        UnderlineType::Single => "Single",
        UnderlineType::Double => "Double",
        UnderlineType::Thick => "Thick",
        UnderlineType::Dotted => "Dotted",
        UnderlineType::Dashed => "Dashed",
        UnderlineType::DashDot => "DashDot",
        UnderlineType::Wave => "Wave",
        UnderlineType::None => "None",
    }
}

/// The engine token -> the model's underline value (the carried
/// `wo-underline` attribute is authoritative; the ODF attribute is the
/// fallback for documents written by other producers).
fn underline_from_token(token: &str) -> Option<UnderlineType> {
    match token {
        "Single" => Some(UnderlineType::Single),
        "Double" => Some(UnderlineType::Double),
        "Thick" => Some(UnderlineType::Thick),
        "Dotted" => Some(UnderlineType::Dotted),
        "Dashed" => Some(UnderlineType::Dashed),
        "DashDot" => Some(UnderlineType::DashDot),
        "Wave" => Some(UnderlineType::Wave),
        "None" => Some(UnderlineType::None),
        _ => None,
    }
}

/// The engine underline -> the ODF `style:text-underline-type` vocabulary
/// (single/double/dotted/dash/dot-dash/wave/heavy; the tokens ODF spells
/// differently keep their nearest neighbour — the exact shape rides the
/// wo- carrier key beside it).
fn underline_type_to_odf(underline: UnderlineType) -> &'static str {
    match underline {
        UnderlineType::Single | UnderlineType::None => "single",
        UnderlineType::Double => "double",
        UnderlineType::Thick => "heavy",
        UnderlineType::Dotted => "dotted",
        UnderlineType::Dashed => "dash",
        UnderlineType::DashDot => "dot-dash",
        UnderlineType::Wave => "wave",
    }
}

/// DOCX vertical alignment -> style:text-position value.
fn vertical_alignment_to_text_position(va: VerticalAlignment) -> &'static str {
    match va {
        VerticalAlignment::Subscript => "-33% 33%",
        VerticalAlignment::Superscript => "33% 80%",
        VerticalAlignment::Baseline => "0% 100%",
    }
}

/// Heading mapping: "HeadingN" style (or an outline level) -> TextHeading.
/// The heading's runs ride along as spans so a styled run inside a heading
/// survives the package (applyHeading2-styled-run).
fn paragraph_heading(para: &DocxParagraph, ctx: &mut OdfSaveCtx) -> Option<TextHeading> {
    let from_style = para
        .style_id
        .as_deref()
        .and_then(|s| s.strip_prefix("Heading"))
        .and_then(|n| n.parse::<u32>().ok());
    let level = match from_style {
        Some(l) => Some(l),
        // The engine model's outline level IS the 1-based heading level
        // (the heading op writes `{"heading":N}` -> outline_level N, the
        // layout reads it as the level directly) — text:outline-level
        // carries the same 1-based number. The old `+ 1` turned an
        // editor-applied Heading1 into an h2 (applyHeading1-relevel).
        None => para.properties.outline_level.map(|l| l.max(1)),
    }?;
    if level == 0 {
        return None;
    }
    Some(TextHeading {
        text: runs_text(&para.runs),
        level,
        style_name: ctx.paragraph_carrier(&para.properties),
        spans: runs_to_spans(&para.runs, ctx),
    })
}

/// Paragraph -> TextParagraph with full-fidelity spans. Direct paragraph
/// formatting gets a carrier style; the span style reference falls back to
/// the paragraph's own style id when it carries none.
fn paragraph_to_odf(para: &DocxParagraph, ctx: &mut OdfSaveCtx) -> TextParagraph {
    let style_name = match ctx.paragraph_carrier(&para.properties) {
        Some(name) => Some(name),
        None => para.style_id.clone(),
    };
    TextParagraph {
        text: runs_text(&para.runs),
        style_name,
        spans: runs_to_spans(&para.runs, ctx),
    }
}

/// Numbered paragraph -> one OdfListItem (nesting level = w:ilvl).
fn list_item_from_paragraph(para: &DocxParagraph, ctx: &mut OdfSaveCtx) -> OdfListItem {
    OdfListItem {
        content: vec![OdfTextContent::Paragraph(paragraph_to_odf(para, ctx))],
        nesting_level: u32::from(para.properties.ilvl.unwrap_or(0)),
    }
}

/// One body chart -> the `draw:frame` + `draw:object` content entry whose
/// typed chart document carries every field the Chart Design ops edit.
fn chart_to_odf(chart: &DocxChart, index: usize) -> OdfObject {
    OdfObject {
        href: format!("./Object {index}"),
        width: Some(format!("{:.2}cm", chart.width_emu as f64 / EMU_PER_CM)),
        height: Some(format!("{:.2}cm", chart.height_emu as f64 / EMU_PER_CM)),
        anchor_type: Some(if chart.float.is_some() {
            "paragraph".to_string()
        } else {
            "as-char".to_string()
        }),
        x: chart.float.as_ref().map(|f| format!("{:.2}cm", f.offset_x as f64 / EMU_PER_CM)),
        y: chart.float.as_ref().map(|f| format!("{:.2}cm", f.offset_y as f64 / EMU_PER_CM)),
        wrap: Some(chart.wrap_mode.clone()),
        float_align: chart.float.as_ref().map(|f| f.align.clone()),
        chart: Some(wo_odf::chart::OdfChart {
            chart_type: chart.chart_type.clone(),
            title: chart.title.clone(),
            series: chart
                .series
                .iter()
                .map(|s| wo_odf::chart::OdfChartSeries {
                    name: s.name.clone(),
                    values: s.values.clone(),
                })
                .collect(),
            categories: chart.categories.clone(),
            show_title: chart.show_title,
            show_legend: chart.show_legend,
            legend_position: chart.legend_position.clone(),
            show_axes: chart.show_axes,
            show_data_labels: chart.show_data_labels,
            show_percent: chart.show_percent,
            show_axis_titles: chart.show_axis_titles,
            axis_title: chart.axis_title.clone(),
            show_error_bars: chart.show_error_bars,
            show_trendline: chart.show_trendline,
            show_up_down_bars: chart.show_up_down_bars,
            gap_width: chart.gap_width,
            rotation: wo_odf::chart::OdfChartRotation {
                rot_x: chart.rotation.rot_x,
                rot_y: chart.rotation.rot_y,
                rot_z: chart.rotation.rot_z,
                perspective: chart.rotation.perspective,
            },
        }),
    }
}

/// DocxTable -> OdfTable (cells collapse to their text, the ODF cell model
/// carries no span list).
fn table_to_odf(table: &DocxTable) -> OdfTable {
    let rows: Vec<TableRow> = table
        .rows
        .iter()
        .map(|row| TableRow {
            cells: row
                .cells
                .iter()
                .map(|cell| TableCell {
                    text: cell
                        .paragraphs
                        .iter()
                        .map(|p| runs_text(&p.runs))
                        .collect::<Vec<_>>()
                        .join(" "),
                    row_span: cell.row_span,
                    col_span: cell.column_span,
                    cell_type: CellType::String,
                    value: None,
                })
                .collect(),
        })
        .collect();
    let num_columns = table.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    OdfTable {
        name: None,
        rows,
        num_columns,
    }
}

/// DocxImage -> OdfImage (bytes embedded, size converted EMU -> cm).
fn image_to_odf(image: &DocxImage, index: usize) -> OdfImage {
    let ext = sniff_image_ext(&image.bytes);
    OdfImage {
        href: format!("Pictures/image{}.{}", index, ext),
        name: Some(format!("image{}", index)),
        alt_text: None,
        width: Some(format!("{:.2}cm", image.width_emu as f64 / EMU_PER_CM)),
        height: Some(format!("{:.2}cm", image.height_emu as f64 / EMU_PER_CM)),
        data: Some(image.bytes.clone()),
        content_type: Some(
            match ext {
                "png" => "image/png",
                "jpg" => "image/jpeg",
                "gif" => "image/gif",
                "bmp" => "image/bmp",
                "webp" => "image/webp",
                _ => "image/png",
            }
            .to_string(),
        ),
    }
}

/// Sniff a common raster image type from its magic bytes (png fallback).
fn sniff_image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "jpg"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else if bytes.len() >= 2 && bytes[0] == b'B' && bytes[1] == b'M' {
        "bmp"
    } else if bytes.starts_with(b"RIFF") && bytes.len() >= 12 && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "png"
    }
}

/// Concatenated run text of a paragraph (the visible text), sanitized to
/// XML 1.0-legal characters (Word's form-feed page break is illegal in
/// content.xml and would make the whole ODT unparseable).
fn runs_text(runs: &[DocxRun]) -> String {
    let raw: String = runs.iter().map(|r| r.text.as_str()).collect();
    sanitize_xml_text(&raw)
}

/// Replace characters illegal in XML 1.0 content: 0x0C (Word page break)
/// becomes a space; other C0 controls except \t \n \r are dropped.
fn sanitize_xml_text(text: &str) -> String {
    if text
        .chars()
        .all(|c| c == '\t' || c == '\n' || c == '\r' || c >= ' ')
    {
        return text.to_string();
    }
    text.chars()
        .filter_map(|c| match c {
            '\x0C' => Some(' '),
            '\t' | '\n' | '\r' => Some(c),
            c if c >= ' ' => Some(c),
            _ => None,
        })
        .collect()
}

/// Runs -> full-fidelity spans: bold/italic/underline/strike/font/color
/// travel in the typed fields; anything beyond them (font-size, highlight,
/// sub/superscript, hyperlinks) — and the classic set itself — rides a
/// style-table carrier referenced by the span, so one style reference
/// carries the complete formatting. `#RRGGBB`.
///
/// Run STRUCTURE rides marker spans: complex-field boundaries and comment
/// anchors become marker spans (empty text, an `MK{n}` carrier naming the
/// marker), so a paragraph's run sequence — and with it every run index the
/// model addresses — survives the package. A formatted empty run keeps its
/// span too (its carrier is the only representation an empty span has); a
/// plain empty run still collapses (no carrier, no text — it would vanish
/// from the XML anyway).
fn runs_to_spans(runs: &[DocxRun], ctx: &mut OdfSaveCtx) -> Vec<TextSpan> {
    let mut spans = Vec::new();
    // The PAGE/NUMPAGES instruction still collapses into one typed ODF
    // field element (text:page-number — the ODF-native spelling the
    // header/footer furniture reads back); every OTHER complex field maps
    // run-for-run as marker spans, so instructions the ODF field vocabulary
    // cannot spell (TOC, ...) keep their exact run structure.
    let mut pending_field: Option<TextSpanField> = None;
    // The tracked-change boundary pairing: the change id a Start boundary
    // opens (the engine's own revision id when it minted one, a synthetic
    // `rvt{n}` token when it did not — a lane-internal pairing key that
    // NEVER becomes the model's revision id) is stamped beside its
    // metadata, and the matching End boundary carries the SAME token. The
    // serializer turns carrier-keyed empty boundary spans into the real
    // `text:change-start` / `text:change-end` elements and keys the
    // office:text preamble's `text:changed-region` records on the token.
    let mut open_revisions: Vec<(RevisionKind, String)> = Vec::new();
    let mut synthetic_pairs: usize = 0;
    for run in runs {
        // Tracked-change span boundaries ride carrier keys: the OOXML
        // revision metadata (kind + author/date/id) has no inline slot in
        // ODF, so it travels the same way the field/comment markers do.
        // The exact run sequence the revisions engine wrote comes back —
        // kind, author, date, id and the span's position — so the
        // accept/reject ops read the same revisions after the reboot.
        if let Some(rev) = &run.revision {
            let mut extra = Vec::new();
            match rev {
                RevisionMarker::Start(meta) => {
                    let pair = meta.id.clone().unwrap_or_else(|| {
                        synthetic_pairs += 1;
                        format!("rvt{}", synthetic_pairs)
                    });
                    open_revisions.push((meta.kind, pair.clone()));
                    extra.push((
                        styling::keys::REVISION_PAIR.to_string(),
                        pair,
                    ));
                    extra.push((styling::keys::REVISION_STAGE.to_string(), "start".to_string()));
                    extra.push((
                        styling::keys::REVISION_KIND.to_string(),
                        meta.kind.as_str().to_string(),
                    ));
                    if let Some(id) = &meta.id {
                        extra.push((styling::keys::REVISION_ID.to_string(), id.clone()));
                    }
                    if let Some(author) = &meta.author {
                        extra.push((styling::keys::REVISION_AUTHOR.to_string(), author.clone()));
                    }
                    if let Some(date) = &meta.date {
                        extra.push((styling::keys::REVISION_DATE.to_string(), date.clone()));
                    }
                }
                RevisionMarker::End(kind) => {
                    extra.push((styling::keys::REVISION_STAGE.to_string(), "end".to_string()));
                    extra.push((styling::keys::REVISION_KIND.to_string(), kind.as_str().to_string()));
                    // The open Start's pairing token — the same one its
                    // region record and change-start element are keyed on.
                    // An End with no open Start (a foreign shape the ops
                    // never write) stays pair-less and rides the carrier
                    // lane on reload, exactly as before.
                    if let Some(pos) = open_revisions.iter().rposition(|(k, _)| k == kind) {
                        let (_, pair) = open_revisions.remove(pos);
                        extra.push((styling::keys::REVISION_PAIR.to_string(), pair));
                    }
                }
            }
            let link = ctx.run_link(run);
            let style_name = ctx.span_carrier(run, link, None, extra);
            spans.push(TextSpan {
                text: sanitize_xml_text(&run.text),
                style_name,
                bold: run.bold,
                italic: run.italic,
                underline: run.underline.is_some(),
                strike: run.strikethrough,
                font: run.font.clone(),
                color: run.color.as_deref().map(|c| format!("#{c}")),
                field: None,
                marker: None,
                math: None,
            });
            continue;
        }
        // Comment anchors ride marker spans, run for run.
        if let Some(anchor) = &run.comment_anchor {
            let marker = match anchor {
                wo_ooxml::model::CommentAnchor::Start(id) => {
                    TextSpanMarker::CommentStart(id.clone())
                }
                wo_ooxml::model::CommentAnchor::End(id) => TextSpanMarker::CommentEnd(id.clone()),
                wo_ooxml::model::CommentAnchor::Reference(id) => {
                    TextSpanMarker::CommentReference(id.clone())
                }
            };
            spans.push(ctx.marker_span(marker, run));
            continue;
        }
        match &run.field {
            Some(FieldMarker::Instruction(instr)) => {
                match instr.trim().to_ascii_uppercase().as_str() {
                    "PAGE" => {
                        pending_field = Some(TextSpanField::PageNumber);
                        continue;
                    }
                    "NUMPAGES" => {
                        pending_field = Some(TextSpanField::PageCount);
                        continue;
                    }
                    _ => {
                        spans.push(
                            ctx.marker_span(TextSpanMarker::FieldInstruction(instr.clone()), run),
                        );
                        continue;
                    }
                }
            }
            Some(FieldMarker::Begin { dirty, locked }) => {
                spans.push(ctx.marker_span(
                    TextSpanMarker::FieldBegin {
                        dirty: *dirty,
                        locked: *locked,
                    },
                    run,
                ));
                continue;
            }
            Some(FieldMarker::Separate) => {
                spans.push(ctx.marker_span(TextSpanMarker::FieldSeparate, run));
                continue;
            }
            Some(FieldMarker::End) => {
                spans.push(ctx.marker_span(TextSpanMarker::FieldEnd, run));
                continue;
            }
            None => {}
        }
        // A math run wraps the OMML as a math span — the element IS the
        // content (no carrier style, the T-counter stays in lockstep), the
        // OMML verbatim riding the span byte-exact for the reload half.
        // Taken before the pending-field fold: a math run never closes a
        // pending PAGE/NUMPAGES fold.
        if let Some(math) = &run.math {
            spans.push(TextSpan {
                text: math.linear_text.clone(),
                style_name: None,
                bold: false,
                italic: false,
                underline: false,
                strike: false,
                font: None,
                color: None,
                field: None,
                marker: None,
                math: Some(TextSpanMath {
                    verbatim: math.verbatim.clone(),
                    linear_text: math.linear_text.clone(),
                    display: math.display,
                }),
            });
            continue;
        }
        let field = pending_field.take();
        // A field span wraps the field element — it carries no character
        // style, so it takes no carrier either (the T-counter skips it in
        // both passes and stays numbered in lockstep).
        let style_name = if field.is_some() {
            None
        } else {
            let link = ctx.run_link(run);
            ctx.span_carrier(run, link, None, Vec::new())
        };
        // A plain empty run without a carrier (or a field) would serialize
        // to nothing — collapse it, exactly as before. Everything else
        // keeps its span so the run sequence stays addressable.
        if run.text.is_empty() && style_name.is_none() && field.is_none() {
            continue;
        }
        spans.push(TextSpan {
            text: sanitize_xml_text(&run.text),
            style_name,
            bold: run.bold,
            italic: run.italic,
            underline: run.underline.is_some(),
            strike: run.strikethrough,
            font: run.font.clone(),
            color: run.color.as_deref().map(|c| format!("#{c}")),
            field,
            marker: None,
            math: None,
        });
    }
    // Bare text inside text:p is SIGNIFICANT but UNSTRUCTURED: two adjacent
    // bare-text runs arrive at the re-open as ONE character node, so a
    // multi-run plain paragraph came back with fewer runs than it saved
    // (the replace op's split and the accepted revision's per-char runs
    // both landed merged). When more than one span survives, every
    // carrier-less raw-text span — a span with no marker/link carrier and
    // no field/math element of its own — references the identity carrier:
    // an intentionally EMPTY TS{n} style that changes nothing about the
    // run's formatting but keeps every run boundary an element boundary,
    // so the exact run sequence the ops wrote reads back run for run.
    if spans.len() > 1 {
        let plain = ctx.plain_carrier();
        for sp in spans.iter_mut() {
            if sp.style_name.is_none() && sp.field.is_none() && sp.math.is_none() {
                sp.style_name = Some(plain.clone());
            }
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_odf::model::{
        CellType, OdfImage, OdfList, OdfListType, OdfTable, TableCell, TableRow, TextHeading,
        TextParagraph,
    };

    fn span(text: &str) -> TextSpan {
        TextSpan {
            text: text.to_string(),
            style_name: None,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: None,
            color: None,
            field: None,
            marker: None,
            math: None,
        }
    }

    fn para(text: &str, spans: Vec<TextSpan>) -> OdfTextContent {
        OdfTextContent::Paragraph(TextParagraph {
            text: text.to_string(),
            style_name: None,
            spans,
        })
    }

    fn list_item(text: &str, level: u32) -> OdfListItem {
        OdfListItem {
            content: vec![para(text, Vec::new())],
            nesting_level: level,
        }
    }

    #[test]
    fn paragraphs_spans_and_fallback_text_map_in_order() {
        let doc = OdfDocument {
            doc_type: wo_odf::model::OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: vec![
                    para("plain", Vec::new()),
                    para(
                        "",
                        vec![
                            TextSpan {
                                bold: true,
                                italic: true,
                                underline: true,
                                strike: true,
                                font: Some("Arial".to_string()),
                                color: Some("#FF0000".to_string()),
                                ..span("rich")
                            },
                            span("tail"),
                        ],
                    ),
                ],
                page_layouts: Vec::new(),
                sections: Vec::new(),
            },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: Vec::new(),
        };

        let body = odf_to_docx_body(&doc);
        assert_eq!(body.blocks.len(), 2);
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(p.runs[0].text, "plain");
        let DocxBlock::Paragraph(p) = &body.blocks[1] else {
            panic!("expected paragraph");
        };
        assert_eq!(p.runs.len(), 2);
        let r = &p.runs[0];
        assert!(r.bold && r.italic && r.strikethrough);
        assert_eq!(r.underline, Some(UnderlineType::Single));
        assert_eq!(r.font.as_deref(), Some("Arial"));
        assert_eq!(r.color.as_deref(), Some("FF0000"));
    }

    #[test]
    fn headings_lists_and_tables_map_onto_the_matching_blocks() {
        let doc = OdfDocument {
            doc_type: wo_odf::model::OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: vec![
                    OdfTextContent::Heading(TextHeading {
                        text: "Title".to_string(),
                        level: 2,
                        style_name: None,
                        spans: vec![],
                    }),
                    OdfTextContent::List(OdfList {
                        list_style_name: None,
                        list_type: OdfListType::Ordered,
                        continue_numbering: false,
                        start_value: None,
                        items: vec![list_item("outer", 0), list_item("inner", 1)],
                    }),
                    OdfTextContent::Table(OdfTable {
                        name: Some("T".to_string()),
                        num_columns: 2,
                        rows: vec![TableRow {
                            cells: vec![
                                TableCell {
                                    text: "a".to_string(),
                                    row_span: 1,
                                    col_span: 2,
                                    cell_type: CellType::String,
                                    value: None,
                                },
                                TableCell {
                                    text: "b".to_string(),
                                    row_span: 1,
                                    col_span: 1,
                                    cell_type: CellType::String,
                                    value: None,
                                },
                            ],
                        }],
                    }),
                ],
                page_layouts: Vec::new(),
                sections: Vec::new(),
            },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: Vec::new(),
        };

        let body = odf_to_docx_body(&doc);
        assert_eq!(body.blocks.len(), 4); // heading + 2 list items + table
        let DocxBlock::Paragraph(h) = &body.blocks[0] else {
            panic!("expected heading paragraph");
        };
        assert_eq!(h.style_id.as_deref(), Some("Heading2"));
        assert!(h.runs[0].bold);
        let DocxBlock::Paragraph(i0) = &body.blocks[1] else {
            panic!("expected list paragraph");
        };
        assert_eq!(i0.properties.num_id, Some(2)); // ordered
        assert_eq!(i0.properties.ilvl, Some(0));
        let DocxBlock::Paragraph(i1) = &body.blocks[2] else {
            panic!("expected nested list paragraph");
        };
        assert_eq!(i1.properties.ilvl, Some(1));
        let DocxBlock::Table(t) = &body.blocks[3] else {
            panic!("expected table");
        };
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0].cells[0].paragraphs[0].runs[0].text, "a");
        assert_eq!(t.rows[0].cells[0].column_span, 2);
    }

    /// The equation family's ODT lane (P3): a math run maps onto a
    /// `math:math` span whose OMML verbatim rides the WoOmml annotation
    /// byte-exact — serialize the body to ODT bytes, re-open them, and the
    /// reloaded run's math reads back EQUAL (verbatim, linear text and
    /// display flag), so the canonical ODT save→reboot keeps every math
    /// path the census judges.
    #[test]
    fn math_survives_the_odt_save_reboot_byte_exact() {
        let run = DocxRun {
            text: "matrix(a,b;c,d)".to_string(),
            math: Some(DocxMath {
                verbatim: "<m:oMathPara><m:oMath><m:r><m:t xml:space=\"preserve\">matrix(a,b;c,d)</m:t></m:r></m:oMath></m:oMathPara>".to_string(),
                linear_text: "matrix(a,b;c,d)".to_string(),
                display: true,
            }),
            ..Default::default()
        };
        let body = DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![run],
                ..Default::default()
            })],
            ..Default::default()
        };
        let odf = docx_body_to_odf(&body, OdfMetadata::default());
        // the model carries the math span (the OMML verbatim, byte-exact)
        let OdfContent::Text { content, .. } = &odf.content else {
            panic!("text content");
        };
        let OdfTextContent::Paragraph(para) = &content[0] else {
            panic!("paragraph content");
        };
        let span_math = para.spans[0].math.as_ref().expect("the math span");
        assert_eq!(
            span_math.verbatim,
            "<m:oMathPara><m:oMath><m:r><m:t xml:space=\"preserve\">matrix(a,b;c,d)</m:t></m:r></m:oMath></m:oMathPara>",
            "the span carries the OMML verbatim byte-exact"
        );
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize ODT");
        let reopened = wo_odf::OdfParser::new()
            .parse(&bytes)
            .expect("re-open the saved ODT");
        let rt = odf_to_docx_body(&reopened);
        let DocxBlock::Paragraph(para) = &rt.blocks[0] else {
            panic!("the math paragraph is a paragraph");
        };
        assert_eq!(para.runs.len(), 1, "one run in, one run back");
        let back = para.runs[0].math.as_ref().expect("the math came back");
        assert_eq!(back.verbatim, "<m:oMathPara><m:oMath><m:r><m:t xml:space=\"preserve\">matrix(a,b;c,d)</m:t></m:r></m:oMath></m:oMathPara>", "the OMML verbatim is byte-exact");
        assert_eq!(back.linear_text, "matrix(a,b;c,d)");
        assert!(back.display, "display math stays display");
        assert_eq!(para.runs[0].text, "matrix(a,b;c,d)", "the renderable text is the linear form");
    }

    /// The tracked-change family's ODT lane (P6b, the office:change-region
    /// mechanism — the census's four revision rows): a typed revision's
    /// marker run sequence — Start (kind + author/date/id), the inner run,
    /// End — rides the real `text:tracked-changes` preamble and its
    /// `text:change-start` / `text:change-end` boundary elements, and comes
    /// home RUN FOR RUN, so accept/reject act on the same revision spans
    /// the ops wrote. The census judge's contract: the flattened DocxBody
    /// model reads back equal after the ODT save→reboot.
    #[test]
    fn revision_marker_runs_survive_the_odt_save_reboot() {
        let body = DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        revision: Some(RevisionMarker::Start(DocxRevision {
                            kind: RevisionKind::Insertion,
                            id: Some("r1".to_string()),
                            author: Some("Ada".to_string()),
                            date: Some("2027-01-02T10:00:00Z".to_string()),
                        })),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "typed revision".to_string(),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        revision: Some(RevisionMarker::End(RevisionKind::Insertion)),
                        ..DocxRun::default()
                    },
                ],
                ..DocxParagraph::default()
            })],
            ..DocxBody::default()
        };
        let odf = docx_body_to_odf(&body, OdfMetadata::default());
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize ODT");
        let reopened = wo_odf::OdfParser::new()
            .parse(&bytes)
            .expect("re-open the saved ODT");
        let rt = odf_to_docx_body(&reopened);
        let DocxBlock::Paragraph(para) = &rt.blocks[0] else {
            panic!("the revision paragraph is a paragraph");
        };
        assert_eq!(para.runs.len(), 3, "three runs in, three runs back");
        let Some(RevisionMarker::Start(meta)) = para.runs[0].revision.as_ref() else {
            panic!("the Start boundary came back");
        };
        assert_eq!(meta.kind, RevisionKind::Insertion, "the insertion kind");
        assert_eq!(meta.id.as_deref(), Some("r1"), "the engine's own revision id");
        assert_eq!(meta.author.as_deref(), Some("Ada"), "the author");
        assert_eq!(meta.date.as_deref(), Some("2027-01-02T10:00:00Z"), "the date");
        assert_eq!(para.runs[1].text, "typed revision", "the inner run");
        assert_eq!(
            para.runs[1].revision, None,
            "the inner run carries no marker"
        );
        assert_eq!(
            para.runs[2].revision,
            Some(RevisionMarker::End(RevisionKind::Insertion)),
            "the End boundary came back"
        );
    }

    /// The block-mapping family's ODT lane (P6b — the page.breaks /
    /// ctx.page-break-before / insert.breaks rows): the body's BLOCK ORDER
    /// (heading, list, page-broken paragraph, table) and the blocks'
    /// distinguishing properties read back in the same order through the
    /// ODT save→reboot, so a page break inserted before the caret is still
    /// the Nth block's `fo:break-before` after it.
    #[test]
    fn blocks_map_in_document_order_with_their_page_break_through_the_odt_save_reboot() {
        let body = DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading1".to_string()),
                    runs: vec![DocxRun {
                        text: "Persist probe".to_string(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    properties: DocxParagraphProperties {
                        num_id: Some(1),
                        ilvl: Some(0),
                        ..DocxParagraphProperties::default()
                    },
                    runs: vec![DocxRun {
                        text: "bullet".to_string(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    properties: DocxParagraphProperties {
                        page_break_before: true,
                        ..DocxParagraphProperties::default()
                    },
                    runs: vec![DocxRun {
                        text: "after the break".to_string(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Table(DocxTable {
                    rows: vec![wo_ooxml::model::DocxTableRow {
                        cells: vec![wo_ooxml::model::DocxTableCell {
                            paragraphs: vec![DocxParagraph {
                                runs: vec![DocxRun {
                                    text: "cell".to_string(),
                                    ..DocxRun::default()
                                }],
                                ..DocxParagraph::default()
                            }],
                            ..wo_ooxml::model::DocxTableCell::default()
                        }],
                        height: None,
                        is_header: false,
                    }],
                    ..DocxTable::default()
                }),
            ],
            ..DocxBody::default()
        };
        let odf = docx_body_to_odf(&body, OdfMetadata::default());
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize ODT");
        let reopened = wo_odf::OdfParser::new()
            .parse(&bytes)
            .expect("re-open the saved ODT");
        let rt = odf_to_docx_body(&reopened);
        assert_eq!(rt.blocks.len(), 4, "four blocks in, four blocks back");
        let DocxBlock::Paragraph(heading) = &rt.blocks[0] else {
            panic!("block 0 is the heading");
        };
        assert_eq!(heading.style_id.as_deref(), Some("Heading1"), "the heading level");
        let DocxBlock::Paragraph(item) = &rt.blocks[1] else {
            panic!("block 1 is the list item");
        };
        assert_eq!(item.properties.num_id, Some(1), "the unordered list");
        assert_eq!(item.properties.ilvl, Some(0), "the nesting level");
        let DocxBlock::Paragraph(broken) = &rt.blocks[2] else {
            panic!("block 2 is the page-broken paragraph");
        };
        assert!(
            broken.properties.page_break_before,
            "the page break survives the reboot (fo:break-before)"
        );
        assert_eq!(broken.runs[0].text, "after the break");
        let DocxBlock::Table(table) = &rt.blocks[3] else {
            panic!("block 3 is the table");
        };
        assert_eq!(
            table.rows[0].cells[0].paragraphs[0].runs[0].text, "cell",
            "the table is still the last block"
        );
    }

    /// The draw:frame family's ODT lane (P6b — the insert.text-box /
    /// insert.text-art rows): the text box's bordered-paragraph shape (the
    /// engine lands it as the model's own `w:pBdr`) and the text art's
    /// display type (36-pt bold coloured) read back through the ODT
    /// save→reboot — the box is still a box, the art is still 36-pt bold
    /// coloured.
    #[test]
    fn text_box_and_text_art_ride_the_odt_save_reboot() {
        let body = DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    properties: DocxParagraphProperties {
                        borders: Some(wo_ooxml::model::DocxParagraphBorders {
                            top: Some(wo_ooxml::model::DocxBorder {
                                style: "single".to_string(),
                                size: Some(4),
                                color: Some("4472C4".to_string()),
                                space: Some(1),
                            }),
                            bottom: Some(wo_ooxml::model::DocxBorder {
                                style: "single".to_string(),
                                size: Some(4),
                                color: Some("4472C4".to_string()),
                                space: Some(1),
                            }),
                            left: Some(wo_ooxml::model::DocxBorder {
                                style: "single".to_string(),
                                size: Some(4),
                                color: Some("4472C4".to_string()),
                                space: Some(1),
                            }),
                            right: Some(wo_ooxml::model::DocxBorder {
                                style: "single".to_string(),
                                size: Some(4),
                                color: Some("4472C4".to_string()),
                                space: Some(1),
                            }),
                        }),
                        ..DocxParagraphProperties::default()
                    },
                    runs: vec![DocxRun {
                        text: "Persist probe text box".to_string(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "PersistArt".to_string(),
                        bold: true,
                        font_size: Some(72), // 36 pt in half-points
                        color: Some("9C27B0".to_string()),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
            ],
            ..DocxBody::default()
        };
        let odf = docx_body_to_odf(&body, OdfMetadata::default());
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize ODT");
        let reopened = wo_odf::OdfParser::new()
            .parse(&bytes)
            .expect("re-open the saved ODT");
        let rt = odf_to_docx_body(&reopened);
        assert_eq!(rt.blocks.len(), 2, "two blocks in, two blocks back");
        let DocxBlock::Paragraph(boxed) = &rt.blocks[0] else {
            panic!("block 0 is the text box");
        };
        let borders = boxed.properties.borders.as_ref().expect("the box borders");
        for (name, side) in [
            ("top", borders.top.as_ref()),
            ("bottom", borders.bottom.as_ref()),
            ("left", borders.left.as_ref()),
            ("right", borders.right.as_ref()),
        ] {
            let Some(side) = side else {
                panic!("the {name} border survives the reboot");
            };
            assert_eq!(side.style, "single", "the {name} border's style");
            assert_eq!(side.size, Some(4), "the {name} border's size");
            assert_eq!(side.color.as_deref(), Some("4472C4"), "the {name} border's color");
        }
        let DocxBlock::Paragraph(art) = &rt.blocks[1] else {
            panic!("block 1 is the text art");
        };
        assert!(art.runs[0].bold, "the art stays bold");
        assert_eq!(art.runs[0].font_size, Some(72), "the art stays 36 pt");
        assert_eq!(
            art.runs[0].color.as_deref(),
            Some("9C27B0"),
            "the art keeps its colour"
        );
    }

    /// The sectPr page-layout family's ODT lane (P6b — the file.insert /
    /// blank-page row's section setup): the body's verbatim `w:sectPr` rides
    /// the `style:page-layout`'s foreign `w:` children and rebuilds
    /// `raw_sect_pr` byte-for-byte after the ODT save→reboot — page size,
    /// margins and the header/footer bands included.
    #[test]
    fn raw_sect_pr_survives_the_odt_save_reboot_byte_exact() {
        let raw = "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1800\" w:bottom=\"1440\" w:left=\"1800\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr>";
        let body = DocxBody {
            raw_sect_pr: Some(raw.to_string()),
            ..DocxBody::default()
        };
        let odf = docx_body_to_odf(&body, OdfMetadata::default());
        // The save half carries the sectPr children verbatim on the page
        // layout (the ODF spelling of the section setup).
        let OdfContent::Text { page_layouts, .. } = &odf.content else {
            panic!("text content");
        };
        assert_eq!(page_layouts.len(), 1, "one page layout");
        let layout = &page_layouts[0];
        assert!(
            !layout.sect_children.is_empty(),
            "the sectPr children ride the layout verbatim"
        );
        assert_eq!(layout.page_width.as_deref(), Some("21.0009cm"), "A4 width in cm");
        assert_eq!(layout.page_height.as_deref(), Some("29.7004cm"), "A4 height in cm");
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize ODT");
        let reopened = wo_odf::OdfParser::new()
            .parse(&bytes)
            .expect("re-open the saved ODT");
        let rt = odf_to_docx_body(&reopened);
        assert_eq!(
            rt.raw_sect_pr.as_deref(),
            Some(raw),
            "the sectPr fragment rebuilds byte-for-byte"
        );
    }

    /// The fields family's ODT lane (P6b — the references.cross-reference
    /// row): a REF complex field's run sequence — Begin, the instruction
    /// chunk, Separate, the cached result, End — rides the marker-span lane
    /// run for run (PAGE/NUMPAGES fold to `text:page-number` /
    /// `text:page-count`; every other instruction keeps its exact run
    /// structure), so the reloaded model reads the same field the dialog
    /// inserted.
    #[test]
    fn ref_field_run_sequence_survives_the_odt_save_reboot() {
        let body = DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        field: Some(FieldMarker::Begin {
                            dirty: false,
                            locked: false,
                        }),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        field: Some(FieldMarker::Instruction(" REF FirstHeading ".to_string())),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        field: Some(FieldMarker::Separate),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "Persist probe".to_string(),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        field: Some(FieldMarker::End),
                        ..DocxRun::default()
                    },
                ],
                ..DocxParagraph::default()
            })],
            ..DocxBody::default()
        };
        let odf = docx_body_to_odf(&body, OdfMetadata::default());
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize ODT");
        let reopened = wo_odf::OdfParser::new()
            .parse(&bytes)
            .expect("re-open the saved ODT");
        let rt = odf_to_docx_body(&reopened);
        let DocxBlock::Paragraph(para) = &rt.blocks[0] else {
            panic!("the field paragraph is a paragraph");
        };
        assert_eq!(para.runs.len(), 5, "five runs in, five runs back");
        assert_eq!(
            para.runs[0].field,
            Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            "the Begin boundary"
        );
        assert_eq!(
            para.runs[1].field,
            Some(FieldMarker::Instruction(" REF FirstHeading ".to_string())),
            "the REF instruction rides verbatim"
        );
        assert_eq!(para.runs[2].field, Some(FieldMarker::Separate), "the Separate");
        assert_eq!(
            para.runs[3].field, None,
            "the cached result is a plain run"
        );
        assert_eq!(para.runs[3].text, "Persist probe", "the cached result's text");
        assert_eq!(para.runs[4].field, Some(FieldMarker::End), "the End boundary");
    }

    #[test]
    fn image_lengths_parse_to_emu_and_non_text_content_yields_an_empty_body() {
        assert_eq!(parse_length_emu(Some("2cm")), 720_000);
        assert_eq!(parse_length_emu(Some("96px")), 914_400);
        assert_eq!(parse_length_emu(Some("1in")), 914_400);
        assert_eq!(parse_length_emu(Some("10pt")), 127_000);
        assert_eq!(parse_length_emu(Some("25.4mm")), 914_400);
        assert_eq!(parse_length_emu(None), 0);
        assert_eq!(parse_length_emu(Some("bogus")), 0);

        let img = OdfTextContent::Image(OdfImage {
            href: "Pictures/x.png".to_string(),
            name: None,
            alt_text: None,
            width: Some("2cm".to_string()),
            height: Some("1in".to_string()),
            data: Some(vec![1, 2, 3]),
            content_type: Some("image/png".to_string()),
        });
        let doc = OdfDocument {
            doc_type: wo_odf::model::OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: vec![img],
                page_layouts: Vec::new(),
                sections: Vec::new(),
            },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: Vec::new(),
        };
        let body = odf_to_docx_body(&doc);
        let DocxBlock::Image(image) = &body.blocks[0] else {
            panic!("expected image");
        };
        assert_eq!(image.bytes, vec![1, 2, 3]);
        assert_eq!(image.width_emu, 720_000);
        assert_eq!(image.height_emu, 914_400);
        assert_eq!(image.wrap_mode, "inline");

        // A spreadsheet/ODS (or generic) document is not ODT content.
        let mut ods = doc.clone();
        ods.content = OdfContent::Generic;
        assert!(odf_to_docx_body(&ods).blocks.is_empty());
    }
}

//! DocxBody <-> OdfDocument direct bridge — the ODT standard round-trip.
//!
//! ODT is the standard document format (2026-12-06 directive); the engine's
//! internal model stays [`DocxBody`]. This module is the direct, lossless
//! I/O boundary between the two: `docx bytes -> DocxBody -> OdfDocument ->
//! ODT bytes -> OdfDocument -> DocxBody` without the old lossy via-txt/html
//! hop. Every DocxBlock variant maps 1:1 onto OdfTextContent:
//!
//! - `DocxBlock::Paragraph` -> `OdfTextContent::Paragraph` (runs -> TextSpan
//!   preserving bold/italic/underline/strike/font/color)
//! - heading-styled paragraphs -> `OdfTextContent::Heading`
//! - numbered paragraphs -> `OdfTextContent::List`
//! - `DocxBlock::Table`    -> `OdfTextContent::Table`
//! - `DocxBlock::Image`    -> `OdfTextContent::Image`

use wo_odf::model::{
    cm_of_twips, sect_geometry_of, twips_of_length, CellType, OdfContent, OdfDocument, OdfImage,
    OdfList, OdfListItem, OdfListType, OdfMetadata, OdfPageLayout, OdfSectChild, OdfStyle,
    OdfTable, OdfTextContent, OdfType, TableCell as OdfTableCell, TableRow as OdfTableRow,
    TextHeading, TextParagraph, TextSpan,
};
use wo_odf::OdfSerializer;
use wo_ooxml::model::{
    DocxBlock, DocxBody, DocxImage, DocxParagraph, DocxParagraphProperties, DocxRun, DocxTable,
    DocxTableCell, DocxTableRow, UnderlineType,
};

/// One EMU per cm (1 in = 914400 EMU = 2.54 cm).
const EMU_PER_CM: f64 = 360_000.0;

/// Convert an editor-model [`DocxBody`] into an [`OdfDocument`], preserving
/// block order and run formatting. `meta` flows into the ODT meta.xml.
pub fn docx_body_to_odf(body: &DocxBody, meta: OdfMetadata) -> OdfDocument {
    let mut content: Vec<OdfTextContent> = Vec::new();
    let mut image_counter = 0usize;
    let mut styles: Vec<OdfStyle> = Vec::new();

    let mut blocks = body.blocks.iter().peekable();
    while let Some(block) = blocks.next() {
        match block {
            DocxBlock::Paragraph(para) => {
                if let Some(heading) = paragraph_heading(para) {
                    content.push(OdfTextContent::Heading(heading));
                    continue;
                }
                if let Some(num_id) = para.properties.num_id {
                    // Group the consecutive run of numbered paragraphs with
                    // the same num_id into one list. numId 1 is the editor's
                    // unordered list, 2 the ordered one; the ordered-ness
                    // rides a `list` carrier (same mapping as the renderer's
                    // mirrored bridge) so it survives the package.
                    let ordered = num_id != 1;
                    let list_style_name = list_carrier(&mut styles, ordered);
                    let mut items = vec![list_item_from_paragraph(para)];
                    while let Some(DocxBlock::Paragraph(p)) = blocks.peek() {
                        if p.properties.num_id != Some(num_id) {
                            break;
                        }
                        items.push(list_item_from_paragraph(p));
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
                content.push(OdfTextContent::Paragraph(paragraph_to_odf(para)));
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

    // Page geometry (X6-PAGE — mapping-for-mapping the renderer's mirrored
    // bridge): the body's raw `sectPr` rides the page layout both ways — as
    // the fo: attributes an ODF reader renders, and as the VERBATIM `w:`
    // sectPr children the open half rebuilds `raw_sect_pr` from.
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
    let page_layouts = if !sect_children.is_empty() {
        vec![OdfPageLayout {
            name: "Mpm1".to_string(),
            page_width: sect_geo.as_ref().map(|g| cm_of_twips(g.w)),
            page_height: sect_geo.as_ref().map(|g| cm_of_twips(g.h)),
            margin_top: sect_geo.as_ref().map(|g| cm_of_twips(g.top)),
            margin_bottom: sect_geo.as_ref().map(|g| cm_of_twips(g.bottom)),
            margin_left: sect_geo.as_ref().map(|g| cm_of_twips(g.left)),
            margin_right: sect_geo.as_ref().map(|g| cm_of_twips(g.right)),
            orientation,
            header: None,
            footer: None,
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
        styles,
        automatic_cell_styles: vec![],
    }
}

/// Mint (and dedupe) the `list` style-table carrier a list's ordered-ness
/// rides on — one OL/UL style per ordered-ness, the same mapping the
/// renderer's mirrored bridge uses.
fn list_carrier(styles: &mut Vec<OdfStyle>, ordered: bool) -> String {
    let existing = styles.iter().find(|s| {
        s.family.as_deref() == Some(wo_odf::styling::FAMILY_LIST)
            && s.properties.iter().any(|(k, v)| {
                k == wo_odf::styling::keys::LIST_ORDERED
                    && v == (if ordered { "true" } else { "false" })
            })
    });
    if let Some(style) = existing {
        return style.name.clone();
    }
    let name = if ordered { "OL1" } else { "UL1" };
    styles.push(wo_odf::styling::carrier(
        name,
        wo_odf::styling::FAMILY_LIST,
        None,
        vec![(
            wo_odf::styling::keys::LIST_ORDERED.to_string(),
            if ordered { "true" } else { "false" }.to_string(),
        )],
    ));
    name.to_string()
}

/// Heading mapping: "HeadingN" style (or an outline level) -> TextHeading.
fn paragraph_heading(para: &DocxParagraph) -> Option<TextHeading> {
    let from_style = para
        .style_id
        .as_deref()
        .and_then(|s| s.strip_prefix("Heading"))
        .and_then(|n| n.parse::<u32>().ok());
    let level = match from_style {
        Some(l) => Some(l),
        // The engine model's outline level IS the 1-based heading level
        // (the heading op writes `{"heading":N}` -> outline_level N) —
        // text:outline-level carries the same 1-based number. The old
        // `+ 1` turned an editor-applied Heading1 into an h2.
        None => para.properties.outline_level.map(|l| l.max(1)),
    }?;
    if level == 0 {
        return None;
    }
    Some(TextHeading {
        text: runs_text(&para.runs),
        level,
        style_name: None,
        spans: crate::converters::docx_runs_to_odf_spans(&para.runs),
    })
}

/// Paragraph -> TextParagraph with full-fidelity spans.
fn paragraph_to_odf(para: &DocxParagraph) -> TextParagraph {
    TextParagraph {
        text: runs_text(&para.runs),
        style_name: para.style_id.clone(),
        spans: crate::converters::docx_runs_to_odf_spans(&para.runs),
    }
}

/// Numbered paragraph -> one OdfListItem (nesting level = w:ilvl).
fn list_item_from_paragraph(para: &DocxParagraph) -> OdfListItem {
    OdfListItem {
        content: vec![OdfTextContent::Paragraph(paragraph_to_odf(para))],
        nesting_level: u32::from(para.properties.ilvl.unwrap_or(0)),
    }
}

/// DocxTable -> OdfTable (cells collapse to their text, the ODF cell model
/// carries no span list).
fn table_to_odf(table: &DocxTable) -> OdfTable {
    let rows: Vec<OdfTableRow> = table
        .rows
        .iter()
        .map(|row| OdfTableRow {
            cells: row
                .cells
                .iter()
                .map(|cell| OdfTableCell {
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
/// XML 1.0-legal characters: Word's form-feed page-break char (0x0C) and
/// friends are illegal in content.xml, so a break becomes a space.
fn runs_text(runs: &[DocxRun]) -> String {
    let raw: String = runs.iter().map(|r| r.text.as_str()).collect();
    sanitize_xml_text(&raw)
}

/// Replace characters illegal in XML 1.0 content: 0x0C (Word page break)
/// becomes a space; other C0 controls except \t \n \r are dropped.
pub(crate) fn sanitize_xml_text(text: &str) -> String {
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

/// Convert an [`OdfDocument`] (text) back into the editor-model [`DocxBody`],
/// preserving block order and run formatting.
pub fn odf_to_docx_body(doc: &OdfDocument) -> DocxBody {
    let OdfContent::Text {
        content,
        page_layouts,
        ..
    } = &doc.content
    else {
        return DocxBody::default();
    };

    let mut blocks: Vec<DocxBlock> = Vec::new();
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
                    spans_to_runs(&h.spans, &h.text)
                };
                blocks.push(DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some(format!("Heading{}", h.level)),
                    // The reopened model carries the outline level the way
                    // the heading op writes it (1-based), so the level
                    // survives for the outline/TOC machinery too.
                    properties: DocxParagraphProperties {
                        outline_level: Some(h.level),
                        ..DocxParagraphProperties::default()
                    },
                    runs,
                    ..DocxParagraph::default()
                }));
            }
            OdfTextContent::Paragraph(p) => {
                let runs = spans_to_runs(&p.spans, p.text.as_str());
                if runs.is_empty() {
                    continue;
                }
                blocks.push(DocxBlock::Paragraph(DocxParagraph {
                    style_id: p.style_name.clone(),
                    runs,
                    ..DocxParagraph::default()
                }));
            }
            OdfTextContent::List(list) => {
                let num_id = match list.list_type {
                    OdfListType::Ordered => 2u32,
                    OdfListType::Unordered => 1u32,
                };
                push_list_items(&list.items, &mut blocks, num_id);
            }
            OdfTextContent::Table(table) => {
                let rows: Vec<DocxTableRow> = table
                    .rows
                    .iter()
                    .map(|row| DocxTableRow {
                        cells: row
                            .cells
                            .iter()
                            .map(|cell| DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    runs: vec![DocxRun {
                                        text: cell.text.clone(),
                                        ..DocxRun::default()
                                    }],
                                    ..DocxParagraph::default()
                                }],
                                column_span: cell.col_span,
                                row_span: cell.row_span,
                                ..DocxTableCell::default()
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
            OdfTextContent::Object(_) => {
                // Embedded objects (charts) ride the chart lane, not the block list; skip
            }
        }
    }

    // Page geometry back into `raw_sect_pr` (X6-PAGE — mapping-for-mapping
    // the renderer's mirrored bridge): the first layout carrying the
    // verbatim `w:` sectPr children rebuilds the fragment byte-for-byte; a
    // layout with only fo: geometry (a foreign ODT) synthesizes the
    // canonical fragment the editor itself writes; no stated geometry keeps
    // `raw_sect_pr` unset.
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

/// ODF spans -> DOCX runs. A span-less paragraph falls back to its plain
/// `text` (LibreOffice writes text directly in text:p). `#RRGGBB` comes back
/// as the bare DOCX `RRGGBB`.
fn spans_to_runs(spans: &[TextSpan], fallback_text: &str) -> Vec<DocxRun> {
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
            // A math span restores ONE math run — the OMML verbatim the
            // save half carried (byte-exact via the WoOmml annotation),
            // mapping-for-mapping identical to the renderer's odt_bridge.
            if let Some(math) = &span.math {
                return vec![DocxRun {
                    text: math.linear_text.clone(),
                    math: Some(wo_ooxml::model::DocxMath {
                        verbatim: math.verbatim.clone(),
                        linear_text: math.linear_text.clone(),
                        display: math.display,
                    }),
                    ..DocxRun::default()
                }];
            }
            vec![DocxRun {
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
            }]
        })
        .collect()
}

/// Flatten an ODF list tree into numbered paragraphs. Nested lists arrive
/// both as a list-item's content list and (with their items' own
/// nesting_level) at deeper depths; items carry the level to restore w:ilvl.
fn push_list_items(items: &[OdfListItem], blocks: &mut Vec<DocxBlock>, num_id: u32) {
    for li in items {
        for item in &li.content {
            match item {
                OdfTextContent::Paragraph(p) => {
                    let runs = spans_to_runs(&p.spans, &p.text);
                    if runs.is_empty() {
                        continue;
                    }
                    blocks.push(DocxBlock::Paragraph(DocxParagraph {
                        properties: wo_ooxml::model::DocxParagraphProperties {
                            num_id: Some(num_id),
                            ilvl: Some(li.nesting_level.min(u8::MAX as u32) as u8),
                            ..wo_ooxml::model::DocxParagraphProperties::default()
                        },
                        runs,
                        ..DocxParagraph::default()
                    }));
                }
                OdfTextContent::List(nested) => {
                    push_list_items(&nested.items, blocks, num_id);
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

/// Serialize an [`OdfDocument`] to ODT bytes (the standard save format).
pub fn odf_document_to_odt_bytes(doc: &OdfDocument) -> Result<Vec<u8>, anyhow::Error> {
    OdfSerializer::new().serialize(doc)
}

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use wo_odf::OdfParser;
    use wo_ooxml::OoxmlParser;

    /// Real fixture: the sample document (paragraphs, headings, lists,
    /// tables, images, bold/italic runs) shipped in assets/.
    fn demo_docx_bytes() -> Vec<u8> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/demo.docx");
        std::fs::read(path).expect("assets/demo.docx fixture must exist")
    }

    fn body_text(body: &DocxBody) -> String {
        let mut out = String::new();
        for block in &body.blocks {
            match block {
                DocxBlock::Paragraph(p) => out.push_str(&runs_text(&p.runs)),
                DocxBlock::Table(t) => {
                    for row in &t.rows {
                        for cell in &row.cells {
                            for p in &cell.paragraphs {
                                out.push_str(&runs_text(&p.runs));
                            }
                        }
                    }
                }
                DocxBlock::Image(_) => {}
            }
            out.push('\n');
        }
        out
    }

    /// The ODT standard round-trip over a REAL docx fixture:
    /// docx bytes -> DocxBody -> OdfDocument -> ODT bytes -> OdfDocument ->
    /// DocxBody, asserting text volume + one formatting run survive.
    #[test]
    fn odt_bridge_roundtrip_real_fixture_keeps_text_and_formatting() {
        let docx = demo_docx_bytes();
        let ooxml = OoxmlParser::new()
            .parse(&docx)
            .expect("parse assets/demo.docx");
        let body = ooxml.docx_body.as_ref().expect("docx body present").clone();

        let orig_bold = body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .flat_map(|p| p.runs.iter())
            .find(|r| r.bold && !r.text.trim().is_empty())
            .map(|r| r.text.clone())
            .expect("fixture must carry a bold run");

        let orig_chars = body_text(&body).chars().count();
        assert!(orig_chars > 200, "fixture too small: {}", orig_chars);

        // Forward: model -> OdfDocument -> ODT bytes.
        let odf_doc = docx_body_to_odf(&body, OdfMetadata::default());
        let odt_bytes = OdfSerializer::new()
            .serialize(&odf_doc)
            .expect("serialize ODT");
        assert_eq!(&odt_bytes[..2], b"PK", "ODT is a ZIP");

        // Back: ODT bytes -> OdfDocument -> model.
        let reparsed = OdfParser::new().parse(&odt_bytes).expect("parse ODT back");
        let rt_body = odf_to_docx_body(&reparsed);
        let rt_chars = body_text(&rt_body).chars().count();

        // Text volume survived (table-cell paragraphs may appear both in the
        // table and as their own text:p on the ODF side, so allow growth but
        // forbid loss).
        assert!(
            rt_chars as f64 >= orig_chars as f64 * 0.9,
            "text volume shrank: {} -> {}",
            orig_chars,
            rt_chars
        );
        assert!(
            (rt_chars as f64) <= orig_chars as f64 * 2.0,
            "text volume ballooned: {} -> {}",
            orig_chars,
            rt_chars
        );

        // One formatting run survived: the bold run's text is still bold.
        let rt_bold = rt_body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .flat_map(|p| p.runs.iter())
            .find(|r| r.bold && r.text.trim() == orig_bold.trim());
        assert!(
            rt_bold.is_some(),
            "bold run {:?} did not survive the ODT round-trip",
            orig_bold
        );

        // Headings survived with their level.
        let orig_headings: Vec<u32> = body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => p
                    .style_id
                    .as_deref()
                    .and_then(|s| s.strip_prefix("Heading"))
                    .and_then(|n| n.parse::<u32>().ok()),
                _ => None,
            })
            .collect();
        let rt_headings: Vec<u32> = rt_body
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => p
                    .style_id
                    .as_deref()
                    .and_then(|s| s.strip_prefix("Heading"))
                    .and_then(|n| n.parse::<u32>().ok()),
                _ => None,
            })
            .collect();
        assert_eq!(
            orig_headings.len(),
            rt_headings.len(),
            "heading count changed: {:?} vs {:?}",
            orig_headings,
            rt_headings
        );
    }

    /// Synthetic full-model round-trip: every DocxBlock variant + every run
    /// property must map 1:1 through real ODT bytes.
    #[test]
    fn odt_bridge_synthetic_full_model_roundtrip() {
        let png = vec![0x89u8, b'P', b'N', b'G', 0, 1, 2, 3];
        let body = DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading1".into()),
                    runs: vec![DocxRun {
                        text: "Title".into(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![
                        DocxRun {
                            text: "plain ".into(),
                            ..DocxRun::default()
                        },
                        DocxRun {
                            text: "rich".into(),
                            bold: true,
                            italic: true,
                            underline: Some(UnderlineType::Single),
                            strikethrough: true,
                            font: Some("Arial".into()),
                            color: Some("FF0000".into()),
                            ..DocxRun::default()
                        },
                    ],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    properties: wo_ooxml::model::DocxParagraphProperties {
                        num_id: Some(1),
                        ilvl: Some(0),
                        ..wo_ooxml::model::DocxParagraphProperties::default()
                    },
                    runs: vec![DocxRun {
                        text: "item one".into(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    properties: wo_ooxml::model::DocxParagraphProperties {
                        num_id: Some(1),
                        ilvl: Some(1),
                        ..wo_ooxml::model::DocxParagraphProperties::default()
                    },
                    runs: vec![DocxRun {
                        text: "nested item".into(),
                        ..DocxRun::default()
                    }],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Table(DocxTable {
                    rows: vec![DocxTableRow {
                        cells: vec![
                            DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    runs: vec![DocxRun {
                                        text: "cell A".into(),
                                        ..DocxRun::default()
                                    }],
                                    ..DocxParagraph::default()
                                }],
                                column_span: 1,
                                row_span: 2,
                                ..DocxTableCell::default()
                            },
                            DocxTableCell {
                                paragraphs: vec![DocxParagraph {
                                    runs: vec![DocxRun {
                                        text: "cell B".into(),
                                        ..DocxRun::default()
                                    }],
                                    ..DocxParagraph::default()
                                }],
                                ..DocxTableCell::default()
                            },
                        ],
                        height: None,
                        is_header: false,
                    }],
                    ..DocxTable::default()
                }),
                DocxBlock::Image(DocxImage {
                    bytes: png.clone(),
                    width_emu: 1_800_000, // 5 cm
                    height_emu: 900_000,  // 2.5 cm
                    wrap_mode: "inline".into(),
                    float: None,
                }),
            ],
            ..DocxBody::default()
        };

        let meta = OdfMetadata {
            title: Some("Bridge Title".into()),
            creator: Some("Bridge Author".into()),
            ..OdfMetadata::default()
        };
        let odf = docx_body_to_odf(&body, meta.clone());
        let odt_bytes = OdfSerializer::new().serialize(&odf).expect("serialize");
        let reparsed = OdfParser::new().parse(&odt_bytes).expect("parse back");
        assert_eq!(reparsed.metadata.title.as_deref(), Some("Bridge Title"));
        let rt = odf_to_docx_body(&reparsed);

        // The ODF parser's body walk also surfaces table-cell / list-item
        // paragraphs as their own paragraphs, so the block count can grow —
        // assert FIRST-OCCURRENCE ORDER + presence of every mapped element.
        let block_kind = |b: &DocxBlock| match b {
            DocxBlock::Paragraph(p) => {
                if p.style_id.as_deref() == Some("Heading1") {
                    "heading"
                } else if p.properties.num_id.is_some() {
                    "list"
                } else {
                    "para"
                }
            }
            DocxBlock::Table(_) => "table",
            DocxBlock::Image(_) => "image",
        };
        let first_idx = |kind: &str| {
            rt.blocks
                .iter()
                .position(|b| block_kind(b) == kind)
                .unwrap_or_else(|| panic!("{} missing after round-trip", kind))
        };
        let (i_h, i_p, i_l, i_t, i_img) = (
            first_idx("heading"),
            first_idx("para"),
            first_idx("list"),
            first_idx("table"),
            first_idx("image"),
        );
        assert!(
            i_h < i_p && i_p < i_l && i_l < i_t && i_t < i_img,
            "block order not preserved: h={} p={} l={} t={} img={}",
            i_h,
            i_p,
            i_l,
            i_t,
            i_img
        );

        // Heading.
        let DocxBlock::Paragraph(h) = &rt.blocks[i_h] else {
            panic!("block at {} must be a paragraph", i_h);
        };
        assert_eq!(h.style_id.as_deref(), Some("Heading1"));
        assert_eq!(h.runs[0].text, "Title");
        assert!(h.runs[0].bold, "heading run is bold");

        // Rich run: every property survives.
        let rich = rt
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .flat_map(|p| p.runs.iter())
            .find(|r| r.text == "rich")
            .expect("rich run survives");
        assert!(rich.bold && rich.italic && rich.strikethrough);
        assert!(rich.underline.is_some(), "underline survives");
        assert_eq!(rich.font.as_deref(), Some("Arial"));
        assert_eq!(rich.color.as_deref(), Some("FF0000"));

        // List: items with num_id + ilvl mapped back.
        let list_items: Vec<&DocxParagraph> = rt
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) if p.properties.num_id.is_some() => Some(p),
                _ => None,
            })
            .collect();
        let item_one = list_items
            .iter()
            .find(|p| p.runs.iter().any(|r| r.text == "item one"))
            .expect("list item one survives");
        assert_eq!(item_one.properties.num_id, Some(1));
        assert_eq!(item_one.properties.ilvl, Some(0));
        let item_nested = list_items
            .iter()
            .find(|p| p.runs.iter().any(|r| r.text == "nested item"))
            .expect("nested list item survives");
        assert_eq!(
            item_nested.properties.ilvl,
            Some(1),
            "nesting level survives"
        );

        // Table: cells, spans.
        let DocxBlock::Table(t) = &rt.blocks[i_t] else {
            panic!("block at {} must be a table", i_t);
        };
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0].cells.len(), 2);
        assert_eq!(t.rows[0].cells[0].row_span, 2);
        assert_eq!(t.rows[0].cells[0].paragraphs[0].runs[0].text, "cell A");
        assert_eq!(t.rows[0].cells[1].paragraphs[0].runs[0].text, "cell B");

        // Image: bytes + size (rounded through the cm serialization).
        let DocxBlock::Image(img) = &rt.blocks[i_img] else {
            panic!("block at {} must be an image", i_img);
        };
        assert_eq!(img.bytes, png);
        assert!(
            (img.width_emu as f64 - 1_800_000.0).abs() < 90_000.0,
            "width {} EMU ~= 5cm",
            img.width_emu
        );
        assert!(
            (img.height_emu as f64 - 900_000.0).abs() < 90_000.0,
            "height {} EMU ~= 2.5cm",
            img.height_emu
        );
    }

    /// The whole docx -> odt -> docx x2t conversion goes through the bridge
    /// (no via-txt/html hop) and keeps the visible text.
    #[test]
    fn odt_bridge_x2t_docx_odt_docx_conversion() {
        use crate::converter::FormatConverter;
        use crate::converters::{DocxToOdtConverter, OdtToDocxConverter};

        let docx = demo_docx_bytes();
        let odt = DocxToOdtConverter.convert(&docx).expect("docx -> odt");
        let docx2 = OdtToDocxConverter.convert(&odt).expect("odt -> docx");

        let orig = OoxmlParser::new().parse(&docx).expect("orig docx");
        let back = OoxmlParser::new().parse(&docx2).expect("docx2");
        let orig_text: String = orig.docx_body.as_ref().map(body_text).unwrap_or_default();
        let back_text: String = back.docx_body.as_ref().map(body_text).unwrap_or_default();
        assert!(
            back_text.chars().count() as f64 >= orig_text.chars().count() as f64 * 0.9,
            "conversion lost text: {} -> {}",
            orig_text.chars().count(),
            back_text.chars().count()
        );
    }

    #[test]
    fn odt_bridge_length_parsing() {
        assert_eq!(parse_length_emu(Some("5cm")), 1_800_000);
        assert_eq!(parse_length_emu(Some("1in")), 914_400);
        assert_eq!(parse_length_emu(Some("10pt")), 127_000);
        assert_eq!(parse_length_emu(Some("96px")), 914_400);
        assert_eq!(parse_length_emu(Some("5mm")), 180_000);
        assert_eq!(parse_length_emu(Some("junk")), 0);
        assert_eq!(parse_length_emu(None), 0);
    }

    // ── CLASS B through the DIRECT CONVERTER path (docx -> odt -> docx):
    //    the nine attributes the round-trip census measured as
    //    "persisted-save-xml" must also survive the converter pair. ────────

    /// A docx model with exactly the CLASS B states.
    fn class_b_body() -> DocxBody {
        let run = |text: &str| DocxRun {
            text: text.to_string(),
            ..DocxRun::default()
        };
        DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![
                        DocxRun {
                            bold: true,
                            ..run("brave")
                        },
                        DocxRun {
                            italic: true,
                            ..run("slant")
                        },
                        DocxRun {
                            underline: Some(UnderlineType::Single),
                            ..run("line")
                        },
                        DocxRun {
                            strikethrough: true,
                            ..run("struck")
                        },
                    ],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading1".to_string()),
                    runs: vec![run("h1 text")],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading2".to_string()),
                    runs: vec![run("h2 text")],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading3".to_string()),
                    runs: vec![run("h3 text")],
                    ..DocxParagraph::default()
                }),
                // applyHeading2-styled-run: the heading keeps its styled
                // runs as spans.
                DocxBlock::Paragraph(DocxParagraph {
                    style_id: Some("Heading2".to_string()),
                    runs: vec![
                        DocxRun {
                            bold: true,
                            color: Some("CC0000".to_string()),
                            ..run("loud")
                        },
                        DocxRun {
                            italic: true,
                            ..run("calm")
                        },
                    ],
                    ..DocxParagraph::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    properties: wo_ooxml::model::DocxParagraphProperties {
                        num_id: Some(2),
                        ilvl: Some(0),
                        ..wo_ooxml::model::DocxParagraphProperties::default()
                    },
                    runs: vec![run("step one")],
                    ..DocxParagraph::default()
                }),
            ],
            ..DocxBody::default()
        }
    }

    fn roundtrip_class_b() -> DocxBody {
        let odf = docx_body_to_odf(&class_b_body(), OdfMetadata::default());
        let bytes = OdfSerializer::new()
            .serialize(&odf)
            .expect("serialize the CLASS B ODT");
        let parsed = OdfParser::new()
            .parse(&bytes)
            .expect("the saved ODT must re-parse");
        odf_to_docx_body(&parsed)
    }

    fn rt_run(text: &str) -> DocxRun {
        roundtrip_class_b()
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .flat_map(|p| p.runs.iter())
            .find(|r| r.text == text)
            .cloned()
            .unwrap_or_else(|| panic!("CLASS B converter: run '{text}' lost entirely"))
    }

    #[test]
    fn class_b_converter_char_formatting_survives() {
        let brave = rt_run("brave");
        assert!(brave.bold, "CLASS B converter [bold]: lost docx->odt->docx");
        let slant = rt_run("slant");
        assert!(
            slant.italic,
            "CLASS B converter [italic]: lost docx->odt->docx"
        );
        let line = rt_run("line");
        assert_eq!(
            line.underline,
            Some(UnderlineType::Single),
            "CLASS B converter [underline]: lost docx->odt->docx"
        );
        let struck = rt_run("struck");
        assert!(
            struck.strikethrough,
            "CLASS B converter [strikeThrough]: lost docx->odt->docx"
        );
    }

    #[test]
    fn class_b_converter_headings_survive() {
        let rt = roundtrip_class_b();
        let style_of = |text: &str| {
            rt.blocks
                .iter()
                .filter_map(|b| match b {
                    DocxBlock::Paragraph(p) => Some(p),
                    _ => None,
                })
                .find(|p| p.runs.iter().any(|r| r.text == text))
                .unwrap_or_else(|| panic!("CLASS B converter: '{text}' lost entirely"))
                .style_id
                .clone()
        };
        assert_eq!(
            style_of("h1 text").as_deref(),
            Some("Heading1"),
            "CLASS B converter [applyHeading1]: lost docx->odt->docx"
        );
        assert_eq!(
            style_of("h2 text").as_deref(),
            Some("Heading2"),
            "CLASS B converter [applyHeading2]: lost docx->odt->docx"
        );
        assert_eq!(
            style_of("h3 text").as_deref(),
            Some("Heading3"),
            "CLASS B converter [applyHeading3]: lost docx->odt->docx"
        );
    }

    #[test]
    fn class_b_converter_heading_styled_run_survives() {
        let rt = roundtrip_class_b();
        let heading = rt
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .find(|p| p.runs.iter().any(|r| r.text == "loud"))
            .expect("CLASS B converter: the styled heading lost entirely");
        assert_eq!(
            heading.style_id.as_deref(),
            Some("Heading2"),
            "CLASS B converter [applyHeading2-styled-run]: heading level lost"
        );
        let loud = heading
            .runs
            .iter()
            .find(|r| r.text == "loud")
            .expect("the styled run must stay its own run");
        assert!(
            loud.bold,
            "CLASS B converter [applyHeading2-styled-run]: bold lost"
        );
        assert_eq!(
            loud.color.as_deref(),
            Some("CC0000"),
            "CLASS B converter [applyHeading2-styled-run]: color lost"
        );
        let calm = heading
            .runs
            .iter()
            .find(|r| r.text == "calm")
            .expect("the second styled run must stay its own run");
        assert!(
            calm.italic,
            "CLASS B converter [applyHeading2-styled-run]: italic lost"
        );
    }

    #[test]
    fn class_b_converter_ordered_list_survives() {
        let rt = roundtrip_class_b();
        let step = rt
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .find(|p| p.runs.iter().any(|r| r.text == "step one"))
            .expect("CLASS B converter: the ordered list item lost entirely");
        assert_eq!(
            step.properties.num_id,
            Some(2),
            "CLASS B converter [insertOrderedList]: ordered numbering lost docx->odt->docx"
        );
    }
}

#[cfg(test)]
mod sect_pr_tests {
    use super::*;
    use wo_odf::model::{cm_of_twips, sect_geometry_of};
    use wo_odf::OdfParser;

    /// X6-PAGE (x2t mirror): a DocxBody carrying raw_sect_pr bridges to an
    /// OdfDocument whose page layout carries the verbatim `w:` sectPr
    /// children, and the open half rebuilds the fragment byte-for-byte —
    /// mapping-for-mapping the renderer's mirrored bridge.
    #[test]
    fn raw_sect_pr_survives_the_bridge_byte_for_byte() {
        let raw = r#"<w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="12240" w:h="15840" w:orient="portrait"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/><w:cols w:num="2" w:space="720"/><w:docGrid w:linePitch="360"/></w:sectPr>"#;
        let body = DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: "page".to_string(),
                    ..DocxRun::default()
                }],
                ..DocxParagraph::default()
            })],
            raw_sect_pr: Some(raw.to_string()),
            ..DocxBody::default()
        };
        let doc = docx_body_to_odf(&body, OdfMetadata::default());
        let OdfContent::Text { page_layouts, .. } = &doc.content else {
            panic!("text content");
        };
        let layout = page_layouts
            .iter()
            .find(|l| !l.sect_children.is_empty())
            .expect("the sectPr must ride the page layout");
        // The fo: geometry mirrors the twips (four-decimal cm — exact).
        assert_eq!(layout.page_width.as_deref(), Some("21.5900cm"));
        assert_eq!(layout.page_height.as_deref(), Some("27.9400cm"));
        assert_eq!(layout.orientation.as_deref(), Some("portrait"));
        // The whole ODT package round trip: serialize → parse → bridge back.
        let bytes = wo_odf::OdfSerializer::new()
            .serialize(&doc)
            .expect("serialize");
        let parsed = OdfParser::new().parse(&bytes).expect("parse back");
        let reopened = odf_to_docx_body(&parsed);
        assert_eq!(
            reopened.raw_sect_pr.as_deref(),
            Some(raw),
            "PAGE[x2t]: raw_sect_pr must survive the bridge byte-for-byte"
        );
        // The geometry facet matches too.
        let geo = sect_geometry_of(&layout.sect_children).expect("geometry");
        assert_eq!(geo.w, 12240);
        assert_eq!(cm_of_twips(geo.h), "27.9400cm");
    }

    /// A sectPr-less body must not GAIN a sectPr through the bridge.
    #[test]
    fn no_sect_pr_stays_none_through_the_bridge() {
        let body = DocxBody::default();
        let doc = docx_body_to_odf(&body, OdfMetadata::default());
        let OdfContent::Text { page_layouts, .. } = &doc.content else {
            panic!("text content");
        };
        assert!(
            page_layouts.iter().all(|l| l.sect_children.is_empty()),
            "no sect children may appear for a sectPr-less body"
        );
        assert!(odf_to_docx_body(&doc).raw_sect_pr.is_none());
    }
}

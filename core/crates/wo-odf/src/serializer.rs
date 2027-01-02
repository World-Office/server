//! ODF serializer — writes an `OdfDocument` to a valid ODT ZIP file.

use std::fmt::Write;

use zip::CompressionMethod;

use wo_office_utils::ArchiveWriter;

use crate::model::*;

/// Normalize an image href into a `Pictures/…` package path.
fn pictures_path(href: &str) -> String {
    if href.starts_with("Pictures/") {
        href.to_string()
    } else if let Some(rest) = href.strip_prefix('/') {
        format!("Pictures/{}", rest)
    } else {
        format!("Pictures/{}", href)
    }
}

/// Write every embedded text image (recursively through lists) into the archive.
fn write_text_images(
    content: &[OdfTextContent],
    writer: &mut ArchiveWriter,
) -> Result<(), anyhow::Error> {
    for item in content {
        match item {
            OdfTextContent::Image(img) => {
                if let Some(data) = &img.data {
                    if !img.href.is_empty() && !data.is_empty() {
                        writer.add_file(&pictures_path(&img.href), data)?;
                    }
                }
            }
            OdfTextContent::List(list) => {
                for li in &list.items {
                    write_text_images(&li.content, writer)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Write every embedded object's chart document (`Object N/content.xml`,
/// generated from the typed chart) into the archive.
fn write_text_objects(
    content: &[OdfTextContent],
    writer: &mut ArchiveWriter,
) -> Result<(), anyhow::Error> {
    let mut seen: Vec<String> = Vec::new();
    for item in content {
        walk_objects(item, &mut |obj| {
            if let Some(chart) = &obj.chart {
                let path = object_part_path(&obj.href);
                if !seen.contains(&path) {
                    seen.push(path.clone());
                    let _ = writer.add_file(&path, chart.to_xml().as_bytes());
                }
            }
        });
    }
    Ok(())
}

/// Serializes an [`OdfDocument`] into ODT bytes (ZIP archive).
pub struct OdfSerializer;

impl OdfSerializer {
    pub fn new() -> Self {
        Self
    }

    /// Serialize the document to ODT bytes.
    pub fn serialize(&self, doc: &OdfDocument) -> Result<Vec<u8>, anyhow::Error> {
        let mut writer = ArchiveWriter::new()?;

        // 1. mimetype — MUST be first entry, MUST be uncompressed (ODF spec)
        let mimetype = doc_mimetype(&doc.doc_type);
        writer.add_file_with_compression(
            "mimetype",
            mimetype.as_bytes(),
            CompressionMethod::Stored,
        )?;

        // 2. META-INF/manifest.xml
        let manifest_xml = build_manifest(doc);
        writer.add_file("META-INF/manifest.xml", manifest_xml.as_bytes())?;

        // 3. content.xml
        let content_xml = build_content_xml(doc);
        writer.add_file("content.xml", content_xml.as_bytes())?;

        // 4. Image files — write embedded images to Pictures/ (ODP shapes
        //    and ODT text images alike).
        if let OdfContent::Text {
            content, sections, ..
        } = &doc.content
        {
            write_text_images(content, &mut writer)?;
            write_text_objects(content, &mut writer)?;
            for section in sections {
                write_text_images(&section.content, &mut writer)?;
                write_text_objects(&section.content, &mut writer)?;
            }
        }
        if let OdfContent::Presentation { slides } = &doc.content {
            for slide in slides {
                for shape in &slide.shapes {
                    if let Some(img) = &shape.image_ref {
                        let image_path = if img.href.starts_with("Pictures/") {
                            img.href.clone()
                        } else if img.href.starts_with('/') {
                            format!("Pictures/{}", &img.href[1..])
                        } else {
                            format!("Pictures/{}", img.href)
                        };
                        if let Some(data) = &img.data {
                            writer.add_file(&image_path, data)?;
                        }
                    }
                }
            }
        }

        // 5. styles.xml (empty but valid)
        let styles_xml = build_styles_xml(doc);
        writer.add_file("styles.xml", styles_xml.as_bytes())?;

        // 5. meta.xml
        let meta_xml = build_meta_xml(doc);
        writer.add_file("meta.xml", meta_xml.as_bytes())?;

        let bytes = writer.finish()?;
        Ok(bytes)
    }

    /// Serialize the document to SVG bytes.
    pub fn serialize_svg(&self, doc: &OdfDocument) -> Result<Vec<u8>, anyhow::Error> {
        let mut svg = String::new();
        svg.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        svg.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" ");
        svg.push_str("xmlns:xlink=\"http://www.w3.org/1999/xlink\">\n");

        match &doc.content {
            OdfContent::Text { content, .. } => {
                for text_content in content {
                    match text_content {
                        OdfTextContent::Paragraph(paragraph) => {
                            svg.push_str(&format!(
                                "  <text x=\"0\" y=\"0\">{}</text>\n",
                                escape_xml(&paragraph.text)
                            ));
                        }
                        OdfTextContent::Heading(heading) => {
                            svg.push_str(&format!(
                                "  <text x=\"0\" y=\"0\" font-size=\"{}\">{}</text>\n",
                                heading.level * 10,
                                escape_xml(&heading.text)
                            ));
                        }
                        _ => {}
                    }
                }
            }
            OdfContent::Spreadsheet { sheets } => {
                for sheet in sheets {
                    svg.push_str("  <g transform=\"translate(0,0)\">\n");
                    for row in &sheet.rows {
                        for cell in &row.cells {
                            let x = cell.column * 100;
                            let y = cell.row * 50;
                            svg.push_str(&format!(
                                "    <rect x=\"{}\" y=\"{}\" width=\"100\" height=\"50\" ",
                                x, y
                            ));
                            svg.push_str("stroke=\"black\" fill=\"white\" />\n");
                            svg.push_str(&format!(
                                "      <text x=\"{}\" y=\"{}\">{}</text>\n",
                                x + 10,
                                y + 30,
                                escape_xml(&cell.text)
                            ));
                        }
                    }
                    svg.push_str("  </g>\n");
                }
            }
            OdfContent::Presentation { slides } => {
                for (slide_idx, slide) in slides.iter().enumerate() {
                    svg.push_str(&format!("  <!-- Slide {} -->\n", slide_idx + 1));
                    svg.push_str("  <g transform=\"translate(0,0)\">\n");
                    for shape in &slide.shapes {
                        match shape.shape_type {
                            OdpShapeType::TextBox => {
                                let x: i32 = shape.x.parse().unwrap_or(0);
                                let y: i32 = shape.y.parse().unwrap_or(0);
                                let width: i32 = shape.width.parse().unwrap_or(100);
                                let height: i32 = shape.height.parse().unwrap_or(50);
                                svg.push_str(&format!(
                                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" ",
                                    x, y, width, height
                                ));
                                svg.push_str("stroke=\"black\" fill=\"white\" />\n");
                                svg.push_str(&format!(
                                    "      <text x=\"{}\" y=\"{}\">{}</text>\n",
                                    x + 5,
                                    y + 30,
                                    escape_xml(&slide.text_content)
                                ));
                            }
                            _ => {
                                let x: i32 = shape.x.parse().unwrap_or(0);
                                let y: i32 = shape.y.parse().unwrap_or(0);
                                let width: i32 = shape.width.parse().unwrap_or(100);
                                let height: i32 = shape.height.parse().unwrap_or(50);
                                svg.push_str(&format!(
                                    "    <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" ",
                                    x, y, width, height
                                ));
                                svg.push_str("stroke=\"black\" fill=\"none\" />\n");
                            }
                        }
                    }
                    svg.push_str("  </g>\n");
                }
            }
            _ => {
                svg.push_str("  <!-- Content type not yet supported in SVG export -->\n");
            }
        }

        svg.push_str("</svg>\n");
        Ok(svg.into_bytes())
    }
}

impl Default for OdfSerializer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn doc_mimetype(doc_type: &OdfType) -> &'static str {
    match doc_type {
        OdfType::Text => "application/vnd.oasis.opendocument.text",
        OdfType::Spreadsheet => "application/vnd.oasis.opendocument.spreadsheet",
        OdfType::Presentation => "application/vnd.oasis.opendocument.presentation",
        OdfType::Drawing => "application/vnd.oasis.opendocument.graphics",
        OdfType::Chart => "application/vnd.oasis.opendocument.chart",
        OdfType::Formula => "application/vnd.oasis.opendocument.formula",
        OdfType::Unknown => "application/vnd.oasis.opendocument.text",
    }
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }    out
}

/// Push `s` as a CDATA section, splitting any `]]>` so the payload stays
/// byte-exact (the OMML verbatim the ODT lane re-reads).
fn push_cdata(xml: &mut String, s: &str) {
    xml.push_str("<![CDATA[");
    let mut rest = s;
    while let Some(i) = rest.find("]]>") {
        xml.push_str(&rest[..i]);
        xml.push_str("]]]]><![CDATA[>");
        rest = &rest[i + 3..];
    }
    xml.push_str(rest);
    xml.push_str("]]>");
}

// ---------------------------------------------------------------------------
// manifest.xml
// ---------------------------------------------------------------------------

fn build_manifest(doc: &OdfDocument) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.2\">\n",
    );

    let mt = doc_mimetype(&doc.doc_type);
    writeln!(xml, " <manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.2\" manifest:media-type=\"{}\"/>", mt).unwrap();

    for entry in &doc.manifest {
        let path = entry.full_path.as_deref().unwrap_or(&entry.path);
        let media = entry
            .media_type
            .as_deref()
            .unwrap_or("application/octet-stream");
        let version_attr = match &entry.version {
            Some(v) => format!(" manifest:version=\"{}\"", v),
            None => String::new(),
        };
        writeln!(
            xml,
            " <manifest:file-entry manifest:full-path=\"{}\"{} manifest:media-type=\"{}\"/>",
            path, version_attr, media
        )
        .unwrap();
    }

    // Ensure the standard files are listed
    let existing_paths: Vec<&str> = doc
        .manifest
        .iter()
        .map(|e| e.full_path.as_deref().unwrap_or(&e.path))
        .collect();
    for (path, media) in [
        ("content.xml", "text/xml"),
        ("styles.xml", "text/xml"),
        ("meta.xml", "text/xml"),
    ] {
        if !existing_paths.contains(&path) {
            writeln!(
                xml,
                " <manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{}\"/>",
                path, media
            )
            .unwrap();
        }
    }

    // Add ODP image file entries
    if let OdfContent::Presentation { slides } = &doc.content {
        let mut seen_paths: Vec<&str> = existing_paths.clone();
        for slide in slides {
            for shape in &slide.shapes {
                if let Some(img) = &shape.image_ref {
                    let img_path = if img.href.starts_with("Pictures/") {
                        img.href.as_str()
                    } else {
                        continue;
                    };
                    if !seen_paths.contains(&img_path) {
                        let media_type = img
                            .content_type
                            .as_deref()
                            .unwrap_or("application/octet-stream");
                        writeln!(
                            xml,
                            " <manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{}\"/>",
                            img_path, media_type
                        )
                        .unwrap();
                        seen_paths.push(img_path);
                    }
                }
            }
        }
    }

    // The embedded chart documents (`Object N/content.xml`), one manifest
    // entry per object with the ODF chart media type.
    if let OdfContent::Text { content, sections, .. } = &doc.content {
        let mut seen: Vec<String> = Vec::new();
        let note_object = |obj: &crate::model::OdfObject, xml: &mut String, seen: &mut Vec<String>| {
            let path = object_part_path(&obj.href);
            if !seen.contains(&path) {
                writeln!(
                    xml,
                    " <manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"application/vnd.oasis.opendocument.chart\"/>",
                    path
                )
                .unwrap();
                seen.push(path);
            }
        };
        for item in content {
            walk_objects(item, &mut |obj| note_object(obj, &mut xml, &mut seen));
        }
        for section in sections {
            for item in &section.content {
                walk_objects(item, &mut |obj| note_object(obj, &mut xml, &mut seen));
            }
        }
    }

    xml.push_str("</manifest:manifest>");
    xml
}

/// An object href -> its package part path (`./Object 1` → `Object 1/content.xml`).
fn object_part_path(href: &str) -> String {
    let base = href.trim_start_matches("./").trim_start_matches('/');
    format!("{}/content.xml", base)
}

/// Walk every [`OdfTextContent::Object`] in the tree (lists included).
fn walk_objects(item: &OdfTextContent, f: &mut dyn FnMut(&crate::model::OdfObject)) {
    match item {
        OdfTextContent::Object(obj) => f(obj),
        OdfTextContent::List(list) => {
            for li in &list.items {
                for item in &li.content {
                    walk_objects(item, f);
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// content.xml
// ---------------------------------------------------------------------------

/// One tracked change a document carries, in `text:changed-region` form:
/// the ODF change id the body's `text:change-start` / `text:change-end`
/// boundary elements reference, the revision kind (the
/// `RevisionKind::as_str` local spelling — "ins" insertion, "del"
/// deletion), and the `office:change-info` metadata.
#[derive(Debug, Clone)]
struct OdfChangeRegion {
    pair_id: String,
    kind: Option<String>,
    author: Option<String>,
    date: Option<String>,
}

/// The revision stage + ODF change id a span's carrier names (the pair
/// token the save half wrote, or the engine's own revision id).
fn span_revision_pair(styles: &[OdfStyle], style_name: Option<&str>) -> Option<(String, Option<String>)> {
    let name = style_name?;
    let stage = crate::styling::resolve_prop(styles, name, crate::styling::keys::REVISION_STAGE)?;
    let pair = crate::styling::resolve_prop(styles, name, crate::styling::keys::REVISION_PAIR)
        .or_else(|| crate::styling::resolve_prop(styles, name, crate::styling::keys::REVISION_ID))?;
    Some((pair, Some(stage)))
}

/// Collect the tracked changes a text document carries: every span whose
/// carrier style names a revision boundary contributes its region. The
/// engine's own revision id doubles as the ODF change id when it minted
/// one; the save half's synthetic pair token
/// ([`crate::styling::keys::REVISION_PAIR`]) is the fallback. Deleted
/// content stays in the body between its Start/End boundaries (the run
/// sequence the accept/reject ops act on), so the region record carries the
/// change metadata only.
fn revision_regions(content: &[OdfTextContent], styles: &[OdfStyle]) -> Vec<OdfChangeRegion> {
    let mut regions: Vec<OdfChangeRegion> = Vec::new();
    fn walk_item(
        item: &OdfTextContent,
        styles: &[OdfStyle],
        regions: &mut Vec<OdfChangeRegion>,
    ) {
        let walk_spans = |spans: &[TextSpan], regions: &mut Vec<OdfChangeRegion>| {
            for span in spans {
                let Some((pair, _)) = span_revision_pair(styles, span.style_name.as_deref())
                else {
                    continue;
                };
                let kind = crate::styling::resolve_prop(
                    styles,
                    span.style_name.as_deref().unwrap_or_default(),
                    crate::styling::keys::REVISION_KIND,
                );
                if let Some(region) = regions.iter_mut().find(|r| r.pair_id == pair) {
                    // A boundary of the same change may be the one that
                    // names the kind (an End carrier always does).
                    if region.kind.is_none() {
                        region.kind = kind;
                    }
                    continue;
                }
                let name = span.style_name.as_deref().unwrap_or_default();
                regions.push(OdfChangeRegion {
                    pair_id: pair,
                    kind,
                    author: crate::styling::resolve_prop(
                        styles,
                        name,
                        crate::styling::keys::REVISION_AUTHOR,
                    ),
                    date: crate::styling::resolve_prop(
                        styles,
                        name,
                        crate::styling::keys::REVISION_DATE,
                    ),
                });
            }
        };
        match item {
            OdfTextContent::Paragraph(p) => walk_spans(&p.spans, regions),
            OdfTextContent::Heading(h) => walk_spans(&h.spans, regions),
            OdfTextContent::List(list) => {
                for li in &list.items {
                    for sub in &li.content {
                        walk_item(sub, styles, regions);
                    }
                }
            }
            _ => {}
        }
    }
    for item in content {
        walk_item(item, styles, &mut regions);
    }
    regions
}

fn build_content_xml(doc: &OdfDocument) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");

    let office_element = match doc.doc_type {
        OdfType::Text => "text",
        OdfType::Spreadsheet => "spreadsheet",
        OdfType::Presentation => "presentation",
        _ => "text",
    };

    writeln!(
        xml,
        "<office:document-content \
         xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
         xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
         xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" \
         xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" \
         xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
         xmlns:presentation=\"urn:oasis:names:tc:opendocument:xmlns:presentation:1.0\" \
         xmlns:math=\"http://www.w3.org/1998/Math/MathML\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         xmlns:wo=\"urn:worldoffice:odf:chart:1.0\" \
         office:version=\"{}\">",
        doc.version
    )
    .unwrap();

    // Automatic styles for bold/italic/underline spans, column widths, and cell styles
    xml.push_str(" <office:automatic-styles>\n");
    let mut style_idx = 1u32;
    if let OdfContent::Text { content, .. } = &doc.content {
        collect_auto_styles(content, &mut xml, &mut style_idx, &doc.styles);
        // Ordered/unordered list definitions the body's text:list elements
        // reference (the ODT carrier for numId/numbering).
        for style in &doc.styles {
            if style.family.as_deref() == Some(crate::styling::FAMILY_LIST) {
                emit_list_style(&mut xml, style);
            }
        }
    } else if let OdfContent::Spreadsheet { sheets } = &doc.content {
        // Collect column width styles for all sheets
        for sheet in sheets {
            if let Some(ref col_widths) = sheet.col_widths {
                for (col_idx, &width_pts) in col_widths {
                    // Convert points to cm: 1pt = 1/72in, 1in = 2.54cm
                    let width_cm = width_pts as f64 / 72.0 * 2.54;
                    let style_name = format!("co{}", col_idx);
                    emit_column_width_style(&mut xml, &style_name, width_cm);
                }
            }
        }
        // Collect row height styles for all sheets
        for sheet in sheets {
            if let Some(ref row_heights) = sheet.row_heights {
                for (row_idx, &height_pts) in row_heights {
                    // Convert points to cm: 1pt = 1/72in, 1in = 2.54cm
                    let height_cm = height_pts as f64 / 72.0 * 2.54;
                    let style_name = format!("ro{}", row_idx);
                    emit_row_height_style(&mut xml, &style_name, height_cm);
                }
            }
        }
        // Emit automatic cell styles
        for style in &doc.automatic_cell_styles {
            emit_cell_style(&mut xml, style);
        }
    } else if let OdfContent::Presentation { slides } = &doc.content {
        // F-306: emit drawing-page-properties styles for slides with solid-color backgrounds
        for (i, slide) in slides.iter().enumerate() {
            if let Some(bg) = &slide.background {
                if let Some(ref color) = bg.fill_color {
                    let style_name = format!("pgbg{}", i + 1);
                    xml.push_str(&format!(
                        "  <style:style style:name=\"{}\" style:family=\"drawing-page\">\n",
                        style_name
                    ));
                    xml.push_str(&format!(
                        "   <style:drawing-page-properties draw:fill=\"solid\" draw:fill-color=\"{}\"/>\n",
                        escape_xml(color)
                    ));
                    xml.push_str("  </style:style>\n");
                }
            }
        }
    }
    xml.push_str(" </office:automatic-styles>\n");

    xml.push_str(" <office:body>\n");
    writeln!(xml, "  <office:{}>", office_element).unwrap();

    match &doc.content {
        OdfContent::Text { content, .. } => {
            // The tracked-change record (office:change-region): one
            // `text:changed-region` per revision the document carries, as
            // the FIRST child of office:text (the ODF schema's position —
            // the body's `text:change-start` / `text:change-end` boundary
            // elements reference these regions by `text:change-id`). The
            // metadata (kind / creator / date / the engine's own revision
            // id) rides the region's `office:change-info`, where ODF keeps
            // it; a boundary span's carrier no longer has to.
            let regions = revision_regions(content, &doc.styles);
            if !regions.is_empty() {
                xml.push_str("   <text:tracked-changes>\n");
                for region in &regions {
                    write!(
                        xml,
                        "    <text:changed-region text:id=\"{}\">",
                        escape_xml(&region.pair_id)
                    )
                    .unwrap();
                    match region.kind.as_deref() {
                        Some("del") | Some("moveFrom") => xml.push_str("<text:deletion>"),
                        _ => xml.push_str("<text:insertion>"),
                    }
                    xml.push_str("<office:change-info>");
                    if let Some(author) = &region.author {
                        write!(xml, "<dc:creator>{}</dc:creator>", escape_xml(author)).unwrap();
                    }
                    if let Some(date) = &region.date {
                        write!(xml, "<dc:date>{}</dc:date>", escape_xml(date)).unwrap();
                    }
                    xml.push_str("</office:change-info>");
                    match region.kind.as_deref() {
                        Some("del") | Some("moveFrom") => xml.push_str("</text:deletion>"),
                        _ => xml.push_str("</text:insertion>"),
                    }
                    xml.push_str("</text:changed-region>\n");
                }
                xml.push_str("   </text:tracked-changes>\n");
            }
            // The body must reference the auto style the collection pass
            // assigned to the Nth formatted span — count formatted spans in
            // the same traversal order (not the style_idx emission counter).
            // Spans referencing a style-table carrier skip the positional
            // counter in both passes, so the numbering stays aligned.
            let mut span_ref_idx = 1u32;
            for item in content {
                serialize_text_content(item, &mut xml, 3, &mut span_ref_idx, &doc.styles);
            }
        }
        OdfContent::Spreadsheet { sheets } => {
            for sheet in sheets {
                serialize_ods_sheet(sheet, &mut xml, 3);
            }
        }
        OdfContent::Presentation { slides } => {
            for (i, slide) in slides.iter().enumerate() {
                serialize_odp_slide(slide, &mut xml, 3, i);
            }
        }
        _ => {}
    }

    writeln!(xml, "  </office:{}>", office_element).unwrap();
    xml.push_str(" </office:body>\n");
    xml.push_str("</office:document-content>");
    xml
}

/// Does the span carry direct formatting that needs an automatic style?
fn span_is_formatted(span: &TextSpan) -> bool {
    span.bold
        || span.italic
        || span.underline
        || span.strike
        || span.font.is_some()
        || span.color.is_some()
}

/// Does the span reference a style that exists on the document's style
/// table (a direct-formatting carrier, or a named style a parsed document
/// already shipped)? Such spans reference that style directly instead of a
/// freshly generated positional auto style.
fn span_references_style(span: &TextSpan, styles: &[OdfStyle]) -> bool {
    span.style_name
        .as_deref()
        .is_some_and(|sn| styles.iter().any(|s| s.name == sn))
}

/// The `link`-family style a span references, if any.
fn span_link_carrier<'a>(span: &TextSpan, styles: &'a [OdfStyle]) -> Option<&'a OdfStyle> {
    span.style_name
        .as_deref()
        .and_then(|sn| styles.iter().find(|s| s.name == sn))
        .filter(|s| s.family.as_deref() == Some(crate::styling::FAMILY_LINK))
}

/// Collect auto-styles from spans (bold, italic, underline, strike, font,
/// color) and emit style elements. Spans that reference an existing style on
/// the document's style table are skipped: they reference that style by name
/// in the body, and the style itself is emitted into styles.xml.
fn collect_auto_styles(
    content: &[OdfTextContent],
    xml: &mut String,
    idx: &mut u32,
    styles: &[OdfStyle],
) {
    for item in content {
        match item {
            OdfTextContent::Heading(h) => {
                // A heading carries the same span machinery as a paragraph
                // (styled runs inside text:h) — the positional numbering
                // must stay aligned with the body pass.
                for span in &h.spans {
                    collect_one_span_auto_style(span, xml, idx, styles);
                }
            }
            OdfTextContent::Paragraph(p) => {
                for span in &p.spans {
                    collect_one_span_auto_style(span, xml, idx, styles);
                }
            }
            OdfTextContent::List(list) => {
                for li in &list.items {
                    collect_auto_styles(&li.content, xml, idx, styles);
                }
            }
            OdfTextContent::Table(table) => {
                for row in &table.rows {
                    for cell in &row.cells {
                        if !cell.text.is_empty() {
                            // No spans in cells currently, just text
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// One span of a paragraph or heading: emit its positional auto style when
/// the span carries typed formatting and does not reference a style-table
/// entry. Link spans still consume a positional index for the inner direct
/// span so the body pass stays numbered in lockstep.
fn collect_one_span_auto_style(
    span: &TextSpan,
    xml: &mut String,
    idx: &mut u32,
    styles: &[OdfStyle],
) {
    // A math span consumes no positional style (the body pass emits the
    // math element, never a T{n} span) — skip it here to stay in lockstep.
    if span.math.is_some() {
        return;
    }
    if span_references_style(span, styles) {
        let needs_inner_positional =
            span_link_carrier(span, styles).is_some() && span_is_formatted(span);
        if !needs_inner_positional {
            return;
        }
    }
    if span_is_formatted(span) {
        emit_span_style(xml, idx, span);
    }
}

fn emit_span_style(xml: &mut String, idx: &mut u32, span: &TextSpan) {
    writeln!(
        xml,
        "  <style:style style:name=\"T{}\" style:family=\"text\">",
        idx
    )
    .unwrap();
    write!(xml, "   <style:text-properties").unwrap();
    if span.bold {
        write!(xml, " fo:font-weight=\"bold\"").unwrap();
    }
    if span.italic {
        write!(xml, " fo:font-style=\"italic\"").unwrap();
    }
    if span.underline {
        write!(
            xml,
            " style:text-underline-style=\"solid\" style:text-underline-type=\"single\""
        )
        .unwrap();
    }
    if span.strike {
        write!(
            xml,
            " style:text-line-through-style=\"solid\" style:text-line-through-type=\"single\""
        )
        .unwrap();
    }
    if let Some(font) = &span.font {
        write!(xml, " style:font-name=\"{}\"", escape_xml(font)).unwrap();
    }
    if let Some(color) = &span.color {
        write!(xml, " fo:color=\"{}\"", escape_xml(color)).unwrap();
    }
    writeln!(xml, "/>").unwrap();
    writeln!(xml, "  </style:style>").unwrap();
    *idx += 1;
}

/// Emit one inline span of a paragraph.
///
/// Three cases, in priority order:
/// 1. the span references a `link`-family style on the style table — emit a
///    real `text:a` hyperlink (`xlink:href`, optional `office:tooltip`),
///    wrapping the text (in a positional auto style when the span's typed
///    formatting needs one);
/// 2. the span references any other style-table entry (a `text`-family
///    carrier with e.g. font-size / text-position, or a named style from a
///    parsed document) — reference it by name, no new auto style;
/// 3. fall back to the positional `T{n}` auto style generated from the
///    span's typed formatting.
fn serialize_span(span: &TextSpan, xml: &mut String, style_idx: &mut u32, styles: &[OdfStyle]) {
    // A tracked-change boundary rides the real ODF change elements: an
    // EMPTY span whose (non-link) carrier names a revision stage becomes
    // `text:change-start` / `text:change-end`, keyed on the carrier's
    // change id — the same token the office:text preamble's
    // `text:changed-region` record is keyed on. A boundary span with text
    // of its own keeps the carrier lane (the change elements are empty in
    // ODF; the run's text must not drop), and a link-carried boundary
    // stays a text:a (the parser reads the revision off the referenced
    // carrier beside the href). Boundary spans reference style-table
    // carriers, so neither pass consumes a positional style for them —
    // the numbering stays in lockstep.
    if span.text.is_empty()
        && span.math.is_none()
        && span.field.is_none()
        && span.marker.is_none()
        && !span_is_formatted(span)
    {
        let is_link = span
            .style_name
            .as_deref()
            .and_then(|sn| styles.iter().find(|s| s.name == sn))
            .and_then(|s| s.family.as_deref())
            == Some(crate::styling::FAMILY_LINK);
        if !is_link {
            if let Some((pair, stage)) = span_revision_pair(styles, span.style_name.as_deref()) {
                match stage.as_deref() {
                    Some("start") => {
                        write!(
                            xml,
                            "<text:change-start text:change-id=\"{}\"/>",
                            escape_xml(&pair)
                        )
                        .unwrap();
                        return;
                    }
                    Some("end") => {
                        write!(
                            xml,
                            "<text:change-end text:change-id=\"{}\"/>",
                            escape_xml(&pair)
                        )
                        .unwrap();
                        return;
                    }
                    _ => {}
                }
            }
        }
    }
    // A math span wraps the ODF math element — the element IS the content,
    // no character style (and no positional auto style: both passes skip
    // math spans, so the T-counter stays in lockstep). The OMML verbatim
    // rides a CDATA annotation byte-exact (the ODT lane's round-trip
    // contract), the linear form a second annotation for consumers that
    // render only the linear text.
    if let Some(math) = &span.math {
        xml.push_str("<math:math math:display=\"");
        xml.push_str(if math.display { "block" } else { "inline" });
        xml.push_str("\"><math:semantics>");
        xml.push_str("<math:annotation math:encoding=\"WoOmml\">");
        push_cdata(xml, &math.verbatim);
        xml.push_str("</math:annotation>");
        xml.push_str("<math:annotation math:encoding=\"WoLinear\">");
        xml.push_str(&escape_xml(&math.linear_text));
        xml.push_str("</math:annotation>");
        xml.push_str("</math:semantics></math:math>");
        return;
    }
    // A field span wraps an ODF text field — the element IS the content,
    // no character style (and no positional auto style: both passes skip
    // field spans, so the T-counter stays in lockstep).
    if let Some(field) = span.field {
        let (tag, select) = match field {
            TextSpanField::PageNumber => ("text:page-number", Some("current")),
            TextSpanField::PageCount => ("text:page-count", None),
        };
        match select {
            Some(sel) => write!(
                xml,
                "<{} text:select-page=\"{}\">{}</{}>",
                tag,
                sel,
                escape_xml(&span.text),
                tag
            )
            .unwrap(),
            None => write!(xml, "<{}>{}</{}>", tag, escape_xml(&span.text), tag).unwrap(),
        }
        return;
    }
    let carrier = span
        .style_name
        .as_deref()
        .and_then(|sn| styles.iter().find(|s| s.name == sn));
    if let Some(style) = carrier {
        if style.family.as_deref() == Some(crate::styling::FAMILY_LINK) {
            // Hyperlink: href (and tooltip when present) come off the carrier.
            write!(xml, "<text:a xlink:type=\"simple\"").unwrap();
            if let Some((_, href)) = style
                .properties
                .iter()
                .find(|(k, _)| k == crate::styling::keys::HREF)
            {
                write!(xml, " xlink:href=\"{}\"", escape_xml(href)).unwrap();
            }
            if let Some((_, tooltip)) = style
                .properties
                .iter()
                .find(|(k, _)| k == crate::styling::keys::TOOLTIP)
            {
                write!(xml, " office:tooltip=\"{}\"", escape_xml(tooltip)).unwrap();
            }
            write!(xml, " text:style-name=\"{}\"", escape_xml(&style.name)).unwrap();
            write!(xml, ">").unwrap();
            if span_is_formatted(span) {
                let name = format!("T{}", *style_idx);
                *style_idx += 1;
                write!(
                    xml,
                    "<text:span text:style-name=\"{}\">{}</text:span>",
                    name,
                    escape_xml(&span.text)
                )
                .unwrap();
            } else {
                write!(xml, "{}", escape_xml(&span.text)).unwrap();
            }
            write!(xml, "</text:a>").unwrap();
            return;
        }
        // Text (or other) carrier / named style: reference it directly.
        write!(
            xml,
            "<text:span text:style-name=\"{}\">{}</text:span>",
            escape_xml(&style.name),
            escape_xml(&span.text)
        )
        .unwrap();
        return;
    }
    if span_is_formatted(span) {
        let style_name = format!("T{}", *style_idx);
        *style_idx += 1;
        write!(
            xml,
            "<text:span text:style-name=\"{}\">{}</text:span>",
            style_name,
            escape_xml(&span.text)
        )
        .unwrap();
    } else {
        write!(xml, "{}", escape_xml(&span.text)).unwrap();
    }
}

/// Emit a column width style in automatic-styles section.
fn emit_column_width_style(xml: &mut String, style_name: &str, width_cm: f64) {
    writeln!(
        xml,
        "  <style:style style:name=\"{}\" style:family=\"table-column\">",
        style_name
    )
    .unwrap();
    writeln!(
        xml,
        "   <style:table-column-properties style:column-width=\"{:.3}cm\"/> ",
        width_cm
    )
    .unwrap();
    writeln!(xml, "  </style:style>").unwrap();
}

fn emit_row_height_style(xml: &mut String, style_name: &str, height_cm: f64) {
    writeln!(
        xml,
        "  <style:style style:name=\"{}\" style:family=\"table-row\">",
        style_name
    )
    .unwrap();
    writeln!(
        xml,
        "   <style:table-row-properties style:row-height=\"{:.3}cm\"/> ",
        height_cm
    )
    .unwrap();
    writeln!(xml, "  </style:style>").unwrap();
}

/// Emit a table-cell style for spreadsheet cell formatting
fn emit_cell_style(xml: &mut String, style: &OdfStyle) {
    let style_name = style.name.clone();
    writeln!(
        xml,
        "  <style:style style:name=\"{}\" style:family=\"table-cell\">",
        style_name
    )
    .unwrap();

    // Group properties by ODF property family for correct XML emission
    // text-properties: font-name, font-size, font-weight, font-style, text-underline-*, text-line-through-*, color
    // table-cell-properties: background-color, border
    // paragraph-properties: text-align, vertical-align
    let mut text_props: Vec<&(String, String)> = Vec::new();
    let mut cell_props: Vec<&(String, String)> = Vec::new();
    let mut para_props: Vec<&(String, String)> = Vec::new();
    for prop in &style.properties {
        match prop.0.as_str() {
            "style:font-name"
            | "fo:font-size"
            | "fo:font-weight"
            | "fo:font-style"
            | "style:text-underline-style"
            | "style:text-underline-type"
            | "style:text-line-through-style"
            | "fo:color" => {
                text_props.push(prop);
            }
            "fo:background-color" | "fo:border" => {
                cell_props.push(prop);
            }
            "fo:text-align" | "style:vertical-align" => {
                para_props.push(prop);
            }
            _ => {
                // Unknown property — put in table-cell-properties as fallback
                cell_props.push(prop);
            }
        }
    }
    if !text_props.is_empty() {
        write!(xml, "   <style:text-properties").unwrap();
        for (key, value) in &text_props {
            write!(xml, " {}=\"{}\"", key, escape_xml(value)).unwrap();
        }
        writeln!(xml, "/>").unwrap();
    }
    if !cell_props.is_empty() {
        write!(xml, "   <style:table-cell-properties").unwrap();
        for (key, value) in &cell_props {
            write!(xml, " {}=\"{}\"", key, escape_xml(value)).unwrap();
        }
        writeln!(xml, "/>").unwrap();
    }
    if !para_props.is_empty() {
        write!(xml, "   <style:paragraph-properties").unwrap();
        for (key, value) in &para_props {
            write!(xml, " {}=\"{}\"", key, escape_xml(value)).unwrap();
        }
        writeln!(xml, "/>").unwrap();
    }
    writeln!(xml, "  </style:style>").unwrap();
}

fn serialize_text_content(
    item: &OdfTextContent,
    xml: &mut String,
    indent: usize,
    style_idx: &mut u32,
    styles: &[OdfStyle],
) {
    let pad = " ".repeat(indent);
    match item {
        OdfTextContent::Paragraph(p) => {
            write!(xml, "{}<text:p", pad).unwrap();
            if let Some(style) = &p.style_name {
                write!(xml, " text:style-name=\"{}\"", escape_xml(style)).unwrap();
            }
            // `write!`, not `writeln!`: the newline after `>` would be part
            // of the paragraph's significant text on re-open (a mixed
            // paragraph came back with a leading space).
            write!(xml, ">").unwrap();

            // Text inside text:p is SIGNIFICANT in ODF — no indentation
            // may be injected (a leading "    " would become part of the
            // paragraph text on re-open).
            if p.spans.is_empty() {
                write!(xml, "{}", escape_xml(&p.text)).unwrap();
            } else {
                for span in &p.spans {
                    serialize_span(span, xml, style_idx, styles);
                }
            }
            writeln!(xml, "</text:p>").unwrap();
        }
        OdfTextContent::Heading(h) => {
            write!(xml, "{}<text:h text:outline-level=\"{}\"", pad, h.level).unwrap();
            if let Some(style) = &h.style_name {
                write!(xml, " text:style-name=\"{}\"", escape_xml(style)).unwrap();
            }
            // Same `write!` rule: the heading text is significant.
            write!(xml, ">").unwrap();
            // Same as text:p: heading text is significant, no indentation.
            if h.spans.is_empty() {
                write!(xml, "{}", escape_xml(&h.text)).unwrap();
            } else {
                for span in &h.spans {
                    serialize_span(span, xml, style_idx, styles);
                }
            }
            writeln!(xml, "</text:h>").unwrap();
        }
        OdfTextContent::List(list) => {
            write!(xml, "{}<text:list", pad).unwrap();
            if let Some(style) = &list.list_style_name {
                write!(xml, " text:style-name=\"{}\"", escape_xml(style)).unwrap();
            }
            if list.continue_numbering {
                write!(xml, " text:continue-numbering=\"true\"").unwrap();
            }
            if let Some(start) = list.start_value {
                write!(xml, " text:start-value=\"{}\"", start).unwrap();
            }
            match list.list_type {
                OdfListType::Ordered => write!(xml, ">").unwrap(),
                OdfListType::Unordered => write!(xml, ">").unwrap(),
            }
            writeln!(xml).unwrap();

            for li in &list.items {
                let item_pad = " ".repeat(indent + 1);
                writeln!(xml, "{}<text:list-item>", item_pad).unwrap();
                // Level-n items wrap their content in n nested text:list
                // shells, the ODF way of expressing nesting; the parser
                // tracks depth symmetrically.
                let mut shell_pad = item_pad.clone();
                for _ in 0..li.nesting_level.min(16) {
                    let inner = format!("{}  ", shell_pad);
                    writeln!(xml, "{}<text:list>", inner).unwrap();
                    shell_pad = format!("{}  ", inner);
                    writeln!(xml, "{}<text:list-item>", shell_pad).unwrap();
                }
                for sub in &li.content {
                    serialize_text_content(sub, xml, indent + 2, style_idx, styles);
                }
                for _ in 0..li.nesting_level.min(16) {
                    writeln!(xml, "{}</text:list-item>", shell_pad).unwrap();
                    let inner = shell_pad[..shell_pad.len().saturating_sub(4)].to_string();
                    writeln!(xml, "{}</text:list>", inner).unwrap();
                    shell_pad = inner;
                }
                writeln!(xml, "{}</text:list-item>", item_pad).unwrap();
            }

            writeln!(xml, "{}</text:list>", pad).unwrap();
        }
        OdfTextContent::Table(table) => {
            write!(xml, "{}<table:table", pad).unwrap();
            if let Some(name) = &table.name {
                write!(xml, " table:name=\"{}\"", escape_xml(name)).unwrap();
            }
            writeln!(xml, ">").unwrap();

            for row in &table.rows {
                let row_pad = " ".repeat(indent + 1);
                writeln!(xml, "{}<table:table-row>", row_pad).unwrap();
                for cell in &row.cells {
                    let cell_pad = " ".repeat(indent + 2);
                    write!(xml, "{}<table:table-cell", cell_pad).unwrap();
                    if cell.row_span > 1 {
                        write!(xml, " table:number-rows-spanned=\"{}\"", cell.row_span).unwrap();
                    }
                    if cell.col_span > 1 {
                        write!(xml, " table:number-columns-spanned=\"{}\"", cell.col_span).unwrap();
                    }
                    match cell.cell_type {
                        CellType::String => write!(xml, " office:value-type=\"string\"").unwrap(),
                        CellType::Number => {
                            write!(xml, " office:value-type=\"float\"").unwrap();
                            if let Some(v) = cell.value {
                                write!(xml, " office:value=\"{}\"", v).unwrap();
                            }
                        }
                        CellType::Boolean => {
                            write!(xml, " office:value-type=\"boolean\"").unwrap();
                            if let Some(v) = cell.value {
                                write!(
                                    xml,
                                    " office:boolean-value=\"{}\"",
                                    if v > 0.5 { "true" } else { "false" }
                                )
                                .unwrap();
                            }
                        }
                        CellType::Percentage => {
                            write!(xml, " office:value-type=\"percentage\"").unwrap();
                            if let Some(v) = cell.value {
                                write!(xml, " office:value=\"{}\"", v).unwrap();
                            }
                        }
                        CellType::Currency => {
                            write!(xml, " office:value-type=\"currency\"").unwrap();
                            if let Some(v) = cell.value {
                                write!(xml, " office:value=\"{}\"", v).unwrap();
                            }
                        }
                        CellType::Date => write!(xml, " office:value-type=\"date\"").unwrap(),
                    }
                    writeln!(
                        xml,
                        "><text:p>{}</text:p></table:table-cell>",
                        escape_xml(&cell.text)
                    )
                    .unwrap();
                }
                writeln!(xml, "{}</table:table-row>", row_pad).unwrap();
            }

            writeln!(xml, "{}</table:table>", pad).unwrap();
        }
        OdfTextContent::Image(img) => {
            if img.href.is_empty() && img.data.is_none() {
                // No usable target — keep the textual placeholder.
                writeln!(xml, "{}<text:p>[image]</text:p>", pad).unwrap();
            } else {
                write!(xml, "{}<draw:frame", pad).unwrap();
                if let Some(name) = &img.name {
                    write!(xml, " draw:name=\"{}\"", escape_xml(name)).unwrap();
                }
                if let Some(w) = &img.width {
                    write!(xml, " svg:width=\"{}\"", escape_xml(w)).unwrap();
                }
                if let Some(h) = &img.height {
                    write!(xml, " svg:height=\"{}\"", escape_xml(h)).unwrap();
                }
                writeln!(xml, ">").unwrap();
                writeln!(
                    xml,
                    "{}  <draw:image xlink:href=\"{}\" xlink:type=\"simple\" \
                     xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                    pad,
                    escape_xml(&img.href)
                )
                .unwrap();
                writeln!(xml, "{}</draw:frame>", pad).unwrap();
            }
        }
        OdfTextContent::Object(obj) => {
            // The embedded chart: a real draw:frame + draw:object (the ODF
            // mechanism), the engine's wrap/float tokens riding wo:
            // attributes beside them.
            write!(xml, "{}<draw:frame", pad).unwrap();
            if let Some(w) = &obj.width {
                write!(xml, " svg:width=\"{}\"", escape_xml(w)).unwrap();
            }
            if let Some(h) = &obj.height {
                write!(xml, " svg:height=\"{}\"", escape_xml(h)).unwrap();
            }
            if let Some(a) = &obj.anchor_type {
                write!(xml, " text:anchor-type=\"{}\"", escape_xml(a)).unwrap();
            }
            if let Some(x) = &obj.x {
                write!(xml, " svg:x=\"{}\"", escape_xml(x)).unwrap();
            }
            if let Some(y) = &obj.y {
                write!(xml, " svg:y=\"{}\"", escape_xml(y)).unwrap();
            }
            if let Some(wrap) = &obj.wrap {
                write!(xml, " wo:wrap=\"{}\"", escape_xml(wrap)).unwrap();
            }
            if let Some(align) = &obj.float_align {
                write!(xml, " wo:float-align=\"{}\"", escape_xml(align)).unwrap();
            }
            writeln!(xml, ">").unwrap();
            writeln!(
                xml,
                "{}  <draw:object xlink:href=\"{}\" xlink:type=\"simple\" \
                 xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                pad,
                escape_xml(&obj.href)
            )
            .unwrap();
            writeln!(xml, "{}</draw:frame>", pad).unwrap();
        }
    }
}

// ---------------------------------------------------------------------------
// ODS spreadsheet serialization
// ---------------------------------------------------------------------------

/// Serialize an ODS sheet to ODF table XML.
fn serialize_ods_sheet(sheet: &SpreadsheetSheet, xml: &mut String, indent: usize) {
    let pad = " ".repeat(indent);
    let sheet_name = escape_xml(&sheet.name);
    writeln!(xml, "{}<table:table table:name=\"{}\">", pad, sheet_name).unwrap();

    // Emit column definitions with widths if present
    if let Some(ref col_widths) = sheet.col_widths {
        for col_idx in col_widths.keys() {
            let style_name = format!("co{}", col_idx);
            writeln!(
                xml,
                "{}  <table:table-column table:style-name=\"{}\"/>",
                pad, style_name
            )
            .unwrap();
        }
    }

    for row in &sheet.rows {
        // Check if this row has a custom height
        let row_style_name = if let Some(ref row_heights) = sheet.row_heights {
            if row_heights.contains_key(&row.row_num) {
                Some(format!("ro{}", row.row_num))
            } else {
                None
            }
        } else {
            None
        };

        if let Some(style_name) = row_style_name {
            writeln!(
                xml,
                "{}  <table:table-row table:style-name=\"{}\">",
                pad, style_name
            )
            .unwrap();
        } else {
            writeln!(xml, "{}  <table:table-row>", pad).unwrap();
        }
        // ODF cell positions are purely sequential: pad any leading/gap columns
        // with empty cells so sparse rows (e.g. cells only at col 2,3) stay put.
        let mut col_pos: u32 = 0;
        for cell in &row.cells {
            while col_pos < cell.column {
                writeln!(xml, "{}    <table:table-cell/>", pad).unwrap();
                col_pos += 1;
            }
            // Build cell attributes including span and style info
            let mut cell_attrs = String::new();

            // Add style-name if present (for cells with explicit styles)
            if let Some(ref style_name) = cell.style_name {
                write!(
                    cell_attrs,
                    " table:style-name=\"{}\"",
                    escape_xml(style_name)
                )
                .unwrap();
            }

            // Add span attributes if present
            if let Some(span) = cell.col_span {
                if span > 1 {
                    write!(cell_attrs, " table:number-columns-spanned=\"{}\"", span).unwrap();
                }
            }
            if let Some(span) = cell.row_span {
                if span > 1 {
                    write!(cell_attrs, " table:number-rows-spanned=\"{}\"", span).unwrap();
                }
            }

            match cell.cell_type {
                CellType::Number | CellType::Percentage | CellType::Currency => {
                    if let Some(v) = cell.value {
                        // If no explicit style_name was set, use "ce1" for backward compatibility
                        let style_attr = if cell.style_name.is_none() {
                            " table:style-name=\"ce1\""
                        } else {
                            ""
                        };
                        writeln!(
                            xml,
                            "{}    <table:table-cell{}{} office:value-type=\"float\" office:value=\"{}\">",
                            pad, style_attr, cell_attrs, v
                        )
                        .unwrap();
                        writeln!(
                            xml,
                            "{}      <text:p>{}</text:p>",
                            pad,
                            escape_xml(&format!("{}", v))
                        )
                        .unwrap();
                        writeln!(xml, "{}    </table:table-cell>", pad).unwrap();
                    } else {
                        let style_attr = if cell.style_name.is_none() {
                            " table:style-name=\"ce1\""
                        } else {
                            ""
                        };
                        writeln!(
                            xml,
                            "{}    <table:table-cell{}{} office:value-type=\"float\" office:value=\"0\">",
                            pad, style_attr, cell_attrs
                        )
                        .unwrap();
                        writeln!(xml, "{}      <text:p>0</text:p>", pad).unwrap();
                        writeln!(xml, "{}    </table:table-cell>", pad).unwrap();
                    }
                }
                CellType::Boolean => {
                    let val = if cell.value.unwrap_or(0.0) != 0.0 {
                        "true"
                    } else {
                        "false"
                    };
                    writeln!(
                        xml,
                        "{}    <table:table-cell{} office:value-type=\"boolean\" office:boolean-value=\"{}\">",
                        pad, cell_attrs, val
                    )
                    .unwrap();
                    writeln!(xml, "{}      <text:p>{}</text:p>", pad, val).unwrap();
                    writeln!(xml, "{}    </table:table-cell>", pad).unwrap();
                }
                CellType::Date => {
                    writeln!(
                        xml,
                        "{}    <table:table-cell{} office:value-type=\"date\" office:date-value=\"{}\">",
                        pad, cell_attrs, escape_xml(&cell.text)
                    )
                    .unwrap();
                    writeln!(
                        xml,
                        "{}      <text:p>{}</text:p>",
                        pad,
                        escape_xml(&cell.text)
                    )
                    .unwrap();
                    writeln!(xml, "{}    </table:table-cell>", pad).unwrap();
                }
                CellType::String => {
                    if let Some(f) = &cell.formula {
                        writeln!(
                            xml,
                            "{}    <table:table-cell table:formula=\"{}\" office:value-type=\"string\"{}>",
                            pad, escape_xml(f), cell_attrs
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            xml,
                            "{}    <table:table-cell office:value-type=\"string\"{}>",
                            pad, cell_attrs
                        )
                        .unwrap();
                    }
                    writeln!(
                        xml,
                        "{}      <text:p>{}</text:p>",
                        pad,
                        escape_xml(&cell.text)
                    )
                    .unwrap();
                    writeln!(xml, "{}    </table:table-cell>", pad).unwrap();
                }
            }
            col_pos += cell.col_span.unwrap_or(1);
        }
        writeln!(xml, "{}  </table:table-row>", pad).unwrap();
    }

    writeln!(xml, "{}</table:table>", pad).unwrap();
}

// ---------------------------------------------------------------------------
// ODP slide and shape serialization
// ---------------------------------------------------------------------------

fn serialize_odp_slide(slide: &PresentationSlide, xml: &mut String, indent: usize, index: usize) {
    let pad = " ".repeat(indent);
    write!(xml, "{}<draw:page", pad).unwrap();
    if let Some(name) = &slide.name {
        write!(xml, " draw:name=\"{}\"", escape_xml(name)).unwrap();
    }
    if let Some(layout) = &slide.slide_layout {
        write!(
            xml,
            " draw:presentation-page-layout-name=\"{}\"",
            escape_xml(layout)
        )
        .unwrap();
    }
    // F-306: master page reference
    if let Some(master) = &slide.master_page {
        write!(xml, " draw:master-page-name=\"{}\"", escape_xml(master)).unwrap();
    }
    // F-306: reference drawing-page-properties style for solid-color background
    if let Some(bg) = &slide.background {
        if bg.fill_color.is_some() {
            write!(xml, " draw:style-name=\"pgbg{}\"", index + 1).unwrap();
        }
    }
    writeln!(xml, ">").unwrap();

    // Shapes
    for shape in &slide.shapes {
        serialize_odp_shape(shape, xml, indent + 1);
    }

    // Transition
    if let Some(transition) = &slide.transition {
        serialize_odp_transition(transition, xml, indent + 1);
    }

    // Notes
    if let Some(notes) = &slide.notes {
        if !notes.is_empty() {
            serialize_odp_notes(notes, xml, indent + 1);
        }
    }

    writeln!(xml, "{}</draw:page>", pad).unwrap();
}

fn serialize_odp_shape(shape: &OdpShape, xml: &mut String, indent: usize) {
    let pad = " ".repeat(indent);
    let tag = match shape.shape_type {
        OdpShapeType::Rect => "draw:rect",
        OdpShapeType::Ellipse => "draw:ellipse",
        OdpShapeType::Line | OdpShapeType::Connector => "draw:line",
        OdpShapeType::TextBox => "draw:text-box",
        OdpShapeType::Image => "draw:frame",
        OdpShapeType::CustomShape => "draw:custom-shape",
    };

    write!(xml, "{}<{}", pad, tag).unwrap();
    if let Some(id) = &shape.id {
        write!(xml, " draw:id=\"{}\"", escape_xml(id)).unwrap();
    }
    write!(xml, " svg:x=\"{}\"", escape_xml(&shape.x)).unwrap();
    write!(xml, " svg:y=\"{}\"", escape_xml(&shape.y)).unwrap();
    write!(xml, " svg:width=\"{}\"", escape_xml(&shape.width)).unwrap();
    write!(xml, " svg:height=\"{}\"", escape_xml(&shape.height)).unwrap();
    if let Some(z) = shape.z_index {
        write!(xml, " draw:z-index=\"{}\"", z).unwrap();
    }
    if let Some(style) = &shape.style_name {
        write!(xml, " draw:style-name=\"{}\"", escape_xml(style)).unwrap();
    }

    // For Image shapes, we emit draw:frame with draw:image inside
    if shape.shape_type == OdpShapeType::Image {
        writeln!(xml, ">").unwrap();
        if let Some(img) = &shape.image_ref {
            let img_pad = " ".repeat(indent + 1);
            write!(xml, "{}<draw:image", img_pad).unwrap();
            if let Some(name) = &img.name {
                write!(xml, " draw:name=\"{}\"", escape_xml(name)).unwrap();
            }
            write!(xml, " xlink:href=\"{}\"", escape_xml(&img.href)).unwrap();
            if let Some(_ct) = &img.content_type {
                write!(
                    xml,
                    " xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\""
                )
                .unwrap();
            }
            writeln!(xml, "/>").unwrap();
        }
        write!(xml, "{}</{}>", pad, tag).unwrap();
    } else if let Some(text) = &shape.text_content {
        // For shapes with text content
        writeln!(xml, ">").unwrap();
        // In ODP, text in shapes goes as text:p inside
        let text_pad = " ".repeat(indent + 1);
        writeln!(xml, "{}<text:p>{}</text:p>", text_pad, escape_xml(text)).unwrap();
        write!(xml, "{}</{}>", pad, tag).unwrap();
    } else {
        writeln!(xml, "/>").unwrap();
        return;
    }
    writeln!(xml).unwrap();
}

fn serialize_odp_transition(transition: &OdpTransition, xml: &mut String, indent: usize) {
    let pad = " ".repeat(indent);
    write!(xml, "{}<presentation:transition", pad).unwrap();
    if let Some(t) = &transition.type_name {
        write!(xml, " presentation:type-name=\"{}\"", escape_xml(t)).unwrap();
    }
    if let Some(d) = &transition.duration {
        write!(xml, " presentation:duration=\"{}\"", escape_xml(d)).unwrap();
    }
    if let Some(dir) = &transition.direction {
        write!(xml, " presentation:direction=\"{}\"", escape_xml(dir)).unwrap();
    }
    if let Some(speed) = &transition.speed {
        write!(xml, " presentation:speed=\"{}\"", escape_xml(speed)).unwrap();
    }
    writeln!(xml, "/>").unwrap();
}

fn serialize_odp_notes(notes: &str, xml: &mut String, indent: usize) {
    let pad = " ".repeat(indent);
    writeln!(xml, "{}<presentation:notes>", pad).unwrap();
    let text_pad = " ".repeat(indent + 1);
    writeln!(xml, "{}<text:p>{}</text:p>", text_pad, escape_xml(notes)).unwrap();
    writeln!(xml, "{}</presentation:notes>", pad).unwrap();
}

// ---------------------------------------------------------------------------
// meta.xml
// ---------------------------------------------------------------------------

fn build_meta_xml(doc: &OdfDocument) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <office:document-meta \
         xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         office:version=\"1.2\">\n\
         <office:meta>\n",
    );

    if let Some(v) = &doc.metadata.title {
        writeln!(xml, "  <dc:title>{}</dc:title>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.creator {
        writeln!(xml, "  <dc:creator>{}</dc:creator>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.date {
        writeln!(xml, "  <dc:date>{}</dc:date>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.language {
        writeln!(xml, "  <dc:language>{}</dc:language>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.description {
        writeln!(xml, "  <dc:description>{}</dc:description>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.subject {
        writeln!(xml, "  <dc:subject>{}</dc:subject>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.keywords {
        writeln!(xml, "  <meta:keyword>{}</meta:keyword>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.modified {
        writeln!(xml, "  <meta:date>{}", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.generator {
        writeln!(xml, "  <meta:generator>{}</meta:generator>", escape_xml(v)).unwrap();
    }
    if let Some(v) = &doc.metadata.category {
        writeln!(xml, "  <meta:category>{}</meta:category>", escape_xml(v)).unwrap();
    }

    xml.push_str(" </office:meta>\n");
    xml.push_str("</office:document-meta>");
    xml
}

// ---------------------------------------------------------------------------
// styles.xml (minimal valid)
// ---------------------------------------------------------------------------

fn build_styles_xml(doc: &OdfDocument) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <office:document-styles \
         xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
         xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
         office:version=\"1.2\">\n\
         <office:styles>\n",
    );

    // Emit named styles from doc.styles. List definitions travel as real
    // <text:list-style> elements in content.xml's automatic-styles (they are
    // not style:style entries), so they are skipped here.
    for style in &doc.styles {
        if style.family.as_deref() == Some(crate::styling::FAMILY_LIST) {
            continue;
        }
        write!(
            xml,
            "  <style:style style:name=\"{}\"",
            escape_xml(&style.name)
        )
        .unwrap();
        if let Some(family) = &style.family {
            write!(xml, " style:family=\"{}\"", escape_xml(family)).unwrap();
        }
        if let Some(parent) = &style.parent {
            write!(xml, " style:parent-style-name=\"{}\"", escape_xml(parent)).unwrap();
        }
        if let Some(display) = &style.display_name {
            write!(xml, " style:display-name=\"{}\"", escape_xml(display)).unwrap();
        }
        writeln!(xml, ">").unwrap();
        if !style.properties.is_empty() {
            // Paragraph-family styles carry their properties on
            // <style:paragraph-properties>, everything else on
            // <style:text-properties>. Attribute keys arrive in the parser's
            // key form ("paragraph-properties:text-align"); they are mapped
            // to their namespaced attribute ("fo:text-align") so styles.xml
            // stays valid XML and foreign readers see real ODF attributes.
            let props_elem = if style.family.as_deref() == Some(crate::styling::FAMILY_PARAGRAPH) {
                "style:paragraph-properties"
            } else {
                "style:text-properties"
            };
            write!(xml, "   <{}", props_elem).unwrap();
            for (key, val) in &style.properties {
                write!(xml, " {}=\"{}\"", style_attr_name(key), escape_xml(val)).unwrap();
            }
            writeln!(xml, "/>").unwrap();
        }
        writeln!(xml, "  </style:style>").unwrap();
    }

    xml.push_str(" </office:styles>\n");

    // Master-page + page layout: the page geometry (the page-geometry bridge:
    // fo: attributes a reader renders, plus the verbatim `w:` sectPr children
    // the reader rebuilds `raw_sect_pr` from) and the running header/footer
    // (insertHeaderFooter / insertPageNumber). The page layout lands in THIS
    // document's automatic-styles, a master page references it and carries the
    // style:header / style:footer paragraphs — the real ODF mechanism a
    // reader walks back.
    if let OdfContent::Text { page_layouts, .. } = &doc.content {
        if !page_layouts.is_empty() {
            xml.push_str(" <office:automatic-styles>\n");
            for layout in page_layouts {
                writeln!(
                    xml,
                    "  <style:page-layout style:name=\"{}\">",
                    escape_xml(&layout.name)
                )
                .unwrap();
                let dims: [(&str, &Option<String>); 7] = [
                    ("fo:page-width", &layout.page_width),
                    ("fo:page-height", &layout.page_height),
                    ("fo:margin-top", &layout.margin_top),
                    ("fo:margin-bottom", &layout.margin_bottom),
                    ("fo:margin-left", &layout.margin_left),
                    ("fo:margin-right", &layout.margin_right),
                    ("style:print-orientation", &layout.orientation),
                ];
                let props: Vec<(String, String)> = dims
                    .iter()
                    .filter_map(|(attr, value)| {
                        value.as_ref().map(|v| (attr.to_string(), v.clone()))
                    })
                    .collect();
                if props.is_empty() {
                    writeln!(xml, "   <style:page-layout-properties/>").unwrap();
                } else {
                    write!(xml, "   <style:page-layout-properties").unwrap();
                    for (attr, value) in &props {
                        write!(xml, " {}=\"{}\"", attr, escape_xml(value)).unwrap();
                    }
                    writeln!(xml, "/>").unwrap();
                }
                // The verbatim OOXML sectPr children (raw_sect_pr's exact
                // carrier): foreign `w:` elements on the page layout, in
                // document order — ODF permits foreign elements, a reader
                // that does not know them ignores them.
                for child in &layout.sect_children {
                    writeln!(xml, "   {}", child.to_xml()).unwrap();
                }
                writeln!(xml, "  </style:page-layout>").unwrap();
            }
            xml.push_str(" </office:automatic-styles>\n");

            xml.push_str(" <office:master-styles>\n");
            for (idx, layout) in page_layouts.iter().enumerate() {
                // One default master page ("Standard") references the first
                // layout; further layouts get a master only when they carry
                // furniture (duplicate style:name would be invalid ODF).
                if idx > 0 && layout.header.is_none() && layout.footer.is_none() {
                    continue;
                }
                let furniture = layout.header.is_some() || layout.footer.is_some();
                if furniture {
                    // writeln! so the trailing newline lives in the macro, not the format
                    // string (clippy::write_with_newline, and -D warnings is a CI bar).
                    writeln!(
                        xml,
                        "  <style:master-page style:name=\"Standard\" style:page-layout-name=\"{}\">",
                        escape_xml(&layout.name)
                    )
                    .unwrap();
                    for (tag, content) in [
                        ("style:header", &layout.header),
                        ("style:footer", &layout.footer),
                    ] {
                        if let Some(items) = content {
                            writeln!(xml, "   <{}>", tag).unwrap();
                            let mut style_idx = 0u32;
                            for item in items {
                                serialize_text_content(
                                    item,
                                    &mut xml,
                                    4,
                                    &mut style_idx,
                                    &doc.styles,
                                );
                            }
                            writeln!(xml, "   </{}>", tag).unwrap();
                        }
                    }
                    writeln!(xml, "  </style:master-page>").unwrap();
                } else {
                    writeln!(
                        xml,
                        "  <style:master-page style:name=\"Standard\" style:page-layout-name=\"{}\"/>",
                        escape_xml(&layout.name)
                    )
                    .unwrap();
                }
            }
            xml.push_str(" </office:master-styles>\n");
        }
    }
    xml.push_str("</office:document-styles>");
    xml
}

/// Map a parser-form property key ("paragraph-properties:text-align") to a
/// namespaced attribute name ("fo:text-align") for styles.xml emission. Keys
/// that already carry a known namespace prefix pass through untouched.
fn style_attr_name(key: &str) -> String {
    const KNOWN_PREFIXES: [&str; 8] = [
        "fo:", "style:", "xlink:", "office:", "text:", "svg:", "draw:", "table:",
    ];
    if KNOWN_PREFIXES.iter().any(|p| key.starts_with(p)) {
        return key.to_string();
    }
    let local = key.rsplit(':').next().unwrap_or(key);
    let prefix = match local {
        "text-align" | "text-indent" | "margin-left" | "margin-right" | "margin-top"
        | "margin-bottom" | "line-height" | "keep-together" | "keep-with-next" | "widows"
        | "orphans" | "break-before" | "break-after" | "font-size" | "font-weight"
        | "font-style" | "color" | "font-family" | "background-color" | "border" | "border-top"
        | "border-bottom" | "border-left" | "border-right" | "padding-top" | "padding-bottom"
        | "padding-left" | "padding-right" | "vertical-align" | "hyphenate" => "fo",
        "text-position"
        | "font-name"
        | "line-height-at-least"
        | "line-spacing"
        | "text-underline-style"
        | "text-underline-type"
        | "text-line-through-style"
        | "text-line-through-type" => "style",
        "href" | "type" => "xlink",
        "tooltip" => "office",
        _ => "style",
    };
    format!("{}:{}", prefix, local)
}

/// Emit a `text:list-style` definition (ordered number level vs. bullet
/// level) for a `list`-family carrier. The body's `text:list` elements
/// reference it by `text:style-name`.
fn emit_list_style(xml: &mut String, style: &OdfStyle) {
    let ordered = style
        .properties
        .iter()
        .any(|(k, v)| k == crate::styling::keys::LIST_ORDERED && v == "true");
    writeln!(
        xml,
        "  <text:list-style style:name=\"{}\">",
        escape_xml(&style.name)
    )
    .unwrap();
    if ordered {
        writeln!(
            xml,
            "   <text:list-level-style-number text:level=\"1\" style:num-format=\"1\" style:num-suffix=\".\"/>"
        )
        .unwrap();
    } else {
        writeln!(
            xml,
            "   <text:list-level-style-bullet text:level=\"1\" style:num-format=\"&#8226;\"/>"
        )
        .unwrap();
    }
    writeln!(xml, "  </text:list-style>").unwrap();
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;
    use zip::ZipArchive;

    fn make_doc(content: Vec<OdfTextContent>) -> OdfDocument {
        OdfDocument {
            doc_type: OdfType::Text,
            version: "1.2".to_string(),
            metadata: OdfMetadata::default(),
            content: OdfContent::Text {
                content,
                page_layouts: vec![],
                sections: vec![],
            },
            manifest: vec![],
            fonts: vec![],
            styles: vec![],
            automatic_cell_styles: vec![],
        }
    }

    fn zip_entry_names(data: &[u8]) -> Vec<String> {
        let cursor = std::io::Cursor::new(data);
        let mut archive = ZipArchive::new(cursor).unwrap();
        (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
            .collect()
    }

    fn zip_read(data: &[u8], name: &str) -> String {
        let cursor = std::io::Cursor::new(data);
        let mut archive = ZipArchive::new(cursor).unwrap();
        let mut file = archive.by_name(name).unwrap();
        let mut s = String::new();
        file.read_to_string(&mut s).unwrap();
        s
    }

    fn zip_is_stored(data: &[u8], name: &str) -> bool {
        let cursor = std::io::Cursor::new(data);
        let mut archive = ZipArchive::new(cursor).unwrap();
        let file = archive.by_name(name).unwrap();
        file.compression() == CompressionMethod::Stored
    }

    // --- 1. Minimal document ---
    #[test]
    fn test_serialize_minimal_document() {
        let doc = make_doc(vec![OdfTextContent::Paragraph(TextParagraph {
            text: "Hello World".into(),
            style_name: None,
            spans: vec![],
        })]);

        let serializer = OdfSerializer::new();
        let bytes = serializer.serialize(&doc).unwrap();

        // Valid ZIP
        let names = zip_entry_names(&bytes);
        assert!(names.iter().any(|x| x == "mimetype"));
        assert!(names.iter().any(|x| x == "content.xml"));
        assert!(names.iter().any(|x| x == "META-INF/manifest.xml"));

        // Content present
        let content = zip_read(&bytes, "content.xml");
        assert!(content.contains("Hello World"));
    }

    // --- 2. Heading ---
    #[test]
    fn test_serialize_with_heading() {
        let doc = make_doc(vec![
            OdfTextContent::Heading(TextHeading {
                text: "Title".into(),
                level: 1,
                style_name: None,
                spans: vec![],
            }),
            OdfTextContent::Paragraph(TextParagraph {
                text: "Body text".into(),
                style_name: None,
                spans: vec![],
            }),
        ]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let content = zip_read(&bytes, "content.xml");
        assert!(content.contains("text:outline-level=\"1\""));
        assert!(content.contains("Title"));
        assert!(content.contains("Body text"));
    }

    // --- 3. Lists ---
    #[test]
    fn test_serialize_with_list() {
        let doc = make_doc(vec![OdfTextContent::List(OdfList {
            list_style_name: Some("L1".into()),
            items: vec![
                OdfListItem {
                    content: vec![OdfTextContent::Paragraph(TextParagraph {
                        text: "Item 1".into(),
                        style_name: None,
                        spans: vec![],
                    })],
                    nesting_level: 0,
                },
                OdfListItem {
                    content: vec![OdfTextContent::Paragraph(TextParagraph {
                        text: "Item 2".into(),
                        style_name: None,
                        spans: vec![],
                    })],
                    nesting_level: 0,
                },
            ],
            list_type: OdfListType::Unordered,
            continue_numbering: false,
            start_value: None,
        })]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let content = zip_read(&bytes, "content.xml");
        assert!(content.contains("<text:list"));
        assert!(content.contains("<text:list-item>"));
        assert!(content.contains("Item 1"));
        assert!(content.contains("Item 2"));
    }

    // --- 4. Table ---
    #[test]
    fn test_serialize_with_table() {
        let doc = make_doc(vec![OdfTextContent::Table(OdfTable {
            name: Some("Table1".into()),
            rows: vec![
                TableRow {
                    cells: vec![
                        TableCell {
                            text: "A1".into(),
                            row_span: 1,
                            col_span: 1,
                            cell_type: CellType::String,
                            value: None,
                        },
                        TableCell {
                            text: "B1".into(),
                            row_span: 1,
                            col_span: 1,
                            cell_type: CellType::String,
                            value: None,
                        },
                    ],
                },
                TableRow {
                    cells: vec![TableCell {
                        text: "A2".into(),
                        row_span: 1,
                        col_span: 2,
                        cell_type: CellType::String,
                        value: None,
                    }],
                },
            ],
            num_columns: 2,
        })]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let content = zip_read(&bytes, "content.xml");
        assert!(content.contains("<table:table table:name=\"Table1\">"));
        assert!(content.contains("<table:table-row>"));
        assert!(content.contains("<table:table-cell"));
        assert!(content.contains("A1"));
        assert!(content.contains("B1"));
        assert!(content.contains("table:number-columns-spanned=\"2\""));
    }

    // --- 5. Empty document ---
    #[test]
    fn test_serialize_empty_document() {
        let doc = make_doc(vec![]);
        let bytes = OdfSerializer::new().serialize(&doc).unwrap();

        let names = zip_entry_names(&bytes);
        assert!(names.iter().any(|x| x == "mimetype"));
        assert!(names.iter().any(|x| x == "content.xml"));

        let content = zip_read(&bytes, "content.xml");
        assert!(content.contains("<office:text>"));
        assert!(content.contains("</office:text>"));
    }

    // --- 6. mimetype first and uncompressed ---
    #[test]
    fn test_mimetype_first_uncompressed() {
        let doc = make_doc(vec![OdfTextContent::Paragraph(TextParagraph {
            text: "test".into(),
            style_name: None,
            spans: vec![],
        })]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let names = zip_entry_names(&bytes);
        assert_eq!(names[0], "mimetype");
        assert!(zip_is_stored(&bytes, "mimetype"));

        let mt = zip_read(&bytes, "mimetype");
        assert_eq!(mt, "application/vnd.oasis.opendocument.text");
    }

    // --- 7. Manifest present ---
    #[test]
    fn test_manifest_present() {
        let doc = make_doc(vec![]);
        let bytes = OdfSerializer::new().serialize(&doc).unwrap();

        let manifest = zip_read(&bytes, "META-INF/manifest.xml");
        assert!(manifest.contains("manifest:manifest"));
        assert!(manifest.contains("content.xml"));
        assert!(manifest.contains("styles.xml"));
        assert!(manifest.contains("meta.xml"));
        assert!(manifest.contains("application/vnd.oasis.opendocument.text"));
    }

    // --- 8. meta.xml ---
    #[test]
    fn test_meta_xml() {
        let mut doc = make_doc(vec![]);
        doc.metadata.title = Some("My Doc".into());
        doc.metadata.creator = Some("Alice".into());
        doc.metadata.language = Some("en".into());

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let meta = zip_read(&bytes, "meta.xml");
        assert!(meta.contains("<dc:title>My Doc</dc:title>"));
        assert!(meta.contains("<dc:creator>Alice</dc:creator>"));
        assert!(meta.contains("<dc:language>en</dc:language>"));
        assert!(meta.contains("office:document-meta"));
    }

    // --- 9. Roundtrip serialize → parse ---
    #[test]
    fn test_roundtrip_serialize_parse() {
        let doc = make_doc(vec![
            OdfTextContent::Heading(TextHeading {
                text: "Chapter 1".into(),
                level: 1,
                style_name: None,
                spans: vec![],
            }),
            OdfTextContent::Paragraph(TextParagraph {
                text: "Hello roundtrip".into(),
                style_name: None,
                spans: vec![],
            }),
        ]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();

        // Parse back with OdfParser
        let parser = crate::parser::OdfParser::new();
        let parsed = parser.parse(&bytes).unwrap();

        assert_eq!(parsed.doc_type, OdfType::Text);
        if let OdfContent::Text { content, .. } = &parsed.content {
            assert!(content.len() >= 2);
            match &content[0] {
                OdfTextContent::Heading(h) => {
                    assert_eq!(h.text, "Chapter 1");
                    assert_eq!(h.level, 1);
                }
                other => panic!("Expected heading, got {:?}", other),
            }
            // Find paragraph in parsed content
            let has_para = content
                .iter()
                .any(|c| matches!(c, OdfTextContent::Paragraph(p) if p.text == "Hello roundtrip"));
            assert!(has_para, "Expected paragraph with 'Hello roundtrip'");
        } else {
            panic!("Expected Text content");
        }
    }

    // --- 10. XML escaping ---
    #[test]
    fn test_escape_xml() {
        assert_eq!(escape_xml("<>&\"'"), "&lt;&gt;&amp;&quot;&apos;");
        assert_eq!(escape_xml("normal text"), "normal text");
        assert_eq!(escape_xml(""), "");
        assert_eq!(escape_xml("a<b"), "a&lt;b");
    }

    // --- Bonus: Spans with formatting ---
    #[test]
    fn test_serialize_with_spans() {
        let doc = make_doc(vec![OdfTextContent::Paragraph(TextParagraph {
            text: String::new(), // text is ignored when spans are present
            style_name: None,
            spans: vec![
                TextSpan {
                    text: "bold ".into(),
                    style_name: None,
                    bold: true,
                    italic: false,
                    underline: false,
                    strike: false,
                    font: None,
                    color: None,
                    field: None,

                    marker: None,
                    math: None,
                },
                TextSpan {
                    text: "italic".into(),
                    style_name: None,
                    bold: false,
                    italic: true,
                    underline: false,
                    strike: false,
                    font: None,
                    color: None,
                    field: None,

                    marker: None,
                    math: None,
                },
            ],
        })]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let content = zip_read(&bytes, "content.xml");
        assert!(content.contains("<text:span text:style-name=\"T1\">bold </text:span>"));
        assert!(content.contains("<text:span text:style-name=\"T2\">italic</text:span>"));
        assert!(content.contains("fo:font-weight=\"bold\""));
        assert!(content.contains("fo:font-style=\"italic\""));
    }

    // --- ODT span formatting round-trip (bridge support) ---
    // Bold / italic / underline / strike / font / color must survive a
    // serialize → parse cycle through real ODT bytes.
    #[test]
    fn test_odt_span_formatting_roundtrip() {
        let doc = make_doc(vec![OdfTextContent::Paragraph(TextParagraph {
            text: String::new(),
            style_name: None,
            spans: vec![
                TextSpan {
                    text: "bold".into(),
                    style_name: None,
                    bold: true,
                    italic: false,
                    underline: false,
                    strike: false,
                    font: None,
                    color: None,
                    field: None,

                    marker: None,
                    math: None,
                },
                TextSpan {
                    text: "fancy".into(),
                    style_name: None,
                    bold: false,
                    italic: true,
                    underline: true,
                    strike: true,
                    font: Some("Arial".into()),
                    color: Some("#FF0000".into()),
                    field: None,

                    marker: None,
                    math: None,
                },
            ],
        })]);

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let parsed = crate::parser::OdfParser::new()
            .parse(&bytes)
            .expect("parse back");

        let OdfContent::Text { content, .. } = parsed.content else {
            panic!("expected text content");
        };
        assert_eq!(content.len(), 1);
        let OdfTextContent::Paragraph(p) = &content[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(p.spans.len(), 2, "both spans must survive");
        let s1 = &p.spans[0];
        assert_eq!(s1.text, "bold");
        assert!(s1.bold && !s1.italic && !s1.underline && !s1.strike);
        let s2 = &p.spans[1];
        assert_eq!(s2.text, "fancy");
        assert!(s2.italic && s2.underline && s2.strike, "s2 flags: {:?}", s2);
        assert_eq!(s2.font.as_deref(), Some("Arial"));
        assert_eq!(s2.color.as_deref(), Some("#FF0000"));
    }

    // --- F-306: ODP slide background serialization ---
    #[test]
    fn test_f306_odp_slide_background_serialize() {
        let doc = OdfDocument {
            doc_type: OdfType::Presentation,
            version: "1.2".to_string(),
            metadata: OdfMetadata::default(),
            content: OdfContent::Presentation {
                slides: vec![PresentationSlide {
                    name: Some("Slide1".to_string()),
                    text_content: String::new(),
                    notes: None,
                    shapes: vec![],
                    transition: None,
                    slide_layout: None,
                    background: Some(OdpSlideBackground {
                        fill_color: Some("#3B82F6".to_string()),
                    }),
                    master_page: None,
                }],
            },
            manifest: vec![],
            fonts: vec![],
            styles: vec![],
            automatic_cell_styles: vec![],
        };

        let bytes = OdfSerializer::new().serialize(&doc).unwrap();
        let content = zip_read(&bytes, "content.xml");
        // drawing-page-properties style emitted in automatic-styles
        assert!(
            content.contains("style:family=\"drawing-page\""),
            "drawing-page style family missing"
        );
        assert!(
            content.contains("draw:fill=\"solid\""),
            "draw:fill=solid missing"
        );
        assert!(
            content.contains("draw:fill-color=\"#3B82F6\""),
            "draw:fill-color missing"
        );
        // draw:page references the style
        assert!(
            content.contains("draw:style-name=\"pgbg1\""),
            "draw:style-name=pgbg1 missing on draw:page"
        );
    }
}

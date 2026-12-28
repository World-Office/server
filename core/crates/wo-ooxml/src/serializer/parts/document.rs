//! `word/document.xml` - body, paragraphs, runs, tables (and the verbatim
//! sectPr header/footer reference handling).

use crate::model::*;
use crate::serializer::OoxmlSerializer;

use crate::serializer::escape_xml;

/// Remove existing header/footer reference elements from a verbatim
/// `<w:sectPr>` string (they are re-injected with fresh rIds).
pub(crate) fn strip_hf_refs(sect_pr: &str) -> String {
    let mut out = String::with_capacity(sect_pr.len());
    let mut rest = sect_pr;
    while let Some(pos) = rest.find('<') {
        out.push_str(&rest[..pos]);
        let tag_rest = &rest[pos..];
        let is_hf = tag_rest.starts_with("<w:headerReference")
            || tag_rest.starts_with("<w:footerReference");
        let end = tag_rest.find('>').map(|e| e + 1).unwrap_or(tag_rest.len());
        if !is_hf {
            out.push_str(&tag_rest[..end]);
        }
        rest = &tag_rest[end..];
    }
    out.push_str(rest);
    out
}

/// An image block's picture as the package carries it: the part its bytes go into
/// (`word/media/imageN.<ext>`), the relationship id its `<a:blip r:embed>` names, and the bytes.
pub(super) struct ImagePart<'a> {
    pub name: String,
    pub rid: String,
    pub bytes: &'a [u8],
}

/// The relationship ids `build_document_rels` writes itself — an image part's id must not
/// collide with one of them.
const FIXED_REL_IDS: [&str; 7] = [
    "rId1", "rIdHdr", "rIdFtr", "rIdFtn", "rIdCmt", "rIdCmtEx", "rIdNum",
];

/// Every image block of the body, in order, with the part name and relationship id the
/// package gives it — the same names wherever the package writes them (document.xml, its
/// relationships, the content types, the zip). `word/media/imageN` numbers continue after the
/// document's own media parts; an id never collides with a relationship the document has.
pub(super) fn image_parts(body: &DocxBody) -> Vec<ImagePart<'_>> {
    let media_number = |name: &str| {
        name.rsplit('/')
            .next()
            .and_then(|f| f.strip_prefix("image"))
            .and_then(|f| f.split('.').next())
            .and_then(|n| n.parse::<u32>().ok())
    };
    let mut numbers: Vec<u32> = body
        .media
        .iter()
        .filter_map(|m| media_number(&m.name))
        .collect();
    let mut ids: Vec<String> = body
        .image_rels
        .iter()
        .chain(&body.hyperlink_rels)
        .map(|r| r.id.clone())
        .collect();
    ids.extend(FIXED_REL_IDS.iter().map(|s| s.to_string()));
    let mut out = Vec::new();
    for block in &body.blocks {
        if let DocxBlock::Image(img) = block {
            let mut n = 1;
            while numbers.contains(&n) {
                n += 1;
            }
            numbers.push(n);
            let mut k = 1;
            while ids.contains(&format!("rIdImg{k}")) {
                k += 1;
            }
            let rid = format!("rIdImg{k}");
            ids.push(rid.clone());
            out.push(ImagePart {
                name: format!("word/media/image{n}.{}", image_extension(&img.bytes)),
                rid,
                bytes: &img.bytes,
            });
        }
    }
    out
}

/// A chart's part as the package carries it (X-CHART3-WIRE): the `word/charts/chartN.xml` its
/// `c:chartSpace` goes into, the relationship id its `c:chart/@r:id` names, and the carrier.
pub(super) struct ChartPart<'a> {
    pub name: String,
    pub rid: String,
    pub chart: &'a DocxChart,
}

/// Every chart of the body, in document order, with the part name and relationship id the
/// package gives it — the same names wherever the package writes them (document.xml, its
/// relationships, the content types, the zip). `word/charts/chartN` numbering continues past
/// the chart parts the package already carries in the unmanaged bag (a header's chart, say);
/// an id never collides with a relationship the document has.
pub(super) fn chart_parts(body: &DocxBody) -> Vec<ChartPart<'_>> {
    let chart_number = |name: &str| {
        name.rsplit('/')
            .next()
            .and_then(|f| f.strip_prefix("chart"))
            .and_then(|f| f.split('.').next())
            .and_then(|n| n.parse::<u32>().ok())
    };
    let mut numbers: Vec<u32> = body
        .unmanaged_parts
        .iter()
        .filter_map(|p| chart_number(&p.name))
        .collect();
    let mut ids: Vec<String> = body
        .image_rels
        .iter()
        .chain(&body.hyperlink_rels)
        .map(|r| r.id.clone())
        .collect();
    ids.extend(FIXED_REL_IDS.iter().map(|s| s.to_string()));
    let mut out = Vec::new();
    for chart in &body.charts {
        let mut n = 1;
        while numbers.contains(&n) {
            n += 1;
        }
        numbers.push(n);
        let mut k = 1;
        while ids.contains(&format!("rIdChart{k}")) {
            k += 1;
        }
        let rid = format!("rIdChart{k}");
        ids.push(rid.clone());
        out.push(ChartPart {
            name: format!("word/charts/chart{n}.xml"),
            rid,
            chart,
        });
    }
    out
}

/// The file extension (and so the content type) of a picture's bytes, by its signature;
/// `bin` for bytes that are no picture the package knows.
pub(super) fn image_extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, ..] => "jpeg",
        [b'G', b'I', b'F', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        _ => "bin",
    }
}

impl OoxmlSerializer {
    pub(crate) fn build_document_xml(&self, doc: &OoxmlDocument) -> String {
        let mut xml = String::new();
        xml.push_str(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
            xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
  <w:body>"#,
        );

        if let Some(ref body) = doc.docx_body {
            // P2-06: block-level w:sdt wrappers re-apply their verbatim
            // sdtPr around the captured block ranges (nested wraps nest).
            // Wraps whose range no longer fits (mutated model) are skipped
            // rather than emitting a malformed wrapper.
            let valid_wraps: Vec<&DocxSdtWrap> = body
                .sdt_wraps
                .iter()
                .filter(|w| w.start <= w.end && w.end < body.blocks.len())
                .collect();
            let mut images = image_parts(body).into_iter();
            for (i, block) in body.blocks.iter().enumerate() {
                for w in valid_wraps.iter().filter(|w| w.start == i) {
                    xml.push_str("<w:sdt>");
                    if !w.pr.is_empty() {
                        xml.push_str(w.pr.as_str());
                    }
                    xml.push_str("<w:sdtContent>");
                }
                match block {
                    DocxBlock::Paragraph(para) => {
                        xml.push_str(&self.serialize_paragraph(para));
                    }
                    DocxBlock::Table(table) => {
                        xml.push_str(&self.serialize_table(table));
                    }
                    DocxBlock::Image(image) => {
                        // A picture is a paragraph with one run carrying the drawing — the
                        // `w:drawing` of a `w:body` child is not schema-valid. The parts
                        // (media, relationship) come from `image_parts`, in step with the
                        // blocks; a package without the part still writes the picture.
                        let part = images.next();
                        xml.push_str(&Self::image_paragraph_xml(image, part.as_ref()));
                    }
                }
                for _ in valid_wraps.iter().filter(|w| w.end == i) {
                    xml.push_str("</w:sdtContent></w:sdt>");
                }
            }

            // The charts (X-CHART3-WIRE): one paragraph each carrying the chart's drawing —
            // the `c:chart` graphic frame Word writes — after the body's in-flow blocks (the
            // session appends a chart to the body; a carrier holds no block position of its
            // own), in document order. The parts and relationships come from `chart_parts`, in
            // step with the paragraphs.
            for (n, part) in chart_parts(body).into_iter().enumerate() {
                xml.push_str(&Self::chart_paragraph_xml(
                    part.chart,
                    &part.rid,
                    n as u32 + 1,
                ));
            }

            // The shape tree: each shape as its `<w:drawing>` after the body's in-flow blocks.
            // A shape parsed from a foreign document re-emits its captured verbatim subtree so
            // every property (effects, geometry adjustments, text, …) survives exactly. A shape
            // the SESSION drew (the Draw panel's insert / the z-order ops' tree — no verbatim,
            // the engine never had XML to capture) is generated from the model instead — the
            // alternative is dropping the tree on save, which lost the z-order rows the L2 walk
            // measured (page.bring-forward / page.send-backward: the swap mutated the live model
            // but the package carried no drawing at all). Shapes are anchored — they float
            // beside the text flow — so emitting them here changes no meaning, only document
            // order. The z-order IS the tree order: a later entry draws in front, and the
            // generated anchor's relativeHeight carries the same order for Word.
            for (n, shape) in body.shapes.iter().enumerate() {
                if !shape.verbatim.is_empty() {
                    xml.push_str("    ");
                    xml.push_str(shape.verbatim.as_str());
                    xml.push('\n');
                } else {
                    xml.push_str(&self.shape_drawing_xml(shape, n as u32 + 1));
                }
            }

            // Body-level <w:sectPr>: when page furniture is present the
            // references are (re)injected with fresh rIds, since the parts are
            // always re-emitted as header1/footer1.xml. Without furniture a
            // verbatim sectPr survives unchanged (page geometry etc.).
            let hf_refs = Self::hf_sectpr_refs(doc);
            match (&body.raw_sect_pr, hf_refs.is_empty()) {
                (Some(raw), true) => {
                    xml.push_str("    ");
                    xml.push_str(raw);
                    xml.push('\n');
                }
                (Some(raw), false) => {
                    // strip stale references, then inject fresh ones at the
                    // start of the (first) sectPr content
                    let stripped = strip_hf_refs(raw);
                    if let Some(gt) = stripped.find('>') {
                        xml.push_str("    ");
                        xml.push_str(&stripped[..gt + 1]);
                        xml.push_str(&hf_refs);
                        xml.push_str(&stripped[gt + 1..]);
                        xml.push('\n');
                    } else {
                        xml.push_str("    ");
                        xml.push_str(raw);
                        xml.push('\n');
                    }
                }
                (None, false) => {
                    xml.push_str(&format!(
                        "    <w:sectPr>{}<w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr>\n",
                        hf_refs
                    ));
                }
                (None, true) => {}
            }
        }

        xml.push_str("  </w:body>\n</w:document>");
        xml
    }

    /// An image block's picture as a paragraph with one run: a `w:drawing` whose
    /// `wp:extent` is the picture's size (EMU), a `pic:pic` whose `a:blip` embeds the part's
    /// relationship id — the shape Word writes (demo.docx's banner reads the same). A floating
    /// image (`float`) anchors instead of inlining, with its wrap mode and position.
    pub(super) fn image_paragraph_xml(image: &DocxImage, part: Option<&ImagePart<'_>>) -> String {
        let (cx, cy) = (image.width_emu, image.height_emu);
        let rid = part.map(|p| p.rid.as_str()).unwrap_or("");
        let picture = format!(
            "<pic:pic><pic:nvPicPr><pic:cNvPr id=\"1\" name=\"Picture\"/><pic:cNvPicPr/></pic:nvPicPr>             <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>             <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>             <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>"
        );
        let graphic = format!(
            "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">{picture}</a:graphicData></a:graphic>"
        );
        let (open, position, wrap, doc_pr, close) = match &image.float {
            None => (
                "<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">".to_string(),
                String::new(),
                String::new(),
                "<wp:docPr id=\"1\" name=\"Picture\"/>",
                "</wp:inline>",
            ),
            Some(float) => {
                let pos_h = if float.align == "right" {
                    "<wp:align>right</wp:align>".to_string()
                } else {
                    format!("<wp:posOffset>{}</wp:posOffset>", float.offset_x)
                };
                let (wrap_element, behind) = match image.wrap_mode.as_str() {
                    "tight" => ("<wp:wrapTight wrapText=\"bothSides\"/>", "0"),
                    "through" => ("<wp:wrapThrough wrapText=\"bothSides\"/>", "0"),
                    "topBottom" => ("<wp:wrapTopAndBottom/>", "0"),
                    "behind" => ("<wp:wrapNone/>", "1"),
                    "inFront" => ("<wp:wrapNone/>", "0"),
                    _ => ("<wp:wrapSquare wrapText=\"bothSides\"/>", "0"),
                };
                (
                    format!(
                        "<wp:anchor distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" simplePos=\"0\" relativeHeight=\"0\" behindDoc=\"{behind}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">"
                    ),
                    format!(
                        "<wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"page\">{pos_h}</wp:positionH>                         <wp:positionV relativeFrom=\"page\"><wp:posOffset>{}</wp:posOffset></wp:positionV>",
                        float.offset_y
                    ),
                    wrap_element.to_string(),
                    "<wp:docPr id=\"1\" name=\"Picture\"/>",
                    "</wp:anchor>",
                )
            }
        };
        format!(
            "    <w:p><w:r><w:drawing>{open}{position}<wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
             <wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap}{doc_pr}{graphic}{close}</w:drawing></w:r></w:p>\n"
        )
    }

    /// A chart's drawing as a paragraph with one run (X-CHART3-WIRE): the `c:chart` graphic
    /// frame Word writes — a `w:drawing` whose `a:graphicData` is the chart schema and whose
    /// `c:chart/@r:id` names the chart part's relationship — sized by `wp:extent` (the
    /// carrier's EMU extent). A chart floats (the layout floats every chart; the carrier's
    /// `float: None` is "at the left margin, no offset"): it anchors with its wrap mode and
    /// position like a floated picture, at the default position when `float` is `None`. Only
    /// the wrap token "inline" inlines. The horizontal position is the anchor's choice —
    /// `wp:align` for a right-aligned chart with no offset, else the offset (the schema
    /// expresses one of the two, never both). The chart part's XML is `build_word_chart_xml`;
    /// the paragraph references it, nothing more.
    pub(super) fn chart_paragraph_xml(chart: &DocxChart, rid: &str, n: u32) -> String {
        let (cx, cy) = (chart.width_emu, chart.height_emu);
        let graphic = format!(
            "<a:graphic><a:graphicData uri=\"{CHART_GRAPHIC_URI}\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{rid}\"/></a:graphicData></a:graphic>"
        );
        let doc_pr = format!("<wp:docPr id=\"{n}\" name=\"Chart {n}\"/><wp:cNvGraphicFramePr/>");
        let default_float = DocxImageFloat::default();
        let float = chart.float.as_ref().unwrap_or(&default_float);
        let inline = chart.float.is_none() && chart.wrap_mode == "inline";
        let (open, position, wrap, close) = if inline {
            (
                "<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">".to_string(),
                String::new(),
                String::new(),
                "</wp:inline>",
            )
        } else {
            let pos_h = if float.align == "right" && float.offset_x == 0 {
                "<wp:align>right</wp:align>".to_string()
            } else {
                format!("<wp:posOffset>{}</wp:posOffset>", float.offset_x)
            };
            let (wrap_element, behind) = Self::chart_wrap_element(&chart.wrap_mode);
            (
                format!(
                    "<wp:anchor distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" simplePos=\"0\" relativeHeight=\"0\" behindDoc=\"{behind}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">"
                ),
                format!(
                    "<wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"page\">{pos_h}</wp:positionH>                         <wp:positionV relativeFrom=\"page\"><wp:posOffset>{}</wp:posOffset></wp:positionV>",
                    float.offset_y
                ),
                wrap_element.to_string(),
                "</wp:anchor>",
            )
        };
        format!(
            "    <w:p><w:r><w:drawing>{open}{position}<wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
             <wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap}{doc_pr}{graphic}{close}</w:drawing></w:r></w:p>\n"
        )
    }

    /// The `wp:wrap*` element (and `behindDoc`) of a chart's wrap mode — the carrier's tokens
    /// ("square", "tight" = the square wrap, "top-and-bottom", "none") and the picture's
    /// ("topBottom", "behind", "inFront", "through"); square is Word's default.
    pub(super) fn chart_wrap_element(wrap_mode: &str) -> (&'static str, &'static str) {
        match wrap_mode {
            "tight" => ("<wp:wrapTight wrapText=\"bothSides\"/>", "0"),
            "through" => ("<wp:wrapThrough wrapText=\"bothSides\"/>", "0"),
            "topBottom" | "top-and-bottom" | "topAndBottom" => ("<wp:wrapTopAndBottom/>", "0"),
            "behind" => ("<wp:wrapNone/>", "1"),
            "inFront" | "none" => ("<wp:wrapNone/>", "0"),
            _ => ("<wp:wrapSquare wrapText=\"bothSides\"/>", "0"),
        }
    }

    /// A session-drawn shape's drawing as a body-level `w:drawing` (the verbatim shapes' own
    /// position — the body parser reads a shape's anchor there): a `wp:anchor` carrying a
    /// `wps:wsp` word-processing shape, exactly the structure the parser models
    /// (`parse_block_shape`) — extent, positionH/V offsets, wrap, preset geometry, fill/line
    /// colours, the text box's paragraphs. The anchor's `relativeHeight` is the shape's tree
    /// position (a later entry draws in front — the z-order ops' one mutation), so Word reads
    /// the same stacking the model keeps. No relationship is involved (a shape carries no
    /// part of its own), so the drawing needs nothing outside the document part.
    pub(super) fn shape_drawing_xml(&self, shape: &DocxShape, n: u32) -> String {
        let (cx, cy) = (shape.width_emu, shape.height_emu);
        let default_float = DocxShapeFloat {
            align: "left".to_string(),
            ..Default::default()
        };
        let float = shape.float.as_ref().unwrap_or(&default_float);
        // The schema expresses positionH as an align OR an offset, never both: the offset
        // unless the shape sits aligned at the margin with nothing to offset (the image/chart
        // writers' rule).
        let pos_h = if float.offset_x == 0
            && matches!(
                float.align.as_str(),
                "center" | "right" | "inside" | "outside"
            ) {
            format!("<wp:align>{}</wp:align>", float.align)
        } else {
            format!("<wp:posOffset>{}</wp:posOffset>", float.offset_x)
        };
        let (wrap_element, behind) = Self::chart_wrap_element(&shape.wrap_mode);
        let fill = shape
            .fill
            .as_ref()
            .map(|c| format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>"))
            .unwrap_or_default();
        let line = shape
            .line
            .as_ref()
            .map(|c| format!("<a:ln><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:ln>"))
            .unwrap_or_default();
        // A text box IS a shape with text: its paragraphs ride the wps:txbx content.
        let text = if shape.text.is_empty() {
            String::new()
        } else {
            let paras: String = shape
                .text
                .iter()
                .map(|p| self.serialize_paragraph(p))
                .collect();
            format!("<wps:txbx><w:txbxContent>{paras}</w:txbxContent></wps:txbx>")
        };
        format!(
            "    <w:drawing><wp:anchor distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\" simplePos=\"0\" \
             relativeHeight=\"{n}\" behindDoc=\"{behind}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">\
             <wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"page\">{pos_h}</wp:positionH>\
             <wp:positionV relativeFrom=\"page\"><wp:posOffset>{}</wp:posOffset></wp:positionV>\
             <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap_element}\
             <wp:docPr id=\"{n}\" name=\"Shape {n}\"/>\
             <a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\">\
             <wps:wsp><wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
             <a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>{fill}{line}</wps:spPr>{text}</wps:wsp>\
             </a:graphicData></a:graphic></wp:anchor></w:drawing>\n",
            float.offset_y, shape.shape_type,
        )
    }

    pub(crate) fn serialize_paragraph(&self, para: &DocxParagraph) -> String {
        let mut xml = String::from("    <w:p>");

        // Verbatim <w:pPr> captured at parse time wins over typed properties.
        if let Some(ref raw) = para.raw_ppr {
            xml.push_str(raw);
        } else {
            // Paragraph properties
            let has_props = para.style_id.is_some()
                || para.properties.alignment.is_some()
                || para.properties.indent_left.is_some()
                || para.properties.indent_right.is_some()
                || para.properties.indent_first_line.is_some()
                || para.properties.indent_hanging.is_some()
                || para.properties.spacing_before.is_some()
                || para.properties.spacing_after.is_some()
                || para.properties.spacing_line.is_some()
                || para.properties.keep_lines
                || para.properties.keep_next
                || para.properties.widow_control.is_some()
                || para.properties.contextual_spacing
                || para.properties.page_break_before
                || para.properties.bidi
                || para.properties.outline_level.is_some()
                || para.properties.num_id.is_some()
                || para.properties.shading.is_some()
                || para.properties.borders.is_some()
                || para.properties.paragraph_mark_revision.is_some()
                || !para.properties.tab_stops.is_empty();

            if has_props {
                xml.push_str("<w:pPr>");
                if let Some(ref style) = para.style_id {
                    xml.push_str("<w:pStyle w:val=\"");
                    xml.push_str(&escape_xml(style));
                    xml.push_str("\"/>");
                }
                if let Some(align) = para.properties.alignment {
                    let val = match align {
                        TextAlignment::Left => "left",
                        TextAlignment::Center => "center",
                        TextAlignment::Right => "right",
                        TextAlignment::Both => "both",
                    };
                    xml.push_str("<w:jc w:val=\"");
                    xml.push_str(val);
                    xml.push_str("\"/>");
                }
                if let Some(nid) = para.properties.num_id {
                    let mut numpr = format!(
                        "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/>",
                        para.properties.ilvl.unwrap_or(0),
                        nid
                    );
                    // C2-3: per-paragraph numbering start override.
                    if let Some(sv) = para.properties.start_value {
                        numpr.push_str(&format!("<w:startValue w:val=\"{}\"/>", sv));
                    }
                    numpr.push_str("</w:numPr>");
                    xml.push_str(&numpr);
                }
                if let Some(il) = para.properties.indent_left {
                    xml.push_str(&format!("<w:ind w:left=\"{}\"", il));
                    if let Some(ir) = para.properties.indent_right {
                        xml.push_str(&format!(" w:right=\"{}\"", ir));
                    }
                    if let Some(fi) = para.properties.indent_first_line {
                        xml.push_str(&format!(" w:firstLine=\"{}\"", fi));
                    }
                    if let Some(ih) = para.properties.indent_hanging {
                        xml.push_str(&format!(" w:hanging=\"{}\"", ih));
                    }
                    xml.push_str("/>");
                } else {
                    // Write individual indent properties if only some are set
                    let mut ind_parts = Vec::new();
                    if let Some(ir) = para.properties.indent_right {
                        ind_parts.push(format!("w:right=\"{}\"", ir));
                    }
                    if let Some(fi) = para.properties.indent_first_line {
                        ind_parts.push(format!("w:firstLine=\"{}\"", fi));
                    }
                    if let Some(ih) = para.properties.indent_hanging {
                        ind_parts.push(format!("w:hanging=\"{}\"", ih));
                    }
                    if !ind_parts.is_empty() {
                        xml.push_str("<w:ind ");
                        xml.push_str(&ind_parts.join(" "));
                        xml.push_str("/>");
                    }
                }
                if let Some(sb) = para.properties.spacing_before {
                    xml.push_str(&format!("<w:spacing w:before=\"{}\"", sb));
                    if let Some(sa) = para.properties.spacing_after {
                        xml.push_str(&format!(" w:after=\"{}\"", sa));
                    }
                    if let Some(sl) = para.properties.spacing_line {
                        xml.push_str(&format!(" w:line=\"{}\"", sl));
                        if let Some(rule) = para.properties.spacing_line_rule {
                            let rule_str = match rule {
                                LineSpacingRule::Auto => "auto",
                                LineSpacingRule::Exact => "exact",
                                LineSpacingRule::AtLeast => "atLeast",
                            };
                            xml.push_str(&format!(" w:lineRule=\"{}\"", rule_str));
                        }
                    }
                    xml.push_str("/>");
                } else {
                    let mut sp_parts = Vec::new();
                    if let Some(sa) = para.properties.spacing_after {
                        sp_parts.push(format!("w:after=\"{}\"", sa));
                    }
                    if let Some(sl) = para.properties.spacing_line {
                        sp_parts.push(format!("w:line=\"{}\"", sl));
                        if let Some(rule) = para.properties.spacing_line_rule {
                            let rule_str = match rule {
                                LineSpacingRule::Auto => "auto",
                                LineSpacingRule::Exact => "exact",
                                LineSpacingRule::AtLeast => "atLeast",
                            };
                            sp_parts.push(format!("w:lineRule=\"{}\"", rule_str));
                        }
                    }
                    if !sp_parts.is_empty() {
                        xml.push_str("<w:spacing ");
                        xml.push_str(&sp_parts.join(" "));
                        xml.push_str("/>");
                    }
                }
                if para.properties.keep_lines {
                    xml.push_str("<w:keepLines/>");
                }
                if para.properties.keep_next {
                    xml.push_str("<w:keepNext/>");
                }
                // Orphan/widow control: `w:widowControl` (on) or the explicit
                // `w:val="0"` off — Word writes the element in both states
                // once the user touches the setting.
                if let Some(on) = para.properties.widow_control {
                    if on {
                        xml.push_str("<w:widowControl/>");
                    } else {
                        xml.push_str("<w:widowControl w:val=\"0\"/>");
                    }
                }
                if para.properties.contextual_spacing {
                    xml.push_str("<w:contextualSpacing/>");
                }
                // The paragraph's tab stops (X4-WIRE — the Paragraph dialog's Tabs page):
                // `w:tabs` > `w:tab @w:val/@w:pos/@w:leader`, the parser's own shape.
                if !para.properties.tab_stops.is_empty() {
                    xml.push_str("<w:tabs>");
                    for tab in &para.properties.tab_stops {
                        let kind = match tab.kind {
                            TabStopKind::Left => "left",
                            TabStopKind::Center => "center",
                            TabStopKind::Right => "right",
                            TabStopKind::Decimal => "decimal",
                            TabStopKind::Bar => "bar",
                        };
                        xml.push_str(&format!("<w:tab w:val=\"{kind}\" w:pos=\"{}\"", tab.pos));
                        if let Some(leader) = &tab.leader {
                            xml.push_str(&format!(" w:leader=\"{}\"", escape_xml(leader)));
                        }
                        xml.push_str("/>");
                    }
                    xml.push_str("</w:tabs>");
                }
                if para.properties.page_break_before {
                    xml.push_str("<w:pageBreakBefore/>");
                }
                // F-041: RTL paragraph direction
                if para.properties.bidi {
                    xml.push_str("<w:bidi/>");
                }
                // F-040: paragraph shading (w:shd w:fill="...")
                if let Some(ref fill) = para.properties.shading {
                    xml.push_str(&format!(
                        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
                        escape_xml(fill)
                    ));
                }
                // F-040: paragraph borders (w:pBdr)
                if let Some(ref borders) = para.properties.borders {
                    xml.push_str("<w:pBdr>");
                    if let Some(ref b) = borders.top {
                        xml.push_str(&self.serialize_border("top", b));
                    }
                    if let Some(ref b) = borders.left {
                        xml.push_str(&self.serialize_border("left", b));
                    }
                    if let Some(ref b) = borders.bottom {
                        xml.push_str(&self.serialize_border("bottom", b));
                    }
                    if let Some(ref b) = borders.right {
                        xml.push_str(&self.serialize_border("right", b));
                    }
                    xml.push_str("</w:pBdr>");
                }
                // Outline level (w:outlineLvl). The model's outline level is
                // the heading level the ops write (1-based); without this
                // emission the level never reached any package, so every
                // save dropped it (applyHeading1-relevel fidelity).
                if let Some(level) = para.properties.outline_level {
                    xml.push_str(&format!("<w:outlineLvl w:val=\"{}\"/>", level.min(8)));
                }
                // P4-D01: paragraph-mark revision (w:rPr/w:ins|w:del|
                // w:moveFrom|w:moveTo) — emitted last in w:pPr, the
                // schema position of w:rPr.
                if let Some(rev) = &para.properties.paragraph_mark_revision {
                    xml.push_str("<w:rPr>");
                    xml.push_str(&Self::revision_open_tag(rev));
                    xml.push_str("</w:rPr>");
                }
                xml.push_str("</w:pPr>");
            }
        }

        // Emit runs, grouping consecutive runs that share a hyperlink r:id
        // into a single <w:hyperlink r:id="..."> wrapper (P2-06: runs
        // sharing a w:anchor are grouped the same way, with the anchor
        // attribute instead of r:id).
        //
        // P4-D01: del_depth tracks how deep inside a w:del wrapper we are —
        // runs inside one must re-emit their text as w:delText (the deleted
        // content element), not w:t.
        let mut del_depth: usize = 0;
        let mut i = 0;
        while i < para.runs.len() {
            let run = &para.runs[i];
            // P4-D01: revision markers open/close the tracked-change wrapper
            // (w:ins / w:del / w:moveFrom / w:moveTo); runs between the
            // markers are emitted inside the wrapper in run order, so the
            // span position and its author/date metadata survive a round
            // trip.
            if let Some(rm) = &run.revision {
                match rm {
                    RevisionMarker::Start(rev) => {
                        xml.push_str(&Self::revision_open_tag(rev));
                        if rev.kind == RevisionKind::Deletion {
                            del_depth += 1;
                        }
                        i += 1;
                        continue;
                    }
                    RevisionMarker::End(kind) => {
                        xml.push_str(&format!("</w:{}>", kind.as_str()));
                        if *kind == RevisionKind::Deletion {
                            del_depth = del_depth.saturating_sub(1);
                        }
                        i += 1;
                        continue;
                    }
                }
            }
            // P2-06: bookmark markers hoist out as bare w:bookmarkStart /
            // w:bookmarkEnd elements (never a <w:r>), in run order.
            if let Some(bm) = &run.bookmark {
                match bm {
                    BookmarkMarker::Start(b) => {
                        let mut el = format!(r#"<w:bookmarkStart w:id="{}""#, escape_xml(&b.id));
                        if let Some(name) = &b.name {
                            el.push_str(&format!(r#" w:name="{}""#, escape_xml(name)));
                        }
                        el.push_str("/>");
                        xml.push_str(&el);
                        i += 1;
                        continue;
                    }
                    BookmarkMarker::End(id) => {
                        xml.push_str(&format!(r#"<w:bookmarkEnd w:id="{}"/>"#, escape_xml(id)));
                        i += 1;
                        continue;
                    }
                }
            }
            // P2-06: inline sdt markers open/close the content control
            // wrapper; the verbatim w:sdtPr rides the Start marker.
            if let Some(sm) = &run.sdt {
                match sm {
                    SdtMarker::Start { pr } => {
                        xml.push_str("<w:sdt>");
                        if !pr.is_empty() {
                            xml.push_str(pr);
                        }
                        xml.push_str("<w:sdtContent>");
                        i += 1;
                        continue;
                    }
                    SdtMarker::End => {
                        xml.push_str("</w:sdtContent></w:sdt>");
                        i += 1;
                        continue;
                    }
                }
            }
            // P4-D02: paragraph-level OMML math hoists out as the bare
            // verbatim m:oMath / m:oMathPara element (never a <w:r>) — the
            // linear m:t text on the marker run is extraction-only and must
            // not leak back into the XML. A run that merely *carries*
            // nested m:oMath (parsed from w:r content) is not a marker run:
            // it falls through to serialize_run, which re-emits the math
            // inside its <w:r> wrapper.
            if Self::is_math_marker_run(run) {
                xml.push_str(&run.math.as_ref().expect("checked").verbatim);
                i += 1;
                continue;
            }
            match run.hyperlink_rid.as_deref() {
                None => {
                    // F-102: comment anchor markers are paragraph-level
                    // siblings, not run content. Start/End hoist out as bare
                    // markers; End also emits the reference run (Word order).
                    match &run.comment_anchor {
                        Some(CommentAnchor::Start(id)) => {
                            xml.push_str(&format!(
                                "<w:commentRangeStart w:id=\"{}\"/>",
                                escape_xml(id)
                            ));
                            i += 1;
                            continue;
                        }
                        Some(CommentAnchor::End(id)) => {
                            xml.push_str(&format!(
                                "<w:commentRangeEnd w:id=\"{}\"/>",
                                escape_xml(id)
                            ));
                            // Word writes the reference run right after the range end, and
                            // the parser keeps it as its own marker run: emit it here only
                            // when the model has none, or every save adds one.
                            let reference_follows = matches!(
                                para.runs.get(i + 1).and_then(|r| r.comment_anchor.as_ref()),
                                Some(CommentAnchor::Reference(next)) if next == id
                            );
                            if !reference_follows {
                                xml.push_str(&format!(
                                    "<w:r><w:commentReference w:id=\"{}\"/></w:r>",
                                    escape_xml(id)
                                ));
                            }
                            i += 1;
                            continue;
                        }
                        Some(CommentAnchor::Reference(id)) => {
                            xml.push_str(&format!(
                                "<w:r><w:commentReference w:id=\"{}\"/></w:r>",
                                escape_xml(id)
                            ));
                            i += 1;
                            continue;
                        }
                        None => {}
                    }
                    // P2-06: internal (bookmark-target) hyperlinks group
                    // consecutive runs sharing w:anchor into one
                    // <w:hyperlink w:anchor="..."> wrapper. The ScreenTip
                    // rides the wrapper (w:tooltip) — the runs of one group
                    // carry the same one.
                    if let Some(anchor) = run.hyperlink_anchor.as_deref() {
                        let tip = run
                            .hyperlink_tooltip
                            .as_deref()
                            .map(|t| format!(" w:tooltip=\"{}\"", escape_xml(t)))
                            .unwrap_or_default();
                        xml.push_str(&format!(
                            r#"<w:hyperlink w:anchor="{}"{tip}>"#,
                            escape_xml(anchor)
                        ));
                        while i < para.runs.len()
                            && para.runs[i].hyperlink_anchor.as_deref() == Some(anchor)
                        {
                            xml.push_str(&self.serialize_run(&para.runs[i], del_depth > 0));
                            i += 1;
                        }
                        xml.push_str("</w:hyperlink>");
                        continue;
                    }
                    xml.push_str(&self.serialize_run(run, del_depth > 0));
                    i += 1;
                }
                Some(rid) => {
                    // The ScreenTip rides the wrapper (w:tooltip) — the runs
                    // of one group carry the same one.
                    let tip = run
                        .hyperlink_tooltip
                        .as_deref()
                        .map(|t| format!(" w:tooltip=\"{}\"", escape_xml(t)))
                        .unwrap_or_default();
                    xml.push_str(&format!("<w:hyperlink r:id=\"{}\"{tip}>", escape_xml(rid)));
                    while i < para.runs.len() && para.runs[i].hyperlink_rid.as_deref() == Some(rid)
                    {
                        xml.push_str(&self.serialize_run(&para.runs[i], del_depth > 0));
                        i += 1;
                    }
                    xml.push_str("</w:hyperlink>");
                }
            }
        }

        // Verbatim <w:fldSimple> subtrees (captured at parse time) so PAGE /
        // NUMPAGES fields survive a round trip.
        for fld in &para.raw_flds {
            xml.push_str(fld);
        }

        // Fields engine: typed DocxField entries that were created in code
        // (not produced by parsing) serialize as canonical complex fields.
        // Parse-derived fields are already materialized above — either as a
        // verbatim fldSimple subtree or as fldChar/instrText marker runs — so
        // they are skipped to avoid duplicating the field.
        let fields_materialized =
            !para.raw_flds.is_empty() || para.runs.iter().any(|r| r.field.is_some());
        if !fields_materialized {
            for field in &para.fields {
                xml.push_str(&Self::field_to_xml(field));
            }
        }

        xml.push_str("</w:p>\n");
        xml
    }

    /// Fields engine: serialize a typed [`DocxField`] as the canonical
    /// complex form — begin / instrText / separate / cached result / end —
    /// for fields created in code (never parsed from XML).
    pub(crate) fn field_to_xml(field: &DocxField) -> String {
        let mut xml = String::new();
        xml.push_str("<w:r><w:fldChar w:fldCharType=\"begin\"");
        if field.dirty {
            xml.push_str(" w:dirty=\"true\"");
        }
        if field.locked {
            xml.push_str(" w:fldLock=\"true\"");
        }
        xml.push_str("/></w:r>");
        xml.push_str("<w:r><w:instrText xml:space=\"preserve\">");
        xml.push_str(&escape_xml(&field.instruction));
        xml.push_str("</w:instrText></w:r>");
        if let Some(result) = &field.cached_result {
            if !result.is_empty() {
                xml.push_str("<w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>");
                xml.push_str("<w:r><w:t xml:space=\"preserve\">");
                xml.push_str(&escape_xml(result));
                xml.push_str("</w:t></w:r>");
            }
        }
        xml.push_str("<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>");
        xml
    }

    /// P4-D01: the opening tag of a revision wrapper element
    /// (`<w:ins|del|moveFrom|moveTo>` with its id/author/date attributes;
    /// missing attributes are omitted).
    pub(crate) fn revision_open_tag(rev: &DocxRevision) -> String {
        let mut el = format!("<w:{}", rev.kind.as_str());
        if let Some(id) = &rev.id {
            el.push_str(&format!(" w:id=\"{}\"", escape_xml(id)));
        }
        if let Some(author) = &rev.author {
            el.push_str(&format!(" w:author=\"{}\"", escape_xml(author)));
        }
        if let Some(date) = &rev.date {
            el.push_str(&format!(" w:date=\"{}\"", escape_xml(date)));
        }
        el.push('>');
        el
    }

    /// P4-D02: a pure math marker run — the shape `parse_paragraph` pushes
    /// for a paragraph-level `m:oMath` / `m:oMathPara` (math + linear
    /// extraction text, nothing else). Runs parsed from `<w:r>` content
    /// that carry nested math fail at least one of these checks and
    /// serialize through `serialize_run` instead, so the math stays inside
    /// its `<w:r>` wrapper as in the source.
    pub(crate) fn is_math_marker_run(run: &DocxRun) -> bool {
        match &run.math {
            Some(math) => {
                run.text == math.linear_text
                    && run.raw_rpr.is_none()
                    && run.drawing.is_none()
                    && run.pict.is_none()
                    && run.alternate_content.is_none()
                    && run.footnote_rid.is_none()
                    && run.image_rid.is_none()
                    && run.field.is_none()
                    && run.bookmark.is_none()
                    && run.sdt.is_none()
                    && run.revision.is_none()
                    && run.comment_anchor.is_none()
                    && run.hyperlink_rid.is_none()
                    && run.hyperlink_anchor.is_none()
            }
            None => false,
        }
    }

    /// Serialize a run. `deleted` marks a run inside a `w:del` (or nested
    /// delete) wrapper: its text re-emits as `w:delText` (the deleted
    /// content element) instead of `w:t`, per ECMA-376.
    pub(crate) fn serialize_run(&self, run: &DocxRun, deleted: bool) -> String {
        let mut xml = String::from("<w:r>");

        // Fields engine: complex-field markers re-emit verbatim (fldChar
        // begin/separate/end boundaries and instrText chunks) so fields the
        // document carried survive a round trip. Instruction text lives on
        // the marker only and must not render as run text.
        match &run.field {
            Some(FieldMarker::Begin { dirty, locked }) => {
                if let Some(ref raw) = run.raw_rpr {
                    xml.push_str(raw);
                }
                xml.push_str("<w:fldChar w:fldCharType=\"begin\"");
                if *dirty {
                    xml.push_str(" w:dirty=\"true\"");
                }
                if *locked {
                    xml.push_str(" w:fldLock=\"true\"");
                }
                xml.push_str("/></w:r>");
                return xml;
            }
            Some(FieldMarker::Separate) => {
                if let Some(ref raw) = run.raw_rpr {
                    xml.push_str(raw);
                }
                xml.push_str("<w:fldChar w:fldCharType=\"separate\"/></w:r>");
                return xml;
            }
            Some(FieldMarker::End) => {
                if let Some(ref raw) = run.raw_rpr {
                    xml.push_str(raw);
                }
                xml.push_str("<w:fldChar w:fldCharType=\"end\"/></w:r>");
                return xml;
            }
            Some(FieldMarker::Instruction(text)) => {
                if let Some(ref raw) = run.raw_rpr {
                    xml.push_str(raw);
                }
                xml.push_str("<w:instrText xml:space=\"preserve\">");
                xml.push_str(&escape_xml(text));
                xml.push_str("</w:instrText></w:r>");
                return xml;
            }
            None => {}
        }

        let has_rpr = run.bold
            || run.italic
            || run.underline.is_some()
            || run.strikethrough
            || run.double_strikethrough
            || run.font.is_some()
            || run.font_size.is_some()
            || run.font_size_cs.is_some()
            || run.color.is_some()
            || run.highlight.is_some()
            || run.vertical_alignment.is_some()
            || run.small_caps
            || run.all_caps;

        if let Some(ref raw) = run.raw_rpr {
            // Verbatim <w:rPr> subtree (captured at parse time) takes
            // precedence; typed emission below is the fallback for runs
            // created or edited in-code.
            xml.push_str(raw);
        } else if has_rpr {
            xml.push_str("<w:rPr>");
            if run.bold {
                xml.push_str("<w:b/>");
            }
            if run.italic {
                xml.push_str("<w:i/>");
            }
            if let Some(ul) = run.underline {
                let val = match ul {
                    UnderlineType::Single => "single",
                    UnderlineType::Double => "double",
                    UnderlineType::Thick => "thick",
                    UnderlineType::Dotted => "dotted",
                    UnderlineType::Dashed => "dashed",
                    UnderlineType::DashDot => "dashDot",
                    UnderlineType::Wave => "wave",
                    UnderlineType::None => "none",
                };
                xml.push_str(&format!("<w:u w:val=\"{}\"/>", val));
            }
            if run.strikethrough {
                xml.push_str("<w:strike/>");
            }
            if run.double_strikethrough {
                xml.push_str("<w:dstrike/>");
            }
            if let Some(ref font) = run.font {
                xml.push_str("<w:rFonts w:ascii=\"");
                xml.push_str(&escape_xml(font));
                xml.push_str("\" w:hAnsi=\"");
                xml.push_str(&escape_xml(font));
                xml.push_str("\"/>");
            }
            if let Some(size) = run.font_size {
                xml.push_str(&format!("<w:sz w:val=\"{}\"/>", size));
            }
            if let Some(size_cs) = run.font_size_cs {
                xml.push_str(&format!("<w:szCs w:val=\"{}\"/>", size_cs));
            }
            if let Some(ref color) = run.color {
                xml.push_str("<w:color w:val=\"");
                xml.push_str(color);
                xml.push_str("\"/>");
            }
            if let Some(ref highlight) = run.highlight {
                xml.push_str("<w:highlight w:val=\"");
                xml.push_str(highlight);
                xml.push_str("\"/>");
            }
            if let Some(va) = run.vertical_alignment {
                let val = match va {
                    VerticalAlignment::Baseline => "baseline",
                    VerticalAlignment::Superscript => "superscript",
                    VerticalAlignment::Subscript => "subscript",
                };
                xml.push_str(&format!("<w:vertAlign w:val=\"{}\"/>", val));
            }
            if run.small_caps {
                xml.push_str("<w:smallCaps/>");
            }
            if run.all_caps {
                xml.push_str("<w:caps/>");
            }
            xml.push_str("</w:rPr>");
        }

        if let Some(ref drawing) = run.drawing {
            // Verbatim <w:drawing> subtree (captured at parse time) — inline
            // graphics the typed model cannot represent survive a round trip.
            xml.push_str(drawing);
        }

        if let Some(ref pict) = run.pict {
            // P2-06: verbatim <w:pict> subtree (legacy VML/OLE graphics) —
            // re-emitted unchanged so the picture survives a round trip.
            xml.push_str(pict);
        }

        if let Some(ref alternate) = run.alternate_content {
            xml.push_str(alternate);
        }

        if let Some(ref math) = run.math {
            // P4-D02: verbatim OMML math subtree nested inside the run —
            // re-emitted unchanged so math survives a round trip. The
            // linear m:t extraction never re-emits here (it is already
            // inside the verbatim subtree).
            xml.push_str(&math.verbatim);
        }

        if let Some(rid) = &run.footnote_rid {
            xml.push_str(&format!(
                "<w:footnoteReference w:id=\"{}\"/>",
                escape_xml(rid)
            ));
        }

        if !run.text.is_empty() {
            // \u{c} is the in-model page-break marker; XML forbids the raw
            // control char, so re-emit it as the canonical <w:br w:type="page"/>
            // the parser maps back to \u{c} (mid-text breaks split the run).
            for (i, seg) in run.text.split('\u{c}').enumerate() {
                if i > 0 {
                    xml.push_str("<w:br w:type=\"page\"/>");
                }
                if !seg.is_empty() {
                    if deleted {
                        // P4-D01: text inside a w:del span is deleted
                        // content — re-emit as w:delText so strict OOXML
                        // consumers classify it correctly.
                        xml.push_str("<w:delText xml:space=\"preserve\">");
                        xml.push_str(&escape_xml(seg));
                        xml.push_str("</w:delText>");
                    } else {
                        xml.push_str("<w:t xml:space=\"preserve\">");
                        xml.push_str(&escape_xml(seg));
                        xml.push_str("</w:t>");
                    }
                }
            }
        }

        xml.push_str("</w:r>");
        xml
    }

    pub(crate) fn serialize_table(&self, table: &DocxTable) -> String {
        let mut xml = String::from("    <w:tbl>");

        // Verbatim <w:tblPr> captured at parse time wins over typed properties.
        if let Some(ref raw) = table.raw_tbl_pr {
            xml.push_str(raw);
        } else {
            self.serialize_typed_tbl_pr(&mut xml, table);
        }

        // The typed model has no grid representation; the verbatim capture is
        // the only source of <w:gridCol> column definitions.
        if let Some(ref raw) = table.raw_tbl_grid {
            xml.push_str(raw);
        }

        for row in &table.rows {
            xml.push_str(&self.serialize_table_row(row));
        }

        xml.push_str("</w:tbl>\n");
        xml
    }

    pub(crate) fn serialize_typed_tbl_pr(&self, xml: &mut String, table: &DocxTable) {
        // Table properties
        let has_props = table.properties.width.is_some()
            || table.properties.indent.is_some()
            || table.properties.alignment.is_some()
            || table.properties.borders.is_some();

        if has_props {
            xml.push_str("<w:tblPr>");
            if let Some(width) = table.properties.width {
                xml.push_str(&format!("<w:tblW w:w=\"{}\" w:type=\"dxa\"/>", width));
            }
            if let Some(indent) = table.properties.indent {
                xml.push_str(&format!("<w:tblInd w:w=\"{}\" w:type=\"dxa\"/>", indent));
            }
            if let Some(align) = table.properties.alignment {
                let val = match align {
                    TextAlignment::Left => "left",
                    TextAlignment::Center => "center",
                    TextAlignment::Right => "right",
                    TextAlignment::Both => "both",
                };
                xml.push_str(&format!("<w:jc w:val=\"{}\"/>", val));
            }
            if let Some(ref borders) = table.properties.borders {
                xml.push_str("<w:tblBorders>");
                if let Some(ref b) = borders.top {
                    xml.push_str(&self.serialize_border("top", b));
                }
                if let Some(ref b) = borders.left {
                    xml.push_str(&self.serialize_border("left", b));
                }
                if let Some(ref b) = borders.bottom {
                    xml.push_str(&self.serialize_border("bottom", b));
                }
                if let Some(ref b) = borders.right {
                    xml.push_str(&self.serialize_border("right", b));
                }
                if let Some(ref b) = borders.inside_h {
                    xml.push_str(&self.serialize_border("insideH", b));
                }
                if let Some(ref b) = borders.inside_v {
                    xml.push_str(&self.serialize_border("insideV", b));
                }
                xml.push_str("</w:tblBorders>");
            }
            xml.push_str("</w:tblPr>");
        }
    }

    pub(crate) fn serialize_table_row(&self, row: &DocxTableRow) -> String {
        let mut xml = String::from("      <w:tr>");
        if row.height.is_some() || row.is_header {
            xml.push_str("<w:trPr>");
            if let Some(height) = row.height {
                xml.push_str(&format!(
                    "<w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/>",
                    height
                ));
            }
            if row.is_header {
                xml.push_str("<w:tblHeader/>");
            }
            xml.push_str("</w:trPr>");
        }
        for cell in &row.cells {
            xml.push_str(&self.serialize_table_cell(cell));
        }
        xml.push_str("</w:tr>\n");
        xml
    }

    pub(crate) fn serialize_table_cell(&self, cell: &DocxTableCell) -> String {
        let mut xml = String::from("        <w:tc>");
        // Verbatim <w:tcPr> captured at parse time wins over typed properties.
        if let Some(ref raw) = cell.raw_tc_pr {
            xml.push_str(raw);
        } else {
            // Cell properties
            let has_props = cell.column_span != 1
                || cell.row_span != 1
                || cell.width.is_some()
                || cell.shading.is_some();
            if has_props {
                xml.push_str("<w:tcPr>");
                if cell.column_span != 1 {
                    xml.push_str(&format!("<w:gridSpan w:val=\"{}\"/>", cell.column_span));
                }
                if cell.row_span != 1 {
                    xml.push_str(&format!(
                        "<w:vMerge w:val=\"restart\" w:rowSpan=\"{}\"/>",
                        cell.row_span
                    ));
                }
                if let Some(width) = cell.width {
                    xml.push_str(&format!("<w:tcW w:w=\"{}\" w:type=\"dxa\"/>", width));
                }
                if let Some(ref shading) = cell.shading {
                    xml.push_str(&format!("<w:shd w:fill=\"{}\"/>", shading));
                }
                xml.push_str("</w:tcPr>");
            }
        }
        for para in &cell.paragraphs {
            xml.push_str(&self.serialize_paragraph(para));
        }
        xml.push_str("</w:tc>");
        xml
    }

    pub(crate) fn serialize_border(&self, name: &str, border: &DocxBorder) -> String {
        let mut xml = format!("<w:{} w:val=\"{}\"", name, border.style);
        if let Some(size) = border.size {
            xml.push_str(&format!(" w:sz=\"{}\"", size));
        }
        if let Some(ref color) = border.color {
            xml.push_str(&format!(" w:color=\"{}\"", color));
        }
        if let Some(space) = border.space {
            xml.push_str(&format!(" w:space=\"{}\"", space));
        }
        xml.push_str("/>");
        xml
    }
}

// --- X3-WIRE: the shape parts round-trip — insert.shape survives the docx round-trip ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DocxParagraph, DocxRun, DocxShape, DocxShapeFloat};
    use crate::parser::OoxmlParser;
    use std::io::{Cursor, Read, Write};
    use zip::write::SimpleFileOptions;

    /// Zip a minimal docx: fixed [Content_Types].xml + rels, plus the given document.xml.
    fn docx(document: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
        let mut add = |name: &str, xml: &str| {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        };
        add(
            "[Content_Types].xml",
            r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        );
        add(
            "_rels/.rels",
            r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
        );
        add("word/document.xml", document);
        zip.finish().unwrap();
        buf
    }

    fn document_xml(archive: &[u8]) -> String {
        let mut out = String::new();
        zip::ZipArchive::new(Cursor::new(archive))
            .unwrap()
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        out
    }

    /// X3-WIRE (the X2-MEASURE defer-x3 register's insert.shape): a shape the SESSION drew —
    /// `ops/shapes.rs insert_shape` leaves kind + geometry + anchored position + fill, NO
    /// verbatim subtree — must survive a save/reopen with the same model fields. The
    /// serializer's `shape_drawing_xml` writes the `wp:anchor`/`wps:wsp` run into the body;
    /// the parser's `parse_block_shape` reads it back into the SAME `DocxShape`.
    #[test]
    fn test_shape_parts_roundtrip_session_shapes_survive_save_and_reopen() {
        let minimal = docx(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Shapes</w:t></w:r></w:p></w:body>
</w:document>"#,
        );
        let parsed = OoxmlParser::new()
            .parse(&minimal)
            .expect("parse should succeed");
        let mut parsed = parsed;
        // Two shapes as the session leaves them: (1) the Draw panel's insert — a rect
        // 120x80 px ×9525 EMU, fill 2E74B5, no line, anchored left/0/300000, wrap square,
        // selected (view state), no verbatim; (2) a text box IS a shape with text — a line
        // colour and one paragraph ride the model too.
        let body = parsed.docx_body.as_mut().expect("a body");
        body.shapes = vec![
            DocxShape {
                shape_type: "rect".into(),
                width_emu: 120 * 9525,
                height_emu: 80 * 9525,
                float: Some(DocxShapeFloat {
                    align: "left".into(),
                    offset_x: 0,
                    offset_y: 300_000,
                }),
                fill: Some("2E74B5".into()),
                wrap_mode: "square".into(),
                selected: true,
                ..Default::default()
            },
            DocxShape {
                shape_type: "roundRect".into(),
                width_emu: 200 * 9525,
                height_emu: 100 * 9525,
                float: Some(DocxShapeFloat {
                    align: "left".into(),
                    offset_x: 0,
                    offset_y: 1_362_000,
                }),
                fill: Some("C0504D".into()),
                line: Some("1F4E79".into()),
                wrap_mode: "square".into(),
                text: vec![DocxParagraph {
                    runs: vec![DocxRun {
                        text: "Box text".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        let saved = OoxmlSerializer
            .serialize(&parsed)
            .expect("serialize should succeed");
        let xml = document_xml(&saved);
        assert!(
            xml.contains("<wps:wsp>")
                && xml.contains(r#"<a:prstGeom prst="rect""#)
                && xml.contains(r#"<a:prstGeom prst="roundRect""#),
            "the session shapes are not in the saved document.xml: {xml}"
        );
        assert!(
            roxmltree::Document::parse(&xml).is_ok(),
            "saved document.xml is not well-formed XML: {xml}"
        );

        // The reload: parse the saved package back — the shape fields are EQUAL.
        let reloaded = OoxmlParser::new()
            .parse(&saved)
            .expect("re-parse should succeed");
        let shapes = &reloaded.docx_body.as_ref().expect("a body").shapes;
        assert_eq!(shapes.len(), 2, "the tree lost a shape on the round trip");
        let (inserted, textbox) = (&shapes[0], &shapes[1]);
        // kind + geometry + anchored position + fill + wrap — the insert's model truth.
        assert_eq!(inserted.shape_type, "rect");
        assert_eq!(inserted.width_emu, 120 * 9525);
        assert_eq!(inserted.height_emu, 80 * 9525);
        let float = inserted.float.as_ref().expect("a float");
        assert_eq!(
            (float.align.as_str(), float.offset_x, float.offset_y),
            ("left", 0, 300_000)
        );
        assert_eq!(inserted.fill.as_deref(), Some("2E74B5"));
        assert_eq!(inserted.line, None, "the plain rect grows no line colour");
        assert_eq!(inserted.wrap_mode, "square");
        // The stretch fields the model holds (a text box IS a shape with text).
        assert_eq!(textbox.shape_type, "roundRect");
        assert_eq!(textbox.width_emu, 200 * 9525);
        assert_eq!(textbox.height_emu, 100 * 9525);
        assert_eq!(textbox.fill.as_deref(), Some("C0504D"));
        assert_eq!(textbox.line.as_deref(), Some("1F4E79"));
        assert_eq!(textbox.text.len(), 1, "the text box's paragraph dropped");
        assert_eq!(
            textbox.text[0]
                .runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>(),
            vec!["Box text"]
        );
        // The selection is view state (no OOXML markup carries it; Word reopens nothing
        // selected) — a reload opens unselected, never silently.
        assert!(
            !shapes.iter().any(|s| s.selected),
            "a reload opens selected"
        );
    }
}

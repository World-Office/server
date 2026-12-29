//! `word/document.xml` - body, paragraphs, runs, tables, and the DrawingML
//! block drawings (image/media references).

use std::collections::HashMap;
use std::io::Cursor;

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Result};

use crate::model::*;
use crate::parser::OoxmlParser;

/// A chart's drawing in `document.xml` (X-CHART3-WIRE): the `c:chart/@r:id` of its graphic
/// frame and what the `wp:anchor` / `wp:inline` carries — the extent, the wrap mode and the
/// float position. The chart part the id resolves to is read separately (`parse_word_chart`);
/// `parse_docx_body` joins the two into `DocxBody::charts`, in document order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ChartDrawing {
    /// The `c:chart/@r:id` — the relationship to `word/charts/chartN.xml`.
    pub rid: String,
    /// `wp:extent` `cx` / `cy`, in EMU.
    pub width_emu: u32,
    pub height_emu: u32,
    /// The wrap token the carrier uses: "square" / "top-and-bottom" / "none" for an anchored
    /// chart, "inline" for an inline one.
    pub wrap_mode: String,
    /// The anchor's position (a floated chart); `None` for an inline chart.
    pub float: Option<DocxImageFloat>,
}

/// While inside a complex field's result (after `separate`), plain runs feed
/// the field's cached result text; the instruction accumulates from the
/// `w:instrText` chunks between `begin` and `separate`.
// pub(crate), not private: it appears in the pub(crate) revision_span signature
// (open_fields: &mut Vec<OpenField>), and CI runs clippy -D warnings
// (private_interfaces) — a private type in a crate-visible signature fails the build.
pub(crate) struct OpenField {
    instruction: String,
    has_separate: bool,
    cached_result: String,
    dirty: bool,
    locked: bool,
}

/// Fields engine: feed one parsed run's `fldChar` / `instrText` marker into the open-field
/// stack and accumulate the cached result text from the plain runs between `separate` and
/// `end` — for EVERY run of the paragraph in document order, the direct children and the
/// runs inside a `w:hyperlink` alike (a stack fed by the direct children only would read a
/// hyperlinked field result back empty, and would mis-nest the next field).
fn feed_field_stack(run: &DocxRun, open_fields: &mut Vec<OpenField>, fields: &mut Vec<DocxField>) {
    match &run.field {
        Some(FieldMarker::Begin { dirty, locked }) => {
            open_fields.push(OpenField {
                instruction: String::new(),
                has_separate: false,
                cached_result: String::new(),
                dirty: *dirty,
                locked: *locked,
            });
        }
        Some(FieldMarker::Instruction(text)) => {
            if let Some(open) = open_fields.last_mut() {
                open.instruction.push_str(text);
            }
        }
        Some(FieldMarker::Separate) => {
            if let Some(open) = open_fields.last_mut() {
                open.has_separate = true;
            }
        }
        Some(FieldMarker::End) => {
            if let Some(open) = open_fields.pop() {
                // A nested field's visible result also belongs
                // to the enclosing field's cached result (e.g.
                // PAGEREF page numbers inside a TOC result).
                if open.has_separate {
                    if let Some(parent) = open_fields.last_mut() {
                        if parent.has_separate {
                            parent.cached_result.push_str(&open.cached_result);
                        }
                    }
                }
                fields.push(DocxField {
                    kind: FieldKind::from_instruction(&open.instruction),
                    instruction: open.instruction,
                    cached_result: if open.has_separate && !open.cached_result.is_empty() {
                        Some(open.cached_result)
                    } else {
                        None
                    },
                    dirty: open.dirty,
                    locked: open.locked,
                    complex: true,
                });
            }
        }
        None => {
            if let Some(open) = open_fields.last_mut() {
                if open.has_separate {
                    open.cached_result.push_str(&run.text);
                }
            }
        }
    }
}

/// A paragraph with no content of its own (X-CHART3-WIRE): no runs, no fields, no section
/// break — one a chart drawing alone occupied. Its `w:pPr`, if any, went with the chart's
/// own paragraph, which the serializer re-creates from the model.
fn paragraph_is_empty(para: &DocxParagraph) -> bool {
    para.runs.is_empty()
        && para.fields.is_empty()
        && para.raw_flds.is_empty()
        && para.section_properties.is_none()
}

impl OoxmlParser {
    pub fn parse_docx_body(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Option<DocxBody>> {
        if archive.by_name("word/document.xml").is_err() {
            return Ok(None);
        }
        let xml = self.read_zip_entry(archive, "word/document.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid document.xml: {}", e),
        })?;

        // Find w:body
        let body_node = doc
            .descendants()
            .find(|n| n.has_tag_name("body") && n.tag_name().namespace() == Some(Self::W_NS));

        // X-CHART3-WIRE: the chart drawings the body walk meets (document order) — resolved
        // to their chart parts below, once the relationships are read.
        let mut chart_drawings: Vec<ChartDrawing> = Vec::new();
        let mut body = match body_node {
            Some(node) => self.parse_body_node(&node, &xml, &mut chart_drawings),
            None => DocxBody::new(),
        };

        // Page furniture: resolve the first headerReference/footerReference
        // through word/_rels/document.xml.rels and parse those parts' blocks
        // into the body's header/footer fields.
        if let Ok(rels_xml) = self.read_zip_entry(archive, "word/_rels/document.xml.rels") {
            if let Ok(rels) = self.parse_relationships(&rels_xml) {
                for rel in &rels {
                    let is_hf =
                        rel.rel_type.ends_with("/header") || rel.rel_type.ends_with("/footer");
                    if !is_hf {
                        continue;
                    }
                    let target = rel.target.trim_start_matches('/');
                    let part = if target.starts_with("word/") {
                        target.to_string()
                    } else {
                        format!("word/{}", target)
                    };
                    let Ok(part_xml) = self.read_zip_entry(archive, &part) else {
                        continue;
                    };
                    if let Ok(hf_doc) = XmlDoc::parse(&part_xml) {
                        if let Some(hf_node) = hf_doc
                            .descendants()
                            .find(|n| n.has_tag_name("hdr") || n.has_tag_name("ftr"))
                        {
                            let blocks = self.parse_block_children(&hf_node, &part_xml);
                            if !blocks.is_empty() {
                                let hf = HeaderFooter {
                                    blocks,
                                    style_id: None,
                                };
                                if rel.rel_type.ends_with("/header") && body.header.is_none() {
                                    body.header = Some(hf);
                                } else if rel.rel_type.ends_with("/footer") && body.footer.is_none()
                                {
                                    body.footer = Some(hf);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Embedded media + image relationships: converters resolve run
        // image_rid -> data-URI <img> through these instead of dropping the image.
        let media_names: Vec<String> = archive
            .file_names()
            .flatten()
            .filter(|n| n.starts_with("word/media/"))
            .map(|n| n.into_owned())
            .collect();
        for name in media_names {
            if let Ok(bytes) = self.read_zip_entry_bytes(archive, &name) {
                body.media.push(MediaPart { name, bytes });
            }
        }
        // Verbatim footnotes part so the footnote modal's data plane survives.
        if archive.by_name("word/footnotes.xml").is_ok() {
            if let Ok(raw) = self.read_zip_entry(archive, "word/footnotes.xml") {
                body.footnotes_raw = Some(raw);
            }
        }
        // Typed numbering part (P2-05): every abstractNum + num of a foreign
        // numbering.xml is captured so the serializer can re-emit it.
        body.numbering = self.parse_numbering(archive);
        // X-CHART3-WIRE: the chart parts. Each chart drawing's relationship resolves to its
        // `word/charts/chartN.xml`, the part is read into the carrier, and the drawing's
        // extent / wrap / float land on it — `DocxBody::charts`, in document order. A drawing
        // whose relationship or part the package lacks is skipped (never a guess). The parts
        // read here leave the unmanaged bag below: the serializer writes them from the model.
        let mut chart_rels: HashMap<String, String> = HashMap::new();
        if let Ok(rels_xml) = self.read_zip_entry(archive, "word/_rels/document.xml.rels") {
            if let Ok(rels) = self.parse_relationships(&rels_xml) {
                for rel in &rels {
                    if rel.rel_type.ends_with("/chart") {
                        let target = rel.target.trim_start_matches('/');
                        let part = if target.starts_with("word/") {
                            target.to_string()
                        } else {
                            format!("word/{target}")
                        };
                        chart_rels.insert(rel.id.clone(), part);
                    }
                }
                body.image_rels.extend(
                    rels.iter()
                        .filter(|r| r.rel_type.ends_with("/image"))
                        .cloned(),
                );
                body.hyperlink_rels.extend(
                    rels.into_iter()
                        .filter(|r| r.rel_type.ends_with("/hyperlink")),
                );
            }
        }
        let mut modeled_chart_parts: Vec<String> = Vec::new();
        for drawing in &chart_drawings {
            let Some(part) = chart_rels.get(&drawing.rid) else {
                continue;
            };
            let Ok(chart_xml) = self.read_zip_entry(archive, part) else {
                continue;
            };
            let Ok(mut chart) = self.parse_word_chart(&chart_xml) else {
                continue;
            };
            chart.width_emu = drawing.width_emu;
            chart.height_emu = drawing.height_emu;
            chart.wrap_mode = drawing.wrap_mode.clone();
            chart.float = drawing.float.clone();
            if !modeled_chart_parts.contains(part) {
                modeled_chart_parts.push(part.clone());
            }
            body.charts.push(chart);
        }

        // Parse comments from word/comments.xml and word/commentsExtended.xml
        body.comments = self.parse_comments(archive)?;
        body.comment_anchors = self.parse_comment_anchors(&xml)?;

        // P2-06: unmanaged-parts bag — every part the serializer does not
        // re-emit (word/settings.xml, word/endnotes.xml, customXml/*,
        // diagrams, themes, docProps/app.xml, ...) is captured
        // byte-for-byte so foreign content survives the round trip.
        self.capture_unmanaged_parts(archive, &mut body, &modeled_chart_parts)?;

        // P2-06: typed bookmark catalogue (all w:bookmarkStart markers, in
        // document order: body, header, footer) for anchor resolution.
        body.bookmarks = self.collect_bookmarks(&body);

        Ok(Some(body))
    }

    /// P2-06: every bookmarkStart marker run in the document (body blocks
    /// first, then the header and footer) becomes a catalogue entry — the
    /// names are what `w:hyperlink w:anchor` resolves against.
    pub(crate) fn collect_bookmarks(&self, body: &DocxBody) -> Vec<DocxBookmark> {
        let mut out = Vec::new();
        let from_blocks = |blocks: &Vec<DocxBlock>, out: &mut Vec<DocxBookmark>| {
            for block in blocks {
                match block {
                    DocxBlock::Paragraph(p) => {
                        for run in &p.runs {
                            if let Some(BookmarkMarker::Start(b)) = &run.bookmark {
                                out.push(b.clone());
                            }
                        }
                    }
                    DocxBlock::Table(t) => {
                        for row in &t.rows {
                            for cell in &row.cells {
                                for p in &cell.paragraphs {
                                    for run in &p.runs {
                                        if let Some(BookmarkMarker::Start(b)) = &run.bookmark {
                                            out.push(b.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    DocxBlock::Image(_) => {}
                }
            }
        };
        from_blocks(&body.blocks, &mut out);
        if let Some(hf) = &body.header {
            from_blocks(&hf.blocks, &mut out);
        }
        if let Some(hf) = &body.footer {
            from_blocks(&hf.blocks, &mut out);
        }
        out
    }

    pub(crate) fn parse_body_node(
        &self,
        body: &roxmltree::Node,
        xml: &str,
        charts: &mut Vec<ChartDrawing>,
    ) -> DocxBody {
        // A body's w:sectPr is captured verbatim (page geometry survives a
        // parse-serialize cycle); block children are shared with headers/footers.
        let raw_sect_pr = body
            .children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().name() == "sectPr"
                    && c.tag_name().namespace() == Some(Self::W_NS)
            })
            .map(|c| xml[c.range()].to_string());
        // P2-06: body-level walk records w:sdt block wrappers (range +
        // verbatim sdtPr) that the flat block list alone cannot express.
        let mut blocks: Vec<DocxBlock> = Vec::new();
        let mut shapes: Vec<DocxShape> = Vec::new();
        let mut sdt_wraps: Vec<DocxSdtWrap> = Vec::new();
        self.parse_body_children(body, xml, &mut blocks, &mut shapes, &mut sdt_wraps, charts);
        DocxBody {
            footnotes_raw: None,
            blocks,
            raw_sect_pr,
            header: None,
            footer: None,
            comments: Vec::new(),
            comment_anchors: Vec::new(),
            media: Vec::new(),
            image_rels: Vec::new(),
            hyperlink_rels: Vec::new(),
            numbering: None,
            bookmarks: Vec::new(),
            sdt_wraps,
            unmanaged_parts: Vec::new(),
            settings: None,
            shapes,
            // The `c:chart` parse leg (X-CHART3-WIRE): the chart drawings of the walk, joined to
            // their `word/charts/chartN.xml` parts by `parse_docx_body` — the list is filled
            // there, once the relationships are read.
            charts: Vec::new(),
        }
    }

    /// P2-06: body-level block walk. Same shape as `parse_block_children`
    /// (which serves headers/footers) but additionally records every
    /// `w:sdt` content control that wraps blocks as a
    /// [`DocxSdtWrap`] {start, end, verbatim sdtPr} so the serializer can
    /// re-apply the wrapper around the right block range.
    pub(crate) fn parse_body_children(
        &self,
        node: &roxmltree::Node,
        xml: &str,
        blocks: &mut Vec<DocxBlock>,
        shapes: &mut Vec<DocxShape>,
        sdt_wraps: &mut Vec<DocxSdtWrap>,
        charts: &mut Vec<ChartDrawing>,
    ) {
        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            match (child.tag_name().namespace(), child.tag_name().name()) {
                (Some(Self::W_NS), "p") => {
                    // A chart's drawing is modeled (X-CHART3-WIRE), not kept verbatim: a
                    // paragraph that held nothing else leaves no empty paragraph behind — the
                    // serializer re-creates the chart's paragraph from the model.
                    let before = charts.len();
                    let para = self.parse_paragraph_with_charts(&child, xml, charts);
                    if charts.len() == before || !paragraph_is_empty(&para) {
                        blocks.push(DocxBlock::Paragraph(para));
                    }
                }
                (Some(Self::W_NS), "tbl") => {
                    if let Some(table) = self.parse_table(&child, xml, Some(charts)) {
                        blocks.push(DocxBlock::Table(table));
                    }
                }
                (Some(Self::W_NS), "drawing") => {
                    // A drawing is either a WORD shape (a wp:anchor carrying wps:wsp — the
                    // shape tree) or a picture (a floated/inline image stays a block).
                    if let Some(shape) = self.parse_block_shape(&child, xml) {
                        shapes.push(shape);
                    } else if let Some(image) = self.parse_block_drawing(&child, xml) {
                        blocks.push(DocxBlock::Image(image));
                    }
                }
                (Some(Self::W_NS), "sdt") => {
                    let pr = Self::sdt_pr_verbatim(&child, xml);
                    let start = blocks.len();
                    if let Some(content) = child.children().find(|c| {
                        c.is_element()
                            && c.tag_name().name() == "sdtContent"
                            && c.tag_name().namespace() == Some(Self::W_NS)
                    }) {
                        self.parse_body_children(&content, xml, blocks, shapes, sdt_wraps, charts);
                    }
                    // A sdt wrapping no blocks carries no content — nothing
                    // to re-emit (an empty wrapper would be malformed).
                    if blocks.len() > start {
                        sdt_wraps.push(DocxSdtWrap {
                            start,
                            end: blocks.len() - 1,
                            pr,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// Parse the block-level children (w:p / w:tbl / w:sdt) of a body,
    /// header, or footer element. Other children are ignored.
    pub(crate) fn parse_block_children(&self, node: &roxmltree::Node, xml: &str) -> Vec<DocxBlock> {
        let mut blocks = Vec::new();

        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            let local_name = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local_name) {
                (Some(Self::W_NS), "p") => {
                    blocks.push(DocxBlock::Paragraph(self.parse_paragraph(&child, xml)));
                }
                (Some(Self::W_NS), "tbl") => {
                    // Header/footer tables: their chart drawings stay verbatim (None — the
                    // parts live in the unmanaged bag, the header is re-emitted unchanged).
                    if let Some(table) = self.parse_table(&child, xml, None) {
                        blocks.push(DocxBlock::Table(table));
                    }
                }
                (Some(Self::W_NS), "sdt") => {
                    // Structured document tag — try to parse its content
                    for inner in child.descendants() {
                        if inner.has_tag_name("p")
                            && inner.tag_name().namespace() == Some(Self::W_NS)
                        {
                            blocks.push(DocxBlock::Paragraph(self.parse_paragraph(&inner, xml)));
                        }
                    }
                }
                _ => {}
            }
        }

        blocks
    }

    /// A paragraph whose chart drawings are modeled (X-CHART3-WIRE): every `w:drawing`
    /// carrying a `c:chart` becomes a [`ChartDrawing`] on `charts` (in document order) and its
    /// verbatim subtree is lifted off the run — the serializer re-creates the chart's
    /// drawing from the model, so a verbatim copy would duplicate the chart. A run left
    /// empty by the lift is dropped. Header/footer paragraphs never take this path: their
    /// chart drawings stay verbatim (re-emitted unchanged, their parts kept in the bag).
    pub(crate) fn parse_paragraph_with_charts(
        &self,
        p_node: &roxmltree::Node,
        xml: &str,
        charts: &mut Vec<ChartDrawing>,
    ) -> DocxParagraph {
        let mut lifted: Vec<String> = Vec::new();
        for drawing in p_node
            .descendants()
            .filter(|n| n.is_element() && n.has_tag_name("drawing"))
        {
            if let Some(chart) = self.parse_chart_drawing(&drawing) {
                let r = drawing.range();
                lifted.push(xml[r.start..r.end].to_string());
                charts.push(chart);
            }
        }
        let mut para = self.parse_paragraph(p_node, xml);
        if !lifted.is_empty() {
            para.runs.retain_mut(|run| {
                if run
                    .drawing
                    .as_ref()
                    .is_some_and(|d| lifted.iter().any(|l| l == d))
                {
                    // The run WAS the chart's anchor: the serializer re-creates the chart's
                    // paragraph from the model, so the run goes WHOLE — a leftover rPr would
                    // keep it alive as a husk (an empty paragraph the document never had),
                    // and the re-created chart paragraph lands at the body's end one block
                    // late (the sample.docx round-trip: 9 paragraphs → 10).
                    *run = DocxRun::default();
                }
                *run != DocxRun::default()
            });
        }
        para
    }

    /// The chart frame of a `w:drawing` — `None` when the drawing carries no `c:chart` (a
    /// picture, a shape, …): its `c:chart/@r:id`, its `wp:extent`, and the `wp:anchor`'s
    /// wrap mode and position (an `wp:inline` charts as "inline", no float). The position
    /// reads like a floated picture's (`parse_block_drawing`), the align tokens kept whole
    /// (left / right / center / inside / outside) as the layout's `chart_rect` reads them.
    pub(crate) fn parse_chart_drawing(&self, drawing: &roxmltree::Node) -> Option<ChartDrawing> {
        let chart = drawing.descendants().find(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(Self::C_NS)
                && n.tag_name().name() == "chart"
        })?;
        let rid = chart
            .attribute((Self::R_NS, "id"))
            .or_else(|| chart.attribute("id"))
            .unwrap_or_default()
            .to_string();
        let mut out = ChartDrawing {
            rid,
            ..Default::default()
        };
        if let Some(extent) = drawing
            .descendants()
            .find(|n| n.is_element() && n.has_tag_name("extent"))
        {
            out.width_emu = extent
                .attribute("cx")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            out.height_emu = extent
                .attribute("cy")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
        let container = drawing.descendants().find(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(Self::WP_NS)
                && matches!(n.tag_name().name(), "anchor" | "inline")
        });
        match container {
            Some(anchor) if anchor.tag_name().name() == "inline" => {
                out.wrap_mode = "inline".to_string();
            }
            Some(anchor) => {
                // The wrap mode: the carrier's tokens (the renderer's `ChartWrapping`).
                out.wrap_mode = anchor
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name().starts_with("wrap"))
                    .map(|w| match w.tag_name().name() {
                        "wrapNone" => "none".to_string(),
                        "wrapTopAndBottom" => "top-and-bottom".to_string(),
                        // Word's Tight / Through are the square wrap to the float layout.
                        _ => "square".to_string(),
                    })
                    .unwrap_or_else(|| "square".to_string());
                // A position offset anchors at the left edge (the layout's `chart_rect` reads
                // an unrecognized align as left + offset); `wp:align` overrides it.
                let at_left = DocxImageFloat {
                    align: "left".to_string(),
                    ..Default::default()
                };
                let mut float = at_left.clone();
                let offset = |pos: &roxmltree::Node| -> Option<u32> {
                    pos.children()
                        .find(|c| c.has_tag_name("posOffset"))
                        .and_then(|c| c.text())
                        .and_then(|t| t.trim().parse().ok())
                };
                if let Some(pos_h) = anchor.children().find(|c| c.has_tag_name("positionH")) {
                    if let Some(align) = pos_h.children().find(|c| c.has_tag_name("align")) {
                        if let Some(text) = align.text() {
                            if ["left", "right", "center", "inside", "outside"]
                                .contains(&text.trim())
                            {
                                float.align = text.trim().to_string();
                            }
                        }
                    }
                    float.offset_x = offset(&pos_h).unwrap_or(0);
                }
                if let Some(pos_v) = anchor.children().find(|c| c.has_tag_name("positionV")) {
                    float.offset_y = offset(&pos_v).unwrap_or(0);
                }
                // The carrier's `None` IS "at the left margin, no offset" — a chart anchored
                // there reads as `None`, the session's own shape for a floated chart.
                out.float = (float != at_left).then_some(float);
            }
            None => return None,
        }
        Some(out)
    }

    pub(crate) fn parse_paragraph(&self, p_node: &roxmltree::Node, xml: &str) -> DocxParagraph {
        let mut style_id = None;
        let mut properties = DocxParagraphProperties::default();
        let mut runs = Vec::new();
        let mut raw_ppr = None;
        let mut raw_flds = Vec::new();
        let mut fields = Vec::new();
        // Fields engine: stack of currently-open complex fields so nested
        // fields (e.g. PAGEREF inside a TOC) normalize independently.
        let mut open_fields: Vec<OpenField> = Vec::new();

        for child in p_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local) {
                (Some(Self::W_NS), "pPr") => {
                    // Capture the whole <w:pPr> subtree verbatim so unknown
                    // properties (e.g. numPr) survive a parse-serialize cycle.
                    let r = child.range();
                    raw_ppr = Some(xml[r.start..r.end].to_string());
                    // pStyle is a child element with val attribute, not an attribute on pPr
                    if let Some(pstyle) = child
                        .children()
                        .find(|n| n.is_element() && n.tag_name().name() == "pStyle")
                    {
                        style_id = self.attr_ns(pstyle, "val").map(|s| s.to_string());
                    }
                    properties = self.parse_paragraph_properties(&child);
                }
                (Some(Self::W_NS), "r") => {
                    let run = self.parse_run(&child, xml);
                    feed_field_stack(&run, &mut open_fields, &mut fields);
                    runs.push(run);
                }
                (Some(Self::W_NS), "bookmarkStart") => {
                    // P2-06: bookmark ranges become empty marker runs so
                    // run order (and thus bookmark position) round-trips.
                    let id = self.attr_ns(child, "id").unwrap_or("").to_string();
                    let name = self.attr_ns(child, "name").map(|s| s.to_string());
                    runs.push(DocxRun {
                        bookmark: Some(BookmarkMarker::Start(DocxBookmark { id, name })),
                        ..DocxRun::default()
                    });
                }
                (Some(Self::W_NS), "bookmarkEnd") => {
                    let id = self.attr_ns(child, "id").unwrap_or("").to_string();
                    runs.push(DocxRun {
                        bookmark: Some(BookmarkMarker::End(id)),
                        ..DocxRun::default()
                    });
                }
                (Some(Self::W_NS), "commentRangeStart")
                | (Some(Self::W_NS), "commentRangeEnd")
                | (Some(Self::W_NS), "commentReference") => {
                    // F-102: comment anchor markers become empty marker runs
                    // so run order (and thus anchor position) round-trips.
                    let id = child
                        .attributes()
                        .find(|a| a.name() == "id")
                        .map(|a| a.value().to_string())
                        .unwrap_or_default();
                    let anchor = match local {
                        "commentRangeStart" => CommentAnchor::Start(id),
                        "commentRangeEnd" => CommentAnchor::End(id),
                        _ => CommentAnchor::Reference(id),
                    };
                    runs.push(DocxRun {
                        comment_anchor: Some(anchor),
                        ..DocxRun::default()
                    });
                }
                (Some(Self::W_NS), "fldSimple") => {
                    // Verbatim field subtree (PAGE, NUMPAGES, ...) so the
                    // typed model's blind spot survives a round trip.
                    let r = child.range();
                    raw_flds.push(xml[r.start..r.end].to_string());
                    // Fields engine: also normalize the fldSimple into a
                    // typed DocxField (instruction @w:instr + the cached
                    // result of its inner runs) for converters.
                    let instruction = child
                        .attribute((Self::W_NS, "instr"))
                        .or_else(|| child.attribute("instr"))
                        .unwrap_or("")
                        .to_string();
                    let cached_result: String = child
                        .descendants()
                        .filter(|n| n.is_element() && n.tag_name().name() == "t")
                        .filter_map(|n| n.text())
                        .collect();
                    fields.push(DocxField {
                        kind: FieldKind::from_instruction(&instruction),
                        cached_result: if cached_result.is_empty() {
                            None
                        } else {
                            Some(cached_result)
                        },
                        dirty: child.attribute((Self::W_NS, "dirty")) == Some("true")
                            || child.attribute("dirty") == Some("true"),
                        locked: child.attribute((Self::W_NS, "fldLock")) == Some("true")
                            || child.attribute("fldLock") == Some("true"),
                        complex: false,
                        instruction,
                    });
                }
                (Some(Self::W_NS), "hyperlink") => {
                    // Hyperlinks contain runs. Capture @r:id so the link
                    // survives a round trip (serializer re-groups runs).
                    let rid = child.attribute((Self::R_NS, "id")).map(|s| s.to_string());
                    // P2-06: internal links carry w:anchor (a bookmark
                    // name) instead of r:id — no relationship involved.
                    let anchor = self.attr_ns(child, "anchor").map(|s| s.to_string());
                    // The ScreenTip (`w:tooltip`) rides the wrapper too —
                    // every inner run carries it so the serializer can
                    // re-emit it on the regrouped `<w:hyperlink>`.
                    let tooltip = child
                        .attribute((Self::W_NS, "tooltip"))
                        .map(|s| s.to_string());
                    for r in child.children() {
                        if r.is_element()
                            && r.tag_name().name() == "r"
                            && r.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let mut run = self.parse_run(&r, xml);
                            run.hyperlink_rid = rid.clone();
                            if rid.is_none() {
                                run.hyperlink_anchor = anchor.clone();
                            }
                            run.hyperlink_tooltip = tooltip.clone();
                            // The fields engine sees the hyperlink's runs too (X-BACKCLOSE-WIRE,
                            // the update-table rows): a TOC's cached result is hyperlink rows,
                            // and a stack fed by the paragraph's direct children alone read
                            // every hyperlinked result back as `cached_result: None`.
                            feed_field_stack(&run, &mut open_fields, &mut fields);
                            runs.push(run);
                        }
                    }
                }
                (Some(Self::W_NS), "ins")
                | (Some(Self::W_NS), "del")
                | (Some(Self::W_NS), "moveFrom")
                | (Some(Self::W_NS), "moveTo") => {
                    // P4-D01: tracked-change spans become marker runs so
                    // run order (and thus revision position) round-trips.
                    self.revision_span(&child, xml, &mut runs, &mut open_fields, &mut fields);
                }
                (Some(Self::W_NS), "sdt") => {
                    // P2-06: inline content control — marker runs keep the
                    // verbatim w:sdtPr metadata (alias/tag/id/placeholder)
                    // and the run order inside w:sdtContent.
                    self.inline_sdt(&child, xml, &mut runs, &mut open_fields, &mut fields);
                }
                (Some(Self::M_NS), "oMath") | (Some(Self::M_NS), "oMathPara") => {
                    // P4-D02: OMML math — a paragraph-level `m:oMath`
                    // (inline) or `m:oMathPara` wrapper (display) becomes a
                    // marker run carrying the verbatim subtree; the linear
                    // `m:t` text rides the run so converters render it.
                    if let Some(math) = self.parse_math(&child, xml) {
                        let linear = math.linear_text.clone();
                        runs.push(DocxRun {
                            math: Some(math),
                            text: linear,
                            ..DocxRun::default()
                        });
                    }
                }
                _ => {}
            }
        }

        DocxParagraph {
            style_id,
            properties,
            runs,
            section_properties: None,
            raw_ppr,
            raw_flds,
            fields,
        }
    }

    /// P4-D02: OMML math (`m:oMath`, optionally wrapped in `m:oMathPara`) —
    /// the typed model has no math equivalent, so capture the subtree
    /// verbatim (the serializer re-emits it unchanged) and extract the
    /// linear `m:t` text as the converters' plain-text fallback.
    pub(crate) fn parse_math(&self, node: &roxmltree::Node, xml: &str) -> Option<DocxMath> {
        let display = node.tag_name().name() == "oMathPara";
        // Byte-exact capture: the whole wrapper for display math (so
        // m:oMathParaPr survives), just the m:oMath for inline math.
        let r = node.range();
        let verbatim = xml.get(r.start..r.end)?.to_string();
        // Linear text: every m:t chunk in document order.
        let linear_text: String = node
            .descendants()
            .filter(|n| {
                n.is_element()
                    && n.tag_name().namespace() == Some(Self::M_NS)
                    && n.tag_name().name() == "t"
            })
            .filter_map(|n| n.text())
            .collect();
        Some(DocxMath {
            verbatim,
            linear_text,
            display,
        })
    }

    /// P4-D01: a tracked-change span (`w:ins` / `w:del` / `w:moveFrom` /
    /// `w:moveTo`) — emit an open marker run carrying the author/date/id
    /// metadata, inline the direct content (runs, nested spans, hyperlinks),
    /// then a close marker.
    pub(crate) fn revision_span(
        &self,
        span: &roxmltree::Node,
        xml: &str,
        runs: &mut Vec<DocxRun>,
        open_fields: &mut Vec<OpenField>,
        fields: &mut Vec<DocxField>,
    ) {
        let kind = RevisionKind::from_local_name(span.tag_name().name())
            .unwrap_or(RevisionKind::Insertion);
        let revision = DocxRevision {
            kind,
            id: self.attr_ns(*span, "id").map(|s| s.to_string()),
            author: self.attr_ns(*span, "author").map(|s| s.to_string()),
            date: self.attr_ns(*span, "date").map(|s| s.to_string()),
        };
        runs.push(DocxRun {
            revision: Some(RevisionMarker::Start(revision)),
            ..DocxRun::default()
        });
        for c in span.children() {
            if !c.is_element() {
                continue;
            }
            match (c.tag_name().namespace(), c.tag_name().name()) {
                (Some(Self::W_NS), "r") => runs.push(self.parse_run(&c, xml)),
                (Some(Self::W_NS), "ins")
                | (Some(Self::W_NS), "del")
                | (Some(Self::W_NS), "moveFrom")
                | (Some(Self::W_NS), "moveTo") => {
                    self.revision_span(&c, xml, runs, open_fields, fields)
                }
                (Some(Self::W_NS), "hyperlink") => {
                    let rid = c.attribute((Self::R_NS, "id")).map(|s| s.to_string());
                    let anchor = self.attr_ns(c, "anchor").map(|s| s.to_string());
                    let tooltip = c.attribute((Self::W_NS, "tooltip")).map(|s| s.to_string());
                    for r in c.children() {
                        if r.is_element()
                            && r.tag_name().name() == "r"
                            && r.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let mut run = self.parse_run(&r, xml);
                            run.hyperlink_rid = rid.clone();
                            if rid.is_none() {
                                run.hyperlink_anchor = anchor.clone();
                            }
                            run.hyperlink_tooltip = tooltip.clone();
                            // The fields engine sees the hyperlink's runs too (X-BACKCLOSE-WIRE,
                            // the update-table rows): a TOC's cached result is hyperlink rows,
                            // and a stack fed by the paragraph's direct children alone read
                            // every hyperlinked result back as `cached_result: None`.
                            feed_field_stack(&run, open_fields, fields);
                            runs.push(run);
                        }
                    }
                }
                _ => {}
            }
        }
        runs.push(DocxRun {
            revision: Some(RevisionMarker::End(kind)),
            ..DocxRun::default()
        });
    }

    /// P2-06: inline `w:sdt` (content control) — emit an open marker run
    /// carrying the verbatim `w:sdtPr`, inline the direct content of
    /// `w:sdtContent` (runs, nested sdts, hyperlinks), then a close marker.
    pub(crate) fn inline_sdt(
        &self,
        sdt: &roxmltree::Node,
        xml: &str,
        runs: &mut Vec<DocxRun>,
        open_fields: &mut Vec<OpenField>,
        fields: &mut Vec<DocxField>,
    ) {
        let pr = Self::sdt_pr_verbatim(sdt, xml);
        runs.push(DocxRun {
            sdt: Some(SdtMarker::Start { pr }),
            ..DocxRun::default()
        });
        let content_children: Vec<roxmltree::Node> = sdt
            .children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().name() == "sdtContent"
                    && c.tag_name().namespace() == Some(Self::W_NS)
            })
            .map(|c| c.children().collect())
            .unwrap_or_default();
        for c in content_children {
            if !c.is_element() {
                continue;
            }
            match (c.tag_name().namespace(), c.tag_name().name()) {
                (Some(Self::W_NS), "r") => runs.push(self.parse_run(&c, xml)),
                (Some(Self::W_NS), "sdt") => self.inline_sdt(&c, xml, runs, open_fields, fields),
                (Some(Self::W_NS), "hyperlink") => {
                    let rid = c.attribute((Self::R_NS, "id")).map(|s| s.to_string());
                    let anchor = self.attr_ns(c, "anchor").map(|s| s.to_string());
                    let tooltip = c.attribute((Self::W_NS, "tooltip")).map(|s| s.to_string());
                    for r in c.children() {
                        if r.is_element()
                            && r.tag_name().name() == "r"
                            && r.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let mut run = self.parse_run(&r, xml);
                            run.hyperlink_rid = rid.clone();
                            if rid.is_none() {
                                run.hyperlink_anchor = anchor.clone();
                            }
                            run.hyperlink_tooltip = tooltip.clone();
                            // The fields engine sees the hyperlink's runs too (X-BACKCLOSE-WIRE,
                            // the update-table rows): a TOC's cached result is hyperlink rows,
                            // and a stack fed by the paragraph's direct children alone read
                            // every hyperlinked result back as `cached_result: None`.
                            feed_field_stack(&run, open_fields, fields);
                            runs.push(run);
                        }
                    }
                }
                _ => {}
            }
        }
        runs.push(DocxRun {
            sdt: Some(SdtMarker::End),
            ..DocxRun::default()
        });
    }

    /// P2-06: verbatim `<w:sdtPr>` subtree of a `w:sdt` (empty string for a
    /// bare sdt with no properties).
    pub(crate) fn sdt_pr_verbatim(sdt: &roxmltree::Node, xml: &str) -> String {
        sdt.children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().name() == "sdtPr"
                    && c.tag_name().namespace() == Some(Self::W_NS)
            })
            .map(|c| {
                let r = c.range();
                xml[r.start..r.end].to_string()
            })
            .unwrap_or_default()
    }

    pub(crate) fn parse_paragraph_properties(
        &self,
        ppr: &roxmltree::Node,
    ) -> DocxParagraphProperties {
        let mut props = DocxParagraphProperties::default();

        // Look for jc (justification)
        for child in ppr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "jc" => {
                    props.alignment = match self.attr_ns(child, "val") {
                        Some("center") => Some(TextAlignment::Center),
                        Some("right") => Some(TextAlignment::Right),
                        Some("both") => Some(TextAlignment::Both),
                        _ => Some(TextAlignment::Left),
                    };
                }
                "numPr" => {
                    // LEDGER2: list membership — ilvl + numId feed the
                    // docx->html list grouping.
                    for inner in child.children() {
                        if !inner.is_element() {
                            continue;
                        }
                        match inner.tag_name().name() {
                            "ilvl" => {
                                props.ilvl = self
                                    .attr_ns(inner, "val")
                                    .and_then(|v| v.parse::<u8>().ok())
                            }
                            "numId" => {
                                props.num_id = self
                                    .attr_ns(inner, "val")
                                    .and_then(|v| v.parse::<u32>().ok())
                            }
                            "startValue" => {
                                props.start_value = self
                                    .attr_ns(inner, "val")
                                    .and_then(|v| v.parse::<u32>().ok())
                            }
                            _ => {}
                        }
                    }
                }
                "ind" => {
                    props.indent_left = self.attr_ns(child, "left").and_then(|v| v.parse().ok());
                    props.indent_right = self.attr_ns(child, "right").and_then(|v| v.parse().ok());
                    props.indent_first_line = self
                        .attr_ns(child, "firstLine")
                        .and_then(|v| v.parse().ok());
                    props.indent_hanging =
                        self.attr_ns(child, "hanging").and_then(|v| v.parse().ok());
                }
                "spacing" => {
                    props.spacing_before =
                        self.attr_ns(child, "before").and_then(|v| v.parse().ok());
                    props.spacing_after = self.attr_ns(child, "after").and_then(|v| v.parse().ok());
                    props.spacing_line = self.attr_ns(child, "line").and_then(|v| v.parse().ok());
                    props.spacing_line_rule = match self.attr_ns(child, "lineRule") {
                        Some("exact") => Some(LineSpacingRule::Exact),
                        Some("atLeast") => Some(LineSpacingRule::AtLeast),
                        _ => Some(LineSpacingRule::Auto),
                    };
                }
                "keepLines" => {
                    props.keep_lines = self.attr_ns(child, "val") != Some("false");
                }
                "keepNext" => {
                    props.keep_next = self.attr_val(child) != Some("false");
                }
                // `w:widowControl`: presence = on; `w:val="false"/"0"` = the explicit off.
                "widowControl" => {
                    let off = matches!(self.attr_val(child), Some("false") | Some("0"));
                    props.widow_control = Some(!off);
                }
                // "Don't add interval between paragraphs of the same style" (presence = on).
                "contextualSpacing" => {
                    props.contextual_spacing = self.attr_val(child) != Some("false");
                }
                "pageBreakBefore" => {
                    props.page_break_before = self.attr_val(child) != Some("false");
                }
                // F-041: RTL paragraph direction (w:bidi is childless; presence = true)
                "bidi" => {
                    props.bidi = true;
                }
                // F-040: paragraph shading (w:shd w:fill="...")
                "shd" => {
                    if let Some(fill) = self.attr_ns(child, "fill") {
                        props.shading = Some(fill.to_string());
                    }
                }
                // F-040: paragraph borders (w:pBdr with w:top/w:bottom/w:left/w:right)
                "pBdr" => {
                    let mut borders = DocxParagraphBorders::default();
                    let mut found = false;
                    for side_elem in child.children() {
                        if !side_elem.is_element() {
                            continue;
                        }
                        let side_name = side_elem.tag_name().name();
                        let border = DocxBorder {
                            style: self
                                .attr_ns(side_elem, "val")
                                .unwrap_or("single")
                                .to_string(),
                            size: self.attr_ns(side_elem, "sz").and_then(|v| v.parse().ok()),
                            color: self.attr_ns(side_elem, "color").map(|s| s.to_string()),
                            space: self
                                .attr_ns(side_elem, "space")
                                .and_then(|v| v.parse().ok()),
                        };
                        match side_name {
                            "top" => {
                                borders.top = Some(border);
                                found = true;
                            }
                            "bottom" => {
                                borders.bottom = Some(border);
                                found = true;
                            }
                            "left" => {
                                borders.left = Some(border);
                                found = true;
                            }
                            "right" => {
                                borders.right = Some(border);
                                found = true;
                            }
                            _ => {}
                        }
                    }
                    if found {
                        props.borders = Some(borders);
                    }
                }
                "rPr" => {
                    // P4-D01: paragraph-mark revision — w:rPr/w:ins|w:del|
                    // w:moveFrom|w:moveTo inside w:pPr marks the paragraph
                    // mark itself as inserted/deleted/moved (a whole
                    // inserted or deleted paragraph carries one).
                    for marker in child
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(Self::W_NS))
                    {
                        if let Some(kind) = RevisionKind::from_local_name(marker.tag_name().name())
                        {
                            props.paragraph_mark_revision = Some(DocxRevision {
                                kind,
                                id: self.attr_ns(marker, "id").map(|s| s.to_string()),
                                author: self.attr_ns(marker, "author").map(|s| s.to_string()),
                                date: self.attr_ns(marker, "date").map(|s| s.to_string()),
                            });
                        }
                    }
                }
                "outlineLvl" => {
                    props.outline_level = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "tabs" => {
                    for tab_child in child.children() {
                        if !tab_child.is_element() {
                            continue;
                        }
                        if tab_child.tag_name().name() == "tab" {
                            let pos: i32 = self
                                .attr_ns(tab_child, "pos")
                                .and_then(|v| v.parse::<i32>().ok())
                                .unwrap_or(0);
                            let kind = match self.attr_ns(tab_child, "val") {
                                Some("center") => TabStopKind::Center,
                                Some("right") => TabStopKind::Right,
                                Some("decimal") => TabStopKind::Decimal,
                                Some("bar") => TabStopKind::Bar,
                                _ => TabStopKind::Left,
                            };
                            let leader = self.attr_ns(tab_child, "leader").map(|s| s.to_string());
                            props.tab_stops.push(TabStop { pos, kind, leader });
                        }
                    }
                }
                _ => {}
            }
        }

        props
    }

    pub(crate) fn parse_run(&self, r_node: &roxmltree::Node, xml: &str) -> DocxRun {
        let mut run = DocxRun {
            comment_anchor: None,
            footnote_rid: None,
            image_rid: None,
            image_width_emu: None,
            image_height_emu: None,
            text: String::new(),
            bold: false,
            italic: false,
            underline: None,
            strikethrough: false,
            double_strikethrough: false,
            font: None,
            font_size: None,
            font_size_cs: None,
            color: None,
            highlight: None,
            vertical_alignment: None,
            small_caps: false,
            all_caps: false,
            raw_rpr: None,
            drawing: None,
            hyperlink_rid: None,
            hyperlink_anchor: None,
            hyperlink_tooltip: None,
            field: None,
            bookmark: None,
            sdt: None,
            revision: None,
            pict: None,
            alternate_content: None,
            math: None,
        };

        for child in r_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local) {
                (Some(Self::W_NS), "t") => {
                    // Preserve whitespace: check xml:space="preserve"
                    if let Some(text) = child.text() {
                        run.text.push_str(text);
                    }
                }
                (Some(Self::W_NS), "commentReference") => {
                    // Word wraps the reference in its own run; without this it parses as an
                    // empty run and every save grows the paragraph by one.
                    let id = self.attr_ns(child, "id").unwrap_or("").to_string();
                    run.comment_anchor = Some(CommentAnchor::Reference(id));
                }
                (Some(Self::W_NS), "delText") => {
                    // P4-D01: deleted text (the run-content element inside a
                    // w:del span) — same content semantics as w:t; keep it
                    // on the run so the deleted wording round-trips.
                    if let Some(text) = child.text() {
                        run.text.push_str(text);
                    }
                }
                (Some(Self::W_NS), "rPr") => {
                    // Capture the whole <w:rPr> subtree verbatim so run
                    // properties the typed model cannot represent (e.g. rStyle,
                    // shd) survive a parse-serialize cycle.
                    let r = child.range();
                    run.raw_rpr = Some(xml[r.start..r.end].to_string());
                    self.apply_run_properties(&child, &mut run);
                }
                (Some(Self::W_NS), "drawing") => {
                    // Capture the whole <w:drawing> subtree verbatim so inline
                    // graphics survive a parse-serialize cycle.
                    let r = child.range();
                    run.drawing = Some(xml[r.start..r.end].to_string());
                    // And remember the blip's r:embed so converters can emit
                    // a data-URI <img> via DocxBody::media + image_rels.
                    if let Some(blip) = child.descendants().find(|n| n.has_tag_name("blip")) {
                        run.image_rid =
                            blip.attribute((Self::R_NS, "embed")).map(|s| s.to_string());
                    }
                    // wp:extent carries the DISPLAY size of the image; without
                    // it converters render every picture at native resolution,
                    // ignoring the scale the document stores.
                    if let Some(extent) = child.descendants().find(|n| n.has_tag_name("extent")) {
                        run.image_width_emu = extent.attribute("cx").and_then(|v| v.parse().ok());
                        run.image_height_emu = extent.attribute("cy").and_then(|v| v.parse().ok());
                    }
                }
                (Some(Self::W_NS), "pict") => {
                    // P2-06: legacy VML/OLE picture subtree — the typed
                    // model has no equivalent, so capture it verbatim and
                    // let the serializer re-emit it unchanged.
                    let r = child.range();
                    run.pict = Some(xml[r.start..r.end].to_string());
                }
                (Some(Self::MC_NS), "AlternateContent") => {
                    // Word 2010+ wraps a shape group / text box in it — verbatim, like w:pict.
                    // Captured canonically: every namespace the subtree uses is declared on its
                    // own root, so a re-save of the saved file captures the identical string.
                    let r = child.range();
                    // Prefix→uri of every element in the subtree, in document order.
                    let mut used: Vec<(&str, &str)> = Vec::new();
                    for n in std::iter::once(child).chain(child.descendants()) {
                        if !n.is_element() {
                            continue;
                        }
                        let tag = &xml[n.range().start..];
                        let prefix = tag[1..tag.find([' ', '>']).unwrap_or(tag.len())]
                            .split(':')
                            .next()
                            .unwrap_or("");
                        if let Some(uri) = n.tag_name().namespace() {
                            if !used.iter().any(|(p, _)| *p == prefix) {
                                used.push((prefix, uri));
                            }
                        }
                        // Prefixed attributes (o:…, r:…, w14:…) carry their namespace too; roxmltree
                        // exposes the local name only, so the prefix comes from the source text.
                        for a in n.attributes() {
                            if let Some(uri) = a.namespace() {
                                let qname = &xml[a.range_qname()];
                                if let Some((prefix, _)) = qname.split_once(':') {
                                    if !used.iter().any(|(p, _)| *p == prefix) {
                                        used.push((prefix, uri));
                                    }
                                }
                            }
                        }
                    }
                    let declarations: Vec<String> = used
                        .iter()
                        .map(|(prefix, uri)| {
                            if prefix.is_empty() {
                                format!("xmlns=\"{uri}\"")
                            } else {
                                format!("xmlns:{prefix}=\"{uri}\"")
                            }
                        })
                        .collect();
                    let text = &xml[r.start + "<mc:AlternateContent".len()..r.end];
                    let mut rest = String::with_capacity(text.len());
                    let mut chunks = text.splitn(2, '>');
                    rest.push_str(chunks.next().unwrap_or_default());
                    // The root's declarations are rewritten, so its old ones go — an attribute
                    // name that starts with "xmlns" and its quoted value.
                    let mut tag = String::new();
                    let mut attrs = rest.split_whitespace();
                    while let Some(attr) = attrs.next() {
                        if attr.starts_with("xmlns") {
                            if !attr.contains('=') {
                                attrs.next();
                            }
                            continue;
                        }
                        tag.push_str(attr);
                        tag.push(' ');
                    }
                    rest = tag.trim_end().to_string();
                    rest.push('>');
                    rest.push_str(chunks.next().unwrap_or_default());
                    run.alternate_content = Some(format!(
                        "<mc:AlternateContent {} {}",
                        declarations.join(" "),
                        rest
                    ));
                }
                (Some(Self::M_NS), "oMath") => {
                    // P4-D02: OMML math nested inside a run (EG_RunInnerContent)
                    // — capture verbatim + linear m:t text on run.math. The
                    // linear text deliberately does NOT join run.text here:
                    // serialize_run re-emits the verbatim subtree, and
                    // duplicating it as w:t would double the math content.
                    run.math = self.parse_math(&child, xml);
                }
                (Some(Self::W_NS), "fldChar") => {
                    // Fields engine: fldChar begin/separate/end boundaries.
                    let kind = self.attr_ns(child, "fldCharType").unwrap_or("");
                    run.field = match kind {
                        "begin" => Some(FieldMarker::Begin {
                            dirty: self.attr_ns(child, "dirty") == Some("true"),
                            locked: self.attr_ns(child, "fldLock") == Some("true"),
                        }),
                        "separate" => Some(FieldMarker::Separate),
                        _ => Some(FieldMarker::End),
                    };
                }
                (Some(Self::W_NS), "instrText") => {
                    // Fields engine: instruction chunk (may be split across
                    // several runs; joined in parse_paragraph). Stored on the
                    // marker, NOT in run.text, so it never renders.
                    let text = child.text().unwrap_or("");
                    run.field = Some(FieldMarker::Instruction(text.to_string()));
                }
                (Some(Self::W_NS), "footnoteReference") => {
                    run.footnote_rid = child.attribute((Self::W_NS, "id")).map(|s| s.to_string());
                }
                (Some(Self::W_NS), "br") => {
                    // w:type is namespace-qualified; roxmltree's plain-string
                    // lookup matches only unprefixed attributes, so try the
                    // (ns, name) form first and fall back for legacy input.
                    let br_type = child
                        .attribute((Self::W_NS, "type"))
                        .or_else(|| self.attr_ns(child, "type"))
                        .unwrap_or("line");
                    if br_type == "page" {
                        run.text.push('\x0C'); // form feed for page break
                    } else {
                        run.text.push('\n');
                    }
                }
                (Some(Self::W_NS), "tab") => {
                    run.text.push('\t');
                }
                (Some(Self::W_NS), "cr") => {
                    run.text.push('\r');
                }
                _ => {}
            }
        }

        run
    }

    pub(crate) fn apply_run_properties(&self, rpr: &roxmltree::Node, run: &mut DocxRun) {
        for child in rpr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "b" => {
                    run.bold = self.attr_ns(child, "val") != Some("false");
                    if self.attr_ns(child, "val").is_none() && !child.children().count() > 0 {
                        run.bold = true;
                    }
                }
                "i" => {
                    run.italic = self.attr_ns(child, "val") != Some("false");
                    if self.attr_ns(child, "val").is_none() && !child.children().count() > 0 {
                        run.italic = true;
                    }
                }
                "u" => {
                    run.underline = match self.attr_ns(child, "val") {
                        Some("double") => Some(UnderlineType::Double),
                        Some("thick") => Some(UnderlineType::Thick),
                        Some("dotted") => Some(UnderlineType::Dotted),
                        Some("dashed") => Some(UnderlineType::Dashed),
                        Some("dashDot") => Some(UnderlineType::DashDot),
                        Some("wave") => Some(UnderlineType::Wave),
                        Some("none") => Some(UnderlineType::None),
                        Some("false") => None,
                        _ => Some(UnderlineType::Single),
                    };
                }
                "strike" => {
                    run.strikethrough = self.attr_ns(child, "val") != Some("false");
                }
                "dstrike" => {
                    run.double_strikethrough = self.attr_ns(child, "val") != Some("false");
                }
                "rFonts" => {
                    // Try ascii, hAnsi, then eastAsia, then cs
                    run.font = self
                        .attr_ns(child, "ascii")
                        .or_else(|| self.attr_ns(child, "hAnsi"))
                        .or_else(|| self.attr_ns(child, "eastAsia"))
                        .map(|s| s.to_string());
                }
                "sz" => {
                    run.font_size = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "szCs" => {
                    run.font_size_cs = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "color" => {
                    run.color = self.attr_ns(child, "val").map(|s| s.to_string());
                }
                "highlight" => {
                    run.highlight = self.attr_ns(child, "val").map(|s| s.to_string());
                }
                "vertAlign" => {
                    run.vertical_alignment = match self.attr_ns(child, "val") {
                        Some("superscript") => Some(VerticalAlignment::Superscript),
                        Some("subscript") => Some(VerticalAlignment::Subscript),
                        _ => None,
                    };
                }
                "smallCaps" => {
                    run.small_caps = self.attr_ns(child, "val") != Some("false");
                }
                "caps" => {
                    run.all_caps = self.attr_ns(child, "val") != Some("false");
                }
                _ => {}
            }
        }
    }

    ///
    /// `charts` — `Some` models the table's chart drawings (the body walk: X-CHART3-WIRE),
    /// `None` keeps them verbatim on their runs (a header's or footer's table).
    pub(crate) fn parse_table(
        &self,
        tbl_node: &roxmltree::Node,
        xml: &str,
        mut charts: Option<&mut Vec<ChartDrawing>>,
    ) -> Option<DocxTable> {
        let mut rows = Vec::new();
        let mut properties = DocxTableProperties::default();
        let mut raw_tbl_pr = None;
        let mut raw_tbl_grid = None;

        for child in tbl_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();

            match local {
                "tblPr" => {
                    // Capture the whole <w:tblPr> subtree verbatim so table
                    // properties the typed model cannot represent (borders,
                    // layout, conditional formatting) survive a round trip.
                    let r = child.range();
                    raw_tbl_pr = Some(xml[r.start..r.end].to_string());
                    properties = self.parse_table_properties(&child);
                }
                "tblGrid" => {
                    let r = child.range();
                    raw_tbl_grid = Some(xml[r.start..r.end].to_string());
                }
                "tr" => {
                    rows.push(self.parse_table_row(&child, xml, charts.as_deref_mut()));
                }
                _ => {}
            }
        }

        Some(DocxTable {
            rows,
            properties,
            raw_tbl_pr,
            raw_tbl_grid,
        })
    }

    /// Parse a block-level `<w:drawing>` element as a WORD shape — a `wp:anchor` carrying
    /// a `wps:wsp` word-processing shape (rect, oval, line, text box, …). This is the
    /// model's shape primitive: geometry, size, anchor, fill/line colours, wrap mode, the
    /// text box's paragraphs and the verbatim `<w:drawing>` subtree for an exact round trip.
    /// Returns `None` when the drawing is not a shape (a picture, or anything else).
    pub(crate) fn parse_block_shape(
        &self,
        drawing_node: &roxmltree::Node,
        xml: &str,
    ) -> Option<DocxShape> {
        // An anchored shape: <wp:anchor> whose a:graphicData carries <wps:wsp>.
        let anchor = drawing_node.descendants().find(|n| {
            n.tag_name().namespace() == Some(Self::WP_NS) && n.tag_name().name() == "anchor"
        })?;
        let wsp = anchor.descendants().find(|n| {
            n.tag_name().namespace() == Some(Self::WPS_NS) && n.tag_name().name() == "wsp"
        })?;

        let mut shape = DocxShape {
            wrap_mode: "square".to_string(),
            ..Default::default()
        };

        // Display extents (the same wp:extent the image path reads).
        if let Some(extent) = anchor.descendants().find(|n| n.has_tag_name("extent")) {
            if let (Some(cx), Some(cy)) = (
                extent.attribute("cx").and_then(|v| v.parse().ok()),
                extent.attribute("cy").and_then(|v| v.parse().ok()),
            ) {
                shape.width_emu = cx;
                shape.height_emu = cy;
            }
        }

        // Shape type from the preset geometry (a:prstGeom @prst), e.g. "rect", "roundRect",
        // "ellipse", "line", "triangle", ...
        if let Some(prst) = wsp
            .descendants()
            .find(|n| {
                n.tag_name().namespace() == Some(Self::A_NS) && n.tag_name().name() == "prstGeom"
            })
            .and_then(|g| g.attribute("prst"))
        {
            shape.shape_type = prst.to_string();
        }

        // Verbatim <w:drawing> subtree — the serializer re-emits it unchanged so every
        // shape property survives a round trip exactly.
        let r = drawing_node.range();
        shape.verbatim = xml[r.start..r.end].to_string();

        // Float positioning from the anchor (positionH align/posOffset, positionV posOffset).
        let mut float = DocxShapeFloat {
            align: "left".to_string(),
            ..Default::default()
        };
        for child in anchor.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "positionH" => {
                    if let Some(align_node) = child.children().find(|c| c.has_tag_name("align")) {
                        if let Some(text) = align_node.text() {
                            if ["left", "right", "center", "inside", "outside"]
                                .contains(&text.trim())
                            {
                                float.align = text.trim().to_string();
                            }
                        }
                    }
                    if let Some(pos_offset) = child.children().find(|c| c.has_tag_name("posOffset"))
                    {
                        if let Some(text) = pos_offset.text() {
                            float.offset_x = text.trim().parse().unwrap_or(0);
                        }
                    }
                }
                "positionV" => {
                    if let Some(pos_offset) = child.children().find(|c| c.has_tag_name("posOffset"))
                    {
                        if let Some(text) = pos_offset.text() {
                            float.offset_y = text.trim().parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
        }
        shape.float = Some(float);

        // Wrap mode: wp:wrapNone / wrapTight / wrapSquare / ... (square is Word's default).
        if let Some(wrap) = anchor
            .children()
            .find(|c| c.is_element() && c.tag_name().name().starts_with("wrap"))
        {
            let name = wrap.tag_name().name();
            shape.wrap_mode = match name {
                "wrapNone" => "none".to_string(),
                "wrapTight" => "tight".to_string(),
                "wrapThrough" => "through".to_string(),
                "wrapTopAndBottom" => "topAndBottom".to_string(),
                _ => "square".to_string(),
            };
        }

        // Fill and line colours from the shape's own a:spPr (the wps:wsp spPr).
        if let Some(sp_pr) = wsp.children().find(|c| c.has_tag_name("spPr")) {
            if let Some(solid) = sp_pr
                .descendants()
                .find(|n| n.tag_name().name() == "solidFill")
            {
                if let Some(val) = solid
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|c| c.attribute("val"))
                {
                    shape.fill = Some(val.to_string());
                }
            }
            if let Some(ln) = sp_pr.descendants().find(|n| n.has_tag_name("ln")) {
                if let Some(val) = ln
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|c| c.attribute("val"))
                {
                    shape.line = Some(val.to_string());
                }
            }
        }

        // Text box content (w:txbxContent paragraphs) — a text box IS a shape with text.
        if let Some(txbx) = wsp.descendants().find(|n| {
            n.tag_name().namespace() == Some(Self::WPS_NS) && n.tag_name().name() == "txbx"
        }) {
            if let Some(content) = txbx.descendants().find(|n| {
                n.tag_name().namespace() == Some(Self::W_NS) && n.tag_name().name() == "txbxContent"
            }) {
                for p in content.children() {
                    if p.is_element()
                        && p.tag_name().name() == "p"
                        && p.tag_name().namespace() == Some(Self::W_NS)
                    {
                        shape.text.push(self.parse_paragraph(&p, xml));
                    }
                }
            }
        }

        Some(shape)
    }

    /// Parse a block-level `<w:drawing>` element, which may contain a floating image
    /// (`<wp:anchor>`) or an inline image (`<wp:inline>`). Returns `None` if the drawing
    /// cannot be parsed as an image.
    pub(crate) fn parse_block_drawing(
        &self,
        drawing_node: &roxmltree::Node,
        _xml: &str,
    ) -> Option<DocxImage> {
        const WP_NS: &str =
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";

        // Look for wp:anchor or wp:inline
        let anchor_node = drawing_node
            .descendants()
            .find(|n| n.tag_name().namespace() == Some(WP_NS) && n.tag_name().name() == "anchor");
        let inline_node = drawing_node
            .descendants()
            .find(|n| n.tag_name().namespace() == Some(WP_NS) && n.tag_name().name() == "inline");

        let mut image = DocxImage::default();

        // Parse extent (required for both inline and anchor)
        {
            let extent = drawing_node
                .descendants()
                .find(|n| n.has_tag_name("extent"))?;
            if let (Some(cx), Some(cy)) = (
                extent.attribute("cx").and_then(|v| v.parse().ok()),
                extent.attribute("cy").and_then(|v| v.parse().ok()),
            ) {
                image.width_emu = cx;
                image.height_emu = cy;
            } else {
                return None;
            }
        }

        // Parse wrap mode and float information
        if let Some(anchor) = anchor_node {
            // Floating image via wp:anchor
            image.wrap_mode = "square".to_string(); // Default wrap mode for anchored images

            // Parse horizontal alignment from positionH
            let mut align = "left".to_string();
            let mut offset_x = 0u32;
            let mut offset_y = 0u32;

            if let Some(pos_h) = anchor.children().find(|c| c.has_tag_name("positionH")) {
                if let Some(align_node) = pos_h.children().find(|c| c.has_tag_name("align")) {
                    if let Some(text) = align_node.text() {
                        align = text.to_string();
                    }
                }
                if let Some(pos_offset) = pos_h.children().find(|c| c.has_tag_name("posOffset")) {
                    if let Some(text) = pos_offset.text() {
                        if let Ok(offset) = text.parse::<u32>() {
                            offset_x = offset;
                        }
                    }
                }
            }

            if let Some(pos_v) = anchor.children().find(|c| c.has_tag_name("positionV")) {
                if let Some(pos_offset) = pos_v.children().find(|c| c.has_tag_name("posOffset")) {
                    if let Some(text) = pos_offset.text() {
                        if let Ok(offset) = text.parse::<u32>() {
                            offset_y = offset;
                        }
                    }
                }
            }

            // Map align values to our internal representation
            // In Word, align can be "left", "right", "center", "inside", "outside"
            // We'll map "left" and "right" to our float align, and others to "left" for now
            if align == "right" {
                // Keep as "right"
            } else {
                align = "left".to_string();
            }

            image.float = Some(DocxImageFloat {
                align,
                offset_x,
                offset_y,
            });
        } else if inline_node.is_some() {
            // Inline image - no float
            image.wrap_mode = "inline".to_string();
            image.float = None;
        } else {
            // Neither anchor nor inline - not a supported image
            return None;
        }

        // TODO: Parse actual image bytes from blip - for now, we just parse the metadata
        // In a full implementation, we would resolve the blip's r:embed relationship
        // and read the image bytes from the media parts.

        Some(image)
    }

    pub(crate) fn parse_table_properties(&self, tbl_pr: &roxmltree::Node) -> DocxTableProperties {
        let mut props = DocxTableProperties::default();

        for child in tbl_pr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "tblW" => {
                    props.width = self.attr_ns(child, "w").and_then(|v| v.parse().ok());
                }
                "tblInd" => {
                    props.indent = self.attr_ns(child, "w").and_then(|v| v.parse().ok());
                }
                "jc" => {
                    props.alignment = match self.attr_ns(child, "val") {
                        Some("center") => Some(TextAlignment::Center),
                        Some("right") => Some(TextAlignment::Right),
                        _ => Some(TextAlignment::Left),
                    };
                }
                _ => {}
            }
        }

        props
    }

    pub(crate) fn parse_table_row(
        &self,
        tr_node: &roxmltree::Node,
        xml: &str,
        mut charts: Option<&mut Vec<ChartDrawing>>,
    ) -> DocxTableRow {
        let mut cells = Vec::new();
        let mut height = None;
        let mut is_header = false;

        for child in tr_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "trPr" => {
                    height = self.attr_ns(child, "trHeight").and_then(|v| v.parse().ok());
                    // Check for tblHeader
                    for inner in child.children() {
                        if inner.has_tag_name("tblHeader") {
                            is_header = true;
                        }
                    }
                }
                "tc" => {
                    cells.push(self.parse_table_cell(&child, xml, charts.as_deref_mut()));
                }
                _ => {}
            }
        }

        DocxTableRow {
            cells,
            height,
            is_header,
        }
    }

    pub(crate) fn parse_table_cell(
        &self,
        tc_node: &roxmltree::Node,
        xml: &str,
        mut charts: Option<&mut Vec<ChartDrawing>>,
    ) -> DocxTableCell {
        let mut paragraphs = Vec::new();
        let mut column_span = 1u32;
        let mut row_span = 1u32;
        let mut width = None;
        let mut shading = None;
        let mut raw_tc_pr = None;

        for child in tc_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "tcPr" => {
                    // Capture the whole <w:tcPr> subtree verbatim so cell
                    // properties the typed model cannot represent (vMerge in
                    // element form, tcBorders, ...) survive a round trip.
                    let r = child.range();
                    let mut tc_pr = DocxCellTcPr {
                        raw: xml[r.start..r.end].to_string(),
                        text_direction: None,
                    };
                    column_span = self
                        .attr_ns(child, "gridSpan")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);
                    row_span = self
                        .attr_ns(child, "vMerge")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);
                    width = self.attr_ns(child, "tcW").and_then(|v| v.parse().ok());
                    for inner in child.children() {
                        if inner.has_tag_name("shd") {
                            shading = self.attr_ns(inner, "fill").map(|s| s.to_string());
                        }
                        // Cell text flow (RTL / rotated cells): typed on the
                        // model, re-emitted verbatim with the raw subtree.
                        if inner.has_tag_name("textDirection") {
                            tc_pr.text_direction =
                                self.attr_ns(inner, "val").map(|s| s.to_string());
                        }
                    }
                    raw_tc_pr = Some(tc_pr);
                }
                "p" => {
                    match charts.as_deref_mut() {
                        // A cell paragraph's chart is modeled like a body one (X-CHART3-WIRE);
                        // a paragraph left empty by the lift goes, as in the body walk.
                        Some(charts) => {
                            let before = charts.len();
                            let para = self.parse_paragraph_with_charts(&child, xml, charts);
                            if charts.len() == before || !paragraph_is_empty(&para) {
                                paragraphs.push(para);
                            }
                        }
                        None => paragraphs.push(self.parse_paragraph(&child, xml)),
                    }
                }
                _ => {}
            }
        }

        DocxTableCell {
            paragraphs,
            column_span,
            row_span,
            width,
            shading,
            raw_tc_pr,
        }
    }
}

#[cfg(test)]
mod text_direction_tests {
    use super::*;
    use crate::OoxmlSerializer;

    fn parse_cell(tc_pr_inner: &str) -> DocxTableCell {
        let xml = format!(
            "<w:tc xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
             <w:tcPr>{tc_pr_inner}</w:tcPr><w:p><w:r><w:t>RTL</w:t></w:r></w:p></w:tc>"
        );
        let doc = roxmltree::Document::parse(&xml).expect("cell xml parses");
        OoxmlParser::new().parse_table_cell(&doc.root_element(), &xml, None)
    }

    /// `w:textDirection` is typed on the model AND re-emitted verbatim with
    /// the raw `tcPr` subtree, so RTL table cells survive a full round trip.
    #[test]
    fn rtl_cell_text_direction_round_trips() {
        let cell = parse_cell(r#"<w:tcW w:w="3000" w:type="dxa"/><w:textDirection w:val="tbRl"/>"#);
        assert_eq!(cell.text_direction(), Some("tbRl"));
        assert_eq!(
            cell.raw_tc_pr
                .as_ref()
                .and_then(|tc| tc.text_direction.as_deref()),
            Some("tbRl")
        );
        let out = OoxmlSerializer::new().serialize_table_cell(&cell);
        assert!(
            out.contains(
                r#"<w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:textDirection w:val="tbRl"/></w:tcPr>"#
            ),
            "verbatim tcPr with textDirection must survive the round trip: {out}"
        );
    }

    /// OO's default direction (`lrTb`) is authored by omission: a cell
    /// without `w:textDirection` must not grow one on serialize.
    #[test]
    fn cell_without_text_direction_emits_none() {
        let cell = parse_cell(r#"<w:tcW w:w="3000" w:type="dxa"/>"#);
        assert_eq!(cell.text_direction(), None);
        let out = OoxmlSerializer::new().serialize_table_cell(&cell);
        assert!(
            !out.contains("textDirection"),
            "default-ltr cells must not synthesize a direction: {out}"
        );
        assert!(out.contains(r#"<w:tcW w:w="3000" w:type="dxa"/>"#));
    }
}

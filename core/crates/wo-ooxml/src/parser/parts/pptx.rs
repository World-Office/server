//! `ppt/presentation.xml` and `ppt/slides/*` (PresentationML slides,
//! shapes, groups, transitions, timing/animations).

use std::io::{Cursor, Read};

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Result};

use crate::model::*;
use crate::parser::OoxmlParser;

/// Rebuild a slide shape with its bounds mapped through an affine transform
/// `(sx, sy, tx, ty)` (`x' = sx*x + tx`) — used when flattening `p:grpSp`
/// groups into the flat slide model.
fn map_shape_bounds(shape: &SlideShape, (sx, sy, tx, ty): (f64, f64, f64, f64)) -> SlideShape {
    let mx = |v: i64| (v as f64 * sx + tx).round() as i64;
    let my = |v: i64| (v as f64 * sy + ty).round() as i64;
    let cx = (shape.bounds().cx as f64 * sx).round() as i64;
    let cy = (shape.bounds().cy as f64 * sy).round() as i64;
    let bounds = Bounds {
        x: mx(shape.bounds().x),
        y: my(shape.bounds().y),
        cx,
        cy,
    };
    let mut mapped = shape.clone();
    match &mut mapped {
        SlideShape::TextBox(s) => s.bounds = bounds,
        SlideShape::Picture(s) => s.bounds = bounds,
        SlideShape::Placeholder(s) => s.bounds = bounds,
        SlideShape::Table(s) => s.bounds = bounds,
        SlideShape::Connector(s) => s.bounds = bounds,
        SlideShape::Chart(s) => s.bounds = bounds,
        SlideShape::SmartArt(s) => s.bounds = bounds,
    }
    mapped
}

impl OoxmlParser {
    /// Parse PPTX presentation from ppt/presentation.xml.
    pub fn parse_pptx(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Option<PptxPresentation>> {
        if archive.by_name("ppt/presentation.xml").is_err() {
            return Ok(None);
        }
        let xml = self.read_zip_entry(archive, "ppt/presentation.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid presentation.xml: {}", e),
        })?;

        let pres_elem = doc.descendants().find(|n| {
            n.has_tag_name("presentation") && n.tag_name().namespace() == Some(Self::P_NS)
        });
        let Some(pres_elem) = pres_elem else {
            return Ok(Some(PptxPresentation {
                slide_size: SlideSize::widescreen(),
                slides: Vec::new(),
                slide_masters: Vec::new(),
                theme: None,
                core_properties: CoreProperties::default(),
            }));
        };

        let slide_size = self.parse_slide_size(&pres_elem);

        // Build slide ID → relationship mapping from presentation.xml
        let mut slides_by_id: Vec<(u32, String)> = Vec::new();
        for sld_id in pres_elem.descendants() {
            if sld_id.has_tag_name("sldId") && sld_id.tag_name().namespace() == Some(Self::P_NS) {
                let id: u32 = sld_id
                    .attribute("id")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let rid = sld_id.attribute("r:id").unwrap_or("");
                slides_by_id.push((id, rid.to_string()));
            }
        }

        // Read ppt/_rels/presentation.xml.rels to resolve slide paths
        let slides = self.parse_pptx_slides(archive, &slides_by_id, &[]);

        let themes = self.parse_pptx_themes(archive);
        let slide_masters = self.parse_pptx_slide_masters(archive);

        let core_xml = self
            .read_zip_entry(archive, "docProps/core.xml")
            .unwrap_or_default();
        let core_properties = self.parse_core_properties(&core_xml).unwrap_or_default();

        Ok(Some(PptxPresentation {
            slide_size,
            slides,
            slide_masters,
            theme: themes.into_iter().next(),
            core_properties,
        }))
    }

    pub(crate) fn parse_slide_size(&self, pres_elem: &roxmltree::Node) -> SlideSize {
        for child in pres_elem.children() {
            if child.has_tag_name("sldSz") && child.tag_name().namespace() == Some(Self::P_NS) {
                let cx: i64 = child
                    .attribute("cx")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(12192000);
                let cy: i64 = child
                    .attribute("cy")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(6858000);
                return SlideSize { cx, cy };
            }
        }
        SlideSize::widescreen()
    }

    pub(crate) fn parse_pptx_slides(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        slide_ids: &[(u32, String)],
        _rels: &[(String, String)],
    ) -> Vec<Slide> {
        // Map slide index → entry name for all ppt/slides/slide*.xml entries
        let mut slide_entries: Vec<(u32, String)> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                // zip 9: entry names decode fallibly; an undecodable raw name
                // skips the entry instead of entering the slide table mangled.
                let Some(name) = entry.name().ok().map(|n| n.into_owned()) else {
                    continue;
                };
                if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                    let idx: u32 = name
                        .trim_start_matches("ppt/slides/slide")
                        .trim_end_matches(".xml")
                        .parse()
                        .unwrap_or(0);
                    slide_entries.push((idx, name));
                }
            }
        }
        // Sort by slide index
        slide_entries.sort_by_key(|(idx, _)| *idx);

        let mut slides = Vec::new();
        for (expected_id, _) in slide_ids {
            // Find slide with matching order
            let slide_idx = slides.len();
            let entry = slide_entries.get(slide_idx);

            let (xml, slide_idx_from_name) = if let Some((_entry_idx, entry_name)) = entry {
                let Ok(x) = self.read_zip_entry(archive, entry_name) else {
                    continue;
                };
                (x, *_entry_idx)
            } else {
                // No more slides in ZIP
                break;
            };

            let Ok(slide_doc) = XmlDoc::parse(&xml) else {
                continue;
            };

            let slide_elem = slide_doc.descendants().find(|n| {
                (n.has_tag_name("sld") || n.has_tag_name("slide"))
                    && n.tag_name().namespace() == Some(Self::P_NS)
            });

            let Some(slide_elem) = slide_elem else {
                continue;
            };

            let name = slide_elem
                .attribute("name")
                .unwrap_or(&format!("Slide {}", slide_idx_from_name))
                .to_string();
            let layout_id = slide_elem.attribute("sldLayoutId").map(String::from);
            let master_id = slide_elem.attribute("sldMasterId").map(String::from);

            let shapes = self.parse_pptx_shapes(slide_elem);
            let notes = self.parse_pptx_notes(archive, *expected_id);
            let transition = self.parse_pptx_transition(slide_elem);
            let timing_raw = self.parse_pptx_timing_raw(&xml);
            let animations = self.parse_pptx_animations(slide_elem);

            slides.push(Slide {
                id: *expected_id,
                name,
                layout_id,
                master_id,
                shapes,
                notes,
                transition,
                animations,
                timing_raw,
                background: None,
            });
        }
        slides
    }

    pub(crate) fn parse_pptx_shapes(&self, slide_elem: roxmltree::Node) -> Vec<SlideShape> {
        let mut shapes = Vec::new();
        for sp_tree in slide_elem.descendants() {
            let is_sp_tree = sp_tree.has_tag_name("spTree")
                && sp_tree.tag_name().namespace() == Some(Self::P_NS);
            if !is_sp_tree {
                continue;
            }
            for child in sp_tree.children() {
                if !child.is_element() {
                    continue;
                }
                let local = child.tag_name().name();
                let ns = child.tag_name().namespace();
                match (ns, local) {
                    (Some(ns), "sp") if ns == Self::P_NS => {
                        if let Some(shape) = self.parse_pptx_shape_from_sp(&child) {
                            shapes.push(shape);
                        }
                    }
                    (Some(ns), "pic") if ns == Self::P_NS => {
                        if let Some(pic) = self.parse_pptx_picture(&child) {
                            shapes.push(SlideShape::Picture(pic));
                        }
                    }
                    (Some(ns), "tbl") if ns == Self::P_NS => {
                        if let Some(table) = self.parse_pptx_table(&child) {
                            shapes.push(SlideShape::Table(table));
                        }
                    }
                    (Some(ns), "cxnSp") if ns == Self::P_NS => {
                        if let Some(conn) = self.parse_pptx_connector(&child) {
                            shapes.push(SlideShape::Connector(conn));
                        }
                    }
                    (Some(ns), "grpSp") if ns == Self::P_NS => {
                        // ORM-07 ranked gap #1: p:grpSp groups were dropped by
                        // this direct-children scan. The recursive group tree
                        // is parsed below; because the flat SlideShape model
                        // has no Group variant yet (adding one would break
                        // downstream exhaustive matches), grouped shapes are
                        // flattened into `shapes` with their bounds mapped
                        // through the (nested) GrpSpPr transforms. The typed
                        // tree stays available via `parse_pptx_groups`.
                        if let Some(group) = self.parse_pptx_group(&child) {
                            self.flatten_group_shapes(&group, None, &mut shapes);
                        }
                    }
                    (Some(ns), "graphicFrame") if ns == Self::P_NS => {
                        // P4-P01: Parse SmartArt and other graphic frames
                        if let Some(smartart) = self.parse_pptx_smartart(&child) {
                            shapes.push(SlideShape::SmartArt(smartart));
                        }
                    }
                    _ => {}
                }
            }
        }
        shapes
    }

    /// Parse a `<p:grpSp>` group shape: `nvGrpSpPr` id/name, the `GrpSpPr`
    /// transform (outer `off`/`ext` + child-space `chOff`/`chExt`), and the
    /// recursive child shape tree (`p:sp`, `p:pic`, `p:cxnSp`, nested
    /// `p:grpSp`). Also computes the child bounding box union.
    pub(crate) fn parse_pptx_group(&self, grp: &roxmltree::Node) -> Option<GroupShape> {
        let nv_pr = grp.children().find(|c| {
            c.is_element()
                && c.has_tag_name("nvGrpSpPr")
                && c.tag_name().namespace() == Some(Self::P_NS)
        });
        let c_nv_pr = nv_pr.and_then(|nv| {
            nv.children().find(|c| {
                c.is_element()
                    && c.has_tag_name("cNvPr")
                    && c.tag_name().namespace() == Some(Self::P_NS)
            })
        });
        let id = c_nv_pr
            .and_then(|n| n.attribute("id"))
            .unwrap_or("0")
            .to_string();
        let name = c_nv_pr
            .and_then(|n| n.attribute("name"))
            .unwrap_or("")
            .to_string();

        let transform = self.parse_pptx_group_transform(grp);

        let mut children = Vec::new();
        for child in grp.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            let ns = child.tag_name().namespace();
            match (ns, local) {
                (Some(ns), "sp") if ns == Self::P_NS => {
                    if let Some(shape) = self.parse_pptx_shape_from_sp(&child) {
                        children.push(GroupChild::Shape(shape));
                    }
                }
                (Some(ns), "pic") if ns == Self::P_NS => {
                    if let Some(pic) = self.parse_pptx_picture(&child) {
                        children.push(GroupChild::Shape(SlideShape::Picture(pic)));
                    }
                }
                (Some(ns), "cxnSp") if ns == Self::P_NS => {
                    if let Some(conn) = self.parse_pptx_connector(&child) {
                        children.push(GroupChild::Shape(SlideShape::Connector(conn)));
                    }
                }
                (Some(ns), "grpSp") if ns == Self::P_NS => {
                    // Recursive SpTree member: nested groups become
                    // GroupChild::Group and recurse through this same fn.
                    if let Some(nested) = self.parse_pptx_group(&child) {
                        children.push(GroupChild::Group(Box::new(nested)));
                    }
                }
                _ => {}
            }
        }

        let mut group = GroupShape {
            id,
            name,
            transform,
            children,
            child_bounds: None,
        };
        group.child_bounds = group.child_bounds_union();
        Some(group)
    }

    /// Parse the group's own `p:grpSpPr/a:xfrm`: outer `a:off`/`a:ext` plus
    /// the child coordinate-space `a:chOff`/`a:chExt` when written.
    pub(crate) fn parse_pptx_group_transform(&self, grp: &roxmltree::Node) -> GroupTransform {
        // The group's own xfrm lives in its direct <p:grpSpPr> child — do not
        // descend into child shapes (their xfrms would shadow it).
        let xfrm = grp
            .children()
            .find(|c| {
                c.is_element()
                    && c.has_tag_name("grpSpPr")
                    && c.tag_name().namespace() == Some(Self::P_NS)
            })
            .and_then(|g| {
                g.descendants().find(|n| {
                    n.has_tag_name("xfrm") && n.tag_name().namespace() == Some(Self::A_NS)
                })
            });

        let (mut off, mut ext, mut ch_off, mut ch_ext) = ((0i64, 0i64), (0i64, 0i64), None, None);
        if let Some(xfrm) = xfrm {
            for child in xfrm.children() {
                if !child.is_element() {
                    continue;
                }
                let local = child.tag_name().name();
                let attr = |a: &str| child.attribute(a).and_then(|v| v.parse().ok());
                match local {
                    "off" => off = (attr("x").unwrap_or(0), attr("y").unwrap_or(0)),
                    "ext" => ext = (attr("cx").unwrap_or(0), attr("cy").unwrap_or(0)),
                    "chOff" => ch_off = Some((attr("x").unwrap_or(0), attr("y").unwrap_or(0))),
                    "chExt" => ch_ext = Some((attr("cx").unwrap_or(0), attr("cy").unwrap_or(0))),
                    _ => {}
                }
            }
        }
        GroupTransform {
            bounds: Bounds {
                x: off.0,
                y: off.1,
                cx: ext.0,
                cy: ext.1,
            },
            child_offset: ch_off,
            child_extent: ch_ext,
        }
    }

    /// Flatten a group tree into leaf `SlideShape`s, mapping every child's
    /// bounds through the nested group transforms (child space → slide space)
    /// so grouped shapes survive into the flat slide model instead of
    /// vanishing at parse.
    pub(crate) fn flatten_group_shapes(
        &self,
        group: &GroupShape,
        outer: Option<(f64, f64, f64, f64)>,
        out: &mut Vec<SlideShape>,
    ) {
        let inner = group.child_to_parent_affine();
        let aff = match outer {
            None => inner,
            Some((osx, osy, otx, oty)) => (
                osx * inner.0,
                osy * inner.1,
                osx * inner.2 + otx,
                osy * inner.3 + oty,
            ),
        };
        for child in &group.children {
            match child {
                GroupChild::Shape(shape) => out.push(map_shape_bounds(shape, aff)),
                GroupChild::Group(nested) => self.flatten_group_shapes(nested, Some(aff), out),
            }
        }
    }

    /// Parse the recursive `<p:grpSp>` group tree of every slide of a PPTX
    /// package (ORM-07 gap #1). Returns one entry per slide, in slide order;
    /// each entry holds the top-level groups of that slide's spTree in
    /// document order (nested groups hang off `GroupChild::Group`).
    pub fn parse_pptx_groups(&self, data: &[u8]) -> Result<Vec<Vec<GroupShape>>> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP archive: {}", e),
        })?;

        // Collect ppt/slides/slideN.xml entries sorted by N (mirrors parse_pptx_slides).
        let mut slide_entries: Vec<(u32, String)> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                // zip 9: entry names decode fallibly; an undecodable raw name
                // skips the entry instead of entering the slide table mangled.
                let Some(name) = entry.name().ok().map(|n| n.into_owned()) else {
                    continue;
                };
                if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                    let idx: u32 = name
                        .trim_start_matches("ppt/slides/slide")
                        .trim_end_matches(".xml")
                        .parse()
                        .unwrap_or(0);
                    slide_entries.push((idx, name));
                }
            }
        }
        slide_entries.sort_by_key(|(idx, _)| *idx);

        let mut per_slide = Vec::new();
        for (_, entry_name) in &slide_entries {
            let xml = self.read_zip_entry(&mut archive, entry_name)?;
            let mut groups = Vec::new();
            if let Ok(doc) = XmlDoc::parse(&xml) {
                if let Some(sp_tree) = doc.descendants().find(|n| {
                    n.has_tag_name("spTree") && n.tag_name().namespace() == Some(Self::P_NS)
                }) {
                    for child in sp_tree.children() {
                        if !child.is_element() {
                            continue;
                        }
                        if child.has_tag_name("grpSp")
                            && child.tag_name().namespace() == Some(Self::P_NS)
                        {
                            if let Some(group) = self.parse_pptx_group(&child) {
                                groups.push(group);
                            }
                        }
                    }
                }
            }
            per_slide.push(groups);
        }
        Ok(per_slide)
    }

    /// Parse the rich `a:txBody` (bodyPr + bullets) of every slide shape of a
    /// PPTX package (ORM-07 ranked gaps #4/#10). Returns one entry per slide,
    /// in slide order; each entry holds one `SlideTextBody` per text-bearing
    /// shape (`p:sp`, including shapes nested in `p:grpSp` groups) in
    /// document order. The flat `parse_pptx` view keeps the plain-paragraph
    /// word model; this typed view adds `a:bodyPr` layout and the
    /// `a:buNone`/`a:buChar`/`a:buAutoNum` definitions.
    pub fn parse_pptx_text_bodies(&self, data: &[u8]) -> Result<Vec<Vec<SlideTextBody>>> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP archive: {}", e),
        })?;

        // Collect ppt/slides/slideN.xml entries sorted by N (mirrors parse_pptx_slides).
        let mut slide_entries: Vec<(u32, String)> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                // zip 9: entry names decode fallibly; an undecodable raw name
                // skips the entry instead of entering the slide table mangled.
                let Some(name) = entry.name().ok().map(|n| n.into_owned()) else {
                    continue;
                };
                if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                    let idx: u32 = name
                        .trim_start_matches("ppt/slides/slide")
                        .trim_end_matches(".xml")
                        .parse()
                        .unwrap_or(0);
                    slide_entries.push((idx, name));
                }
            }
        }
        slide_entries.sort_by_key(|(idx, _)| *idx);

        let mut per_slide = Vec::new();
        for (_, entry_name) in &slide_entries {
            let xml = self.read_zip_entry(&mut archive, entry_name)?;
            let mut bodies = Vec::new();
            if let Ok(doc) = XmlDoc::parse(&xml) {
                if let Some(sp_tree) = doc.descendants().find(|n| {
                    n.has_tag_name("spTree") && n.tag_name().namespace() == Some(Self::P_NS)
                }) {
                    self.collect_pptx_text_bodies(&sp_tree, &mut bodies);
                }
            }
            per_slide.push(bodies);
        }
        Ok(per_slide)
    }

    /// Depth-first, document-order collection of shape text bodies across
    /// `p:sp` and (recursively) `p:grpSp` members of a spTree/group.
    pub(crate) fn collect_pptx_text_bodies(
        &self,
        node: &roxmltree::Node,
        out: &mut Vec<SlideTextBody>,
    ) {
        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            if local == "sp" {
                if let Some(body) = self.parse_pptx_rich_text_body(&child) {
                    out.push(body);
                }
            } else if local == "grpSp" {
                self.collect_pptx_text_bodies(&child, out);
            }
        }
    }

    /// Parse one shape's `a:txBody` into a `SlideTextBody` (shape id from its
    /// `p:cNvPr/@id`, layout from `a:bodyPr`, bullets from each `a:pPr`).
    pub(crate) fn parse_pptx_rich_text_body(&self, sp: &roxmltree::Node) -> Option<SlideTextBody> {
        let tx_body = sp
            .children()
            .find(|n| n.has_tag_name("txBody") && n.tag_name().namespace() == Some(Self::P_NS))
            .or_else(|| {
                sp.children().find(|n| {
                    n.has_tag_name("txBody") && n.tag_name().namespace() == Some(Self::A_NS)
                })
            })?;

        let shape_id = sp
            .descendants()
            .find(|n| n.has_tag_name("cNvPr"))
            .and_then(|n| n.attribute("id"))
            .unwrap_or("0")
            .to_string();

        let mut paragraphs = Vec::new();
        for p_node in tx_body.children() {
            if !p_node.is_element() {
                continue;
            }
            if !(p_node.has_tag_name("p") && p_node.tag_name().namespace() == Some(Self::A_NS)) {
                continue;
            }

            let bullet = self.parse_pptx_bullet(&p_node);

            let mut runs = Vec::new();
            for r_node in p_node.children() {
                if !r_node.is_element() {
                    continue;
                }
                if r_node.has_tag_name("r") && r_node.tag_name().namespace() == Some(Self::A_NS) {
                    if let Some(run) = self.parse_pptx_run(r_node) {
                        runs.push(run);
                    }
                }
            }

            // Handle <a:br> (line break) as an empty run
            for r_node in p_node.children() {
                if !r_node.is_element() {
                    continue;
                }
                if r_node.has_tag_name("br") && r_node.tag_name().namespace() == Some(Self::A_NS) {
                    if runs.iter().any(|r: &DocxRun| r.text == "\n") {
                        continue;
                    }
                    runs.push(DocxRun {
                        footnote_rid: None,
                        image_rid: None,
                        image_width_emu: None,
                        image_height_emu: None,
                        text: "\n".to_string(),
                        ..Default::default()
                    });
                }
            }

            paragraphs.push(SlideParagraph {
                paragraph: DocxParagraph {
                    raw_flds: Vec::new(),
                    fields: Vec::new(),
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    runs,
                    section_properties: None,
                    raw_ppr: None,
                },
                bullet,
            });
        }

        Some(SlideTextBody {
            shape_id,
            body_pr: self.parse_pptx_body_pr(&tx_body),
            paragraphs,
        })
    }

    /// Parse the `a:bodyPr` child of an `a:txBody` (None when absent).
    pub(crate) fn parse_pptx_body_pr(
        &self,
        tx_body: &roxmltree::Node,
    ) -> Option<SlideBodyProperties> {
        let body_pr = tx_body
            .children()
            .find(|n| n.has_tag_name("bodyPr"))
            .filter(|n| {
                n.tag_name().namespace() == Some(Self::A_NS)
                    || n.tag_name().namespace() == Some(Self::P_NS)
            })?;

        let autofit = body_pr.children().find_map(|child| {
            if !child.is_element() {
                return None;
            }
            match child.tag_name().name() {
                "noAutofit" => Some(SlideTextFit::None),
                "normAutofit" => Some(SlideTextFit::NormAutofit {
                    font_scale: child.attribute("fontScale").and_then(|v| v.parse().ok()),
                    line_space_reduction: child
                        .attribute("lnSpcReduction")
                        .and_then(|v| v.parse().ok()),
                }),
                "spAutoFit" => Some(SlideTextFit::ShapeAutofit),
                _ => None,
            }
        });

        Some(SlideBodyProperties {
            anchor: body_pr.attribute("anchor").map(|s| s.to_string()),
            anchor_centered: body_pr
                .attribute("anchorCtr")
                .map(|v| v == "1" || v == "true"),
            wrap: body_pr.attribute("wrap").map(|s| s.to_string()),
            vert: body_pr.attribute("vert").map(|s| s.to_string()),
            left_inset: body_pr.attribute("lIns").and_then(|v| v.parse().ok()),
            top_inset: body_pr.attribute("tIns").and_then(|v| v.parse().ok()),
            right_inset: body_pr.attribute("rIns").and_then(|v| v.parse().ok()),
            bottom_inset: body_pr.attribute("bIns").and_then(|v| v.parse().ok()),
            autofit,
            num_columns: body_pr.attribute("numCol").and_then(|v| v.parse().ok()),
            column_spacing: body_pr.attribute("spcCol").and_then(|v| v.parse().ok()),
            rtl_columns: body_pr.attribute("rtlCol").map(|v| v == "1" || v == "true"),
        })
    }

    /// Parse the bullet definition (`a:buNone`/`a:buChar`/`a:buAutoNum`) of
    /// an `a:p`, reading the shared `a:buClr`/`a:buSzPct`/`a:buFont` helpers.
    pub(crate) fn parse_pptx_bullet(&self, p_node: &roxmltree::Node) -> Option<TextBullet> {
        let ppr = p_node
            .children()
            .find(|n| n.has_tag_name("pPr") && n.tag_name().namespace() == Some(Self::A_NS))?;

        // Shared helpers come before the bullet element in pPr, but scan the
        // whole pPr so odd authoring order still resolves.
        let font = ppr
            .children()
            .find(|n| n.has_tag_name("buFont"))
            .and_then(|n| n.attribute("typeface"))
            .map(|s| s.to_string());
        let color_node = ppr.children().find(|n| n.has_tag_name("buClr"));
        let color = color_node.and_then(|n| {
            n.descendants()
                .find(|m| m.has_tag_name("srgbClr"))
                .and_then(|m| m.attribute("val"))
                .map(|s| s.to_string())
        });
        let scheme_color = color_node.and_then(|n| {
            n.descendants()
                .find(|m| m.has_tag_name("schemeClr"))
                .and_then(|m| m.attribute("val"))
                .map(|s| s.to_string())
        });
        let size_pct = ppr
            .children()
            .find(|n| n.has_tag_name("buSzPct"))
            .and_then(|n| n.attribute("val"))
            .and_then(|v| v.parse().ok());

        let bullet_elem = ppr.children().find(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(Self::A_NS)
                && matches!(n.tag_name().name(), "buNone" | "buChar" | "buAutoNum")
        })?;

        match bullet_elem.tag_name().name() {
            "buNone" => Some(TextBullet::None),
            "buChar" => Some(TextBullet::Char {
                character: bullet_elem.attribute("char").unwrap_or("").to_string(),
                font,
                color,
                scheme_color,
                size_pct,
            }),
            "buAutoNum" => Some(TextBullet::AutoNum {
                auto_num_type: bullet_elem.attribute("type").unwrap_or("").to_string(),
                start_at: bullet_elem
                    .attribute("startAt")
                    .and_then(|v| v.parse().ok()),
                font,
                color,
                scheme_color,
                size_pct,
            }),
            _ => None,
        }
    }

    /// Read and parse `ppt/tableStyles.xml` — the `a:tblStyleLst` catalog
    /// slide tables reference through `a:tableStyleId` (ORM-07 ranked gap
    /// #5). A package without the part yields the empty default.
    pub fn parse_pptx_table_styles(&self, data: &[u8]) -> Result<PptxTableStyles> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP archive: {}", e),
        })?;

        let xml = match archive.by_name("ppt/tableStyles.xml") {
            Ok(mut file) => {
                let mut buf = String::new();
                Read::read_to_string(&mut file, &mut buf).map_err(|e| CoreError::Parse {
                    format: "ooxml".into(),
                    message: format!("Cannot read ppt/tableStyles.xml: {}", e),
                })?;
                buf
            }
            Err(_) => return Ok(PptxTableStyles::default()),
        };

        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid tableStyles.xml: {}", e),
        })?;

        let root = match doc
            .descendants()
            .find(|n| n.has_tag_name("tblStyleLst") && n.tag_name().namespace() == Some(Self::A_NS))
        {
            Some(root) => root,
            None => return Ok(PptxTableStyles::default()),
        };

        let mut styles = Vec::new();
        for style_node in root
            .children()
            .filter(|n| n.is_element() && n.has_tag_name("tblStyle"))
        {
            let part_of = |name: &str| -> Option<PptxTableStylePart> {
                style_node
                    .children()
                    .find(|n| n.is_element() && n.has_tag_name(name))
                    .map(|part| self.parse_pptx_table_style_part(&part))
            };

            styles.push(PptxTableStyle {
                style_id: style_node.attribute("styleId").unwrap_or("").to_string(),
                style_name: style_node.attribute("styleName").map(|s| s.to_string()),
                table_background: style_node
                    .children()
                    .find(|n| n.is_element() && n.has_tag_name("tblBg"))
                    .and_then(|bg| {
                        bg.descendants()
                            .find(|m| m.has_tag_name("srgbClr"))
                            .and_then(|m| m.attribute("val"))
                            .map(|s| s.to_string())
                    }),
                whole_table: part_of("wholeTbl"),
                first_row: part_of("firstRow"),
                first_col: part_of("firstCol"),
                last_row: part_of("lastRow"),
                last_col: part_of("lastCol"),
                band1_h: part_of("band1H"),
                band1_v: part_of("band1V"),
                band2_h: part_of("band2H"),
                band2_v: part_of("band2V"),
            });
        }

        Ok(PptxTableStyles {
            default_style_id: root.attribute("def").map(|s| s.to_string()),
            styles,
        })
    }

    /// Parse one named scope of a table style (`a:wholeTbl`, `a:firstRow`,
    /// `a:band1H`, ...): `a:tcBdr` borders + `a:fillRef`/`a:fontRef`.
    pub(crate) fn parse_pptx_table_style_part(&self, part: &roxmltree::Node) -> PptxTableStylePart {
        let mut borders = Vec::new();
        if let Some(tc_bdr) = part
            .children()
            .find(|n| n.is_element() && n.has_tag_name("tcBdr"))
        {
            for line in tc_bdr.children() {
                if !line.is_element() {
                    continue;
                }
                let name = line.tag_name().name().to_string();
                if !matches!(
                    name.as_str(),
                    "lnL" | "lnR" | "lnT" | "lnB" | "lnTlToBr" | "lnBlToTr"
                ) {
                    continue;
                }
                let fill = line.children().find(|n| n.has_tag_name("solidFill"));
                borders.push(PptxTableStyleBorder {
                    edge: name,
                    width: line.attribute("w").and_then(|v| v.parse().ok()),
                    dash: line
                        .children()
                        .find(|n| n.has_tag_name("prstDash"))
                        .and_then(|n| n.attribute("val"))
                        .map(|s| s.to_string()),
                    color: fill.and_then(|n| {
                        n.descendants()
                            .find(|m| m.has_tag_name("srgbClr"))
                            .and_then(|m| m.attribute("val"))
                            .map(|s| s.to_string())
                    }),
                    scheme_color: fill.and_then(|n| {
                        n.descendants()
                            .find(|m| m.has_tag_name("schemeClr"))
                            .and_then(|m| m.attribute("val"))
                            .map(|s| s.to_string())
                    }),
                });
            }
        }

        let style_ref_of = |name: &str| -> Option<PptxStyleReference> {
            part.children()
                .find(|n| n.is_element() && n.has_tag_name(name))
                .map(|ref_node| PptxStyleReference {
                    idx: ref_node.attribute("idx").unwrap_or("").to_string(),
                    color: ref_node
                        .descendants()
                        .find(|m| m.has_tag_name("srgbClr"))
                        .and_then(|m| m.attribute("val"))
                        .map(|s| s.to_string()),
                    scheme_color: ref_node
                        .descendants()
                        .find(|m| m.has_tag_name("schemeClr"))
                        .and_then(|m| m.attribute("val"))
                        .map(|s| s.to_string()),
                })
        };

        PptxTableStylePart {
            borders,
            fill_ref: style_ref_of("fillRef"),
            font_ref: style_ref_of("fontRef"),
        }
    }

    pub(crate) fn parse_pptx_transition(
        &self,
        slide_elem: roxmltree::Node,
    ) -> Option<SlideTransition> {
        let transition = slide_elem.descendants().find(|n| {
            n.has_tag_name("transition") && n.tag_name().namespace() == Some(Self::P_NS)
        })?;
        let dur_attr = transition
            .attribute("dur")
            .and_then(|v| v.parse::<f64>().ok());
        let adv_click = transition.attribute("advClick");
        let adv_tm = transition
            .attribute("advTm")
            .and_then(|v| v.parse::<f64>().ok());

        let effect = transition
            .children()
            .find(|c| c.is_element() && c.tag_name().namespace() == Some(Self::P_NS))
            .map(|c| {
                let name = c.tag_name().name();
                match name {
                    "fade" => TransitionEffect::Fade,
                    "push" => TransitionEffect::Push,
                    "wipe" => TransitionEffect::Wipe,
                    "split" => TransitionEffect::Split,
                    "reveal" => TransitionEffect::Reveal,
                    "checker" => TransitionEffect::Checker,
                    "zoom" => TransitionEffect::Zoom,
                    "morph" => TransitionEffect::Morph,
                    "circle" => TransitionEffect::Circle,
                    "uncover" => TransitionEffect::Uncover,
                    "cover" => TransitionEffect::Cover,
                    "flash" => TransitionEffect::Flash,
                    "random" => TransitionEffect::Random,
                    "shred" => TransitionEffect::Shred,
                    "wedge" => TransitionEffect::Wedge,
                    "wheel" => TransitionEffect::Wheel,
                    "flythrough" => TransitionEffect::Flythrough,
                    "excite" => TransitionEffect::Excite,
                    "dissolve" => TransitionEffect::Dissolve,
                    "newsflash" => TransitionEffect::Newsflash,
                    "bars" => TransitionEffect::Bars,
                    "contract" => TransitionEffect::Contract,
                    "rotate" => TransitionEffect::Rotate,
                    "blast" => TransitionEffect::Blast,
                    "center" => TransitionEffect::Center,
                    "shape" => TransitionEffect::Shape,
                    "zoomIn" => TransitionEffect::ZoomIn,
                    "zoomOut" => TransitionEffect::ZoomOut,
                    "coverIn" => TransitionEffect::CoverIn,
                    "coverUp" => TransitionEffect::CoverUp,
                    "coverLeft" => TransitionEffect::CoverLeft,
                    "coverRight" => TransitionEffect::CoverRight,
                    "pullIn" => TransitionEffect::PullIn,
                    "pullUp" => TransitionEffect::PullUp,
                    "pullLeft" => TransitionEffect::PullLeft,
                    "pullRight" => TransitionEffect::PullRight,
                    _ => TransitionEffect::None,
                }
            })
            .unwrap_or(TransitionEffect::None);

        Some(SlideTransition {
            effect,
            duration: dur_attr.map(|d| d / 1000.0).unwrap_or(1.0),
            advance_mode: if adv_click == Some("1") || adv_click.is_none() {
                AdvanceMode::Manual
            } else {
                AdvanceMode::Timed
            },
            advance_timing: adv_tm.map(|d| d / 1000.0).unwrap_or(0.0),
        })
    }

    pub(crate) fn parse_pptx_timing_raw(&self, xml: &str) -> Option<String> {
        let doc = XmlDoc::parse(xml).ok()?;
        let node = doc
            .descendants()
            .find(|n| n.has_tag_name("timing") && n.tag_name().namespace() == Some(Self::P_NS))?;
        let range = node.range();
        Some(xml[range.start..range.end].to_string())
    }

    /// Parse `<p:timing>` into `AnimationData` entries.
    pub(crate) fn parse_pptx_animations(&self, slide_elem: roxmltree::Node) -> Vec<AnimationData> {
        let mut anims = Vec::new();
        let timing = slide_elem
            .descendants()
            .find(|n| n.has_tag_name("timing") && n.tag_name().namespace() == Some(Self::P_NS));
        let timing = match timing {
            Some(t) => t,
            None => return anims,
        };

        // Walk only <p:cTn> elements that directly contain <p:tLst> (actual animation data).
        // This excludes the timing root (tmRoot) and intermediate grouping cTn elements.
        for ctn in timing.descendants().filter(|n| {
            let is_c_tn = n.has_tag_name("cTn") && n.tag_name().namespace() == Some(Self::P_NS);
            if !is_c_tn {
                return false;
            }
            n.children()
                .any(|ch| ch.has_tag_name("tLst") && ch.tag_name().namespace() == Some(Self::P_NS))
        }) {
            let id = ctn.attribute("id").unwrap_or("0").to_string();
            let dur_raw = ctn.attribute("dur").unwrap_or("0");
            let dur_sec = dur_raw
                .trim_end_matches("ms")
                .parse::<f64>()
                .ok()
                .map(|v| v / 1000.0)
                .unwrap_or(0.0);

            // Determine start type from condition trigger
            //   evt="onClick" → onClick
            //   evt="onBegin" + delay=0 → withPrevious
            //   evt="onBegin" + delay>0 → afterPrevious
            //   no <p:cond> → withPrevious (default for subsequent animations)
            let (start, cond_delay_ms) = ctn
                .descendants()
                .find(|n| n.has_tag_name("cond") && n.tag_name().namespace() == Some(Self::P_NS))
                .map(|c| {
                    let evt = c.attribute("evt").unwrap_or("");
                    let delay_str = c.attribute("delay").unwrap_or("0");
                    match evt {
                        "onClick" => ("onClick", delay_str.to_string()),
                        "onBegin" => {
                            if delay_str == "0" || delay_str.is_empty() {
                                ("withPrevious", delay_str.to_string())
                            } else {
                                ("afterPrevious", delay_str.to_string())
                            }
                        }
                        _ => ("onClick", delay_str.to_string()),
                    }
                })
                .unwrap_or(("withPrevious", "0".to_string()));
            let start = start.to_string();

            // Parse delay from cond attribute (already fetched above)
            let delay_sec = cond_delay_ms
                .trim_end_matches("ms")
                .parse::<f64>()
                .ok()
                .map(|v| v / 1000.0)
                .unwrap_or(0.0);

            // Extract target and effect from <p:effect>, <p:animEffect>, etc.
            let (target, effect) = self.extract_anim_target_and_effect(&ctn);

            // Derive animation category from the effect filter name.
            //   "fadeIn", "flyIn", "zoomIn", ... → "entrance"
            //   "fadeOut", "flyOut", "zoomOut", ... → "exit"
            //   "spin", "growShrink", other → "emphasis"
            let category = {
                let e = effect.trim();
                if e.ends_with("In") {
                    "entrance"
                } else if e.ends_with("Out") {
                    "exit"
                } else {
                    "emphasis"
                }
            };

            anims.push(AnimationData {
                id,
                effect,
                category: category.to_string(),
                target,
                start,
                duration: dur_sec,
                delay: delay_sec,
            });
        }
        anims
    }

    /// Extract target shape ID and effect name from a `<p:cTn>` animation node.
    pub(crate) fn extract_anim_target_and_effect(&self, ctn: &roxmltree::Node) -> (String, String) {
        // Check for <p:effect ref="..." filter="...">
        if let Some(effect) = ctn
            .descendants()
            .find(|n| n.has_tag_name("effect") && n.tag_name().namespace() == Some(Self::P_NS))
        {
            let target = effect.attribute("ref").unwrap_or("").to_string();
            let filter = effect.attribute("filter").unwrap_or("").to_string();
            return (target, filter);
        }
        // Check for <p:animEffect>
        if let Some(anim_effect) = ctn
            .descendants()
            .find(|n| n.has_tag_name("animEffect") && n.tag_name().namespace() == Some(Self::P_NS))
        {
            let target = anim_effect.attribute("ref").unwrap_or("").to_string();
            let transition = anim_effect
                .attribute("transition")
                .unwrap_or("")
                .to_string();
            return (target, transition);
        }
        (String::new(), String::new())
    }

    pub(crate) fn parse_pptx_shape_from_sp(&self, sp: &roxmltree::Node) -> Option<SlideShape> {
        // The shape id lives on its `p:cNvPr` child (ST_DrawingElementId);
        // fall back to an id attribute on the sp element itself for
        // hand-written XML.
        let id = sp
            .descendants()
            .find(|n| n.has_tag_name("cNvPr"))
            .and_then(|n| n.attribute("id"))
            .or_else(|| sp.attribute("id"))
            .unwrap_or("0")
            .to_string();

        // Detect shape type: ph (placeholder), sp (auto-shape/textbox)
        let is_placeholder = sp
            .descendants()
            .any(|n| n.has_tag_name("ph") && n.tag_name().namespace() == Some(Self::P_NS));

        let bounds = self.parse_pptx_bounds(sp);
        let text_body = self.parse_pptx_text_body(sp);
        let fill = self.parse_pptx_fill(sp);
        let effect = self.parse_pptx_effect_list(sp);

        if is_placeholder {
            let ph_type = sp
                .descendants()
                .find(|n| n.has_tag_name("ph"))
                .and_then(|n| n.attribute("type"))
                .unwrap_or("body")
                .to_string();
            Some(SlideShape::Placeholder(PlaceholderShape {
                id,
                bounds,
                placeholder_type: ph_type,
                text_body,
                fill,
                effect,
            }))
        } else {
            Some(SlideShape::TextBox(TextBoxShape {
                id,
                bounds,
                text_body: text_body.unwrap_or(TextBody {
                    paragraphs: Vec::new(),
                }),
                fill,
                effect,
            }))
        }
    }

    pub(crate) fn parse_pptx_table(&self, tbl: &roxmltree::Node) -> Option<TableShape> {
        let bounds = self.parse_pptx_bounds(tbl);

        let mut columns = Vec::new();
        let mut rows = Vec::new();

        // Parse grid columns <p:tblGrid><p:gridCol w="..."/>
        if let Some(grid) = tbl.children().find(|c| {
            c.is_element()
                && c.has_tag_name("tblGrid")
                && c.tag_name().namespace() == Some(Self::P_NS)
        }) {
            for col in grid.children() {
                if !col.is_element() {
                    continue;
                }
                if col.has_tag_name("gridCol") && col.tag_name().namespace() == Some(Self::P_NS) {
                    let width = col.attribute("w").and_then(|v| v.parse().ok()).unwrap_or(0);
                    columns.push(TableColumn { width });
                }
            }
        }

        // Parse rows <p:tr h="...">
        for tr in tbl.children() {
            if !tr.is_element() {
                continue;
            }
            if !tr.has_tag_name("tr") || tr.tag_name().namespace() != Some(Self::P_NS) {
                continue;
            }
            let height = tr.attribute("h").and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut cells = Vec::new();

            for tc in tr.children() {
                if !tc.is_element() {
                    continue;
                }
                if !tc.has_tag_name("tc") || tc.tag_name().namespace() != Some(Self::P_NS) {
                    continue;
                }

                // Parse cell text body <p:txBody> (or <a:txBody>)
                let text_body = self.parse_pptx_text_body(&tc).unwrap_or(TextBody {
                    paragraphs: Vec::new(),
                });

                // Parse cell properties for row/col span
                let row_span = tc.attribute("rowSpan").and_then(|v| v.parse().ok());
                let col_span = tc.attribute("gridSpan").and_then(|v| v.parse().ok());

                // Parse fill color from tcPr -> solidFill -> srgbClr
                let fill_color = tc
                    .descendants()
                    .find(|n| {
                        n.has_tag_name("srgbClr") && n.tag_name().namespace() == Some(Self::A_NS)
                    })
                    .and_then(|n| n.attribute("val"))
                    .map(|s| s.to_string());

                cells.push(TableCell {
                    text_body,
                    row_span,
                    col_span,
                    fill_color,
                });
            }

            rows.push(TableRow { height, cells });
        }

        let id = tbl.attribute("id").unwrap_or("0").to_string();
        Some(TableShape {
            id,
            bounds,
            columns,
            rows,
        })
    }

    pub(crate) fn parse_pptx_bounds(&self, sp: &roxmltree::Node) -> Bounds {
        // Find <a:xfrm> or <p:xfrm> with <a:off> and <a:ext>
        let xfrm = sp
            .descendants()
            .find(|n| n.has_tag_name("xfrm") && n.tag_name().namespace() == Some(Self::A_NS))
            .or_else(|| {
                sp.descendants().find(|n| {
                    n.has_tag_name("xfrm") && n.tag_name().namespace() == Some(Self::P_NS)
                })
            });

        let Some(xfrm) = xfrm else {
            return Bounds {
                x: 0,
                y: 0,
                cx: 0,
                cy: 0,
            };
        };

        let mut off = (0i64, 0i64);
        let mut ext = (0i64, 0i64);

        for child in xfrm.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            match local {
                "off" => {
                    off = (
                        child
                            .attribute("x")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0),
                        child
                            .attribute("y")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0),
                    );
                }
                "ext" => {
                    ext = (
                        child
                            .attribute("cx")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0),
                        child
                            .attribute("cy")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0),
                    );
                }
                _ => {}
            }
        }

        Bounds {
            x: off.0,
            y: off.1,
            cx: ext.0,
            cy: ext.1,
        }
    }

    pub(crate) fn parse_pptx_text_body(&self, sp: &roxmltree::Node) -> Option<TextBody> {
        let tx_body = sp
            .descendants()
            .find(|n| n.has_tag_name("txBody") && n.tag_name().namespace() == Some(Self::P_NS))
            .or_else(|| {
                sp.descendants().find(|n| {
                    n.has_tag_name("txBody") && n.tag_name().namespace() == Some(Self::A_NS)
                })
            });

        let tx_body = tx_body?;

        let mut paragraphs = Vec::new();

        // Process direct child <a:p> elements
        for p_node in tx_body.children() {
            if !p_node.is_element() {
                continue;
            }
            if !(p_node.has_tag_name("p") && p_node.tag_name().namespace() == Some(Self::A_NS)) {
                continue;
            }

            let mut runs = Vec::new();
            for r_node in p_node.children() {
                if !r_node.is_element() {
                    continue;
                }
                if r_node.has_tag_name("r") && r_node.tag_name().namespace() == Some(Self::A_NS) {
                    if let Some(run) = self.parse_pptx_run(r_node) {
                        runs.push(run);
                    }
                }
            }

            // Handle <a:br> (line break) as an empty run
            for r_node in p_node.children() {
                if !r_node.is_element() {
                    continue;
                }
                if r_node.has_tag_name("br") && r_node.tag_name().namespace() == Some(Self::A_NS) {
                    if runs.iter().any(|r: &DocxRun| r.text == "\n") {
                        continue;
                    }
                    runs.push(DocxRun {
                        footnote_rid: None,
                        image_rid: None,
                        image_width_emu: None,
                        image_height_emu: None,
                        text: "\n".to_string(),
                        ..Default::default()
                    });
                }
            }

            paragraphs.push(DocxParagraph {
                raw_flds: Vec::new(),
                fields: Vec::new(),
                style_id: None,
                properties: DocxParagraphProperties::default(),
                runs,
                section_properties: None,
                raw_ppr: None,
            });
        }

        if paragraphs.is_empty() {
            return None;
        }

        Some(TextBody { paragraphs })
    }

    pub(crate) fn parse_pptx_run(&self, r_node: roxmltree::Node) -> Option<DocxRun> {
        let mut text = String::new();
        let mut bold = false;
        let mut italic = false;
        let mut underline = None;
        let mut font_size = None;
        let mut font = None;
        let mut color = None;

        for child in r_node.children() {
            if !child.is_element() {
                // Run text comes only from <a:t> elements; stray text nodes
                // are just pretty-print indentation between children.
                continue;
            }
            match child.tag_name().name() {
                "t" => {
                    if let Some(t) = child.text() {
                        text.push_str(t);
                    }
                }
                "rPr" => {
                    bold = child.attribute("b").map(|v| v == "1").unwrap_or(false);
                    italic = child.attribute("i").map(|v| v == "1").unwrap_or(false);
                    // sz in centipoints (hundredths of a point)
                    font_size = child
                        .attribute("sz")
                        .and_then(|v| v.parse::<u32>().ok())
                        .map(|v| v / 100);
                    font = child
                        .children()
                        .find(|n| n.is_element() && n.has_tag_name("latin"))
                        .and_then(|n| n.attribute("typeface"))
                        .map(|s| s.to_string());
                    underline = child.attribute("u").map(|_| UnderlineType::Single);
                    color = child
                        .children()
                        .find(|n| {
                            n.is_element()
                                && (n.has_tag_name("solidFill") || n.has_tag_name("srgbClr"))
                        })
                        .and_then(|n| {
                            n.descendants()
                                .find(|m| m.has_tag_name("srgbClr"))
                                .and_then(|m| m.attribute("val"))
                                .map(|s| s.to_string())
                        });
                }
                _ => {}
            }
        }

        if text.is_empty() && !r_node.descendants().any(|n| n.has_tag_name("t")) {
            // Collect text from <a:t> descendants
            for t_node in r_node.descendants() {
                if t_node.has_tag_name("t") {
                    if let Some(t) = t_node.text() {
                        text.push_str(t);
                    }
                }
            }
        }

        if text.is_empty() {
            return None;
        }

        Some(DocxRun {
            footnote_rid: None,
            image_rid: None,
            text,
            bold,
            italic,
            underline,
            font_size,
            font,
            color,
            ..Default::default()
        })
    }

    pub(crate) fn parse_pptx_fill(&self, sp_elem: &roxmltree::Node) -> Option<Fill> {
        let sp_pr = sp_elem
            .descendants()
            .find(|n| n.has_tag_name("spPr") && n.tag_name().namespace() == Some(Self::A_NS))?;
        if let Some(grad) = sp_pr.descendants().find(|n| n.has_tag_name("gradFill")) {
            let kind = if grad.descendants().any(|n| n.has_tag_name("lin")) {
                GradientKind::Linear
            } else {
                GradientKind::Radial
            };
            let angle = grad
                .descendants()
                .find(|n| n.has_tag_name("lin"))
                .and_then(|n| n.attribute("ang"))
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| v / 60000.0)
                .unwrap_or(0.0);
            let stops: Vec<GradientStop> = grad
                .descendants()
                .filter(|n| n.has_tag_name("gs") && n.tag_name().namespace() == Some(Self::A_NS))
                .filter_map(|gs| {
                    let pos = gs.attribute("pos")?.parse::<f64>().ok()? / 1000.0;
                    let color = gs
                        .descendants()
                        .find(|n| n.has_tag_name("srgbClr"))
                        .and_then(|n| n.attribute("val"))?
                        .to_string();
                    Some(GradientStop {
                        position: pos,
                        color,
                    })
                })
                .collect();
            if !stops.is_empty() {
                return Some(Fill::Gradient(GradientFill { kind, stops, angle }));
            }
        }
        if let Some(solid) = sp_pr.descendants().find(|n| n.has_tag_name("solidFill")) {
            if let Some(color) = solid
                .descendants()
                .find(|n| n.has_tag_name("srgbClr"))
                .and_then(|n| n.attribute("val"))
            {
                return Some(Fill::Solid(format!("#{}", color)));
            }
        }
        None
    }

    pub(crate) fn parse_pptx_effect_list(&self, sp_elem: &roxmltree::Node) -> Option<EffectList> {
        let sp_pr = sp_elem
            .descendants()
            .find(|n| n.has_tag_name("spPr") && n.tag_name().namespace() == Some(Self::A_NS))?;
        let shadow = sp_pr
            .descendants()
            .find(|n| n.has_tag_name("outerShdw"))
            .map(|shdw| {
                let dx = shdw
                    .attribute("dx")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let dy = shdw
                    .attribute("dy")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let blur_radius = shdw
                    .attribute("blurRad")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let color = shdw
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|n| n.attribute("val"))
                    .unwrap_or("000000")
                    .to_string();
                let opacity = shdw
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|n| n.attribute("lastClr").or_else(|| n.attribute("alpha")))
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|a| a / 1000.0)
                    .unwrap_or(1.0);
                ShadowEffect {
                    dx,
                    dy,
                    blur_radius,
                    color,
                    opacity,
                }
            });
        let glow = sp_pr
            .descendants()
            .find(|n| n.has_tag_name("glow"))
            .map(|glow| {
                let radius = glow
                    .attribute("rad")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let color = glow
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|n| n.attribute("val"))
                    .unwrap_or("000000")
                    .to_string();
                let opacity = glow
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|n| n.attribute("lastClr").or_else(|| n.attribute("alpha")))
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|a| a / 1000.0)
                    .unwrap_or(1.0);
                GlowEffect {
                    radius,
                    color,
                    opacity,
                }
            });
        let reflection = sp_pr
            .descendants()
            .find(|n| n.has_tag_name("reflection"))
            .map(|refl| {
                let blur_radius = refl
                    .attribute("blurRad")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let start_opacity = refl
                    .attribute("stA")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|a| a / 1000.0)
                    .unwrap_or(1.0);
                let end_pos = refl
                    .attribute("pos")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|a| a / 1000.0)
                    .unwrap_or(0.0);
                let direction = if refl.attribute("dir") == Some("fade") {
                    ReflectionDirection::Fade
                } else {
                    ReflectionDirection::Mirror
                };
                ReflectionEffect {
                    blur_radius,
                    start_opacity,
                    end_pos,
                    direction,
                }
            });
        if shadow.is_some() || glow.is_some() || reflection.is_some() {
            Some(EffectList {
                shadow,
                glow,
                reflection,
            })
        } else {
            None
        }
    }

    pub(crate) fn parse_pptx_picture(&self, pic: &roxmltree::Node) -> Option<PictureShape> {
        let id = pic.attribute("id").unwrap_or("0").to_string();
        let name = pic
            .descendants()
            .find(|n| n.has_tag_name("cNvPr") && n.tag_name().namespace() == Some(Self::P_NS))
            .and_then(|n| n.attribute("name"))
            .unwrap_or("Picture")
            .to_string();

        let bounds = self.parse_pptx_bounds(pic);

        // Find image relationship reference
        let _blip_fill = pic.descendants().find(|n| {
            n.has_tag_name("blipFill")
                && (n.tag_name().namespace() == Some(Self::P_NS)
                    || n.tag_name().namespace() == Some(Self::A_NS))
        });

        let effect = self.parse_pptx_effect_list(pic);

        // Try to get image extension and data from relationship
        let (image_extension, image_data) = (String::new(), Vec::new());

        Some(PictureShape {
            id,
            bounds,
            name,
            image_extension,
            image_data,
            effect,
        })
    }

    pub(crate) fn parse_pptx_connector(&self, cxn: &roxmltree::Node) -> Option<ConnectorShape> {
        let bounds = self.parse_pptx_bounds(cxn);
        let id = cxn
            .descendants()
            .find(|n| n.has_tag_name("cNvPr"))?
            .attribute("id")
            .unwrap_or("0")
            .to_string();

        let prst = cxn
            .descendants()
            .find(|n| n.has_tag_name("prstGeom"))
            .and_then(|g| g.attribute("prst"))
            .unwrap_or("straightConnector1");
        let connector_type = ConnectorShapeType::from_name(prst);

        let line_width = cxn
            .descendants()
            .find(|n| n.has_tag_name("ln"))
            .and_then(|n| n.attribute("w"))
            .and_then(|v| v.parse::<i64>().ok());

        let has_end_arrow = cxn.descendants().any(|n| n.has_tag_name("headEnd"));
        let has_start_arrow = cxn.descendants().any(|n| n.has_tag_name("tailEnd"));
        let fill = self.parse_pptx_fill(cxn);
        let effect = self.parse_pptx_effect_list(cxn);

        Some(ConnectorShape {
            id,
            bounds,
            connector_type,
            line_width,
            has_start_arrow,
            has_end_arrow,
            fill,
            effect,
        })
    }

    /// P4-P01: Parse a SmartArt diagram from a `<p:graphicFrame>` element.
    pub(crate) fn parse_pptx_smartart(&self, frame: &roxmltree::Node) -> Option<SmartArtShape> {
        let bounds = self.parse_pptx_bounds(frame);
        let id = frame
            .descendants()
            .find(|n| n.has_tag_name("cNvPr"))?
            .attribute("id")
            .unwrap_or("0")
            .to_string();

        // Extract diagram type and layout from the graphic data
        let (diagram_type, data_layout) = frame
            .descendants()
            .find(|n| n.has_tag_name("graphicData"))
            .and_then(|gd| {
                let uri = gd.attribute("uri")?;
                // For SmartArt, the URI is typically the diagram namespace
                if uri.contains("diagram") {
                    // Get diagram type from chart or diagram properties
                    let mut diag_type = "SmartArt".to_string();
                    let mut layout = "".to_string();

                    // Try to find diagram-specific attributes
                    if gd.children().find(|c| c.has_tag_name("relIds")).is_some() {
                        // In a real SmartArt, we'd parse the diagram definition XML
                        // For now, we'll use placeholder values
                        diag_type = "SmartArt Diagram".to_string();
                        layout = "Default".to_string();
                    }

                    Some((diag_type, layout))
                } else {
                    None
                }
            })
            .unwrap_or(("SmartArt".to_string(), "Default".to_string()));

        Some(SmartArtShape {
            id,
            bounds,
            diagram_type,
            data_layout,
        })
    }

    pub(crate) fn parse_pptx_notes(
        &self,
        _archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        _slide_id: u32,
    ) -> Option<String> {
        // Notes parsing is a future enhancement — return None for now
        None
    }
}

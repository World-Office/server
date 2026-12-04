//! `ppt/*` - presentation, slides, shapes, groups, text bodies, table
//! styles (PresentationML + DrawingML shape emission).

use std::io::{Cursor, Write as IoWrite};

use wo_common::units;
use crate::model::*;
use crate::serializer::OoxmlSerializer;

use crate::serializer::escape_xml;


/// Escape special characters for XML text content.
/// Re-indent a serialized shape fragment (shape serializers emit at spTree
/// depth 0, i.e. a 4-space base indent) so it can be embedded inside a nested
/// `p:grpSp` at the given depth. Blank fragments lines are dropped.
pub(crate) fn indent_fragment(fragment: &str, prefix: &str) -> String {
    fragment
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| format!("\n{prefix}{line}"))
        .collect()
}

impl OoxmlSerializer {

    /// Serialize a PptxPresentation to PPTX bytes (ZIP archive).
    pub fn serialize_pptx(&self, pres: &PptxPresentation) -> Result<Vec<u8>, anyhow::Error> {
        let buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);

        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        // 1. [Content_Types].xml
        let content_types = self.build_pptx_content_types(pres);
        zip.start_file("[Content_Types].xml", options)?;
        zip.write_all(content_types.as_bytes())?;

        // 2. _rels/.rels
        let rels = self.build_pptx_root_rels();
        zip.start_file("_rels/.rels", options)?;
        zip.write_all(rels.as_bytes())?;

        // 3. ppt/presentation.xml
        let pres_xml = self.build_presentation_xml(pres);
        zip.start_file("ppt/presentation.xml", options)?;
        zip.write_all(pres_xml.as_bytes())?;

        // 4. ppt/_rels/presentation.xml.rels
        let pres_rels = self.build_pptx_pres_rels(pres);
        zip.start_file("ppt/_rels/presentation.xml.rels", options)?;
        zip.write_all(pres_rels.as_bytes())?;

        // 5. Each slide
        for (i, slide) in pres.slides.iter().enumerate() {
            let slide_path = format!("ppt/slides/slide{}.xml", i + 1);
            let slide_xml = self.build_slide_xml(slide);
            zip.start_file(&slide_path, options)?;
            zip.write_all(slide_xml.as_bytes())?;
        }

        // 6. ppt/theme/theme1.xml (if theme is set)
        if let Some(ref theme) = pres.theme {
            let theme_xml = self.build_theme_xml(theme);
            zip.start_file("ppt/theme/theme1.xml", options)?;
            zip.write_all(theme_xml.as_bytes())?;
        }

        // 7. ppt/slideMasters/slideMaster*.xml
        for (i, master) in pres.slide_masters.iter().enumerate() {
            let master_xml = self.build_slide_master_xml(master);
            let path = format!("ppt/slideMasters/slideMaster{}.xml", i + 1);
            zip.start_file(&path, options)?;
            zip.write_all(master_xml.as_bytes())?;
        }

        // 8. docProps/core.xml
        let core_xml = self.build_core_properties(&pres.core_properties);
        zip.start_file("docProps/core.xml", options)?;
        zip.write_all(core_xml.as_bytes())?;

        let result = zip.finish()?;
        Ok(result.into_inner())
    }

    pub(crate) fn build_pptx_content_types(&self, pres: &PptxPresentation) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>"#,
        );
        for i in 1..=pres.slides.len() {
            xml.push_str(&format!(
                r#"
  <Override PartName="/ppt/slides/slide{}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#,
                i
            ));
        }
        if pres.theme.is_some() {
            xml.push_str(r#"
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>"#);
        }
        for i in 1..=pres.slide_masters.len() {
            xml.push_str(&format!(
                r#"
  <Override PartName="/ppt/slideMasters/slideMaster{}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>"#,
                i
            ));
        }
        xml.push_str("\n</Types>");
        xml
    }

    pub(crate) fn build_pptx_root_rels(&self) -> String {
        String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
        )
    }

    pub(crate) fn build_pptx_pres_rels(&self, pres: &PptxPresentation) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        let mut rel_id = 1u32;
        for i in 1..=pres.slides.len() {
            xml.push_str(&format!(
                r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{}.xml"/>"#,
                rel_id, i
            ));
            rel_id += 1;
        }
        if pres.theme.is_some() {
            xml.push_str(&format!(
                r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#,
                rel_id
            ));
            rel_id += 1;
        }
        for i in 1..=pres.slide_masters.len() {
            xml.push_str(&format!(
                r#"
  <Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster{}.xml"/>"#,
                rel_id, i
            ));
            rel_id += 1;
        }
        xml.push_str("\n</Relationships>");
        xml
    }

    pub(crate) fn build_presentation_xml(&self, pres: &PptxPresentation) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        );

        // Slide size
        xml.push_str(&format!(
            r#"
  <p:sldSz cx="{}" cy="{}"/>"#,
            pres.slide_size.cx, pres.slide_size.cy
        ));

        // Slide ID list
        xml.push_str("\n  <p:sldIdLst>");
        for (i, slide) in pres.slides.iter().enumerate() {
            let mut attrs = format!(r#"id="{}" r:id="rId{}""#, slide.id, i + 1);
            if let Some(ref layout_id) = slide.layout_id {
                attrs.push_str(&format!(r#" sldLayoutId="{}""#, layout_id));
            }
            if let Some(ref master_id) = slide.master_id {
                attrs.push_str(&format!(r#" sldMasterId="{}""#, master_id));
            }
            xml.push_str(&format!(
                r#"
    <p:sldId {}/>"#,
                attrs
            ));
        }
        xml.push_str("\n  </p:sldIdLst>\n</p:presentation>");
        xml
    }

    /// Serialize a PPTX slide to its XML part (flat shapes only).
    pub fn build_slide_xml(&self, slide: &Slide) -> String {
        self.build_slide_xml_inner(slide, &[], &[])
    }

    /// Serialize a PPTX slide to its XML part, appending recursive
    /// `p:grpSp` group trees to the spTree after the flat shapes. Groups
    /// written here round-trip through `OoxmlParser::parse_pptx_groups`.
    pub fn build_slide_xml_with_groups(&self, slide: &Slide, groups: &[GroupShape]) -> String {
        self.build_slide_xml_inner(slide, groups, &[])
    }

    /// Serialize a PPTX slide to its XML part, emitting the rich
    /// `SlideTextBody` view (`a:bodyPr` layout + `a:buNone`/`a:buChar`/
    /// `a:buAutoNum` bullets) for every shape matched by id (ORM-07 gaps
    /// #4/#10). Bodies whose id matches no shape on the slide are ignored;
    /// unmatched shapes fall back to their flat text body. Rich bodies
    /// written here round-trip through `OoxmlParser::parse_pptx_text_bodies`.
    pub fn build_slide_xml_with_text_bodies(
        &self,
        slide: &Slide,
        bodies: &[SlideTextBody],
    ) -> String {
        self.build_slide_xml_inner(slide, &[], bodies)
    }

    pub(crate) fn build_slide_xml_inner(
        &self,
        slide: &Slide,
        groups: &[GroupShape],
        bodies: &[SlideTextBody],
    ) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
        );

        if let Some(ref layout_id) = slide.layout_id {
            xml.push_str(&format!(r#" sldLayoutId="{}""#, layout_id));
        }
        if let Some(ref master_id) = slide.master_id {
            xml.push_str(&format!(r#" sldMasterId="{}""#, master_id));
        }
        // F-302: slide names are user-visible (slide panel) — keep them on
        // round trip instead of falling back to the reader's "Slide N".
        if !slide.name.is_empty() {
            xml.push_str(&format!(r#" name="{}""#, escape_xml(&slide.name)));
        }
        xml.push('>');

        // spTree
        xml.push_str("\n  <p:spTree>");
        xml.push_str(
            r#"
    <p:nvGrpSpPr>
      <p:cNvPr id="1" name=""/>
      <p:cNvGrpSpPr/>
      <p:nvPr/>
    </p:nvGrpSpPr>
    <p:grpSpPr/>"#,
        );

        for shape in &slide.shapes {
            match shape {
                SlideShape::TextBox(tb) => {
                    self.serialize_textbox_shape(
                        &mut xml,
                        tb,
                        self.rich_text_body_for(bodies, &tb.id),
                    );
                }
                SlideShape::Placeholder(ph) => {
                    self.serialize_placeholder_shape(
                        &mut xml,
                        ph,
                        self.rich_text_body_for(bodies, &ph.id),
                    );
                }
                SlideShape::Picture(pic) => {
                    self.serialize_picture_shape(&mut xml, pic);
                }
                SlideShape::Table(table) => {
                    self.serialize_table_shape(&mut xml, table);
                }
                SlideShape::Connector(conn) => {
                    self.serialize_connector_shape(&mut xml, conn);
                }
                SlideShape::Chart(_chart) => {
                    // STUB for future implementation
                    xml.push_str(
                        r#"
    <p:graphicFrame>
      <p:nvGraphicFramePr>
        <p:cNvPr id="chart-stub" name="Chart"/>
        <p:cNvGraphicFramePr/>
        <p:nvPr/>
      </p:nvGraphicFramePr>
      <p:xfrm>
        <a:off x="0" y="0"/>
        <a:ext cx="0" cy="0"/>
      </p:xfrm>
      <a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
        <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
          <c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"/>
        </a:graphicData>
      </a:graphic>
    </p:graphicFrame>"#,
                    );
                }
                SlideShape::SmartArt(smartart) => {
                    // Serialize SmartArt diagram shape with actual diagram data
                    // SmartArt is represented as a graphicFrame with diagram data
                    xml.push_str(&format!(
                        r#"
    <p:graphicFrame>
      <p:nvGraphicFramePr>
        <p:cNvPr id="{}" name="{}"/>
        <p:cNvGraphicFramePr/>
        <p:nvPr/>
      </p:nvGraphicFramePr>
      <p:xfrm>
        <a:off x="{}" y="{}"/>
        <a:ext cx="{}" cy="{}"/>
      </p:xfrm>
      <a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
        <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram">
          <dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"/>
        </a:graphicData>
      </a:graphic>
    </p:graphicFrame>"#,
                        smartart.id,
                        escape_xml(&format!("SmartArt {}", smartart.diagram_type)),
                        smartart.bounds.x,
                        smartart.bounds.y,
                        smartart.bounds.cx,
                        smartart.bounds.cy
                    ));
                }
            }
        }

        // Recursive p:grpSp group trees (ORM-07 gap #1) — after the flat
        // shapes, in document order.
        for group in groups {
            let frag = self.serialize_group_shape_inner(group, 0);
            xml.push_str(&frag);
        }

        xml.push_str("\n  </p:spTree>");

        // Transition
        if let Some(trans) = &slide.transition {
            if trans.effect != TransitionEffect::None {
                let effect_name = match trans.effect {
                    TransitionEffect::None => "",
                    TransitionEffect::Fade => "p:fade",
                    TransitionEffect::Push => "p:push",
                    TransitionEffect::Wipe => "p:wipe",
                    TransitionEffect::Split => "p:split",
                    TransitionEffect::Reveal => "p:reveal",
                    TransitionEffect::Checker => "p:checker",
                    TransitionEffect::Zoom => "p:zoom",
                    TransitionEffect::Morph => "p:morph",
                    TransitionEffect::Circle => "p:circle",
                    TransitionEffect::Uncover => "p:uncover",
                    TransitionEffect::Cover => "p:cover",
                    TransitionEffect::Flash => "p:flash",
                    TransitionEffect::Random => "p:random",
                    TransitionEffect::Shred => "p:shred",
                    TransitionEffect::Wedge => "p:wedge",
                    TransitionEffect::Wheel => "p:wheel",
                    TransitionEffect::Flythrough => "p:flyThrough",
                    TransitionEffect::Excite => "p:excite",
                    TransitionEffect::Dissolve => "p:dissolve",
                    TransitionEffect::Newsflash => "p:newsflash",
                    TransitionEffect::Bars => "p:bars",
                    TransitionEffect::Contract => "p:contract",
                    TransitionEffect::Rotate => "p:rotate",
                    TransitionEffect::Blast => "p:blast",
                    TransitionEffect::Center => "p:center",
                    TransitionEffect::Shape => "p:shape",
                    TransitionEffect::ZoomIn => "p:zoomIn",
                    TransitionEffect::ZoomOut => "p:zoomOut",
                    TransitionEffect::CoverIn => "p:coverIn",
                    TransitionEffect::CoverUp => "p:coverUp",
                    TransitionEffect::CoverLeft => "p:coverLeft",
                    TransitionEffect::CoverRight => "p:coverRight",
                    TransitionEffect::PullIn => "p:pullIn",
                    TransitionEffect::PullUp => "p:pullUp",
                    TransitionEffect::PullLeft => "p:pullLeft",
                    TransitionEffect::PullRight => "p:pullRight",
                };
                let dur_ms = (trans.duration * 1000.0) as u64;
                let adv_click = if trans.advance_mode == AdvanceMode::Manual {
                    "1"
                } else {
                    "0"
                };
                xml.push_str(&format!(
                    r#"
  <p:transition dur="{}" advClick="{}""#,
                    dur_ms, adv_click,
                ));
                if trans.advance_timing > 0.0 {
                    let adv_tm_ms = (trans.advance_timing * 1000.0) as u64;
                    xml.push_str(&format!(r#" advTm="{}""#, adv_tm_ms));
                }
                xml.push_str(&format!(
                    r#">
    <{}/>
  </p:transition>"#,
                    effect_name
                ));
            }
        }

        // Timing (animations)
        if !slide.animations.is_empty() {
            xml.push_str(
                r#"
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"/>
      </p:par>
    </p:tnLst>"#,
            );
            for anim in &slide.animations {
                let anim_dur = (anim.duration * 1000.0) as u64;
                let anim_delay = (anim.delay * 1000.0) as u64;
                // Map start type to OOXML cond evt attribute
                //   "onClick" → evt="onClick", delay=0
                //   "withPrevious" → evt="onBegin", delay=0
                //   "afterPrevious" → evt="onBegin", delay=<delay_ms>
                //   default → evt="onClick", delay=0
                let evt_attr = match anim.start.as_str() {
                    "withPrevious" => "onBegin",
                    "afterPrevious" => "onBegin",
                    _ => "onClick",
                };
                let mut xml_anim = format!(
                    r#"    <p:childTnLst>
      <p:par>
        <p:cTn id="{}" dur="{}" restart="always">
          <p:stCondLst>
            <p:cond evt="{}" delay="{}"/>
          </p:stCondLst>
"#,
                    anim.id, anim_dur, evt_attr, anim_delay,
                );
                if anim.target.is_empty() && anim.effect.is_empty() {
                    xml_anim.push_str("          <p:effect/>\n");
                } else {
                    xml_anim.push_str(&format!(
                        "          <p:effect ref=\"{}\" filter=\"{}\"/>\n",
                        anim.target, anim.effect,
                    ));
                }
                xml_anim.push_str(
                    "        </p:cTn>
      </p:par>
    </p:childTnLst>",
                );
                xml.push_str(&xml_anim);
            }
            xml.push_str("\n  </p:timing>");
        } else if let Some(timing_raw) = &slide.timing_raw {
            xml.push_str(&format!("\n  {}", timing_raw));
        }

        xml.push_str("\n</p:sld>");
        xml
    }

    pub(crate) fn serialize_fill(&self, xml: &mut String, fill: &Option<Fill>) {
        if let Some(ref f) = fill {
            match f {
                Fill::Solid(color) => {
                    let c = color.trim_start_matches('#');
                    xml.push_str(&format!(
                        r#"
        <a:solidFill>
          <a:srgbClr val="{}"/>
        </a:solidFill>"#,
                        c
                    ));
                }
                Fill::Gradient(grad) => {
                    xml.push_str(
                        r#"
        <a:gradFill>"#,
                    );
                    if matches!(grad.kind, GradientKind::Linear) {
                        let ang = (grad.angle * 60000.0) as i64;
                        xml.push_str(&format!(
                            r#"
          <a:lin ang="{}" scaled="0"/>"#,
                            ang
                        ));
                    } else {
                        xml.push_str(
                            r#"
          <a:path path="circle">
            <a:fillToRect l="50000" t="50000" r="50000" b="50000"/>
          </a:path>"#,
                        );
                    }
                    xml.push_str(
                        r#"
          <a:gsLst>"#,
                    );
                    for stop in &grad.stops {
                        let pos = (stop.position * 1000.0) as i64;
                        let c = stop.color.trim_start_matches('#');
                        xml.push_str(&format!(
                            r#"
            <a:gs pos="{}">
              <a:srgbClr val="{}"/>
            </a:gs>"#,
                            pos, c,
                        ));
                    }
                    xml.push_str(
                        r#"
          </a:gsLst>
        </a:gradFill>"#,
                    );
                }
            }
        }
    }

    pub(crate) fn serialize_effect_list(&self, xml: &mut String, effect: &Option<EffectList>) {
        if let Some(ref el) = effect {
            xml.push_str("\n        <a:effectLst>");
            if let Some(ref shadow) = el.shadow {
                let c = shadow.color.trim_start_matches('#');
                let alpha = (shadow.opacity * 1000.0) as i64;
                xml.push_str(&format!(
                    r#"
		  <a:outerShdw blurRad="{}" dx="{}" dy="{}" algn="tl">
			<a:srgbClr val="{}">
			  <a:alpha val="{}"/>
			</a:srgbClr>
		  </a:outerShdw>"#,
                    shadow.blur_radius, shadow.dx, shadow.dy, c, alpha,
                ));
            }
            if let Some(ref glow) = el.glow {
                let c = glow.color.trim_start_matches('#');
                let alpha = (glow.opacity * 1000.0) as i64;
                xml.push_str(&format!(
                    r#"
		  <a:glow rad="{}">
			<a:srgbClr val="{}">
			  <a:alpha val="{}"/>
			</a:srgbClr>
		  </a:glow>"#,
                    glow.radius, c, alpha,
                ));
            }
            if let Some(ref refl) = el.reflection {
                let alpha = (refl.start_opacity * 1000.0) as i64;
                let pos = (refl.end_pos * 1000.0) as i64;
                let dir = if refl.direction == ReflectionDirection::Fade {
                    "fade"
                } else {
                    "mirror"
                };
                xml.push_str(&format!(
                    r#"
		  <a:reflection blurRad="{}" stA="{}" pos="{}" dir="{}"/>"#,
                    refl.blur_radius, alpha, pos, dir,
                ));
            }
            xml.push_str("\n        </a:effectLst>");
        }
    }

    pub(crate) fn serialize_textbox_shape(
        &self,
        xml: &mut String,
        tb: &TextBoxShape,
        rich_body: Option<&SlideTextBody>,
    ) {
        xml.push_str(&format!(
            r#"
    <p:sp>
      <p:nvSpPr>
        <p:cNvPr id="{}" name="TextBox"/>
        <p:nvPr/>
      </p:nvSpPr>
      <p:spPr>
        <a:xfrm>
          <a:off x="{}" y="{}"/>
          <a:ext cx="{}" cy="{}"/>
        </a:xfrm>"#,
            tb.id, tb.bounds.x, tb.bounds.y, tb.bounds.cx, tb.bounds.cy,
        ));
        self.serialize_fill(xml, &tb.fill);
        self.serialize_effect_list(xml, &tb.effect);
        xml.push_str(
            r#"
      </p:spPr>"#,
        );
        match rich_body {
            Some(body) => self.serialize_slide_text_body(xml, body),
            None => self.serialize_text_body(xml, &tb.text_body),
        }
        xml.push_str("\n    </p:sp>");
    }

    pub(crate) fn serialize_placeholder_shape(
        &self,
        xml: &mut String,
        ph: &PlaceholderShape,
        rich_body: Option<&SlideTextBody>,
    ) {
        xml.push_str(&format!(
            r#"
    <p:sp>
      <p:nvSpPr>
        <p:cNvPr id="{}" name="Placeholder"/>
        <p:nvPr>
          <p:ph type="{}"/>
        </p:nvPr>
      </p:nvSpPr>
      <p:spPr>
        <a:xfrm>
          <a:off x="{}" y="{}"/>
          <a:ext cx="{}" cy="{}"/>
        </a:xfrm>"#,
            ph.id, ph.placeholder_type, ph.bounds.x, ph.bounds.y, ph.bounds.cx, ph.bounds.cy,
        ));
        self.serialize_fill(xml, &ph.fill);
        self.serialize_effect_list(xml, &ph.effect);
        xml.push_str(
            r#"
      </p:spPr>"#,
        );
        if let Some(ref tb) = ph.text_body {
            match rich_body {
                Some(body) => self.serialize_slide_text_body(xml, body),
                None => self.serialize_text_body(xml, tb),
            }
        }
        xml.push_str("\n    </p:sp>");
    }

    pub(crate) fn serialize_picture_shape(&self, xml: &mut String, pic: &PictureShape) {
        xml.push_str(&format!(
            r#"
    <p:pic>
      <p:nvPicPr>
        <p:cNvPr id="{}" name="{}"/>
        <p:nvPr/>
      </p:nvPicPr>
      <p:blipFill/>
      <p:spPr>
        <a:xfrm>
          <a:off x="{}" y="{}"/>
          <a:ext cx="{}" cy="{}"/>
        </a:xfrm>"#,
            pic.id, pic.name, pic.bounds.x, pic.bounds.y, pic.bounds.cx, pic.bounds.cy,
        ));
        self.serialize_effect_list(xml, &pic.effect);
        xml.push_str(
            r#"
      </p:spPr>
    </p:pic>"#,
        );
    }

    pub(crate) fn serialize_table_shape(&self, xml: &mut String, table: &TableShape) {
        xml.push_str(&format!(
            r#"
    <p:tbl>
      <p:spPr>
        <a:xfrm>
          <a:off x="{}" y="{}"/>
          <a:ext cx="{}" cy="{}"/>
        </a:xfrm>
      </p:spPr>
      <p:tblGrid>"#,
            table.bounds.x, table.bounds.y, table.bounds.cx, table.bounds.cy,
        ));
        for col in &table.columns {
            xml.push_str(&format!(
                r#"
        <p:gridCol w="{}"/>"#,
                col.width,
            ));
        }
        xml.push_str(
            r#"
      </p:tblGrid>"#,
        );

        for row in &table.rows {
            xml.push_str(&format!(
                r#"
      <p:tr h="{}">"#,
                row.height,
            ));
            for cell in &row.cells {
                xml.push_str(
                    r#"
        <p:tc>"#,
                );
                // Cell text body
                xml.push_str(
                    r#"
          <p:txBody>
            <a:bodyPr/>
            <a:lstStyle/>"#,
                );
                if cell.text_body.paragraphs.is_empty() {
                    xml.push_str(
                        r#"
            <a:p/>"#,
                    );
                } else {
                    for para in &cell.text_body.paragraphs {
                        xml.push_str(
                            r#"
            <a:p>"#,
                        );
                        for run in &para.runs {
                            if run.text == "\n" {
                                xml.push_str(
                                    r#"
              <a:br/>"#,
                                );
                            } else {
                                xml.push_str(&format!(
                                    r#"
              <a:r>
                <a:t xml:space="preserve">{}</a:t>
              </a:r>"#,
                                    // Escape XML special chars
                                    run.text
                                        .replace('&', "&amp;")
                                        .replace('<', "&lt;")
                                        .replace('>', "&gt;")
                                        .replace('"', "&quot;")
                                ));
                            }
                        }
                        xml.push_str(
                            r#"
            </a:p>"#,
                        );
                    }
                }
                xml.push_str(
                    r#"
          </p:txBody>"#,
                );

                // Cell properties
                let mut cell_props = String::new();
                if let Some(ref fill) = cell.fill_color {
                    cell_props.push_str(&format!(
                        r#"
            <a:solidFill>
              <a:srgbClr val="{}"/>
            </a:solidFill>"#,
                        fill,
                    ));
                }
                if let Some(rs) = cell.row_span {
                    cell_props.push_str(&format!(r#" rowSpan="{}""#, rs));
                }
                if let Some(cs) = cell.col_span {
                    cell_props.push_str(&format!(r#" gridSpan="{}""#, cs));
                }
                if cell_props.is_empty() {
                    xml.push_str(
                        r#"
          <p:tcPr/>"#,
                    );
                } else {
                    // Determine if we have inline properties or attributes
                    if cell.row_span.is_some() || cell.col_span.is_some() {
                        if let Some(fill_color) = &cell.fill_color {
                            xml.push_str(&format!(
                                r#"
          <p:tcPr>
            <a:solidFill>
              <a:srgbClr val="{}"/>
            </a:solidFill>
          </p:tcPr>"#,
                                fill_color,
                            ));
                        } else {
                            xml.push_str(
                                r#"
          <p:tcPr/>"#,
                            );
                        }
                    } else if let Some(fill_color) = &cell.fill_color {
                        xml.push_str(&format!(
                            r#"
          <p:tcPr>
            <a:solidFill>
              <a:srgbClr val="{}"/>
            </a:solidFill>
          </p:tcPr>"#,
                            fill_color,
                        ));
                    }
                }
                xml.push_str(
                    r#"
        </p:tc>"#,
                );
            }
            xml.push_str(
                r#"
      </p:tr>"#,
            );
        }
        xml.push_str(
            r#"
    </p:tbl>"#,
        );
    }

    pub(crate) fn serialize_connector_shape(&self, xml: &mut String, conn: &ConnectorShape) {
        let prst = conn.connector_type.to_string();
        xml.push_str(&format!(
            r#"
    <p:cxnSp>
      <p:nvCxnSpPr>
        <p:cNvPr id="{}" name="Connector"/>
        <p:cNvCxnSpPr/>
        <p:nvPr/>
      </p:nvCxnSpPr>
      <p:spPr>
        <a:xfrm>
          <a:off x="{}" y="{}"/>
          <a:ext cx="{}" cy="{}"/>
        </a:xfrm>
        <a:prstGeom prst="{}"/>
        <a:ln w="{}">"#,
            conn.id,
            conn.bounds.x,
            conn.bounds.y,
            conn.bounds.cx,
            conn.bounds.cy,
            prst,
            conn.line_width.unwrap_or(units::EMU_PER_PT / 2),
        ));
        if conn.has_start_arrow {
            xml.push_str(
                r#"
          <a:tailEnd type="triangle"/>"#,
            );
        }
        if conn.has_end_arrow {
            xml.push_str(
                r#"
          <a:headEnd type="triangle"/>"#,
            );
        }
        xml.push_str(
            r#"
        </a:ln>"#,
        );
        self.serialize_fill(xml, &conn.fill);
        self.serialize_effect_list(xml, &conn.effect);
        xml.push_str(
            r#"
      </p:spPr>
    </p:cxnSp>"#,
        );
    }

    /// Serialize a recursive group shape (`p:grpSp` with `nvGrpSpPr` +
    /// `p:grpSpPr` carrying the `a:xfrm` child-space mapping) to an spTree
    /// fragment. Nested groups recurse with deeper indentation.
    pub fn serialize_group_shape_xml(&self, group: &GroupShape) -> String {
        self.serialize_group_shape_inner(group, 0)
    }

    /// Serialize `ppt/tableStyles.xml` (the `a:tblStyleLst` catalog) from the
    /// typed `PptxTableStyles` model (ORM-07 ranked gap #5). Output
    /// round-trips through `OoxmlParser::parse_pptx_table_styles`.
    pub fn serialize_pptx_table_styles(&self, styles: &PptxTableStyles) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
        );
        if let Some(ref def) = styles.default_style_id {
            xml.push_str(&format!(" def=\"{}\"", escape_xml(def)));
        }
        xml.push('>');

        for style in &styles.styles {
            xml.push_str(&format!(
                "\n  <a:tblStyle styleId=\"{}\"",
                escape_xml(&style.style_id)
            ));
            if let Some(ref name) = style.style_name {
                xml.push_str(&format!(" styleName=\"{}\"", escape_xml(name)));
            }
            xml.push('>');

            if let Some(ref bg) = style.table_background {
                xml.push_str(&format!(
                    "\n    <a:tblBg><a:fill><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:fill></a:tblBg>",
                    escape_xml(bg)
                ));
            }

            // (element name, scope part) in schema order.
            let scopes = [
                ("a:wholeTbl", style.whole_table.as_ref()),
                ("a:firstRow", style.first_row.as_ref()),
                ("a:firstCol", style.first_col.as_ref()),
                ("a:lastRow", style.last_row.as_ref()),
                ("a:lastCol", style.last_col.as_ref()),
                ("a:band1H", style.band1_h.as_ref()),
                ("a:band1V", style.band1_v.as_ref()),
                ("a:band2H", style.band2_h.as_ref()),
                ("a:band2V", style.band2_v.as_ref()),
            ];
            for (name, part) in scopes {
                let Some(part) = part else {
                    continue;
                };
                xml.push_str(&format!("\n    <{}>", name));
                if !part.borders.is_empty() {
                    xml.push_str("\n      <a:tcBdr>");
                    for border in &part.borders {
                        xml.push_str(&format!("\n        <a:{}", escape_xml(&border.edge)));
                        if let Some(w) = border.width {
                            xml.push_str(&format!(" w=\"{}\"", w));
                        }
                        xml.push('>');
                        let fill_color = match (&border.color, &border.scheme_color) {
                            (Some(c), _) => format!("<a:srgbClr val=\"{}\"/>", escape_xml(c)),
                            (None, Some(c)) => format!("<a:schemeClr val=\"{}\"/>", escape_xml(c)),
                            (None, None) => String::new(),
                        };
                        if !fill_color.is_empty() {
                            xml.push_str(&format!(
                                "\n          <a:solidFill>{}</a:solidFill>",
                                fill_color
                            ));
                        }
                        if let Some(ref dash) = border.dash {
                            xml.push_str(&format!(
                                "\n          <a:prstDash val=\"{}\"/>",
                                escape_xml(dash)
                            ));
                        }
                        xml.push_str(&format!("\n        </a:{}>", escape_xml(&border.edge)));
                    }
                    xml.push_str("\n      </a:tcBdr>");
                }
                for (ref_name, style_ref) in [
                    ("a:fillRef", part.fill_ref.as_ref()),
                    ("a:fontRef", part.font_ref.as_ref()),
                ] {
                    let Some(style_ref) = style_ref else {
                        continue;
                    };
                    xml.push_str(&format!(
                        "\n      <{} idx=\"{}\">",
                        ref_name,
                        escape_xml(&style_ref.idx)
                    ));
                    match (&style_ref.color, &style_ref.scheme_color) {
                        (Some(c), _) => {
                            xml.push_str(&format!("<a:srgbClr val=\"{}\"/>", escape_xml(c)))
                        }
                        (None, Some(c)) => {
                            xml.push_str(&format!("<a:schemeClr val=\"{}\"/>", escape_xml(c)))
                        }
                        (None, None) => {}
                    }
                    xml.push_str(&format!("</{}>", ref_name));
                }
                xml.push_str(&format!("\n    </{}>", name));
            }
            xml.push_str("\n  </a:tblStyle>");
        }

        xml.push_str("\n</a:tblStyleLst>");
        xml
    }

    pub(crate) fn serialize_group_shape_inner(&self, group: &GroupShape, depth: usize) -> String {
        let i = "    ".repeat(depth + 1); // shape-level indent (4 spaces at depth 0)
        let c = "    ".repeat(depth + 2); // child-element indent
        let t = &group.transform;
        let mut xml = String::new();
        xml.push_str(&format!(
            "\n{i}<p:grpSp>\n{i}  <p:nvGrpSpPr>\n{c}  <p:cNvPr id=\"{}\" name=\"{}\"/>\n{c}  <p:cNvGrpSpPr/>\n{c}  <p:nvPr/>\n{i}  </p:nvGrpSpPr>\n{i}  <p:grpSpPr>\n{i}    <a:xfrm>\n{c}    <a:off x=\"{}\" y=\"{}\"/>\n{c}    <a:ext cx=\"{}\" cy=\"{}\"/>",
            group.id,
            escape_xml(&group.name),
            t.bounds.x,
            t.bounds.y,
            t.bounds.cx,
            t.bounds.cy,
        ));
        // Keep the child coordinate space explicit so children keep their
        // geometry on re-parse: explicit chOff/chExt when parsed, else the
        // computed child bounds union, else the group bounds (OOXML default).
        let ((chx, chy), (chcx, chcy)) = group.effective_child_space();
        xml.push_str(&format!(
            "\n{c}    <a:chOff x=\"{chx}\" y=\"{chy}\"/>\n{c}    <a:chExt cx=\"{chcx}\" cy=\"{chcy}\"/>"
        ));
        xml.push_str(&format!("\n{i}    </a:xfrm>\n{i}  </p:grpSpPr>"));

        for child in &group.children {
            match child {
                GroupChild::Shape(shape) => {
                    let mut frag = String::new();
                    match shape {
                        SlideShape::TextBox(tb) => {
                            self.serialize_textbox_shape(&mut frag, tb, None)
                        }
                        SlideShape::Placeholder(ph) => {
                            self.serialize_placeholder_shape(&mut frag, ph, None)
                        }
                        SlideShape::Picture(pic) => self.serialize_picture_shape(&mut frag, pic),
                        SlideShape::Table(table) => self.serialize_table_shape(&mut frag, table),
                        SlideShape::Connector(conn) => {
                            self.serialize_connector_shape(&mut frag, conn)
                        }
                        SlideShape::Chart(_) | SlideShape::SmartArt(_) => {
                            // graphicFrame stubs are not modeled inside groups yet.
                        }
                    }
                    xml.push_str(&indent_fragment(&frag, &i));
                }
                GroupChild::Group(nested) => {
                    xml.push_str(&self.serialize_group_shape_inner(nested, depth + 1));
                }
            }
        }
        xml.push_str(&format!("\n{i}</p:grpSp>"));
        xml
    }

    /// Rich slide text body (`SlideTextBody`) matching a shape id, if any.
    pub(crate) fn rich_text_body_for<'a>(
        &self,
        bodies: &'a [SlideTextBody],
        id: &str,
    ) -> Option<&'a SlideTextBody> {
        bodies.iter().find(|b| b.shape_id == id)
    }

    pub(crate) fn serialize_text_body(&self, xml: &mut String, tb: &TextBody) {
        // Lift the flat word-model body into the rich slide view (no bodyPr,
        // no bullets) so both paths emit identical DrawingML.
        let body = SlideTextBody {
            shape_id: String::new(),
            body_pr: None,
            paragraphs: tb
                .paragraphs
                .iter()
                .map(|p| SlideParagraph {
                    paragraph: p.clone(),
                    bullet: None,
                })
                .collect(),
        };
        self.serialize_slide_text_body(xml, &body);
    }

    /// Emit a `p:txBody` from the rich slide model: `a:bodyPr` (layout +
    /// autofit choice) and bullet-aware `a:p` paragraphs
    /// (`a:buNone`/`a:buChar`/`a:buAutoNum` in `a:pPr`). The flat fallback
    /// path produces the same output as before: empty `<a:bodyPr/>`, no
    /// `a:pPr`.
    pub(crate) fn serialize_slide_text_body(&self, xml: &mut String, body: &SlideTextBody) {
        xml.push_str("\n      <p:txBody>");
        match &body.body_pr {
            Some(bp) => {
                xml.push_str("\n        <a:bodyPr");
                if bp.rtl_columns == Some(true) {
                    xml.push_str(" rtlCol=\"1\"");
                }
                if bp.anchor_centered == Some(true) {
                    xml.push_str(" anchorCtr=\"1\"");
                }
                if let Some(ref v) = bp.vert {
                    xml.push_str(&format!(" vert=\"{}\"", escape_xml(v)));
                }
                if let Some(v) = bp.left_inset {
                    xml.push_str(&format!(" lIns=\"{}\"", v));
                }
                if let Some(v) = bp.top_inset {
                    xml.push_str(&format!(" tIns=\"{}\"", v));
                }
                if let Some(v) = bp.right_inset {
                    xml.push_str(&format!(" rIns=\"{}\"", v));
                }
                if let Some(v) = bp.bottom_inset {
                    xml.push_str(&format!(" bIns=\"{}\"", v));
                }
                if let Some(v) = bp.num_columns {
                    xml.push_str(&format!(" numCol=\"{}\"", v));
                }
                if let Some(v) = bp.column_spacing {
                    xml.push_str(&format!(" spcCol=\"{}\"", v));
                }
                if let Some(ref v) = bp.wrap {
                    xml.push_str(&format!(" wrap=\"{}\"", escape_xml(v)));
                }
                if let Some(ref v) = bp.anchor {
                    xml.push_str(&format!(" anchor=\"{}\"", escape_xml(v)));
                }
                match &bp.autofit {
                    None => xml.push_str("/>"),
                    Some(SlideTextFit::None) => {
                        xml.push_str(">\n          <a:noAutofit/>\n        </a:bodyPr>");
                    }
                    Some(SlideTextFit::NormAutofit {
                        font_scale,
                        line_space_reduction,
                    }) => {
                        xml.push_str(">\n          <a:normAutofit");
                        if let Some(v) = font_scale {
                            xml.push_str(&format!(" fontScale=\"{}\"", v));
                        }
                        if let Some(v) = line_space_reduction {
                            xml.push_str(&format!(" lnSpcReduction=\"{}\"", v));
                        }
                        xml.push_str("/>\n        </a:bodyPr>");
                    }
                    Some(SlideTextFit::ShapeAutofit) => {
                        xml.push_str(">\n          <a:spAutoFit/>\n        </a:bodyPr>");
                    }
                }
            }
            None => xml.push_str("\n        <a:bodyPr/>"),
        }
        xml.push_str("\n        <a:lstStyle/>");

        for para in &body.paragraphs {
            xml.push_str("\n        <a:p>");
            if let Some(bullet) = &para.bullet {
                self.serialize_bullet_ppr(xml, bullet);
            }
            for run in &para.paragraph.runs {
                if run.text == "\n" {
                    xml.push_str("\n          <a:br/>");
                    continue;
                }
                xml.push_str("\n          <a:r>");
                let has_rpr = run.bold
                    || run.italic
                    || run.underline.is_some()
                    || run.font_size.is_some()
                    || run.font.is_some()
                    || run.color.is_some();
                if has_rpr {
                    xml.push_str("\n            <a:rPr");
                    if run.bold {
                        xml.push_str(" b=\"1\"");
                    }
                    if run.italic {
                        xml.push_str(" i=\"1\"");
                    }
                    if let Some(sz) = run.font_size {
                        xml.push_str(&format!(" sz=\"{}\"", sz * 100));
                    }
                    if let Some(ref u) = run.underline {
                        let val = match u {
                            UnderlineType::Single => "sng",
                            _ => "sng",
                        };
                        xml.push_str(&format!(" u=\"{}\"", val));
                    }
                    if let Some(ref f) = run.font {
                        xml.push_str(&format!(
                            "><a:latin typeface=\"{}\"/></a:rPr>",
                            escape_xml(f)
                        ));
                    } else {
                        xml.push_str("/>");
                    }
                }
                xml.push_str(&format!(
                    "\n            <a:t>{}</a:t>",
                    escape_xml(&run.text)
                ));
                xml.push_str("\n          </a:r>");
            }
            xml.push_str("\n        </a:p>");
        }
        xml.push_str("\n      </p:txBody>");
    }

    /// Emit the `a:pPr` carrying a paragraph bullet. Helper elements come in
    /// schema order (buClr → buSzPct → buFont) before the bullet choice.
    pub(crate) fn serialize_bullet_ppr(&self, xml: &mut String, bullet: &TextBullet) {
        xml.push_str("\n          <a:pPr>");
        let color = match bullet {
            TextBullet::None => None,
            TextBullet::Char {
                color,
                scheme_color,
                ..
            }
            | TextBullet::AutoNum {
                color,
                scheme_color,
                ..
            } => match (color, scheme_color) {
                (Some(c), _) => Some(format!("<a:srgbClr val=\"{}\"/>", escape_xml(c))),
                (None, Some(c)) => Some(format!("<a:schemeClr val=\"{}\"/>", escape_xml(c))),
                (None, None) => None,
            },
        };
        if let Some(c) = color {
            xml.push_str(&format!("\n            <a:buClr>{}</a:buClr>", c));
        }
        let size_pct = match bullet {
            TextBullet::Char { size_pct, .. } | TextBullet::AutoNum { size_pct, .. } => *size_pct,
            TextBullet::None => None,
        };
        if let Some(v) = size_pct {
            xml.push_str(&format!("\n            <a:buSzPct val=\"{}\"/>", v));
        }
        let font = match bullet {
            TextBullet::Char { font, .. } | TextBullet::AutoNum { font, .. } => font,
            TextBullet::None => &None,
        };
        if let Some(ref f) = font {
            xml.push_str(&format!(
                "\n            <a:buFont typeface=\"{}\"/>",
                escape_xml(f)
            ));
        }
        match bullet {
            TextBullet::None => xml.push_str("\n            <a:buNone/>"),
            TextBullet::Char { character, .. } => xml.push_str(&format!(
                "\n            <a:buChar char=\"{}\"/>",
                escape_xml(character)
            )),
            TextBullet::AutoNum {
                auto_num_type,
                start_at,
                ..
            } => {
                xml.push_str(&format!(
                    "\n            <a:buAutoNum type=\"{}\"",
                    escape_xml(auto_num_type)
                ));
                if let Some(v) = start_at {
                    xml.push_str(&format!(" startAt=\"{}\"", v));
                }
                xml.push_str("/>");
            }
        }
        xml.push_str("\n          </a:pPr>");
    }
}

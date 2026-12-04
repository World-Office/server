//! Presentation bridge converters (WoPresentation <-> PPTX/ODP/PPT, -> HTML).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;



use crate::converter::FormatConverter;
use crate::error::ConversionError;

use wo_odf::OdfParser;



use wo_odf::OdfSerializer;
use wo_ooxml::model::{
    AdvanceMode, AnimationData as OoxmlAnimData,
    CoreProperties, PptxPresentation, Slide,
    SlideShape, SlideSize, SlideTransition,
};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};


use crate::presentation_model::{
    WoAnimationData, WoPresentation, WoShapeData, WoSlide,
};


/// Converts frontend WoPresentation JSON → PPTX bytes.
pub struct WoPresentationToPptxConverter;

impl FormatConverter for WoPresentationToPptxConverter {
    fn source_format(&self) -> &str {
        "wo-presentation"
    }
    fn target_format(&self) -> &str {
        "pptx"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoPresentation = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoPresentation JSON: {}", e)))?;

        let slide_size_name = if wo.slide_size == "standard" {
            "standard"
        } else {
            "widescreen"
        };
        let slide_size = match slide_size_name {
            "standard" => SlideSize::standard(),
            _ => SlideSize::widescreen(),
        };

        let slides: Vec<Slide> = wo
            .slides
            .iter()
            .map(|ws| {
                let _shape_count = ws.shapes.len();
                let shapes: Vec<SlideShape> = ws
                    .shapes
                    .iter()
                    .map(|s| wo_shape_to_slide_shape(s, &slide_size, slide_size_name))
                    .collect();

                let transition = ws.transition_effect.as_ref().map(|eff| SlideTransition {
                    effect: wo_transition_to_ooxml(eff),
                    duration: ws.transition_duration.unwrap_or(0.5),
                    advance_mode: match ws.advance_mode.as_deref() {
                        Some("timed") => AdvanceMode::Timed,
                        _ => AdvanceMode::Manual,
                    },
                    advance_timing: ws.advance_timing.unwrap_or(0.0),
                });

                let animations: Vec<OoxmlAnimData> = ws
                    .animations
                    .iter()
                    .map(|a| OoxmlAnimData {
                        id: a.id.clone(),
                        effect: a.effect.clone(),
                        category: a.category.clone(),
                        target: a.target.clone(),
                        start: a.start.clone(),
                        duration: a.duration,
                        delay: a.delay,
                    })
                    .collect();

                // Parse slide id — if it's not a number, use index + 1
                let slide_id: u32 = ws.id.parse().unwrap_or(0);

                // F-301: pass layout_id through so the PPTX write path
                // preserves the slide->layout link (sldLayoutId in the output).
                let layout_id = if ws.layout.is_empty() {
                    None
                } else {
                    Some(ws.layout.clone())
                };

                Slide {
                    id: slide_id,
                    name: ws.title.clone(),
                    layout_id,
                    master_id: ws.master_id.clone(),
                    shapes,
                    notes: ws.notes.clone(),
                    background: None,
                    transition,
                    animations,
                    timing_raw: None,
                }
            })
            .collect();

        let pptx = PptxPresentation {
            slide_size,
            slides,
            slide_masters: Vec::new(),
            theme: None,
            core_properties: CoreProperties::default(),
        };

        let serializer = OoxmlSerializer::new();
        let serialized = serializer
            .serialize_pptx(&pptx)
            .map_err(|e| ConversionError::Serialize(e.to_string()))?;
        // F-300/304: byte-faithful passthrough of non-core parts (layouts,
        // notes masters, media, charts, comments, ...) that the pptx
        // serializer does not regenerate.
        if !wo.extra_parts.is_empty() {
            return rewrite_pptx_with_extra_parts(&serialized, &wo.extra_parts)
                .map_err(ConversionError::Serialize);
        }
        Ok(serialized)
    }
}

/// Converts PPTX bytes → frontend WoPresentation JSON.
pub struct PptxToWoPresentationConverter;

impl FormatConverter for PptxToWoPresentationConverter {
    fn source_format(&self) -> &str {
        "pptx"
    }
    fn target_format(&self) -> &str {
        "wo-presentation"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        use std::io::Cursor;
        use zip::ZipArchive;

        let cursor = Cursor::new(data);
        let mut archive = ZipArchive::new(cursor)
            .map_err(|e| ConversionError::Parse(format!("Invalid PPTX zip: {}", e)))?;

        let parser = OoxmlParser::new();
        let pptx = parser
            .parse_pptx(&mut archive)
            .map_err(|e| ConversionError::Parse(e.to_string()))?
            .ok_or_else(|| ConversionError::Parse("Not a valid PPTX file".to_string()))?;

        let slide_size_name = if pptx.slide_size.cx <= 10000000 {
            "standard"
        } else {
            "widescreen"
        };

        let slides: Vec<WoSlide> = pptx
            .slides
            .iter()
            .map(|slide| {
                let shapes: Vec<WoShapeData> = slide
                    .shapes
                    .iter()
                    .map(|s| slide_shape_to_wo_shape(s, &pptx.slide_size, slide_size_name))
                    .collect();

                let (transition_effect, transition_duration, advance_mode, advance_timing) = slide
                    .transition
                    .as_ref()
                    .map_or((None, None, None, None), |t| {
                        let eff = ooxml_transition_to_wo(&t.effect);
                        (
                            Some(eff),
                            Some(t.duration),
                            match t.advance_mode {
                                AdvanceMode::Timed => Some("timed".to_string()),
                                AdvanceMode::Manual => Some("click".to_string()),
                            },
                            if t.advance_timing > 0.0 {
                                Some(t.advance_timing)
                            } else {
                                None
                            },
                        )
                    });

                let animations: Vec<WoAnimationData> = slide
                    .animations
                    .iter()
                    .map(|a| WoAnimationData {
                        id: a.id.clone(),
                        effect: a.effect.clone(),
                        category: a.category.clone(),
                        target: a.target.clone(),
                        start: a.start.clone(),
                        duration: a.duration,
                        delay: a.delay,
                    })
                    .collect();

                WoSlide {
                    id: slide.id.to_string(),
                    title: slide.name.clone(),
                    layout: slide
                        .layout_id
                        .clone()
                        .unwrap_or_else(|| "blank".to_string()),
                    notes: slide.notes.clone(),
                    transition_effect,
                    transition_duration,
                    transition_sound_enabled: None,
                    advance_mode,
                    advance_timing,
                    animations,
                    shapes,
                    background: None,
                    master_id: slide.master_id.clone(),
                }
            })
            .collect();

        let wo = WoPresentation {
            version: 3,
            slide_size: slide_size_name.to_string(),
            theme_type: "builtin".to_string(),
            theme: None,
            slides,
            extra_parts: collect_pptx_extra_parts(data),
        };

        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── ODP Converters ─────────────────────────────────────────────────

use wo_odf::model::{
    OdfContent as OdpContent, OdfDocument as OdpDocument, OdfMetadata as OdpMetadata,
    OdfType as OdpType,
    PresentationSlide as OdpPresentationSlide,
};

/// Converts frontend WoPresentation JSON → ODP bytes.
pub struct WoPresentationToOdpConverter;

impl FormatConverter for WoPresentationToOdpConverter {
    fn source_format(&self) -> &str {
        "wo-presentation"
    }
    fn target_format(&self) -> &str {
        "odp"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoPresentation = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoPresentation JSON: {}", e)))?;

        let is_widescreen = wo.slide_size == "widescreen";
        let slides: Vec<OdpPresentationSlide> = wo
            .slides
            .iter()
            .enumerate()
            .map(|(slide_idx, ws)| wo_slide_to_odp_slide(ws, slide_idx, is_widescreen))
            .collect();

        let odf_doc = OdpDocument {
            doc_type: OdpType::Presentation,
            version: "1.2".to_string(),
            metadata: OdpMetadata {
                title: None,
                creator: None,
                subject: None,
                description: None,
                keywords: None,
                language: None,
                date: None,
                modified: None,
                generator: Some("World-Office".to_string()),
                category: None,
            },
            content: OdpContent::Presentation { slides },
            manifest: Vec::new(),
            fonts: Vec::new(),
            styles: Vec::new(),
            automatic_cell_styles: vec![],
        };

        OdfSerializer::new()
            .serialize(&odf_doc)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts ODP bytes → frontend WoPresentation JSON.
pub struct OdpToWoPresentationConverter;

impl FormatConverter for OdpToWoPresentationConverter {
    fn source_format(&self) -> &str {
        "odp"
    }
    fn target_format(&self) -> &str {
        "wo-presentation"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let odf_doc = OdfParser::new()
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let odf_slides = match &odf_doc.content {
            OdpContent::Presentation { slides } => slides,
            _ => {
                return Err(ConversionError::Parse(
                    "Not an ODP presentation".to_string(),
                ))
            }
        };

        let is_widescreen = odf_slides.first().is_some_and(|s| {
            // Heuristic: if first slide's y coordinates suggest 16:9
            s.shapes.first().is_some_and(|sh| {
                let y_cm = parse_cm(&sh.y);
                y_cm > 0.0 && y_cm < 14.0 // widescreen typically has smaller y values
            })
        });

        let slides: Vec<WoSlide> = odf_slides
            .iter()
            .map(|slide| odf_slide_to_wo_slide(slide, is_widescreen))
            .collect();

        let wo = WoPresentation {
            version: 3,
            slide_size: if is_widescreen {
                "widescreen".to_string()
            } else {
                "standard".to_string()
            },
            theme_type: "builtin".to_string(),
            theme: None,
            slides,
            extra_parts: vec![],
        };

        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

// ── WoPresentation → HTML converter ──────────────────────────────────────
//
// Converts the WoPresentation JSON format (which is the intermediate bridge
// between PPTX/ODP and the frontend) into a simple HTML document.
//
// Each slide becomes a <section> containing the text content of its shapes
// as paragraphs. This enables the frontend's Text Edit view for presentations.

/// Converts WoPresentation JSON → HTML.
pub struct WoPresentationToHtmlConverter;

impl FormatConverter for WoPresentationToHtmlConverter {
    fn source_format(&self) -> &str {
        "wo-presentation"
    }
    fn target_format(&self) -> &str {
        "html"
    }

    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoPresentation = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoPresentation JSON: {}", e)))?;

        let mut html = String::new();
        html.push_str("<!DOCTYPE html><html><head><meta charset=\"utf-8\">");
        html.push_str("<style>
body { font-family: 'Segoe UI', Arial, sans-serif; margin: 0; padding: 0; background: #f0f0f0; }
.slide { background: #fff; width: 960px; min-height: 540px; margin: 20px auto; padding: 48px 64px; box-shadow: 0 2px 8px rgba(0,0,0,.15); page-break-after: always; }
.slide-title { font-size: 24px; font-weight: 600; margin-bottom: 24px; }
.slide-num { float: right; color: #999; font-size: 14px; }
</style></head><body>\n");

        for (i, slide) in wo.slides.iter().enumerate() {
            html.push_str(&format!(
                "<div class=\"slide\"><div class=\"slide-num\">Slide {}</div>\n",
                i + 1
            ));

            if !slide.title.is_empty() {
                html.push_str(&format!(
                    "<div class=\"slide-title\">{}</div>\n",
                    html_escape(&slide.title)
                ));
            }

            for shape in &slide.shapes {
                if let Some(text) = &shape.text {
                    if !text.is_empty() {
                        html.push_str(&format!(
                            "<p style=\"margin:4px 0;\">{}</p>\n",
                            html_escape(text)
                        ));
                    }
                }
            }

            if let Some(notes) = &slide.notes {
                if !notes.is_empty() {
                    html.push_str(&format!(
                        "<p style=\"margin:8px 0;color:#888;font-style:italic;font-size:12px;\">Notes: {}</p>\n",
                        html_escape(notes)
                    ));
                }
            }

            html.push_str("</div>\n");
        }

        html.push_str("</body></html>");
        Ok(html.into_bytes())
    }
}

/// Converts legacy PPT bytes → frontend WoPresentation JSON (F-305).
///
/// Uses wo-msbinary's OLE reader + minimal PowerPoint 97-2003 text reader:
/// each slide yields a title + one textbox shape per body paragraph.
/// Read-only and text-only by design (fidelity L4); positioning, images,
/// charts and notes are out of scope.
pub struct PptToWoPresentationConverter;

impl FormatConverter for PptToWoPresentationConverter {
    fn source_format(&self) -> &str {
        "ppt"
    }
    fn target_format(&self) -> &str {
        "wo-presentation"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        use wo_msbinary::ole::OleCompoundDoc;

        let ole = OleCompoundDoc::parse(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid PPT (OLE): {e}")))?;
        let stream = ole
            .read_stream_by_name("PowerPoint Document")
            .map_err(|e| ConversionError::Parse(format!("No PowerPoint Document stream: {e}")))?;
        let doc = wo_msbinary::parse_ppt_text(&stream);

        let slides: Vec<WoSlide> = doc
            .slides
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let body_shapes: Vec<WoShapeData> = s
                    .body
                    .iter()
                    .enumerate()
                    .map(|(j, text)| WoShapeData {
                        id: format!("body{}_{}", i, j),
                        shape_type: "textbox".to_string(),
                        text: Some(text.clone()),
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                        rotation: 0.0,
                        z_index: 0,
                        fill_color: None,
                        stroke_color: None,
                        stroke_width: None,
                        font_size: None,
                        font_color: None,
                        image_data: None,
                        group_id: None,
                        connector: None,
                        chart: None,
                        gradient_fill: None,
                        shadow: None,
                    })
                    .collect();
                WoSlide {
                    id: format!("slide{}", i + 1),
                    title: s.title.clone(),
                    layout: "blank".to_string(),
                    notes: None,
                    transition_effect: None,
                    transition_duration: None,
                    transition_sound_enabled: None,
                    advance_mode: None,
                    advance_timing: None,
                    animations: Vec::new(),
                    shapes: body_shapes,
                    background: None,
                    master_id: None,
                }
            })
            .collect();

        let wo = WoPresentation {
            version: 1,
            slide_size: "12192000x6858000".to_string(), // 16:9
            theme_type: "default".to_string(),
            theme: None,
            slides,
            extra_parts: Vec::new(),
        };
        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

//! Visio bridge converters (VSDX/VSDM <-> WoVisioDiagram JSON).
//!
//! Split out of `converters.rs` (pure code motion); the public surface is
//! re-exported from the `converters` module root.

use super::helpers::*;



use crate::converter::FormatConverter;
use crate::error::ConversionError;








use crate::visio_model::{
    WoVisioConnector, WoVisioDiagram, WoVisioGeoSegment, WoVisioGeometry, WoVisioPage,
    WoVisioShape,
};
use wo_visio::{
    GeoSegment, VisioConnector, VisioDocument, VisioGeometry, VisioParser, VisioSerializer,
    VisioShape,
};

/// Converts VSDX bytes → frontend WoVisioDiagram JSON.
pub struct VsdxToWoDiagramConverter;

impl FormatConverter for VsdxToWoDiagramConverter {
    fn source_format(&self) -> &str {
        "vsdx"
    }
    fn target_format(&self) -> &str {
        "wo-visio-diagram"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let parser = VisioParser::new();
        let vsdx = parser
            .parse(data)
            .map_err(|e| ConversionError::Parse(e.to_string()))?;

        let wo = visio_to_wo_diagram(&vsdx);

        serde_json::to_vec_pretty(&wo).map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Converts frontend WoVisioDiagram JSON → VSDX bytes.
pub struct WoDiagramToVsdxConverter;

impl FormatConverter for WoDiagramToVsdxConverter {
    fn source_format(&self) -> &str {
        "wo-visio-diagram"
    }
    fn target_format(&self) -> &str {
        "vsdx"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoVisioDiagram = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoVisioDiagram JSON: {}", e)))?;

        let vsdx = wo_diagram_to_visio(&wo);

        let serializer = VisioSerializer::new();
        serializer
            .serialize(&vsdx)
            .map_err(|e| ConversionError::Serialize(e.to_string()))
    }
}

/// Identity converter: VSDM → VSDX (same binary format, different extension).
/// VSDM is Visio macro-enabled drawing, identical to VSDX in structure.
pub struct VsdmToVsdxConverter;

impl FormatConverter for VsdmToVsdxConverter {
    fn source_format(&self) -> &str {
        "vsdm"
    }
    fn target_format(&self) -> &str {
        "vsdx"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        Ok(data.to_vec())
    }
}

/// Identity converter: VSDX → VSDM (same binary format, different extension).
pub struct VsdxToVsdmConverter;

impl FormatConverter for VsdxToVsdmConverter {
    fn source_format(&self) -> &str {
        "vsdx"
    }
    fn target_format(&self) -> &str {
        "vsdm"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        Ok(data.to_vec())
    }
}

/// Convert a VisioDocument (from wo-visio parser) to the WoVisioDiagram bridge model.
pub(crate) fn visio_to_wo_diagram(vsdx: &VisioDocument) -> WoVisioDiagram {
    let pages: Vec<WoVisioPage> = vsdx
        .pages
        .iter()
        .map(|p| WoVisioPage {
            id: p.id.clone(),
            name: p.name.clone(),
            width: p.width,
            height: p.height,
            shapes: p.shapes.iter().map(visio_shape_to_wo).collect(),
            connectors: p.connectors.iter().map(visio_connector_to_wo).collect(),
            background_page_id: p.background_page_id.clone(),
        })
        .collect();

    WoVisioDiagram {
        version: vsdx.version.clone(),
        title: vsdx.properties.title.clone(),
        creator: vsdx.properties.creator.clone(),
        description: vsdx.properties.description.clone(),
        pages,
    }
}

/// Convert a VisioShape to WoVisioShape.
pub(crate) fn visio_shape_to_wo(s: &VisioShape) -> WoVisioShape {
    WoVisioShape {
        id: s.id.clone(),
        name: s.name.clone(),
        x: s.x,
        y: s.y,
        width: s.width,
        height: s.height,
        rotation: s.rotation,
        text: s.text.clone(),
        fill_color: s.fill_color.clone(),
        stroke_color: s.stroke_color.clone(),
        stroke_width: s.stroke_width,
        geometry: s.geometry.as_ref().map(visio_geom_to_wo),
        sub_shapes: s.sub_shapes.iter().map(visio_shape_to_wo).collect(),
        font_size: s.formatting.as_ref().and_then(|f| f.font_size),
        font_color: s.formatting.as_ref().and_then(|f| f.font_color.clone()),
        bold: s.formatting.as_ref().and_then(|f| f.bold),
        italic: s.formatting.as_ref().and_then(|f| f.italic),
        underline: s.formatting.as_ref().and_then(|f| f.underline),
    }
}

/// Convert a VisioGeometry to WoVisioGeometry.
pub(crate) fn visio_geom_to_wo(g: &VisioGeometry) -> WoVisioGeometry {
    WoVisioGeometry {
        segments: g.segments.iter().map(geoseg_to_wo).collect(),
    }
}

/// Convert a GeoSegment to WoVisioGeoSegment.
pub(crate) fn geoseg_to_wo(seg: &GeoSegment) -> WoVisioGeoSegment {
    match seg {
        GeoSegment::MoveTo { x, y } => WoVisioGeoSegment::MoveTo { x: *x, y: *y },
        GeoSegment::LineTo { x, y } => WoVisioGeoSegment::LineTo { x: *x, y: *y },
        GeoSegment::ArcTo { x, y, .. } => WoVisioGeoSegment::ArcTo { x: *x, y: *y },
        GeoSegment::EllipticalArcTo { x, y, .. } => {
            WoVisioGeoSegment::EllipticalArcTo { x: *x, y: *y }
        }
        GeoSegment::BezierTo { x, y, .. } => WoVisioGeoSegment::BezierTo { x: *x, y: *y },
        GeoSegment::PolylineTo { x, y, points } => WoVisioGeoSegment::PolylineTo {
            x: *x,
            y: *y,
            points: points.clone(),
        },
        GeoSegment::Rectangle { w, h } => WoVisioGeoSegment::Rectangle { w: *w, h: *h },
        GeoSegment::Ellipse { x, y, cx, cy } => WoVisioGeoSegment::Ellipse {
            x: *x,
            y: *y,
            cx: *cx,
            cy: *cy,
        },
        GeoSegment::InfiniteLine { x1, y1, x2, y2 } => WoVisioGeoSegment::InfiniteLine {
            x1: *x1,
            y1: *y1,
            x2: *x2,
            y2: *y2,
        },
        GeoSegment::SplineStart {
            x,
            y,
            degree,
            knots,
        } => WoVisioGeoSegment::SplineStart {
            x: *x,
            y: *y,
            degree: *degree,
            knots: knots.clone(),
        },
        GeoSegment::NURBSTo {
            x,
            y,
            knots,
            weights,
        } => WoVisioGeoSegment::NURBSTo {
            x: *x,
            y: *y,
            knots: knots.clone(),
            weights: weights.clone(),
        },
    }
}

/// Convert a VisioConnector to WoVisioConnector.
pub fn visio_connector_to_wo(c: &VisioConnector) -> WoVisioConnector {
    WoVisioConnector {
        id: c.id.clone(),
        name: c.name.clone(),
        from_shape_id: c.from_shape_id.clone(),
        to_shape_id: c.to_shape_id.clone(),
        text: c.text.clone(),
    }
}

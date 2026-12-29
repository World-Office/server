//! `ppt/theme/*` and `ppt/slideMasters/*` (DrawingML theme parts).

use std::io::Cursor;

use crate::model::*;
use crate::parser::OoxmlParser;
use roxmltree::Document as XmlDoc;

impl OoxmlParser {
    // --- PPTX Theme Parsing ---

    /// Parse all themes from ppt/theme/theme*.xml in the archive.
    pub fn parse_pptx_themes(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Vec<Theme> {
        let mut themes = Vec::new();

        let theme_names: Vec<String> = (0..archive.len())
            .filter_map(|i| {
                archive.by_index(i).ok().and_then(|e| {
                    let name = e.name().ok()?.into_owned();
                    if name.starts_with("ppt/theme/theme") && name.ends_with(".xml") {
                        Some(name)
                    } else {
                        None
                    }
                })
            })
            .collect();

        for name in &theme_names {
            if let Ok(xml) = self.read_zip_entry(archive, name) {
                if let Some(theme) = self.parse_single_theme(&xml, name) {
                    themes.push(theme);
                }
            }
        }

        themes
    }

    pub(crate) fn parse_single_theme(&self, xml: &str, _path: &str) -> Option<Theme> {
        let doc = XmlDoc::parse(xml).ok()?;
        let root = doc.root_element();

        let name = root.attribute("name").unwrap_or("").to_string();

        let mut color_scheme = ColorScheme::default();
        let mut font_scheme = FontScheme::default();
        let mut format_scheme: Option<FmtScheme> = None;

        for child in root.descendants() {
            let local = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local) {
                (Some("http://schemas.openxmlformats.org/drawingml/2006/main"), "clrScheme") => {
                    color_scheme = self.parse_color_scheme(&child);
                }
                (Some("http://schemas.openxmlformats.org/drawingml/2006/main"), "fontScheme") => {
                    font_scheme = self.parse_font_scheme(&child);
                }
                (Some("http://schemas.openxmlformats.org/drawingml/2006/main"), "fmtScheme") => {
                    format_scheme = Some(self.parse_fmt_scheme(&child, xml));
                }
                _ => {}
            }
        }

        Some(Theme {
            name: if name.is_empty() {
                "Theme".to_string()
            } else {
                name
            },
            color_scheme,
            font_scheme,
            format_scheme,
        })
    }

    // --- FmtScheme / schemeClr parsing (ORM-07 theme style tables) ---

    /// Parse `a:fmtScheme`: the fill/line/effect/bg-fill style tables that
    /// every `a:styleRef` `idx` points into.
    pub(crate) fn parse_fmt_scheme(&self, node: &roxmltree::Node, doc_xml: &str) -> FmtScheme {
        let mut scheme = FmtScheme {
            name: node.attribute("name").unwrap_or("").to_string(),
            ..Default::default()
        };
        for child in node.children().filter(|c| c.is_element()) {
            match child.tag_name().name() {
                "fillStyleLst" => scheme.fill_styles = self.parse_fill_style_list(&child),
                "lnStyleLst" => scheme.line_styles = self.parse_line_style_list(&child),
                "effectStyleLst" => {
                    scheme.effect_styles = child
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "effectStyle")
                        .map(|c| self.parse_effect_style(&c, doc_xml))
                        .collect();
                }
                "bgFillStyleLst" => scheme.bg_fill_styles = self.parse_fill_style_list(&child),
                _ => {}
            }
        }
        scheme
    }

    pub(crate) fn parse_fill_style_list(&self, node: &roxmltree::Node) -> Vec<ThemeFillStyle> {
        node.children()
            .filter(|c| c.is_element())
            .map(|c| self.parse_fill_style(&c))
            .collect()
    }

    pub(crate) fn parse_fill_style(&self, node: &roxmltree::Node) -> ThemeFillStyle {
        match node.tag_name().name() {
            "noFill" => ThemeFillStyle::NoFill,
            "grpFill" => ThemeFillStyle::GroupFill,
            "blipFill" => ThemeFillStyle::Blip,
            "solidFill" => ThemeFillStyle::Solid(self.parse_theme_color_ref(node)),
            "gradFill" => ThemeFillStyle::Gradient(
                node.children()
                    .find(|c| c.is_element() && c.tag_name().name() == "gsLst")
                    .map(|gs_lst| {
                        gs_lst
                            .children()
                            .filter(|c| c.is_element() && c.tag_name().name() == "gs")
                            .map(|gs| ThemeGradientStop {
                                position: gs
                                    .attribute("pos")
                                    .and_then(|v| v.parse::<i64>().ok())
                                    .map(|v| v as f64 / 100_000.0),
                                color: self.parse_theme_color_ref(&gs),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            "pattFill" => ThemeFillStyle::Pattern {
                preset: node.attribute("prst").map(|v| v.to_string()),
                foreground: node
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "fgClr")
                    .map(|c| self.parse_theme_color_ref(&c)),
                background: node
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "bgClr")
                    .map(|c| self.parse_theme_color_ref(&c)),
            },
            _ => ThemeFillStyle::Unknown,
        }
    }

    pub(crate) fn parse_line_style_list(&self, node: &roxmltree::Node) -> Vec<ThemeLineStyle> {
        node.children()
            .filter(|c| c.is_element())
            .map(|c| self.parse_line_style(&c))
            .collect()
    }

    pub(crate) fn parse_line_style(&self, node: &roxmltree::Node) -> ThemeLineStyle {
        let mut style = ThemeLineStyle {
            width: node.attribute("w").and_then(|v| v.parse().ok()),
            cap: node.attribute("cap").map(|v| v.to_string()),
            compound: node.attribute("cmpd").map(|v| v.to_string()),
            alignment: node.attribute("algn").map(|v| v.to_string()),
            ..Default::default()
        };
        for child in node.children().filter(|c| c.is_element()) {
            match child.tag_name().name() {
                "solidFill" => style.fill = Some(self.parse_fill_style(&child)),
                "gradFill" => style.fill = Some(self.parse_fill_style(&child)),
                "noFill" => style.fill = Some(ThemeFillStyle::NoFill),
                "prstDash" => style.dash = child.attribute("val").map(|v| v.to_string()),
                "headEnd" => style.head_end = child.attribute("type").map(|v| v.to_string()),
                "tailEnd" => style.tail_end = child.attribute("type").map(|v| v.to_string()),
                _ => {}
            }
        }
        style
    }

    pub(crate) fn parse_effect_style(
        &self,
        node: &roxmltree::Node,
        doc_xml: &str,
    ) -> ThemeEffectStyle {
        let effect_lst = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "effectLst");
        let has_effects = effect_lst
            .map(|e| e.children().any(|gc| gc.is_element()))
            .unwrap_or(false);
        // Keep the verbatim effect list XML so the style re-serializes
        // losslessly (the typed model only records presence).
        let raw = if has_effects {
            let range = effect_lst.map(|e| e.range()).unwrap_or(0..0);
            doc_xml.get(range.start..range.end).map(|s| s.to_string())
        } else {
            None
        };
        ThemeEffectStyle { has_effects, raw }
    }

    /// Parse the single color child of a container element (`a:solidFill`,
    /// `a:gs`, `a:fgClr`, ...): srgbClr / schemeClr / sysClr / prstClr.
    pub(crate) fn parse_theme_color_ref(&self, container: &roxmltree::Node) -> ThemeColorRef {
        for child in container.children().filter(|c| c.is_element()) {
            match child.tag_name().name() {
                "srgbClr" => {
                    return ThemeColorRef {
                        rgb: child.attribute("val").map(|v| v.to_string()),
                        ..Default::default()
                    };
                }
                "schemeClr" => {
                    return ThemeColorRef {
                        scheme: Some(self.parse_scheme_clr(&child)),
                        ..Default::default()
                    };
                }
                "sysClr" => {
                    return ThemeColorRef {
                        system: Some(ThemeSystemColor {
                            val: child.attribute("val").unwrap_or("").to_string(),
                            last_clr: child.attribute("lastClr").map(|v| v.to_string()),
                        }),
                        ..Default::default()
                    };
                }
                "prstClr" => {
                    return ThemeColorRef {
                        preset: child.attribute("val").map(|v| v.to_string()),
                        ..Default::default()
                    };
                }
                _ => {}
            }
        }
        ThemeColorRef::default()
    }

    /// Parse `a:schemeClr` with its color-transform children.
    pub(crate) fn parse_scheme_clr(&self, node: &roxmltree::Node) -> SchemeClr {
        SchemeClr {
            val: node.attribute("val").unwrap_or("").to_string(),
            modifiers: node
                .children()
                .filter(|c| c.is_element())
                .filter_map(|c| self.parse_scheme_clr_transform(&c))
                .collect(),
        }
    }

    pub(crate) fn parse_scheme_clr_transform(
        &self,
        node: &roxmltree::Node,
    ) -> Option<SchemeClrTransform> {
        let val = || node.attribute("val").and_then(|v| v.parse::<i64>().ok());
        Some(match node.tag_name().name() {
            "tint" => SchemeClrTransform::Tint(val()?),
            "shade" => SchemeClrTransform::Shade(val()?),
            "lumMod" => SchemeClrTransform::LumMod(val()?),
            "lumOff" => SchemeClrTransform::LumOff(val()?),
            "alpha" => SchemeClrTransform::Alpha(val()?),
            "alphaMod" => SchemeClrTransform::AlphaMod(val()?),
            "alphaOff" => SchemeClrTransform::AlphaOff(val()?),
            "satMod" => SchemeClrTransform::SatMod(val()?),
            "satOff" => SchemeClrTransform::SatOff(val()?),
            "hueMod" => SchemeClrTransform::HueMod(val()?),
            "comp" => SchemeClrTransform::Complement,
            "gray" => SchemeClrTransform::Gray,
            _ => return None,
        })
    }

    pub(crate) fn parse_color_scheme(&self, clr_scheme_node: &roxmltree::Node) -> ColorScheme {
        let name = clr_scheme_node.attribute("name").unwrap_or("").to_string();
        let mut colors = Vec::new();

        for child in clr_scheme_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            // Color slot names: dark1, light1, dark2, light2, accent1-6, hlink, folHlink
            let color = child
                .descendants()
                .find(|n| n.has_tag_name("srgbClr") || n.has_tag_name("sysClr"))
                .map(|n| {
                    // sysClr carries the concrete color in lastClr; `val`
                    // is the system color name (window, windowText, ...).
                    if n.has_tag_name("sysClr") {
                        n.attribute("lastClr")
                            .or_else(|| n.attribute("val"))
                            .unwrap_or("")
                            .to_string()
                    } else {
                        n.attribute("val").unwrap_or("").to_string()
                    }
                })
                .unwrap_or_default();

            if !local.is_empty() && !color.is_empty() {
                colors.push(ThemeColor {
                    name: local.to_string(),
                    color,
                });
            }
        }

        ColorScheme { name, colors }
    }

    pub(crate) fn parse_font_scheme(&self, font_scheme_node: &roxmltree::Node) -> FontScheme {
        let name = font_scheme_node.attribute("name").unwrap_or("").to_string();
        let mut major_font = ThemeFont {
            latin: None,
            east_asian: None,
            complex_script: None,
        };
        let mut minor_font = ThemeFont {
            latin: None,
            east_asian: None,
            complex_script: None,
        };

        for child in font_scheme_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "majorFont" => major_font = self.parse_theme_font(&child),
                "minorFont" => minor_font = self.parse_theme_font(&child),
                _ => {}
            }
        }

        FontScheme {
            name,
            major_font,
            minor_font,
        }
    }

    pub(crate) fn parse_theme_font(&self, font_node: &roxmltree::Node) -> ThemeFont {
        let mut tf = ThemeFont {
            latin: None,
            east_asian: None,
            complex_script: None,
        };

        for child in font_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "latin" => {
                    tf.latin = child.attribute("typeface").map(|s| s.to_string());
                }
                "ea" => {
                    tf.east_asian = child.attribute("typeface").map(|s| s.to_string());
                }
                "cs" => {
                    tf.complex_script = child.attribute("typeface").map(|s| s.to_string());
                }
                _ => {}
            }
        }

        tf
    }

    // --- PPTX Slide Master / Layout Parsing ---

    /// Parse slide masters from ppt/slideMasters/slideMaster*.xml.
    pub fn parse_pptx_slide_masters(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Vec<SlideMaster> {
        let mut masters = Vec::new();

        let master_names: Vec<String> = (0..archive.len())
            .filter_map(|i| {
                archive.by_index(i).ok().and_then(|e| {
                    let name = e.name().ok()?.into_owned();
                    if name.starts_with("ppt/slideMasters/slideMaster") && name.ends_with(".xml") {
                        Some(name)
                    } else {
                        None
                    }
                })
            })
            .collect();

        for name in &master_names {
            if let Ok(xml) = self.read_zip_entry(archive, name) {
                if let Some(master) = self.parse_single_slide_master(&xml, name) {
                    masters.push(master);
                }
            }
        }

        masters
    }

    pub(crate) fn parse_single_slide_master(&self, xml: &str, _path: &str) -> Option<SlideMaster> {
        let doc = XmlDoc::parse(xml).ok()?;

        let root = doc.root_element();
        let name = root.attribute("name").unwrap_or("Slide Master").to_string();

        // p:clrMap: remaps scheme slots for the slides following this master.
        let mut clr_map = ClrMap::default();
        for child in root.children().filter(|c| c.is_element()) {
            if child.tag_name().name() == "clrMap"
                && child.tag_name().namespace() == Some(Self::P_NS)
            {
                for slot in [
                    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4",
                    "accent5", "accent6", "hlink", "folHlink",
                ] {
                    if let Some(v) = child.attribute(slot) {
                        clr_map.set_slot(slot, v);
                    }
                }
            }
        }

        Some(SlideMaster {
            id: 1,
            name,
            clr_map,
            slide_layouts: Vec::new(), // Layouts resolved via relationships
        })
    }
}

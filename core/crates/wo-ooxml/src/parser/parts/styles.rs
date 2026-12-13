//! `word/styles.xml` - style definitions and resolved property readers.

use std::io::Cursor;

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Result};

use crate::model::*;
use crate::parser::OoxmlParser;

impl OoxmlParser {
    /// The style definitions of a DOCX package, read straight from its bytes — for a
    /// consumer that keeps only the body (a `DocxBody` carries no styles) and still needs
    /// the document's own look. `None` when the package has no `word/styles.xml`.
    pub fn parse_docx_styles(&self, data: &[u8]) -> Result<Option<DocxStyles>> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP: {}", e),
        })?;
        self.parse_styles(&mut archive)
    }

    /// Parse styles from word/styles.xml.
    pub fn parse_styles(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Option<DocxStyles>> {
        if archive.by_name("word/styles.xml").is_err() {
            return Ok(None);
        }
        let xml = self.read_zip_entry(archive, "word/styles.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid styles.xml: {}", e),
        })?;

        let mut paragraph_styles = Vec::new();
        let mut character_styles = Vec::new();
        let mut table_styles = Vec::new();

        // P2-04: `w:docDefaults` — the lowest layer of the style chain.
        // `w:rPrDefault/w:rPr` and `w:pPrDefault/w:pPr` are parsed with the
        // same typed readers used for style definitions.
        let mut defaults = DocxDocDefaults::default();
        if let Some(node) = doc.descendants().find(|n| {
            n.is_element()
                && n.has_tag_name("docDefaults")
                && n.tag_name().namespace() == Some(Self::W_NS)
        }) {
            for child in node.children() {
                if !child.is_element() {
                    continue;
                }
                match child.tag_name().name() {
                    "rPrDefault" => {
                        if let Some(rpr) = child
                            .children()
                            .find(|c| c.is_element() && c.has_tag_name("rPr"))
                        {
                            defaults.run_properties = self.parse_style_run_properties_node(&rpr);
                        }
                    }
                    "pPrDefault" => {
                        if let Some(ppr) = child
                            .children()
                            .find(|c| c.is_element() && c.has_tag_name("pPr"))
                        {
                            defaults.paragraph_properties = self.parse_paragraph_properties(&ppr);
                        }
                    }
                    _ => {}
                }
            }
        }

        // P2-04: `w:latentStyles` — built-in style declarations that carry
        // visibility flags only (never formatting).
        let mut latent_styles = DocxLatentStyles::default();
        if let Some(node) = doc.descendants().find(|n| {
            n.is_element()
                && n.has_tag_name("latentStyles")
                && n.tag_name().namespace() == Some(Self::W_NS)
        }) {
            latent_styles.def_semi_hidden = self.attr_ns(node, "defSemiHidden") == Some("1");
            latent_styles.def_locked = self.attr_ns(node, "defLockedState") == Some("1");
            latent_styles.def_unhide_when_used =
                self.attr_ns(node, "defUnhideWhenUsed") == Some("1");
            latent_styles.def_ui_priority = self
                .attr_ns(node, "defUiPriority")
                .and_then(|v| v.parse().ok());
            for child in node.children() {
                if !child.is_element() || !child.has_tag_name("lsdException") {
                    continue;
                }
                latent_styles.exceptions.push(DocxLatentStyleException {
                    name: self.attr_ns(child, "name").unwrap_or("").to_string(),
                    semi_hidden: self.attr_ns(child, "semiHidden") == Some("1"),
                    locked: self.attr_ns(child, "locked") == Some("1"),
                    unhide_when_used: self.attr_ns(child, "unhideWhenUsed") == Some("1"),
                    ui_priority: self
                        .attr_ns(child, "uiPriority")
                        .and_then(|v| v.parse().ok()),
                });
            }
        }

        for node in doc.descendants() {
            if !node.is_element() {
                continue;
            }
            let style_type = self.attr_ns(node, "type").unwrap_or("");
            let style_id = self.attr_ns(node, "styleId").unwrap_or("");

            if style_id.is_empty() {
                continue;
            }

            // P2-04: `w:name` / `w:basedOn` are child elements with `w:val`;
            // the attribute form is kept as a lenient fallback.
            let name = self
                .child_val(node, "name")
                .or_else(|| self.attr_ns(node, "name").map(|s| s.to_string()));
            let based_on = self
                .child_val(node, "basedOn")
                .or_else(|| self.attr_ns(node, "basedOn").map(|s| s.to_string()));

            // P2-04: style definition metadata — default flag plus the
            // visibility/link child elements of `w:style`.
            let default_style = self.attr_ns(node, "default") == Some("1");
            let mut q_format = false;
            let mut semi_hidden = false;
            let mut locked = false;
            let mut unhide_when_used = false;
            let mut ui_priority = None;
            let mut link = None;
            let mut next = None;
            for child in node.children() {
                if !child.is_element() {
                    continue;
                }
                match child.tag_name().name() {
                    "qFormat" => q_format = true,
                    "semiHidden" => semi_hidden = true,
                    "locked" => locked = true,
                    "unhideWhenUsed" => unhide_when_used = true,
                    "uiPriority" => ui_priority = self.attr_val(child).and_then(|v| v.parse().ok()),
                    "link" => link = self.attr_val(child).map(|s| s.to_string()),
                    "next" => next = self.attr_val(child).map(|s| s.to_string()),
                    _ => {}
                }
            }

            match style_type {
                "paragraph" => {
                    let (properties, run_properties) = self.parse_style_properties(&node);
                    paragraph_styles.push(DocxParagraphStyle {
                        style_id: style_id.to_string(),
                        name,
                        based_on,
                        properties,
                        run_properties,
                        default_style,
                        q_format,
                        semi_hidden,
                        locked,
                        unhide_when_used,
                        ui_priority,
                        link,
                        next,
                    });
                }
                "character" => {
                    let run_properties = self.parse_style_run_properties(&node);
                    character_styles.push(DocxCharacterStyle {
                        style_id: style_id.to_string(),
                        name,
                        based_on,
                        properties: run_properties,
                        default_style,
                        semi_hidden,
                        locked,
                        unhide_when_used,
                        ui_priority,
                    });
                }
                "table" => {
                    table_styles.push(DocxTableStyle {
                        style_id: style_id.to_string(),
                        name,
                        based_on,
                        default_style,
                    });
                }
                _ => {}
            }
        }

        Ok(Some(DocxStyles {
            paragraph_styles,
            character_styles,
            table_styles,
            defaults,
            latent_styles,
        }))
    }

    pub(crate) fn parse_style_properties(
        &self,
        style_node: &roxmltree::Node,
    ) -> (DocxParagraphProperties, DocxRunProperties) {
        let mut p_props = DocxParagraphProperties::default();
        let mut r_props = DocxRunProperties::default();

        for child in style_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "pPr" => {
                    p_props = self.parse_paragraph_properties(&child);
                }
                "rPr" => {
                    r_props = self.parse_style_run_properties_node(&child);
                }
                _ => {}
            }
        }

        (p_props, r_props)
    }

    pub(crate) fn parse_style_run_properties(
        &self,
        style_node: &roxmltree::Node,
    ) -> DocxRunProperties {
        let mut r_props = DocxRunProperties::default();

        for child in style_node.children() {
            if child.is_element() && child.has_tag_name("rPr") {
                r_props = self.parse_style_run_properties_node(&child);
                break;
            }
        }

        r_props
    }

    pub(crate) fn parse_style_run_properties_node(
        &self,
        rpr: &roxmltree::Node,
    ) -> DocxRunProperties {
        let mut props = DocxRunProperties::default();

        for child in rpr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "b" => {
                    props.bold = Some(self.attr_ns(child, "val") != Some("false"));
                }
                "i" => {
                    props.italic = Some(self.attr_ns(child, "val") != Some("false"));
                }
                "rFonts" => {
                    props.font = self
                        .attr_ns(child, "ascii")
                        .or_else(|| self.attr_ns(child, "hAnsi"))
                        .map(|s| s.to_string());
                }
                "sz" => {
                    props.font_size = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "color" => {
                    props.color = self.attr_ns(child, "val").map(|s| s.to_string());
                }
                _ => {}
            }
        }

        props
    }
}

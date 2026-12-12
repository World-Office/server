//! Direct-formatting carriers on the ODF style table.
//!
//! The engine's ODT fidelity contract: every document property the editor
//! model carries must survive `serialize -> parse`. ODF carries direct
//! formatting in styles, so the properties that have no dedicated slot on
//! [`crate::model::TextParagraph`] / [`crate::model::TextSpan`] travel as
//! small automatic carrier styles referenced by `text:style-name`:
//!
//! - family `paragraph` — paragraph-level direct formatting
//!   (`fo:text-align`, `fo:margin-left`, `fo:text-indent`, `fo:margin-top`,
//!   `fo:margin-bottom`, line height, `fo:keep-*`, widows/orphans,
//!   `fo:break-before`), referenced from `text:p`;
//! - family `text` — span properties beyond the typed `TextSpan` fields
//!   (`fo:font-size`, `style:text-position`), referenced from `text:span`;
//! - family `link` — a hyperlink's `xlink:href` / `office:tooltip`,
//!   referenced from `text:a`;
//! - family `list` — ordered vs. unordered (`list:ordered`), emitted as a
//!   real `text:list-style` and referenced from `text:list`.
//!
//! Property keys use the exact form the parser produces
//! (`"<properties-element>:<attribute-local-name>"`, e.g.
//! `paragraph-properties:text-align`), so what the writer puts on the style
//! is byte-identical to what the reader pulls back off the style table.

use crate::model::OdfStyle;

/// Style-table family of a paragraph direct-formatting carrier.
pub const FAMILY_PARAGRAPH: &str = "paragraph";
/// Style-table family of an extended span carrier (font-size, text-position).
pub const FAMILY_TEXT: &str = "text";
/// Style-table family of a hyperlink carrier (href, tooltip).
pub const FAMILY_LINK: &str = "link";
/// Style-table family of a list definition carrier (ordered flag).
pub const FAMILY_LIST: &str = "list";

/// Property keys, in parser key form.
pub mod keys {
    pub const TEXT_ALIGN: &str = "paragraph-properties:text-align";
    pub const MARGIN_LEFT: &str = "paragraph-properties:margin-left";
    pub const MARGIN_RIGHT: &str = "paragraph-properties:margin-right";
    pub const TEXT_INDENT: &str = "paragraph-properties:text-indent";
    pub const MARGIN_TOP: &str = "paragraph-properties:margin-top";
    pub const MARGIN_BOTTOM: &str = "paragraph-properties:margin-bottom";
    /// `fo:line-height` — fixed (Exact) line spacing.
    pub const LINE_HEIGHT_EXACT: &str = "paragraph-properties:line-height";
    /// `style:line-height-at-least` — AtLeast line spacing.
    pub const LINE_HEIGHT_AT_LEAST: &str = "paragraph-properties:line-height-at-least";
    /// `style:line-spacing` — proportional (Auto) line spacing.
    pub const LINE_SPACING: &str = "paragraph-properties:line-spacing";
    pub const KEEP_TOGETHER: &str = "paragraph-properties:keep-together";
    pub const KEEP_WITH_NEXT: &str = "paragraph-properties:keep-with-next";
    pub const WIDOWS: &str = "paragraph-properties:widows";
    pub const ORPHANS: &str = "paragraph-properties:orphans";
    pub const BREAK_BEFORE: &str = "paragraph-properties:break-before";
    pub const FONT_SIZE: &str = "text-properties:font-size";
    pub const TEXT_POSITION: &str = "text-properties:text-position";
    pub const HREF: &str = "text-properties:href";
    pub const TOOLTIP: &str = "text-properties:tooltip";
    /// Synthetic marker on `list` carriers (written as a real
    /// `text:list-style` with a number/bullet level style, never as XML).
    pub const LIST_ORDERED: &str = "list:ordered";
}

/// The paragraph-level direct formatting a carrier style can express, in ODF
/// value form ("center", "1.27cm", "150%", ...).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParagraphDirect {
    pub text_align: Option<String>,
    pub margin_left: Option<String>,
    pub margin_right: Option<String>,
    pub text_indent: Option<String>,
    pub margin_top: Option<String>,
    pub margin_bottom: Option<String>,
    /// `(key, value)` — one of `LINE_HEIGHT_EXACT`, `LINE_HEIGHT_AT_LEAST`,
    /// `LINE_SPACING`.
    pub line_height: Option<(String, String)>,
    pub keep_together: bool,
    pub keep_with_next: bool,
    /// `Some(true)` — widows/orphans 2 (control on); `Some(false)` — 1/1
    /// (explicitly off); `None` — the document did not say.
    pub widow_control: Option<bool>,
    pub break_before_page: bool,
}

impl ParagraphDirect {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Build the `paragraph`-family carrier style for this formatting.
    /// `parent` preserves the paragraph's underlying (named) style so the
    /// reference chain still resolves to it.
    pub fn to_style(&self, name: &str, parent: Option<&str>) -> OdfStyle {
        let mut props: Vec<(String, String)> = Vec::new();
        let mut push = |k: &str, v: &Option<String>| {
            if let Some(v) = v {
                props.push((k.to_string(), v.clone()));
            }
        };
        push(keys::TEXT_ALIGN, &self.text_align);
        push(keys::MARGIN_LEFT, &self.margin_left);
        push(keys::MARGIN_RIGHT, &self.margin_right);
        push(keys::TEXT_INDENT, &self.text_indent);
        push(keys::MARGIN_TOP, &self.margin_top);
        push(keys::MARGIN_BOTTOM, &self.margin_bottom);
        if let Some((k, v)) = &self.line_height {
            props.push((k.clone(), v.clone()));
        }
        if self.keep_together {
            props.push((keys::KEEP_TOGETHER.to_string(), "always".to_string()));
        }
        if self.keep_with_next {
            props.push((keys::KEEP_WITH_NEXT.to_string(), "always".to_string()));
        }
        match self.widow_control {
            Some(true) => {
                props.push((keys::WIDOWS.to_string(), "2".to_string()));
                props.push((keys::ORPHANS.to_string(), "2".to_string()));
            }
            Some(false) => {
                props.push((keys::WIDOWS.to_string(), "1".to_string()));
                props.push((keys::ORPHANS.to_string(), "1".to_string()));
            }
            None => {}
        }
        if self.break_before_page {
            props.push((keys::BREAK_BEFORE.to_string(), "page".to_string()));
        }
        carrier(name, FAMILY_PARAGRAPH, parent, props)
    }
}

/// Generic carrier style constructor.
pub fn carrier(
    name: &str,
    family: &str,
    parent: Option<&str>,
    props: Vec<(String, String)>,
) -> OdfStyle {
    OdfStyle {
        name: name.to_string(),
        family: Some(family.to_string()),
        parent: parent.map(|p| p.to_string()),
        display_name: None,
        properties: props,
    }
}

/// Look a style up by name.
pub fn find_style<'a>(styles: &'a [OdfStyle], name: &str) -> Option<&'a OdfStyle> {
    styles.iter().find(|s| s.name == name)
}

/// Resolve one property off the style table, walking the
/// `style:parent-style-name` chain (the same rule the parser's span
/// resolution applies).
pub fn resolve_prop(styles: &[OdfStyle], style_name: &str, key: &str) -> Option<String> {
    let style = find_style(styles, style_name)?;
    if let Some((_, v)) = style.properties.iter().find(|(k, _)| k == key) {
        return Some(v.clone());
    }
    let parent = style.parent.clone()?;
    resolve_prop(styles, &parent, key)
}

/// Read a paragraph carrier (or a chain ending in one) back off the style
/// table. Returns `None` when the referenced style carries no paragraph
/// direct formatting at all.
pub fn paragraph_direct_from_styles(
    styles: &[OdfStyle],
    style_name: Option<&str>,
) -> Option<ParagraphDirect> {
    let name = style_name?;
    let mut direct = ParagraphDirect {
        text_align: resolve_prop(styles, name, keys::TEXT_ALIGN),
        margin_left: resolve_prop(styles, name, keys::MARGIN_LEFT),
        margin_right: resolve_prop(styles, name, keys::MARGIN_RIGHT),
        text_indent: resolve_prop(styles, name, keys::TEXT_INDENT),
        margin_top: resolve_prop(styles, name, keys::MARGIN_TOP),
        margin_bottom: resolve_prop(styles, name, keys::MARGIN_BOTTOM),
        ..ParagraphDirect::default()
    };
    // Fixed / at-least / proportional line spacing are mutually exclusive.
    if let Some(v) = resolve_prop(styles, name, keys::LINE_HEIGHT_EXACT) {
        direct.line_height = Some((keys::LINE_HEIGHT_EXACT.to_string(), v));
    } else if let Some(v) = resolve_prop(styles, name, keys::LINE_HEIGHT_AT_LEAST) {
        direct.line_height = Some((keys::LINE_HEIGHT_AT_LEAST.to_string(), v));
    } else if let Some(v) = resolve_prop(styles, name, keys::LINE_SPACING) {
        direct.line_height = Some((keys::LINE_SPACING.to_string(), v));
    }
    direct.keep_together =
        resolve_prop(styles, name, keys::KEEP_TOGETHER).is_some_and(|v| v == "always");
    direct.keep_with_next =
        resolve_prop(styles, name, keys::KEEP_WITH_NEXT).is_some_and(|v| v == "always");
    direct.widow_control = match resolve_prop(styles, name, keys::WIDOWS).as_deref() {
        Some("1") => Some(false),
        Some(_) => Some(true),
        None => None,
    };
    direct.break_before_page =
        resolve_prop(styles, name, keys::BREAK_BEFORE).is_some_and(|v| v == "page");
    if direct.is_empty() {
        None
    } else {
        Some(direct)
    }
}

/// The named (underlying) style a carrier's parent points at — the original
/// paragraph style id on the way back into the editor model.
pub fn carrier_parent(styles: &[OdfStyle], style_name: Option<&str>) -> Option<String> {
    let name = style_name?;
    find_style(styles, name)
        .filter(|s| s.family.as_deref() == Some(FAMILY_PARAGRAPH))
        .and_then(|s| s.parent.clone())
}

/// Extended span formatting carried on a `text`-family style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpanDirect {
    /// `fo:font-size` verbatim ("14pt", "14.5pt").
    pub font_size: Option<String>,
    /// `style:text-position` verbatim ("-33% 33%" subscript,
    /// "33% 80%" superscript).
    pub text_position: Option<String>,
}

/// Read extended span properties off the span's referenced style.
pub fn span_direct_from_styles(
    styles: &[OdfStyle],
    style_name: Option<&str>,
) -> Option<SpanDirect> {
    let name = style_name?;
    let direct = SpanDirect {
        font_size: resolve_prop(styles, name, keys::FONT_SIZE),
        text_position: resolve_prop(styles, name, keys::TEXT_POSITION),
    };
    if direct.font_size.is_none() && direct.text_position.is_none() {
        None
    } else {
        Some(direct)
    }
}

/// Read a hyperlink off the span's referenced `link` carrier:
/// `(href, tooltip)`.
pub fn link_direct_from_styles(
    styles: &[OdfStyle],
    style_name: Option<&str>,
) -> Option<(String, Option<String>)> {
    let name = style_name?;
    let style = find_style(styles, name)?;
    if style.family.as_deref() != Some(FAMILY_LINK) {
        return None;
    }
    let href = style
        .properties
        .iter()
        .find(|(k, _)| k == keys::HREF)
        .map(|(_, v)| v.clone())?;
    let tooltip = style
        .properties
        .iter()
        .find(|(k, _)| k == keys::TOOLTIP)
        .map(|(_, v)| v.clone());
    Some((href, tooltip))
}

/// List ordered-ness off a `list` carrier.
pub fn list_ordered(styles: &[OdfStyle], style_name: Option<&str>) -> Option<bool> {
    let name = style_name?;
    let style = find_style(styles, name)?;
    if style.family.as_deref() != Some(FAMILY_LIST) {
        return None;
    }
    style
        .properties
        .iter()
        .find(|(k, _)| k == keys::LIST_ORDERED)
        .map(|(_, v)| v == "true")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraph_carrier_roundtrips_through_the_key_form() {
        let direct = ParagraphDirect {
            text_align: Some("center".into()),
            margin_left: Some("1.27cm".into()),
            text_indent: Some("-0.635cm".into()),
            line_height: Some((keys::LINE_SPACING.into(), "150%".into())),
            keep_with_next: true,
            widow_control: Some(true),
            break_before_page: true,
            ..ParagraphDirect::default()
        };
        let style = direct.to_style("P1", Some("Normal"));
        assert_eq!(style.family.as_deref(), Some(FAMILY_PARAGRAPH));
        assert_eq!(style.parent.as_deref(), Some("Normal"));
        let back = paragraph_direct_from_styles(std::slice::from_ref(&style), Some("P1"))
            .expect("carrier must resolve");
        assert_eq!(back, direct, "paragraph carrier must survive the table");
    }

    #[test]
    fn paragraph_carrier_parent_chain_resolves_child_over_parent() {
        let parent = ParagraphDirect {
            text_align: Some("center".into()),
            ..ParagraphDirect::default()
        }
        .to_style("P0", None);
        let child = ParagraphDirect {
            margin_left: Some("0.635cm".into()),
            ..ParagraphDirect::default()
        }
        .to_style("P1", Some("P0"));
        let styles = vec![parent, child];
        let direct = paragraph_direct_from_styles(&styles, Some("P1")).expect("resolve");
        assert_eq!(direct.text_align.as_deref(), Some("center"));
        assert_eq!(direct.margin_left.as_deref(), Some("0.635cm"));
    }

    #[test]
    fn span_and_link_carriers_resolve() {
        let ts = carrier(
            "TS1",
            FAMILY_TEXT,
            None,
            vec![
                (keys::FONT_SIZE.to_string(), "14pt".to_string()),
                (keys::TEXT_POSITION.to_string(), "-33% 33%".to_string()),
            ],
        );
        let lk = carrier(
            "LK1",
            FAMILY_LINK,
            None,
            vec![
                (keys::HREF.to_string(), "https://example.com".to_string()),
                (keys::TOOLTIP.to_string(), "hint".to_string()),
            ],
        );
        let styles = vec![ts, lk];
        let span = span_direct_from_styles(&styles, Some("TS1")).expect("span carrier");
        assert_eq!(span.font_size.as_deref(), Some("14pt"));
        assert_eq!(span.text_position.as_deref(), Some("-33% 33%"));
        let (href, tooltip) = link_direct_from_styles(&styles, Some("LK1")).expect("link carrier");
        assert_eq!(href, "https://example.com");
        assert_eq!(tooltip.as_deref(), Some("hint"));
    }

    #[test]
    fn list_carrier_reports_ordered_flag() {
        let ol = carrier(
            "OL1",
            FAMILY_LIST,
            None,
            vec![(keys::LIST_ORDERED.to_string(), "true".to_string())],
        );
        let ul = carrier(
            "UL1",
            FAMILY_LIST,
            None,
            vec![(keys::LIST_ORDERED.to_string(), "false".to_string())],
        );
        let styles = vec![ol, ul];
        assert_eq!(list_ordered(&styles, Some("OL1")), Some(true));
        assert_eq!(list_ordered(&styles, Some("UL1")), Some(false));
    }
}

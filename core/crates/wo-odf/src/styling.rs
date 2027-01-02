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
/// Style-table family of a run-marker carrier (complex-field boundaries,
/// comment anchors).
pub const FAMILY_MARKER: &str = "wo-marker";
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
    /// `style:wo-line-rule-auto` — the engine's annotation for an Auto line
    /// rule stated WITHOUT a `w:line` value (the Paragraph dialog writes
    /// `lineRule auto` alone; ODF's proportional spelling needs a number,
    /// so the bare rule rides its own carrier key and restores
    /// `spacing_line_rule=Auto` with `spacing_line` left unset).
    pub const LINE_RULE_AUTO: &str = "paragraph-properties:wo-line-rule-auto";
    /// `fo:text-direction` — the paragraph's writing direction, the ODF
    /// spelling of `w:bidi` ("rtl" carries it; absent = left-to-right).
    pub const TEXT_DIRECTION: &str = "paragraph-properties:text-direction";
    pub const KEEP_TOGETHER: &str = "paragraph-properties:keep-together";
    pub const KEEP_WITH_NEXT: &str = "paragraph-properties:keep-with-next";
    pub const WIDOWS: &str = "paragraph-properties:widows";
    pub const ORPHANS: &str = "paragraph-properties:orphans";
    pub const BREAK_BEFORE: &str = "paragraph-properties:break-before";
    pub const FONT_SIZE: &str = "text-properties:font-size";
    pub const TEXT_POSITION: &str = "text-properties:text-position";
    pub const HREF: &str = "text-properties:href";
    pub const TOOLTIP: &str = "text-properties:tooltip";
    /// `text-properties:wo-hyperlink-rid` — the OOXML relationship id a
    /// linked run carried (`w:hyperlink/@r:id`). ODF hyperlinks carry the
    /// target URL but not the package relationship id, so the exact `rId8`
    /// the op wrote rides the link carrier — the open half reuses it (and
    /// mints the body relationship once per id), so the model's
    /// `hyperlink_rid` / `hyperlink_rels` read back byte-equal.
    pub const RID: &str = "text-properties:wo-hyperlink-rid";
    /// Character highlighting (`fo:background-color` on the text family —
    /// the ODF spelling of the editor's `w:highlight`).
    pub const BACKGROUND: &str = "text-properties:background-color";
    /// `style:text-underline-type` verbatim ("single", "double", …) — the
    /// underline SHAPE beside the `text-underline-style` on/off switch.
    pub const UNDERLINE_TYPE: &str = "text-properties:text-underline-type";
    /// `style:text-underline-style` — the underline on/off switch ("solid",
    /// "none"); "none" is the engine's EXPLICIT no-underline.
    pub const UNDERLINE_STYLE: &str = "text-properties:text-underline-style";
    /// `style:text-line-through-style` — the strike on/off switch ("solid").
    pub const LINE_THROUGH_STYLE: &str = "text-properties:text-line-through-style";
    /// `text-properties:wo-underline` — the engine's exact underline token
    /// (`UnderlineType::as_str`): ODF's underline vocabulary and the engine
    /// token set do not map 1:1 (thick, dashDot), so the exact token rides
    /// its own carrier key and the read half takes it as authoritative.
    pub const WO_UNDERLINE: &str = "text-properties:wo-underline";
    /// `style:text-line-through-type` verbatim ("single", "double") — the
    /// strike-through shape ("double" is the engine's double strike).
    pub const LINE_THROUGH_TYPE: &str = "text-properties:text-line-through-type";
    /// `fo:font-variant` ("small-caps") — the ODF spelling of the engine's
    /// small caps.
    pub const FONT_VARIANT: &str = "text-properties:font-variant";
    /// `fo:text-transform` ("uppercase") — the ODF spelling of the engine's
    /// all caps.
    pub const TEXT_TRANSFORM: &str = "text-properties:text-transform";
    /// `style:font-size-complex` — the complex-script run size (the engine's
    /// `font_size_cs`, `w:szCs`), a real ODF text-properties attribute
    /// beside the western `fo:font-size`.
    pub const FONT_SIZE_COMPLEX: &str = "text-properties:font-size-complex";
    /// Synthetic marker on `list` carriers (written as a real
    /// `text:list-style` with a number/bullet level style, never as XML).
    pub const LIST_ORDERED: &str = "list:ordered";
    /// The run-marker payload of an `MK{n}` carrier: one of the
    /// [`crate::model::TextSpanMarker`] kind names.
    /// `text-properties:wo-revision` — the tracked-change span boundary
    /// stage on a run carrier: "start" opens a revision span, "end" closes
    /// it (the read half resolves the exact marker back off the carrier).
    pub const REVISION_STAGE: &str = "text-properties:wo-revision";
    /// `text-properties:wo-revision-kind` — insertion / deletion (the
    /// local spelling `RevisionKind::as_str` produces).
    pub const REVISION_KIND: &str = "text-properties:wo-revision-kind";
    /// `text-properties:wo-revision-id` — the revision's id.
    pub const REVISION_ID: &str = "text-properties:wo-revision-id";
    /// `text-properties:wo-revision-author` — the revision's author.
    pub const REVISION_AUTHOR: &str = "text-properties:wo-revision-author";
    /// `text-properties:wo-revision-date` — the revision's date.
    pub const REVISION_DATE: &str = "text-properties:wo-revision-date";
    /// `text-properties:wo-revision-pair` — the ODF `text:change-id` token
    /// the save half pairs a Start/End boundary with (the engine's own id
    /// when it minted one, a synthetic `rvt{n}` when it did not — the
    /// pair token NEVER becomes the model's revision id, so a model whose
    /// boundary carried no id reads back with none). The real
    /// `text:changed-region` lane keys its regions and its body
    /// `text:change-start` / `text:change-end` elements on it.
    pub const REVISION_PAIR: &str = "text-properties:wo-revision-pair";
    /// `text-properties:wo-marker` — a run marker (complex-field boundary
    /// or comment anchor) riding a span carrier.
    pub const MARKER: &str = "text-properties:wo-marker";
    /// The marker's string payload (a field instruction chunk, or a
    /// comment id).
    pub const MARKER_VALUE: &str = "text-properties:wo-marker-value";
    /// Paragraph shading (`fo:background-color` on the paragraph family —
    /// the ODF spelling of the editor's `w:shd` fill).
    pub const PARAG_BACKGROUND: &str = "paragraph-properties:background-color";
    pub const BORDER_TOP: &str = "paragraph-properties:border-top";
    pub const BORDER_BOTTOM: &str = "paragraph-properties:border-bottom";
    pub const BORDER_LEFT: &str = "paragraph-properties:border-left";
    pub const BORDER_RIGHT: &str = "paragraph-properties:border-right";
    pub const PADDING_TOP: &str = "paragraph-properties:padding-top";
    pub const PADDING_BOTTOM: &str = "paragraph-properties:padding-bottom";
    pub const PADDING_LEFT: &str = "paragraph-properties:padding-left";
    pub const PADDING_RIGHT: &str = "paragraph-properties:padding-right";
}

/// One paragraph border side in ODF carrier form: the OOXML border style
/// verbatim ("single", "double", …), the width in points (the DOCX
/// eighth-point `w:sz` ÷ 8), the `#RRGGBB` color and the offset in points
/// (`w:space`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BorderSide {
    pub style: String,
    pub width_pt: f64,
    pub color: String,
    pub space_pt: f64,
}

/// The four paragraph border sides (`w:pBdr`) in ODF carrier form.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParagraphBorders {
    pub top: Option<BorderSide>,
    pub bottom: Option<BorderSide>,
    pub left: Option<BorderSide>,
    pub right: Option<BorderSide>,
}

impl BorderSide {
    /// The `fo:border-<side>` attribute value ("1pt solid #000000").
    pub fn to_odf(&self) -> String {
        format!("{}pt {} #{}", fmt_pt(self.width_pt), self.style, self.color)
    }

    /// Parse an `fo:border-<side>` value back ("1pt solid #000000").
    pub fn from_odf(value: &str) -> Option<Self> {
        let mut it = value.split_whitespace();
        let width = length_to_pt(it.next()?)?;
        let style = it.next()?.to_string();
        let color = it
            .next()
            .unwrap_or("#000000")
            .trim_start_matches('#')
            .to_string();
        Some(BorderSide {
            style,
            width_pt: width,
            color,
            space_pt: 0.0,
        })
    }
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
    /// The bare Auto line rule (`w:lineRule="auto"` with no `w:line`):
    /// restores `spacing_line_rule=Auto` on a paragraph whose model carries
    /// no `spacing_line` at all.
    pub line_rule_auto: bool,
    /// Right-to-left paragraph (`w:bidi`), carried as `fo:text-direction`.
    pub rtl: bool,
    pub keep_together: bool,
    pub keep_with_next: bool,
    /// `Some(true)` — widows/orphans 2 (control on); `Some(false)` — 1/1
    /// (explicitly off); `None` — the document did not say.
    pub widow_control: Option<bool>,
    pub break_before_page: bool,
    /// Paragraph shading fill, `#RRGGBB` (`w:shd w:fill`).
    pub background: Option<String>,
    /// The four paragraph border sides (`w:pBdr`).
    pub borders: ParagraphBorders,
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
        if self.line_rule_auto {
            props.push((keys::LINE_RULE_AUTO.to_string(), "auto".to_string()));
        }
        if self.rtl {
            props.push((keys::TEXT_DIRECTION.to_string(), "rtl".to_string()));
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
        if let Some(bg) = &self.background {
            props.push((keys::PARAG_BACKGROUND.to_string(), bg.clone()));
        }
        let sides = [
            (keys::BORDER_TOP, keys::PADDING_TOP, &self.borders.top),
            (
                keys::BORDER_BOTTOM,
                keys::PADDING_BOTTOM,
                &self.borders.bottom,
            ),
            (keys::BORDER_LEFT, keys::PADDING_LEFT, &self.borders.left),
            (keys::BORDER_RIGHT, keys::PADDING_RIGHT, &self.borders.right),
        ];
        for (border_key, padding_key, side) in sides {
            if let Some(side) = side {
                props.push((border_key.to_string(), side.to_odf()));
                props.push((
                    padding_key.to_string(),
                    format!("{}pt", fmt_pt(side.space_pt)),
                ));
            }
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
    // The bare Auto rule (no proportional value beside it) — the Paragraph
    // dialog's `lineRule auto` without a `w:line`.
    direct.line_rule_auto = resolve_prop(styles, name, keys::LINE_RULE_AUTO)
        .is_some_and(|v| v == "auto");
    // `fo:text-direction="rtl"` is the ODF spelling of `w:bidi`.
    direct.rtl =
        resolve_prop(styles, name, keys::TEXT_DIRECTION).is_some_and(|v| v == "rtl");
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
    direct.background = resolve_prop(styles, name, keys::PARAG_BACKGROUND);
    let side = |border_key: &str, padding_key: &str| {
        resolve_prop(styles, name, border_key)
            .and_then(|v| BorderSide::from_odf(v.as_str()))
            .map(|mut s| {
                if let Some(space) =
                    resolve_prop(styles, name, padding_key).and_then(|v| length_to_pt(v.as_str()))
                {
                    s.space_pt = space;
                } else {
                    s.space_pt = 1.0;
                }
                s
            })
    };
    direct.borders = ParagraphBorders {
        top: side(keys::BORDER_TOP, keys::PADDING_TOP),
        bottom: side(keys::BORDER_BOTTOM, keys::PADDING_BOTTOM),
        left: side(keys::BORDER_LEFT, keys::PADDING_LEFT),
        right: side(keys::BORDER_RIGHT, keys::PADDING_RIGHT),
    };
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
    /// Character highlighting fill, `#RRGGBB` (`fo:background-color` —
    /// the ODF spelling of the editor's `w:highlight`).
    pub background: Option<String>,
    /// The underline shape: the `style:text-underline-type` verbatim
    /// ("single", "double", …) or the carried engine token
    /// ([`keys::WO_UNDERLINE`], authoritative when present). `None` = the
    /// style says nothing about the underline shape.
    pub underline_type: Option<String>,
    /// The underline on/off switch (`style:text-underline-style`): "none"
    /// is the engine's EXPLICIT no-underline (`UnderlineType::None`), not
    /// the absence of a value.
    pub underline_style: Option<String>,
    /// The strike-through shape (`style:text-line-through-type` verbatim —
    /// "single" is the plain strike, "double" the double strike).
    pub line_through_type: Option<String>,
    /// Small caps (`fo:font-variant="small-caps"`).
    pub font_variant: Option<String>,
    /// All caps (`fo:text-transform="uppercase"`).
    pub text_transform: Option<String>,
    /// The complex-script run size verbatim (`style:font-size-complex` —
    /// the engine's `font_size_cs`).
    pub font_size_complex: Option<String>,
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
        background: resolve_prop(styles, name, keys::BACKGROUND),
        underline_type: resolve_prop(styles, name, keys::WO_UNDERLINE)
            .or_else(|| resolve_prop(styles, name, keys::UNDERLINE_TYPE)),
        underline_style: resolve_prop(styles, name, keys::UNDERLINE_STYLE),
        line_through_type: resolve_prop(styles, name, keys::LINE_THROUGH_TYPE),
        font_variant: resolve_prop(styles, name, keys::FONT_VARIANT),
        text_transform: resolve_prop(styles, name, keys::TEXT_TRANSFORM),
        font_size_complex: resolve_prop(styles, name, keys::FONT_SIZE_COMPLEX),
    };
    if direct == SpanDirect::default() {
        None
    } else {
        Some(direct)
    }
}

/// Read a span's run marker off its referenced carrier style: the marker
/// kind from [`keys::MARKER`], the string payload (instruction chunk /
/// comment id) from [`keys::MARKER_VALUE`]. `None` when the style carries
/// no marker at all.
pub fn span_marker_from_styles(
    styles: &[OdfStyle],
    style_name: Option<&str>,
) -> Option<crate::model::TextSpanMarker> {
    use crate::model::TextSpanMarker;
    let name = style_name?;
    match resolve_prop(styles, name, keys::MARKER)?.as_str() {
        "field-begin" => Some(TextSpanMarker::FieldBegin {
            dirty: false,
            locked: false,
        }),
        "field-instruction" => Some(TextSpanMarker::FieldInstruction(
            resolve_prop(styles, name, keys::MARKER_VALUE).unwrap_or_default(),
        )),
        "field-separate" => Some(TextSpanMarker::FieldSeparate),
        "field-end" => Some(TextSpanMarker::FieldEnd),
        "comment-start" => Some(TextSpanMarker::CommentStart(
            resolve_prop(styles, name, keys::MARKER_VALUE).unwrap_or_default(),
        )),
        "comment-end" => Some(TextSpanMarker::CommentEnd(
            resolve_prop(styles, name, keys::MARKER_VALUE).unwrap_or_default(),
        )),
        "comment-reference" => Some(TextSpanMarker::CommentReference(
            resolve_prop(styles, name, keys::MARKER_VALUE).unwrap_or_default(),
        )),
        _ => None,
    }
}

/// The marker kind + payload of a [`crate::model::TextSpanMarker`], in
/// carrier form: `("field-begin", None)`, `("field-instruction", Some(" PAGE "))`, …
pub fn marker_to_props(marker: &crate::model::TextSpanMarker) -> (&'static str, Option<String>) {
    use crate::model::TextSpanMarker;
    match marker {
        TextSpanMarker::FieldBegin { .. } => ("field-begin", None),
        TextSpanMarker::FieldInstruction(v) => ("field-instruction", Some(v.clone())),
        TextSpanMarker::FieldSeparate => ("field-separate", None),
        TextSpanMarker::FieldEnd => ("field-end", None),
        TextSpanMarker::CommentStart(v) => ("comment-start", Some(v.clone())),
        TextSpanMarker::CommentEnd(v) => ("comment-end", Some(v.clone())),
        TextSpanMarker::CommentReference(v) => ("comment-reference", Some(v.clone())),
    }
}

/// "1.5pt" / "1pt" / "0.375pt" -> points.
pub fn length_to_pt(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    let number = trimmed[..split].trim().parse::<f64>().ok()?;
    match trimmed[split..].trim().to_ascii_lowercase().as_str() {
        "pt" | "" => Some(number),
        "cm" => Some(number * 28.3465),
        "mm" => Some(number * 2.83465),
        "in" => Some(number * 72.0),
        "px" => Some(number * 0.75),
        _ => Some(number),
    }
}

/// Points -> the compact ODF length ("1pt", "0.375pt", "1.5pt").
pub fn fmt_pt(pt: f64) -> String {
    let rounded = (pt * 1000.0).round() / 1000.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}pt", rounded.round() as i64)
    } else {
        let s = format!("{rounded}");
        s.trim_end_matches('0').trim_end_matches('.').to_string() + "pt"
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
            background: Some("#D9D9D9".into()),
            borders: ParagraphBorders {
                top: Some(BorderSide {
                    style: "single".into(),
                    width_pt: 1.0,
                    color: "000000".into(),
                    space_pt: 1.0,
                }),
                left: Some(BorderSide {
                    style: "single".into(),
                    width_pt: 1.0,
                    color: "000000".into(),
                    space_pt: 1.0,
                }),
                ..ParagraphBorders::default()
            },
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
    fn marker_carrier_roundtrips_through_the_key_form() {
        use crate::model::TextSpanMarker;
        for marker in [
            TextSpanMarker::FieldBegin {
                dirty: false,
                locked: false,
            },
            TextSpanMarker::FieldInstruction(" TOC \\o \"1-3\" \\h".into()),
            TextSpanMarker::FieldSeparate,
            TextSpanMarker::FieldEnd,
            TextSpanMarker::CommentStart("7".into()),
            TextSpanMarker::CommentEnd("7".into()),
            TextSpanMarker::CommentReference("7".into()),
        ] {
            let (kind, value) = marker_to_props(&marker);
            let mut props = vec![(keys::MARKER.to_string(), kind.to_string())];
            if let Some(v) = &value {
                props.push((keys::MARKER_VALUE.to_string(), v.clone()));
            }
            let style = carrier("MK1", FAMILY_MARKER, None, props);
            let back = span_marker_from_styles(std::slice::from_ref(&style), Some("MK1"))
                .expect("marker carrier must resolve");
            assert_eq!(
                marker_to_props(&back),
                (kind, value),
                "{kind} must round-trip"
            );
        }
    }

    /// The extended span carrier (P6a's style rows): the underline SHAPE
    /// (exact engine token + the ODF type beside it), the double strike,
    /// the caps pair, the complex-script size — every key round-trips
    /// through the carrier table, and an untouched style resolves to None
    /// (no invented defaults).
    #[test]
    fn span_carrier_extended_style_classes_roundtrip_through_the_key_form() {
        let props = |k: &str, v: &str| vec![(k.to_string(), v.to_string())];
        let style_of = |props: Vec<(String, String)>| carrier("TS9", FAMILY_TEXT, None, props);
        let read = |style: &OdfStyle| span_direct_from_styles(std::slice::from_ref(style), Some("TS9"));

        // The underline shape: the carried engine token wins over the ODF
        // type attribute; the explicit "none" style is the None underline.
        let s = style_of(props(keys::WO_UNDERLINE, "Wave"));
        let d = read(&s).expect("underline carrier must resolve");
        assert_eq!(d.underline_type.as_deref(), Some("Wave"));
        let s = style_of(props(keys::UNDERLINE_TYPE, "double"));
        let d = read(&s).expect("underline type carrier must resolve");
        assert_eq!(d.underline_type.as_deref(), Some("double"));
        let s = style_of(props(keys::UNDERLINE_STYLE, "none"));
        let d = read(&s).expect("underline none carrier must resolve");
        assert_eq!(d.underline_style.as_deref(), Some("none"));
        assert_eq!(d.underline_type, None, "no shape is invented for none");

        // Double strike + the caps pair + the complex-script size.
        let s = style_of(props(keys::LINE_THROUGH_TYPE, "double"));
        let d = read(&s).expect("line-through carrier must resolve");
        assert_eq!(d.line_through_type.as_deref(), Some("double"));
        let s = style_of(props(keys::FONT_VARIANT, "small-caps"));
        let d = read(&s).expect("font-variant carrier must resolve");
        assert_eq!(d.font_variant.as_deref(), Some("small-caps"));
        let s = style_of(props(keys::TEXT_TRANSFORM, "uppercase"));
        let d = read(&s).expect("text-transform carrier must resolve");
        assert_eq!(d.text_transform.as_deref(), Some("uppercase"));
        let s = style_of(props(keys::FONT_SIZE_COMPLEX, "13pt"));
        let d = read(&s).expect("cs-size carrier must resolve");
        assert_eq!(d.font_size_complex.as_deref(), Some("13pt"));

        // A style with NO text properties resolves to no direct at all.
        let plain = carrier("TS8", FAMILY_TEXT, None, vec![]);
        assert!(
            read(&plain).is_none(),
            "an empty carrier must not invent formatting"
        );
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

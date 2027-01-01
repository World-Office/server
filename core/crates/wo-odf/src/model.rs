use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// ODF document type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OdfType {
    Text,         // ODT
    Spreadsheet,  // ODS
    Presentation, // ODP
    Drawing,      // ODG
    Chart,        // ODC
    Formula,      // ODF
    Unknown,
}

impl std::fmt::Display for OdfType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OdfType::Text => write!(f, "odt"),
            OdfType::Spreadsheet => write!(f, "ods"),
            OdfType::Presentation => write!(f, "odp"),
            OdfType::Drawing => write!(f, "odg"),
            OdfType::Chart => write!(f, "odc"),
            OdfType::Formula => write!(f, "odf"),
            OdfType::Unknown => write!(f, "odf"),
        }
    }
}

/// Parsed ODF document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfDocument {
    /// Document type (ODT, ODS, ODP, etc.).
    pub doc_type: OdfType,
    /// ODF version (e.g., "1.2", "1.3").
    pub version: String,
    /// Document metadata.
    pub metadata: OdfMetadata,
    /// Document content — text paragraphs for ODT, cell data for ODS, slides for ODP.
    pub content: OdfContent,
    /// Manifest entries (file paths in the ZIP).
    pub manifest: Vec<OdfManifestEntry>,
    /// Font face declarations.
    pub fonts: Vec<OdfFontFace>,
    /// Named styles (go to styles.xml).
    pub styles: Vec<OdfStyle>,
    /// Automatic cell styles for spreadsheets (emitted in content.xml).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automatic_cell_styles: Vec<OdfStyle>,
}

/// ODF document metadata.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OdfMetadata {
    pub title: Option<String>,
    pub creator: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub keywords: Option<String>,
    pub language: Option<String>,
    pub date: Option<String>,
    pub modified: Option<String>,
    pub generator: Option<String>,
    pub category: Option<String>,
}

/// Document content varies by type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OdfContent {
    /// ODT: paragraphs of text, lists, images, sections
    Text {
        content: Vec<OdfTextContent>,
        page_layouts: Vec<OdfPageLayout>,
        sections: Vec<OdfSection>,
    },
    /// ODS: sheets with cell data
    Spreadsheet { sheets: Vec<SpreadsheetSheet> },
    /// ODP: slides
    Presentation { slides: Vec<PresentationSlide> },
    /// Generic / unknown
    Generic,
}

/// A text paragraph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextParagraph {
    pub text: String,
    pub style_name: Option<String>,
    /// Inline spans with formatting.
    pub spans: Vec<TextSpan>,
}

/// A text heading.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextHeading {
    pub text: String,
    pub level: u32,
    pub style_name: Option<String>,
    /// The heading's inline spans (a styled run inside a heading). Empty
    /// means the heading carries plain `text` only — the serializer falls
    /// back to the plain text, the parser falls back to one span-less
    /// heading. ODF allows `text:span` children inside `text:h`, so styled
    /// heading runs survive the package.
    #[serde(default)]
    pub spans: Vec<TextSpan>,
}

/// An ODF text field carried inline in a span. The span's text is the
/// field's cached result — what the package stores inside the field
/// element and what renders until a consumer recalculates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextSpanField {
    /// `text:page-number` — the current page's number.
    PageNumber,
    /// `text:page-count` — the document's total page count.
    PageCount,
}

/// The OMML math a span carries (`math:math` — the ODF spelling of the
/// DOCX `m:oMath`/`m:oMathPara` run object). The ODF data model is MathML;
/// WO's equation model is OMML, so the package carries BOTH: the OMML
/// verbatim (byte-exact, in a `math:annotation encoding="WoOmml"` CDATA
/// annotation) and the linear text (`encoding="WoLinear"`, what consumers
/// that cannot read OMML render). The verbatim annotation is what makes the
/// canonical ODT save→reload byte-exact for the equation family.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpanMath {
    /// The OMML subtree byte-exact (`<m:oMathPara>…</m:oMathPara>` for
    /// display math, `<m:oMath>…</m:oMath>` inline).
    pub verbatim: String,
    /// The linear form (every `m:t` chunk in document order) — the span's
    /// renderable text.
    pub linear_text: String,
    /// True when the math is a display equation (`m:oMathPara`, its own
    /// paragraph level) — serialized as `math:display="block"`.
    pub display: bool,
}

/// An inline text span.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    pub style_name: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Strikethrough (`style:text-line-through-style="solid"`).
    #[serde(default)]
    pub strike: bool,
    /// Typeface name (`style:font-name`), e.g. "Arial".
    #[serde(default)]
    pub font: Option<String>,
    /// Font color as `#RRGGBB` (`fo:color`).
    #[serde(default)]
    pub color: Option<String>,
    /// An ODF text field the span wraps (`text:page-number` inside a
    /// header, insertPageNumber). A field span carries no character
    /// style — the element IS the content.
    #[serde(default)]
    pub field: Option<TextSpanField>,
    /// A run marker the span carries back into the editor model: a
    /// complex-field boundary (begin / instruction / separate / end) or a
    /// comment-range anchor (start / end / reference). Marker spans
    /// reference an `MK{n}` carrier style whose properties name the
    /// marker, so a paragraph's marker-run structure (and with it every
    /// run index) survives the package. Plain text spans keep `None`.
    #[serde(default)]
    pub marker: Option<TextSpanMarker>,
    /// OMML math the span carries (`math:math`). A math span carries no
    /// character style — the element IS the content, like a field span.
    #[serde(default)]
    pub math: Option<TextSpanMath>,
}

/// The run markers a span can carry (mirrors the DOCX `FieldMarker` /
/// `CommentAnchor` run vocabulary — the carrier form rides the ODF style
/// table, so no foreign XML vocabulary is needed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextSpanMarker {
    /// A complex field's begin boundary.
    FieldBegin {
        /// `w:dirty="true"` — the consumer should recalculate.
        dirty: bool,
        /// `w:fldLock="true"` — recalculation forbidden.
        locked: bool,
    },
    /// A complex field's instruction chunk (`w:instrText`).
    FieldInstruction(String),
    /// The instruction/result boundary of a complex field.
    FieldSeparate,
    /// A complex field's end boundary.
    FieldEnd,
    /// The start of a commented range (the shared comment id).
    CommentStart(String),
    /// The end of a commented range.
    CommentEnd(String),
    /// The comment anchor (`w:commentReference`).
    CommentReference(String),
}

/// A table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfTable {
    pub name: Option<String>,
    pub rows: Vec<TableRow>,
    pub num_columns: usize,
}

/// A table row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
}

/// A table cell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableCell {
    pub text: String,
    pub row_span: u32,
    pub col_span: u32,
    pub cell_type: CellType,
    pub value: Option<f64>,
}

/// Cell data type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellType {
    String,
    Number,
    Boolean,
    Date,
    Percentage,
    Currency,
}

/// A spreadsheet sheet.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SpreadsheetSheet {
    pub name: String,
    pub rows: Vec<SpreadsheetRow>,
    pub max_column: usize,
    /// Column widths (column index -> width in points)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_widths: Option<BTreeMap<u32, f32>>,
    /// Row heights (row index -> height in points)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_heights: Option<BTreeMap<u32, f32>>,
}

/// A spreadsheet row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadsheetRow {
    pub row_num: u32,
    pub cells: Vec<SpreadsheetCell>,
}

/// A spreadsheet cell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpreadsheetCell {
    pub column: u32,
    pub row: u32,
    pub text: String,
    pub value: Option<f64>,
    pub formula: Option<String>,
    pub cell_type: CellType,
    /// Number of columns this cell spans (for merged cells)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_span: Option<u32>,
    /// Number of rows this cell spans (for merged cells)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_span: Option<u32>,
    /// Style name for this cell (references automatic style in content.xml)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_name: Option<String>,
}

/// Slide background (solid color only for F-306; gradient/image fields are future work).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdpSlideBackground {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
}

/// A presentation slide.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresentationSlide {
    pub name: Option<String>,
    pub text_content: String,
    /// Notes text.
    pub notes: Option<String>,
    /// Shapes on this slide (ODP-specific).
    pub shapes: Vec<OdpShape>,
    /// Slide transition effect.
    pub transition: Option<OdpTransition>,
    /// Reference to a slide layout.
    pub slide_layout: Option<String>,
    /// Slide background (solid color).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<OdpSlideBackground>,
    /// F-306: master page reference (draw:master-page-name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master_page: Option<String>,
}

/// A manifest entry from META-INF/manifest.xml.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfManifestEntry {
    pub path: String,
    pub media_type: Option<String>,
    pub full_path: Option<String>,
    pub version: Option<String>,
}

/// A font face declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfFontFace {
    pub name: String,
    pub font_family: Option<String>,
    pub font_style: Option<String>,
    pub font_weight: Option<String>,
}

/// An automatic or named style.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfStyle {
    pub name: String,
    pub family: Option<String>,
    pub parent: Option<String>,
    pub display_name: Option<String>,
    pub properties: Vec<(String, String)>,
}

/// A list (ordered or unordered).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfList {
    pub list_style_name: Option<String>,
    pub items: Vec<OdfListItem>,
    pub list_type: OdfListType,
    pub continue_numbering: bool,
    pub start_value: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OdfListType {
    Unordered,
    Ordered,
}

/// A list item, which may contain paragraphs and nested lists.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfListItem {
    pub content: Vec<OdfTextContent>,
    pub nesting_level: u32,
}

/// Content that can appear in text: paragraphs, headings, lists, images, tables.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OdfTextContent {
    Paragraph(TextParagraph),
    Heading(TextHeading),
    List(OdfList),
    Image(OdfImage),
    /// An embedded object — a chart (`draw:frame` + `draw:object` referencing
    /// an `Object N/content.xml` chart document). The typed chart the
    /// embedded document carries lives in [`OdfObject::chart`].
    Object(OdfObject),
    Table(OdfTable),
}

/// An embedded object in the document body: the frame geometry (the
/// `draw:frame` attributes) plus the embedded chart document it references.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfObject {
    /// The package path the `xlink:href` points at (e.g. `./Object 1`).
    pub href: String,
    /// The frame's `svg:width` / `svg:height`.
    pub width: Option<String>,
    pub height: Option<String>,
    /// The frame's `text:anchor-type` (`as-char` = inline, else floated).
    pub anchor_type: Option<String>,
    /// The floated frame's `svg:x` / `svg:y` offsets.
    pub x: Option<String>,
    pub y: Option<String>,
    /// The engine's text-wrap token the frame carries (`wo:wrap`).
    pub wrap: Option<String>,
    /// The engine's float alignment token (`wo:float-align`).
    pub float_align: Option<String>,
    /// The typed chart the embedded document carries.
    pub chart: Option<crate::chart::OdfChart>,
}

/// An image reference in the document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfImage {
    pub href: String,
    pub name: Option<String>,
    pub alt_text: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
    /// Raw image data extracted from ZIP (if available).
    pub data: Option<Vec<u8>>,
    pub content_type: Option<String>,
}

/// A section in the document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfSection {
    pub name: Option<String>,
    pub style_name: Option<String>,
    pub content: Vec<OdfTextContent>,
    pub protected: bool,
}

/// Page layout properties.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdfPageLayout {
    pub name: String,
    pub page_width: Option<String>,
    pub page_height: Option<String>,
    pub margin_top: Option<String>,
    pub margin_bottom: Option<String>,
    pub margin_left: Option<String>,
    pub margin_right: Option<String>,
    pub orientation: Option<String>,
    /// The default master page's running header, as paragraphs
    /// (`office:master-styles` / `style:master-page` / `style:header` —
    /// insertHeaderFooter's carrier). `None` when the page has no header.
    #[serde(default)]
    pub header: Option<Vec<OdfTextContent>>,
    /// The default master page's running footer (`style:footer`).
    #[serde(default)]
    pub footer: Option<Vec<OdfTextContent>>,
    /// The OOXML `w:sectPr` children the DocxBody↔OdfDocument bridge carries
    /// verbatim (geometry, columns, doc grid, …) — the exact-shape carrier
    /// that makes `DocxBody::raw_sect_pr` survive an ODT save/reload
    /// byte-for-byte. The serializer emits them as foreign `w:`-namespace
    /// elements inside the `style:page-layout` (ODF permits foreign elements
    /// there), the parser reads them back, and the bridge rebuilds
    /// `raw_sect_pr` from them. Empty for a plain ODF page layout.
    #[serde(default)]
    pub sect_children: Vec<OdfSectChild>,
}

/// One OOXML `w:sectPr` child, as the bridge carries it through the ODT
/// package: the element's local name (the `w:` namespace's), its attributes
/// in document order (full spelling — `w:w`, `r:id`, …, values decoded), and
/// nested children (`w:col` inside `w:cols`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OdfSectChild {
    /// The element's local name — `"pgSz"`, `"pgMar"`, `"cols"`, `"docGrid"`.
    pub name: String,
    /// `(full attribute name, decoded value)` in document order.
    pub attrs: Vec<(String, String)>,
    /// Nested elements (`w:col` children of `w:cols`).
    #[serde(default)]
    pub children: Vec<OdfSectChild>,
}

/// A `w:sectPr`'s geometry facets the ODF page-layout attributes mirror:
/// `w:pgSz/@w:w|w:h` and `w:pgMar/@w:top|bottom|left|right`, twips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OdfSectGeometry {
    /// `w:pgSz/@w:w` — page width.
    pub w: i32,
    /// `w:pgSz/@w:h` — page height.
    pub h: i32,
    /// `w:pgMar/@w:top`.
    pub top: i32,
    /// `w:pgMar/@w:bottom`.
    pub bottom: i32,
    /// `w:pgMar/@w:left`.
    pub left: i32,
    /// `w:pgMar/@w:right`.
    pub right: i32,
}

impl OdfSectChild {
    /// The attribute's decoded value by full name (`"w:w"`, `"r:id"`).
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The first nested child with the given local name (`"col"`).
    pub fn child(&self, name: &str) -> Option<&OdfSectChild> {
        self.children.iter().find(|c| c.name == name)
    }

    /// The element as OOXML spelling: `<w:name a="v"/>`, or
    /// `<w:name a="v">children</w:name>`. Attribute values are re-escaped, so
    /// the output is valid XML whose parsed form equals the carried child.
    pub fn to_xml(&self) -> String {
        let mut xml = format!("<w:{}", self.name);
        for (n, v) in &self.attrs {
            xml.push_str(&format!(" {}=\"{}\"", n, escape_attr(v)));
        }
        if self.children.is_empty() {
            xml.push_str("/>");
        } else {
            xml.push('>');
            for c in &self.children {
                xml.push_str(&c.to_xml());
            }
            xml.push_str(&format!("</w:{}>", self.name));
        }
        xml
    }

    /// Scan the OOXML `w:sectPr` fragment's children — name, attributes in
    /// document order, nested children — the exact input
    /// [`OdfSectChild::sect_pr_xml`] needs to rebuild the fragment
    /// byte-for-byte. Non-`w:` children are skipped; a fragment without a
    /// `w:sectPr` wrapper yields nothing.
    pub fn parse_sect_children(raw: &str) -> Vec<OdfSectChild> {
        let raw = raw.trim();
        let Some(gt) = raw.find('>') else {
            return Vec::new();
        };
        // `<w:sectPr/>` (self-closed) or a wrapper that never opens: no children.
        if raw[..gt].ends_with('/') {
            return Vec::new();
        }
        let body = &raw[gt + 1..];
        let body = match body.find("</w:sectPr") {
            Some(at) => &body[..at],
            None => body,
        };
        scan_sect_elements(body)
    }

    /// The children back as a `w:sectPr` fragment — the exact input spelling
    /// [`OdfSectChild::parse_sect_children`] scanned, byte-for-byte. `None`
    /// for an empty list (no stated section setup).
    pub fn sect_pr_xml(children: &[OdfSectChild]) -> Option<String> {
        if children.is_empty() {
            return None;
        }
        let mut xml = String::from("<w:sectPr>");
        for c in children {
            xml.push_str(&c.to_xml());
        }
        xml.push_str("</w:sectPr>");
        Some(xml)
    }
}

/// The `w:sectPr` children's geometry: the `w:pgSz` / `w:pgMar` attribute
/// values (`OdfSectChild::parse_sect_children`'s output), or `None` when the
/// section states no size.
pub fn sect_geometry_of(children: &[OdfSectChild]) -> Option<OdfSectGeometry> {
    let sz = children.iter().find(|c| c.name == "pgSz")?;
    let geo = |name: &str| sz.attr(name).and_then(twips_of_length);
    let mar = children.iter().find(|c| c.name == "pgMar");
    let mar_geo = |name: &str| mar.and_then(|m| m.attr(name)).and_then(twips_of_length);
    Some(OdfSectGeometry {
        w: geo("w:w")?,
        h: geo("w:h")?,
        top: mar_geo("w:top").unwrap_or(0),
        bottom: mar_geo("w:bottom").unwrap_or(0),
        left: mar_geo("w:left").unwrap_or(0),
        right: mar_geo("w:right").unwrap_or(0),
    })
}

/// Twips → an ODF `fo:` length ("21.5900cm"): 1440 twips = 1 in = 2.54 cm,
/// written with four decimals. Neighbouring twip values differ by
/// 127/72000 ≈ 0.00176 cm — twenty fourth-decimal units — so the string
/// distinguishes every twip value and [`twips_of_length`] parses it back
/// exactly (the round-trip error is < 0.03 twips, rounding restores the
/// original).
pub fn cm_of_twips(tw: i32) -> String {
    format!("{:.4}cm", tw as f64 * 127.0 / 72_000.0)
}

/// An ODF/`fo:` length ("21.59cm", "25.4mm", "1in", "72pt", "6pc") → twips,
/// rounded — 1440 twips = 1 in = 2.54 cm. `None` when the string carries no
/// parsable length.
pub fn twips_of_length(s: &str) -> Option<i32> {
    let trimmed = s.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    let number = trimmed[..split].trim().parse::<f64>().ok()?;
    let twips = match trimmed[split..].trim().to_ascii_lowercase().as_str() {
        "cm" => number * 72_000.0 / 127.0,
        "mm" => number * 7_200.0 / 127.0,
        "in" | "\"" => number * 1440.0,
        "pt" => number * 20.0,
        "pc" => number * 240.0,
        "twip" | "" => number,
        _ => return None,
    };
    Some(twips.round() as i32)
}

/// XML-escape an attribute value (the scanner's values are decoded).
fn escape_attr(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Scan a run of sibling XML elements into [`OdfSectChild`]s (only `w:`
/// namespaced ones — other namespaces are skipped whole). A minimal
/// string-level scan: attributes keep document order, values are decoded
/// (`&amp;` et al), nested children (`w:cols`/`w:col`) recurse.
fn scan_sect_elements(body: &str) -> Vec<OdfSectChild> {
    let b = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if body[i..].starts_with("</") {
            // A stray close tag (no matching open at this level): skip it.
            match body[i..].find('>') {
                Some(gt) => i += gt + 1,
                None => break,
            }
            continue;
        }
        let Some(mut parse) = scan_one_element(body, i) else {
            break;
        };
        i = parse.next;
        if let Some(child) = parse.element.take() {
            out.push(child);
        }
    }
    out
}

/// One element scan at `at`: name (must be `w:` prefixed), attributes in
/// order, nested children. Returns the element (None when the name is not
/// `w:` — the caller skips it) and the offset after the element.
fn scan_one_element(body: &str, at: usize) -> Option<ScanedElement> {
    let b = body.as_bytes();
    let mut i = at + 1; // past '<'
    let name_start = i;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    let full_name = &body[name_start..i];
    let name = full_name.strip_prefix("w:")?;
    let mut element = OdfSectChild {
        name: name.to_string(),
        attrs: Vec::new(),
        children: Vec::new(),
    };
    // Attributes: name = "value" pairs until '/' or '>'.
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        if b[i] == b'/' || b[i] == b'>' {
            break;
        }
        let an_start = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let attr_name = &body[an_start..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            // Attribute without a value (not legal in the sectPr shapes): skip.
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || (b[i] != b'"' && b[i] != b'\'') {
            return None;
        }
        let quote = b[i];
        i += 1;
        let v_start = i;
        while i < b.len() && b[i] != quote {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        element
            .attrs
            .push((attr_name.to_string(), decode_entities(&body[v_start..i])));
        i += 1; // past the closing quote
    }
    if b[i] == b'/' {
        // Self-closed.
        let gt = body[i..].find('>')?;
        return Some(ScanedElement {
            element: Some(element),
            next: i + gt + 1,
        });
    }
    i += 1; // past '>'
            // Children until the matching close tag (absolute offset tracking — a
            // mismatched close tag shifts the scan window without moving `base`).
    let close = format!("</w:{}>", name);
    let mut base = i;
    loop {
        // clippy::question_mark says `?` here — WRONG for this site: the let-else is
        // inside `loop`, so `?` would return None from scan_one_element instead of
        // ending one scan attempt. keep the let-else (CI runs clippy -D warnings).
        #[allow(clippy::question_mark)]
        let Some(rel) = body[base..].find("</w:") else {
            return None;
        };
        let inner = &body[base..base + rel];
        let mut kids = scan_sect_elements(inner);
        element.children.append(&mut kids);
        let after = &body[base + rel..];
        if after.starts_with(&close) {
            return Some(ScanedElement {
                element: Some(element),
                next: base + rel + close.len(),
            });
        }
        // A different element's close tag: keep scanning past it.
        let gt = after.find('>')?;
        base += rel + gt + 1;
    }
}

struct ScanedElement {
    element: Option<OdfSectChild>,
    next: usize,
}

/// Decode the five XML entities an attribute value may carry (numeric
/// character references stay as-is — the sectPr values are numbers/enums).
fn decode_entities(v: &str) -> String {
    if !v.contains('&') {
        return v.to_string();
    }
    v.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// ODP shape types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OdpShapeType {
    Rect,
    Ellipse,
    Line,
    Connector,
    TextBox,
    Image,
    CustomShape,
}

/// A shape on an ODP slide.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdpShape {
    pub id: Option<String>,
    pub shape_type: OdpShapeType,
    pub x: String,
    pub y: String,
    pub width: String,
    pub height: String,
    pub z_index: Option<i32>,
    pub rotation: Option<String>,
    pub fill_color: Option<String>,
    pub stroke_color: Option<String>,
    pub stroke_width: Option<String>,
    pub text_content: Option<String>,
    pub image_ref: Option<OdpImageRef>,
    pub style_name: Option<String>,
}

/// Reference to an image within ODP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdpImageRef {
    pub href: String,
    pub name: Option<String>,
    pub data: Option<Vec<u8>>,
    pub content_type: Option<String>,
}

/// Slide transition effect.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdpTransition {
    pub type_name: Option<String>,
    pub duration: Option<String>,
    pub direction: Option<String>,
    pub speed: Option<String>,
}

#[cfg(test)]
mod sect_children_tests {
    use super::*;
    use crate::OdfParser;
    use crate::OdfSerializer;

    /// The boot fixture's shape plus every facet the ops can write: section
    /// type, geometry, margins with header/footer/gutter, paper source, a
    /// two-column setup with per-column widths, the doc grid.
    const RAW: &str = r#"<w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="12240" w:h="15840" w:orient="landscape"/><w:pgMar w:top="1080" w:right="999" w:bottom="720" w:left="1234" w:header="666" w:footer="777" w:gutter="88"/><w:paperSrc w:val="7"/><w:cols w:num="2" w:space="720"><w:col w:w="3600" w:space="720"/><w:col w:w="3600" w:space="720"/></w:cols><w:docGrid w:linePitch="360"/></w:sectPr>"#;

    #[test]
    fn scanner_rebuilds_the_fragment_byte_for_byte() {
        let children = OdfSectChild::parse_sect_children(RAW);
        assert_eq!(children.len(), 6, "every w: child must be scanned");
        assert_eq!(
            OdfSectChild::sect_pr_xml(&children).as_deref(),
            Some(RAW),
            "the scanned children must rebuild the fragment byte-for-byte"
        );
        // Attribute order and nested children survive the scan.
        let cols = children.iter().find(|c| c.name == "cols").expect("cols");
        assert_eq!(cols.attr("w:num"), Some("2"));
        assert_eq!(cols.attr("w:space"), Some("720"));
        assert_eq!(cols.children.len(), 2, "the w:col children must recurse");
        assert_eq!(cols.children[0].attr("w:w"), Some("3600"));
        // A fragment without a wrapper, and a self-closed one, yield nothing.
        assert!(OdfSectChild::parse_sect_children("not xml at all").is_empty());
        assert!(OdfSectChild::parse_sect_children("<w:sectPr/>").is_empty());
    }

    #[test]
    fn sect_geometry_reads_pgsz_pgmar() {
        let children = OdfSectChild::parse_sect_children(RAW);
        let geo = sect_geometry_of(&children).expect("the pgSz must parse");
        assert_eq!(
            geo,
            OdfSectGeometry {
                w: 12240,
                h: 15840,
                top: 1080,
                bottom: 720,
                left: 1234,
                right: 999,
            }
        );
    }

    #[test]
    fn sect_children_and_geometry_survive_the_package() {
        let children = OdfSectChild::parse_sect_children(RAW);
        let geo = sect_geometry_of(&children).expect("geometry");
        let doc = OdfDocument {
            doc_type: OdfType::Text,
            version: "1.2".to_string(),
            metadata: Default::default(),
            content: OdfContent::Text {
                content: Vec::new(),
                page_layouts: vec![OdfPageLayout {
                    name: "Mpm1".to_string(),
                    page_width: Some(cm_of_twips(geo.w)),
                    page_height: Some(cm_of_twips(geo.h)),
                    margin_top: Some(cm_of_twips(geo.top)),
                    margin_bottom: Some(cm_of_twips(geo.bottom)),
                    margin_left: Some(cm_of_twips(geo.left)),
                    margin_right: Some(cm_of_twips(geo.right)),
                    orientation: Some("landscape".to_string()),
                    header: None,
                    footer: None,
                    sect_children: children,
                }],
                sections: vec![],
            },
            manifest: vec![],
            fonts: vec![],
            styles: vec![],
            automatic_cell_styles: vec![],
        };
        let bytes = OdfSerializer::new().serialize(&doc).expect("serialize");
        let parsed = OdfParser::new().parse(&bytes).expect("parse back");
        let OdfContent::Text { page_layouts, .. } = &parsed.content else {
            panic!("text content");
        };
        let layout = page_layouts
            .iter()
            .find(|l| !l.sect_children.is_empty())
            .expect("the page layout must come back");
        assert_eq!(layout.page_width.as_deref(), Some("21.5900cm"));
        assert_eq!(layout.page_height.as_deref(), Some("27.9400cm"));
        assert_eq!(layout.margin_top.as_deref(), Some("1.9050cm"));
        assert_eq!(layout.margin_left.as_deref(), Some("2.1766cm"));
        assert_eq!(layout.orientation.as_deref(), Some("landscape"));
        assert_eq!(
            OdfSectChild::sect_pr_xml(&layout.sect_children).as_deref(),
            Some(RAW),
            "the sectPr children must survive the package byte-for-byte"
        );
    }
}

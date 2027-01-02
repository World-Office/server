//! ODF format parser.
//!
//! Parses ODF ZIP archives (ODT, ODS, ODP) by reading:
//! - `mimetype` — document type detection
//! - `META-INF/manifest.xml` — file manifest
//! - `content.xml` — document body
//! - `styles.xml` — styles (optional)
//!
//! Uses roxmltree for XML parsing and wo-office-utils for ZIP handling.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Document, DocumentMetadata, Result};

use crate::model::*;

const OFFICE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const ODF_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const META_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:meta:1.0";
const TEXT_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const TABLE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const STYLE_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const FO_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const MANIFEST_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0";
const DRAW_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const SVG_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
/// The Dublin Core namespace: `office:change-info` names the tracked
/// change's author (`dc:creator`) and date (`dc:date`).
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const PRESENTATION_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:presentation:1.0";
/// The MathML namespace: ODF spells equations as `math:math` in exactly this
/// namespace (the ODT lane's equation family).
const MATH_NS: &str = "http://www.w3.org/1998/Math/MathML";
/// The OOXML word-processing namespace: the bridge's `w:sectPr` children ride
/// the `style:page-layout` as foreign elements in exactly this namespace.
const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// The wo: carrier namespace (the chart/field fields the ODF vocabulary
/// cannot spell) — written and read only by this crate.
const WO_NS: &str = "urn:worldoffice:odf:chart:1.0";

/// ODF parser.
pub struct OdfParser;

/// One parsed `text:changed-region` record: the revision kind (the
/// `RevisionKind::as_str` local spelling) and the `office:change-info`
/// metadata — the table the body's `text:change-start` /
/// `text:change-end` / `text:change` boundary elements resolve against
/// by their `text:change-id`.
#[derive(Debug, Default, Clone)]
struct RevRegion {
    kind: Option<&'static str>,
    author: Option<String>,
    date: Option<String>,
}

/// The change id -> region record.
type RevRegions = BTreeMap<String, RevRegion>;

/// This crate's synthetic pair token (`rvtN`): the change id minted for a
/// revision the model carried WITHOUT an engine id. The read half resolves
/// it back to no id — a synthetic token is a lane-internal pairing key,
/// never the model's revision id.
fn is_synthetic_pair_id(id: &str) -> bool {
    id.starts_with("rvt") && id["rvt".len()..].chars().all(|c| c.is_ascii_digit())
}

impl OdfParser {
    pub fn new() -> Self {
        Self
    }

    /// Parse ODF data (ZIP bytes) into an OdfDocument.
    pub fn parse(&self, data: &[u8]) -> Result<OdfDocument> {
        if data.is_empty() {
            return Err(CoreError::Parse {
                format: "odf".into(),
                message: "Empty file: no data received from WOPI source".into(),
            });
        }
        if data.len() < 22 {
            // A ZIP file's End of Central Directory (EOCD) record is at least 22 bytes.
            // Files smaller than this cannot be valid ODF/ZIP archives.
            return Err(CoreError::Parse {
                format: "odf".into(),
                message: format!(
                    "File too small ({} bytes) to be a valid ODF archive — minimum 22 bytes for ZIP EOCD record",
                    data.len()
                ),
            });
        }
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Invalid ZIP archive: {}", e),
        })?;

        // Detect document type from mimetype
        let doc_type = self.detect_type(&mut archive)?;
        let version = self.detect_version(&mut archive)?;

        // Parse manifest
        let manifest = self.parse_manifest(&mut archive)?;

        // Parse content.xml
        let content_xml = self.read_zip_entry(&mut archive, "content.xml")?;
        let content_doc = XmlDoc::parse(&content_xml).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Invalid content.xml: {}", e),
        })?;

        // Parse styles.xml (optional)
        let mut style_link_carriers: Vec<OdfStyle> = Vec::new();
        let (fonts, styles, page_layouts) = if archive.by_name("styles.xml").is_ok() {
            let styles_xml = self.read_zip_entry(&mut archive, "styles.xml")?;
            self.parse_styles_xml(&styles_xml, &mut style_link_carriers)?
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

        // Parse metadata from meta.xml (optional)
        let metadata = if archive.by_name("meta.xml").is_ok() {
            let meta_xml = self.read_zip_entry(&mut archive, "meta.xml")?;
            self.parse_metadata(&meta_xml)?
        } else {
            // Fallback: try to extract metadata from content.xml office:meta
            self.extract_metadata_from_content(&content_doc)
        };

        // Parse auto styles from content.xml office:automatic-styles (ODP shapes reference these)
        let auto_styles = self.parse_auto_styles(&content_doc);
        let mut all_styles: Vec<OdfStyle> = styles.into_iter().chain(auto_styles).collect();
        all_styles.extend(style_link_carriers);

        // Parse document body. Hyperlinks carry their href/tooltip on the
        // element, so the body pass synthesizes `link`-family carrier styles
        // for them; they join the style table alongside the named and
        // automatic styles.
        let mut link_carriers: Vec<OdfStyle> = Vec::new();
        let content = self.parse_content(
            &content_doc,
            &doc_type,
            &mut archive,
            &all_styles,
            &mut link_carriers,
            page_layouts,
        )?;
        all_styles.extend(link_carriers);

        Ok(OdfDocument {
            doc_type,
            version,
            metadata,
            content,
            manifest,
            fonts,
            styles: all_styles,
            automatic_cell_styles: vec![],
        })
    }

    fn detect_type(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<OdfType> {
        let mut mimetype_file = match archive.by_name("mimetype") {
            Ok(f) => f,
            Err(_) => return Ok(OdfType::Unknown),
        };
        let mut buf = String::new();
        Read::read_to_string(&mut mimetype_file, &mut buf).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Cannot read mimetype: {}", e),
        })?;

        let mime = buf.trim();
        Ok(match mime {
            "application/vnd.oasis.opendocument.text" => OdfType::Text,
            "application/vnd.oasis.opendocument.text-template" => OdfType::Text,
            "application/vnd.oasis.opendocument.spreadsheet" => OdfType::Spreadsheet,
            "application/vnd.oasis.opendocument.spreadsheet-template" => OdfType::Spreadsheet,
            "application/vnd.oasis.opendocument.presentation" => OdfType::Presentation,
            "application/vnd.oasis.opendocument.presentation-template" => OdfType::Presentation,
            "application/vnd.oasis.opendocument.graphics" => OdfType::Drawing,
            "application/vnd.oasis.opendocument.chart" => OdfType::Chart,
            "application/vnd.oasis.opendocument.formula" => OdfType::Formula,
            _ => OdfType::Unknown,
        })
    }

    fn detect_version(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<String> {
        // Try content.xml root element version attribute
        if let Ok(content_xml) = self.read_zip_entry(archive, "content.xml") {
            if let Ok(doc) = XmlDoc::parse(&content_xml) {
                let root = doc.root_element();
                if let Some(v) = root.attribute((ODF_NS, "version")) {
                    return Ok(v.to_string());
                }
                // Fallback: try without namespace
                if let Some(v) = root.attribute("version") {
                    return Ok(v.to_string());
                }
            }
        }
        Ok("1.2".to_string())
    }

    fn read_zip_entry(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        path: &str,
    ) -> Result<String> {
        let mut file = archive.by_name(path).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Missing {}: {}", path, e),
        })?;
        let mut buf = String::new();
        Read::read_to_string(&mut file, &mut buf).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Cannot read {}: {}", path, e),
        })?;
        Ok(buf)
    }

    fn parse_manifest(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<OdfManifestEntry>> {
        let xml = match self.read_zip_entry(archive, "META-INF/manifest.xml") {
            Ok(x) => x,
            Err(_) => return Ok(Vec::new()),
        };

        let doc = match XmlDoc::parse(&xml) {
            Ok(d) => d,
            Err(_) => return Ok(Vec::new()),
        };

        let mut entries = Vec::new();
        for node in doc.descendants() {
            if node.has_tag_name((MANIFEST_NS, "file-entry")) {
                let path = node
                    .attribute((MANIFEST_NS, "full-path"))
                    .unwrap_or("")
                    .to_string();
                let media_type = node
                    .attribute((MANIFEST_NS, "media-type"))
                    .map(|s| s.to_string());
                let full_path = node
                    .attribute((MANIFEST_NS, "full-path"))
                    .map(|s| s.to_string());
                let version = node
                    .attribute((MANIFEST_NS, "version"))
                    .map(|s| s.to_string());

                entries.push(OdfManifestEntry {
                    path: path.clone(),
                    media_type,
                    full_path,
                    version,
                });
            }
        }

        Ok(entries)
    }

    fn parse_metadata(&self, xml: &str) -> Result<OdfMetadata> {
        let doc = XmlDoc::parse(xml).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Invalid meta.xml: {}", e),
        })?;

        let mut meta = OdfMetadata::default();

        for node in doc.descendants() {
            if !node.is_element() {
                continue;
            }
            let tag = node.tag_name().name();
            let ns = node.tag_name().namespace().unwrap_or("");
            // Dublin Core fields (dc:title, dc:creator, dc:subject, …) live
            // in the dc namespace; keyword/date/generator in meta:.
            let is_dc = ns == "http://purl.org/dc/elements/1.1/";
            if ns != META_NS && !is_dc {
                continue;
            }

            if let Some(text) = node.text() {
                let val = text.trim().to_string();
                if val.is_empty() {
                    continue;
                }
                match tag {
                    "title" => meta.title = Some(val),
                    "creator" => meta.creator = Some(val),
                    "subject" => meta.subject = Some(val),
                    "description" => meta.description = Some(val),
                    "keyword" => meta.keywords = Some(val),
                    "language" => meta.language = Some(val),
                    "date" => meta.date = Some(val),
                    "editing-duration" => {}
                    "generator" => meta.generator = Some(val),
                    "initial-creator" => {}
                    _ => {}
                }
            }
        }

        Ok(meta)
    }

    fn extract_metadata_from_content(&self, doc: &XmlDoc) -> OdfMetadata {
        let mut meta = OdfMetadata::default();

        for node in doc.descendants() {
            if !node.has_tag_name((META_NS, "title"))
                && !node.has_tag_name((META_NS, "creator"))
                && !node.has_tag_name((META_NS, "subject"))
                && !node.has_tag_name((META_NS, "keyword"))
                && !node.has_tag_name((META_NS, "generator"))
            {
                continue;
            }

            let tag = node.tag_name().name();
            if let Some(text) = node.text() {
                let val = text.trim().to_string();
                if val.is_empty() {
                    continue;
                }
                match tag {
                    "title" => meta.title = Some(val),
                    "creator" => meta.creator = Some(val),
                    "subject" => meta.subject = Some(val),
                    "keyword" => meta.keywords = Some(val),
                    "generator" => meta.generator = Some(val),
                    _ => {}
                }
            }
        }

        meta
    }

    fn parse_content(
        &self,
        doc: &XmlDoc,
        doc_type: &OdfType,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        styles: &[OdfStyle],
        link_carriers: &mut Vec<OdfStyle>,
        page_layouts: Vec<OdfPageLayout>,
    ) -> Result<OdfContent> {
        match doc_type {
            OdfType::Text => {
                self.parse_text_content(doc, archive, styles, link_carriers, page_layouts)
            }
            OdfType::Spreadsheet => self.parse_spreadsheet_content(doc, archive, styles),
            OdfType::Presentation => self.parse_presentation_content(doc, archive, styles),
            _ => Ok(OdfContent::Generic),
        }
    }

    fn parse_text_content(
        &self,
        doc: &XmlDoc,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        styles: &[OdfStyle],
        link_carriers: &mut Vec<OdfStyle>,
        page_layouts: Vec<OdfPageLayout>,
    ) -> Result<OdfContent> {
        let mut content = Vec::new();
        let mut sections = Vec::new();
        let mut link_counter = 0usize;

        // Walk the DIRECT children of office:text only. The old
        // `doc.descendants()` walk re-collected every nested text:p — a
        // list item or table cell paragraph landed BOTH inside its list /
        // table AND again as a phantom top-level paragraph, so each numbered
        // list item came back twice (once numbered, once plain). Lists,
        // tables and sections parse their own subtrees below.
        let body_text = doc
            .root()
            .descendants()
            .find(|n| n.has_tag_name((OFFICE_NS, "text")));
        let Some(body_text) = body_text else {
            return Ok(OdfContent::Text {
                content,
                page_layouts,
                sections,
            });
        };

        // The tracked-change record (`text:tracked-changes`, the
        // office:change-region mechanism): the region table the body's
        // `text:change-start` / `text:change-end` / `text:change` boundary
        // elements reference by change-id. Metadata only — the node is
        // never body content, so the child walk below skips it.
        let mut revisions: RevRegions = RevRegions::new();
        for node in body_text
            .children()
            .filter(|n| n.has_tag_name((TEXT_NS, "tracked-changes")))
        {
            for region in node
                .children()
                .filter(|n| n.has_tag_name((TEXT_NS, "changed-region")))
            {
                let Some(id) = region.attribute((TEXT_NS, "id")).map(String::from) else {
                    continue;
                };
                let kind = if region
                    .children()
                    .any(|n| n.has_tag_name((TEXT_NS, "insertion")))
                {
                    Some("ins")
                } else if region
                    .children()
                    .any(|n| n.has_tag_name((TEXT_NS, "deletion")))
                {
                    Some("del")
                } else {
                    None
                };
                let info = region
                    .descendants()
                    .find(|n| n.has_tag_name((OFFICE_NS, "change-info")));
                let author = info.as_ref().and_then(|i| {
                    i.children()
                        .find(|n| n.has_tag_name((DC_NS, "creator")))
                        .map(|n| Self::collect_text(n))
                });
                let date = info.as_ref().and_then(|i| {
                    i.children()
                        .find(|n| n.has_tag_name((DC_NS, "date")))
                        .map(|n| Self::collect_text(n))
                });
                revisions.insert(
                    id,
                    RevRegion {
                        kind,
                        author,
                        date,
                    },
                );
            }
        }

        for node in body_text.children() {
            if node.has_tag_name((TEXT_NS, "p")) {
                let text = Self::collect_text(node);
                let style_name = node
                    .attribute((TEXT_NS, "style-name"))
                    .map(|s| s.to_string());
                let spans =
                    Self::collect_spans(node, styles, link_carriers, &mut link_counter, &revisions);
                content.push(OdfTextContent::Paragraph(TextParagraph {
                    text,
                    style_name,
                    spans,
                }));
            } else if node.has_tag_name((TEXT_NS, "h")) {
                let text = Self::collect_text(node);
                let level = node
                    .attribute((TEXT_NS, "outline-level"))
                    .and_then(|l| l.parse::<u32>().ok())
                    .unwrap_or(1);
                let style_name = node
                    .attribute((TEXT_NS, "style-name"))
                    .map(|s| s.to_string());
                // Styled runs inside the heading: text:span children, the
                // same machinery as text:p (ODF allows inline content in
                // text:h). A span-less heading keeps the plain-text form.
                let spans =
                    Self::collect_spans(node, styles, link_carriers, &mut link_counter, &revisions);
                content.push(OdfTextContent::Heading(TextHeading {
                    text,
                    level,
                    style_name,
                    spans,
                }));
            } else if node.has_tag_name((TABLE_NS, "table")) {
                content.push(OdfTextContent::Table(self.parse_table(node)));
            } else if node.has_tag_name((TEXT_NS, "list")) {
                content.push(OdfTextContent::List(self.parse_list(
                    node,
                    styles,
                    0,
                    link_carriers,
                    &mut link_counter,
                    &revisions,
                )));
            } else if node.has_tag_name((DRAW_NS, "frame"))
                && node.descendants().any(|n| n.has_tag_name((DRAW_NS, "object")))
            {
                // An embedded object (a chart): the frame's geometry plus
                // the typed chart its `Object N/content.xml` carries.
                if let Some(obj) = self.parse_object(node, archive) {
                    content.push(OdfTextContent::Object(obj));
                }
            } else if node.has_tag_name((DRAW_NS, "image")) || node.has_tag_name((DRAW_NS, "frame"))
            {
                // The serializer (and LibreOffice) wrap draw:image in a
                // draw:frame — match either, and find the image element
                // within the child subtree.
                let Some(image_node) = node
                    .descendants()
                    .find(|n| n.has_tag_name((DRAW_NS, "image")))
                else {
                    continue;
                };
                if let Some(img) = self.parse_image(image_node, archive) {
                    content.push(OdfTextContent::Image(img));
                }
            } else if node.has_tag_name((TEXT_NS, "section")) {
                sections.push(self.parse_section(
                    node,
                    styles,
                    link_carriers,
                    &mut link_counter,
                    &revisions,
                ));
            }
        }

        Ok(OdfContent::Text {
            content,
            page_layouts,
            sections,
        })
    }

    fn collect_text(node: roxmltree::Node) -> String {
        let mut parts = Vec::new();
        for desc in node.descendants() {
            if desc.is_text() {
                // The math element's payload (the OMML verbatim CDATA and
                // its linear annotation) is the span's content, never the
                // paragraph's plain-text fallback — a math paragraph's
                // fallback text stays empty, like a span-less equation.
                if desc.ancestors().any(|a| a.has_tag_name((MATH_NS, "math"))) {
                    continue;
                }
                if let Some(t) = desc.text() {
                    parts.push(t.to_string());
                }
            }
        }
        parts.join("").trim().to_string()
    }

    /// The text of a subtree BYTE-EXACT: every text node (CDATA included)
    /// in document order, concatenated, no trim and no whitespace repair —
    /// this is how the OMML verbatim annotation is read back.
    fn collect_raw_text(node: roxmltree::Node) -> String {
        let mut parts = Vec::new();
        for desc in node.descendants() {
            if desc.is_text() {
                if let Some(t) = desc.text() {
                    parts.push(t.to_string());
                }
            }
        }
        parts.join("")
    }

    /// Styled-span text: whitespace is SIGNIFICANT (a span's trailing space
    /// keeps the following word apart — the live multi-word ODT round-trip
    /// lost the run-boundary spaces while `collect_text`'s trim ate them).
    /// Only the serializer's layout newlines collapse, like
    /// [`Self::significant_inline_text`].
    fn collect_span_text(node: roxmltree::Node) -> String {
        let mut parts = Vec::new();
        for desc in node.descendants() {
            if desc.is_text() {
                if let Some(t) = desc.text() {
                    parts.push(t.to_string());
                }
            }
        }
        parts.join("").replace(['\n', '\r'], " ")
    }

    /// Inline elements that carry no content for the span walk (bookmarks
    /// and friends): they do not force the mixed-content span form.
    fn is_insignificant_inline(node: roxmltree::Node) -> bool {
        node.has_tag_name((TEXT_NS, "bookmark"))
            || node.has_tag_name((TEXT_NS, "bookmark-start"))
            || node.has_tag_name((TEXT_NS, "bookmark-end"))
    }

    /// A `text:change-start` / `text:change-end` / `text:change` boundary
    /// element -> one empty span whose synthesized `RV{n}` carrier names
    /// the revision (stage + kind + the region record's
    /// `office:change-info` metadata + the engine's own revision id), the
    /// exact run the save half carried — accept/reject act on the same
    /// revision spans after the reboot. A `text:change` (the deletion
    /// spelling foreign producers put at the deletion point) opens its
    /// region's stage: the model's boundary pair is Start/End, and deleted
    /// content a foreign producer keeps inside the region stays metadata —
    /// the body's runs are never re-inlined from it.
    fn revision_boundary_span(
        node: roxmltree::Node,
        revisions: &RevRegions,
        link_carriers: &mut Vec<OdfStyle>,
        link_counter: &mut usize,
    ) -> Option<TextSpan> {
        let id = node
            .attribute((TEXT_NS, "change-id"))
            .or_else(|| node.attribute((TEXT_NS, "id")))?;
        let stage = if node.has_tag_name((TEXT_NS, "change-end")) {
            "end"
        } else {
            "start"
        };
        let region = revisions.get(id);
        let mut props: Vec<(String, String)> =
            vec![(crate::styling::keys::REVISION_STAGE.to_string(), stage.to_string())];
        if let Some(kind) = region.and_then(|r| r.kind) {
            props.push((
                crate::styling::keys::REVISION_KIND.to_string(),
                kind.to_string(),
            ));
        }
        // The engine's own revision id: the file's change-id — except this
        // crate's synthetic pair token, which resolves back to no id.
        if !is_synthetic_pair_id(id) {
            props.push((
                crate::styling::keys::REVISION_ID.to_string(),
                id.to_string(),
            ));
        }
        if let Some(author) = region.and_then(|r| r.author.clone()) {
            props.push((crate::styling::keys::REVISION_AUTHOR.to_string(), author));
        }
        if let Some(date) = region.and_then(|r| r.date.clone()) {
            props.push((crate::styling::keys::REVISION_DATE.to_string(), date));
        }
        *link_counter += 1;
        let name = format!("RV{}", link_counter);
        link_carriers.push(crate::styling::carrier(
            &name,
            crate::styling::FAMILY_TEXT,
            None,
            props,
        ));
        Some(TextSpan {
            text: String::new(),
            style_name: Some(name),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font: None,
            color: None,
            field: None,
            marker: None,
            math: None,
        })
    }

    /// The significant text of one bare text node inside text:p / text:h.
    ///
    /// Whitespace inside a paragraph is significant (the space between
    /// "… kann: " and the following bold span is what keeps the words
    /// apart), but a newline inside a text node is a serializer
    /// pretty-print artifact — collapse it to the single space a display
    /// would show. `None` when nothing survives.
    fn significant_inline_text(node: roxmltree::Node) -> Option<String> {
        let raw = node.text()?;
        let mut out = String::with_capacity(raw.len());
        let mut in_newline_ws = false;
        for c in raw.chars() {
            if c == '\n' || c == '\r' {
                in_newline_ws = true;
                continue;
            }
            if in_newline_ws {
                if c.is_whitespace() {
                    continue;
                }
                out.push(' ');
                in_newline_ws = false;
            }
            out.push(c);
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// The inline content of a text:p / text:h: styled spans, hyperlinks
    /// and — when the element mixes them with bare text — the bare text
    /// runs in between, as plain (unstyled) spans. Dropping the bare text
    /// between spans glued words together on re-open ("… kann: fette" came
    /// back as "kann:fette"), so a mixed paragraph lost everything the
    /// spans did not carry.
    fn collect_spans(
        node: roxmltree::Node,
        styles: &[OdfStyle],
        link_carriers: &mut Vec<OdfStyle>,
        link_counter: &mut usize,
        revisions: &RevRegions,
    ) -> Vec<TextSpan> {
        let mut spans = Vec::new();
        // A paragraph whose children are all bare text keeps the plain-text
        // form (no spans) — the fallback text carries it unchanged.
        let has_inline_markup = node
            .children()
            .any(|c| c.is_element() && !Self::is_insignificant_inline(c));
        if !has_inline_markup {
            return spans;
        }
        for child in node.children() {
            if child.is_text() {
                let Some(significant) = Self::significant_inline_text(child) else {
                    continue;
                };
                spans.push(TextSpan {
                    text: significant,
                    style_name: None,
                    bold: false,
                    italic: false,
                    underline: false,
                    strike: false,
                    font: None,
                    color: None,
                    field: None,
                    marker: None,
                    math: None,
                });
            } else if child.has_tag_name((TEXT_NS, "span")) {
                let text = Self::collect_span_text(child);
                let style_name = child
                    .attribute((TEXT_NS, "style-name"))
                    .map(|s| s.to_string());
                // Resolve the span's direct formatting from the referenced
                // (automatic or named) style's text-properties.
                let resolve = |key: &str| -> Option<String> {
                    style_name
                        .as_deref()
                        .and_then(|sn| Self::resolve_style_property(styles, sn, key))
                };
                let bold = resolve("text-properties:font-weight")
                    .is_some_and(|v| v == "bold" || v == "700" || v == "900");
                let italic = resolve("text-properties:font-style")
                    .is_some_and(|v| v == "italic" || v == "oblique");
                let underline =
                    resolve("text-properties:text-underline-style").is_some_and(|v| v != "none");
                let strike =
                    resolve("text-properties:text-line-through-style").is_some_and(|v| v != "none");
                let font = resolve("text-properties:font-name");
                let color = resolve("text-properties:color");
                // A run marker (complex-field boundary / comment anchor)
                // rides the referenced carrier style as `wo-marker` keys.
                let marker = crate::styling::span_marker_from_styles(styles, style_name.as_deref());
                spans.push(TextSpan {
                    text,
                    style_name,
                    bold,
                    italic,
                    underline,
                    strike,
                    font,
                    color,
                    field: None,
                    marker,
                    math: None,
                });
            } else if child.has_tag_name((TEXT_NS, "page-number")) {
                // A page-number field (text:page-number inside a running
                // header). Its element text is the cached result.
                spans.push(TextSpan {
                    text: Self::collect_text(child),
                    style_name: None,
                    bold: false,
                    italic: false,
                    underline: false,
                    strike: false,
                    font: None,
                    color: None,
                    field: Some(crate::model::TextSpanField::PageNumber),
                    marker: None,
                    math: None,
                });
            } else if child.has_tag_name((TEXT_NS, "page-count")) {
                // The total page count field (text:page-count).
                spans.push(TextSpan {
                    text: Self::collect_text(child),
                    style_name: None,
                    bold: false,
                    italic: false,
                    underline: false,
                    strike: false,
                    font: None,
                    color: None,
                    field: Some(crate::model::TextSpanField::PageCount),
                    marker: None,
                    math: None,
                });
            } else if child.has_tag_name((MATH_NS, "math")) {
                // OMML math (math:math). The OMML verbatim rides the
                // `WoOmml` CDATA annotation byte-exact, the linear form the
                // `WoLinear` annotation; `math:display` says block vs
                // inline. The span's text is the linear form (what renders).
                let mut verbatim = String::new();
                let mut linear = String::new();
                for ann in child
                    .descendants()
                    .filter(|n| n.has_tag_name((MATH_NS, "annotation")))
                {
                    match ann.attribute((MATH_NS, "encoding")) {
                        Some("WoOmml") => verbatim.push_str(&Self::collect_raw_text(ann)),
                        Some("WoLinear") => linear.push_str(&Self::collect_raw_text(ann)),
                        _ => {}
                    }
                }
                if !verbatim.is_empty() {
                    spans.push(TextSpan {
                        text: linear.clone(),
                        style_name: None,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        font: None,
                        color: None,
                        field: None,
                        marker: None,
                        math: Some(crate::model::TextSpanMath {
                            verbatim,
                            linear_text: linear,
                            display: child
                                .attribute((MATH_NS, "display"))
                                .is_some_and(|d| d == "block"),
                        }),
                    });
                }
            } else if child.has_tag_name((TEXT_NS, "change-start"))
                || child.has_tag_name((TEXT_NS, "change-end"))
                || child.has_tag_name((TEXT_NS, "change"))
            {
                // A tracked-change boundary (the office:change-region
                // mechanism's body half): one empty span whose synthesized
                // `RV{n}` carrier names the revision — stage, kind and the
                // region record's `office:change-info` metadata — so the
                // bridge restores the exact marker run (index included) the
                // save half carried.
                if let Some(span) = Self::revision_boundary_span(
                    child,
                    revisions,
                    link_carriers,
                    link_counter,
                ) {
                    spans.push(span);
                }
            } else if child.has_tag_name((TEXT_NS, "a")) {
                // Hyperlink. The href/tooltip sit on the ELEMENT, not on a
                // style — synthesize a `link`-family carrier for them so
                // they land on the style table and survive. Typed
                // formatting may sit on the link's own style and/or an
                // inner direct span; resolve from both, inner first.
                let text = Self::collect_text(child);
                let link_style_ref = child
                    .attribute((TEXT_NS, "style-name"))
                    .map(|s| s.to_string());
                let inner_span_style: Option<String> = child
                    .children()
                    .find(|c| c.has_tag_name((TEXT_NS, "span")))
                    .and_then(|c| c.attribute((TEXT_NS, "style-name")).map(String::from));
                let resolve = |key: &str| -> Option<String> {
                    inner_span_style
                        .as_deref()
                        .and_then(|sn| Self::resolve_style_property(styles, sn, key))
                        .or_else(|| {
                            link_style_ref
                                .as_deref()
                                .and_then(|sn| Self::resolve_style_property(styles, sn, key))
                        })
                };
                *link_counter += 1;
                let carrier_name = format!("LK{}", *link_counter);
                let mut props: Vec<(String, String)> = Vec::new();
                if let Some(href) = child.attribute((XLINK_NS, "href")) {
                    props.push((crate::styling::keys::HREF.to_string(), href.to_string()));
                }
                if let Some(tooltip) = child.attribute((OFFICE_NS, "tooltip")) {
                    props.push((
                        crate::styling::keys::TOOLTIP.to_string(),
                        tooltip.to_string(),
                    ));
                }
                // The package relationship id the save half carried
                // (`wo-hyperlink-rid` on the referenced carrier): reused as-is
                // by the open half, so the model's hyperlink_rid reads back
                // the exact id the document had (never a fresh mint). A
                // linked run can also be a marker run (comment anchor /
                // field boundary) or a tracked-change boundary — the same
                // carrier held the link beside it, so those props ride the
                // synthesized carrier unchanged.
                let carried = |key: &str| -> Option<String> {
                    link_style_ref
                        .as_deref()
                        .and_then(|sn| Self::resolve_style_property(styles, sn, key))
                };
                for key in [
                    crate::styling::keys::RID,
                    crate::styling::keys::MARKER,
                    crate::styling::keys::MARKER_VALUE,
                    crate::styling::keys::REVISION_STAGE,
                    crate::styling::keys::REVISION_KIND,
                    crate::styling::keys::REVISION_ID,
                    crate::styling::keys::REVISION_AUTHOR,
                    crate::styling::keys::REVISION_DATE,
                ] {
                    if let Some(value) = carried(key) {
                        props.push((key.to_string(), value));
                    }
                }
                link_carriers.push(crate::styling::carrier(
                    &carrier_name,
                    crate::styling::FAMILY_LINK,
                    None,
                    props,
                ));
                let bold = resolve("text-properties:font-weight")
                    .is_some_and(|v| v == "bold" || v == "700" || v == "900");
                let italic = resolve("text-properties:font-style")
                    .is_some_and(|v| v == "italic" || v == "oblique");
                let underline =
                    resolve("text-properties:text-underline-style").is_some_and(|v| v != "none");
                let strike =
                    resolve("text-properties:text-line-through-style").is_some_and(|v| v != "none");
                let font = resolve("text-properties:font-name");
                let color = resolve("text-properties:color");
                spans.push(TextSpan {
                    text,
                    style_name: Some(carrier_name),
                    bold,
                    italic,
                    underline,
                    strike,
                    font,
                    color,
                    field: None,
                    // A linked run can be a marker run too (comment anchor /
                    // field boundary linked by the link op): the marker rides
                    // the referenced carrier beside the href.
                    marker: crate::styling::span_marker_from_styles(
                        styles,
                        link_style_ref.as_deref(),
                    ),
                    math: None,
                });
            }
        }
        spans
    }

    fn parse_list(
        &self,
        list_node: roxmltree::Node,
        styles: &[OdfStyle],
        depth: u32,
        link_carriers: &mut Vec<OdfStyle>,
        link_counter: &mut usize,
        revisions: &RevRegions,
    ) -> OdfList {
        let list_style_name = list_node
            .attribute((TEXT_NS, "style-name"))
            .map(|s| s.to_string());

        // Ordered-ness comes off the referenced list style's definition
        // (text:list-style with a number vs. bullet level style); the old
        // name-shape heuristic stays as the fallback for packages without
        // one.
        let list_type = match crate::styling::list_ordered(styles, list_style_name.as_deref()) {
            Some(ordered) => {
                if ordered {
                    OdfListType::Ordered
                } else {
                    OdfListType::Unordered
                }
            }
            None => {
                if let Some(style_name) = &list_style_name {
                    if style_name.starts_with("L") || style_name.contains("number") {
                        OdfListType::Ordered
                    } else {
                        OdfListType::Unordered
                    }
                } else {
                    OdfListType::Unordered
                }
            }
        };

        let continue_numbering = list_node
            .attribute((TEXT_NS, "continue-numbering"))
            .map(|s| s == "true")
            .unwrap_or(false);

        let start_value = list_node
            .attribute((TEXT_NS, "start-value"))
            .and_then(|s| s.parse::<u32>().ok());

        let mut items = Vec::new();
        for item_node in list_node.children() {
            if !item_node.has_tag_name((TEXT_NS, "list-item")) {
                continue;
            }

            let mut item_content = Vec::new();
            for child in item_node.children() {
                if child.has_tag_name((TEXT_NS, "p")) {
                    let text = Self::collect_text(child);
                    let style_name = child
                        .attribute((TEXT_NS, "style-name"))
                        .map(|s| s.to_string());
                    let spans =
                        Self::collect_spans(child, styles, link_carriers, link_counter, revisions);
                    item_content.push(OdfTextContent::Paragraph(TextParagraph {
                        text,
                        style_name,
                        spans,
                    }));
                } else if child.has_tag_name((TEXT_NS, "list")) {
                    item_content.push(OdfTextContent::List(self.parse_list(
                        child,
                        styles,
                        depth + 1,
                        link_carriers,
                        link_counter,
                        revisions,
                    )));
                }
            }

            items.push(OdfListItem {
                content: item_content,
                nesting_level: depth,
            });
        }

        OdfList {
            list_style_name,
            items,
            list_type,
            continue_numbering,
            start_value,
        }
    }

    /// Parse an embedded object (a chart) from a draw:frame → draw:object
    /// chain: the frame geometry plus the typed chart its referenced
    /// `Object N/content.xml` carries.
    fn parse_object(
        &self,
        frame_node: roxmltree::Node,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Option<crate::model::OdfObject> {
        let object_node = frame_node
            .children()
            .find(|n| n.has_tag_name((DRAW_NS, "object")))?;
        let href = object_node
            .attribute((XLINK_NS, "href"))
            .map(|s| s.to_string())?;
        let mut obj = crate::model::OdfObject {
            href: href.clone(),
            width: frame_node.attribute((SVG_NS, "width")).map(|s| s.to_string()),
            height: frame_node
                .attribute((SVG_NS, "height"))
                .map(|s| s.to_string()),
            anchor_type: frame_node
                .attribute((TEXT_NS, "anchor-type"))
                .map(|s| s.to_string()),
            x: frame_node.attribute((SVG_NS, "x")).map(|s| s.to_string()),
            y: frame_node.attribute((SVG_NS, "y")).map(|s| s.to_string()),
            wrap: frame_node.attribute((WO_NS, "wrap")).map(|s| s.to_string()),
            float_align: frame_node
                .attribute((WO_NS, "float-align"))
                .map(|s| s.to_string()),
            chart: None,
        };
        // The embedded chart document: read the part the href points at.
        let part = format!("{}/content.xml", href.trim_start_matches("./").trim_start_matches('/'));
        if let Ok(mut file) = archive.by_name(&part) {
            let mut buf = Vec::new();
            if std::io::Read::read_to_end(&mut file, &mut buf).is_ok() {
                if let Ok(xml) = String::from_utf8(buf) {
                    obj.chart = crate::chart::OdfChart::from_xml(&xml);
                }
            }
        }
        Some(obj)
    }

    fn parse_image(
        &self,
        image_node: roxmltree::Node,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Option<OdfImage> {
        let href = image_node
            .attribute((XLINK_NS, "href"))
            .map(|s| s.to_string())?;
        let name = image_node
            .attribute((DRAW_NS, "name"))
            .map(|s| s.to_string());

        // Get dimensions from parent draw:frame
        let mut width = None;
        let mut height = None;
        let mut alt_text = None;

        if let Some(parent) = image_node.parent() {
            if parent.has_tag_name((DRAW_NS, "frame")) {
                width = parent.attribute((SVG_NS, "width")).map(|s| s.to_string());
                height = parent.attribute((SVG_NS, "height")).map(|s| s.to_string());
                alt_text = parent
                    .attribute((SVG_NS, "title"))
                    .or_else(|| parent.attribute((DRAW_NS, "name")))
                    .map(|s| s.to_string());
            }
        }

        // Read the embedded bytes from the ZIP when the target is a package
        // path (Pictures/...), so a parse → serialize cycle keeps the image.
        let mut data = None;
        let mut content_type = None;
        let zip_path = href.trim_start_matches('/');
        if !zip_path.is_empty() {
            if let Ok(mut file) = archive.by_name(zip_path) {
                let mut buf = Vec::new();
                if std::io::Read::read_to_end(&mut file, &mut buf).is_ok() && !buf.is_empty() {
                    data = Some(buf);
                }
            }
            let ext = zip_path
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            content_type = match ext.as_str() {
                "png" => Some("image/png".to_string()),
                "jpg" | "jpeg" => Some("image/jpeg".to_string()),
                "gif" => Some("image/gif".to_string()),
                "bmp" => Some("image/bmp".to_string()),
                "webp" => Some("image/webp".to_string()),
                "svg" => Some("image/svg+xml".to_string()),
                "tif" | "tiff" => Some("image/tiff".to_string()),
                _ => None,
            };
        }

        Some(OdfImage {
            href,
            name,
            alt_text,
            width,
            height,
            data,
            content_type,
        })
    }

    fn parse_section(
        &self,
        section_node: roxmltree::Node,
        styles: &[OdfStyle],
        link_carriers: &mut Vec<OdfStyle>,
        link_counter: &mut usize,
        revisions: &RevRegions,
    ) -> OdfSection {
        let name = section_node
            .attribute((TEXT_NS, "name"))
            .map(|s| s.to_string());
        let style_name = section_node
            .attribute((TEXT_NS, "style-name"))
            .map(|s| s.to_string());
        let protected = section_node
            .attribute((TEXT_NS, "protected"))
            .map(|s| s == "true")
            .unwrap_or(false);

        let mut content = Vec::new();
        for child in section_node.children() {
            if child.has_tag_name((TEXT_NS, "p")) {
                let text = Self::collect_text(child);
                let style_name = child
                    .attribute((TEXT_NS, "style-name"))
                    .map(|s| s.to_string());
                let spans =
                    Self::collect_spans(child, styles, link_carriers, link_counter, revisions);
                content.push(OdfTextContent::Paragraph(TextParagraph {
                    text,
                    style_name,
                    spans,
                }));
            } else if child.has_tag_name((TEXT_NS, "h")) {
                let text = Self::collect_text(child);
                let level = child
                    .attribute((TEXT_NS, "outline-level"))
                    .and_then(|l| l.parse::<u32>().ok())
                    .unwrap_or(1);
                let style_name = child
                    .attribute((TEXT_NS, "style-name"))
                    .map(|s| s.to_string());
                let spans =
                    Self::collect_spans(child, styles, link_carriers, link_counter, revisions);
                content.push(OdfTextContent::Heading(TextHeading {
                    text,
                    level,
                    style_name,
                    spans,
                }));
            }
        }

        OdfSection {
            name,
            style_name,
            content,
            protected,
        }
    }

    fn parse_table(&self, table_node: roxmltree::Node) -> OdfTable {
        let name = table_node
            .attribute((TABLE_NS, "name"))
            .map(|s| s.to_string());
        let mut rows = Vec::new();
        let mut max_cols = 0;

        for row_node in table_node.children() {
            if !row_node.has_tag_name((TABLE_NS, "table-row")) {
                continue;
            }
            let mut cells = Vec::new();
            for cell_node in row_node.children() {
                if !cell_node.has_tag_name((TABLE_NS, "table-cell")) {
                    continue;
                }
                let text = Self::collect_text(cell_node);
                let row_span = cell_node
                    .attribute((TABLE_NS, "number-rows-spanned"))
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(1);
                let col_span = cell_node
                    .attribute((TABLE_NS, "number-columns-spanned"))
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(1);

                // Detect cell type
                let val_attr = cell_node.attribute((OFFICE_NS, "value"));
                let val_type = cell_node.attribute((OFFICE_NS, "value-type"));
                match val_type {
                    Some("float") | Some("currency") | Some("percentage") => {
                        let value = val_attr.and_then(|v| v.parse::<f64>().ok());
                        let ct = match val_type {
                            Some("currency") => CellType::Currency,
                            Some("percentage") => CellType::Percentage,
                            _ => CellType::Number,
                        };
                        cells.push(TableCell {
                            text,
                            row_span,
                            col_span,
                            cell_type: ct,
                            value,
                        });
                        continue;
                    }
                    Some("boolean") => {
                        let value = val_attr.and_then(|v| v.parse::<f64>().ok());
                        cells.push(TableCell {
                            text,
                            row_span,
                            col_span,
                            cell_type: CellType::Boolean,
                            value,
                        });
                        continue;
                    }
                    Some("date") | Some("time") => {
                        cells.push(TableCell {
                            text,
                            row_span,
                            col_span,
                            cell_type: CellType::Date,
                            value: None,
                        });
                        continue;
                    }
                    _ => {}
                };

                cells.push(TableCell {
                    text,
                    row_span,
                    col_span,
                    cell_type: CellType::String,
                    value: None,
                });
            }
            max_cols = max_cols.max(cells.len());
            rows.push(TableRow { cells });
        }

        OdfTable {
            name,
            rows,
            num_columns: max_cols,
        }
    }

    fn parse_spreadsheet_content(
        &self,
        doc: &XmlDoc,
        _archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        styles: &[OdfStyle],
    ) -> Result<OdfContent> {
        let mut sheets = Vec::new();

        for node in doc.descendants() {
            if node.has_tag_name((TABLE_NS, "table")) {
                let name = node
                    .attribute((TABLE_NS, "name"))
                    .unwrap_or("Sheet1")
                    .to_string();
                let mut rows = Vec::new();
                let mut max_col: usize = 0;
                let mut row_num = 0u32;

                // Resolve table-column automatic styles (style:family="table-column",
                // style:table-column-properties style:column-width="Ncm") to widths in points.
                let mut col_width_map: BTreeMap<String, f32> = BTreeMap::new();
                for st in styles {
                    if st.family.as_deref() == Some("table-column") {
                        for (k, v) in &st.properties {
                            if k.ends_with("column-width") {
                                if let Ok(cm) = v.trim_end_matches("cm").trim().parse::<f32>() {
                                    col_width_map.insert(st.name.clone(), cm / 2.54 * 72.0);
                                }
                                break;
                            }
                        }
                    }
                }
                // Resolve table-row automatic styles (style:family="table-row",
                // style:table-row-properties style:row-height="Ncm") to heights in points.
                let mut row_height_map: BTreeMap<String, f32> = BTreeMap::new();
                for st in styles {
                    if st.family.as_deref() == Some("table-row") {
                        for (k, v) in &st.properties {
                            if k.ends_with("row-height") {
                                if let Ok(cm) = v.trim_end_matches("cm").trim().parse::<f32>() {
                                    row_height_map.insert(st.name.clone(), cm / 2.54 * 72.0);
                                }
                                break;
                            }
                        }
                    }
                }
                // Parse column widths from table:table-column elements (coN style-name)
                let mut col_widths = BTreeMap::new();
                for col_node in node.children() {
                    if col_node.has_tag_name((TABLE_NS, "table-column")) {
                        if let Some(style_name) = col_node.attribute((TABLE_NS, "style-name")) {
                            // Try to extract column index from style name (coN pattern)
                            if let Some(idx_str) = style_name.strip_prefix("co") {
                                if let Ok(col_idx) = idx_str.parse::<u32>() {
                                    let width =
                                        col_width_map.get(style_name).copied().unwrap_or(0.0);
                                    col_widths.insert(col_idx, width);
                                }
                            }
                        }
                    }
                }
                // Parse row heights from table:table-row elements (roN style-name)
                let mut row_heights = BTreeMap::new();

                for row_node in node.children() {
                    if !row_node.has_tag_name((TABLE_NS, "table-row")) {
                        continue;
                    }
                    row_num += 1;

                    // Parse row height from table:style-name attribute (roN pattern)
                    if let Some(style_name) = row_node.attribute((TABLE_NS, "style-name")) {
                        if let Some(idx_str) = style_name.strip_prefix("ro") {
                            if let Ok(row_idx) = idx_str.parse::<u32>() {
                                let height = row_height_map.get(style_name).copied().unwrap_or(0.0);
                                row_heights.insert(row_idx, height);
                            }
                        }
                    }
                    let mut cells = Vec::new();
                    let mut col: u32 = 0;

                    // Handle repeated rows
                    let repeat = row_node
                        .attribute((TABLE_NS, "number-rows-repeated"))
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1);

                    for cell_node in row_node.children() {
                        if !cell_node.has_tag_name((TABLE_NS, "table-cell")) {
                            continue;
                        }

                        let cell_repeat = cell_node
                            .attribute((TABLE_NS, "number-columns-repeated"))
                            .and_then(|v| v.parse::<u32>().ok())
                            .unwrap_or(1);

                        // Parse span attributes
                        let row_span = cell_node
                            .attribute((TABLE_NS, "number-rows-spanned"))
                            .and_then(|v| v.parse::<u32>().ok())
                            .filter(|&v| v > 1);
                        let col_span = cell_node
                            .attribute((TABLE_NS, "number-columns-spanned"))
                            .and_then(|v| v.parse::<u32>().ok())
                            .filter(|&v| v > 1);

                        let text = Self::collect_text(cell_node);
                        let formula = cell_node
                            .attribute((TABLE_NS, "formula"))
                            .map(|s| s.to_string());
                        let value = cell_node
                            .attribute((OFFICE_NS_FALLBACK, "value"))
                            .and_then(|v| v.parse::<f64>().ok())
                            .or_else(|| {
                                // booleans are written as office:boolean-value without office:value
                                cell_node
                                    .attribute((OFFICE_NS_FALLBACK, "boolean-value"))
                                    .and_then(|v| match v.trim() {
                                        "true" => Some(1.0),
                                        "false" => Some(0.0),
                                        _ => None,
                                    })
                            });
                        let style_name = cell_node
                            .attribute((TABLE_NS, "style-name"))
                            .map(|s| s.to_string());

                        let cell_type =
                            match cell_node.attribute((OFFICE_NS_FALLBACK, "value-type")) {
                                Some("float") => CellType::Number,
                                Some("currency") => CellType::Currency,
                                Some("percentage") => CellType::Percentage,
                                Some("boolean") => CellType::Boolean,
                                Some("date") | Some("time") => CellType::Date,
                                _ => CellType::String,
                            };

                        for r in 0..cell_repeat {
                            cells.push(SpreadsheetCell {
                                column: col + r,
                                row: row_num,
                                text: if r == 0 { text.clone() } else { String::new() },
                                value: if r == 0 { value } else { None },
                                formula: if r == 0 { formula.clone() } else { None },
                                cell_type,
                                col_span: if r == 0 { col_span } else { None },
                                row_span: if r == 0 { row_span } else { None },
                                style_name: if r == 0 { style_name.clone() } else { None },
                            });
                        }
                        col += cell_repeat;
                    }

                    max_col = max_col.max(col as usize);
                    for r in 0..repeat {
                        let row_cells = if r == 0 {
                            cells.clone()
                        } else {
                            cells
                                .iter()
                                .map(|c| SpreadsheetCell {
                                    column: c.column,
                                    row: row_num + r - 1,
                                    text: String::new(),
                                    value: None,
                                    formula: None,
                                    cell_type: c.cell_type,
                                    col_span: None,
                                    row_span: None,
                                    style_name: None,
                                })
                                .collect()
                        };
                        rows.push(SpreadsheetRow {
                            row_num: row_num + r - 1,
                            cells: row_cells,
                        });
                    }
                }

                let sheet_col_widths = if col_widths.is_empty() {
                    None
                } else {
                    Some(col_widths)
                };
                let sheet_row_heights = if row_heights.is_empty() {
                    None
                } else {
                    Some(row_heights)
                };

                sheets.push(SpreadsheetSheet {
                    name,
                    rows,
                    max_column: max_col,
                    col_widths: sheet_col_widths,
                    row_heights: sheet_row_heights,
                });
            }
        }

        Ok(OdfContent::Spreadsheet { sheets })
    }

    fn parse_presentation_content(
        &self,
        doc: &XmlDoc,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        styles: &[OdfStyle],
    ) -> Result<OdfContent> {
        let mut slides = Vec::new();

        for page_node in doc.descendants() {
            if page_node.has_tag_name((DRAW_NS, "page")) {
                let name = page_node
                    .attribute((DRAW_NS, "name"))
                    .map(|s| s.to_string());
                let shapes = self.parse_odp_shapes(page_node, archive, styles);
                let notes = self.parse_odp_notes(page_node);
                let transition = self.parse_odp_transition(page_node);

                // F-306: resolve slide background from draw:style-name → drawing-page-properties
                let background = page_node.attribute((DRAW_NS, "style-name")).and_then(|sn| {
                    let fill_color = Self::resolve_style_property(
                        styles,
                        sn,
                        "drawing-page-properties:fill-color",
                    );
                    if fill_color.is_some() {
                        Some(OdpSlideBackground { fill_color })
                    } else {
                        None
                    }
                });

                slides.push(PresentationSlide {
                    name,
                    text_content: Self::collect_text(page_node),
                    notes,
                    shapes,
                    transition,
                    slide_layout: page_node
                        .attribute((DRAW_NS, "presentation-page-layout-name"))
                        .map(|s| s.to_string()),
                    background,
                    master_page: page_node
                        .attribute((DRAW_NS, "master-page-name"))
                        .map(|s| s.to_string()),
                });
            }
        }

        Ok(OdfContent::Presentation { slides })
    }

    /// Parse shapes from a draw:page element.
    fn parse_odp_shapes(
        &self,
        page_node: roxmltree::Node<'_, '_>,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        styles: &[OdfStyle],
    ) -> Vec<OdpShape> {
        let mut shapes = Vec::new();
        for child in page_node.children() {
            if !child.is_element() {
                continue;
            }
            if let Some(shape) = self.parse_odp_shape(child, archive, styles) {
                shapes.push(shape);
            }
        }
        shapes
    }

    /// Parse a single ODP shape element.
    fn parse_odp_shape(
        &self,
        node: roxmltree::Node<'_, '_>,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        styles: &[OdfStyle],
    ) -> Option<OdpShape> {
        let ns = node.tag_name().namespace()?;
        if ns != DRAW_NS {
            return None;
        }

        let tag = node.tag_name().name();
        let shape_type = match tag {
            "rect" => OdpShapeType::Rect,
            "ellipse" | "circle" => OdpShapeType::Ellipse,
            "line" => OdpShapeType::Line,
            "connector" => OdpShapeType::Connector,
            "text-box" => OdpShapeType::TextBox,
            "frame" => OdpShapeType::Image,
            "custom-shape" => OdpShapeType::CustomShape,
            _ => return None,
        };

        let x = node.attribute((SVG_NS, "x")).unwrap_or("0cm").to_string();
        let y = node.attribute((SVG_NS, "y")).unwrap_or("0cm").to_string();
        let width = node
            .attribute((SVG_NS, "width"))
            .unwrap_or("0cm")
            .to_string();
        let height = node
            .attribute((SVG_NS, "height"))
            .unwrap_or("0cm")
            .to_string();

        let z_index = node
            .attribute((DRAW_NS, "z-index"))
            .and_then(|z| z.parse::<i32>().ok());
        let rotation = Self::parse_odp_transform(node);
        let style_name = node
            .attribute((DRAW_NS, "style-name"))
            .map(|s| s.to_string());
        let text_content = self.collect_odp_text(node);

        let image_ref = if shape_type == OdpShapeType::Image {
            self.parse_frame_image(node, archive)
        } else {
            None
        };

        Some(OdpShape {
            id: node
                .attribute((DRAW_NS, "id"))
                .or_else(|| node.attribute("xml:id"))
                .map(|s| s.to_string()),
            shape_type,
            x,
            y,
            width,
            height,
            z_index,
            rotation,
            fill_color: style_name.as_ref().and_then(|sn| {
                Self::resolve_style_property(styles, sn, "graphic-properties:fill-color")
            }),
            stroke_color: style_name.as_ref().and_then(|sn| {
                Self::resolve_style_property(styles, sn, "graphic-properties:stroke-color")
            }),
            stroke_width: style_name.as_ref().and_then(|sn| {
                Self::resolve_style_property(styles, sn, "graphic-properties:stroke-width")
            }),
            text_content,
            image_ref,
            style_name,
        })
    }

    /// Parse image reference from a draw:frame → draw:image chain.
    fn parse_frame_image(
        &self,
        frame_node: roxmltree::Node<'_, '_>,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Option<OdpImageRef> {
        for child in frame_node.children() {
            if child.has_tag_name((DRAW_NS, "image")) {
                let href = child.attribute((XLINK_NS, "href"))?;
                let data = self.read_zip_binary(archive, href);
                let name = child.attribute((DRAW_NS, "name")).map(|s| s.to_string());
                let content_type = href.rsplit('.').next().map(|ext| {
                    match ext.to_lowercase().as_str() {
                        "png" => "image/png",
                        "jpg" | "jpeg" => "image/jpeg",
                        "gif" => "image/gif",
                        "svg" => "image/svg+xml",
                        "webp" => "image/webp",
                        _ => "application/octet-stream",
                    }
                    .to_string()
                });
                return Some(OdpImageRef {
                    href: href.to_string(),
                    name,
                    data,
                    content_type,
                });
            }
        }
        None
    }

    /// Read binary data from a ZIP entry.
    fn read_zip_binary(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        path: &str,
    ) -> Option<Vec<u8>> {
        let mut file = archive.by_name(path).ok()?;
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut buf).ok()?;
        Some(buf)
    }

    /// Parse presentation:notes from a draw:page.
    fn parse_odp_notes(&self, page_node: roxmltree::Node<'_, '_>) -> Option<String> {
        for child in page_node.children() {
            if child.has_tag_name((PRESENTATION_NS, "notes")) {
                return Some(Self::collect_text(child));
            }
        }
        None
    }

    /// Parse presentation:transition from a draw:page.
    fn parse_odp_transition(&self, page_node: roxmltree::Node<'_, '_>) -> Option<OdpTransition> {
        for child in page_node.children() {
            if child.has_tag_name((PRESENTATION_NS, "transition")) {
                return Some(OdpTransition {
                    type_name: child
                        .attribute((PRESENTATION_NS, "type-name"))
                        .map(|s| s.to_string()),
                    duration: child
                        .attribute((PRESENTATION_NS, "duration"))
                        .map(|s| s.to_string()),
                    direction: child
                        .attribute((PRESENTATION_NS, "direction"))
                        .map(|s| s.to_string()),
                    speed: child
                        .attribute((PRESENTATION_NS, "speed"))
                        .map(|s| s.to_string()),
                });
            }
        }
        None
    }

    /// Collect text from text:p elements inside a shape node.
    fn collect_odp_text(&self, node: roxmltree::Node<'_, '_>) -> Option<String> {
        let mut texts = Vec::new();
        for child in node.descendants() {
            if child.has_tag_name((TEXT_NS, "p")) {
                if let Some(t) = child.text() {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        texts.push(trimmed.to_string());
                    }
                }
            }
        }
        if texts.is_empty() {
            None
        } else {
            Some(texts.join("\n"))
        }
    }

    /// Parse SVG transform attribute for rotation.
    fn parse_odp_transform(node: roxmltree::Node<'_, '_>) -> Option<String> {
        node.attribute("transform")
            .map(|s| s.to_string())
            .or_else(|| {
                node.attribute((DRAW_NS, "transform"))
                    .map(|s| s.to_string())
            })
    }

    fn parse_styles_xml(
        &self,
        xml: &str,
        link_carriers: &mut Vec<OdfStyle>,
    ) -> Result<(Vec<OdfFontFace>, Vec<OdfStyle>, Vec<OdfPageLayout>)> {
        let doc = XmlDoc::parse(xml).map_err(|e| CoreError::Parse {
            format: "odf".into(),
            message: format!("Invalid styles.xml: {}", e),
        })?;

        let mut fonts = Vec::new();
        let mut styles = Vec::new();
        let mut page_layouts = Vec::new();
        let mut link_counter = 0usize;

        for node in doc.descendants() {
            if node.has_tag_name((STYLE_NS, "font-face")) {
                let name = node.attribute((STYLE_NS, "name")).unwrap_or("").to_string();
                if !name.is_empty() {
                    fonts.push(OdfFontFace {
                        name,
                        font_family: node
                            .attribute((SVG_NS, "font-family"))
                            .map(|s| s.to_string()),
                        font_style: node.attribute((FO_NS, "font-style")).map(|s| s.to_string()),
                        font_weight: node
                            .attribute((FO_NS, "font-weight"))
                            .map(|s| s.to_string()),
                    });
                }
            } else if node.has_tag_name((STYLE_NS, "style")) {
                let style_name = node.attribute((STYLE_NS, "name")).unwrap_or("").to_string();
                if !style_name.is_empty() {
                    let family = node.attribute((STYLE_NS, "family")).map(|s| s.to_string());
                    let parent = node
                        .attribute((STYLE_NS, "parent-style-name"))
                        .map(|s| s.to_string());
                    let display_name = node
                        .attribute((STYLE_NS, "display-name"))
                        .map(|s| s.to_string());

                    let mut properties = Vec::new();
                    for child in node.children() {
                        if child.has_tag_name((STYLE_NS, "text-properties"))
                            || child.has_tag_name((STYLE_NS, "paragraph-properties"))
                            || child.has_tag_name((STYLE_NS, "graphic-properties"))
                        {
                            for attr in child.attributes() {
                                let key = format!("{}:{}", child.tag_name().name(), attr.name());
                                properties.push((key, attr.value().to_string()));
                            }
                        }
                    }

                    styles.push(OdfStyle {
                        name: style_name,
                        family,
                        parent,
                        display_name,
                        properties,
                    });
                }
            } else if node.has_tag_name((STYLE_NS, "page-layout")) {
                // A page layout: the ODF geometry attributes (fo:page-width /
                // fo:page-height / fo:margin-* / style:print-orientation) the
                // page-geometry bridge mirrors, plus any foreign `w:`
                // elements — the verbatim OOXML sectPr children the bridge
                // rebuilds `DocxBody::raw_sect_pr` from.
                let name = node.attribute((STYLE_NS, "name")).unwrap_or("").to_string();
                let mut layout = OdfPageLayout {
                    name,
                    page_width: None,
                    page_height: None,
                    margin_top: None,
                    margin_bottom: None,
                    margin_left: None,
                    margin_right: None,
                    orientation: None,
                    header: None,
                    footer: None,
                    sect_children: Vec::new(),
                };
                let ns_prefixes: std::collections::HashMap<&str, &str> = node
                    .namespaces()
                    .filter_map(|ns| ns.name().map(|p| (ns.uri(), p)))
                    .collect();
                fn child_of(
                    n: roxmltree::Node,
                    ns_prefixes: &std::collections::HashMap<&str, &str>,
                ) -> OdfSectChild {
                    OdfSectChild {
                        name: n.tag_name().name().to_string(),
                        attrs: n
                            .attributes()
                            .map(|a| {
                                let full = match a.namespace().and_then(|u| ns_prefixes.get(u)) {
                                    Some(prefix) => format!("{}:{}", prefix, a.name()),
                                    None => a.name().to_string(),
                                };
                                (full, a.value().to_string())
                            })
                            .collect(),
                        children: n
                            .children()
                            .filter(|c| c.tag_name().namespace() == Some(W_NS))
                            .map(|c| child_of(c, ns_prefixes))
                            .collect(),
                    }
                }
                for child in node.children() {
                    if child.has_tag_name((STYLE_NS, "page-layout-properties")) {
                        layout.page_width = child
                            .attribute((FO_NS, "page-width"))
                            .map(|s| s.to_string());
                        layout.page_height = child
                            .attribute((FO_NS, "page-height"))
                            .map(|s| s.to_string());
                        layout.margin_top = child
                            .attribute((FO_NS, "margin-top"))
                            .map(|s| s.to_string());
                        layout.margin_bottom = child
                            .attribute((FO_NS, "margin-bottom"))
                            .map(|s| s.to_string());
                        layout.margin_left = child
                            .attribute((FO_NS, "margin-left"))
                            .map(|s| s.to_string());
                        layout.margin_right = child
                            .attribute((FO_NS, "margin-right"))
                            .map(|s| s.to_string());
                        layout.orientation = child
                            .attribute((STYLE_NS, "print-orientation"))
                            .map(|s| s.to_string());
                    } else if child.tag_name().namespace() == Some(W_NS) {
                        layout.sect_children.push(child_of(child, &ns_prefixes));
                    }
                }
                page_layouts.push(layout);
            } else if node.has_tag_name((OFFICE_NS, "master-styles")) {
                // Running page furniture: style:master-page → style:header /
                // style:footer paragraphs (insertHeaderFooter's carrier, with
                // text:page-number fields for insertPageNumber). Each master
                // page becomes one page layout named after its referenced
                // page layout; the open path restores the first layout that
                // carries furniture.
                for master in node.children() {
                    if !master.has_tag_name((STYLE_NS, "master-page")) {
                        continue;
                    }
                    let mut header: Option<Vec<OdfTextContent>> = None;
                    let mut footer: Option<Vec<OdfTextContent>> = None;
                    for region in master.children() {
                        let slot = if region.has_tag_name((STYLE_NS, "header")) {
                            &mut header
                        } else if region.has_tag_name((STYLE_NS, "footer")) {
                            &mut footer
                        } else {
                            continue;
                        };
                        let mut blocks = Vec::new();
                        for child in region.children() {
                            if child.has_tag_name((TEXT_NS, "p")) {
                                blocks.push(OdfTextContent::Paragraph(TextParagraph {
                                    text: Self::collect_text(child),
                                    style_name: child
                                        .attribute((TEXT_NS, "style-name"))
                                        .map(|s| s.to_string()),
                                    spans: Self::collect_spans(
                                        child,
                                        &styles,
                                        link_carriers,
                                        &mut link_counter,
                                        // Master-page furniture carries no
                                        // tracked-change record (the region
                                        // table lives in content.xml).
                                        &RevRegions::new(),
                                    ),
                                }));
                            }
                        }
                        if !blocks.is_empty() {
                            *slot = Some(blocks);
                        }
                    }
                    if header.is_none() && footer.is_none() {
                        continue;
                    }
                    // Merge the furniture into the page layout the master
                    // references (one layout carries geometry AND furniture —
                    // the shape the serializer writes); a master pointing at
                    // an unknown layout keeps its own furniture-only entry.
                    let referenced =
                        master
                            .attribute((STYLE_NS, "page-layout-name"))
                            .and_then(|name| {
                                page_layouts.iter_mut().find(|l| {
                                    l.header.is_none() && l.footer.is_none() && l.name == name
                                })
                            });
                    if let Some(layout) = referenced {
                        layout.header = header;
                        layout.footer = footer;
                    } else {
                        page_layouts.push(OdfPageLayout {
                            name: master
                                .attribute((STYLE_NS, "page-layout-name"))
                                .unwrap_or("Mpm1")
                                .to_string(),
                            page_width: None,
                            page_height: None,
                            margin_top: None,
                            margin_bottom: None,
                            margin_left: None,
                            margin_right: None,
                            orientation: None,
                            header,
                            footer,
                            sect_children: Vec::new(),
                        });
                    }
                }
            }
        }

        Ok((fonts, styles, page_layouts))
    }

    fn parse_auto_styles(&self, doc: &XmlDoc) -> Vec<OdfStyle> {
        let mut styles = Vec::new();
        for node in doc.descendants() {
            if node.has_tag_name((OFFICE_NS, "automatic-styles")) {
                for child in node.children() {
                    if child.has_tag_name((STYLE_NS, "style")) {
                        // ... existing style:style collection ...
                        let style_name = child
                            .attribute((STYLE_NS, "name"))
                            .unwrap_or("")
                            .to_string();
                        if style_name.is_empty() {
                            continue;
                        }
                        let family = child.attribute((STYLE_NS, "family")).map(|s| s.to_string());
                        let parent = child
                            .attribute((STYLE_NS, "parent-style-name"))
                            .map(|s| s.to_string());
                        let mut properties = Vec::new();
                        for prop_child in child.children() {
                            if prop_child.has_tag_name((STYLE_NS, "graphic-properties"))
                                || prop_child.has_tag_name((STYLE_NS, "text-properties"))
                                || prop_child.has_tag_name((STYLE_NS, "paragraph-properties"))
                                || prop_child.has_tag_name((STYLE_NS, "table-column-properties"))
                                || prop_child.has_tag_name((STYLE_NS, "table-row-properties"))
                                || prop_child.has_tag_name((STYLE_NS, "table-cell-properties"))
                                || prop_child.has_tag_name((STYLE_NS, "drawing-page-properties"))
                            {
                                for attr in prop_child.attributes() {
                                    let key =
                                        format!("{}:{}", prop_child.tag_name().name(), attr.name());
                                    properties.push((key, attr.value().to_string()));
                                }
                            }
                        }
                        styles.push(OdfStyle {
                            name: style_name,
                            family,
                            parent,
                            display_name: None,
                            properties,
                        });
                    } else if child.has_tag_name((TEXT_NS, "list-style")) {
                        // List definitions (text:list-style with number or
                        // bullet level styles) are the ODT carrier for a
                        // list's ordered-ness. Record them as `list`-family
                        // styles with a `list:ordered` marker so
                        // parse_list can resolve what the body references.
                        let style_name = child
                            .attribute((STYLE_NS, "name"))
                            .unwrap_or("")
                            .to_string();
                        if style_name.is_empty() {
                            continue;
                        }
                        let ordered = child
                            .children()
                            .any(|c| c.has_tag_name((TEXT_NS, "list-level-style-number")));
                        styles.push(OdfStyle {
                            name: style_name,
                            family: Some(crate::styling::FAMILY_LIST.to_string()),
                            parent: None,
                            display_name: None,
                            properties: vec![(
                                crate::styling::keys::LIST_ORDERED.to_string(),
                                if ordered { "true" } else { "false" }.to_string(),
                            )],
                        });
                    }
                }
            }
        }
        styles
    }

    fn resolve_style_property(
        styles: &[OdfStyle],
        style_name: &str,
        prop_key: &str,
    ) -> Option<String> {
        let style = styles.iter().find(|s| s.name == style_name)?;
        if let Some(val) = style
            .properties
            .iter()
            .find(|(k, _)| k == prop_key)
            .map(|(_, v)| v.clone())
        {
            return Some(val);
        }
        if let Some(parent_name) = &style.parent {
            Self::resolve_style_property(styles, parent_name, prop_key)
        } else {
            None
        }
    }

    pub fn parse_to_document(&self, data: &[u8]) -> Result<Document> {
        let odf = self.parse(data)?;

        let (title, _text, word_count) = match &odf.content {
            OdfContent::Text { content, .. } => {
                let title = odf.metadata.title.clone();
                let mut parts = Vec::new();
                for item in content {
                    match item {
                        OdfTextContent::Heading(h) => {
                            parts.push(format!("{} {}", "#".repeat(h.level as usize), h.text));
                        }
                        OdfTextContent::Paragraph(p) if !p.text.trim().is_empty() => {
                            parts.push(p.text.clone());
                        }
                        _ => {}
                    }
                }
                let text = parts.join("\n");
                let word_count = text.split_whitespace().count() as u32;
                (title, text, word_count)
            }
            OdfContent::Spreadsheet { sheets } => {
                let mut parts = Vec::new();
                for sheet in sheets {
                    parts.push(format!("## {}", sheet.name));
                    for row in &sheet.rows {
                        let cells: Vec<String> = row.cells.iter().map(|c| c.text.clone()).collect();
                        parts.push(cells.join("\t"));
                    }
                }
                let text = parts.join("\n");
                let word_count = text.split_whitespace().count() as u32;
                (odf.metadata.title.clone(), text, word_count)
            }
            OdfContent::Presentation { slides } => {
                let mut parts = Vec::new();
                for (i, slide) in slides.iter().enumerate() {
                    parts.push(format!("--- Slide {} ---", i + 1));
                    parts.push(slide.text_content.clone());
                }
                let text = parts.join("\n");
                let word_count = text.split_whitespace().count() as u32;
                (odf.metadata.title.clone(), text, word_count)
            }
            OdfContent::Generic => (None, String::new(), 0),
        };

        Ok(Document {
            content: data.to_vec(),
            format: odf.doc_type.to_string(),
            metadata: DocumentMetadata {
                title,
                author: odf.metadata.creator.clone(),
                word_count: Some(word_count),
                ..Default::default()
            },
        })
    }
}

impl Default for OdfParser {
    fn default() -> Self {
        Self::new()
    }
}

// Fallback namespace constant for attribute access
const OFFICE_NS_FALLBACK: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_odf_file;
    use std::io::{Cursor, Write};

    fn make_minimal_odt() -> Vec<u8> {
        // Build a minimal ODT (ZIP) with content.xml and mimetype
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // mimetype must be first entry, stored (not compressed)
            zip.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();

            zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(build_odt_content_xml().as_bytes()).unwrap();

            zip.start_file(
                "META-INF/manifest.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(build_manifest_xml().as_bytes()).unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    fn make_minimal_ods() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            zip.start_file(
                "mimetype",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.spreadsheet")
                .unwrap();

            zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(build_ods_content_xml().as_bytes()).unwrap();

            zip.start_file(
                "META-INF/manifest.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(build_manifest_xml().as_bytes()).unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    fn build_odt_content_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0"
    xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
    office:version="1.2">
  <office:body>
    <office:text>
      <text:p>First paragraph.</text:p>
      <text:h text:outline-level="1">Chapter One</text:h>
      <text:p>Second paragraph with <text:span text:style-name="bold">bold text</text:span>.</text:p>
      <text:p>Third paragraph.</text:p>
    </office:text>
  </office:body>
</office:document-content>"#
            .to_string()
    }

    fn build_ods_content_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
    xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
    xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
    xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
    office:version="1.2">
  <office:body>
    <office:spreadsheet>
      <table:table table:name="Sheet1">
        <table:table-row>
          <table:table-cell office:value-type="string">
            <text:p>Name</text:p>
          </table:table-cell>
          <table:table-cell office:value-type="string">
            <text:p>Score</text:p>
          </table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell office:value-type="string">
            <text:p>Alice</text:p>
          </table:table-cell>
          <table:table-cell office:value-type="float" office:value="95.5">
            <text:p>95.5</text:p>
          </table:table-cell>
        </table:table-row>
      </table:table>
    </office:spreadsheet>
  </office:body>
</office:document-content>"#
            .to_string()
    }

    fn build_manifest_xml() -> String {
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest
    xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
  <manifest:file-entry manifest:full-path="/" manifest:version="1.2"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#
            .to_string()
    }

    #[test]
    fn test_is_odf_file() {
        let odt = make_minimal_odt();
        assert!(is_odf_file(&odt));
        assert!(!is_odf_file(b"<html>not odf</html>"));
        assert!(!is_odf_file(b""));
        assert!(!is_odf_file(b"%PDF-1.4"));
    }

    #[test]
    fn test_parse_odt_type() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_odt()).unwrap();
        assert_eq!(doc.doc_type, OdfType::Text);
    }

    #[test]
    fn test_parse_odt_version() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_odt()).unwrap();
        assert_eq!(doc.version, "1.2");
    }

    #[test]
    fn test_parse_odt_paragraphs() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_odt()).unwrap();
        if let OdfContent::Text { content, .. } = &doc.content {
            let paragraphs: Vec<_> = content
                .iter()
                .filter_map(|c| match c {
                    OdfTextContent::Paragraph(p) => Some(p),
                    _ => None,
                })
                .collect();
            assert_eq!(paragraphs.len(), 3);
            assert_eq!(paragraphs[0].text, "First paragraph.");
            assert!(paragraphs[1].text.contains("bold text"));
        } else {
            panic!("Expected Text content");
        }
    }

    #[test]
    fn test_parse_odt_headings() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_odt()).unwrap();
        if let OdfContent::Text { content, .. } = &doc.content {
            let headings: Vec<_> = content
                .iter()
                .filter_map(|c| match c {
                    OdfTextContent::Heading(h) => Some(h),
                    _ => None,
                })
                .collect();
            assert_eq!(headings.len(), 1);
            assert_eq!(headings[0].text, "Chapter One");
            assert_eq!(headings[0].level, 1);
        } else {
            panic!("Expected Text content");
        }
    }

    #[test]
    fn test_parse_odt_spans() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_odt()).unwrap();
        if let OdfContent::Text { content, .. } = &doc.content {
            let paragraphs: Vec<_> = content
                .iter()
                .filter_map(|c| match c {
                    OdfTextContent::Paragraph(p) => Some(p),
                    _ => None,
                })
                .collect();
            let spans = &paragraphs[1].spans;
            // Mixed content: the bare text around the styled span must come
            // back as plain spans IN ORDER — dropping it glued the sentence
            // together ("… with bold text." reopened as "withbold text.").
            assert_eq!(
                spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
                vec!["Second paragraph with ", "bold text", "."],
                "bare text between spans must survive the re-open"
            );
            assert_eq!(
                spans[1].style_name.as_deref(),
                Some("bold"),
                "the styled span keeps its style reference"
            );
            assert!(
                !spans[0].bold && !spans[2].bold,
                "the bare text spans stay unformatted"
            );
        } else {
            panic!("Expected Text content");
        }
    }

    #[test]
    fn test_parse_manifest() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_odt()).unwrap();
        assert!(doc.manifest.len() >= 2);
        assert!(doc.manifest.iter().any(|e| e.path == "content.xml"));
    }

    #[test]
    fn test_parse_ods_type() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_ods()).unwrap();
        assert_eq!(doc.doc_type, OdfType::Spreadsheet);
    }

    #[test]
    fn test_parse_ods_sheets() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_ods()).unwrap();
        if let OdfContent::Spreadsheet { sheets } = &doc.content {
            assert_eq!(sheets.len(), 1);
            assert_eq!(sheets[0].name, "Sheet1");
            assert_eq!(sheets[0].rows.len(), 2);
        } else {
            panic!("Expected Spreadsheet content");
        }
    }

    #[test]
    fn test_parse_ods_cell_values() {
        let parser = OdfParser::new();
        let doc = parser.parse(&make_minimal_ods()).unwrap();
        if let OdfContent::Spreadsheet { sheets } = &doc.content {
            let row = &sheets[0].rows[1];
            assert_eq!(row.cells.len(), 2);
            assert_eq!(row.cells[0].text, "Alice");
            assert_eq!(row.cells[1].value, Some(95.5));
            assert_eq!(row.cells[1].cell_type, CellType::Number);
        } else {
            panic!("Expected Spreadsheet content");
        }
    }

    #[test]
    fn test_parse_to_document() {
        let parser = OdfParser::new();
        let doc = parser.parse_to_document(&make_minimal_odt()).unwrap();
        assert_eq!(doc.format, "odt");
        assert!(doc.metadata.word_count.unwrap() > 0);
    }

    #[test]
    fn test_rejects_non_odf() {
        let parser = OdfParser::new();
        let result = parser.parse(b"not a zip file at all");
        assert!(result.is_err());
    }

    #[test]
    fn test_odf_type_display() {
        assert_eq!(OdfType::Text.to_string(), "odt");
        assert_eq!(OdfType::Spreadsheet.to_string(), "ods");
        assert_eq!(OdfType::Presentation.to_string(), "odp");
    }

    #[test]
    fn test_parse_empty_data() {
        let parser = OdfParser::new();
        let result = parser.parse(&[]);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.to_string().contains("Empty file"));
    }

    #[test]
    fn test_parse_too_small_data() {
        let parser = OdfParser::new();
        let result = parser.parse(&[0x50, 0x4b, 0x03, 0x04]); // 4 bytes, not a valid ZIP
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.to_string().contains("File too small"));
    }

    // ── Edge cases: malformed and truncated ODF inputs ─────────────────

    #[test]
    fn test_parse_non_zip_data() {
        let parser = OdfParser::new();
        let result = parser.parse(b"This is not a ZIP file");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_random_bytes() {
        let parser = OdfParser::new();
        let data: Vec<u8> = (0..255).collect();
        let result = parser.parse(&data);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_zip_without_content_xml() {
        // Create a minimal ZIP that doesn't contain content.xml
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("mimetype", options).unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();
            zip.finish().unwrap();
        }
        let parser = OdfParser::new();
        let result = parser.parse(&buf.into_inner());
        // Should parse the ZIP but may error when content.xml is missing
        match result {
            Ok(_) => { /* Some implementations may return empty doc */ }
            Err(_) => { /* Error is acceptable */ }
        }
    }

    #[test]
    fn test_parse_zip_with_empty_content_xml() {
        // Create a ZIP with an empty content.xml
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("mimetype", options).unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();
            zip.start_file("content.xml", options).unwrap();
            zip.finish().unwrap();
        }
        let parser = OdfParser::new();
        let result = parser.parse(&buf.into_inner());
        // Should not panic; may return empty doc or error
        match result {
            Ok(_) => { /* Parsed successfully */ }
            Err(_) => { /* Error is acceptable for empty content */ }
        }
    }

    #[test]
    fn test_parse_truncated_zip() {
        // Create a valid ODF ZIP then truncate it
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("mimetype", options).unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();
            zip.start_file("content.xml", options).unwrap();
            zip.write_all(b"<?xml version=\"1.0\"?><office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"><office:body><office:text></office:text></office:body></office:document-content>").unwrap();
            zip.finish().unwrap();
        }
        let data = buf.into_inner();
        // Truncate to various lengths
        for len in [10, 50, 100, data.len() / 2, data.len() - 1] {
            let truncated = &data[..len.min(data.len())];
            let parser = OdfParser::new();
            // Should not panic
            let _ = parser.parse(truncated);
        }
    }

    #[test]
    fn test_parse_zip_with_malformed_content_xml() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("mimetype", options).unwrap();
            zip.write_all(b"application/vnd.oasis.opendocument.text")
                .unwrap();
            zip.start_file("content.xml", options).unwrap();
            zip.write_all(b"<not valid xml <<<").unwrap();
            zip.finish().unwrap();
        }
        let parser = OdfParser::new();
        let result = parser.parse(&buf.into_inner());
        // Should not panic; may error on malformed XML
        match result {
            Ok(_) => { /* Some parsers may be lenient */ }
            Err(_) => { /* Error is expected */ }
        }
    }
}

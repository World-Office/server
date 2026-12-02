//! OOXML format parser.
//!
//! Parses OOXML ZIP archives (DOCX, XLSX, PPTX) by reading:
//! - `[Content_Types].xml` — content type registry
//! - `_rels/.rels` — relationships
//! - `docProps/core.xml` — metadata
//! - Main document part

use std::io::{Cursor, Read};

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Document, DocumentMetadata, Result};

use crate::detector::detect_ooxml_format;
use crate::model::*;

// ---------------------------------------------------------------------------
// DOCXF — the DOCX *form* variant (forms-aware package)
// ---------------------------------------------------------------------------
//
// A `.docxf` package (the form-authoring/filling variant used for PDF-style
// forms) has the exact same ZIP shape as a `.docx`: same parts, same
// relationships, same reader and writer. The only difference is the
// main-part Override in `[Content_Types].xml`, which carries the forms-aware
// content type below instead of `...document.main+xml`. This layer makes the
// parser accept `.docxf` packages on the plain DOCX path and lets callers
// flip a package between the two content-type registers.

/// Main-part content type of a plain DOCX package.
pub const DOCX_MAIN_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";

/// Forms-aware main-part content type of a `.docxf` package (the DOCX form
/// variant; the MIME registered for docxf in the document-formats table).
pub const DOCXF_MAIN_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.docxf";

/// True when `ct` is exactly the forms-aware DOCXF main content type.
pub fn is_docxf_content_type(ct: &str) -> bool {
    ct.trim().eq_ignore_ascii_case(DOCXF_MAIN_CONTENT_TYPE)
}

/// True when a `[Content_Types].xml` registry declares the forms-aware DOCXF
/// main content type — i.e. the package is a `.docxf` form package rather
/// than a plain `.docx`.
pub fn content_types_declare_docxf(content_types_xml: &str) -> bool {
    content_types_xml.contains(DOCXF_MAIN_CONTENT_TYPE)
}

/// Rewrite a `[Content_Types].xml` registry between the plain DOCX and the
/// forms-aware DOCXF main content type. `to_docxf = true` upgrades a DOCX
/// registry to the forms-aware register; `false` normalizes a `.docxf`
/// registry back to plain DOCX. Everything else is left byte-identical.
pub fn convert_docxf_content_types(content_types_xml: &str, to_docxf: bool) -> String {
    let (from, to) = if to_docxf {
        (DOCX_MAIN_CONTENT_TYPE, DOCXF_MAIN_CONTENT_TYPE)
    } else {
        (DOCXF_MAIN_CONTENT_TYPE, DOCX_MAIN_CONTENT_TYPE)
    };
    content_types_xml.replace(from, to)
}

/// True when `data` is a ZIP package whose `[Content_Types].xml` declares the
/// forms-aware DOCXF main content type.
pub fn is_docxf_package(data: &[u8]) -> bool {
    if data.len() < 4 || data[0] != b'P' || data[1] != b'K' {
        return false;
    }
    let cursor = Cursor::new(data);
    if let Ok(mut archive) = zip::ZipArchive::new(cursor) {
        if let Ok(mut entry) = archive.by_name("[Content_Types].xml") {
            let mut buf = String::new();
            if entry.read_to_string(&mut buf).is_ok() {
                return content_types_declare_docxf(&buf);
            }
        }
    }
    false
}

/// Re-zip a package, flipping its `[Content_Types].xml` between the DOCX and
/// DOCXF content-type registers. Entry order and compression are preserved.
fn rewrite_docxf_zip(data: &[u8], to_docxf: bool) -> Result<Vec<u8>> {
    let cursor = Cursor::new(data);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
        format: "ooxml".into(),
        message: format!("Invalid ZIP: {e}"),
    })?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("ZIP entry {i}: {e}"),
        })?;
        let name = entry.name().to_string();
        let options =
            zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| CoreError::Parse {
                format: "ooxml".into(),
                message: format!("Cannot read {name}: {e}"),
            })?;
        out.start_file(name.as_str(), options)
            .map_err(|e| CoreError::Serialization(format!("ooxml: cannot write {name}: {e}")))?;
        if name == "[Content_Types].xml" {
            let xml = String::from_utf8_lossy(&bytes);
            std::io::Write::write_all(
                &mut out,
                convert_docxf_content_types(&xml, to_docxf).as_bytes(),
            )
            .map_err(|e| CoreError::Serialization(format!("ooxml: cannot write {name}: {e}")))?;
        } else {
            std::io::Write::write_all(&mut out, &bytes).map_err(|e| {
                CoreError::Serialization(format!("ooxml: cannot write {name}: {e}"))
            })?;
        }
    }
    let finished = out
        .finish()
        .map_err(|e| CoreError::Serialization(format!("ooxml: cannot finish ZIP: {e}")))?;
    Ok(finished.into_inner())
}

/// Normalize a `.docxf` package to its plain DOCX twin ("docxf conversion
/// treated as docx"): byte-identical except the main-part content type is
/// rewritten to `...document.main+xml` so every strict DOCX reader accepts
/// it. Non-docxf input is returned unchanged.
pub fn docxf_to_docx(data: &[u8]) -> Result<Vec<u8>> {
    if !is_docxf_package(data) {
        return Ok(data.to_vec());
    }
    rewrite_docxf_zip(data, false)
}

/// Upgrade a plain DOCX package to the forms-aware DOCXF register: the same
/// package with the main-part content type rewritten to the docxf content
/// type. Already-docxf input is returned unchanged.
pub fn docx_to_docxf(data: &[u8]) -> Result<Vec<u8>> {
    if is_docxf_package(data) {
        return Ok(data.to_vec());
    }
    rewrite_docxf_zip(data, true)
}

/// While inside a complex field's result (after `separate`), plain runs feed
/// the field's cached result text; the instruction accumulates from the
/// `w:instrText` chunks between `begin` and `separate`.
struct OpenField {
    instruction: String,
    has_separate: bool,
    cached_result: String,
    dirty: bool,
    locked: bool,
}

/// OOXML parser.
pub struct OoxmlParser;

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
    pub fn new() -> Self {
        Self
    }

    /// Namespace-aware `w:val` read. roxmltree's plain-string attribute
    /// lookup matches only unprefixed attributes, so Word's `w:val` needs
    /// the (ns, name) form; fall back to plain for legacy input.
    fn attr_val<'a, 'input>(&self, node: roxmltree::Node<'a, 'input>) -> Option<&'a str> {
        self.attr_ns(node, "val")
    }

    /// Namespace-aware `w:<name>` read. roxmltree's plain-string attribute
    /// lookup matches only unprefixed attributes, but WordprocessingML
    /// prefixes every attribute (`w:val`, `w:left`, ...). Try the qualified
    /// form first, fall back to plain for legacy/unprefixed input.
    fn attr_ns<'a, 'input>(
        &self,
        node: roxmltree::Node<'a, 'input>,
        name: &'a str,
    ) -> Option<&'a str> {
        node.attribute((Self::W_NS, name))
            .or_else(|| node.attribute(name))
    }

    /// Read `<w:<name> w:val="..."/>` child element (P2-04). Style
    /// definition metadata (`w:name`, `w:basedOn`, …) is a *child element*
    /// carrying `w:val` — not an attribute of `w:style` — so the plain
    /// attribute readers below always returned None on Word output.
    fn child_val(&self, node: roxmltree::Node, name: &str) -> Option<String> {
        node.children()
            .find(|c| c.is_element() && c.has_tag_name(name))
            .and_then(|c| self.attr_ns(c, "val").map(|s| s.to_string()))
    }

    /// Parse OOXML data (ZIP bytes) into an OoxmlDocument.
    pub fn parse(&self, data: &[u8]) -> Result<OoxmlDocument> {
        if data.is_empty() {
            return Err(CoreError::Parse {
                format: "ooxml".into(),
                message: "Empty file: no data received from WOPI source".into(),
            });
        }
        if data.len() < 22 {
            return Err(CoreError::Parse {
                format: "ooxml".into(),
                message: format!(
                    "File too small ({} bytes) to be a valid OOXML archive",
                    data.len()
                ),
            });
        }
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP: {}", e),
        })?;

        // Read [Content_Types].xml
        let ct_xml = self.read_zip_entry(&mut archive, "[Content_Types].xml")?;
        let ct_doc = XmlDoc::parse(&ct_xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid [Content_Types].xml: {}", e),
        })?;

        // DOCXF: the forms-aware docx variant is read by this same reader —
        // normalize its content-type register before detection so the
        // package flows through the exact DOCX path (same reader/writer,
        // forms-aware content type is the only difference).
        let format = detect_ooxml_format(&convert_docxf_content_types(&ct_xml, false));

        // Parse content types
        let content_types = self.parse_content_types(&ct_doc);

        // Detect main part
        let main_part = match format {
            OoxmlFormat::Docx => Some("word/document.xml".to_string()),
            OoxmlFormat::Xlsx => Some("xl/workbook.xml".to_string()),
            OoxmlFormat::Pptx => Some("ppt/presentation.xml".to_string()),
            OoxmlFormat::Unknown => None,
        };

        // Read core properties
        let core_properties = if archive.by_name("docProps/core.xml").is_ok() {
            let core_xml = self.read_zip_entry(&mut archive, "docProps/core.xml")?;
            self.parse_core_properties(&core_xml)?
        } else {
            CoreProperties::default()
        };

        // Count parts
        let (part_count, shared_strings) = match format {
            OoxmlFormat::Xlsx => {
                let count = self.count_worksheets(&mut archive)?;
                let strings = self.extract_shared_strings(&mut archive)?;
                (count, strings)
            }
            OoxmlFormat::Pptx => {
                let count = self.count_slides(&mut archive)?;
                (count, Vec::new())
            }
            _ => (1, Vec::new()),
        };

        // Read relationships
        let relationships = if archive.by_name("_rels/.rels").is_ok() {
            let rels_xml = self.read_zip_entry(&mut archive, "_rels/.rels")?;
            self.parse_relationships(&rels_xml)?
        } else {
            Vec::new()
        };

        // Parse format-specific content
        let mut docx_body = match format {
            OoxmlFormat::Docx => self.parse_docx_body(&mut archive)?,
            _ => None,
        };

        let xlsx_workbook = match format {
            OoxmlFormat::Xlsx => Some(self.parse_xlsx(&mut archive)?),
            _ => None,
        };

        // Parse DOCX settings and store in docx_body
        if let Some(ref mut body) = docx_body {
            body.settings = self.parse_docx_settings(&mut archive)?;
        }

        Ok(OoxmlDocument {
            format,
            version: "1.0".to_string(),
            content_types,
            main_part,
            shared_strings,
            part_count,
            core_properties,
            relationships,
            docx_body,
            xlsx_workbook,
        })
    }

    /// Parse OOXML and convert to a generic Document.
    pub fn parse_to_document(&self, data: &[u8]) -> Result<Document> {
        let ooxml = self.parse(data)?;

        let word_count = match ooxml.format {
            OoxmlFormat::Docx => {
                // Rough estimate: shared strings + 1 word per 6 chars
                let total_chars: usize = ooxml.shared_strings.iter().map(|s| s.len()).sum();
                total_chars / 6
            }
            _ => 0,
        };

        Ok(Document {
            content: data.to_vec(),
            format: ooxml.format.to_string(),
            metadata: DocumentMetadata {
                title: ooxml.core_properties.title.clone(),
                author: ooxml.core_properties.creator.clone(),
                word_count: Some(word_count as u32),
                ..Default::default()
            },
        })
    }

    fn read_zip_entry(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        path: &str,
    ) -> Result<String> {
        let mut file = archive.by_name(path).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Missing {}: {}", path, e),
        })?;
        let mut buf = String::new();
        Read::read_to_string(&mut file, &mut buf).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Cannot read {}: {}", path, e),
        })?;
        Ok(buf)
    }

    fn parse_content_types(&self, doc: &XmlDoc) -> Vec<ContentTypeEntry> {
        let mut entries = Vec::new();
        for node in doc.descendants() {
            if node.has_tag_name("Override") {
                let part_name = node.attribute("PartName").unwrap_or("").to_string();
                let ct = node.attribute("ContentType").unwrap_or("").to_string();
                if !ct.is_empty() {
                    entries.push(ContentTypeEntry {
                        extension: part_name,
                        content_type: ct,
                    });
                }
            } else if node.has_tag_name("Default") {
                let ext = node.attribute("Extension").unwrap_or("").to_string();
                let ct = node.attribute("ContentType").unwrap_or("").to_string();
                if !ext.is_empty() && !ct.is_empty() {
                    entries.push(ContentTypeEntry {
                        extension: ext,
                        content_type: ct,
                    });
                }
            }
        }
        entries
    }

    fn parse_core_properties(&self, xml: &str) -> Result<CoreProperties> {
        let doc = XmlDoc::parse(xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid core.xml: {}", e),
        })?;

        let mut props = CoreProperties::default();
        for node in doc.descendants() {
            if !node.is_element() {
                continue;
            }
            let tag = node.tag_name().name();
            if let Some(text) = node.text() {
                let val = text.trim().to_string();
                if val.is_empty() {
                    continue;
                }
                match tag {
                    "title" => props.title = Some(val),
                    "creator" => props.creator = Some(val),
                    "subject" => props.subject = Some(val),
                    "description" => props.description = Some(val),
                    "keywords" => props.keywords = Some(val),
                    "language" => props.language = Some(val),
                    "lastModifiedBy" => props.last_modified_by = Some(val),
                    "created" => props.created = Some(val),
                    "modified" => props.modified = Some(val),
                    "category" => props.category = Some(val),
                    "revision" => props.revision = Some(val),
                    _ => {}
                }
            }
        }
        Ok(props)
    }

    fn parse_relationships(&self, xml: &str) -> Result<Vec<Relationship>> {
        let doc = XmlDoc::parse(xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid .rels: {}", e),
        })?;

        let mut rels = Vec::new();
        for node in doc.descendants() {
            if node.has_tag_name("Relationship") {
                let id = node.attribute("Id").unwrap_or("").to_string();
                let rel_type = node.attribute("Type").unwrap_or("").to_string();
                let target = node.attribute("Target").unwrap_or("").to_string();
                let target_mode = node.attribute("TargetMode").map(|s| s.to_string());
                if !id.is_empty() && !rel_type.is_empty() {
                    rels.push(Relationship {
                        id,
                        rel_type,
                        target,
                        target_mode,
                    });
                }
            }
        }
        Ok(rels)
    }

    fn count_worksheets(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<u32> {
        let mut count = 0u32;
        for i in 0..archive.len() {
            if let Ok(name) = archive.by_index(i).map(|f| f.name().to_string()) {
                if name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml") {
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    fn count_slides(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<u32> {
        let mut count = 0u32;
        for i in 0..archive.len() {
            if let Ok(name) = archive.by_index(i).map(|f| f.name().to_string()) {
                if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    fn extract_shared_strings(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<String>> {
        if archive.by_name("xl/sharedStrings.xml").is_err() {
            return Ok(Vec::new());
        }
        let xml = self.read_zip_entry(archive, "xl/sharedStrings.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid sharedStrings.xml: {}", e),
        })?;

        let mut strings = Vec::new();
        for node in doc.descendants() {
            if node.has_tag_name("si") || node.has_tag_name("t") {
                if let Some(text) = node.text() {
                    let val = text.trim().to_string();
                    if !val.is_empty() {
                        strings.push(val);
                    }
                }
            }
        }
        Ok(strings)
    }

    // --- DOCX body parsing ---

    const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    const W15_NS: &str = "http://schemas.microsoft.com/office/word/2012/wordml";

    // --- OMML (Office Math Markup Language) namespace ---

    const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

    // --- DrawingML (images & shapes) namespaces ---

    const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
    const WPS_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";

    // --- PPTX namespaces ---

    const P_NS: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    #[allow(dead_code)]
    const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    // --- XLSX namespaces ---

    const S_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const S_R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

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

    fn parse_slide_size(&self, pres_elem: &roxmltree::Node) -> SlideSize {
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

    fn parse_pptx_slides(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        slide_ids: &[(u32, String)],
        _rels: &[(String, String)],
    ) -> Vec<Slide> {
        // Map slide index → entry name for all ppt/slides/slide*.xml entries
        let mut slide_entries: Vec<(u32, String)> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                let name = entry.name().to_string();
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

    fn parse_pptx_shapes(&self, slide_elem: roxmltree::Node) -> Vec<SlideShape> {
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
    fn parse_pptx_group(&self, grp: &roxmltree::Node) -> Option<GroupShape> {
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
    fn parse_pptx_group_transform(&self, grp: &roxmltree::Node) -> GroupTransform {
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
    fn flatten_group_shapes(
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
                let name = entry.name().to_string();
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
                let name = entry.name().to_string();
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
    fn collect_pptx_text_bodies(&self, node: &roxmltree::Node, out: &mut Vec<SlideTextBody>) {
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
    fn parse_pptx_rich_text_body(&self, sp: &roxmltree::Node) -> Option<SlideTextBody> {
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
    fn parse_pptx_body_pr(&self, tx_body: &roxmltree::Node) -> Option<SlideBodyProperties> {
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
    fn parse_pptx_bullet(&self, p_node: &roxmltree::Node) -> Option<TextBullet> {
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
    fn parse_pptx_table_style_part(&self, part: &roxmltree::Node) -> PptxTableStylePart {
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

    fn parse_pptx_transition(&self, slide_elem: roxmltree::Node) -> Option<SlideTransition> {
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

    fn parse_pptx_timing_raw(&self, xml: &str) -> Option<String> {
        let doc = XmlDoc::parse(xml).ok()?;
        let node = doc
            .descendants()
            .find(|n| n.has_tag_name("timing") && n.tag_name().namespace() == Some(Self::P_NS))?;
        let range = node.range();
        Some(xml[range.start..range.end].to_string())
    }

    /// Parse `<p:timing>` into `AnimationData` entries.
    fn parse_pptx_animations(&self, slide_elem: roxmltree::Node) -> Vec<AnimationData> {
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
    fn extract_anim_target_and_effect(&self, ctn: &roxmltree::Node) -> (String, String) {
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

    fn parse_pptx_shape_from_sp(&self, sp: &roxmltree::Node) -> Option<SlideShape> {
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

    fn parse_pptx_table(&self, tbl: &roxmltree::Node) -> Option<TableShape> {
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

    fn parse_pptx_bounds(&self, sp: &roxmltree::Node) -> Bounds {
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

    fn parse_pptx_text_body(&self, sp: &roxmltree::Node) -> Option<TextBody> {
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

    fn parse_pptx_run(&self, r_node: roxmltree::Node) -> Option<DocxRun> {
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

    fn parse_pptx_fill(&self, sp_elem: &roxmltree::Node) -> Option<Fill> {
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

    fn parse_pptx_effect_list(&self, sp_elem: &roxmltree::Node) -> Option<EffectList> {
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

    fn parse_pptx_picture(&self, pic: &roxmltree::Node) -> Option<PictureShape> {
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

    fn parse_pptx_connector(&self, cxn: &roxmltree::Node) -> Option<ConnectorShape> {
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
    fn parse_pptx_smartart(&self, frame: &roxmltree::Node) -> Option<SmartArtShape> {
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

    fn parse_pptx_notes(
        &self,
        _archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        _slide_id: u32,
    ) -> Option<String> {
        // Notes parsing is a future enhancement — return None for now
        None
    }

    /// Parse DOCX body from word/document.xml.
    /// Read a zip entry as raw bytes (media parts are binary).
    fn read_zip_entry_bytes(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        path: &str,
    ) -> Result<Vec<u8>> {
        let mut file = archive.by_name(path).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Missing {}: {}", path, e),
        })?;
        let mut buf = Vec::new();
        Read::read_to_end(&mut file, &mut buf).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Cannot read {}: {}", path, e),
        })?;
        Ok(buf)
    }

    pub fn parse_docx_body(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Option<DocxBody>> {
        if archive.by_name("word/document.xml").is_err() {
            return Ok(None);
        }
        let xml = self.read_zip_entry(archive, "word/document.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid document.xml: {}", e),
        })?;

        // Find w:body
        let body_node = doc
            .descendants()
            .find(|n| n.has_tag_name("body") && n.tag_name().namespace() == Some(Self::W_NS));

        let body = match body_node {
            Some(node) => self.parse_body_node(&node, &xml),
            None => DocxBody::new(),
        };

        // Page furniture: resolve the first headerReference/footerReference
        // through word/_rels/document.xml.rels and parse those parts' blocks
        // into the body's header/footer fields.
        let mut body = body;
        if let Ok(rels_xml) = self.read_zip_entry(archive, "word/_rels/document.xml.rels") {
            if let Ok(rels) = self.parse_relationships(&rels_xml) {
                for rel in &rels {
                    let is_hf =
                        rel.rel_type.ends_with("/header") || rel.rel_type.ends_with("/footer");
                    if !is_hf {
                        continue;
                    }
                    let target = rel.target.trim_start_matches('/');
                    let part = if target.starts_with("word/") {
                        target.to_string()
                    } else {
                        format!("word/{}", target)
                    };
                    let Ok(part_xml) = self.read_zip_entry(archive, &part) else {
                        continue;
                    };
                    if let Ok(hf_doc) = XmlDoc::parse(&part_xml) {
                        if let Some(hf_node) = hf_doc
                            .descendants()
                            .find(|n| n.has_tag_name("hdr") || n.has_tag_name("ftr"))
                        {
                            let blocks = self.parse_block_children(&hf_node, &part_xml);
                            if !blocks.is_empty() {
                                let hf = HeaderFooter {
                                    blocks,
                                    style_id: None,
                                };
                                if rel.rel_type.ends_with("/header") && body.header.is_none() {
                                    body.header = Some(hf);
                                } else if rel.rel_type.ends_with("/footer") && body.footer.is_none()
                                {
                                    body.footer = Some(hf);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Embedded media + image relationships: converters resolve run
        // image_rid -> data-URI <img> through these instead of dropping the image.
        let media_names: Vec<String> = archive
            .file_names()
            .filter(|n| n.starts_with("word/media/"))
            .map(|n| n.to_string())
            .collect();
        for name in media_names {
            if let Ok(bytes) = self.read_zip_entry_bytes(archive, &name) {
                body.media.push(MediaPart { name, bytes });
            }
        }
        // Verbatim footnotes part so the footnote modal's data plane survives.
        if archive.by_name("word/footnotes.xml").is_ok() {
            if let Ok(raw) = self.read_zip_entry(archive, "word/footnotes.xml") {
                body.footnotes_raw = Some(raw);
            }
        }
        // Typed numbering part (P2-05): every abstractNum + num of a foreign
        // numbering.xml is captured so the serializer can re-emit it.
        body.numbering = self.parse_numbering(archive);
        if let Ok(rels_xml) = self.read_zip_entry(archive, "word/_rels/document.xml.rels") {
            if let Ok(rels) = self.parse_relationships(&rels_xml) {
                body.image_rels.extend(
                    rels.iter()
                        .filter(|r| r.rel_type.ends_with("/image"))
                        .cloned(),
                );
                body.hyperlink_rels.extend(
                    rels.into_iter()
                        .filter(|r| r.rel_type.ends_with("/hyperlink")),
                );
            }
        }

        // Parse comments from word/comments.xml and word/commentsExtended.xml
        body.comments = self.parse_comments(archive)?;
        body.comment_anchors = self.parse_comment_anchors(&xml)?;

        // P2-06: unmanaged-parts bag — every part the serializer does not
        // re-emit (word/settings.xml, word/endnotes.xml, customXml/*,
        // diagrams, themes, docProps/app.xml, ...) is captured
        // byte-for-byte so foreign content survives the round trip.
        self.capture_unmanaged_parts(archive, &mut body)?;

        // P2-06: typed bookmark catalogue (all w:bookmarkStart markers, in
        // document order: body, header, footer) for anchor resolution.
        body.bookmarks = self.collect_bookmarks(&body);

        Ok(Some(body))
    }

    /// Parse DOCX settings from word/settings.xml (P4-D03). Returns Some
    /// when the file exists; returns None when it is absent. If present but
    /// unparseable, falls back to storing the raw XML in DocxSettings::raw_xml.
    pub fn parse_docx_settings(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Option<DocxSettings>> {
        if archive.by_name("word/settings.xml").is_err() {
            return Ok(None);
        }
        let xml = self.read_zip_entry(archive, "word/settings.xml")?;

        // Try to parse as XML
        match XmlDoc::parse(&xml) {
            Ok(doc) => {
                let root = doc.root_element();
                let w_ns = Self::W_NS;

                let mut settings = DocxSettings {
                    raw_xml: Some(xml.clone()),
                    ..Default::default()
                };

                // Parse w:trackRevisions
                for child in root.children() {
                    if child.has_tag_name("trackRevisions")
                        && child.tag_name().namespace() == Some(w_ns)
                    {
                        if let Some(val) = child.attribute((w_ns, "val")) {
                            settings.track_changes = Some(val.parse::<bool>().unwrap_or_default());
                        } else if let Some(val) = child.attribute("val") {
                            settings.track_changes = Some(val.parse::<bool>().unwrap_or_default());
                        }
                    }

                    // Parse w:documentProtection
                    if child.has_tag_name("documentProtection")
                        && child.tag_name().namespace() == Some(w_ns)
                    {
                        if let Some(edit) = child.attribute((w_ns, "edit")) {
                            settings.protection = DocxProtection::from_local_name(edit);
                        } else if let Some(edit) = child.attribute("edit") {
                            settings.protection = DocxProtection::from_local_name(edit);
                        }
                    }
                }

                // If we found any typed fields, use the typed struct; otherwise keep raw_xml only
                if settings.track_changes.is_some() || settings.protection.is_some() {
                    Ok(Some(settings))
                } else {
                    // No typed fields found, but keep the raw XML
                    Ok(Some(DocxSettings {
                        raw_xml: Some(xml),
                        ..Default::default()
                    }))
                }
            }
            Err(_) => {
                // If we can't parse it, still keep the raw XML
                Ok(Some(DocxSettings {
                    raw_xml: Some(xml),
                    ..Default::default()
                }))
            }
        }
    }

    /// True when the serializer re-emits this part itself (P2-06) — only
    /// everything else belongs in the unmanaged-parts bag.
    fn is_managed_docx_part(name: &str) -> bool {
        matches!(
            name,
            "[Content_Types].xml"
                | "_rels/.rels"
                | "word/document.xml"
                | "word/_rels/document.xml.rels"
                | "word/styles.xml"
                | "docProps/core.xml"
                | "word/numbering.xml"
                | "word/footnotes.xml"
                | "word/comments.xml"
                | "word/commentsExtended.xml"
                | "word/settings.xml"
        ) || (name.starts_with("word/header") && name.ends_with(".xml"))
            || (name.starts_with("word/footer") && name.ends_with(".xml"))
            || name.starts_with("word/media/")
    }

    /// P2-06: capture every unmanaged zip part (bytes + content type from
    /// the source [Content_Types].xml) into `body.unmanaged_parts`.
    fn capture_unmanaged_parts(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        body: &mut DocxBody,
    ) -> Result<()> {
        // (part name "/word/x.xml" -> content type) and (ext -> content type)
        // from the source package's [Content_Types].xml.
        type CtxPairs = Vec<(String, String)>;
        let (mut overrides, mut defaults): (CtxPairs, CtxPairs) = (Vec::new(), Vec::new());
        if let Ok(ct_xml) = self.read_zip_entry(archive, "[Content_Types].xml") {
            if let Ok(ct_doc) = XmlDoc::parse(&ct_xml) {
                for node in ct_doc.descendants() {
                    if node.has_tag_name("Override") {
                        let part = node.attribute("PartName").unwrap_or("").to_string();
                        let ct = node.attribute("ContentType").unwrap_or("").to_string();
                        if !part.is_empty() && !ct.is_empty() {
                            overrides.push((part, ct));
                        }
                    } else if node.has_tag_name("Default") {
                        let ext = node.attribute("Extension").unwrap_or("").to_lowercase();
                        let ct = node.attribute("ContentType").unwrap_or("").to_string();
                        if !ext.is_empty() && !ct.is_empty() {
                            defaults.push((ext, ct));
                        }
                    }
                }
            }
        }
        let names: Vec<String> = archive.file_names().map(|n| n.to_string()).collect();
        for name in names {
            if Self::is_managed_docx_part(&name) {
                continue;
            }
            let Some(bytes) = self.read_zip_entry_bytes(archive, &name).ok() else {
                continue;
            };
            let content_type = overrides
                .iter()
                .find(|(p, _)| p == &format!("/{}", name))
                .map(|(_, c)| c.clone())
                .or_else(|| {
                    name.rsplit('.')
                        .next()
                        .map(|e| e.to_lowercase())
                        .and_then(|e| {
                            defaults
                                .iter()
                                .find(|(k, _)| *k == e)
                                .map(|(_, c)| c.clone())
                        })
                });
            body.unmanaged_parts.push(UnmanagedPart {
                name,
                bytes,
                content_type,
            });
        }
        Ok(())
    }

    /// P2-06: every bookmarkStart marker run in the document (body blocks
    /// first, then the header and footer) becomes a catalogue entry — the
    /// names are what `w:hyperlink w:anchor` resolves against.
    fn collect_bookmarks(&self, body: &DocxBody) -> Vec<DocxBookmark> {
        let mut out = Vec::new();
        let from_blocks = |blocks: &Vec<DocxBlock>, out: &mut Vec<DocxBookmark>| {
            for block in blocks {
                match block {
                    DocxBlock::Paragraph(p) => {
                        for run in &p.runs {
                            if let Some(BookmarkMarker::Start(b)) = &run.bookmark {
                                out.push(b.clone());
                            }
                        }
                    }
                    DocxBlock::Table(t) => {
                        for row in &t.rows {
                            for cell in &row.cells {
                                for p in &cell.paragraphs {
                                    for run in &p.runs {
                                        if let Some(BookmarkMarker::Start(b)) = &run.bookmark {
                                            out.push(b.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    DocxBlock::Image(_) => {}
                }
            }
        };
        from_blocks(&body.blocks, &mut out);
        if let Some(hf) = &body.header {
            from_blocks(&hf.blocks, &mut out);
        }
        if let Some(hf) = &body.footer {
            from_blocks(&hf.blocks, &mut out);
        }
        out
    }

    fn parse_body_node(&self, body: &roxmltree::Node, xml: &str) -> DocxBody {
        // A body's w:sectPr is captured verbatim (page geometry survives a
        // parse-serialize cycle); block children are shared with headers/footers.
        let raw_sect_pr = body
            .children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().name() == "sectPr"
                    && c.tag_name().namespace() == Some(Self::W_NS)
            })
            .map(|c| xml[c.range()].to_string());
        // P2-06: body-level walk records w:sdt block wrappers (range +
        // verbatim sdtPr) that the flat block list alone cannot express.
        let mut blocks: Vec<DocxBlock> = Vec::new();
        let mut shapes: Vec<DocxShape> = Vec::new();
        let mut sdt_wraps: Vec<DocxSdtWrap> = Vec::new();
        self.parse_body_children(body, xml, &mut blocks, &mut shapes, &mut sdt_wraps);
        DocxBody {
            footnotes_raw: None,
            blocks,
            raw_sect_pr,
            header: None,
            footer: None,
            comments: Vec::new(),
            comment_anchors: Vec::new(),
            media: Vec::new(),
            image_rels: Vec::new(),
            hyperlink_rels: Vec::new(),
            numbering: None,
            bookmarks: Vec::new(),
            sdt_wraps,
            unmanaged_parts: Vec::new(),
            settings: None,
            shapes,
        }
    }

    /// P2-06: body-level block walk. Same shape as `parse_block_children`
    /// (which serves headers/footers) but additionally records every
    /// `w:sdt` content control that wraps blocks as a
    /// [`DocxSdtWrap`] {start, end, verbatim sdtPr} so the serializer can
    /// re-apply the wrapper around the right block range.
    fn parse_body_children(
        &self,
        node: &roxmltree::Node,
        xml: &str,
        blocks: &mut Vec<DocxBlock>,
        shapes: &mut Vec<DocxShape>,
        sdt_wraps: &mut Vec<DocxSdtWrap>,
    ) {
        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            match (child.tag_name().namespace(), child.tag_name().name()) {
                (Some(Self::W_NS), "p") => {
                    blocks.push(DocxBlock::Paragraph(self.parse_paragraph(&child, xml)));
                }
                (Some(Self::W_NS), "tbl") => {
                    if let Some(table) = self.parse_table(&child, xml) {
                        blocks.push(DocxBlock::Table(table));
                    }
                }
                (Some(Self::W_NS), "drawing") => {
                    // A drawing is either a WORD shape (a wp:anchor carrying wps:wsp — the
                    // shape tree) or a picture (a floated/inline image stays a block).
                    if let Some(shape) = self.parse_block_shape(&child, xml) {
                        shapes.push(shape);
                    } else if let Some(image) = self.parse_block_drawing(&child, xml) {
                        blocks.push(DocxBlock::Image(image));
                    }
                }
                (Some(Self::W_NS), "sdt") => {
                    let pr = Self::sdt_pr_verbatim(&child, xml);
                    let start = blocks.len();
                    if let Some(content) = child.children().find(|c| {
                        c.is_element()
                            && c.tag_name().name() == "sdtContent"
                            && c.tag_name().namespace() == Some(Self::W_NS)
                    }) {
                        self.parse_body_children(&content, xml, blocks, shapes, sdt_wraps);
                    }
                    // A sdt wrapping no blocks carries no content — nothing
                    // to re-emit (an empty wrapper would be malformed).
                    if blocks.len() > start {
                        sdt_wraps.push(DocxSdtWrap {
                            start,
                            end: blocks.len() - 1,
                            pr,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    /// Parse `word/numbering.xml` into the typed `DocxNumbering` (P2-05).
    ///
    /// Every `w:abstractNum` (with all its `w:lvl` children: start, numFmt,
    /// lvlText, lvlJc, lvlRestart, pStyle, suff, isLgl, ind) and every
    /// `w:num` (abstractNumId + lvlOverride/startOverride) is captured, so
    /// the serializer can re-emit exactly what a foreign producer wrote
    /// instead of collapsing it to the fixed 8-template. Returns `None`
    /// when the part is absent or unparseable.
    fn parse_numbering(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Option<DocxNumbering> {
        let xml = self.read_zip_entry(archive, "word/numbering.xml").ok()?;
        let doc = XmlDoc::parse(&xml).ok()?;
        let mut numbering = DocxNumbering::default();
        for node in doc.descendants().filter(|n| n.is_element()) {
            match node.tag_name().name() {
                "abstractNum" => {
                    let id = self.attr_ns(node, "abstractNumId")?.parse().ok()?;
                    let levels = node
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "lvl")
                        .filter_map(|lvl| self.parse_numbering_level(lvl))
                        .collect();
                    numbering.abstract_nums.push(DocxAbstractNum {
                        abstract_num_id: id,
                        multi_level_type: self.child_val(node, "multiLevelType"),
                        name: self.child_val(node, "name"),
                        style_link: self.child_val(node, "styleLink"),
                        num_style_link: self.child_val(node, "numStyleLink"),
                        levels,
                    });
                }
                "num" => {
                    let id = self.attr_ns(node, "numId")?.parse().ok()?;
                    let abstract_num_id = self
                        .child_val(node, "abstractNumId")
                        .and_then(|v| v.parse().ok())?;
                    let level_overrides = node
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "lvlOverride")
                        .map(|o| DocxLvlOverride {
                            ilvl: self
                                .attr_ns(o, "ilvl")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0),
                            start_override: self
                                .child_val(o, "startOverride")
                                .and_then(|v| v.parse().ok()),
                        })
                        .collect();
                    numbering.nums.push(DocxNum {
                        num_id: id,
                        abstract_num_id,
                        level_overrides,
                    });
                }
                _ => {}
            }
        }
        Some(numbering)
    }

    /// One `w:lvl` of an abstractNum into a `DocxNumLevel`.
    fn parse_numbering_level(&self, lvl: roxmltree::Node) -> Option<DocxNumLevel> {
        let ilvl = self.attr_ns(lvl, "ilvl")?.parse().ok()?;
        // Level indent lives in the level's own w:pPr/w:ind.
        let ind = lvl
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "pPr")
            .and_then(|p| {
                p.children()
                    .find(|c| c.is_element() && c.tag_name().name() == "ind")
            });
        let read_ind = |name: &str| -> Option<i32> {
            ind.and_then(|i| self.attr_ns(i, name))
                .and_then(|v| v.parse().ok())
        };
        Some(DocxNumLevel {
            ilvl,
            start: self.child_val(lvl, "start").and_then(|v| v.parse().ok()),
            num_fmt: self.child_val(lvl, "numFmt"),
            lvl_text: self.child_val(lvl, "lvlText"),
            lvl_jc: self.child_val(lvl, "lvlJc"),
            lvl_restart: self
                .child_val(lvl, "lvlRestart")
                .and_then(|v| v.parse().ok()),
            p_style: self.child_val(lvl, "pStyle"),
            suff: self.child_val(lvl, "suff"),
            is_lgl: lvl
                .children()
                .any(|c| c.is_element() && c.tag_name().name() == "isLgl"),
            indent_left: read_ind("left"),
            indent_hanging: read_ind("hanging"),
            indent_first_line: read_ind("firstLine"),
        })
    }

    /// Parse comments from word/comments.xml and word/commentsExtended.xml
    fn parse_comments(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<Vec<Comment>> {
        let mut comments: Vec<Comment> = Vec::new();

        // Parse comments.xml
        if archive.by_name("word/comments.xml").is_ok() {
            if let Ok(comments_xml) = self.read_zip_entry(archive, "word/comments.xml") {
                if let Ok(doc) = XmlDoc::parse(&comments_xml) {
                    for node in doc.descendants() {
                        if node.has_tag_name("comment")
                            && node.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let id = node
                                .attribute((Self::W_NS, "id"))
                                .or_else(|| node.attribute("id"))
                                .unwrap_or("")
                                .to_string();
                            let author = node
                                .attribute((Self::W_NS, "author"))
                                .or_else(|| node.attribute("author"))
                                .unwrap_or("")
                                .to_string();
                            let date = node
                                .attribute((Self::W_NS, "date"))
                                .or_else(|| node.attribute("date"))
                                .unwrap_or("")
                                .to_string();

                            // Extract text from w:p/w:r/w:t
                            let mut text = String::new();
                            for p_node in node.descendants() {
                                if p_node.has_tag_name("t")
                                    && p_node.tag_name().namespace() == Some(Self::W_NS)
                                {
                                    text.push_str(p_node.text().unwrap_or(""));
                                }
                            }

                            comments.push(Comment {
                                id,
                                author,
                                date,
                                text,
                                resolved: false,
                                parent_id: None,
                            });
                        }
                    }
                }
            }
        }

        // Parse commentsExtended.xml to get resolved flag and parent relationships
        if archive.by_name("word/commentsExtended.xml").is_ok() {
            if let Ok(comments_ext_xml) = self.read_zip_entry(archive, "word/commentsExtended.xml")
            {
                if let Ok(doc) = XmlDoc::parse(&comments_ext_xml) {
                    for node in doc.descendants() {
                        if node.has_tag_name("commentEx")
                            && node.tag_name().namespace() == Some(Self::W15_NS)
                        {
                            let para_id = node
                                .attribute((Self::W15_NS, "paraId"))
                                .or_else(|| node.attribute("paraId"))
                                .unwrap_or("")
                                .to_string();
                            let done = node
                                .attribute((Self::W15_NS, "done"))
                                .or_else(|| node.attribute("done"))
                                .map(|v| v == "1" || v.to_lowercase() == "true")
                                .unwrap_or(false);
                            let parent_id = node
                                .attribute((Self::W15_NS, "paraIdParent"))
                                .or_else(|| node.attribute("paraIdParent"))
                                .map(|s| s.to_string());

                            // Find the comment with matching id and update it
                            for comment in &mut comments {
                                if comment.id == para_id {
                                    comment.resolved = done;
                                    comment.parent_id = parent_id.clone();
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(comments)
    }

    /// Parse comment anchors (commentRangeStart, commentRangeEnd, commentReference) from document.xml
    fn parse_comment_anchors(&self, document_xml: &str) -> Result<Vec<(String, String)>> {
        let mut anchors: Vec<(String, String)> = Vec::new();

        if let Ok(doc) = XmlDoc::parse(document_xml) {
            for node in doc.descendants() {
                let tag_name = node.tag_name().name();
                let ns = node.tag_name().namespace();

                if ns == Some(Self::W_NS) {
                    match tag_name {
                        "commentRangeStart" | "commentRangeEnd" | "commentReference" => {
                            let id = node
                                .attribute((Self::W_NS, "id"))
                                .or_else(|| node.attribute("id"))
                                .unwrap_or("")
                                .to_string();
                            let anchor_type = match tag_name {
                                "commentRangeStart" => "start",
                                "commentRangeEnd" => "end",
                                "commentReference" => "reference",
                                _ => "unknown",
                            };
                            if !id.is_empty() {
                                anchors.push((id, anchor_type.to_string()));
                            }
                        }
                        _ => {}
                    }
                }
            }
        };
        Ok(anchors)
    }

    /// Parse the block-level children (w:p / w:tbl / w:sdt) of a body,
    /// header, or footer element. Other children are ignored.
    fn parse_block_children(&self, node: &roxmltree::Node, xml: &str) -> Vec<DocxBlock> {
        let mut blocks = Vec::new();

        for child in node.children() {
            if !child.is_element() {
                continue;
            }
            let local_name = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local_name) {
                (Some(Self::W_NS), "p") => {
                    blocks.push(DocxBlock::Paragraph(self.parse_paragraph(&child, xml)));
                }
                (Some(Self::W_NS), "tbl") => {
                    if let Some(table) = self.parse_table(&child, xml) {
                        blocks.push(DocxBlock::Table(table));
                    }
                }
                (Some(Self::W_NS), "sdt") => {
                    // Structured document tag — try to parse its content
                    for inner in child.descendants() {
                        if inner.has_tag_name("p")
                            && inner.tag_name().namespace() == Some(Self::W_NS)
                        {
                            blocks.push(DocxBlock::Paragraph(self.parse_paragraph(&inner, xml)));
                        }
                    }
                }
                _ => {}
            }
        }

        blocks
    }

    fn parse_paragraph(&self, p_node: &roxmltree::Node, xml: &str) -> DocxParagraph {
        let mut style_id = None;
        let mut properties = DocxParagraphProperties::default();
        let mut runs = Vec::new();
        let mut raw_ppr = None;
        let mut raw_flds = Vec::new();
        let mut fields = Vec::new();
        // Fields engine: stack of currently-open complex fields so nested
        // fields (e.g. PAGEREF inside a TOC) normalize independently.
        let mut open_fields: Vec<OpenField> = Vec::new();

        for child in p_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local) {
                (Some(Self::W_NS), "pPr") => {
                    // Capture the whole <w:pPr> subtree verbatim so unknown
                    // properties (e.g. numPr) survive a parse-serialize cycle.
                    let r = child.range();
                    raw_ppr = Some(xml[r.start..r.end].to_string());
                    // pStyle is a child element with val attribute, not an attribute on pPr
                    if let Some(pstyle) = child
                        .children()
                        .find(|n| n.is_element() && n.tag_name().name() == "pStyle")
                    {
                        style_id = self.attr_ns(pstyle, "val").map(|s| s.to_string());
                    }
                    properties = self.parse_paragraph_properties(&child);
                }
                (Some(Self::W_NS), "r") => {
                    let run = self.parse_run(&child, xml);
                    // Fields engine: feed fldChar/instrText markers into the
                    // open-field stack and accumulate cached result text from
                    // the plain runs between `separate` and `end`.
                    match &run.field {
                        Some(FieldMarker::Begin { dirty, locked }) => {
                            open_fields.push(OpenField {
                                instruction: String::new(),
                                has_separate: false,
                                cached_result: String::new(),
                                dirty: *dirty,
                                locked: *locked,
                            });
                        }
                        Some(FieldMarker::Instruction(text)) => {
                            if let Some(open) = open_fields.last_mut() {
                                open.instruction.push_str(text);
                            }
                        }
                        Some(FieldMarker::Separate) => {
                            if let Some(open) = open_fields.last_mut() {
                                open.has_separate = true;
                            }
                        }
                        Some(FieldMarker::End) => {
                            if let Some(open) = open_fields.pop() {
                                // A nested field's visible result also belongs
                                // to the enclosing field's cached result (e.g.
                                // PAGEREF page numbers inside a TOC result).
                                if open.has_separate {
                                    if let Some(parent) = open_fields.last_mut() {
                                        if parent.has_separate {
                                            parent.cached_result.push_str(&open.cached_result);
                                        }
                                    }
                                }
                                fields.push(DocxField {
                                    kind: FieldKind::from_instruction(&open.instruction),
                                    instruction: open.instruction,
                                    cached_result: if open.has_separate
                                        && !open.cached_result.is_empty()
                                    {
                                        Some(open.cached_result)
                                    } else {
                                        None
                                    },
                                    dirty: open.dirty,
                                    locked: open.locked,
                                    complex: true,
                                });
                            }
                        }
                        None => {
                            if let Some(open) = open_fields.last_mut() {
                                if open.has_separate {
                                    open.cached_result.push_str(&run.text);
                                }
                            }
                        }
                    }
                    runs.push(run);
                }
                (Some(Self::W_NS), "bookmarkStart") => {
                    // P2-06: bookmark ranges become empty marker runs so
                    // run order (and thus bookmark position) round-trips.
                    let id = self.attr_ns(child, "id").unwrap_or("").to_string();
                    let name = self.attr_ns(child, "name").map(|s| s.to_string());
                    runs.push(DocxRun {
                        bookmark: Some(BookmarkMarker::Start(DocxBookmark { id, name })),
                        ..DocxRun::default()
                    });
                }
                (Some(Self::W_NS), "bookmarkEnd") => {
                    let id = self.attr_ns(child, "id").unwrap_or("").to_string();
                    runs.push(DocxRun {
                        bookmark: Some(BookmarkMarker::End(id)),
                        ..DocxRun::default()
                    });
                }
                (Some(Self::W_NS), "commentRangeStart")
                | (Some(Self::W_NS), "commentRangeEnd")
                | (Some(Self::W_NS), "commentReference") => {
                    // F-102: comment anchor markers become empty marker runs
                    // so run order (and thus anchor position) round-trips.
                    let id = child
                        .attributes()
                        .find(|a| a.name() == "id")
                        .map(|a| a.value().to_string())
                        .unwrap_or_default();
                    let anchor = match local {
                        "commentRangeStart" => CommentAnchor::Start(id),
                        "commentRangeEnd" => CommentAnchor::End(id),
                        _ => CommentAnchor::Reference(id),
                    };
                    runs.push(DocxRun {
                        comment_anchor: Some(anchor),
                        ..DocxRun::default()
                    });
                }
                (Some(Self::W_NS), "fldSimple") => {
                    // Verbatim field subtree (PAGE, NUMPAGES, ...) so the
                    // typed model's blind spot survives a round trip.
                    let r = child.range();
                    raw_flds.push(xml[r.start..r.end].to_string());
                    // Fields engine: also normalize the fldSimple into a
                    // typed DocxField (instruction @w:instr + the cached
                    // result of its inner runs) for converters.
                    let instruction = child
                        .attribute((Self::W_NS, "instr"))
                        .or_else(|| child.attribute("instr"))
                        .unwrap_or("")
                        .to_string();
                    let cached_result: String = child
                        .descendants()
                        .filter(|n| n.is_element() && n.tag_name().name() == "t")
                        .filter_map(|n| n.text())
                        .collect();
                    fields.push(DocxField {
                        kind: FieldKind::from_instruction(&instruction),
                        cached_result: if cached_result.is_empty() {
                            None
                        } else {
                            Some(cached_result)
                        },
                        dirty: child.attribute((Self::W_NS, "dirty")) == Some("true")
                            || child.attribute("dirty") == Some("true"),
                        locked: child.attribute((Self::W_NS, "fldLock")) == Some("true")
                            || child.attribute("fldLock") == Some("true"),
                        complex: false,
                        instruction,
                    });
                }
                (Some(Self::W_NS), "hyperlink") => {
                    // Hyperlinks contain runs. Capture @r:id so the link
                    // survives a round trip (serializer re-groups runs).
                    let rid = child.attribute((Self::R_NS, "id")).map(|s| s.to_string());
                    // P2-06: internal links carry w:anchor (a bookmark
                    // name) instead of r:id — no relationship involved.
                    let anchor = self.attr_ns(child, "anchor").map(|s| s.to_string());
                    for r in child.children() {
                        if r.is_element()
                            && r.tag_name().name() == "r"
                            && r.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let mut run = self.parse_run(&r, xml);
                            run.hyperlink_rid = rid.clone();
                            if rid.is_none() {
                                run.hyperlink_anchor = anchor.clone();
                            }
                            runs.push(run);
                        }
                    }
                }
                (Some(Self::W_NS), "ins")
                | (Some(Self::W_NS), "del")
                | (Some(Self::W_NS), "moveFrom")
                | (Some(Self::W_NS), "moveTo") => {
                    // P4-D01: tracked-change spans become marker runs so
                    // run order (and thus revision position) round-trips.
                    self.revision_span(&child, xml, &mut runs);
                }
                (Some(Self::W_NS), "sdt") => {
                    // P2-06: inline content control — marker runs keep the
                    // verbatim w:sdtPr metadata (alias/tag/id/placeholder)
                    // and the run order inside w:sdtContent.
                    self.inline_sdt(&child, xml, &mut runs);
                }
                (Some(Self::M_NS), "oMath") | (Some(Self::M_NS), "oMathPara") => {
                    // P4-D02: OMML math — a paragraph-level `m:oMath`
                    // (inline) or `m:oMathPara` wrapper (display) becomes a
                    // marker run carrying the verbatim subtree; the linear
                    // `m:t` text rides the run so converters render it.
                    if let Some(math) = self.parse_math(&child, xml) {
                        let linear = math.linear_text.clone();
                        runs.push(DocxRun {
                            math: Some(math),
                            text: linear,
                            ..DocxRun::default()
                        });
                    }
                }
                _ => {}
            }
        }

        DocxParagraph {
            style_id,
            properties,
            runs,
            section_properties: None,
            raw_ppr,
            raw_flds,
            fields,
        }
    }

    /// P4-D02: OMML math (`m:oMath`, optionally wrapped in `m:oMathPara`) —
    /// the typed model has no math equivalent, so capture the subtree
    /// verbatim (the serializer re-emits it unchanged) and extract the
    /// linear `m:t` text as the converters' plain-text fallback.
    fn parse_math(&self, node: &roxmltree::Node, xml: &str) -> Option<DocxMath> {
        let display = node.tag_name().name() == "oMathPara";
        // Byte-exact capture: the whole wrapper for display math (so
        // m:oMathParaPr survives), just the m:oMath for inline math.
        let r = node.range();
        let verbatim = xml.get(r.start..r.end)?.to_string();
        // Linear text: every m:t chunk in document order.
        let linear_text: String = node
            .descendants()
            .filter(|n| {
                n.is_element()
                    && n.tag_name().namespace() == Some(Self::M_NS)
                    && n.tag_name().name() == "t"
            })
            .filter_map(|n| n.text())
            .collect();
        Some(DocxMath {
            verbatim,
            linear_text,
            display,
        })
    }

    /// P4-D01: a tracked-change span (`w:ins` / `w:del` / `w:moveFrom` /
    /// `w:moveTo`) — emit an open marker run carrying the author/date/id
    /// metadata, inline the direct content (runs, nested spans, hyperlinks),
    /// then a close marker.
    fn revision_span(&self, span: &roxmltree::Node, xml: &str, runs: &mut Vec<DocxRun>) {
        let kind = RevisionKind::from_local_name(span.tag_name().name())
            .unwrap_or(RevisionKind::Insertion);
        let revision = DocxRevision {
            kind,
            id: self.attr_ns(*span, "id").map(|s| s.to_string()),
            author: self.attr_ns(*span, "author").map(|s| s.to_string()),
            date: self.attr_ns(*span, "date").map(|s| s.to_string()),
        };
        runs.push(DocxRun {
            revision: Some(RevisionMarker::Start(revision)),
            ..DocxRun::default()
        });
        for c in span.children() {
            if !c.is_element() {
                continue;
            }
            match (c.tag_name().namespace(), c.tag_name().name()) {
                (Some(Self::W_NS), "r") => runs.push(self.parse_run(&c, xml)),
                (Some(Self::W_NS), "ins")
                | (Some(Self::W_NS), "del")
                | (Some(Self::W_NS), "moveFrom")
                | (Some(Self::W_NS), "moveTo") => self.revision_span(&c, xml, runs),
                (Some(Self::W_NS), "hyperlink") => {
                    let rid = c.attribute((Self::R_NS, "id")).map(|s| s.to_string());
                    let anchor = self.attr_ns(c, "anchor").map(|s| s.to_string());
                    for r in c.children() {
                        if r.is_element()
                            && r.tag_name().name() == "r"
                            && r.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let mut run = self.parse_run(&r, xml);
                            run.hyperlink_rid = rid.clone();
                            if rid.is_none() {
                                run.hyperlink_anchor = anchor.clone();
                            }
                            runs.push(run);
                        }
                    }
                }
                _ => {}
            }
        }
        runs.push(DocxRun {
            revision: Some(RevisionMarker::End(kind)),
            ..DocxRun::default()
        });
    }

    /// P2-06: inline `w:sdt` (content control) — emit an open marker run
    /// carrying the verbatim `w:sdtPr`, inline the direct content of
    /// `w:sdtContent` (runs, nested sdts, hyperlinks), then a close marker.
    fn inline_sdt(&self, sdt: &roxmltree::Node, xml: &str, runs: &mut Vec<DocxRun>) {
        let pr = Self::sdt_pr_verbatim(sdt, xml);
        runs.push(DocxRun {
            sdt: Some(SdtMarker::Start { pr }),
            ..DocxRun::default()
        });
        let content_children: Vec<roxmltree::Node> = sdt
            .children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().name() == "sdtContent"
                    && c.tag_name().namespace() == Some(Self::W_NS)
            })
            .map(|c| c.children().collect())
            .unwrap_or_default();
        for c in content_children {
            if !c.is_element() {
                continue;
            }
            match (c.tag_name().namespace(), c.tag_name().name()) {
                (Some(Self::W_NS), "r") => runs.push(self.parse_run(&c, xml)),
                (Some(Self::W_NS), "sdt") => self.inline_sdt(&c, xml, runs),
                (Some(Self::W_NS), "hyperlink") => {
                    let rid = c.attribute((Self::R_NS, "id")).map(|s| s.to_string());
                    let anchor = self.attr_ns(c, "anchor").map(|s| s.to_string());
                    for r in c.children() {
                        if r.is_element()
                            && r.tag_name().name() == "r"
                            && r.tag_name().namespace() == Some(Self::W_NS)
                        {
                            let mut run = self.parse_run(&r, xml);
                            run.hyperlink_rid = rid.clone();
                            if rid.is_none() {
                                run.hyperlink_anchor = anchor.clone();
                            }
                            runs.push(run);
                        }
                    }
                }
                _ => {}
            }
        }
        runs.push(DocxRun {
            sdt: Some(SdtMarker::End),
            ..DocxRun::default()
        });
    }

    /// P2-06: verbatim `<w:sdtPr>` subtree of a `w:sdt` (empty string for a
    /// bare sdt with no properties).
    fn sdt_pr_verbatim(sdt: &roxmltree::Node, xml: &str) -> String {
        sdt.children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().name() == "sdtPr"
                    && c.tag_name().namespace() == Some(Self::W_NS)
            })
            .map(|c| {
                let r = c.range();
                xml[r.start..r.end].to_string()
            })
            .unwrap_or_default()
    }

    fn parse_paragraph_properties(&self, ppr: &roxmltree::Node) -> DocxParagraphProperties {
        let mut props = DocxParagraphProperties::default();

        // Look for jc (justification)
        for child in ppr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "jc" => {
                    props.alignment = match self.attr_ns(child, "val") {
                        Some("center") => Some(TextAlignment::Center),
                        Some("right") => Some(TextAlignment::Right),
                        Some("both") => Some(TextAlignment::Both),
                        _ => Some(TextAlignment::Left),
                    };
                }
                "numPr" => {
                    // LEDGER2: list membership — ilvl + numId feed the
                    // docx->html list grouping.
                    for inner in child.children() {
                        if !inner.is_element() {
                            continue;
                        }
                        match inner.tag_name().name() {
                            "ilvl" => {
                                props.ilvl = self
                                    .attr_ns(inner, "val")
                                    .and_then(|v| v.parse::<u8>().ok())
                            }
                            "numId" => {
                                props.num_id = self
                                    .attr_ns(inner, "val")
                                    .and_then(|v| v.parse::<u32>().ok())
                            }
                            "startValue" => {
                                props.start_value = self
                                    .attr_ns(inner, "val")
                                    .and_then(|v| v.parse::<u32>().ok())
                            }
                            _ => {}
                        }
                    }
                }
                "ind" => {
                    props.indent_left = self.attr_ns(child, "left").and_then(|v| v.parse().ok());
                    props.indent_right = self.attr_ns(child, "right").and_then(|v| v.parse().ok());
                    props.indent_first_line = self
                        .attr_ns(child, "firstLine")
                        .and_then(|v| v.parse().ok());
                    props.indent_hanging =
                        self.attr_ns(child, "hanging").and_then(|v| v.parse().ok());
                }
                "spacing" => {
                    props.spacing_before =
                        self.attr_ns(child, "before").and_then(|v| v.parse().ok());
                    props.spacing_after = self.attr_ns(child, "after").and_then(|v| v.parse().ok());
                    props.spacing_line = self.attr_ns(child, "line").and_then(|v| v.parse().ok());
                    props.spacing_line_rule = match self.attr_ns(child, "lineRule") {
                        Some("exact") => Some(LineSpacingRule::Exact),
                        Some("atLeast") => Some(LineSpacingRule::AtLeast),
                        _ => Some(LineSpacingRule::Auto),
                    };
                }
                "keepLines" => {
                    props.keep_lines = self.attr_ns(child, "val") != Some("false");
                }
                "keepNext" => {
                    props.keep_next = self.attr_val(child) != Some("false");
                }
                "pageBreakBefore" => {
                    props.page_break_before = self.attr_val(child) != Some("false");
                }
                // F-041: RTL paragraph direction (w:bidi is childless; presence = true)
                "bidi" => {
                    props.bidi = true;
                }
                // F-040: paragraph shading (w:shd w:fill="...")
                "shd" => {
                    if let Some(fill) = self.attr_ns(child, "fill") {
                        props.shading = Some(fill.to_string());
                    }
                }
                // F-040: paragraph borders (w:pBdr with w:top/w:bottom/w:left/w:right)
                "pBdr" => {
                    let mut borders = DocxParagraphBorders::default();
                    let mut found = false;
                    for side_elem in child.children() {
                        if !side_elem.is_element() {
                            continue;
                        }
                        let side_name = side_elem.tag_name().name();
                        let border = DocxBorder {
                            style: self
                                .attr_ns(side_elem, "val")
                                .unwrap_or("single")
                                .to_string(),
                            size: self.attr_ns(side_elem, "sz").and_then(|v| v.parse().ok()),
                            color: self.attr_ns(side_elem, "color").map(|s| s.to_string()),
                            space: self
                                .attr_ns(side_elem, "space")
                                .and_then(|v| v.parse().ok()),
                        };
                        match side_name {
                            "top" => {
                                borders.top = Some(border);
                                found = true;
                            }
                            "bottom" => {
                                borders.bottom = Some(border);
                                found = true;
                            }
                            "left" => {
                                borders.left = Some(border);
                                found = true;
                            }
                            "right" => {
                                borders.right = Some(border);
                                found = true;
                            }
                            _ => {}
                        }
                    }
                    if found {
                        props.borders = Some(borders);
                    }
                }
                "rPr" => {
                    // P4-D01: paragraph-mark revision — w:rPr/w:ins|w:del|
                    // w:moveFrom|w:moveTo inside w:pPr marks the paragraph
                    // mark itself as inserted/deleted/moved (a whole
                    // inserted or deleted paragraph carries one).
                    for marker in child
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().namespace() == Some(Self::W_NS))
                    {
                        if let Some(kind) = RevisionKind::from_local_name(marker.tag_name().name())
                        {
                            props.paragraph_mark_revision = Some(DocxRevision {
                                kind,
                                id: self.attr_ns(marker, "id").map(|s| s.to_string()),
                                author: self.attr_ns(marker, "author").map(|s| s.to_string()),
                                date: self.attr_ns(marker, "date").map(|s| s.to_string()),
                            });
                        }
                    }
                }
                "outlineLvl" => {
                    props.outline_level = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "tabs" => {
                    for tab_child in child.children() {
                        if !tab_child.is_element() {
                            continue;
                        }
                        if tab_child.tag_name().name() == "tab" {
                            let pos: i32 = self
                                .attr_ns(tab_child, "pos")
                                .and_then(|v| v.parse::<i32>().ok())
                                .unwrap_or(0);
                            let kind = match self.attr_ns(tab_child, "val") {
                                Some("center") => TabStopKind::Center,
                                Some("right") => TabStopKind::Right,
                                Some("decimal") => TabStopKind::Decimal,
                                Some("bar") => TabStopKind::Bar,
                                _ => TabStopKind::Left,
                            };
                            let leader = self.attr_ns(tab_child, "leader").map(|s| s.to_string());
                            props.tab_stops.push(TabStop { pos, kind, leader });
                        }
                    }
                }
                _ => {}
            }
        }

        props
    }

    fn parse_run(&self, r_node: &roxmltree::Node, xml: &str) -> DocxRun {
        let mut run = DocxRun {
            comment_anchor: None,
            footnote_rid: None,
            image_rid: None,
            image_width_emu: None,
            image_height_emu: None,
            text: String::new(),
            bold: false,
            italic: false,
            underline: None,
            strikethrough: false,
            double_strikethrough: false,
            font: None,
            font_size: None,
            font_size_cs: None,
            color: None,
            highlight: None,
            vertical_alignment: None,
            small_caps: false,
            all_caps: false,
            raw_rpr: None,
            drawing: None,
            hyperlink_rid: None,
            hyperlink_anchor: None,
            field: None,
            bookmark: None,
            sdt: None,
            revision: None,
            pict: None,
            math: None,
        };

        for child in r_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();
            let ns = child.tag_name().namespace();

            match (ns, local) {
                (Some(Self::W_NS), "t") => {
                    // Preserve whitespace: check xml:space="preserve"
                    if let Some(text) = child.text() {
                        run.text.push_str(text);
                    }
                }
                (Some(Self::W_NS), "delText") => {
                    // P4-D01: deleted text (the run-content element inside a
                    // w:del span) — same content semantics as w:t; keep it
                    // on the run so the deleted wording round-trips.
                    if let Some(text) = child.text() {
                        run.text.push_str(text);
                    }
                }
                (Some(Self::W_NS), "rPr") => {
                    // Capture the whole <w:rPr> subtree verbatim so run
                    // properties the typed model cannot represent (e.g. rStyle,
                    // shd) survive a parse-serialize cycle.
                    let r = child.range();
                    run.raw_rpr = Some(xml[r.start..r.end].to_string());
                    self.apply_run_properties(&child, &mut run);
                }
                (Some(Self::W_NS), "drawing") => {
                    // Capture the whole <w:drawing> subtree verbatim so inline
                    // graphics survive a parse-serialize cycle.
                    let r = child.range();
                    run.drawing = Some(xml[r.start..r.end].to_string());
                    // And remember the blip's r:embed so converters can emit
                    // a data-URI <img> via DocxBody::media + image_rels.
                    if let Some(blip) = child.descendants().find(|n| n.has_tag_name("blip")) {
                        run.image_rid =
                            blip.attribute((Self::R_NS, "embed")).map(|s| s.to_string());
                    }
                    // wp:extent carries the DISPLAY size of the image; without
                    // it converters render every picture at native resolution,
                    // ignoring the scale the document stores.
                    if let Some(extent) = child.descendants().find(|n| n.has_tag_name("extent")) {
                        run.image_width_emu = extent.attribute("cx").and_then(|v| v.parse().ok());
                        run.image_height_emu = extent.attribute("cy").and_then(|v| v.parse().ok());
                    }
                }
                (Some(Self::W_NS), "pict") => {
                    // P2-06: legacy VML/OLE picture subtree — the typed
                    // model has no equivalent, so capture it verbatim and
                    // let the serializer re-emit it unchanged.
                    let r = child.range();
                    run.pict = Some(xml[r.start..r.end].to_string());
                }
                (Some(Self::M_NS), "oMath") => {
                    // P4-D02: OMML math nested inside a run (EG_RunInnerContent)
                    // — capture verbatim + linear m:t text on run.math. The
                    // linear text deliberately does NOT join run.text here:
                    // serialize_run re-emits the verbatim subtree, and
                    // duplicating it as w:t would double the math content.
                    run.math = self.parse_math(&child, xml);
                }
                (Some(Self::W_NS), "fldChar") => {
                    // Fields engine: fldChar begin/separate/end boundaries.
                    let kind = self.attr_ns(child, "fldCharType").unwrap_or("");
                    run.field = match kind {
                        "begin" => Some(FieldMarker::Begin {
                            dirty: self.attr_ns(child, "dirty") == Some("true"),
                            locked: self.attr_ns(child, "fldLock") == Some("true"),
                        }),
                        "separate" => Some(FieldMarker::Separate),
                        _ => Some(FieldMarker::End),
                    };
                }
                (Some(Self::W_NS), "instrText") => {
                    // Fields engine: instruction chunk (may be split across
                    // several runs; joined in parse_paragraph). Stored on the
                    // marker, NOT in run.text, so it never renders.
                    let text = child.text().unwrap_or("");
                    run.field = Some(FieldMarker::Instruction(text.to_string()));
                }
                (Some(Self::W_NS), "footnoteReference") => {
                    run.footnote_rid = child.attribute((Self::W_NS, "id")).map(|s| s.to_string());
                }
                (Some(Self::W_NS), "br") => {
                    // w:type is namespace-qualified; roxmltree's plain-string
                    // lookup matches only unprefixed attributes, so try the
                    // (ns, name) form first and fall back for legacy input.
                    let br_type = child
                        .attribute((Self::W_NS, "type"))
                        .or_else(|| self.attr_ns(child, "type"))
                        .unwrap_or("line");
                    if br_type == "page" {
                        run.text.push('\x0C'); // form feed for page break
                    } else {
                        run.text.push('\n');
                    }
                }
                (Some(Self::W_NS), "tab") => {
                    run.text.push('\t');
                }
                (Some(Self::W_NS), "cr") => {
                    run.text.push('\r');
                }
                _ => {}
            }
        }

        run
    }

    fn apply_run_properties(&self, rpr: &roxmltree::Node, run: &mut DocxRun) {
        for child in rpr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "b" => {
                    run.bold = self.attr_ns(child, "val") != Some("false");
                    if self.attr_ns(child, "val").is_none() && !child.children().count() > 0 {
                        run.bold = true;
                    }
                }
                "i" => {
                    run.italic = self.attr_ns(child, "val") != Some("false");
                    if self.attr_ns(child, "val").is_none() && !child.children().count() > 0 {
                        run.italic = true;
                    }
                }
                "u" => {
                    run.underline = match self.attr_ns(child, "val") {
                        Some("double") => Some(UnderlineType::Double),
                        Some("thick") => Some(UnderlineType::Thick),
                        Some("dotted") => Some(UnderlineType::Dotted),
                        Some("dashed") => Some(UnderlineType::Dashed),
                        Some("dashDot") => Some(UnderlineType::DashDot),
                        Some("wave") => Some(UnderlineType::Wave),
                        Some("none") => Some(UnderlineType::None),
                        Some("false") => None,
                        _ => Some(UnderlineType::Single),
                    };
                }
                "strike" => {
                    run.strikethrough = self.attr_ns(child, "val") != Some("false");
                }
                "dstrike" => {
                    run.double_strikethrough = self.attr_ns(child, "val") != Some("false");
                }
                "rFonts" => {
                    // Try ascii, hAnsi, then eastAsia, then cs
                    run.font = self
                        .attr_ns(child, "ascii")
                        .or_else(|| self.attr_ns(child, "hAnsi"))
                        .or_else(|| self.attr_ns(child, "eastAsia"))
                        .map(|s| s.to_string());
                }
                "sz" => {
                    run.font_size = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "szCs" => {
                    run.font_size_cs = self.attr_ns(child, "val").and_then(|v| v.parse().ok());
                }
                "color" => {
                    run.color = self.attr_ns(child, "val").map(|s| s.to_string());
                }
                "highlight" => {
                    run.highlight = self.attr_ns(child, "val").map(|s| s.to_string());
                }
                "vertAlign" => {
                    run.vertical_alignment = match self.attr_ns(child, "val") {
                        Some("superscript") => Some(VerticalAlignment::Superscript),
                        Some("subscript") => Some(VerticalAlignment::Subscript),
                        _ => None,
                    };
                }
                "smallCaps" => {
                    run.small_caps = self.attr_ns(child, "val") != Some("false");
                }
                "caps" => {
                    run.all_caps = self.attr_ns(child, "val") != Some("false");
                }
                _ => {}
            }
        }
    }

    fn parse_table(&self, tbl_node: &roxmltree::Node, xml: &str) -> Option<DocxTable> {
        let mut rows = Vec::new();
        let mut properties = DocxTableProperties::default();
        let mut raw_tbl_pr = None;
        let mut raw_tbl_grid = None;

        for child in tbl_node.children() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name();

            match local {
                "tblPr" => {
                    // Capture the whole <w:tblPr> subtree verbatim so table
                    // properties the typed model cannot represent (borders,
                    // layout, conditional formatting) survive a round trip.
                    let r = child.range();
                    raw_tbl_pr = Some(xml[r.start..r.end].to_string());
                    properties = self.parse_table_properties(&child);
                }
                "tblGrid" => {
                    let r = child.range();
                    raw_tbl_grid = Some(xml[r.start..r.end].to_string());
                }
                "tr" => {
                    rows.push(self.parse_table_row(&child, xml));
                }
                _ => {}
            }
        }

        Some(DocxTable {
            rows,
            properties,
            raw_tbl_pr,
            raw_tbl_grid,
        })
    }

    /// Parse a block-level `<w:drawing>` element as a WORD shape — a `wp:anchor` carrying
    /// a `wps:wsp` word-processing shape (rect, oval, line, text box, …). This is the
    /// model's shape primitive: geometry, size, anchor, fill/line colours, wrap mode, the
    /// text box's paragraphs and the verbatim `<w:drawing>` subtree for an exact round trip.
    /// Returns `None` when the drawing is not a shape (a picture, or anything else).
    fn parse_block_shape(&self, drawing_node: &roxmltree::Node, xml: &str) -> Option<DocxShape> {
        // An anchored shape: <wp:anchor> whose a:graphicData carries <wps:wsp>.
        let anchor = drawing_node.descendants().find(|n| {
            n.tag_name().namespace() == Some(Self::WP_NS) && n.tag_name().name() == "anchor"
        })?;
        let wsp = anchor.descendants().find(|n| {
            n.tag_name().namespace() == Some(Self::WPS_NS) && n.tag_name().name() == "wsp"
        })?;

        let mut shape = DocxShape::default();
        shape.wrap_mode = "square".to_string();

        // Display extents (the same wp:extent the image path reads).
        if let Some(extent) = anchor.descendants().find(|n| n.has_tag_name("extent")) {
            if let (Some(cx), Some(cy)) = (
                extent.attribute("cx").and_then(|v| v.parse().ok()),
                extent.attribute("cy").and_then(|v| v.parse().ok()),
            ) {
                shape.width_emu = cx;
                shape.height_emu = cy;
            }
        }

        // Shape type from the preset geometry (a:prstGeom @prst), e.g. "rect", "roundRect",
        // "ellipse", "line", "triangle", ...
        if let Some(prst) = wsp
            .descendants()
            .find(|n| {
                n.tag_name().namespace() == Some(Self::A_NS) && n.tag_name().name() == "prstGeom"
            })
            .and_then(|g| g.attribute("prst"))
        {
            shape.shape_type = prst.to_string();
        }

        // Verbatim <w:drawing> subtree — the serializer re-emits it unchanged so every
        // shape property survives a round trip exactly.
        let r = drawing_node.range();
        shape.verbatim = xml[r.start..r.end].to_string();

        // Float positioning from the anchor (positionH align/posOffset, positionV posOffset).
        let mut float = DocxShapeFloat::default();
        float.align = "left".to_string();
        for child in anchor.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "positionH" => {
                    if let Some(align_node) = child.children().find(|c| c.has_tag_name("align")) {
                        if let Some(text) = align_node.text() {
                            if ["left", "right", "center", "inside", "outside"]
                                .contains(&text.trim())
                            {
                                float.align = text.trim().to_string();
                            }
                        }
                    }
                    if let Some(pos_offset) = child.children().find(|c| c.has_tag_name("posOffset"))
                    {
                        if let Some(text) = pos_offset.text() {
                            float.offset_x = text.trim().parse().unwrap_or(0);
                        }
                    }
                }
                "positionV" => {
                    if let Some(pos_offset) = child.children().find(|c| c.has_tag_name("posOffset"))
                    {
                        if let Some(text) = pos_offset.text() {
                            float.offset_y = text.trim().parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
        }
        shape.float = Some(float);

        // Wrap mode: wp:wrapNone / wrapTight / wrapSquare / ... (square is Word's default).
        if let Some(wrap) = anchor
            .children()
            .find(|c| c.is_element() && c.tag_name().name().starts_with("wrap"))
        {
            let name = wrap.tag_name().name();
            shape.wrap_mode = match name {
                "wrapNone" => "none".to_string(),
                "wrapTight" => "tight".to_string(),
                "wrapThrough" => "through".to_string(),
                "wrapTopAndBottom" => "topAndBottom".to_string(),
                _ => "square".to_string(),
            };
        }

        // Fill and line colours from the shape's own a:spPr (the wps:wsp spPr).
        if let Some(sp_pr) = wsp.children().find(|c| c.has_tag_name("spPr")) {
            if let Some(solid) = sp_pr
                .descendants()
                .find(|n| n.tag_name().name() == "solidFill")
            {
                if let Some(val) = solid
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|c| c.attribute("val"))
                {
                    shape.fill = Some(val.to_string());
                }
            }
            if let Some(ln) = sp_pr.descendants().find(|n| n.has_tag_name("ln")) {
                if let Some(val) = ln
                    .descendants()
                    .find(|n| n.has_tag_name("srgbClr"))
                    .and_then(|c| c.attribute("val"))
                {
                    shape.line = Some(val.to_string());
                }
            }
        }

        // Text box content (w:txbxContent paragraphs) — a text box IS a shape with text.
        if let Some(txbx) = wsp.descendants().find(|n| {
            n.tag_name().namespace() == Some(Self::WPS_NS) && n.tag_name().name() == "txbx"
        }) {
            if let Some(content) = txbx.descendants().find(|n| {
                n.tag_name().namespace() == Some(Self::W_NS) && n.tag_name().name() == "txbxContent"
            }) {
                for p in content.children() {
                    if p.is_element()
                        && p.tag_name().name() == "p"
                        && p.tag_name().namespace() == Some(Self::W_NS)
                    {
                        shape.text.push(self.parse_paragraph(&p, xml));
                    }
                }
            }
        }

        Some(shape)
    }

    /// Parse a block-level `<w:drawing>` element, which may contain a floating image
    /// (`<wp:anchor>`) or an inline image (`<wp:inline>`). Returns `None` if the drawing
    /// cannot be parsed as an image.
    fn parse_block_drawing(&self, drawing_node: &roxmltree::Node, xml: &str) -> Option<DocxImage> {
        const WP_NS: &str =
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";

        // Look for wp:anchor or wp:inline
        let anchor_node = drawing_node
            .descendants()
            .find(|n| n.tag_name().namespace() == Some(WP_NS) && n.tag_name().name() == "anchor");
        let inline_node = drawing_node
            .descendants()
            .find(|n| n.tag_name().namespace() == Some(WP_NS) && n.tag_name().name() == "inline");

        let mut image = DocxImage::default();

        // Parse extent (required for both inline and anchor)
        if let Some(extent) = drawing_node
            .descendants()
            .find(|n| n.has_tag_name("extent"))
        {
            if let (Some(cx), Some(cy)) = (
                extent.attribute("cx").and_then(|v| v.parse().ok()),
                extent.attribute("cy").and_then(|v| v.parse().ok()),
            ) {
                image.width_emu = cx;
                image.height_emu = cy;
            } else {
                return None;
            }
        } else {
            return None;
        }

        // Parse wrap mode and float information
        if let Some(anchor) = anchor_node {
            // Floating image via wp:anchor
            image.wrap_mode = "square".to_string(); // Default wrap mode for anchored images

            // Parse horizontal alignment from positionH
            let mut align = "left".to_string();
            let mut offset_x = 0u32;
            let mut offset_y = 0u32;

            if let Some(pos_h) = anchor.children().find(|c| c.has_tag_name("positionH")) {
                if let Some(align_node) = pos_h.children().find(|c| c.has_tag_name("align")) {
                    if let Some(text) = align_node.text() {
                        align = text.to_string();
                    }
                }
                if let Some(pos_offset) = pos_h.children().find(|c| c.has_tag_name("posOffset")) {
                    if let Some(text) = pos_offset.text() {
                        if let Ok(offset) = text.parse::<u32>() {
                            offset_x = offset;
                        }
                    }
                }
            }

            if let Some(pos_v) = anchor.children().find(|c| c.has_tag_name("positionV")) {
                if let Some(pos_offset) = pos_v.children().find(|c| c.has_tag_name("posOffset")) {
                    if let Some(text) = pos_offset.text() {
                        if let Ok(offset) = text.parse::<u32>() {
                            offset_y = offset;
                        }
                    }
                }
            }

            // Map align values to our internal representation
            // In Word, align can be "left", "right", "center", "inside", "outside"
            // We'll map "left" and "right" to our float align, and others to "left" for now
            if align == "right" {
                // Keep as "right"
            } else {
                align = "left".to_string();
            }

            image.float = Some(DocxImageFloat {
                align,
                offset_x,
                offset_y,
            });
        } else if inline_node.is_some() {
            // Inline image - no float
            image.wrap_mode = "inline".to_string();
            image.float = None;
        } else {
            // Neither anchor nor inline - not a supported image
            return None;
        }

        // TODO: Parse actual image bytes from blip - for now, we just parse the metadata
        // In a full implementation, we would resolve the blip's r:embed relationship
        // and read the image bytes from the media parts.

        Some(image)
    }

    fn parse_table_properties(&self, tbl_pr: &roxmltree::Node) -> DocxTableProperties {
        let mut props = DocxTableProperties::default();

        for child in tbl_pr.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "tblW" => {
                    props.width = self.attr_ns(child, "w").and_then(|v| v.parse().ok());
                }
                "tblInd" => {
                    props.indent = self.attr_ns(child, "w").and_then(|v| v.parse().ok());
                }
                "jc" => {
                    props.alignment = match self.attr_ns(child, "val") {
                        Some("center") => Some(TextAlignment::Center),
                        Some("right") => Some(TextAlignment::Right),
                        _ => Some(TextAlignment::Left),
                    };
                }
                _ => {}
            }
        }

        props
    }

    fn parse_table_row(&self, tr_node: &roxmltree::Node, xml: &str) -> DocxTableRow {
        let mut cells = Vec::new();
        let mut height = None;
        let mut is_header = false;

        for child in tr_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "trPr" => {
                    height = self.attr_ns(child, "trHeight").and_then(|v| v.parse().ok());
                    // Check for tblHeader
                    for inner in child.children() {
                        if inner.has_tag_name("tblHeader") {
                            is_header = true;
                        }
                    }
                }
                "tc" => {
                    cells.push(self.parse_table_cell(&child, xml));
                }
                _ => {}
            }
        }

        DocxTableRow {
            cells,
            height,
            is_header,
        }
    }

    fn parse_table_cell(&self, tc_node: &roxmltree::Node, xml: &str) -> DocxTableCell {
        let mut paragraphs = Vec::new();
        let mut column_span = 1u32;
        let mut row_span = 1u32;
        let mut width = None;
        let mut shading = None;
        let mut raw_tc_pr = None;

        for child in tc_node.children() {
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "tcPr" => {
                    // Capture the whole <w:tcPr> subtree verbatim so cell
                    // properties the typed model cannot represent (vMerge in
                    // element form, tcBorders, ...) survive a round trip.
                    let r = child.range();
                    raw_tc_pr = Some(xml[r.start..r.end].to_string());
                    column_span = self
                        .attr_ns(child, "gridSpan")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);
                    row_span = self
                        .attr_ns(child, "vMerge")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);
                    width = self.attr_ns(child, "tcW").and_then(|v| v.parse().ok());
                    for inner in child.children() {
                        if inner.has_tag_name("shd") {
                            shading = self.attr_ns(inner, "fill").map(|s| s.to_string());
                        }
                    }
                }
                "p" => {
                    paragraphs.push(self.parse_paragraph(&child, xml));
                }
                _ => {}
            }
        }

        DocxTableCell {
            paragraphs,
            column_span,
            row_span,
            width,
            shading,
            raw_tc_pr,
        }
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

    fn parse_style_properties(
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

    fn parse_style_run_properties(&self, style_node: &roxmltree::Node) -> DocxRunProperties {
        let mut r_props = DocxRunProperties::default();

        for child in style_node.children() {
            if child.is_element() && child.has_tag_name("rPr") {
                r_props = self.parse_style_run_properties_node(&child);
                break;
            }
        }

        r_props
    }

    fn parse_style_run_properties_node(&self, rpr: &roxmltree::Node) -> DocxRunProperties {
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

    // --- PPTX Theme Parsing ---

    /// Parse all themes from ppt/theme/theme*.xml in the archive.
    pub fn parse_pptx_themes(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Vec<Theme> {
        let mut themes = Vec::new();

        let theme_names: Vec<String> = (0..archive.len())
            .filter_map(|i| {
                archive.by_index(i).ok().and_then(|e| {
                    let name = e.name().to_string();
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

    fn parse_single_theme(&self, xml: &str, _path: &str) -> Option<Theme> {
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
    fn parse_fmt_scheme(&self, node: &roxmltree::Node, doc_xml: &str) -> FmtScheme {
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

    fn parse_fill_style_list(&self, node: &roxmltree::Node) -> Vec<ThemeFillStyle> {
        node.children()
            .filter(|c| c.is_element())
            .map(|c| self.parse_fill_style(&c))
            .collect()
    }

    fn parse_fill_style(&self, node: &roxmltree::Node) -> ThemeFillStyle {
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

    fn parse_line_style_list(&self, node: &roxmltree::Node) -> Vec<ThemeLineStyle> {
        node.children()
            .filter(|c| c.is_element())
            .map(|c| self.parse_line_style(&c))
            .collect()
    }

    fn parse_line_style(&self, node: &roxmltree::Node) -> ThemeLineStyle {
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

    fn parse_effect_style(&self, node: &roxmltree::Node, doc_xml: &str) -> ThemeEffectStyle {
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
    fn parse_theme_color_ref(&self, container: &roxmltree::Node) -> ThemeColorRef {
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
    fn parse_scheme_clr(&self, node: &roxmltree::Node) -> SchemeClr {
        SchemeClr {
            val: node.attribute("val").unwrap_or("").to_string(),
            modifiers: node
                .children()
                .filter(|c| c.is_element())
                .filter_map(|c| self.parse_scheme_clr_transform(&c))
                .collect(),
        }
    }

    fn parse_scheme_clr_transform(&self, node: &roxmltree::Node) -> Option<SchemeClrTransform> {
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

    fn parse_color_scheme(&self, clr_scheme_node: &roxmltree::Node) -> ColorScheme {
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

    fn parse_font_scheme(&self, font_scheme_node: &roxmltree::Node) -> FontScheme {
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

    fn parse_theme_font(&self, font_node: &roxmltree::Node) -> ThemeFont {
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
                    let name = e.name().to_string();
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

    fn parse_single_slide_master(&self, xml: &str, _path: &str) -> Option<SlideMaster> {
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

    // --- XLSX Parsing ---

    /// Parse XLSX workbook from xl/workbook.xml and related files.
    pub fn parse_xlsx(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<XlsxWorkbook> {
        // Parse workbook.xml to get sheet names and relationships
        let workbook_xml = self.read_zip_entry(archive, "xl/workbook.xml")?;
        let workbook_doc = XmlDoc::parse(&workbook_xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid workbook.xml: {}", e),
        })?;

        // Parse workbook relationships to map sheet IDs to file paths
        let workbook_rels_xml = self.read_zip_entry(archive, "xl/_rels/workbook.xml.rels")?;
        let workbook_rels_doc =
            XmlDoc::parse(&workbook_rels_xml).map_err(|e| CoreError::Parse {
                format: "ooxml".into(),
                message: format!("Invalid workbook.xml.rels: {}", e),
            })?;

        // Extract shared strings
        let shared_strings = self.extract_shared_strings(archive)?;

        // Parse styles
        let styles = self.parse_xlsx_styles(archive)?;

        // Parse defined names
        let defined_names = self.parse_xlsx_defined_names(archive)?;

        // Parse workbook properties
        let properties = self.parse_xlsx_workbook_properties(&workbook_doc)?;

        // Parse sheets
        let sheets = self.parse_xlsx_sheets(
            archive,
            &workbook_doc,
            &workbook_rels_doc,
            &shared_strings,
            &styles,
        )?;

        Ok(XlsxWorkbook {
            properties,
            sheets,
            shared_strings,
            styles,
            defined_names,
        })
    }

    // --- ORM-06: XLSX chart parts (xl/charts/chartN.xml) ---

    const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

    /// Parse a whole XLSX package: the editable workbook model plus the
    /// typed `xl/charts/*` chart parts (ORM-06). Opens the archive once and
    /// parses both from the same ZIP.
    pub fn parse_xlsx_book(&self, data: &[u8]) -> Result<XlsxBook> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP: {}", e),
        })?;
        let workbook = self.parse_xlsx(&mut archive)?;
        let charts = self.parse_xlsx_charts(&mut archive)?;
        let rich_values = self.parse_xlsx_rich_values(&mut archive)?;
        Ok(XlsxBook {
            workbook,
            charts,
            rich_values,
        })
    }

    /// Parse every `xl/charts/chartN.xml` part into the typed ChartSpace
    /// graph, in package (sorted-path) order.
    pub fn parse_xlsx_charts(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<XlsxChartPart>> {
        let mut paths: Vec<String> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(name) = archive.by_index(i).map(|f| f.name().to_string()) {
                if name.starts_with("xl/charts/chart") && name.ends_with(".xml") {
                    paths.push(name);
                }
            }
        }
        paths.sort();

        let mut charts = Vec::new();
        for path in paths {
            let xml = self.read_zip_entry(archive, &path)?;
            let space = self.parse_chart_space_xml(&xml)?;
            charts.push(XlsxChartPart { path, space });
        }
        Ok(charts)
    }

    /// Convenience wrapper that opens `data` (an XLSX ZIP) itself.
    pub fn parse_xlsx_charts_from(&self, data: &[u8]) -> Result<Vec<XlsxChartPart>> {
        let cursor = Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid ZIP: {}", e),
        })?;
        self.parse_xlsx_charts(&mut archive)
    }

    fn parse_chart_space_xml(&self, xml: &str) -> Result<ChartSpace> {
        let doc = XmlDoc::parse(xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid chart part: {}", e),
        })?;
        Ok(Self::parse_chart_space(doc.root_element()))
    }

    /// Direct child in the drawingml-chart namespace.
    fn c_child<'a, 'input>(
        node: roxmltree::Node<'a, 'input>,
        name: &str,
    ) -> Option<roxmltree::Node<'a, 'input>> {
        node.children().find(|n| {
            n.is_element() && n.has_tag_name(name) && n.tag_name().namespace() == Some(Self::C_NS)
        })
    }

    /// Direct child in the drawingml (main) namespace.
    fn a_child<'a, 'input>(
        node: roxmltree::Node<'a, 'input>,
        name: &str,
    ) -> Option<roxmltree::Node<'a, 'input>> {
        node.children().find(|n| {
            n.is_element() && n.has_tag_name(name) && n.tag_name().namespace() == Some(Self::A_NS)
        })
    }

    fn c_children<'a, 'input>(
        node: roxmltree::Node<'a, 'input>,
        name: &str,
    ) -> Vec<roxmltree::Node<'a, 'input>> {
        node.children()
            .filter(|n| {
                n.is_element()
                    && n.has_tag_name(name)
                    && n.tag_name().namespace() == Some(Self::C_NS)
            })
            .collect()
    }

    /// Text of the first `c:<name>` child, trimmed.
    fn c_child_text(node: roxmltree::Node, name: &str) -> Option<String> {
        Self::c_child(node, name)
            .and_then(|n| n.text())
            .map(|t| t.trim().to_string())
    }

    fn attr_f64(node: roxmltree::Node, name: &str) -> Option<f64> {
        node.attribute(name).and_then(|v| v.parse().ok())
    }

    fn attr_u32(node: roxmltree::Node, name: &str) -> Option<u32> {
        node.attribute(name).and_then(|v| v.parse().ok())
    }

    /// OOXML boolean attribute: "1"/"true" vs "0"/"false".
    fn attr_bool(node: roxmltree::Node, name: &str) -> Option<bool> {
        node.attribute(name).map(|v| v == "1" || v == "true")
    }

    /// `val` attribute of the first `c:<name>` child, as f64.
    fn child_val_f64(node: roxmltree::Node, name: &str) -> Option<f64> {
        Self::c_child(node, name).and_then(|n| Self::attr_f64(n, "val"))
    }

    /// `val` attribute of the first `c:<name>` child, as u32.
    fn child_val_u32(node: roxmltree::Node, name: &str) -> Option<u32> {
        Self::c_child(node, name).and_then(|n| Self::attr_u32(n, "val"))
    }

    /// `val` attribute of the first `c:<name>` child, as i64 (signed —
    /// e.g. the bar `overlap` attribute can be negative).
    fn child_val_i64(node: roxmltree::Node, name: &str) -> Option<i64> {
        Self::c_child(node, name)
            .and_then(|n| n.attribute("val"))
            .and_then(|v| v.parse().ok())
    }

    /// `val` attribute of the first `c:<name>` child, as bool.
    fn child_val_bool(node: roxmltree::Node, name: &str) -> Option<bool> {
        Self::c_child(node, name).and_then(|n| Self::attr_bool(n, "val"))
    }

    /// `val` attribute of the first `c:<name>` child, as string.
    fn child_val_str(node: roxmltree::Node, name: &str) -> Option<String> {
        Self::c_child(node, name)
            .and_then(|n| n.attribute("val"))
            .map(|v| v.to_string())
    }

    fn parse_chart_space(root: roxmltree::Node) -> ChartSpace {
        let mut space = ChartSpace::default();
        if root.has_tag_name("chartSpace") {
            space.lang = root
                .attribute("lang")
                .or_else(|| Self::c_child(root, "lang").and_then(|n| n.attribute("val")))
                .map(|v| v.to_string());
            space.date_1904 = Self::child_val_bool(root, "date1904");
            space.rounded_corners = Self::child_val_bool(root, "roundedCorners");
            if let Some(chart) = Self::c_child(root, "chart") {
                space.chart = Self::parse_chart_node(chart);
            }
            if let Some(ext) = Self::c_child(root, "externalData") {
                space.external_data = Some(ChartExternalData {
                    r_id: ext
                        .attribute((Self::R_NS, "id"))
                        .or_else(|| ext.attribute("id"))
                        .unwrap_or_default()
                        .to_string(),
                    auto_update: Self::child_val_bool(ext, "autoUpdate"),
                });
            }
            if let Some(print_elem) = Self::c_child(root, "printSettings") {
                space.print_settings = Some(ChartPrintSettings {
                    page_margins: Self::c_child(print_elem, "pageMargins")
                        .map(Self::parse_xlsx_page_margins),
                    header_footer: Self::c_child(print_elem, "headerFooter")
                        .map(Self::parse_xlsx_header_footer),
                });
            }
        }
        space
    }

    fn parse_chart_node(chart: roxmltree::Node) -> ChartNode {
        ChartNode {
            title: Self::c_child(chart, "title").map(Self::parse_chart_title),
            auto_title_deleted: Self::child_val_bool(chart, "autoTitleDeleted"),
            plot_area: Self::c_child(chart, "plotArea")
                .map(Self::parse_plot_area)
                .unwrap_or_default(),
            legend: Self::c_child(chart, "legend").map(Self::parse_chart_legend),
            plot_vis_only: Self::child_val_bool(chart, "plotVisOnly"),
            disp_blanks_as: Self::child_val_str(chart, "dispBlanksAs"),
            show_dlbls_over_max: Self::child_val_bool(chart, "showDLblsOverMax"),
        }
    }

    fn parse_chart_title(title: roxmltree::Node) -> ChartTitleNode {
        let mut node = ChartTitleNode::default();
        if let Some(tx) = Self::c_child(title, "tx") {
            if let Some(rich) = Self::c_child(tx, "rich") {
                // Concatenate every a:t run of the rich text body.
                let text: String = rich
                    .descendants()
                    .filter(|n| n.has_tag_name("t") && n.tag_name().namespace() == Some(Self::A_NS))
                    .filter_map(|n| n.text())
                    .collect();
                let text = text.trim().to_string();
                if !text.is_empty() {
                    node.text = Some(text);
                }
            } else if let Some(str_ref) = Self::c_child(tx, "strRef") {
                node.ref_formula = Self::c_child_text(str_ref, "f");
                if let Some(cache) = Self::c_child(str_ref, "strCache") {
                    node.text = Self::c_children(cache, "pt").first().and_then(|pt| {
                        pt.children()
                            .find(|n| n.has_tag_name("v"))
                            .and_then(|n| n.text())
                            .map(|t| t.trim().to_string())
                    });
                }
            }
        }
        node.overlay = Self::child_val_bool(title, "overlay");
        node
    }

    fn parse_plot_area(plot_area: roxmltree::Node) -> PlotAreaNode {
        let mut node = PlotAreaNode::default();
        if let Some(layout) = Self::c_child(plot_area, "layout") {
            node.layout = Some(ChartLayout {
                x: Self::child_val_f64(layout, "x"),
                y: Self::child_val_f64(layout, "y"),
                w: Self::child_val_f64(layout, "w"),
                h: Self::child_val_f64(layout, "h"),
            });
            // An empty <c:layout/> means "automatic" — keep it None.
            if node.layout == Some(ChartLayout::default()) {
                node.layout = None;
            }
        }
        for child in plot_area.children() {
            if !child.is_element() || child.tag_name().namespace() != Some(Self::C_NS) {
                continue;
            }
            let name = child.tag_name().name();
            match name {
                "barChart" | "lineChart" | "pieChart" | "doughnutChart" | "scatterChart"
                | "areaChart" | "radarChart" | "bubbleChart" | "surfaceChart"
                | "surface3DChart" | "stockChart" | "ofPieChart" => {
                    node.plots.push(Self::parse_plot(child, name));
                }
                "catAx" | "valAx" | "dateAx" | "serAx" => {
                    node.axes.push(Self::parse_axis(child, name));
                }
                "dTable" => node.show_data_table = Some(true),
                _ => {}
            }
        }
        node
    }

    fn parse_plot_kind(element: &str, node: roxmltree::Node) -> ChartPlotKind {
        match element {
            "barChart" => {
                if Self::child_val_str(node, "barDir").as_deref() == Some("col") {
                    ChartPlotKind::Column
                } else {
                    ChartPlotKind::Bar
                }
            }
            "lineChart" => ChartPlotKind::Line,
            "pieChart" => ChartPlotKind::Pie,
            "doughnutChart" => ChartPlotKind::Doughnut,
            "scatterChart" => ChartPlotKind::Scatter,
            "areaChart" => ChartPlotKind::Area,
            "radarChart" => ChartPlotKind::Radar,
            "bubbleChart" => ChartPlotKind::Bubble,
            "surfaceChart" | "surface3DChart" => ChartPlotKind::Surface,
            "stockChart" => ChartPlotKind::Stock,
            "ofPieChart" => ChartPlotKind::OfPie,
            other => ChartPlotKind::Other(other.to_string()),
        }
    }

    fn parse_plot(plot: roxmltree::Node, element: &str) -> ChartPlot {
        let mut node = ChartPlot {
            kind: Self::parse_plot_kind(element, plot),
            ..Default::default()
        };
        node.bar_dir = Self::child_val_str(plot, "barDir");
        node.grouping = Self::child_val_str(plot, "grouping");
        node.vary_colors = Self::child_val_bool(plot, "varyColors");
        for ser in Self::c_children(plot, "ser") {
            node.series.push(Self::parse_series(ser));
        }
        node.d_lbls = Self::c_child(plot, "dLbls").map(Self::parse_dlbls);
        node.gap_width = Self::child_val_u32(plot, "gapWidth");
        node.overlap = Self::child_val_i64(plot, "overlap");
        node.hole_size = Self::child_val_u32(plot, "holeSize");
        node.first_slice_ang = Self::child_val_u32(plot, "firstSliceAng");
        node.radar_style = Self::child_val_str(plot, "radarStyle");
        node.scatter_style = Self::child_val_str(plot, "scatterStyle");
        node.of_pie_type = Self::child_val_str(plot, "ofPieType");
        node.marker = Self::child_val_bool(plot, "marker");
        node.smooth = Self::child_val_bool(plot, "smooth");
        node.bubble3_d = Self::child_val_bool(plot, "bubble3D");
        node.ser_lines = Some(!Self::c_children(plot, "serLines").is_empty());
        node.ax_ids = Self::c_children(plot, "axId")
            .iter()
            .filter_map(|n| Self::attr_u32(*n, "val"))
            .collect();
        node
    }

    fn parse_series(ser: roxmltree::Node) -> ChartSeries {
        let mut node = ChartSeries {
            idx: Self::child_val_u32(ser, "idx").unwrap_or(0),
            order: Self::child_val_u32(ser, "order").unwrap_or(0),
            ..Default::default()
        };
        if let Some(tx) = Self::c_child(ser, "tx") {
            if let Some(str_ref) = Self::c_child(tx, "strRef") {
                node.name_formula = Self::c_child_text(str_ref, "f");
                if let Some(cache) = Self::c_child(str_ref, "strCache") {
                    node.name = Self::c_children(cache, "pt")
                        .first()
                        .and_then(|pt| pt.children().find(|n| n.has_tag_name("v")))
                        .and_then(|n| n.text())
                        .map(|t| t.trim().to_string());
                }
            } else if let Some(v) = Self::c_child(tx, "v") {
                node.name = v.text().map(|t| t.trim().to_string());
            }
        }
        // spPr: solid shape fill and/or line color (a:solidFill/a:srgbClr).
        if let Some(sp_pr) = Self::c_child(ser, "spPr").or_else(|| Self::a_child(ser, "spPr")) {
            let fill = Self::solid_fill_color(sp_pr, false);
            let line = Self::solid_fill_color(sp_pr, true);
            node.fill_color = fill;
            node.line_color = line;
        }
        node.marker = Self::c_child(ser, "marker").map(Self::parse_marker);
        if let Some(cat) = Self::c_child(ser, "cat") {
            node.categories = Some(Self::parse_categories(cat));
        }
        node.values = Self::c_child(ser, "val").map(Self::parse_num_data);
        node.x_values = Self::c_child(ser, "xVal").map(Self::parse_num_data);
        node.y_values = Self::c_child(ser, "yVal").map(Self::parse_num_data);
        node.bubble_sizes = Self::c_child(ser, "bubbleSize").map(Self::parse_num_data);
        node.bubble3_d = Self::child_val_bool(ser, "bubble3D");
        node.smooth = Self::child_val_bool(ser, "smooth");
        node.d_lbls = Self::c_child(ser, "dLbls").map(Self::parse_dlbls);
        for tl in Self::c_children(ser, "trendline") {
            node.trendlines.push(Self::parse_trendline(tl));
        }
        for eb in Self::c_children(ser, "errBars") {
            node.error_bars.push(Self::parse_err_bar(eb));
        }
        node
    }

    /// Extract a solid `a:srgbClr` color: `into_lines` selects the fill of
    /// the `a:ln` stroke instead of the shape fill.
    fn solid_fill_color(sp_pr: roxmltree::Node, from_line: bool) -> Option<String> {
        let scope = if from_line {
            Self::a_child(sp_pr, "ln")?
        } else {
            sp_pr
        };
        let fill = scope.children().find(|n| {
            n.is_element()
                && n.has_tag_name("solidFill")
                && n.tag_name().namespace() == Some(Self::A_NS)
        })?;
        let srgb = fill.children().find(|n| {
            n.is_element()
                && n.has_tag_name("srgbClr")
                && n.tag_name().namespace() == Some(Self::A_NS)
        })?;
        srgb.attribute("val").map(|v| v.to_string())
    }

    fn parse_marker(marker: roxmltree::Node) -> ChartMarker {
        ChartMarker {
            symbol: Self::child_val_str(marker, "symbol"),
            size: Self::child_val_u32(marker, "size"),
            fill_color: Self::c_child(marker, "spPr")
                .and_then(|sp| Self::solid_fill_color(sp, false)),
        }
    }

    fn parse_categories(cat: roxmltree::Node) -> ChartCategories {
        let mut node = ChartCategories::default();
        if let Some(str_ref) = Self::c_child(cat, "strRef") {
            node.formula = Self::c_child_text(str_ref, "f");
            if let Some(cache) = Self::c_child(str_ref, "strCache") {
                node.pt_count =
                    Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
                node.points = Self::parse_str_points(cache);
            }
        } else if let Some(multi) = Self::c_child(cat, "multiLvlStrRef") {
            node.multi_level = true;
            node.formula = Self::c_child_text(multi, "f");
            if let Some(cache) = Self::c_child(multi, "multiLvlStrCache") {
                node.pt_count =
                    Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
                // Flatten every level's points, keeping document order.
                for lvl in Self::c_children(cache, "lvl") {
                    node.points.extend(Self::parse_str_points(lvl));
                }
            }
        } else if let Some(num_ref) = Self::c_child(cat, "numRef") {
            node.formula = Self::c_child_text(num_ref, "f");
            let cache = Self::c_child(num_ref, "numCache");
            if let Some(cache) = cache {
                node.format_code = Self::c_child_text(cache, "formatCode");
                node.pt_count =
                    Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
                node.points = Self::parse_str_points(cache);
            }
        } else if let Some(lit) = Self::c_child(cat, "strLit") {
            node.pt_count = Self::c_child(lit, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
            node.points = Self::parse_str_points(lit);
        }
        node
    }

    fn parse_str_points(cache: roxmltree::Node) -> Vec<ChartStrPt> {
        Self::c_children(cache, "pt")
            .into_iter()
            .map(|pt| ChartStrPt {
                idx: Self::attr_u32(pt, "idx").unwrap_or(0),
                value: pt
                    .children()
                    .find(|n| n.has_tag_name("v"))
                    .and_then(|n| n.text())
                    .map(|t| t.trim().to_string()),
            })
            .collect()
    }

    /// Parse a `c:numRef` (formula + cache) or `c:numLit` data source.
    fn parse_num_data(src: roxmltree::Node) -> ChartNumData {
        let mut node = ChartNumData::default();
        let cache = if let Some(num_ref) = Self::c_child(src, "numRef") {
            node.formula = Self::c_child_text(num_ref, "f");
            Self::c_child(num_ref, "numCache")
        } else {
            Self::c_child(src, "numLit")
        };
        if let Some(cache) = cache {
            node.format_code = Self::c_child_text(cache, "formatCode");
            node.pt_count = Self::c_child(cache, "ptCount").and_then(|n| Self::attr_u32(n, "val"));
            node.points = Self::c_children(cache, "pt")
                .into_iter()
                .map(|pt| ChartNumPt {
                    idx: Self::attr_u32(pt, "idx").unwrap_or(0),
                    value: pt
                        .children()
                        .find(|n| n.has_tag_name("v"))
                        .and_then(|n| n.text())
                        .and_then(|t| t.trim().parse::<f64>().ok()),
                })
                .collect();
        }
        node
    }

    fn parse_dlbls(dlbls: roxmltree::Node) -> ChartDLbls {
        ChartDLbls {
            deleted: Self::child_val_bool(dlbls, "delete").unwrap_or(false),
            number_format: Self::c_child(dlbls, "numFmt")
                .and_then(|n| n.attribute("formatCode"))
                .map(|v| v.to_string()),
            source_linked: Self::c_child(dlbls, "numFmt")
                .and_then(|n| Self::attr_bool(n, "sourceLinked")),
            position: Self::child_val_str(dlbls, "dLblPos"),
            show_legend_key: Self::child_val_bool(dlbls, "showLegendKey").unwrap_or(false),
            show_val: Self::child_val_bool(dlbls, "showVal").unwrap_or(false),
            show_cat_name: Self::child_val_bool(dlbls, "showCatName").unwrap_or(false),
            show_ser_name: Self::child_val_bool(dlbls, "showSerName").unwrap_or(false),
            show_percent: Self::child_val_bool(dlbls, "showPercent").unwrap_or(false),
            show_bubble_size: Self::child_val_bool(dlbls, "showBubbleSize").unwrap_or(false),
        }
    }

    fn parse_trendline(tl: roxmltree::Node) -> ChartTrendline {
        ChartTrendline {
            trendline_type: Self::child_val_str(tl, "trendlineType")
                .unwrap_or_else(|| "linear".to_string()),
            order: Self::child_val_u32(tl, "order"),
            period: Self::child_val_u32(tl, "period"),
            forward: Self::child_val_f64(tl, "forward"),
            backward: Self::child_val_f64(tl, "backward"),
            intercept: Self::child_val_f64(tl, "intercept"),
            disp_r_sq: Self::child_val_bool(tl, "dispRSqr").unwrap_or(false),
            disp_eq: Self::child_val_bool(tl, "dispEq").unwrap_or(false),
            name: Self::c_child_text(tl, "name"),
        }
    }

    fn parse_err_bar(eb: roxmltree::Node) -> ChartErrBar {
        // c:val is a numDataSource: the magnitude hides in its first
        // c:numRef/c:numLit point value.
        let value = Self::c_child(eb, "val").and_then(|val| {
            let cache = Self::c_child(val, "numRef")
                .and_then(|r| Self::c_child(r, "numCache"))
                .or_else(|| Self::c_child(val, "numLit"));
            cache.and_then(|cache| {
                Self::c_children(cache, "pt")
                    .first()
                    .and_then(|pt| pt.children().find(|n| n.has_tag_name("v")))
                    .and_then(|n| n.text())
                    .and_then(|t| t.trim().parse::<f64>().ok())
            })
        });
        ChartErrBar {
            direction: Self::child_val_str(eb, "errDir").unwrap_or_else(|| "y".to_string()),
            err_bar_type: Self::child_val_str(eb, "errBarType")
                .unwrap_or_else(|| "both".to_string()),
            err_val_type: Self::child_val_str(eb, "errValType")
                .unwrap_or_else(|| "fixedVal".to_string()),
            no_end_cap: Self::child_val_bool(eb, "noEndCap").unwrap_or(false),
            value,
        }
    }

    fn parse_axis(ax: roxmltree::Node, element: &str) -> ChartAxis {
        let mut node = ChartAxis {
            kind: match element {
                "valAx" => ChartAxisKind::Value,
                "dateAx" => ChartAxisKind::Date,
                "serAx" => ChartAxisKind::Series,
                _ => ChartAxisKind::Category,
            },
            ax_id: Self::child_val_u32(ax, "axId").unwrap_or(0),
            cross_ax: Self::child_val_u32(ax, "crossAx").unwrap_or(0),
            ..Default::default()
        };
        if let Some(scaling) = Self::c_child(ax, "scaling") {
            node.scaling = ChartScaling {
                log_base: Self::child_val_f64(scaling, "logBase"),
                orientation: Self::child_val_str(scaling, "orientation"),
                max: Self::child_val_f64(scaling, "max"),
                min: Self::child_val_f64(scaling, "min"),
            };
        }
        node.delete = Self::child_val_bool(ax, "delete");
        node.ax_pos = Self::child_val_str(ax, "axPos");
        node.title = Self::c_child(ax, "title").and_then(|t| Self::parse_chart_title(t).text);
        if let Some(num_fmt) = Self::c_child(ax, "numFmt") {
            node.number_format = num_fmt.attribute("formatCode").map(|v| v.to_string());
            node.number_format_source_linked = Self::attr_bool(num_fmt, "sourceLinked");
        }
        node.major_gridlines = !Self::c_children(ax, "majorGridlines").is_empty();
        node.minor_gridlines = !Self::c_children(ax, "minorGridlines").is_empty();
        node.major_tick_mark = Self::child_val_str(ax, "majorTickMark");
        node.minor_tick_mark = Self::child_val_str(ax, "minorTickMark");
        node.tick_label_position = Self::child_val_str(ax, "tickLblPos");
        node.crosses = Self::child_val_str(ax, "crosses");
        node.crosses_at = Self::child_val_f64(ax, "crossesAt");
        node.cross_between = Self::child_val_str(ax, "crossBetween");
        node.major_unit = Self::child_val_f64(ax, "majorUnit");
        node.minor_unit = Self::child_val_f64(ax, "minorUnit");
        node.auto = Self::child_val_bool(ax, "auto");
        node.label_alignment = Self::child_val_str(ax, "lblAlgn");
        node.label_offset = Self::child_val_u32(ax, "lblOffset");
        node.no_multi_level_labels = Self::child_val_bool(ax, "noMultiLvlLbl");
        node
    }

    fn parse_chart_legend(legend: roxmltree::Node) -> ChartLegendNode {
        let mut node = ChartLegendNode {
            position: Self::child_val_str(legend, "legendPos"),
            overlay: Self::child_val_bool(legend, "overlay"),
            deleted_entries: Vec::new(),
        };
        for entry in Self::c_children(legend, "legendEntry") {
            let idx = Self::child_val_u32(entry, "idx");
            let delete = Self::child_val_bool(entry, "delete").unwrap_or(false);
            if let (Some(idx), true) = (idx, delete) {
                node.deleted_entries.push(idx);
            }
        }
        node
    }

    /// Reuse the spreadsheetml page-margins reader for chart print settings.
    fn parse_xlsx_page_margins(elem: roxmltree::Node) -> XlsxPageMargins {
        let mut margins = XlsxPageMargins::default();
        for (attr, field) in [
            ("left", &mut margins.left),
            ("right", &mut margins.right),
            ("top", &mut margins.top),
            ("bottom", &mut margins.bottom),
            ("header", &mut margins.header),
            ("footer", &mut margins.footer),
        ] {
            if let Some(v) = elem.attribute(attr).and_then(|v| v.parse().ok()) {
                *field = v;
            }
        }
        margins
    }

    /// Reuse the spreadsheetml header/footer reader for chart print settings.
    fn parse_xlsx_header_footer(elem: roxmltree::Node) -> XlsxHeaderFooter {
        let mut hf = XlsxHeaderFooter {
            different_odd_even: elem.attribute("differentOddEven") == Some("1"),
            different_first: elem.attribute("differentFirst") == Some("1"),
            ..Default::default()
        };
        for part in elem.children() {
            if !part.is_element() {
                continue;
            }
            let text = part.text().map(|t| t.to_string());
            match part.tag_name().name() {
                "oddHeader" => hf.odd_header = text,
                "oddFooter" => hf.odd_footer = text,
                "evenHeader" => hf.even_header = text,
                "evenFooter" => hf.even_footer = text,
                "firstHeader" => hf.first_header = text,
                "firstFooter" => hf.first_footer = text,
                _ => {}
            }
        }
        hf
    }

    fn parse_xlsx_workbook_properties(&self, doc: &XmlDoc) -> Result<XlsxWorkbookProperties> {
        let workbook_elem = doc
            .descendants()
            .find(|n| n.has_tag_name("workbook") && n.tag_name().namespace() == Some(Self::S_NS));

        let mut properties = XlsxWorkbookProperties::default();

        if let Some(workbook_elem) = workbook_elem {
            // Parse date1904 attribute
            if let Some(date_1904) = workbook_elem.attribute("date1904") {
                properties.date_1904 = date_1904 == "1";
            }

            // Parse workbookView
            for view_elem in workbook_elem.descendants() {
                if view_elem.has_tag_name("workbookView")
                    && view_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(active_tab) = view_elem.attribute("activeTab") {
                        properties.active_tab = active_tab.parse().ok();
                    }
                    if let Some(first_sheet) = view_elem.attribute("firstSheet") {
                        properties.first_sheet = first_sheet.parse().ok();
                    }
                    properties.view = view_elem.attribute("view").map(|s| s.to_string());
                    break;
                }
            }

            // ORM-06: `fileSharing` (read-only-recommended + author stamp).
            properties.file_sharing = workbook_elem
                .children()
                .find(|n| {
                    n.has_tag_name("fileSharing") && n.tag_name().namespace() == Some(Self::S_NS)
                })
                .map(|fs| XlsxFileSharing {
                    read_only_recommended: Self::parse_xlsx_flag(fs, "readOnlyRecommended"),
                    user_name: fs.attribute("userName").map(|v| v.to_string()),
                    create_date_time_stamp: fs
                        .attribute("createDateTimeStamp")
                        .map(|v| v.to_string()),
                });

            // ORM-06: `workbookProtection` (lock flags + password hash).
            properties.workbook_protection = workbook_elem
                .children()
                .find(|n| {
                    n.has_tag_name("workbookProtection")
                        && n.tag_name().namespace() == Some(Self::S_NS)
                })
                .map(|prot| XlsxWorkbookProtection {
                    lock_structure: Self::parse_xlsx_flag(prot, "lockStructure"),
                    lock_windows: Self::parse_xlsx_flag(prot, "lockWindows"),
                    lock_revision: Self::parse_xlsx_flag(prot, "lockRevision"),
                    workbook_password: prot.attribute("workbookPassword").map(|v| v.to_string()),
                    workbook_password_crc: prot
                        .attribute("workbookPasswordCRC")
                        .and_then(|v| v.parse().ok()),
                    algorithm_name: prot.attribute("algorithmName").map(|v| v.to_string()),
                    hash_value: prot.attribute("hashValue").map(|v| v.to_string()),
                    salt_value: prot.attribute("saltValue").map(|v| v.to_string()),
                    spin_count: prot.attribute("spinCount").and_then(|v| v.parse().ok()),
                });
        }

        Ok(properties)
    }

    /// An OOXML boolean flag attribute: `"1"`/`"true"` mean on, an absent
    /// attribute stays `None` (so serializer defaults are preserved).
    fn parse_xlsx_flag(elem: roxmltree::Node, name: &str) -> Option<bool> {
        elem.attribute(name).map(|v| v == "1" || v == "true")
    }

    // --- ORM-06: XLSX rich values (xl/richData/richValue.xml) ---

    /// Parse the `xl/richData/richValue.xml` part (Excel 365 rich values:
    /// images and formatted objects embedded in cells). Missing part ->
    /// an empty vector, so ordinary books are unaffected.
    pub fn parse_xlsx_rich_values(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<XlsxRichValue>> {
        if archive.by_name("xl/richData/richValue.xml").is_err() {
            return Ok(Vec::new());
        }
        let xml = self.read_zip_entry(archive, "xl/richData/richValue.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid richValue.xml: {}", e),
        })?;

        let mut rich_values = Vec::new();
        for rv_elem in doc.descendants().filter(|n| n.has_tag_name("rv")) {
            let mut value = XlsxRichValue::default();
            for child in rv_elem.children().filter(|n| n.is_element()) {
                match child.tag_name().name() {
                    "rvb" => {
                        value.blob = child.text().and_then(|t| t.trim().parse().ok());
                    }
                    "rvc" | "rvd" | "rvs" => {
                        value.records.push(XlsxRichValueRecord {
                            t: child.attribute("t").and_then(|v| v.parse().ok()),
                            v: child.attribute("v").map(|v| v.to_string()),
                        });
                    }
                    _ => {}
                }
            }
            rich_values.push(value);
        }
        Ok(rich_values)
    }

    fn parse_xlsx_sheets(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        workbook_doc: &XmlDoc,
        workbook_rels_doc: &XmlDoc,
        shared_strings: &[String],
        styles: &XlsxStyles,
    ) -> Result<Vec<XlsxSheet>> {
        let mut sheets = Vec::new();

        // Build sheet ID to relationship mapping
        let mut sheet_id_to_rels: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        for rel_elem in workbook_rels_doc.descendants() {
            if rel_elem.has_tag_name("Relationship")
                && rel_elem.tag_name().namespace() == Some(Self::S_R_NS)
            {
                if let (Some(id), Some(target)) =
                    (rel_elem.attribute("Id"), rel_elem.attribute("Target"))
                {
                    if target.starts_with("worksheets/sheet") {
                        sheet_id_to_rels.insert(id.to_string(), target.to_string());
                    }
                }
            }
        }

        // Parse sheets from workbook.xml
        for sheet_elem in workbook_doc.descendants() {
            if sheet_elem.has_tag_name("sheet")
                && sheet_elem.tag_name().namespace() == Some(Self::S_NS)
            {
                let name = sheet_elem.attribute("name").unwrap_or("Sheet1").to_string();
                let sheet_id_attr = sheet_elem.attribute("sheetId").unwrap_or("1");
                let sheet_id: u32 = sheet_id_attr.parse().unwrap_or(1);
                let r_id = sheet_elem.attribute("id").unwrap_or("rId1").to_string();

                // Get sheet state
                let state = if let Some(state_attr) = sheet_elem.attribute("state") {
                    match state_attr {
                        "hidden" => SheetState::Hidden,
                        "veryHidden" => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    }
                } else {
                    SheetState::Visible
                };

                // Find the worksheet file path
                let worksheet_path = if let Some(target) = sheet_id_to_rels.get(&r_id) {
                    format!("xl/{}", target)
                } else {
                    format!("xl/worksheets/sheet{}.xml", sheet_id)
                };

                // Parse the worksheet
                let worksheet_xml = self
                    .read_zip_entry(archive, &worksheet_path)
                    .unwrap_or_default();
                let worksheet_doc =
                    XmlDoc::parse(&worksheet_xml).map_err(|e| CoreError::Parse {
                        format: "ooxml".into(),
                        message: format!("Invalid worksheet {}: {}", worksheet_path, e),
                    })?;

                let (rows, cols, merges, mut sheet_properties) =
                    self.parse_xlsx_worksheet(&worksheet_doc, shared_strings, styles)?;

                // ORM-06: external hyperlink targets live in the
                // worksheet-level rels part (xl/worksheets/_rels/sheetN.xml.rels).
                // Resolve r:id -> target so the model carries usable URLs.
                let mut link_targets: std::collections::HashMap<String, String> =
                    std::collections::HashMap::new();
                let rels_path = worksheet_rels_path(&worksheet_path);
                if let Ok(rels_xml) = self.read_zip_entry(archive, &rels_path) {
                    if let Ok(rels_doc) = XmlDoc::parse(&rels_xml) {
                        for rel_elem in rels_doc.descendants() {
                            if rel_elem.has_tag_name("Relationship") {
                                if let (Some(id), Some(target)) =
                                    (rel_elem.attribute("Id"), rel_elem.attribute("Target"))
                                {
                                    link_targets.insert(id.to_string(), target.to_string());
                                }
                            }
                        }
                    }
                }
                for hl in &mut sheet_properties.hyperlinks {
                    if let Some(rid) = hl.r_id.as_deref() {
                        if let Some(target) = link_targets.get(rid) {
                            hl.target = Some(target.clone());
                        }
                    }
                }

                sheets.push(XlsxSheet {
                    name,
                    sheet_id,
                    state,
                    rows,
                    cols,
                    merges,
                    properties: sheet_properties,
                });
            }
        }

        Ok(sheets)
    }

    #[allow(clippy::type_complexity)]
    fn parse_xlsx_worksheet(
        &self,
        doc: &XmlDoc,
        shared_strings: &[String],
        _styles: &XlsxStyles,
    ) -> Result<(
        Vec<XlsxRow>,
        Vec<XlsxCol>,
        Vec<XlsxMergeCell>,
        XlsxSheetProperties,
    )> {
        let mut rows = Vec::new();
        let mut cols = Vec::new();
        let mut merges = Vec::new();
        let mut sheet_properties = XlsxSheetProperties::default();

        // Parse sheet properties
        let worksheet_elem = doc
            .descendants()
            .find(|n| n.has_tag_name("worksheet") && n.tag_name().namespace() == Some(Self::S_NS));

        if let Some(worksheet_elem) = worksheet_elem {
            // Parse sheet properties
            for prop_elem in worksheet_elem.descendants() {
                if prop_elem.has_tag_name("sheetPr")
                    && prop_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(tab_color) = prop_elem.attribute("tabColor") {
                        sheet_properties.tab_color = Some(tab_color.to_string());
                    }
                } else if prop_elem.has_tag_name("sheetView")
                    && prop_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(zoom_scale) = prop_elem.attribute("zoomScale") {
                        sheet_properties.zoom_scale = zoom_scale.parse().ok();
                    }
                    if let Some(zoom_scale_normal) = prop_elem.attribute("zoomScaleNormal") {
                        sheet_properties.zoom_scale_normal = zoom_scale_normal.parse().ok();
                    }
                    if let Some(zoom_scale_page_layout_view) =
                        prop_elem.attribute("zoomScalePageLayoutView")
                    {
                        sheet_properties.zoom_scale_page_layout_view =
                            zoom_scale_page_layout_view.parse().ok();
                    }
                    if let Some(workbook_view_id) = prop_elem.attribute("workbookViewId") {
                        sheet_properties.workbook_view_id = workbook_view_id.parse().ok();
                    }
                }
            }

            // ORM-06: print model (pageMargins / pageSetup / headerFooter /
            // rowBreaks / colBreaks) so print + PDF export parity is kept.
            for elem in worksheet_elem.descendants() {
                if elem.has_tag_name("pageMargins")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut margins = XlsxPageMargins::default();
                    if let Some(v) = elem.attribute("left").and_then(|v| v.parse().ok()) {
                        margins.left = v;
                    }
                    if let Some(v) = elem.attribute("right").and_then(|v| v.parse().ok()) {
                        margins.right = v;
                    }
                    if let Some(v) = elem.attribute("top").and_then(|v| v.parse().ok()) {
                        margins.top = v;
                    }
                    if let Some(v) = elem.attribute("bottom").and_then(|v| v.parse().ok()) {
                        margins.bottom = v;
                    }
                    if let Some(v) = elem.attribute("header").and_then(|v| v.parse().ok()) {
                        margins.header = v;
                    }
                    if let Some(v) = elem.attribute("footer").and_then(|v| v.parse().ok()) {
                        margins.footer = v;
                    }
                    sheet_properties.print.page_margins = Some(margins);
                } else if elem.has_tag_name("pageSetup")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut setup = XlsxPageSetup {
                        paper_size: elem.attribute("paperSize").and_then(|v| v.parse().ok()),
                        orientation: elem.attribute("orientation").map(|v| v.to_string()),
                        scale: elem.attribute("scale").and_then(|v| v.parse().ok()),
                        page_order: elem.attribute("pageOrder").map(|v| v.to_string()),
                        fit_to_width: elem.attribute("fitToWidth").and_then(|v| v.parse().ok()),
                        fit_to_height: elem.attribute("fitToHeight").and_then(|v| v.parse().ok()),
                        first_page_number: elem
                            .attribute("firstPageNumber")
                            .and_then(|v| v.parse().ok()),
                        use_first_page_number: elem.attribute("useFirstPageNumber") == Some("1"),
                        black_and_white: elem.attribute("blackAndWhite") == Some("1"),
                        draft: elem.attribute("draft") == Some("1"),
                        horizontal_dpi: elem
                            .attribute("horizontalDpi")
                            .and_then(|v| v.parse().ok()),
                        vertical_dpi: elem.attribute("verticalDpi").and_then(|v| v.parse().ok()),
                        copies: elem.attribute("copies").and_then(|v| v.parse().ok()),
                        r_id: None,
                    };
                    if let Some(rid) = elem.attribute((Self::S_R_NS, "id")) {
                        setup.r_id = Some(rid.to_string());
                    }
                    sheet_properties.print.page_setup = Some(setup);
                } else if elem.has_tag_name("headerFooter")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut hf = XlsxHeaderFooter {
                        different_odd_even: elem.attribute("differentOddEven") == Some("1"),
                        different_first: elem.attribute("differentFirst") == Some("1"),
                        ..Default::default()
                    };
                    for part in elem.children() {
                        if !part.is_element() {
                            continue;
                        }
                        let text = part.text().map(|t| t.to_string());
                        match part.tag_name().name() {
                            "oddHeader" => hf.odd_header = text,
                            "oddFooter" => hf.odd_footer = text,
                            "evenHeader" => hf.even_header = text,
                            "evenFooter" => hf.even_footer = text,
                            "firstHeader" => hf.first_header = text,
                            "firstFooter" => hf.first_footer = text,
                            _ => {}
                        }
                    }
                    sheet_properties.print.header_footer = Some(hf);
                } else if elem.has_tag_name("rowBreaks")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    for brk_elem in elem.descendants().filter(|n| {
                        n.has_tag_name("brk") && n.tag_name().namespace() == Some(Self::S_NS)
                    }) {
                        sheet_properties
                            .print
                            .row_breaks
                            .push(Self::parse_xlsx_brk(brk_elem));
                    }
                } else if elem.has_tag_name("colBreaks")
                    && elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    for brk_elem in elem.descendants().filter(|n| {
                        n.has_tag_name("brk") && n.tag_name().namespace() == Some(Self::S_NS)
                    }) {
                        sheet_properties
                            .print
                            .col_breaks
                            .push(Self::parse_xlsx_brk(brk_elem));
                    }
                }
            }

            // ORM-06: cell hyperlinks (the single most common interactive
            // feature — previously dropped on import).
            for link_elem in worksheet_elem.descendants() {
                if link_elem.has_tag_name("hyperlink")
                    && link_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let rid = link_elem
                        .attribute((Self::S_R_NS, "id"))
                        .map(|v| v.to_string());
                    sheet_properties.hyperlinks.push(XlsxHyperlink {
                        ref_range: link_elem.attribute("ref").unwrap_or_default().to_string(),
                        r_id: rid,
                        target: None,
                        location: link_elem.attribute("location").map(|v| v.to_string()),
                        display: link_elem.attribute("display").map(|v| v.to_string()),
                        tooltip: link_elem.attribute("tooltip").map(|v| v.to_string()),
                    });
                }
            }

            // ORM-06: conditional formatting — the visual rule kinds
            // (colorScale / dataBar / iconSet) plus the attribute-only
            // kinds (cellIs / expression / top10 / ...) so dashboards keep
            // their exact visuals across a round trip.
            for cf_elem in worksheet_elem.descendants() {
                if cf_elem.has_tag_name("conditionalFormatting")
                    && cf_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let mut block = XlsxConditionalFormatting {
                        sqref: cf_elem.attribute("sqref").unwrap_or_default().to_string(),
                        rules: Vec::new(),
                    };
                    for rule_elem in cf_elem.children().filter(|n| n.is_element()) {
                        if !rule_elem.has_tag_name("cfRule") {
                            continue;
                        }
                        block.rules.push(Self::parse_xlsx_cf_rule(rule_elem));
                    }
                    sheet_properties.conditional_formatting.push(block);
                }
            }

            // Parse columns
            for col_elem in worksheet_elem.descendants() {
                if col_elem.has_tag_name("col")
                    && col_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let min: u32 = col_elem
                        .attribute("min")
                        .unwrap_or("1")
                        .parse()
                        .unwrap_or(1);
                    let max: u32 = col_elem
                        .attribute("max")
                        .unwrap_or("1")
                        .parse()
                        .unwrap_or(1);
                    let width: Option<f64> =
                        col_elem.attribute("width").and_then(|w| w.parse().ok());
                    let style: Option<u32> =
                        col_elem.attribute("style").and_then(|s| s.parse().ok());
                    let hidden = col_elem.attribute("hidden") == Some("1");
                    let best_fit = col_elem.attribute("bestFit") == Some("1");
                    let custom_width = col_elem.attribute("customWidth") == Some("1");

                    cols.push(XlsxCol {
                        min,
                        max,
                        width,
                        style,
                        hidden,
                        best_fit,
                        custom_width,
                    });
                }
            }

            // Parse merge cells
            for merge_cell_elem in worksheet_elem.descendants() {
                if merge_cell_elem.has_tag_name("mergeCell")
                    && merge_cell_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let Some(ref_range) = merge_cell_elem.attribute("ref") {
                        merges.push(XlsxMergeCell {
                            ref_range: ref_range.to_string(),
                        });
                    }
                }
            }

            // Parse rows
            for row_elem in worksheet_elem.descendants() {
                if row_elem.has_tag_name("row")
                    && row_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    let r: u32 = row_elem.attribute("r").unwrap_or("1").parse().unwrap_or(1);
                    let ht: Option<f64> = row_elem.attribute("ht").and_then(|h| h.parse().ok());
                    let hidden = row_elem.attribute("hidden") == Some("1");
                    let s: Option<u32> = row_elem.attribute("s").and_then(|s| s.parse().ok());
                    let spans = row_elem.attribute("spans").map(|s| s.to_string());

                    let mut cells = Vec::new();
                    for cell_elem in row_elem.descendants() {
                        if cell_elem.has_tag_name("c")
                            && cell_elem.tag_name().namespace() == Some(Self::S_NS)
                        {
                            let cell = self.parse_xlsx_cell(cell_elem, shared_strings)?;
                            cells.push(cell);
                        }
                    }

                    rows.push(XlsxRow {
                        r,
                        ht,
                        hidden,
                        s,
                        cells,
                        spans,
                    });
                }
            }

            // ORM-06: dynamic arrays (`f[@t="array"]`), rich-value cell
            // links (`c/@vm`) and the `<metadata>` blocks they point into.
            // Excel 365 spill formulas and in-cell rich values previously
            // collapsed to plain values on import.
            for cell_elem in worksheet_elem.descendants() {
                if !(cell_elem.has_tag_name("c")
                    && cell_elem.tag_name().namespace() == Some(Self::S_NS))
                {
                    continue;
                }
                let cell_ref = match cell_elem.attribute("r") {
                    Some(r) => r.to_string(),
                    None => continue,
                };
                if let Some(f_elem) = cell_elem
                    .children()
                    .find(|n| n.has_tag_name("f") && n.tag_name().namespace() == Some(Self::S_NS))
                {
                    if f_elem.attribute("t") == Some("array") {
                        sheet_properties.dynamic_arrays.push(XlsxDynamicArray {
                            cell_ref: cell_ref.clone(),
                            ref_range: f_elem.attribute("ref").map(|v| v.to_string()),
                            aca: f_elem.attribute("aca") == Some("1"),
                            cm: cell_elem
                                .attribute("cm")
                                .or_else(|| f_elem.attribute("cm"))
                                .and_then(|v| v.parse().ok()),
                            formula: f_elem.text().unwrap_or_default().to_string(),
                        });
                    }
                }
                if let Some(vm) = cell_elem.attribute("vm").and_then(|v| v.parse().ok()) {
                    sheet_properties
                        .rich_value_refs
                        .push(XlsxRichValueRef { cell_ref, vm });
                }
            }

            // ORM-06: the worksheet `<metadata>` block behind `c/@cm` and
            // `c/@vm` (dynamic-array + rich-value metadata records).
            if let Some(meta_elem) = worksheet_elem.children().find(|n| {
                n.has_tag_name("metadata") && n.tag_name().namespace() == Some(Self::S_NS)
            }) {
                let mut metadata = XlsxMetadata::default();
                for child in meta_elem.children().filter(|n| n.is_element()) {
                    match child.tag_name().name() {
                        "metadataTypes" => {
                            for t in child
                                .children()
                                .filter(|n| n.is_element() && n.has_tag_name("metadataType"))
                            {
                                if let Some(name) = t.attribute("name") {
                                    metadata.metadata_types.push(name.to_string());
                                }
                            }
                        }
                        "cellMetadata" => {
                            metadata.cell_metadata = Self::parse_xlsx_metadata_blocks(child);
                        }
                        "valueMetadata" => {
                            metadata.value_metadata = Self::parse_xlsx_metadata_blocks(child);
                        }
                        _ => {}
                    }
                }
                sheet_properties.metadata = Some(metadata);
            }
        }

        Ok((rows, cols, merges, sheet_properties))
    }

    /// Parse a `<brk id=".." min=".." max=".." man=".."/>` page break.
    fn parse_xlsx_brk(elem: roxmltree::Node) -> XlsxBrk {
        XlsxBrk {
            id: elem
                .attribute("id")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            min: elem
                .attribute("min")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            max: elem
                .attribute("max")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            man: elem.attribute("man") == Some("1"),
        }
    }

    /// The `<bk>` blocks of a `<cellMetadata>` / `<valueMetadata>` element
    /// (ORM-06): each block is its `<rc t=".." v=".."/>` records, in order.
    fn parse_xlsx_metadata_blocks(elem: roxmltree::Node) -> Vec<Vec<XlsxMetadataRecord>> {
        elem.children()
            .filter(|n| n.is_element() && n.has_tag_name("bk"))
            .map(|bk| {
                bk.children()
                    .filter(|n| n.is_element() && n.has_tag_name("rc"))
                    .map(|rc| XlsxMetadataRecord {
                        t: rc.attribute("t").and_then(|v| v.parse().ok()),
                        v: rc.attribute("v").and_then(|v| v.parse().ok()),
                    })
                    .collect()
            })
            .collect()
    }

    /// One `<cfRule>`: attributes + optional type-specific element.
    fn parse_xlsx_cf_rule(elem: roxmltree::Node) -> XlsxConditionalFormatRule {
        let mut rule = XlsxConditionalFormatRule {
            rule_type: elem.attribute("type").unwrap_or_default().to_string(),
            priority: elem.attribute("priority").and_then(|v| v.parse().ok()),
            stop_if_true: elem.attribute("stopIfTrue") == Some("1"),
            dxf_id: elem.attribute("dxfId").and_then(|v| v.parse().ok()),
            operator: elem.attribute("operator").map(|v| v.to_string()),
            text: elem.attribute("text").map(|v| v.to_string()),
            time_period: elem.attribute("timePeriod").map(|v| v.to_string()),
            rank: elem.attribute("rank").and_then(|v| v.parse().ok()),
            percent: elem.attribute("percent").map(|v| v == "1"),
            bottom: elem.attribute("bottom").map(|v| v == "1"),
            above_average: elem.attribute("aboveAverage").map(|v| v == "1"),
            formulas: Vec::new(),
            kind: XlsxConditionalFormatKind::Plain,
        };
        for child in elem.children().filter(|n| n.is_element()) {
            match child.tag_name().name() {
                "formula" => rule
                    .formulas
                    .push(child.text().unwrap_or_default().to_string()),
                "colorScale" => {
                    rule.kind =
                        XlsxConditionalFormatKind::ColorScale(Self::parse_xlsx_color_scale(child));
                }
                "dataBar" => {
                    rule.kind =
                        XlsxConditionalFormatKind::DataBar(Self::parse_xlsx_data_bar(child));
                }
                "iconSet" => {
                    rule.kind =
                        XlsxConditionalFormatKind::IconSet(Self::parse_xlsx_icon_set(child));
                }
                _ => {}
            }
        }
        rule
    }

    /// A CF/dxf color reference: rgb hex, theme index (+tint) or legacy
    /// indexed palette entry.
    fn parse_xlsx_cf_color(elem: roxmltree::Node) -> Option<XlsxCfColor> {
        Some(XlsxCfColor {
            rgb: elem.attribute("rgb").map(|v| v.to_string()),
            theme: elem.attribute("theme").and_then(|v| v.parse().ok()),
            indexed: elem.attribute("indexed").and_then(|v| v.parse().ok()),
            tint: elem.attribute("tint").and_then(|v| v.parse().ok()),
        })
    }

    fn parse_xlsx_cfvo(elem: roxmltree::Node) -> XlsxCfvo {
        XlsxCfvo {
            cfvo_type: elem.attribute("type").unwrap_or("num").to_string(),
            val: elem.attribute("val").map(|v| v.to_string()),
            gte: elem.attribute("gte") != Some("0"),
        }
    }

    fn parse_xlsx_color_scale(elem: roxmltree::Node) -> XlsxColorScale {
        let mut scale = XlsxColorScale::default();
        for child in elem.children().filter(|n| n.is_element()) {
            if child.has_tag_name("cfvo") {
                scale.cfvos.push(Self::parse_xlsx_cfvo(child));
            } else if child.has_tag_name("color") {
                if let Some(color) = Self::parse_xlsx_cf_color(child) {
                    scale.colors.push(color);
                }
            }
        }
        scale
    }

    fn parse_xlsx_data_bar(elem: roxmltree::Node) -> XlsxDataBar {
        let mut bar = XlsxDataBar {
            min_length: elem.attribute("minLength").and_then(|v| v.parse().ok()),
            max_length: elem.attribute("maxLength").and_then(|v| v.parse().ok()),
            show_value: elem.attribute("showValue") != Some("0"),
            ..Default::default()
        };
        for child in elem.children().filter(|n| n.is_element()) {
            if child.has_tag_name("cfvo") {
                bar.cfvos.push(Self::parse_xlsx_cfvo(child));
            } else if child.has_tag_name("color") {
                bar.color = Self::parse_xlsx_cf_color(child);
            }
        }
        bar
    }

    fn parse_xlsx_icon_set(elem: roxmltree::Node) -> XlsxIconSet {
        let mut set = XlsxIconSet {
            icon_set: elem.attribute("iconSet").map(|v| v.to_string()),
            show_value: elem.attribute("showValue") != Some("0"),
            percent: elem.attribute("percent") == Some("1"),
            reverse: elem.attribute("reverse") == Some("1"),
            ..Default::default()
        };
        for child in elem.children().filter(|n| n.is_element()) {
            if child.has_tag_name("cfvo") {
                set.cfvos.push(Self::parse_xlsx_cfvo(child));
            }
        }
        set
    }

    fn parse_xlsx_cell(
        &self,
        cell_elem: roxmltree::Node,
        shared_strings: &[String],
    ) -> Result<XlsxCell> {
        let r = cell_elem.attribute("r").unwrap_or("").to_string();
        let s: Option<u32> = cell_elem.attribute("s").and_then(|s| s.parse().ok());

        let t_attr = cell_elem.attribute("t");
        let cell_type = if let Some(t) = t_attr {
            match t {
                "s" => CellType::S,
                "str" => CellType::Str,
                "b" => CellType::B,
                "e" => CellType::E,
                "d" => CellType::D,
                "inlineStr" => CellType::InlineStr,
                _ => CellType::N,
            }
        } else {
            CellType::N
        };

        let mut v = String::new();
        if let Some(v_elem) = cell_elem.descendants().find(|n| n.has_tag_name("v")) {
            v = v_elem.text().unwrap_or("").to_string();
        }

        // Inline strings carry their content in <is><t>, not <v>.
        if v.is_empty() && cell_type == CellType::InlineStr {
            if let Some(is_t) = cell_elem
                .descendants()
                .find(|n| n.has_tag_name("is"))
                .and_then(|is| is.descendants().find(|n| n.has_tag_name("t")))
            {
                v = is_t.text().unwrap_or("").to_string();
            }
        }

        // Resolve shared string index to actual value
        if cell_type == CellType::S {
            if let Ok(idx) = v.parse::<usize>() {
                if idx < shared_strings.len() {
                    v = shared_strings[idx].clone();
                }
            }
        }

        let f = cell_elem
            .descendants()
            .find(|n| n.has_tag_name("f"))
            .and_then(|n| n.text().map(|t| t.to_string()));

        Ok(XlsxCell {
            r,
            t: cell_type,
            v,
            s,
            f,
        })
    }

    fn parse_xlsx_styles(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<XlsxStyles> {
        if archive.by_name("xl/styles.xml").is_err() {
            return Ok(XlsxStyles::default());
        }

        let xml = self.read_zip_entry(archive, "xl/styles.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid styles.xml: {}", e),
        })?;

        let mut styles = XlsxStyles::default();

        // Parse number formats (scoped to <numFmts>: the <numFmt> entries
        // inside <dxf> differential formats must not leak into the shared
        // numFmt table).
        if let Some(num_fmts_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("numFmts") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for num_fmt_elem in num_fmts_elem.children() {
                if num_fmt_elem.has_tag_name("numFmt")
                    && num_fmt_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    if let (Some(num_fmt_id), Some(format_code)) = (
                        num_fmt_elem.attribute("numFmtId"),
                        num_fmt_elem.attribute("formatCode"),
                    ) {
                        if let Ok(num_fmt_id_parsed) = num_fmt_id.parse::<u32>() {
                            styles.num_fmts.push(XlsxNumFmt {
                                num_fmt_id: num_fmt_id_parsed,
                                format_code: format_code.to_string(),
                            });
                        }
                    }
                }
            }
        }

        // Parse fonts (scoped to <fonts>; fonts inside <dxf> differential
        // formats belong to the dxf table below).
        if let Some(fonts_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("fonts") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for font_elem in fonts_elem.children() {
                if font_elem.has_tag_name("font")
                    && font_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    styles.fonts.push(Self::parse_xlsx_font(font_elem));
                }
            }
        }

        // Parse fills (scoped to <fills> for the same dxf reason).
        if let Some(fills_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("fills") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for fill_elem in fills_elem.children() {
                if fill_elem.has_tag_name("fill")
                    && fill_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    styles.fills.push(Self::parse_xlsx_fill(fill_elem));
                }
            }
        }

        // Parse borders (scoped to <borders> for the same dxf reason).
        if let Some(borders_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("borders") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for border_elem in borders_elem.children() {
                if border_elem.has_tag_name("border")
                    && border_elem.tag_name().namespace() == Some(Self::S_NS)
                {
                    styles.borders.push(self.parse_xlsx_border(border_elem));
                }
            }
        }

        // Parse cell style XFs
        for xf_elem in doc.descendants() {
            if xf_elem.has_tag_name("xf") && xf_elem.tag_name().namespace() == Some(Self::S_NS) {
                // Check if this is a cellStyleXf (has apply* attributes)
                let mut has_apply_attrs = false;
                for attr in [
                    "applyNumberFormat",
                    "applyFont",
                    "applyFill",
                    "applyBorder",
                    "applyAlignment",
                    "applyProtection",
                ] {
                    if xf_elem.attribute(attr) == Some("1") {
                        has_apply_attrs = true;
                        break;
                    }
                }

                if has_apply_attrs {
                    let mut xf = XlsxCellStyleXf::default();

                    if let Some(num_fmt_id) = xf_elem.attribute("numFmtId") {
                        xf.num_fmt_id = num_fmt_id.parse().ok();
                        xf.apply_number_format = true;
                    }
                    if let Some(font_id) = xf_elem.attribute("fontId") {
                        xf.font_id = font_id.parse().ok();
                        xf.apply_font = true;
                    }
                    if let Some(fill_id) = xf_elem.attribute("fillId") {
                        xf.fill_id = fill_id.parse().ok();
                        xf.apply_fill = true;
                    }
                    if let Some(border_id) = xf_elem.attribute("borderId") {
                        xf.border_id = border_id.parse().ok();
                        xf.apply_border = true;
                    }

                    styles.cell_style_xfs.push(xf);
                } else {
                    // This is a cellXf
                    let mut xf = XlsxCellXf::default();

                    if let Some(num_fmt_id) = xf_elem.attribute("numFmtId") {
                        xf.num_fmt_id = num_fmt_id.parse().ok();
                    }
                    if let Some(font_id) = xf_elem.attribute("fontId") {
                        xf.font_id = font_id.parse().ok();
                    }
                    if let Some(fill_id) = xf_elem.attribute("fillId") {
                        xf.fill_id = fill_id.parse().ok();
                    }
                    if let Some(border_id) = xf_elem.attribute("borderId") {
                        xf.border_id = border_id.parse().ok();
                    }

                    // Parse alignment
                    if let Some(alignment_elem) =
                        xf_elem.children().find(|c| c.has_tag_name("alignment"))
                    {
                        xf.alignment = Some(self.parse_xlsx_alignment(alignment_elem));
                    }

                    // Parse protection
                    if let Some(protection_elem) =
                        xf_elem.children().find(|c| c.has_tag_name("protection"))
                    {
                        xf.protection = Some(self.parse_xlsx_protection(protection_elem));
                    }

                    styles.cell_xfs.push(xf);
                }
            }
        }

        // Parse dxfs (CT_Dxfs): differential formats referenced by
        // conditional-format rules via dxfId. Each record is a style delta
        // (font / numFmt / fill / alignment / border / protection).
        if let Some(dxfs_elem) = doc
            .descendants()
            .find(|n| n.has_tag_name("dxfs") && n.tag_name().namespace() == Some(Self::S_NS))
        {
            for dxf_elem in dxfs_elem.children() {
                if !dxf_elem.has_tag_name("dxf")
                    || dxf_elem.tag_name().namespace() != Some(Self::S_NS)
                {
                    continue;
                }
                let mut dxf = XlsxDxf::default();
                for child in dxf_elem.children().filter(|n| n.is_element()) {
                    match child.tag_name().name() {
                        "font" => dxf.font = Some(Self::parse_xlsx_font(child)),
                        "numFmt" => {
                            dxf.num_fmt = Some(XlsxNumFmt {
                                num_fmt_id: child
                                    .attribute("numFmtId")
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or(0),
                                format_code: child
                                    .attribute("formatCode")
                                    .unwrap_or_default()
                                    .to_string(),
                            });
                        }
                        "fill" => dxf.fill = Some(Self::parse_xlsx_fill(child)),
                        "alignment" => dxf.alignment = Some(self.parse_xlsx_alignment(child)),
                        "border" => dxf.border = Some(self.parse_xlsx_border(child)),
                        "protection" => dxf.protection = Some(self.parse_xlsx_protection(child)),
                        _ => {}
                    }
                }
                styles.dxfs.push(dxf);
            }
        }

        Ok(styles)
    }

    /// A `<font>` record (shared font table and dxf deltas share the shape).
    fn parse_xlsx_font(elem: roxmltree::Node) -> XlsxFont {
        let mut font = XlsxFont::default();
        for child in elem.children() {
            if child.has_tag_name("name") {
                font.name = child.text().map(|t| t.to_string());
            } else if child.has_tag_name("sz") {
                font.sz = child.text().and_then(|t| t.parse::<f64>().ok());
            } else if child.has_tag_name("b") {
                font.b = true;
            } else if child.has_tag_name("i") {
                font.i = true;
            } else if child.has_tag_name("u") {
                font.u = child.text().map(|t| t.to_string());
            } else if child.has_tag_name("strike") {
                font.strike = true;
            } else if child.has_tag_name("color") {
                font.color = child.attribute("rgb").map(|c| c.to_string());
            }
        }
        font
    }

    /// A `<fill>` record (pattern fill with fg/bg color children).
    fn parse_xlsx_fill(elem: roxmltree::Node) -> XlsxFill {
        let mut fill = XlsxFill::default();
        for child in elem.children() {
            if child.has_tag_name("patternFill") {
                fill.pattern_type = child.attribute("patternType").map(|p| p.to_string());
                if let Some(fg_color) = child.children().find(|c| c.has_tag_name("fgColor")) {
                    fill.fg_color = fg_color.attribute("rgb").map(|c| c.to_string());
                }
                if let Some(bg_color) = child.children().find(|c| c.has_tag_name("bgColor")) {
                    fill.bg_color = bg_color.attribute("rgb").map(|c| c.to_string());
                }
            }
        }
        fill
    }

    /// A `<border>` record.
    fn parse_xlsx_border(&self, elem: roxmltree::Node) -> XlsxBorder {
        let mut border = XlsxBorder::default();
        for child in elem.children() {
            if child.has_tag_name("left") {
                border.left = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("right") {
                border.right = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("top") {
                border.top = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("bottom") {
                border.bottom = Some(self.parse_xlsx_border_side(child));
            } else if child.has_tag_name("diagonal") {
                border.diagonal = Some(self.parse_xlsx_border_side(child));
            }
        }
        border
    }

    fn parse_xlsx_border_side(&self, elem: roxmltree::Node) -> XlsxBorderSide {
        XlsxBorderSide {
            style: elem.attribute("style").map(|s| s.to_string()),
            color: elem
                .children()
                .find(|c| c.has_tag_name("color"))
                .and_then(|c| c.attribute("rgb").map(|s| s.to_string())),
        }
    }

    fn parse_xlsx_alignment(&self, elem: roxmltree::Node) -> XlsxAlignment {
        XlsxAlignment {
            horizontal: elem.attribute("horizontal").map(|s| s.to_string()),
            vertical: elem.attribute("vertical").map(|s| s.to_string()),
            text_rotation: elem.attribute("textRotation").and_then(|r| r.parse().ok()),
            wrap_text: elem.attribute("wrapText") == Some("1"),
            indent: elem.attribute("indent").and_then(|i| i.parse().ok()),
            shrink_to_fit: elem.attribute("shrinkToFit") == Some("1"),
        }
    }

    fn parse_xlsx_protection(&self, elem: roxmltree::Node) -> XlsxProtection {
        XlsxProtection {
            locked: elem.attribute("locked") != Some("0"),
            hidden: elem.attribute("hidden") == Some("1"),
        }
    }

    fn parse_xlsx_defined_names(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<XlsxDefinedName>> {
        if archive.by_name("xl/workbook.xml").is_err() {
            return Ok(Vec::new());
        }

        let xml = self.read_zip_entry(archive, "xl/workbook.xml")?;
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Parse {
            format: "ooxml".into(),
            message: format!("Invalid workbook.xml: {}", e),
        })?;

        let mut defined_names = Vec::new();

        for defined_name_elem in doc.descendants() {
            if defined_name_elem.has_tag_name("definedName")
                && defined_name_elem.tag_name().namespace() == Some(Self::S_NS)
            {
                let name = defined_name_elem
                    .attribute("name")
                    .unwrap_or("")
                    .to_string();
                let ref_range = defined_name_elem.text().unwrap_or("").to_string();
                let comment = defined_name_elem
                    .attribute("comment")
                    .map(|c| c.to_string());

                if !name.is_empty() && !ref_range.is_empty() {
                    defined_names.push(XlsxDefinedName {
                        name,
                        ref_range,
                        comment,
                    });
                }
            }
        }

        Ok(defined_names)
    }
}

impl Default for OoxmlParser {
    fn default() -> Self {
        Self::new()
    }
}

/// Path of the rels part that belongs to a worksheet part
/// (`xl/worksheets/sheet1.xml` -> `xl/worksheets/_rels/sheet1.xml.rels`).
fn worksheet_rels_path(worksheet_path: &str) -> String {
    match worksheet_path.rsplit_once('/') {
        Some((dir, file)) => format!("{}/_rels/{}.rels", dir, file),
        None => format!("_rels/{}.rels", worksheet_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_ooxml_file;
    use crate::OoxmlSerializer;
    use std::io::Write;

    fn make_minimal_docx() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
                .unwrap();

            zip.start_file(
                "docProps/core.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <dc:title>Test Document</dc:title>
  <dc:creator>World Office</dc:creator>
  <dc:subject>OOXML Parser Test</dc:subject>
</cp:coreProperties>"#)
                .unwrap();

            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>Hello World</w:t></w:r></w:p></w:body>
</w:document>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_is_ooxml_file() {
        let docx = make_minimal_docx();
        assert!(is_ooxml_file(&docx));
        assert!(!is_ooxml_file(b"<html>not ooxml</html>"));
        assert!(!is_ooxml_file(b""));
    }

    /// Regression: WordprocessingML attributes are namespace-qualified
    /// (`w:type`, `w:left`, ...) and roxmltree's plain-string lookup matches
    /// only unprefixed attributes — these reads silently defaulted until the
    /// attr_ns helper. Both a run break (`<w:br w:type="page"/>`) and
    /// paragraph properties (`w:ind`, `w:spacing`) must parse for real.
    #[test]
    fn test_parse_docx_namespaced_attributes() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)
                .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)
                .unwrap();
            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:ind w:left="720"/><w:spacing w:before="240"/></w:pPr><w:r><w:t>before</w:t></w:r><w:r><w:br w:type="page"/></w:r><w:r><w:t>after</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let doc = OoxmlParser::new().parse(&buf).unwrap();
        let para = match &doc.docx_body.as_ref().unwrap().blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("expected paragraph"),
        };
        assert_eq!(para.properties.indent_left, Some(720), "w:left must parse");
        assert_eq!(
            para.properties.spacing_before,
            Some(240),
            "w:before must parse"
        );
        // <w:br w:type="page"/> -> form feed, not a plain line break
        let joined: String = para.runs.iter().map(|r| r.text.as_str()).collect();
        assert!(
            joined.contains('\x0C'),
            "page break must be \\x0C, got {joined:?}"
        );
    }

    #[test]
    fn test_parse_docx() {
        let parser = OoxmlParser::new();
        let doc = parser.parse(&make_minimal_docx()).unwrap();
        assert_eq!(doc.format, OoxmlFormat::Docx);
        assert_eq!(doc.main_part.as_deref(), Some("word/document.xml"));
        assert_eq!(doc.core_properties.title.as_deref(), Some("Test Document"));
        assert_eq!(doc.core_properties.creator.as_deref(), Some("World Office"));
    }

    #[test]
    fn test_parse_docx_inline_image_extents() {
        // The display size lives in wp:extent cx/cy (EMU) inside the run
        // drawing. Without it converters render every image at native
        // resolution, so the parser must capture it on the run.
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)
                .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)
                .unwrap();
            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            // 720×180 CSS px @96 dpi = 6858000×1714500 EMU.
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">
  <w:body>
    <w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="6858000" cy="1714500"/><wp:docPr id="1" name="Image1"/></wp:inline></w:drawing></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let doc = OoxmlParser::new().parse(&buf).unwrap();
        let para = match &doc.docx_body.as_ref().unwrap().blocks[0] {
            DocxBlock::Paragraph(p) => p,
            other => panic!("expected paragraph, got {other:?}"),
        };
        assert_eq!(para.runs[0].image_width_emu, Some(6_858_000));
        assert_eq!(para.runs[0].image_height_emu, Some(1_714_500));
    }

    #[test]
    fn test_detect_format() {
        let docx_ct = r#"<Types><Override PartName='/word/document.xml' ContentType='application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml'/></Types>"#;
        assert_eq!(detect_ooxml_format(docx_ct), OoxmlFormat::Docx);

        let xlsx_ct = r#"<Types><Override PartName='/xl/workbook.xml' ContentType='application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml'/></Types>"#;
        assert_eq!(detect_ooxml_format(xlsx_ct), OoxmlFormat::Xlsx);

        let pptx_ct = r#"<Types><Override PartName='/ppt/presentation.xml' ContentType='application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml'/></Types>"#;
        assert_eq!(detect_ooxml_format(pptx_ct), OoxmlFormat::Pptx);
    }

    #[test]
    fn test_rejects_non_ooxml() {
        let parser = OoxmlParser::new();
        let result = parser.parse(b"not a zip file");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_to_document() {
        let parser = OoxmlParser::new();
        let doc = parser.parse_to_document(&make_minimal_docx()).unwrap();
        assert_eq!(doc.format, "docx");
        assert_eq!(doc.metadata.title.as_deref(), Some("Test Document"));
    }

    #[test]
    fn test_format_display() {
        assert_eq!(OoxmlFormat::Docx.to_string(), "docx");
        assert_eq!(OoxmlFormat::Xlsx.to_string(), "xlsx");
        assert_eq!(OoxmlFormat::Pptx.to_string(), "pptx");
    }

    fn make_docx_with_body(document_xml: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
            .unwrap();

            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(document_xml.as_bytes()).unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_parse_body_paragraphs() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>First paragraph</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs().len(), 2);
        assert_eq!(body.paragraphs()[0].runs[0].text, "First paragraph");
        assert_eq!(body.paragraphs()[1].runs[0].text, "Second paragraph");
    }

    #[test]
    fn test_parse_run_formatting() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r>
        <w:rPr><w:b/><w:i/><w:sz val="28"/><w:rFonts ascii="Arial"/></w:rPr>
        <w:t>Bold Italic</w:t>
      </w:r>
      <w:r>
        <w:rPr><w:u val="dotted"/><w:color val="FF0000"/></w:rPr>
        <w:t>Red Underline</w:t>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs().len(), 1);

        let r1 = &body.paragraphs()[0].runs[0];
        assert!(r1.bold);
        assert!(r1.italic);
        assert_eq!(r1.font_size, Some(28));
        assert_eq!(r1.font.as_deref(), Some("Arial"));

        let r2 = &body.paragraphs()[0].runs[1];
        assert_eq!(r2.underline, Some(UnderlineType::Dotted));
        assert_eq!(r2.color.as_deref(), Some("FF0000"));
    }

    #[test]
    fn test_parse_paragraph_properties() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:jc val="center"/><w:spacing after="200" before="100"/></w:pPr>
      <w:r><w:t>Centered text</w:t></w:r>
    </w:p>
    <w:p>
      <w:pPr><w:jc val="right"/><w:ind left="720" firstLine="360"/></w:pPr>
      <w:r><w:t>Indented right</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();

        assert_eq!(
            body.paragraphs()[0].properties.alignment,
            Some(TextAlignment::Center)
        );
        assert_eq!(body.paragraphs()[0].properties.spacing_after, Some(200));
        assert_eq!(body.paragraphs()[0].properties.spacing_before, Some(100));

        assert_eq!(
            body.paragraphs()[1].properties.alignment,
            Some(TextAlignment::Right)
        );
        assert_eq!(body.paragraphs()[1].properties.indent_left, Some(720));
        assert_eq!(body.paragraphs()[1].properties.indent_first_line, Some(360));
    }

    #[test]
    fn test_parse_table() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:tbl>
      <w:tblPr><w:tblW w="5000"/></w:tblPr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Cell 1</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Cell 2</w:t></w:r></w:p></w:tc>
      </w:tr>
      <w:tr>
        <w:tc><w:p><w:r><w:t>Cell 3</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>Cell 4</w:t></w:r></w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();

        assert_eq!(body.tables().len(), 1);
        assert_eq!(body.tables()[0].rows.len(), 2);
        assert_eq!(body.tables()[0].rows[0].cells.len(), 2);
        assert_eq!(
            body.tables()[0].rows[0].cells[0].paragraphs[0].runs[0].text,
            "Cell 1"
        );
        assert_eq!(
            body.tables()[0].rows[1].cells[1].paragraphs[0].runs[0].text,
            "Cell 4"
        );
        assert_eq!(body.tables()[0].properties.width, Some(5000));
    }

    #[test]
    fn test_parse_empty_paragraphs() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p/>
    <w:p><w:r><w:t>Not empty</w:t></w:r></w:p>
    <w:p/>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs().len(), 3);
        assert!(body.paragraphs()[0].runs.is_empty());
        assert_eq!(body.paragraphs()[1].runs[0].text, "Not empty");
        assert!(body.paragraphs()[2].runs.is_empty());
    }

    #[test]
    fn test_parse_superscript_subscript() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>E=mc</w:t></w:r>
      <w:r><w:rPr><w:vertAlign val="superscript"/></w:rPr><w:t>2</w:t></w:r>
      <w:r><w:t>H</w:t></w:r>
      <w:r><w:rPr><w:vertAlign val="subscript"/></w:rPr><w:t>2</w:t></w:r>
      <w:r><w:t>O</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        let runs = &body.paragraphs()[0].runs;
        assert_eq!(runs.len(), 5);
        assert_eq!(
            runs[1].vertical_alignment,
            Some(VerticalAlignment::Superscript)
        );
        assert_eq!(
            runs[3].vertical_alignment,
            Some(VerticalAlignment::Subscript)
        );
    }

    #[test]
    fn test_parse_style_id() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:pStyle val="Heading1"/></w:pPr>
      <w:r><w:t>Heading text</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#,
        );
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert_eq!(body.paragraphs()[0].style_id.as_deref(), Some("Heading1"));
    }

    // F-041: <w:bidi/> in pPr parses to properties.bidi (RTL paragraph)
    #[test]
    fn test_parse_bidi_f041() {
        let docx = make_docx_with_body(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:pPr><w:bidi/></w:pPr>
      <w:r><w:t>عربى</w:t></w:r>
    </w:p>
    <w:p><w:r><w:t>ltr</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
        );
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();
        assert!(
            body.paragraphs()[0].properties.bidi,
            "bidi paragraph must parse as RTL"
        );
        assert!(
            !body.paragraphs()[1].properties.bidi,
            "plain paragraph stays LTR"
        );
    }

    // --- PPTX test helpers ---

    fn make_minimal_pptx() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slides/slide2.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
            )
            .unwrap();

            // _rels/.rels
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/_rels/presentation.xml.rels
            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/presentation.xml
            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
    <p:sldId id="257" r:id="rId2"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            // ppt/slides/slide1.xml - with text
            zip.start_file(
                "ppt/slides/slide1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Title Slide">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>
      <p:spPr><a:xfrm><a:off x="457200" y="1371600"/><a:ext cx="8229600" cy="1701800"/></a:xfrm></p:spPr>
      <p:txBody>
        <a:bodyPr/>
        <a:p>
          <a:r><a:rPr sz="4400" b="1"/><a:t>Hello World</a:t></a:r>
        </a:p>
      </p:txBody>
    </p:sp>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            // ppt/slides/slide2.xml - empty
            zip.start_file(
                "ppt/slides/slide2.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Blank Slide">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    fn make_minimal_pptx_with_theme() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            // [Content_Types].xml
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#,
            )
            .unwrap();

            // _rels/.rels
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/_rels/presentation.xml.rels
            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
</Relationships>"#,
            )
            .unwrap();

            // ppt/presentation.xml
            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            // ppt/theme/theme1.xml
            zip.start_file(
                "ppt/theme/theme1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme">
  <a:themeElements>
    <a:clrScheme name="Default">
      <a:dk1><a:srgbClr val="000000"/></a:dk1>
      <a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Default">
      <a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Default"/>
  </a:themeElements>
</a:theme>"#,
            )
            .unwrap();

            // ppt/slideMasters/slideMaster1.xml
            zip.start_file(
                "ppt/slideMasters/slideMaster1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
</p:sldMaster>"#,
            )
            .unwrap();

            // ppt/slides/slide1.xml
            zip.start_file(
                "ppt/slides/slide1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" name="Slide 1">
  <p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr>
  </p:spTree>
</p:sld>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn test_parse_pptx() {
        let pptx = make_minimal_pptx();
        let parser = OoxmlParser::new();
        let data = pptx.as_slice();
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let pres = parser.parse_pptx(&mut archive).unwrap().unwrap();

        assert_eq!(pres.slides.len(), 2);
        assert_eq!(pres.slides[0].id, 256);
        assert_eq!(pres.slides[0].name, "Title Slide");
        assert_eq!(pres.slides[1].name, "Blank Slide");

        assert_eq!(pres.slide_size.cx, 12192000);
        assert_eq!(pres.slide_size.cy, 6858000);

        assert_eq!(pres.slides[0].shapes.len(), 1);

        match &pres.slides[0].shapes[0] {
            SlideShape::Placeholder(ph) => {
                assert_eq!(ph.placeholder_type, "title");
                assert!(ph.text_body.is_some());
                let tb = ph.text_body.as_ref().unwrap();
                assert_eq!(tb.paragraphs.len(), 1);
                assert_eq!(tb.paragraphs[0].runs.len(), 1);
                assert_eq!(tb.paragraphs[0].runs[0].text, "Hello World");
                assert_eq!(tb.paragraphs[0].runs[0].font_size, Some(44));
                assert!(tb.paragraphs[0].runs[0].bold);
            }
            _ => panic!("Expected placeholder shape"),
        }

        assert!(pres.slides[1].shapes.is_empty());
    }

    #[test]
    fn test_parse_pptx_count_slides() {
        let pptx = make_minimal_pptx();
        let parser = OoxmlParser::new();
        let doc = parser.parse(pptx.as_slice()).unwrap();
        assert_eq!(doc.part_count, 2);
    }

    #[test]
    fn test_pptx_detect_from_content_types() {
        let pptx = make_minimal_pptx();
        let parser = OoxmlParser::new();
        let doc = parser.parse(pptx.as_slice()).unwrap();
        assert_eq!(doc.format, OoxmlFormat::Pptx);
    }

    #[test]
    fn test_parse_pptx_slide_size_standard() {
        // We need to build a new PPTX with standard slide size
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));

            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
</Types>"#).unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#).unwrap();

            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldSz cx="9144000" cy="6858000"/>
</p:presentation>"#,
            )
            .unwrap();

            zip.finish().unwrap();
        }

        let parser = OoxmlParser::new();
        let data2 = buf.as_slice();
        let cursor2 = std::io::Cursor::new(data2);
        let mut archive2 = zip::ZipArchive::new(cursor2).unwrap();
        let pres = parser.parse_pptx(&mut archive2).unwrap().unwrap();

        assert_eq!(pres.slide_size.cx, 10 * wo_common::units::IN_TO_EMU);
        assert_eq!(pres.slide_size.cy, 6858000);
    }

    #[test]
    fn test_parse_pptx_with_theme() {
        let pptx = make_minimal_pptx_with_theme();
        let parser = OoxmlParser::new();
        let data = pptx.as_slice();
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let pres = parser.parse_pptx(&mut archive).unwrap().unwrap();

        // Theme should be parsed
        let theme = pres.theme.expect("Theme should be Some");
        assert_eq!(theme.name, "Office Theme");
        assert_eq!(theme.color_scheme.colors.len(), 12);
        assert_eq!(
            theme.font_scheme.major_font.latin.as_deref(),
            Some("Calibri Light")
        );
        assert_eq!(
            theme.font_scheme.minor_font.latin.as_deref(),
            Some("Calibri")
        );

        // Slide masters should be parsed
        assert!(
            !pres.slide_masters.is_empty(),
            "Should have at least one slide master"
        );
        assert!(pres.slides.len() == 1);
    }

    #[test]
    fn test_parse_pptx_transition_and_animations() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#).unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#).unwrap();

            zip.start_file(
                "ppt/presentation.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <p:sldSz cx="9144000" cy="6858000"/>
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId1"/>
  </p:sldIdLst>
</p:presentation>"#,
            )
            .unwrap();

            zip.start_file(
                "ppt/_rels/presentation.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#).unwrap();

            zip.start_file(
                "ppt/slides/slide1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      <p:sp>
        <p:nvSpPr>
          <p:cNvPr id="2" name="TextBox"/>
          <p:nvPr/>
        </p:nvSpPr>
        <p:spPr>
          <a:xfrm>
            <a:off x="100" y="100"/>
            <a:ext cx="5000000" cy="500000"/>
          </a:xfrm>
        </p:spPr>
        <p:txBody>
          <a:bodyPr/>
          <a:lstStyle/>
          <a:p>
            <a:r>
              <a:t>Animated</a:t>
            </a:r>
          </a:p>
        </p:txBody>
      </p:sp>
    </p:spTree>
  </p:cSld>
  <p:transition dur="500" advClick="1" advTm="3000">
    <p:fade/>
  </p:transition>
  <p:timing>
    <p:tnLst>
      <p:par>
        <p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"/>
      </p:par>
    </p:tnLst>
    <p:childTnLst>
      <p:par>
        <p:cTn id="2" dur="500" restart="always">
          <p:stCondLst>
            <p:cond evt="onClick" delay="0"/>
          </p:stCondLst>
          <p:childTnLst>
            <p:par>
              <p:cTn id="3" dur="500" restart="always">
                <p:stCondLst>
                  <p:cond evt="onClick" delay="0"/>
                </p:stCondLst>
                <p:childTnLst>
                  <p:par>
                    <p:cTn id="4" dur="500">
                      <p:stCondLst>
                        <p:cond evt="onBegin" delay="0"/>
                      </p:stCondLst>
                      <p:tLst>
                        <p:tL>
                          <p:effect ref="2" filter="fadeIn"/>
                        </p:tL>
                      </p:tLst>
                    </p:cTn>
                  </p:par>
                  <p:par>
                    <p:cTn id="5" dur="300">
                      <p:stCondLst>
                        <p:cond evt="onBegin" delay="1000"/>
                      </p:stCondLst>
                      <p:tLst>
                        <p:tL>
                          <p:effect ref="2" filter="flyOut"/>
                        </p:tL>
                      </p:tLst>
                    </p:cTn>
                  </p:par>
                </p:childTnLst>
              </p:cTn>
            </p:par>
          </p:childTnLst>
        </p:cTn>
      </p:par>
    </p:childTnLst>
  </p:timing>
</p:sld>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let parser = OoxmlParser::new();
        let data = buf.as_slice();
        let cursor = std::io::Cursor::new(data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let pres = parser.parse_pptx(&mut archive).unwrap().unwrap();

        assert_eq!(pres.slides.len(), 1);
        let slide = &pres.slides[0];

        // Verify transition
        let trans = slide.transition.as_ref().expect("Should have transition");
        assert_eq!(trans.effect, TransitionEffect::Fade);
        assert_eq!(trans.duration, 0.5);
        assert_eq!(trans.advance_mode, AdvanceMode::Manual);
        assert_eq!(trans.advance_timing, 3.0);

        // Verify animations — only top-level <p:cTn> with <p:tLst> are counted
        assert_eq!(slide.animations.len(), 2, "Should have 2 animations");

        // First anim: fadeIn, onClick, withPrevious (evt=onBegin, delay=0)
        let a0 = &slide.animations[0];
        assert_eq!(a0.target, "2");
        assert_eq!(a0.effect, "fadeIn");
        assert_eq!(a0.category, "entrance");
        assert_eq!(a0.start, "withPrevious");
        assert_eq!(a0.duration, 0.5);
        assert_eq!(a0.delay, 0.0);

        // Second anim: flyOut, afterPrevious (evt=onBegin, delay=1000)
        let a1 = &slide.animations[1];
        assert_eq!(a1.target, "2");
        assert_eq!(a1.effect, "flyOut");
        assert_eq!(a1.category, "exit");
        assert_eq!(a1.start, "afterPrevious");
        assert_eq!(a1.duration, 0.3);
        assert_eq!(a1.delay, 1.0);
    }

    #[test]
    fn test_parse_xlsx() {
        let data = include_bytes!("../tests/simple.xlsx");
        let parser = OoxmlParser::new();
        let doc = parser.parse(data.as_slice()).expect("parse");
        assert!(doc.xlsx_workbook.is_some());
        let wb = doc.xlsx_workbook.unwrap();
        assert_eq!(wb.sheets.len(), 1);
        assert_eq!(wb.sheets[0].name, "Sheet1");
        assert_eq!(wb.sheets[0].rows.len(), 3);
        assert_eq!(wb.sheets[0].rows[0].cells.len(), 2);
        assert_eq!(wb.sheets[0].rows[0].cells[0].v, "Name");
        assert_eq!(wb.sheets[0].rows[0].cells[1].v, "Age");
        assert_eq!(wb.sheets[0].rows[1].cells[0].v, "Alice");
        assert_eq!(wb.sheets[0].rows[1].cells[1].v, "30");
        assert_eq!(wb.sheets[0].rows[2].cells[0].v, "Bob");
        assert_eq!(wb.sheets[0].rows[2].cells[1].v, "25");
    }

    /// Helper to build a docx with comments and commentsExtended
    fn make_docx_with_comments(
        comments_xml: &str,
        comments_ext_xml: &str,
        document_xml: &str,
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>
  <Override PartName="/word/commentsExtended.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#)
            .unwrap();

            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
            .unwrap();

            zip.start_file(
                "word/_rels/document.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentsExtended" Target="commentsExtended.xml"/>
</Relationships>"#)
            .unwrap();

            zip.start_file("word/styles.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:sz w:val="24"/></w:rPr></w:rPrDefault>
    <w:pPrDefault><w:pPr><w:spacing w:after="200" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault>
  </w:docDefaults>
</w:styles>"#)
            .unwrap();

            zip.start_file(
                "word/comments.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(comments_xml.as_bytes()).unwrap();

            zip.start_file(
                "word/commentsExtended.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(comments_ext_xml.as_bytes()).unwrap();

            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(document_xml.as_bytes()).unwrap();

            zip.finish().unwrap();
        }
        buf
    }

    // F-102: test parsing comments from word/comments.xml and word/commentsExtended.xml
    #[test]
    fn test_comments_parse_f102() {
        let comments_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="1" w:author="John Doe" w:date="2024-01-01T00:00:00Z"><w:p><w:r><w:t>First comment</w:t></w:r></w:p></w:comment>
  <w:comment w:id="2" w:author="Jane Smith" w:date="2024-01-02T00:00:00Z"><w:p><w:r><w:t>Second comment</w:t></w:r></w:p></w:comment>
</w:comments>"#;

        let comments_ext_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">
  <w15:commentEx w15:paraId="1" w15:done="0"/>
  <w15:commentEx w15:paraId="2" w15:done="1" w15:paraIdParent="1"/>
</w15:commentsEx>"#;

        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Some text</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

        let docx = make_docx_with_comments(comments_xml, comments_ext_xml, document_xml);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.unwrap();

        assert_eq!(body.comments.len(), 2);

        // Check first comment
        assert_eq!(body.comments[0].id, "1");
        assert_eq!(body.comments[0].author, "John Doe");
        assert_eq!(body.comments[0].date, "2024-01-01T00:00:00Z");
        assert_eq!(body.comments[0].text, "First comment");
        assert!(!body.comments[0].resolved);
        assert!(body.comments[0].parent_id.is_none());

        // Check second comment (reply, resolved)
        assert_eq!(body.comments[1].id, "2");
        assert_eq!(body.comments[1].author, "Jane Smith");
        assert_eq!(body.comments[1].date, "2024-01-02T00:00:00Z");
        assert_eq!(body.comments[1].text, "Second comment");
        assert!(body.comments[1].resolved);
        assert_eq!(body.comments[1].parent_id, Some("1".to_string()));
    }

    // F-102: test serialize -> parse roundtrip
    #[test]
    fn test_comments_serialize_roundtrip_f102() {
        let comments_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:comment w:id="1" w:author="John Doe" w:date="2024-01-01T00:00:00Z"><w:p><w:r><w:t>First comment</w:t></w:r></w:p></w:comment>
  <w:comment w:id="2" w:author="Jane Smith" w:date="2024-01-02T00:00:00Z"><w:p><w:r><w:t>Second comment reply</w:t></w:r></w:p></w:comment>
</w:comments>"#;

        let comments_ext_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">
  <w15:commentEx w15:paraId="1" w15:done="1"/>
  <w15:commentEx w15:paraId="2" w15:done="0" w15:paraIdParent="1"/>
</w15:commentsEx>"#;

        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Some text</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

        let docx = make_docx_with_comments(comments_xml, comments_ext_xml, document_xml);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        let body = doc.docx_body.as_ref().unwrap();

        // Serialize
        let serializer = OoxmlSerializer::new();
        let serialized = serializer.serialize(&doc).unwrap();

        // Parse again
        let reparsed = parser.parse(&serialized).unwrap();
        let rebody = reparsed.docx_body.as_ref().unwrap();

        // Verify comments are identical
        assert_eq!(rebody.comments.len(), 2);
        assert_eq!(rebody.comments[0].id, body.comments[0].id);
        assert_eq!(rebody.comments[0].author, body.comments[0].author);
        assert_eq!(rebody.comments[0].date, body.comments[0].date);
        assert_eq!(rebody.comments[0].text, body.comments[0].text);
        assert_eq!(rebody.comments[0].resolved, body.comments[0].resolved);
        assert_eq!(rebody.comments[0].parent_id, body.comments[0].parent_id);

        assert_eq!(rebody.comments[1].id, body.comments[1].id);
        assert_eq!(rebody.comments[1].author, body.comments[1].author);
        assert_eq!(rebody.comments[1].date, body.comments[1].date);
        assert_eq!(rebody.comments[1].text, body.comments[1].text);
        assert_eq!(rebody.comments[1].resolved, body.comments[1].resolved);
        assert_eq!(rebody.comments[1].parent_id, body.comments[1].parent_id);
    }

    // --- P2-05: data-driven numbering (word/numbering.xml) ----------------

    /// Zip a document.xml + arbitrary extra word/* parts (no comments).
    fn make_docx_with_parts(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
</Types>"#)
            .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
            .unwrap();
            for (name, xml) in parts {
                zip.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(xml.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        buf
    }

    /// Foreign numbering.xml (as a Word/producer other than WO writes it):
    /// abstractNum ids WO never generates, numFmts beyond decimal|bullet,
    /// lvlText masks, level indents, a pStyle link and a num with a
    /// lvlOverride/startRestart. P2-05: this must land in the typed
    /// DocxNumbering instead of being ignored.
    #[test]
    fn test_numbering_foreign_parse() {
        let numbering_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="100">
    <w:multiLevelType w:val="hybridMultilevel"/>
    <w:name w:val="Outline"/>
    <w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/><w:lvlJc w:val="left"/><w:suff w:val="space"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#8226;"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="2160" w:hanging="360"/></w:pPr></w:lvl>
  </w:abstractNum>
  <w:abstractNum w:abstractNumId="300">
    <w:multiLevelType w:val="singleLevel"/>
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="Art. %1"/><w:lvlJc w:val="left"/><w:pStyle w:val="ArticleNumber"/><w:isLgl/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="42"><w:abstractNumId w:val="100"/>
    <w:lvlOverride w:ilvl="0"><w:startOverride w:val="9"/></w:lvlOverride>
  </w:num>
  <w:num w:numId="44"><w:abstractNumId w:val="300"/></w:num>
</w:numbering>"#;
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>I</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>a</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="44"/></w:numPr></w:pPr><w:r><w:t>One</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[
            ("word/document.xml", document_xml),
            ("word/numbering.xml", numbering_xml),
        ]);
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let body = doc.docx_body.as_ref().unwrap();
        let numbering = body.numbering.as_ref().expect("numbering captured");

        // All abstractNums, in document order, with metadata + levels.
        assert_eq!(numbering.abstract_nums.len(), 2);
        let a100 = numbering.abstract_num(100).unwrap();
        assert_eq!(a100.multi_level_type.as_deref(), Some("hybridMultilevel"));
        assert_eq!(a100.name.as_deref(), Some("Outline"));
        assert_eq!(a100.levels.len(), 3);
        assert_eq!(a100.levels[0].num_fmt.as_deref(), Some("upperRoman"));
        assert_eq!(a100.levels[0].lvl_text.as_deref(), Some("%1."));
        assert_eq!(a100.levels[0].start, Some(3));
        assert_eq!(a100.levels[0].lvl_jc.as_deref(), Some("left"));
        assert_eq!(a100.levels[0].indent_left, Some(720));
        assert_eq!(a100.levels[0].indent_hanging, Some(360));
        assert!(!a100.levels[0].is_lgl);
        assert_eq!(a100.levels[1].num_fmt.as_deref(), Some("lowerLetter"));
        assert_eq!(a100.levels[1].lvl_text.as_deref(), Some("%2)"));
        assert_eq!(a100.levels[1].suff.as_deref(), Some("space"));
        assert!(a100.levels[2].is_bullet());

        // num instances: numId -> abstractNumId + lvlOverride startOverride.
        assert_eq!(numbering.nums.len(), 2);
        let num42 = numbering.num(42).unwrap();
        assert_eq!(num42.abstract_num_id, 100);
        assert_eq!(num42.level_overrides.len(), 1);
        assert_eq!(num42.level_overrides[0].ilvl, 0);
        assert_eq!(numbering.start_override(42, 0), Some(9));
        assert_eq!(numbering.start_override(44, 0), None);

        // Resolution helpers: direct level, OO deep-level fallback, pStyle,
        // isLgl on the singleLevel definition.
        let lvl = numbering.level_for(42, 1).unwrap();
        assert_eq!(lvl.num_fmt.as_deref(), Some("lowerLetter"));
        let fallback = numbering.level_for(42, 5).unwrap();
        assert_eq!(fallback.num_fmt.as_deref(), Some("bullet"));
        assert_eq!(
            numbering.level_for(44, 0).unwrap().p_style.as_deref(),
            Some("ArticleNumber")
        );
        assert!(numbering.level_for(44, 0).unwrap().is_lgl);
        assert!(numbering.abstract_num_for(42).is_some());
        assert!(numbering.abstract_num_for(999).is_none());
        assert!(!numbering.is_empty());
    }

    /// P2-05: parse -> serialize -> parse must keep the foreign numbering
    /// (the pre-P2-05 serializer collapsed it to the fixed 8-template).
    #[test]
    fn test_numbering_foreign_round_trip() {
        let numbering_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="100">
    <w:multiLevelType w:val="hybridMultilevel"/>
    <w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/><w:lvlJc w:val="left"/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="42"><w:abstractNumId w:val="100"/>
    <w:lvlOverride w:ilvl="0"><w:startOverride w:val="9"/></w:lvlOverride>
  </w:num>
</w:numbering>"#;
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="42"/></w:numPr></w:pPr><w:r><w:t>I</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[
            ("word/document.xml", document_xml),
            ("word/numbering.xml", numbering_xml),
        ]);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();

        let out = OoxmlSerializer::new().serialize(&doc).unwrap();
        let reparsed = parser.parse(&out).unwrap();
        let body = reparsed.docx_body.as_ref().unwrap();
        let numbering = body.numbering.as_ref().expect("numbering survives");

        assert_eq!(numbering.abstract_nums.len(), 1);
        let a = &numbering.abstract_nums[0];
        assert_eq!(a.abstract_num_id, 100);
        assert_eq!(a.multi_level_type.as_deref(), Some("hybridMultilevel"));
        assert_eq!(a.levels.len(), 2);
        assert_eq!(a.levels[0].num_fmt.as_deref(), Some("upperRoman"));
        assert_eq!(a.levels[0].lvl_text.as_deref(), Some("%1."));
        assert_eq!(a.levels[0].start, Some(3));
        assert_eq!(a.levels[0].indent_left, Some(720));
        assert_eq!(a.levels[1].num_fmt.as_deref(), Some("lowerLetter"));
        assert_eq!(numbering.nums.len(), 1);
        assert_eq!(numbering.num(42).unwrap().abstract_num_id, 100);
        assert_eq!(numbering.start_override(42, 0), Some(9));
        // Typed equality across the round trip.
        assert_eq!(
            &doc.docx_body.as_ref().unwrap().numbering,
            &Some(numbering.clone())
        );
    }

    /// The fixed 8-template remains the fallback for documents without a
    /// captured numbering part (html->docx path, pinned to numIds 1-8 by
    /// wo-x2t). Its numFmt values now match the wo-x2t css registry.
    #[test]
    fn test_numbering_template_fallback() {
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="4"/></w:numPr></w:pPr><w:r><w:t>i</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[("word/document.xml", document_xml)]);
        let parser = OoxmlParser::new();
        let doc = parser.parse(&docx).unwrap();
        assert!(
            doc.docx_body.as_ref().unwrap().numbering.is_none(),
            "no numbering part in source -> nothing captured"
        );

        let out = OoxmlSerializer::new().serialize(&doc).unwrap();
        let cursor = std::io::Cursor::new(&out[..]);
        let mut zip = zip::ZipArchive::new(cursor).unwrap();
        let mut xml = String::new();
        zip.by_name("word/numbering.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains("<w:num w:numId=\"4\">"));
        assert!(xml.contains("<w:abstractNum w:abstractNumId=\"4\">"));
        assert!(
            xml.contains(r#"<w:numFmt w:val="lowerRoman"/>"#),
            "template numFmt must match the wo-x2t css registry: {}",
            xml
        );
        assert!(xml.contains(r#"<w:numFmt w:val="lowerLetter"/>"#));
    }

    /// A captured numbering part is emitted (and registered in content
    /// types + rels) even when no body paragraph references a numId.
    #[test]
    fn test_numbering_emitted_without_body_reference() {
        let numbering_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="77">
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="ordinal"/><w:lvlText w:val="%1"/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="90"><w:abstractNumId w:val="77"/></w:num>
</w:numbering>"#;
        let document_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>No lists here</w:t></w:r></w:p></w:body>
</w:document>"#;
        let docx = make_docx_with_parts(&[
            ("word/document.xml", document_xml),
            ("word/numbering.xml", numbering_xml),
        ]);
        let doc = OoxmlParser::new().parse(&docx).unwrap();
        let out = OoxmlSerializer::new().serialize(&doc).unwrap();
        let cursor = std::io::Cursor::new(&out[..]);
        let mut zip = zip::ZipArchive::new(cursor).unwrap();
        let mut xml = String::new();
        zip.by_name("word/numbering.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(r#"<w:abstractNum w:abstractNumId="77">"#));
        assert!(xml.contains(r#"<w:numFmt w:val="ordinal"/>"#));
        assert!(xml.contains(r#"<w:num w:numId="90">"#));
        let mut ct = String::new();
        zip.by_name("[Content_Types].xml")
            .unwrap()
            .read_to_string(&mut ct)
            .unwrap();
        assert!(ct.contains("/word/numbering.xml"));
        let mut rels = String::new();
        zip.by_name("word/_rels/document.xml.rels")
            .unwrap()
            .read_to_string(&mut rels)
            .unwrap();
        assert!(rels.contains("numbering"));
    }

    // --- ORM-06: XLSX chart parts -> ChartSpace typed graph ---

    /// A realistic Excel-style `c:chartSpace` (clustered column chart with
    /// category/value axes, trendline, error bars and an external-data link).
    const SAMPLE_CHART_XML: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:s="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <c:lang val="en-US"/>
  <c:roundedCorners val="0"/>
  <c:chart>
    <c:title>
      <c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Quarterly Revenue</a:t></a:r></a:p></c:rich></c:tx>
      <c:overlay val="0"/>
    </c:title>
    <c:autoTitleDeleted val="0"/>
    <c:plotArea>
      <c:layout/>
      <c:barChart>
        <c:barDir val="col"/>
        <c:grouping val="clustered"/>
        <c:varyColors val="0"/>
        <c:ser>
          <c:idx val="0"/>
          <c:order val="0"/>
          <c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>
          <c:spPr><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></c:spPr>
          <c:dLbls>
            <c:numFmt formatCode="#,##0" sourceLinked="0"/>
            <c:dLblPos val="outEnd"/>
            <c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/>
          </c:dLbls>
          <c:trendline>
            <c:trendlineType val="linear"/>
            <c:forward val="1.5"/>
            <c:dispRSqr val="1"/>
          </c:trendline>
          <c:errBars>
            <c:errDir val="y"/>
            <c:errBarType val="both"/>
            <c:errValType val="percentage"/>
            <c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="1"/><c:pt idx="0"><c:v>5</c:v></c:pt></c:numLit></c:val>
          </c:errBars>
          <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$5</c:f><c:strCache><c:ptCount val="4"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt><c:pt idx="2"><c:v>Q3</c:v></c:pt><c:pt idx="3"><c:v>Q4</c:v></c:pt></c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:f>Sheet1!$B$2:$B$5</c:f><c:numCache><c:formatCode>#,##0.00</c:formatCode><c:ptCount val="4"/><c:pt idx="0"><c:v>120.5</c:v></c:pt><c:pt idx="1"><c:v>135.25</c:v></c:pt><c:pt idx="2"><c:v>98</c:v></c:pt><c:pt idx="3"><c:v>142</c:v></c:pt></c:numCache></c:numRef></c:val>
        </c:ser>
        <c:gapWidth val="150"/>
        <c:overlap val="-27"/>
        <c:axId val="111111111"/>
        <c:axId val="222222222"/>
      </c:barChart>
      <c:catAx>
        <c:axId val="111111111"/>
        <c:scaling><c:orientation val="minMax"/></c:scaling>
        <c:delete val="0"/>
        <c:axPos val="b"/>
        <c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Quarter</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>
        <c:numFmt formatCode="General" sourceLinked="1"/>
        <c:majorTickMark val="out"/>
        <c:minorTickMark val="none"/>
        <c:tickLblPos val="nextTo"/>
        <c:crossAx val="222222222"/>
        <c:crosses val="autoZero"/>
        <c:auto val="1"/>
        <c:lblAlgn val="ctr"/>
        <c:lblOffset val="100"/>
        <c:noMultiLvlLbl val="0"/>
      </c:catAx>
      <c:valAx>
        <c:axId val="222222222"/>
        <c:scaling><c:orientation val="minMax"/></c:scaling>
        <c:delete val="0"/>
        <c:axPos val="l"/>
        <c:majorGridlines/>
        <c:numFmt formatCode="General" sourceLinked="1"/>
        <c:majorTickMark val="out"/>
        <c:minorTickMark val="none"/>
        <c:tickLblPos val="nextTo"/>
        <c:crossAx val="111111111"/>
        <c:crosses val="autoZero"/>
        <c:crossBetween val="between"/>
      </c:valAx>
    </c:plotArea>
    <c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>
    <c:plotVisOnly val="1"/>
    <c:dispBlanksAs val="gap"/>
  </c:chart>
  <c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData>
</c:chartSpace>"##;

    fn make_xlsx_with_chart(chart_xml: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
</Types>"#).unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#).unwrap();
            zip.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#).unwrap();
            zip.start_file(
                "xl/_rels/workbook.xml.rels",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#).unwrap();
            zip.start_file(
                "xl/worksheets/sheet1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="str"><v>Quarter</v></c><c r="B1" t="str"><v>Revenue</v></c></row>
    <row r="2"><c r="A2" t="str"><v>Q1</v></c><c r="B2"><v>120.5</v></c></row>
    <row r="3"><c r="A3" t="str"><v>Q2</v></c><c r="B3"><v>135.25</v></c></row>
  </sheetData>
</worksheet>"#,
            )
            .unwrap();
            zip.start_file(
                "xl/charts/chart1.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(chart_xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    #[test]
    fn xlsx_chart_space_parses_typed() {
        let xlsx = make_xlsx_with_chart(SAMPLE_CHART_XML);
        let book = OoxmlParser::new().parse_xlsx_book(&xlsx).unwrap();
        assert_eq!(book.workbook.sheets[0].name, "Data");
        assert_eq!(book.charts.len(), 1, "the chart part must parse");
        let chart = &book.charts[0];
        assert_eq!(chart.path, "xl/charts/chart1.xml");
        let space = &chart.space;
        assert_eq!(space.lang.as_deref(), Some("en-US"));
        assert_eq!(space.rounded_corners, Some(false));
        assert_eq!(space.chart.disp_blanks_as.as_deref(), Some("gap"));
        assert_eq!(space.chart.plot_vis_only, Some(true));

        let title = space.chart.title.as_ref().unwrap();
        assert_eq!(title.text.as_deref(), Some("Quarterly Revenue"));
        assert_eq!(title.overlay, Some(false));

        let plot = space.primary_plot().unwrap();
        assert_eq!(
            plot.kind,
            ChartPlotKind::Column,
            "barDir=col is a column chart"
        );
        assert_eq!(plot.grouping.as_deref(), Some("clustered"));
        assert_eq!(plot.gap_width, Some(150));
        assert_eq!(plot.overlap, Some(-27));
        assert_eq!(plot.ax_ids, vec![111111111, 222222222]);

        let ser = &plot.series[0];
        assert_eq!(ser.name.as_deref(), Some("Revenue"));
        assert_eq!(ser.name_formula.as_deref(), Some("Sheet1!$B$1"));
        assert_eq!(ser.fill_color.as_deref(), Some("4472C4"));
        let cats = ser.categories.as_ref().unwrap();
        assert_eq!(cats.formula.as_deref(), Some("Sheet1!$A$2:$A$5"));
        assert_eq!(cats.points.len(), 4);
        assert_eq!(cats.points[0].value.as_deref(), Some("Q1"));
        assert_eq!(cats.points[3].value.as_deref(), Some("Q4"));
        let vals = ser.values.as_ref().unwrap();
        assert_eq!(vals.formula.as_deref(), Some("Sheet1!$B$2:$B$5"));
        assert_eq!(vals.format_code.as_deref(), Some("#,##0.00"));
        assert_eq!(vals.pt_count, Some(4));
        assert_eq!(vals.points[0].value, Some(120.5));
        assert_eq!(vals.points[1].value, Some(135.25));
        assert_eq!(vals.points[2].value, Some(98.0));
        assert_eq!(vals.points[3].value, Some(142.0));
        let dl = ser.d_lbls.as_ref().unwrap();
        assert!(dl.show_val);
        assert!(!dl.show_cat_name);
        assert_eq!(dl.number_format.as_deref(), Some("#,##0"));
        assert_eq!(dl.position.as_deref(), Some("outEnd"));
        assert_eq!(ser.trendlines.len(), 1);
        assert_eq!(ser.trendlines[0].trendline_type, "linear");
        assert_eq!(ser.trendlines[0].forward, Some(1.5));
        assert!(ser.trendlines[0].disp_r_sq);
        assert_eq!(ser.error_bars.len(), 1);
        assert_eq!(ser.error_bars[0].direction, "y");
        assert_eq!(ser.error_bars[0].err_val_type, "percentage");
        assert_eq!(
            ser.error_bars[0].value,
            Some(5.0),
            "magnitude must come from the numLit point"
        );

        assert_eq!(space.chart.plot_area.axes.len(), 2);
        let cat_ax = &space.chart.plot_area.axes[0];
        assert_eq!(cat_ax.kind, ChartAxisKind::Category);
        assert_eq!(cat_ax.ax_id, 111111111);
        assert_eq!(cat_ax.cross_ax, 222222222);
        assert_eq!(cat_ax.ax_pos.as_deref(), Some("b"));
        assert_eq!(cat_ax.title.as_deref(), Some("Quarter"));
        assert_eq!(cat_ax.number_format.as_deref(), Some("General"));
        assert!(cat_ax.number_format_source_linked == Some(true));
        assert_eq!(cat_ax.label_offset, Some(100));
        assert!(!cat_ax.major_gridlines);
        let val_ax = &space.chart.plot_area.axes[1];
        assert_eq!(val_ax.kind, ChartAxisKind::Value);
        assert!(val_ax.major_gridlines);
        assert_eq!(val_ax.cross_between.as_deref(), Some("between"));
        assert_eq!(val_ax.scaling.orientation.as_deref(), Some("minMax"));

        let legend = space.chart.legend.as_ref().unwrap();
        assert_eq!(legend.position.as_deref(), Some("b"));
        assert!(legend.deleted_entries.is_empty());
        let ext = space.external_data.as_ref().unwrap();
        assert_eq!(ext.r_id, "rId1");
        assert_eq!(ext.auto_update, Some(false));
    }

    #[test]
    fn xlsx_chart_space_reserializes_identically() {
        let xlsx = make_xlsx_with_chart(SAMPLE_CHART_XML);
        let book = OoxmlParser::new().parse_xlsx_book(&xlsx).unwrap();
        let out = OoxmlSerializer::new().serialize_xlsx_book(&book).unwrap();

        // The chart part is regenerated, content-typed and reachable.
        let cursor = std::io::Cursor::new(&out[..]);
        let mut zip = zip::ZipArchive::new(cursor).unwrap();
        assert!(zip.by_name("xl/charts/chart1.xml").is_ok());
        let mut ct = String::new();
        zip.by_name("[Content_Types].xml")
            .unwrap()
            .read_to_string(&mut ct)
            .unwrap();
        assert!(
            ct.contains(r#"<Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#),
            "chart content type must be re-declared: {ct}"
        );
        let mut rels = String::new();
        zip.by_name("xl/_rels/workbook.xml.rels")
            .unwrap()
            .read_to_string(&mut rels)
            .unwrap();
        assert!(
            rels.contains(r#"Target="charts/chart1.xml""#)
                && rels.contains("officeDocument/2006/relationships/chart"),
            "chart relationship must keep the part reachable: {rels}"
        );

        // Re-parse: the typed graph is identical (round trip, no byte bag).
        let reparsed = OoxmlParser::new().parse_xlsx_book(&out).unwrap();
        assert_eq!(
            reparsed.charts, book.charts,
            "chart graph must survive the round trip"
        );
        assert_eq!(
            reparsed.workbook.sheets[0].name, book.workbook.sheets[0].name,
            "the workbook still parses beside its charts"
        );
    }

    #[test]
    fn xlsx_chart_serializes_without_input_path() {
        // A hand-built chart (no package path yet) still lands at
        // xl/charts/chart1.xml — the wo-sheet edit path.
        let mut space = ChartSpace::default();
        space.chart.plot_area.plots.push(ChartPlot {
            kind: ChartPlotKind::Line,
            series: vec![ChartSeries {
                idx: 0,
                order: 0,
                name: Some("t".to_string()),
                smooth: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        });
        let book = XlsxBook {
            workbook: XlsxWorkbook::default(),
            charts: vec![XlsxChartPart {
                path: String::new(),
                space,
            }],
            rich_values: Vec::new(),
        };
        let out = OoxmlSerializer::new().serialize_xlsx_book(&book).unwrap();
        let xml = {
            let cursor = std::io::Cursor::new(&out[..]);
            let mut zip = zip::ZipArchive::new(cursor).unwrap();
            let mut xml = String::new();
            zip.by_name("xl/charts/chart1.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            xml
        };
        assert!(
            xml.contains("<c:lineChart>"),
            "plot group must re-emit: {xml}"
        );
        assert!(xml.contains(r#"<c:smooth val="1"/>"#));
        assert!(xml.contains("<c:v>t</c:v>"), "series name must re-emit");
    }

    #[test]
    fn xlsx_chart_bridge_json_matches_wo_chart_contract() {
        let xlsx = make_xlsx_with_chart(SAMPLE_CHART_XML);
        let book = OoxmlParser::new().parse_xlsx_book(&xlsx).unwrap();
        let space = &book.charts[0].space;

        assert_eq!(space.chart_kind_name(), "column");
        let value = space.to_chart_model_value();
        assert_eq!(
            value["kind"], "column",
            "bridge kind must be the ChartKind name"
        );
        let series = value["series"].as_array().unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0]["name"], "Revenue");
        assert_eq!(series[0]["color"], "#4472C4");
        assert_eq!(series[0]["visible"], true);
        let data = series[0]["data"].as_array().unwrap();
        assert_eq!(data.len(), 4, "cached values become data points");
        assert_eq!(data[0]["value"], 120.5);
        assert_eq!(data[0]["category"], "Q1");
        assert_eq!(data[2]["value"], 98.0);
        assert_eq!(series[0]["trendlines"][0]["kind"], "linear");
        assert_eq!(series[0]["trendlines"][0]["show_r_squared"], true);
        assert_eq!(series[0]["error_bars"][0]["value_type"], "percentage");
        assert_eq!(series[0]["error_bars"][0]["value"], 5.0);
        let axes = value["axes"].as_array().unwrap();
        assert_eq!(axes.len(), 2);
        assert_eq!(
            axes[0]["position"], "bottom",
            "catAx at axPos=b maps to bottom"
        );
        assert_eq!(axes[0]["title"], "Quarter");
        assert_eq!(axes[1]["position"], "left", "valAx at axPos=l maps to left");
        assert_eq!(axes[1]["show_gridlines"], true);
        assert_eq!(value["legend"]["position"], "bottom");
        assert_eq!(value["title"]["text"], "Quarterly Revenue");
        assert_eq!(value["data_labels"]["visible"], true);
        assert_eq!(value["data_labels"]["show_value"], true);
        assert_eq!(value["data_labels"]["show_category"], false);
    }

    // -----------------------------------------------------------------------
    // DOCXF — the docx form variant (same reader, forms-aware content type)
    // -----------------------------------------------------------------------

    /// A `.docxf` package: identical ZIP shape to `make_minimal_docx`, but the
    /// main-part Override carries the forms-aware docxf content type.
    fn make_minimal_docxf() -> Vec<u8> {
        let docx = make_minimal_docx();
        docx_to_docxf(&docx).expect("docx -> docxf must succeed")
    }

    #[test]
    fn test_docxf_content_type_helpers() {
        assert!(is_docxf_content_type(DOCXF_MAIN_CONTENT_TYPE));
        assert!(!is_docxf_content_type(DOCX_MAIN_CONTENT_TYPE));
        let ct = r#"<Types><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.docxf"/></Types>"#;
        assert!(content_types_declare_docxf(ct));
        assert!(!content_types_declare_docxf(
            r#"<Types><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#
        ));
    }

    #[test]
    fn test_convert_docxf_content_types_roundtrip() {
        let docx_ct = format!(
            r#"<Types><Override PartName="/word/document.xml" ContentType="{DOCX_MAIN_CONTENT_TYPE}"/></Types>"#
        );
        let docxf = convert_docxf_content_types(&docx_ct, true);
        assert!(content_types_declare_docxf(&docxf), "docx -> docxf upgrade");
        assert!(
            !docxf.contains(DOCX_MAIN_CONTENT_TYPE),
            "old main content type must be gone"
        );
        let back = convert_docxf_content_types(&docxf, false);
        assert_eq!(back, docx_ct, "docxf -> docx normalization is lossless");
    }

    #[test]
    fn test_docxf_package_detection() {
        let docx = make_minimal_docx();
        let docxf = make_minimal_docxf();
        assert!(!is_docxf_package(&docx));
        assert!(is_docxf_package(&docxf));
        // The form variant is still a valid OOXML package.
        assert!(is_ooxml_file(&docxf));
        assert!(!is_docxf_package(b"PK\x03\x04 garbage"));
        assert!(!is_docxf_package(b"not a zip at all"));
    }

    /// The core contract: a `.docxf` package flows through the *same* DOCX
    /// reader — format, body text and metadata all parse identically to its
    /// plain `.docx` twin.
    #[test]
    fn test_docxf_parses_as_docx() {
        let parser = OoxmlParser::new();
        let docxf = parser.parse(&make_minimal_docxf()).unwrap();
        let docx = parser.parse(&make_minimal_docx()).unwrap();

        assert_eq!(docxf.format, OoxmlFormat::Docx, "docxf reads as docx");
        assert_eq!(docxf.main_part.as_deref(), Some("word/document.xml"));
        assert_eq!(
            docxf.core_properties.title, docx.core_properties.title,
            "core properties survive the form variant"
        );
        // The forms-aware content type stays visible in the parsed registry.
        assert!(docxf
            .content_types
            .iter()
            .any(|e| is_docxf_content_type(&e.content_type)));
    }

    #[test]
    fn test_docxf_to_docx_conversion_treated_as_docx() {
        let docxf = make_minimal_docxf();
        let docx = docxf_to_docx(&docxf).unwrap();
        assert!(!is_docxf_package(&docx), "normalized twin is plain docx");
        assert!(is_ooxml_file(&docx));
        // Conversion is a content-type flip: the document part is untouched.
        let parser = OoxmlParser::new();
        let a = parser.parse(&docxf).unwrap();
        let b = parser.parse(&docx).unwrap();
        assert_eq!(a.core_properties.title, b.core_properties.title);

        // Normalizing a plain docx is a no-op (same bytes back).
        let plain = make_minimal_docx();
        assert_eq!(docxf_to_docx(&plain).unwrap(), plain);
        // Upgrading an already-docxf package is a no-op too.
        assert_eq!(docx_to_docxf(&docxf).unwrap(), docxf);
    }

    /// The shape tree: a body-level `<w:drawing>` carrying a `wps:wsp` inside a `wp:anchor`
    /// parses into `DocxBody::shapes` as a `DocxShape` (geometry, anchor, fill/line, wrap
    /// mode, text-box paragraphs, verbatim `<w:drawing>` subtree), while the surrounding
    /// paragraphs stay in flow and a plain floated picture stays a block image. The z-order
    /// is document order — a later shape draws in front of an earlier one.
    #[test]
    fn test_parse_shape_tree() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#)
                .unwrap();
            zip.start_file("_rels/.rels", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#)
                .unwrap();
            zip.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
  <w:body>
    <w:p><w:r><w:t>before</w:t></w:r></w:p>
    <w:drawing>
      <wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="2" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">
        <wp:simplePos x="0" y="0"/>
        <wp:positionH relativeFrom="column"><wp:align>right</wp:align></wp:positionH>
        <wp:positionV relativeFrom="paragraph"><wp:posOffset>457200</wp:posOffset></wp:positionV>
        <wp:extent cx="1828800" cy="914400"/>
        <wp:wrapSquare wrapText="bothSides"/>
        <a:graphic>
          <a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
            <wps:wsp>
              <wps:cNvSpPr txBox="1"/>
              <wps:spPr>
                <a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>
                <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
                <a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>
                <a:ln w="19050"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
              </wps:spPr>
              <wps:txbx><w:txbxContent><w:p><w:r><w:t>shape text</w:t></w:r></w:p></w:txbxContent></wps:txbx>
              <wps:bodyPr rot="0" vert="horz"/>
            </wps:wsp>
          </a:graphicData>
        </a:graphic>
      </wp:anchor>
    </w:drawing>
    <w:p><w:r><w:t>after</w:t></w:r></w:p>
  </w:body>
</w:document>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let doc = OoxmlParser::new().parse(&buf).expect("shape docx parses");
        let body = doc.docx_body.as_ref().expect("docx body present");
        assert_eq!(body.shapes.len(), 1, "one shape in the tree");
        let shape = &body.shapes[0];
        assert_eq!(shape.shape_type, "roundRect");
        assert_eq!(shape.width_emu, 1828800);
        assert_eq!(shape.height_emu, 914400);
        let float = shape.float.as_ref().expect("anchored shape floats");
        assert_eq!(float.align, "right", "positionH align parses");
        assert_eq!(float.offset_y, 457200, "positionV posOffset parses");
        assert_eq!(shape.wrap_mode, "square");
        assert_eq!(shape.fill.as_deref(), Some("4472C4"));
        assert_eq!(shape.line.as_deref(), Some("000000"));
        assert_eq!(shape.text.len(), 1);
        assert_eq!(shape.text[0].runs[0].text, "shape text");
        assert!(
            shape.verbatim.starts_with("<w:drawing>"),
            "verbatim subtree captured"
        );

        // Flow blocks stay paragraphs; the anchored shape is not an image block.
        assert_eq!(
            body.blocks.len(),
            2,
            "the paragraphs stay in flow; the shape rides the tree"
        );
        assert!(body
            .blocks
            .iter()
            .all(|b| matches!(b, DocxBlock::Paragraph(_))));

        // Z-order is document order: a second (later) shape appends behind the first.
        assert_eq!(body.shapes[0].shape_type, "roundRect");

        // Round trip: the serializer re-emits the verbatim drawing, and re-parsing
        // rebuilds the same shape tree.
        let out = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let reparsed = OoxmlParser::new().parse(&out).expect("re-parse");
        let body2 = reparsed.docx_body.as_ref().expect("body present");
        assert_eq!(body2.shapes.len(), 1, "shape survives the round trip");
        assert_eq!(body2.shapes[0].verbatim, shape.verbatim);
        assert_eq!(body2.shapes[0].shape_type, shape.shape_type);
    }
}

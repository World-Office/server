//! Package plumbing: `[Content_Types].xml`, `_rels/.rels`,
//! `docProps/core.xml`, shared strings, and the DOCX <-> DOCXF content-type
//! register. Also hosts the shared namespace constants and zip readers.

use std::io::{Cursor, Read};

use roxmltree::Document as XmlDoc;
use wo_common::{CoreError, Document, DocumentMetadata, Result};

use crate::detector::detect_ooxml_format;
use crate::model::*;
use crate::parser::OoxmlParser;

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
        let name = entry
            .name()
            .map_err(|e| CoreError::Parse {
                format: "ooxml".into(),
                message: format!("ZIP entry name decode: {e}"),
            })?
            .into_owned();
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

impl OoxmlParser {
    pub fn new() -> Self {
        Self
    }

    /// Namespace-aware `w:val` read. roxmltree's plain-string attribute
    /// lookup matches only unprefixed attributes, so Word's `w:val` needs
    /// the (ns, name) form; fall back to plain for legacy input.
    pub(crate) fn attr_val<'a, 'input>(
        &self,
        node: roxmltree::Node<'a, 'input>,
    ) -> Option<&'a str> {
        self.attr_ns(node, "val")
    }

    /// Namespace-aware `w:<name>` read. roxmltree's plain-string attribute
    /// lookup matches only unprefixed attributes, but WordprocessingML
    /// prefixes every attribute (`w:val`, `w:left`, ...). Try the qualified
    /// form first, fall back to plain for legacy/unprefixed input.
    pub(crate) fn attr_ns<'a, 'input>(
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
    pub(crate) fn child_val(&self, node: roxmltree::Node, name: &str) -> Option<String> {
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

    pub(crate) fn read_zip_entry(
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

    pub(crate) fn parse_content_types(&self, doc: &XmlDoc) -> Vec<ContentTypeEntry> {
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

    pub(crate) fn parse_core_properties(&self, xml: &str) -> Result<CoreProperties> {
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

    pub(crate) fn parse_relationships(&self, xml: &str) -> Result<Vec<Relationship>> {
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

    pub(crate) fn count_worksheets(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<u32> {
        let mut count = 0u32;
        for i in 0..archive.len() {
            let Some(name) = archive
                .by_index(i)
                .ok()
                .and_then(|f| f.name().ok().map(|n| n.into_owned()))
            else {
                continue;
            };
            if name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml") {
                count += 1;
            }
        }
        Ok(count)
    }

    pub(crate) fn count_slides(&self, archive: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<u32> {
        let mut count = 0u32;
        for i in 0..archive.len() {
            let Some(name) = archive
                .by_index(i)
                .ok()
                .and_then(|f| f.name().ok().map(|n| n.into_owned()))
            else {
                continue;
            };
            if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                count += 1;
            }
        }
        Ok(count)
    }

    pub(crate) fn extract_shared_strings(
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

    pub(crate) const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    pub(crate) const W15_NS: &str = "http://schemas.microsoft.com/office/word/2012/wordml";

    // --- OMML (Office Math Markup Language) namespace ---

    pub(crate) const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

    // --- DrawingML (images & shapes) namespaces ---

    pub(crate) const WP_NS: &str =
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
    pub(crate) const WPS_NS: &str =
        "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
    pub(crate) const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

    // --- PPTX namespaces ---

    pub(crate) const P_NS: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
    pub(crate) const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    #[allow(dead_code)]
    pub(crate) const R_NS: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    // --- XLSX namespaces ---

    pub(crate) const S_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    pub(crate) const S_R_NS: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    /// Parse DOCX body from word/document.xml.
    /// Read a zip entry as raw bytes (media parts are binary).
    pub(crate) fn read_zip_entry_bytes(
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

    /// True when the serializer re-emits this part itself (P2-06) — only
    /// everything else belongs in the unmanaged-parts bag.
    pub(crate) fn is_managed_docx_part(name: &str) -> bool {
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
    pub(crate) fn capture_unmanaged_parts(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
        body: &mut DocxBody,
        modeled_chart_parts: &[String],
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
        let names: Vec<String> = archive
            .file_names()
            .flatten()
            .map(|n| n.into_owned())
            .collect();
        for name in names {
            if Self::is_managed_docx_part(&name) {
                continue;
            }
            // X-CHART3-WIRE: a chart part the body's charts were modeled from is written by
            // the serializer from the model — bagging it too would duplicate the zip entry.
            // (A header's chart part, modeled by nothing, stays bagged — its verbatim drawing
            // in the re-emitted header still references it.)
            if modeled_chart_parts.contains(&name) {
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
}

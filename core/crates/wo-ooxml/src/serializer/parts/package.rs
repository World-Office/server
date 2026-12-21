//! Package plumbing: ZIP assembly, `[Content_Types].xml`, `_rels/.rels`,
//! `docProps/core.xml`, and unmanaged bag-part passthrough.

use std::io::{Cursor, Write as IoWrite};

use crate::model::*;
use crate::serializer::OoxmlSerializer;

use crate::serializer::escape_xml;
use crate::serializer::parts::charts::build_word_chart_xml;
use crate::serializer::parts::document::{chart_parts, image_parts};

/// True when the body carries a parsed (non-empty) numbering part — the
/// P2-05 signal that numbering.xml must be emitted even when no body
/// paragraph happens to reference a numId.
pub(crate) fn has_parsed_numbering(body: &DocxBody) -> bool {
    body.numbering.as_ref().is_some_and(|n| !n.is_empty())
}

/// P2-06: fallback content type for an unmanaged bag part when the source
/// package did not declare one (Override or Default by extension).
pub(crate) fn unmanaged_part_content_type(name: &str) -> String {
    match name.rsplit('.').next().map(|e| e.to_ascii_lowercase()) {
        Some(ext) if ext.len() > 1 && ext.len() <= 5 => match ext.as_str() {
            "xml" => "application/xml".to_string(),
            "rels" => "application/vnd.openxmlformats-package.relationships+xml".to_string(),
            "png" => "image/png".to_string(),
            "jpg" | "jpeg" => "image/jpeg".to_string(),
            "gif" => "image/gif".to_string(),
            "bmp" => "image/bmp".to_string(),
            "svg" => "image/svg+xml".to_string(),
            _ => "application/octet-stream".to_string(),
        },
        _ => "application/octet-stream".to_string(),
    }
}

/// True when any paragraph (body or table cell) carries numPr — decides
/// whether the serializer must emit word/numbering.xml and its rel.
pub(crate) fn body_uses_numbering(body: &DocxBody) -> bool {
    let paras = body.paragraphs();
    if paras.iter().any(|p| p.properties.num_id.is_some()) {
        return true;
    }
    for table in body.tables() {
        for row in &table.rows {
            for cell in &row.cells {
                if cell
                    .paragraphs
                    .iter()
                    .any(|p| p.properties.num_id.is_some())
                {
                    return true;
                }
            }
        }
    }
    false
}

impl OoxmlSerializer {
    pub fn new() -> Self {
        Self
    }

    /// Serialize an `OoxmlDocument` to DOCX bytes (ZIP archive).
    pub fn serialize(&self, doc: &OoxmlDocument) -> Result<Vec<u8>, anyhow::Error> {
        self.serialize_with_content_type(doc, false)
    }

    /// Serialize an `OoxmlDocument` to `.docxf` bytes (ZIP archive): the
    /// same DOCX writer with the forms-aware main-part content type.
    pub fn serialize_docxf(&self, doc: &OoxmlDocument) -> Result<Vec<u8>, anyhow::Error> {
        self.serialize_with_content_type(doc, true)
    }

    pub(crate) fn serialize_with_content_type(
        &self,
        doc: &OoxmlDocument,
        docxf: bool,
    ) -> Result<Vec<u8>, anyhow::Error> {
        let buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(buf);

        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        // 1. [Content_Types].xml
        let content_types = if docxf {
            self.build_docxf_content_types(doc)
        } else {
            self.build_content_types(doc)
        };
        zip.start_file("[Content_Types].xml", options)?;
        zip.write_all(content_types.as_bytes())?;

        // 2. _rels/.rels
        let rels = self.build_root_rels();
        zip.start_file("_rels/.rels", options)?;
        zip.write_all(rels.as_bytes())?;

        // 3. word/document.xml
        let document_xml = self.build_document_xml(doc);
        zip.start_file("word/document.xml", options)?;
        zip.write_all(document_xml.as_bytes())?;

        // 4. word/_rels/document.xml.rels
        let doc_rels = self.build_document_rels(doc);
        zip.start_file("word/_rels/document.xml.rels", options)?;
        zip.write_all(doc_rels.as_bytes())?;

        // 4b. page furniture parts (word/header1.xml / word/footer1.xml)
        if let Some(ref body) = doc.docx_body {
            if let Some(ref hf) = body.header {
                zip.start_file("word/header1.xml", options)?;
                zip.write_all(self.build_hf_xml("hdr", hf).as_bytes())?;
            }
            if let Some(ref hf) = body.footer {
                zip.start_file("word/footer1.xml", options)?;
                zip.write_all(self.build_hf_xml("ftr", hf).as_bytes())?;
            }
        }

        // 4c. word/footnotes.xml (verbatim part so footnotes survive)
        if let Some(ref body) = doc.docx_body {
            if let Some(ref raw) = body.footnotes_raw {
                zip.start_file("word/footnotes.xml", options)?;
                zip.write_all(raw.as_bytes())?;
            }
        }

        // 4d. embedded media parts (names are already zip paths, e.g.
        // "word/media/image1.png") so run drawings resolve their r:embed.
        if let Some(ref body) = doc.docx_body {
            for part in &body.media {
                zip.start_file(&part.name, options)?;
                zip.write_all(&part.bytes)?;
            }
            // … and the image blocks' pictures (the parts `image_parts` names for them).
            for part in image_parts(body) {
                zip.start_file(&part.name, options)?;
                zip.write_all(part.bytes)?;
            }
            // … and the charts' parts (X-CHART3-WIRE): one `word/charts/chartN.xml` per
            // `DocxBody::charts` entry, in document order — the `c:chartSpace` the document's
            // chart frames reference through their relationships.
            for part in chart_parts(body) {
                zip.start_file(&part.name, options)?;
                zip.write_all(build_word_chart_xml(part.chart).as_bytes())?;
            }
        }

        // 4d-2. unmanaged-parts bag (P2-06): foreign parts the model does
        // not parse (settings.xml, endnotes.xml, customXml/*, diagrams,
        // themes, ...) re-zipped byte-identically.
        if let Some(ref body) = doc.docx_body {
            for part in &body.unmanaged_parts {
                zip.start_file(&part.name, options)?;
                zip.write_all(&part.bytes)?;
            }
        }

        // 4e-2. word/numbering.xml — emitted when a paragraph uses numPr or
        // the document carries a parsed numbering part (P2-05), so documents
        // without lists keep the exact old byte shape. Parsed numbering is
        // re-emitted data-driven (all abstractNums, numFmt, lvlText,
        // lvlOverride); the fixed 8-template stays as the html->docx fallback.
        if let Some(ref body) = doc.docx_body {
            let parsed_numbering = body.numbering.as_ref().filter(|n| !n.is_empty());
            if body_uses_numbering(body) || parsed_numbering.is_some() {
                zip.start_file("word/numbering.xml", options)?;
                let xml = match parsed_numbering {
                    Some(n) => self.build_numbering_xml_from(n),
                    None => self.build_numbering_xml_for(body), // LIST-START-EMIT: body starts ride into numbering.xml
                };
                zip.write_all(xml.as_bytes())?;
            }
        }

        // 4e. word/comments.xml and word/commentsExtended.xml
        if let Some(ref body) = doc.docx_body {
            if !body.comments.is_empty() {
                let comments_xml = self.build_comments_xml(&body.comments);
                zip.start_file("word/comments.xml", options)?;
                zip.write_all(comments_xml.as_bytes())?;

                let comments_ext_xml = self.build_comments_extended_xml(&body.comments);
                zip.start_file("word/commentsExtended.xml", options)?;
                zip.write_all(comments_ext_xml.as_bytes())?;
            }
        }

        // 5. word/styles.xml
        let styles = self.build_styles_xml();
        zip.start_file("word/styles.xml", options)?;
        zip.write_all(styles.as_bytes())?;

        // 6. docProps/core.xml
        let core_xml = self.build_core_properties(&doc.core_properties);
        zip.start_file("docProps/core.xml", options)?;
        zip.write_all(core_xml.as_bytes())?;

        // 7. word/settings.xml (P4-D03): typed settings from DocxBody
        if let Some(ref body) = doc.docx_body {
            if let Some(ref settings) = body.settings {
                if let Some(ref raw) = settings.raw_xml {
                    // Prefer verbatim raw XML if available
                    zip.start_file("word/settings.xml", options)?;
                    zip.write_all(raw.as_bytes())?;
                } else {
                    // Build from typed model
                    let settings_xml = self.build_settings_xml(settings);
                    zip.start_file("word/settings.xml", options)?;
                    zip.write_all(settings_xml.as_bytes())?;
                }
            }
        }

        let result = zip.finish()?;
        Ok(result.into_inner())
    }

    pub(crate) fn build_content_types(&self, doc: &OoxmlDocument) -> String {
        self.build_content_types_with(doc, crate::parser::DOCX_MAIN_CONTENT_TYPE)
    }

    /// Forms-aware content-type registry: the `.docxf` (docx form variant)
    /// twin of `build_content_types` — identical except the main-part
    /// Override carries the forms-aware docxf content type.
    pub fn build_docxf_content_types(&self, doc: &OoxmlDocument) -> String {
        self.build_content_types_with(doc, crate::parser::DOCXF_MAIN_CONTENT_TYPE)
    }

    pub(crate) fn build_content_types_with(&self, doc: &OoxmlDocument, main_ct: &str) -> String {
        let mut extra = String::new();
        if let Some(ref body) = doc.docx_body {
            if body.header.is_some() {
                extra.push_str("\n  <Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>");
            }
            if body.footer.is_some() {
                extra.push_str("\n  <Override PartName=\"/word/footer1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/>");
            }
            if body.settings.is_some() {
                extra.push_str("\n  <Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>");
            }
            if body.footnotes_raw.is_some() {
                extra.push_str("\n  <Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/>");
            }
            if !body.comments.is_empty() {
                extra.push_str("\n  <Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>");
                extra.push_str("\n  <Override PartName=\"/word/commentsExtended.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml\"/>");
            }
            let uses_numbering = body_uses_numbering(body) || has_parsed_numbering(body);
            if uses_numbering {
                extra.push_str("\n  <Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>");
            }
            // The charts' parts (X-CHART3-WIRE): the DrawingML chart content type
            // `application/vnd.openxmlformats-officedocument.drawingml.chart+xml` — the
            // same type the xlsx lane declares for `xl/charts/*` (XLSX_CHART_CONTENT_TYPE).
            for part in chart_parts(body) {
                extra.push_str(&format!(
                    "\n  <Override PartName=\"/{}\" ContentType=\"{}\"/>",
                    escape_xml(&part.name),
                    XLSX_CHART_CONTENT_TYPE
                ));
            }
            // P2-06: re-declare content types for the unmanaged-parts bag
            // (source Override type when captured, else an extension guess).
            for part in &body.unmanaged_parts {
                let ct = part
                    .content_type
                    .clone()
                    .unwrap_or_else(|| unmanaged_part_content_type(&part.name));
                extra.push_str(&format!(
                    "\n  <Override PartName=\"/{0}\" ContentType=\"{1}\"/>",
                    escape_xml(part.name.trim_start_matches('/')),
                    escape_xml(&ct)
                ));
            }
            let pictures = image_parts(body);
            let mut exts: Vec<&str> = body
                .media
                .iter()
                .map(|m| m.name.as_str())
                .chain(pictures.iter().map(|p| p.name.as_str()))
                .filter_map(|n| n.rsplit('.').next())
                .filter(|e| e.len() <= 5 && e.len() > 1)
                .collect();
            exts.sort_unstable();
            exts.dedup();
            for e in exts {
                let mime = match e.to_ascii_lowercase().as_str() {
                    "jpg" | "jpeg" => "image/jpeg",
                    "gif" => "image/gif",
                    "bmp" => "image/bmp",
                    "svg" => "image/svg+xml",
                    "png" => "image/png",
                    _ => continue, // unknown media type: leave it out rather than mislabel
                };
                extra.push_str(&format!(
                    "\n  <Default Extension=\"{}\" ContentType=\"{}\"/>",
                    e, mime
                ));
            }
        }
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="{main}"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>{extra}{tail}
</Types>"#,
            main = main_ct,
            extra = extra,
            tail = ""
        )
    }

    pub(crate) fn build_root_rels(&self) -> String {
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#
            .to_string()
    }

    pub(crate) fn build_document_rels(&self, doc: &OoxmlDocument) -> String {
        let mut extra = String::new();
        if let Some(ref body) = doc.docx_body {
            if body.header.is_some() {
                extra.push_str(
                    "\n  <Relationship Id=\"rIdHdr\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>",
                );
            }
            if body.footer.is_some() {
                extra.push_str(
                    "\n  <Relationship Id=\"rIdFtr\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer1.xml\"/>",
                );
            }
            if body.footnotes_raw.is_some() {
                extra.push_str(
                    "\n  <Relationship Id=\"rIdFtn\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>",
                );
            }
            if !body.comments.is_empty() {
                extra.push_str(
                    "\n  <Relationship Id=\"rIdCmt\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"comments.xml\"/>",
                );
                extra.push_str(
                    "\n  <Relationship Id=\"rIdCmtEx\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentsExtended\" Target=\"commentsExtended.xml\"/>",
                );
            }
            if body_uses_numbering(body) || has_parsed_numbering(body) {
                extra.push_str(
                    "\n  <Relationship Id=\"rIdNum\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>",
                );
            }
            for rel in body.image_rels.iter().chain(&body.hyperlink_rels) {
                // TargetMode=\"External\" marks hyperlink rels (LEDGER2).
                let mode = rel
                    .target_mode
                    .as_ref()
                    .map(|m| format!(" TargetMode=\"{}\"", escape_xml(m)))
                    .unwrap_or_default();
                extra.push_str(&format!(
                    "\n  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{}/>",
                    rel.id,
                    rel.rel_type,
                    escape_xml(&rel.target),
                    mode
                ));
            }
            // The charts (X-CHART3-WIRE): one relationship each, to the chart part the zip
            // carries (Type = the chart relationship, Target relative to word/).
            for part in chart_parts(body) {
                extra.push_str(&format!(
                    "\n  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"/>",
                    part.rid,
                    XLSX_CHART_REL_TYPE,
                    part.name.strip_prefix("word/").unwrap_or(&part.name)
                ));
            }
            // The image blocks' pictures: one relationship each, to the part the zip carries.
            for part in image_parts(body) {
                extra.push_str(&format!(
                    "\n  <Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{}\"/>",
                    part.rid,
                    part.name.strip_prefix("word/").unwrap_or(&part.name)
                ));
            }
        }
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>{}{}
</Relationships>"#,
            extra, ""
        )
    }

    pub(crate) fn build_core_properties(&self, props: &CoreProperties) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"
                   xmlns:dc="http://purl.org/dc/elements/1.1/"
                   xmlns:dcterms="http://purl.org/dc/terms/"
                   xmlns:dcmitype="http://purl.org/dc/dcmitype/"
                   xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#,
        );

        if let Some(ref title) = props.title {
            xml.push_str("<dc:title>");
            xml.push_str(&escape_xml(title));
            xml.push_str("</dc:title>");
        }
        if let Some(ref creator) = props.creator {
            xml.push_str("<dc:creator>");
            xml.push_str(&escape_xml(creator));
            xml.push_str("</dc:creator>");
        }
        if let Some(ref subject) = props.subject {
            xml.push_str("<dc:subject>");
            xml.push_str(&escape_xml(subject));
            xml.push_str("</dc:subject>");
        }
        if let Some(ref desc) = props.description {
            xml.push_str("<dc:description>");
            xml.push_str(&escape_xml(desc));
            xml.push_str("</dc:description>");
        }
        if let Some(ref keywords) = props.keywords {
            xml.push_str("<cp:keywords>");
            xml.push_str(&escape_xml(keywords));
            xml.push_str("</cp:keywords>");
        }
        if let Some(ref lang) = props.language {
            xml.push_str("<dc:language>");
            xml.push_str(&escape_xml(lang));
            xml.push_str("</dc:language>");
        }
        if let Some(ref last_mod) = props.last_modified_by {
            xml.push_str("<cp:lastModifiedBy>");
            xml.push_str(&escape_xml(last_mod));
            xml.push_str("</cp:lastModifiedBy>");
        }
        if let Some(ref created) = props.created {
            xml.push_str("<dcterms:created xsi:type=\"dcterms:W3CDTF\">");
            xml.push_str(&escape_xml(created));
            xml.push_str("</dcterms:created>");
        }
        if let Some(ref modified) = props.modified {
            xml.push_str("<dcterms:modified xsi:type=\"dcterms:W3CDTF\">");
            xml.push_str(&escape_xml(modified));
            xml.push_str("</dcterms:modified>");
        }
        if let Some(ref category) = props.category {
            xml.push_str("<cp:category>");
            xml.push_str(&escape_xml(category));
            xml.push_str("</cp:category>");
        }
        if let Some(ref revision) = props.revision {
            xml.push_str("<cp:revision>");
            xml.push_str(&escape_xml(revision));
            xml.push_str("</cp:revision>");
        }

        xml.push_str("</cp:coreProperties>");
        xml
    }
}

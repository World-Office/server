//! `word/header*.xml` / `word/footer*.xml` (w:hdr / w:ftr parts).

use crate::model::*;
use crate::serializer::OoxmlSerializer;


impl OoxmlSerializer {

    /// Serialize a header/footer part (w:hdr / w:ftr) reusing the body
    /// block serializer.
    pub(crate) fn build_hf_xml(&self, tag: &str, hf: &HeaderFooter) -> String {
        let mut xml = String::new();
        xml.push_str(&format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:{t} xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
            t = tag
        ));
        for block in &hf.blocks {
            match block {
                DocxBlock::Paragraph(para) => xml.push_str(&self.serialize_paragraph(para)),
                DocxBlock::Table(table) => xml.push_str(&self.serialize_table(table)),
                DocxBlock::Image(_) => {}
            }
        }
        xml.push_str(&format!("</w:{}>", tag));
        xml
    }

    /// The header/footer references that must ride the body sectPr. Emitted
    /// first (CT_SectPr puts EG_HdrFtrReferences before page geometry).
    pub(crate) fn hf_sectpr_refs(doc: &OoxmlDocument) -> String {
        let mut refs = String::new();
        if let Some(ref body) = doc.docx_body {
            if body.header.is_some() {
                refs.push_str("<w:headerReference w:type=\"default\" r:id=\"rIdHdr\"/>");
            }
            if body.footer.is_some() {
                refs.push_str("<w:footerReference w:type=\"default\" r:id=\"rIdFtr\"/>");
            }
        }
        refs
    }
}

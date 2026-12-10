//! `word/settings.xml`.

use std::io::Cursor;

use roxmltree::Document as XmlDoc;
use wo_common::Result;

use crate::model::*;
use crate::parser::OoxmlParser;

impl OoxmlParser {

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
                        let attr_of = |name: &str| -> Option<String> {
                            child
                                .attribute((w_ns, name))
                                .or_else(|| child.attribute(name))
                                .map(str::to_string)
                        };
                        if let Some(edit) = attr_of("edit") {
                            settings.protection = DocxProtection::from_local_name(&edit);
                        }
                        settings.protection_salt = attr_of("salt");
                        settings.protection_hash = attr_of("hash");
                    }

                    // Parse the hyphenation pair (R-HYPHENATION): `w:autoHyphenation`
                    // and `w:doNotHyphenateCaps` (OO's "Automatically hyphenate
                    // document" and the NEGATIVE of "Hyphenate words in CAPS"). A bare
                    // element means on; `w:val` spells it out — Word writes "true"/
                    // "false"/"0"/"1", all accepted here.
                    if child.has_tag_name("autoHyphenation")
                        && child.tag_name().namespace() == Some(w_ns)
                    {
                        settings.auto_hyphenation = Some(on_off(&child));
                    }
                    if child.has_tag_name("doNotHyphenateCaps")
                        && child.tag_name().namespace() == Some(w_ns)
                    {
                        settings.do_not_hyphenate_caps = Some(on_off(&child));
                    }
                }

                // If we found any typed fields, use the typed struct; otherwise keep raw_xml only
                if settings.track_changes.is_some()
                    || settings.protection.is_some()
                    || settings.auto_hyphenation.is_some()
                    || settings.do_not_hyphenate_caps.is_some()
                {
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
}

/// An on/off element value: `w:val` spells it (`"true"/"1"/"on"` — on,
/// `"false"/"0"/"off"` — off); a bare element (no `w:val`) means on, the way
/// Word writes a plain `<w:autoHyphenation/>`.
fn on_off(el: &roxmltree::Node) -> bool {
    let w_ns = OoxmlParser::W_NS;
    let val = el
        .attribute((w_ns, "val"))
        .or_else(|| el.attribute("val"));
    match val.map(str::trim) {
        None => true,
        Some("false") | Some("0") | Some("off") => false,
        Some(_) => true,
    }
}

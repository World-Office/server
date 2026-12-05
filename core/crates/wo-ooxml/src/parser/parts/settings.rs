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
}

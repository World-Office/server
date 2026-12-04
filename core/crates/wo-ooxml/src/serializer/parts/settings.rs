//! `word/settings.xml`.

use crate::model::*;
use crate::serializer::OoxmlSerializer;


impl OoxmlSerializer {

    /// Build word/settings.xml from typed DocxSettings (P4-D03).
    pub(crate) fn build_settings_xml(&self, settings: &DocxSettings) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
        );

        // w:trackRevisions
        if let Some(track) = settings.track_changes {
            xml.push_str("\n  <w:trackRevisions w:val=\"");
            xml.push_str(if track { "true" } else { "false" });
            xml.push_str("\"/>");
        }

        // w:documentProtection
        if let Some(ref prot) = settings.protection {
            xml.push_str("\n  <w:documentProtection w:edit=\"");
            xml.push_str(prot.as_str());
            xml.push_str("\"/>");
        }

        xml.push_str("\n</w:settings>");
        xml
    }
}

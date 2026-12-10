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
            xml.push('"');
            // The password form (the way Word's Restrict Editing with a
            // password writes it): the crypt attribute set + hash + salt, the
            // same element the docserver writes — a hash written here
            // verifies there and vice versa.
            if let (Some(ref hash), Some(ref salt)) =
                (&settings.protection_hash, &settings.protection_salt)
            {
                xml.push_str(&format!(
                    r#" w:enforcement="1" w:cryptProviderType="rsaFull""#
                ));
                xml.push_str(r#" w:cryptAlgorithmClass="hash" w:cryptAlgorithmType="typeAny""#);
                xml.push_str(&format!(
                    r#" w:cryptAlgorithmSid="14" w:cryptSpinCount="100000""#
                ));
                xml.push_str(&format!(r#" w:hash="{hash}" w:salt="{salt}""#));
            }
            xml.push_str("/>");
        }

        // w:autoHyphenation / w:doNotHyphenateCaps (R-HYPHENATION): on is a bare
        // element, off carries `w:val="0"` — the same spellings
        // `DocxSettings::set_hyphenation` writes into the raw capture, so the typed
        // and the raw halves of one document always agree.
        if settings.auto_hyphenation == Some(true) {
            xml.push_str("\n  <w:autoHyphenation/>");
        } else if settings.auto_hyphenation == Some(false) {
            xml.push_str("\n  <w:autoHyphenation w:val=\"0\"/>");
        }
        if settings.do_not_hyphenate_caps == Some(true) {
            xml.push_str("\n  <w:doNotHyphenateCaps/>");
        } else if settings.do_not_hyphenate_caps == Some(false) {
            xml.push_str("\n  <w:doNotHyphenateCaps w:val=\"0\"/>");
        }

        xml.push_str("\n</w:settings>");
        xml
    }
}

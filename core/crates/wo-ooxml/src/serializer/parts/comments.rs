//! `word/comments.xml` + `word/commentsExtended.xml`.

use crate::model::*;
use crate::serializer::OoxmlSerializer;

use crate::serializer::escape_xml;

impl OoxmlSerializer {

    /// Build word/comments.xml
    pub(crate) fn build_comments_xml(&self, comments: &[Comment]) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
        );
        for comment in comments {
            xml.push_str(&format!(
                "\n  <w:comment w:id=\"{}\" w:author=\"{}\" w:date=\"{}\">",
                escape_xml(&comment.id),
                escape_xml(&comment.author),
                escape_xml(&comment.date)
            ));
            xml.push_str("<w:p><w:r><w:t>");
            xml.push_str(&escape_xml(&comment.text));
            xml.push_str("</w:t></w:r></w:p>");
            xml.push_str("</w:comment>");
        }
        xml.push_str("\n</w:comments>");
        xml
    }

    /// Build word/commentsExtended.xml
    pub(crate) fn build_comments_extended_xml(&self, comments: &[Comment]) -> String {
        let mut xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">"#,
        );
        for comment in comments {
            xml.push_str(&format!(
                "\n  <w15:commentEx w15:paraId=\"{}\" w15:done=\"{}\"",
                escape_xml(&comment.id),
                if comment.resolved { "1" } else { "0" }
            ));
            if let Some(ref parent_id) = comment.parent_id {
                xml.push_str(&format!(" w15:paraIdParent=\"{}\"", escape_xml(parent_id)));
            }
            xml.push_str("/>");
        }
        xml.push_str("\n</w15:commentsEx>");
        xml
    }
}

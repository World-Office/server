//! `word/comments.xml` + `word/commentsExtended.xml`.

use std::io::Cursor;

use roxmltree::Document as XmlDoc;
use wo_common::Result;

use crate::model::*;
use crate::parser::OoxmlParser;

impl OoxmlParser {
    /// Parse comments from word/comments.xml and word/commentsExtended.xml
    pub(crate) fn parse_comments(
        &self,
        archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    ) -> Result<Vec<Comment>> {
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
    pub(crate) fn parse_comment_anchors(
        &self,
        document_xml: &str,
    ) -> Result<Vec<(String, String)>> {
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
}

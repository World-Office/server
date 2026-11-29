//! Hyperlinks and bookmarks: the two structure ops that create what the model already carries —
//! `hyperlink_rid` on the selected runs with its relationship in the package, bookmark marker
//! runs at the range boundaries — and the two things that make them real for the user: a link
//! renders as a link, and a new relationship survives save + reopen (the package keeps its own
//! `document.xml.rels`, so the merge must gain ours instead of dropping it).
//!
//! The link needed one engine fix on the way, shared with every run property: typing builds one
//! run, so a partial selection used to format the *whole* run — runs now split at the selection
//! edges, where run formatting already routes.
#[cfg(test)]
use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    use wo_ooxml::model::{BookmarkMarker, DocxBlock};

    const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
    const GEOM: (&str, &str, f32) = ("A4", "portrait", 72.0);

    fn stage(text: &str) -> u32 {
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, text, GEOM.0, GEOM.1, GEOM.2).unwrap();
        h
    }

    fn at(char_idx: usize) -> CursorPos {
        CursorPos {
            page: 0,
            para: 0,
            line: 0,
            char_idx,
            x: 104.0,
            y: 96.0,
        }
    }

    fn select(h: u32, from: usize, to: usize) {
        set_selection_anchor(h, 0, from as u32);
        set_cursor(h, at(to));
    }

    fn op(h: u32, name: &str, value: &str) -> Result<String, String> {
        apply_structure_op_with_value(h, name, value, GEOM.0, GEOM.1, GEOM.2)
    }

    /// The first paragraph's runs as `(text, hyperlink rId, bookmark marker)` — the template's
    /// own empty runs left out.
    fn runs(h: u32) -> Vec<(String, Option<String>, Option<BookmarkMarker>)> {
        let body = extract_body(h).expect("body");
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => p
                .runs
                .iter()
                .filter(|r| !r.text.is_empty() || r.bookmark.is_some())
                .map(|r| (r.text.clone(), r.hyperlink_rid.clone(), r.bookmark.clone()))
                .collect(),
            _ => panic!("the first block is a paragraph"),
        }
    }

    /// The bookmark markers in run order, as `start:<name>` / `end:<id>`.
    fn marks(h: u32) -> Vec<String> {
        runs(h)
            .into_iter()
            .filter_map(|(_, _, m)| match m {
                Some(BookmarkMarker::Start(b)) => {
                    Some(format!("start:{}", b.name.unwrap_or_default()))
                }
                Some(BookmarkMarker::End(id)) => Some(format!("end:{id}")),
                None => None,
            })
            .collect()
    }

    /// The laid-out colors of paragraph 0's chars, in order.
    fn char_colors(layout_json: &str) -> Vec<String> {
        let v: serde_json::Value = serde_json::from_str(layout_json).unwrap();
        v[0]["paragraphs"][0]["lines"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|l| {
                l["chars"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c["color"].as_str().unwrap().to_string())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn hyperlink_marks_the_selected_runs_and_renders_as_a_link() {
        let h = stage("abc def");
        // A bare caret has nothing to link; an empty address is not an address.
        set_cursor(h, at(1));
        assert_eq!(
            op(h, "insert-hyperlink", "https://example.com"),
            Err("select the text to link first".into())
        );
        select(h, 0, 3);
        assert_eq!(
            op(h, "insert-hyperlink", "  "),
            Err("the link needs an address".into())
        );
        let json = op(h, "insert-hyperlink", " https://example.com ")
            .unwrap_or_else(|e| panic!("link: {e}"));
        let rid = runs(h)[0].1.clone().expect("'abc' is linked");
        assert_eq!(
            runs(h),
            vec![
                ("abc".into(), Some(rid.clone()), None),
                (" def".into(), None, None),
            ]
        );
        let body = extract_body(h).unwrap();
        let rel = body
            .hyperlink_rels
            .iter()
            .find(|r| r.id == rid)
            .expect("relationship");
        assert_eq!(
            (rel.target.as_str(), rel.target_mode.as_deref()),
            ("https://example.com", Some("External"))
        );
        // The package's own rIds (styles, settings, … in the blank template) are never reused.
        assert_ne!(rid, "rId1");
        // A link renders as a link: the Hyperlink style's blue where the run has no color of its own.
        assert_eq!(
            char_colors(&json),
            ["#0563C1", "#0563C1", "#0563C1", "#000000", "#000000", "#000000", "#000000"]
        );
        // The same target shares one relationship; another target gets its own.
        select(h, 4, 7);
        op(h, "insert-hyperlink", "https://example.com").unwrap();
        assert_eq!(runs(h)[2].1.as_deref(), Some(rid.as_str()));
        select(h, 4, 7);
        op(h, "insert-hyperlink", "https://other.example").unwrap();
        let other = runs(h)[2].1.clone().unwrap();
        assert_ne!(other, rid);
        assert_eq!(extract_body(h).unwrap().hyperlink_rels.len(), 2);
    }

    /// Bold on a partial selection lands on exactly the selected chars — the run splits at
    /// both edges — and nothing else.
    #[test]
    fn formatting_lands_on_the_selected_chars_only() {
        let h = stage("abc def");
        select(h, 2, 4);
        apply_formatting(h, r#"{"bold":true}"#, GEOM.0, GEOM.1, GEOM.2).expect("layout json");
        let body = extract_body(h).unwrap();
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("the first block is a paragraph");
        };
        let runs: Vec<(&str, bool)> = p
            .runs
            .iter()
            .filter(|r| !r.text.is_empty())
            .map(|r| (r.text.as_str(), r.bold))
            .collect();
        assert_eq!(runs, [("ab", false), ("c ", true), ("def", false)]);
    }

    #[test]
    fn a_new_hyperlink_survives_save_with_its_relationship() {
        let h = stage("abc def");
        select(h, 0, 3);
        op(h, "insert-hyperlink", "https://example.com").unwrap();
        let rid = runs(h)[0].1.clone().unwrap();
        let bytes = serialize_document(h).unwrap();
        // The saved package keeps its own relationships and gains the link's.
        let mut z = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
        let mut rels = String::new();
        z.by_name("word/_rels/document.xml.rels")
            .unwrap()
            .read_to_string(&mut rels)
            .unwrap();
        assert!(
            rels.contains("Target=\"styles.xml\""),
            "the original relationships survive: {rels}"
        );
        assert!(
            rels.contains(&format!(
                "Id=\"{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.com\" TargetMode=\"External\""
            )),
            "{rels}"
        );
        // And a reopen sees the link again.
        let h2 = create_document(&bytes, "docx").unwrap();
        assert_eq!(runs(h2)[0].1.as_deref(), Some(rid.as_str()));
    }

    #[test]
    fn bookmark_spans_the_selection_with_marker_runs() {
        let h = stage("abc def");
        select(h, 4, 7);
        assert_eq!(
            op(h, "insert-bookmark", ""),
            Err("the bookmark needs a name".into())
        );
        for bad in ["2cool", "has space", &"x".repeat(41)] {
            assert_eq!(
                op(h, "insert-bookmark", bad),
                Err(
                    "a bookmark name starts with a letter, has no spaces and at most 40 chars"
                        .into()
                )
            );
        }
        op(h, "insert-bookmark", "bm1").unwrap();
        let texts: Vec<String> = runs(h).into_iter().map(|r| r.0).collect();
        assert_eq!(texts, ["abc ", "", "def", ""], "markers add no text");
        assert_eq!(marks(h), ["start:bm1", "end:1"]);
        assert_eq!(get_bookmarks(h).unwrap(), r#"[{"id":"1","name":"bm1"}]"#);
        // A bare caret takes a point bookmark: the run splits at the caret, start before end.
        set_cursor(h, at(2));
        op(h, "insert-bookmark", "two").unwrap();
        let texts: Vec<String> = runs(h).into_iter().map(|r| r.0).collect();
        assert_eq!(texts, ["ab", "", "", "c ", "", "def", ""]);
        assert_eq!(marks(h), ["start:two", "end:2", "start:bm1", "end:1"]);
        // Names are unique per document.
        set_cursor(h, at(0));
        assert_eq!(
            op(h, "insert-bookmark", "bm1"),
            Err("a bookmark named `bm1` already exists".into())
        );
        // Round trip: markers and catalogue survive save + reopen (the parser lists them in
        // document order, so compare the catalogue as a set).
        let bytes = serialize_document(h).unwrap();
        let h2 = create_document(&bytes, "docx").unwrap();
        let v: serde_json::Value = serde_json::from_str(&get_bookmarks(h2).unwrap()).unwrap();
        let mut names: Vec<&str> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["name"].as_str().unwrap())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["bm1", "two"]);
        assert_eq!(marks(h2), ["start:two", "end:2", "start:bm1", "end:1"]);
    }
}

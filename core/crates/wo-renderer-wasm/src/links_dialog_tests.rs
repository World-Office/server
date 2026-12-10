//! The Link dialog's engine side (DD-LINK): the widened `insert-hyperlink` value — a plain
//! string stays the external-address contract (`links_tests.rs`), the JSON form carries
//! `{address, anchor, display, tooltip}` — plus the dialog's read (`get_selection_link`)
//! and write (`remove-hyperlink`) sides. The ScreenTip is a real run field that survives a
//! save + reopen, and a relationship no run references any more goes with the link.
#[cfg(test)]
use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    use wo_ooxml::model::{DocxBlock, Relationship};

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

    /// One laid hyperlink run: `(text, rid, anchor, tooltip)`.
    type LaidRun = (String, Option<String>, Option<String>, Option<String>);

    /// The first paragraph's non-empty runs.
    fn runs(h: u32) -> Vec<LaidRun> {
        let body = extract_body(h).expect("body");
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => p
                .runs
                .iter()
                .filter(|r| !r.text.is_empty())
                .map(|r| {
                    (
                        r.text.clone(),
                        r.hyperlink_rid.clone(),
                        r.hyperlink_anchor.clone(),
                        r.hyperlink_tooltip.clone(),
                    )
                })
                .collect(),
            _ => panic!("the first block is a paragraph"),
        }
    }

    fn rels(h: u32) -> Vec<Relationship> {
        extract_body(h).unwrap().hyperlink_rels
    }

    /// `{"address":…}` etc. without empty keys.
    fn link_json(address: &str, anchor: &str, display: &str, tooltip: &str) -> String {
        let mut fields: Vec<String> = Vec::new();
        for (k, v) in [
            ("address", address),
            ("anchor", anchor),
            ("display", display),
            ("tooltip", tooltip),
        ] {
            if !v.is_empty() {
                fields.push(format!(r#""{k}":"{v}""#));
            }
        }
        format!("{{{}}}", fields.join(","))
    }

    // ── the widened value ───────────────────────────────────────────────────────────────────

    /// The JSON form links with a ScreenTip and an edited display text: the linked text
    /// becomes `display`, the tooltip lands on the run, the rel stays deduped by target.
    #[test]
    fn json_value_links_with_tooltip_and_display() {
        let h = stage("abc def");
        select(h, 4, 7);
        op(
            h,
            "insert-hyperlink",
            &link_json("https://example.com/", "", "the link", "Open the example"),
        )
        .unwrap_or_else(|e| panic!("link: {e}"));
        let rid = runs(h)[1].1.clone().expect("'def' is linked");
        assert_eq!(
            runs(h),
            vec![
                ("abc ".into(), None, None, None),
                (
                    "the link".into(),
                    Some(rid.clone()),
                    None,
                    Some("Open the example".into())
                ),
            ]
        );
        let rel = rels(h)
            .iter()
            .find(|r| r.id == rid)
            .expect("relationship")
            .clone();
        assert_eq!(rel.target, "https://example.com/");
        // The display rewrite keeps the link's colour contract: the run is still the linked one.
        assert_eq!(runs(h)[1].0, "the link");
    }

    /// An internal link ("Place in document") rides `hyperlink_anchor` — no relationship is
    /// created — with the same ScreenTip support.
    #[test]
    fn anchor_value_links_inside_the_document() {
        let h = stage("abc def");
        select(h, 0, 3);
        let before = rels(h).len();
        op(
            h,
            "insert-hyperlink",
            &link_json("", "bm1", "", "Go to bm1"),
        )
        .unwrap_or_else(|e| panic!("anchor link: {e}"));
        assert_eq!(
            runs(h),
            vec![
                (
                    "abc".to_string(),
                    None,
                    Some("bm1".to_string()),
                    Some("Go to bm1".to_string())
                ),
                (" def".to_string(), None, None, None),
            ]
        );
        assert_eq!(
            rels(h).len(),
            before,
            "an internal link needs no relationship"
        );
    }

    /// Address XOR anchor; neither is not an address; the old plain-string contract still
    /// works untouched (the OLD errors, exactly).
    #[test]
    fn the_target_rules_hold() {
        let h = stage("abc def");
        select(h, 0, 3);
        assert_eq!(
            op(
                h,
                "insert-hyperlink",
                &link_json("https://a.example", "bm1", "", "")
            ),
            Err("a link goes to an address or a place in the document, not both".into())
        );
        assert_eq!(
            op(
                h,
                "insert-hyperlink",
                &link_json("", "", "display only", "")
            ),
            Err("the link needs an address".into())
        );
        assert_eq!(
            op(h, "insert-hyperlink", "{}"),
            Err("the link needs an address".into())
        );
        // Bare caret first: the old order (selection before address).
        clear_anchor(h);
        set_cursor(h, at(1));
        assert_eq!(
            op(
                h,
                "insert-hyperlink",
                &link_json("https://a.example", "", "", "")
            ),
            Err("select the text to link first".into())
        );
        // And the plain string keeps working.
        select(h, 0, 3);
        op(h, "insert-hyperlink", " https://plain.example ").unwrap();
        let rid = runs(h)[0].1.clone().expect("'abc' is linked");
        assert_eq!(
            rels(h)
                .iter()
                .find(|r| r.id == rid)
                .map(|r| r.target.as_str()),
            Some("https://plain.example")
        );
        assert_eq!(runs(h)[0].3, None, "no tooltip on the old contract");
    }

    // ── get_selection_link ──────────────────────────────────────────────────────────────────

    /// The dialog's read side: the linked selection answers kind + address + display +
    /// tooltip; an unlinked selection answers `none` with the selection as display.
    #[test]
    fn get_selection_link_reads_the_link_back() {
        let h = stage("abc def");
        select(h, 4, 7);
        assert_eq!(
            get_selection_link(h).unwrap(),
            r#"{"display":"def","kind":"none"}"#
        );
        op(
            h,
            "insert-hyperlink",
            &link_json("https://example.com/", "", "", "The tip"),
        )
        .unwrap();
        // `apply_structure_op_with_value` cleared the anchor — select again, then read.
        select(h, 4, 7);
        assert_eq!(
            get_selection_link(h).unwrap(),
            r#"{"address":"https://example.com/","display":"def","kind":"external","tooltip":"The tip"}"#
        );
        // A bare caret reads `none` alone.
        clear_anchor(h);
        set_cursor(h, at(0));
        assert_eq!(get_selection_link(h).unwrap(), r#"{"kind":"none"}"#);
    }

    /// An internal link reads back as `anchor`.
    #[test]
    fn get_selection_link_reads_an_anchor_back() {
        let h = stage("abc def");
        select(h, 0, 3);
        op(h, "insert-hyperlink", &link_json("", "bm1", "", "")).unwrap();
        select(h, 0, 3);
        assert_eq!(
            get_selection_link(h).unwrap(),
            r#"{"anchor":"bm1","display":"abc","kind":"anchor"}"#
        );
    }

    // ── remove-hyperlink ────────────────────────────────────────────────────────────────────

    /// Remove clears rid/anchor/tooltip off the selected runs; the relationship goes when no
    /// run references it and stays when another run still does.
    #[test]
    fn remove_clears_the_link_and_prunes_the_rel() {
        let h = stage("abc def ghi");
        // "def" and "ghi" share one target (one deduped rel).
        select(h, 4, 7);
        op(
            h,
            "insert-hyperlink",
            &link_json("https://example.com/", "", "", "tip"),
        )
        .unwrap();
        select(h, 8, 11);
        op(h, "insert-hyperlink", "https://example.com/").unwrap();
        assert_eq!(rels(h).len(), 1);
        let rid = runs(h)[1].1.clone().unwrap();

        // A bare caret is refused (nothing selected to clear).
        clear_anchor(h);
        set_cursor(h, at(0));
        assert_eq!(
            op(h, "remove-hyperlink", ""),
            Err("select the linked text to remove its link".into())
        );

        // Removing the link off "def" keeps the rel: "ghi" still references it.
        select(h, 4, 7);
        op(h, "remove-hyperlink", "").unwrap();
        assert_eq!(runs(h)[1].0, "def");
        assert_eq!(runs(h)[1].1, None, "rid cleared");
        assert_eq!(runs(h)[1].2, None, "anchor cleared");
        assert_eq!(runs(h)[1].3, None, "tooltip cleared");
        assert_eq!(rels(h).len(), 1, "ghi still references the rel");
        assert_eq!(
            runs(h)[3].1.as_deref(),
            Some(rid.as_str()),
            "ghi is still linked"
        );

        // Removing the last reference drops the relationship.
        select(h, 8, 11);
        op(h, "remove-hyperlink", "").unwrap();
        assert_eq!(runs(h)[3].1, None);
        assert!(rels(h).is_empty(), "an unreferenced rel goes with the link");
    }

    /// An anchor link is removable the same way.
    #[test]
    fn remove_clears_an_anchor_link() {
        let h = stage("abc def");
        select(h, 0, 3);
        op(h, "insert-hyperlink", &link_json("", "bm1", "", "jump")).unwrap();
        select(h, 0, 3);
        op(h, "remove-hyperlink", "").unwrap();
        assert_eq!(
            runs(h),
            vec![
                ("abc".into(), None, None, None),
                (" def".into(), None, None, None)
            ]
        );
    }

    // ── persistence ─────────────────────────────────────────────────────────────────────────

    /// Save + reopen keeps address, display text and ScreenTip (external), and anchor +
    /// ScreenTip (internal) — the dialog can edit what it saved.
    #[test]
    fn tooltip_display_and_anchor_survive_a_save_reopen() {
        let h = stage("abc def");
        select(h, 0, 3);
        op(
            h,
            "insert-hyperlink",
            &link_json("https://example.com/", "", "ABC", "Outer tip"),
        )
        .unwrap();
        let rid = runs(h)[0].1.clone().expect("external link");
        select(h, 4, 7);
        op(
            h,
            "insert-hyperlink",
            &link_json("", "bm1", "", "Inner tip"),
        )
        .unwrap();

        let bytes = serialize_document(h).unwrap();
        let mut z = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
        let mut xml = String::new();
        z.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(
            xml.contains(r#"w:tooltip="Outer tip""#) && xml.contains(r#"w:tooltip="Inner tip""#),
            "both tooltips in the saved XML: {xml}"
        );
        assert!(
            xml.contains(r#"w:anchor="bm1""#),
            "the anchor in the saved XML"
        );

        let h2 = create_document(&bytes, "docx").unwrap();
        assert_eq!(
            runs(h2),
            vec![
                (
                    "ABC".to_string(),
                    Some(rid.clone()),
                    None,
                    Some("Outer tip".to_string())
                ),
                (" ".to_string(), None, None, None),
                (
                    "def".to_string(),
                    None,
                    Some("bm1".to_string()),
                    Some("Inner tip".to_string())
                ),
            ]
        );
        // The reopened relationship still points at the address.
        assert_eq!(
            extract_body(h2)
                .unwrap()
                .hyperlink_rels
                .iter()
                .find(|r| r.id == rid)
                .map(|r| r.target.as_str()),
            Some("https://example.com/")
        );
    }
}

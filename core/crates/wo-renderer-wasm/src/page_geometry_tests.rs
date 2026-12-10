//! DD-PAGE: the per-handle page-geometry record and its persistence. A page-setup
//! dialog's apply (`set_page_geometry`) must (a) drive the LAYOUT of that handle —
//! the page box and the content block follow the record, per side —, (b) fall back to
//! the legacy `(page_size, orientation, margin_pt)` tuple when no record exists (the
//! boot default keeps every existing layout pinned A4), and (c) survive the doc round
//! trip: set → `serialize_document` → `create_document` → `get_page_geometry` reads the
//! persisted sectPr back.
#[cfg(test)]
use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/en-US/new.docx");
    const GEOM: (&str, &str, f32) = ("A4", "portrait", 72.0);

    fn geom(h: u32) -> serde_json::Value {
        serde_json::from_str(&get_page_geometry(h).expect("geometry json")).expect("json")
    }

    /// (a) the record drives the layout: a Letter record lays the same body onto 612×792 pt
    /// pages (816×1056 px) while the legacy args still say A4 — and the per-side left
    /// margin moves the content block (`marginPx` is the layout's left margin).
    #[test]
    fn the_record_drives_the_layout_and_the_tuple_is_the_fallback() {
        let h = create_document(BLANK, "docx").unwrap();
        // No record yet: the legacy tuple rules (A4 → 793 px wide).
        let before = layout_document(h, GEOM.0, GEOM.1, GEOM.2).unwrap();
        let pages: serde_json::Value = serde_json::from_str(&before).unwrap();
        assert_eq!(pages[0]["width"], json!(793), "legacy default A4");

        set_page_geometry(h, 612.0, 792.0, 72.0, 72.0, 108.0, 72.0).unwrap();
        let after = layout_document(h, GEOM.0, GEOM.1, GEOM.2).unwrap(); // args ignored
        let pages: serde_json::Value = serde_json::from_str(&after).unwrap();
        assert_eq!(
            pages[0]["width"],
            json!(816),
            "the record wins over the args"
        );
        assert_eq!(pages[0]["height"], json!(1056));
        // Per-side left margin: 108 pt = 144 px (the uniform tuple would give 96).
        assert_eq!(
            pages[0]["marginPx"],
            json!(144.0),
            "left margin honoured per side"
        );
    }

    /// (b) `get_page_geometry` reports the record; `set_page_geometry_for_size` derives
    /// it from the same table the layout uses (Letter landscape = 792×612).
    #[test]
    fn get_reports_the_record_and_the_size_path_derives_from_the_table() {
        let h = create_document(BLANK, "docx").unwrap();
        set_page_geometry_for_size(h, "Letter", "landscape", 72.0).unwrap();
        let g = geom(h);
        assert_eq!(g["w"], json!(792.0), "table values");
        assert_eq!(g["h"], json!(612.0));
        assert_eq!(g["orient"], json!("landscape"));
        assert_eq!(g["t"], json!(72.0), "uniform tuple");
        assert_eq!(g["l"], json!(72.0));
    }

    /// (c) THE PERSISTENCE TEST: set → serialize → re-create → get. The sectPr the
    /// serializer writes carries the record, so a re-opened document reports the page
    /// setup it was saved with (and the fallback read sees it — no record on the new
    /// handle yet).
    #[test]
    fn geometry_survives_the_docx_round_trip() {
        let h = create_document(BLANK, "docx").unwrap();
        set_page_geometry(h, 612.0, 792.0, 90.0, 72.0, 85.05, 72.0).unwrap();
        let bytes = serialize_document(h).expect("save");
        let h2 = create_document(&bytes, "docx").expect("reload");
        let g = geom(h2);
        assert_eq!(g["w"], json!(612.0), "page size persisted");
        assert_eq!(g["h"], json!(792.0));
        assert_eq!(
            g["l"],
            json!(85.05),
            "3 cm = 85.05 pt = 1701 twips round trip"
        );
        assert_eq!(g["t"], json!(90.0));
        assert_eq!(g["b"], json!(72.0));
        assert_eq!(g["r"], json!(72.0));
        // The sectPr itself carries the twips.
        let doc = OoxmlParser::new().parse(&bytes).expect("parse saved bytes");
        let sect = doc
            .docx_body
            .as_ref()
            .and_then(|b| b.page_geometry_tw())
            .expect("sectPr geometry");
        assert_eq!((sect.w, sect.h), (12240, 15840), "twips = pt*20");
        assert_eq!(sect.left, 1701);
        // A fresh apply on the reloaded handle replaces the (fallback-read) values.
        set_page_geometry(h2, 595.0, 842.0, 72.0, 72.0, 72.0, 72.0).unwrap();
        assert_eq!(geom(h2)["w"], json!(595.0));
    }

    /// The sectPr write keeps the document's other section features: the fixture's
    /// `<w:type>` / `<w:cols>` / `<w:docGrid>` survive a set + save.
    #[test]
    fn the_sectpr_write_keeps_the_sibling_features() {
        let h = create_document(BLANK, "docx").unwrap();
        set_page_geometry(h, 612.0, 792.0, 72.0, 72.0, 72.0, 72.0).unwrap();
        let bytes = serialize_document(h).expect("save");
        let doc = OoxmlParser::new().parse(&bytes).expect("re-parse");
        let sect = doc
            .docx_body
            .as_ref()
            .unwrap()
            .raw_sect_pr
            .as_deref()
            .unwrap();
        assert!(sect.contains("<w:type w:val=\"nextPage\"/>"), "{sect}");
        assert!(sect.contains("<w:cols"), "{sect}");
        assert!(sect.contains("<w:docGrid"), "{sect}");
        // And the order stays schema-true: type < pgSz < pgMar < cols.
        let (ty, sz, mar, cols) = (
            sect.find("<w:type").unwrap(),
            sect.find("<w:pgSz").unwrap(),
            sect.find("<w:pgMar").unwrap(),
            sect.find("<w:cols").unwrap(),
        );
        assert!(ty < sz && sz < mar && mar < cols, "{sect}");
    }

    /// An honestly empty answer: a document with NO sectPr and NO applied record errors
    /// (nothing to report — never a fake default).
    #[test]
    fn no_geometry_anywhere_is_an_honest_error() {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: Some("word/document.xml".into()),
            shared_strings: Vec::new(),
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: Vec::new(),
            docx_body: Some(DocxBody::new()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let h = create_document(&bytes, "docx").unwrap();
        assert!(get_page_geometry(h).is_err());
    }
}

#[cfg(test)]
use super::*;

/// Round-trip save fidelity: serialize_document must merge the edited
/// word/document.xml into the ORIGINAL package so that parts the editor
/// model can't represent (styles, theme, fonts, media, numbering, app.xml,
/// customXml, thumbnail) survive an edit+save cycle.
///
/// The original file bytes live in DOC_STORE from create_docx_model.
mod tests {
    #[allow(unused_imports)]
    use super::*;

    use std::io::{Cursor, Read, Write};

    use wo_ooxml::model::{DocxBlock, DocxParagraph, DocxRun, OoxmlDocument};
    use wo_ooxml::parser::OoxmlParser;
    use wo_ooxml::serializer::OoxmlSerializer;

    /// Build a docx with the standard 6 serializer parts PLUS extras that the
    /// engine cannot represent, mimicking a real-world rich document.
    fn rich_original() -> Vec<u8> {
        let mut doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: None,
            xlsx_workbook: None,
        };
        doc.docx_body = Some(wo_ooxml::model::DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: "hello".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            ..Default::default()
        });
        let base = OoxmlSerializer::new()
            .serialize(&doc)
            .expect("serialize base");

        let reader = Cursor::new(base);
        let mut in_zip = zip::ZipArchive::new(reader).expect("open base zip");
        let mut buf = Cursor::new(Vec::new());
        let mut out = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for i in 0..in_zip.len() {
            let mut f = in_zip.by_index(i).expect("entry");
            let name = f.name().to_string();
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).expect("read entry");
            out.start_file(name, opts).expect("start");
            out.write_all(&bytes).expect("write");
        }
        // Parts the engine cannot model — must survive the save round-trip.
        out.start_file("word/theme/theme1.xml", opts).unwrap();
        out.write_all(b"<theme/>").unwrap();
        out.start_file("word/media/image1.png", opts).unwrap();
        out.write_all(b"\x89PNG-fake").unwrap();
        out.start_file("word/numbering.xml", opts).unwrap();
        out.write_all(b"<numbering/>").unwrap();
        out.finish().expect("finish");
        buf.into_inner()
    }

    fn part_names(bytes: &[u8]) -> Vec<String> {
        let z = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).expect("zip");
        z.file_names().map(|s| s.to_string()).collect()
    }

    fn part(bytes: &[u8], name: &str) -> String {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).expect("zip");
        let mut f = z.by_name(name).expect("part exists");
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn save_preserves_unmodeled_parts_and_edits_document_xml() {
        let original = rich_original();

        // open → edit one char, exactly like the browser does
        let parser = OoxmlParser::new();
        let ooxml = parser.parse(&original).expect("parse");
        let handle = next_doc_handle();
        DOC_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, original.clone());
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, ooxml);
        set_cursor(
            handle,
            CursorPos {
                page: 0,
                para: 0,
                line: 0,
                char_idx: 5,
                x: 0.0,
                y: 0.0,
            },
        );
        insert_text(handle, "X", "A4", "portrait", 72.0).expect("insert");

        let saved = serialize_document(handle).expect("serialize");

        // edits present
        assert!(
            part(&saved, "word/document.xml").contains('X'),
            "edit must land"
        );
        // unmodeled parts preserved from the original package
        for p in [
            "word/theme/theme1.xml",
            "word/media/image1.png",
            "word/numbering.xml",
        ] {
            assert!(
                part_names(&saved).iter().any(|n| n == p),
                "part {p} must survive the save"
            );
        }
        assert_eq!(part(&saved, "word/theme/theme1.xml"), "<theme/>");
        release_document(handle).ok();
    }

    #[test]
    fn save_falls_back_to_minimal_when_no_original_bytes() {
        // handle created without create_docx_model (no DOC_STORE entry):
        // serialize_document must still return a valid minimal docx.
        let handle = 7042u32;
        let doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: None,
            xlsx_workbook: None,
        };
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, doc);
        let saved = serialize_document(handle).expect("serialize");
        assert!(part_names(&saved).iter().any(|n| n == "word/document.xml"));
        release_document(handle).ok();
    }

    /// The chart the merge tests ride: distinctive on every field the browser's Chart
    /// Design tab edits (axes OFF is the discriminator — the carrier writes it ON).
    fn chart3_merge_chart(show_axes: bool) -> wo_ooxml::model::DocxChart {
        wo_ooxml::model::DocxChart {
            chart_type: "line".into(),
            title: "Quarterly sales".into(),
            series: vec![wo_ooxml::model::DocxChartSeries {
                name: "North".into(),
                values: vec![12.5, 30.0, 7.25],
            }],
            categories: vec!["Q1".into(), "Q2".into(), "Q3".into()],
            show_title: true,
            show_legend: true,
            show_axes,
            show_data_labels: true,
            show_axis_titles: true,
            show_error_bars: false,
            show_trendline: false,
            show_up_down_bars: false,
            axis_title: "Fiscal quarter".into(),
            legend_position: "bottom".into(),
            show_percent: false,
            gap_width: 137,
            rotation: Default::default(),
            width_emu: 4_572_000,
            height_emu: 2_286_000,
            wrap_mode: "square".into(),
            float: None,
            selected: false,
        }
    }

    fn insert_doc_model(handle: u32, original: &[u8], model: OoxmlDocument) {
        DOC_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, original.to_vec());
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, model);
    }

    /// X-CHART3-PROBE enabler: a chart the session GAINED (#insert-chart on a document
    /// whose original package carries no chart part) must reach the saved package — the
    /// part, its relationship, its [Content_Types] Override, its drawing in the (replaced)
    /// document.xml — or the parse leg boots `charts []` from every save→reparse. The
    /// other unmodeled parts still ride (the merge stays a merge).
    #[test]
    fn chart3_save_carries_a_gained_chart_part_into_the_original_package() {
        let original = rich_original();
        let parser = OoxmlParser::new();
        let mut ooxml = parser.parse(&original).expect("parse");
        ooxml.docx_body.as_mut().unwrap().charts = vec![chart3_merge_chart(false)];

        let handle = next_doc_handle();
        insert_doc_model(handle, &original, ooxml);
        let saved = serialize_document(handle).expect("serialize");

        let names = part_names(&saved);
        assert!(
            names.iter().any(|n| n == "word/charts/chart1.xml"),
            "the gained chart part must be saved: {:?}",
            names
        );
        let rels = part(&saved, "word/_rels/document.xml.rels");
        assert!(
            rels.contains("relationships/chart") && rels.contains("Target=\"charts/chart1.xml\""),
            "the chart relationship must be saved: {rels}"
        );
        let types = part(&saved, "[Content_Types].xml");
        assert!(
            types.contains("PartName=\"/word/charts/chart1.xml\"")
                && types.contains("drawingml.chart+xml"),
            "the chart Override must be patched in: {types}"
        );
        assert!(
            part(&saved, "word/document.xml").contains("<c:chart"),
            "the replaced document.xml must carry the chart drawing"
        );
        // the merge stays a merge: the unmodeled parts still ride
        for p in ["word/theme/theme1.xml", "word/media/image1.png"] {
            assert!(names.iter().any(|n| n == p), "part {p} must still ride");
        }
        // the parse leg seeds the model from the saved package
        let back = parser.parse(&saved).expect("re-parse the saved package");
        let charts = back.docx_body.expect("body").charts;
        assert_eq!(charts.len(), 1, "exactly one chart parses back");
        assert_eq!(charts[0].chart_type, "line");
        assert!(!charts[0].show_axes, "axes OFF parses back");
        release_document(handle).ok();
    }

    /// X-CHART3-PROBE enabler: a CARRIER chart's part is stale after an edit — the model's
    /// freshly serialized part must REPLACE the original's bytes in the saved package
    /// (before the bridge the original was kept verbatim and every chart-part edit was
    /// lost on the save→reparse).
    #[test]
    fn chart3_save_replaces_a_carrier_chart_part_with_the_model_bytes() {
        let parser = OoxmlParser::new();
        let mut carrier_doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: None,
            xlsx_workbook: None,
        };
        let mut body = wo_ooxml::model::DocxBody::new();
        body.charts = vec![chart3_merge_chart(true)]; // axes ON in the original part
        carrier_doc.docx_body = Some(body);
        let original = OoxmlSerializer::new()
            .serialize(&carrier_doc)
            .expect("serialize the carrier");

        // the session edits the chart: axes OFF — the model is the truth now
        let mut ooxml = parser.parse(&original).expect("parse the carrier");
        assert!(
            ooxml.docx_body.as_ref().unwrap().charts[0].show_axes,
            "the carrier booted axes ON"
        );
        ooxml.docx_body.as_mut().unwrap().charts[0].show_axes = false;

        let handle = next_doc_handle();
        insert_doc_model(handle, &original, ooxml);
        let saved = serialize_document(handle).expect("serialize");

        let saved_part = part(&saved, "word/charts/chart1.xml");
        assert!(
            saved_part.contains("<c:delete val=\"1\"/>"),
            "the saved part must carry the MODEL's axes-off axis state: {saved_part}"
        );
        // and the parse leg reads the edit back off the saved package
        let back = parser.parse(&saved).expect("re-parse the saved package");
        let charts = back.docx_body.expect("body").charts;
        assert_eq!(charts.len(), 1, "exactly one chart parses back");
        assert!(!charts[0].show_axes, "the edit must survive the save→reparse");
        release_document(handle).ok();
    }
}

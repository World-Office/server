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
            let name = f.name().unwrap().into_owned();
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
        z.file_names().flatten().map(|s| s.to_string()).collect()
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
        assert!(
            !charts[0].show_axes,
            "the edit must survive the save→reparse"
        );
        release_document(handle).ok();
    }

    // ── X-BACKCLOSE-WIRE: the model-owned parts follow the edit ──────────────────────────

    #[test]
    fn the_model_owned_parts_are_the_ones_the_serializer_writes_from_the_body() {
        for p in [
            "word/comments.xml",
            "word/commentsExtended.xml",
            "word/settings.xml",
            "word/footnotes.xml",
            "word/header1.xml",
            "word/footer1.xml",
            "word/header12.xml",
        ] {
            assert!(is_model_owned_part(p), "{p} is model-owned");
        }
        for p in [
            "word/document.xml",
            "word/_rels/document.xml.rels",
            "word/styles.xml",
            "word/numbering.xml",
            "word/theme/theme1.xml",
            "word/charts/chart1.xml",
            "word/media/image1.png",
            "word/headers.xml",
            "word/footerNotes.xml",
            "word/header1.xml.rels",
            "word/endnotes.xml",
            "docProps/core.xml",
        ] {
            assert!(!is_model_owned_part(p), "{p} is NOT model-owned");
        }
    }

    #[test]
    fn an_override_is_read_off_the_edited_content_types_verbatim() {
        let ct = "<Types>\n  <Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>\n  <Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>\n</Types>";
        assert_eq!(
            override_for(ct, "word/header1.xml").as_deref(),
            Some("<Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>")
        );
        assert_eq!(
            override_for(ct, "word/comments.xml").as_deref(),
            Some("<Override PartName=\"/word/comments.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml\"/>")
        );
        assert_eq!(override_for(ct, "word/footer1.xml"), None);
        assert_eq!(override_for("", "word/footer1.xml"), None);
    }

    /// A document carrying the X-PERSIST carrier states: two anchored comments, a settings
    /// part with Track Changes off — the serializer's own package of it is the ORIGINAL.
    fn comments_settings_carrier() -> Vec<u8> {
        let mut body = wo_ooxml::model::DocxBody::new();
        body.blocks = vec![DocxBlock::Paragraph(DocxParagraph {
            runs: vec![
                DocxRun {
                    comment_anchor: Some(wo_ooxml::model::CommentAnchor::Start("1".into())),
                    ..Default::default()
                },
                DocxRun {
                    text: "alpha beta gamma".into(),
                    ..Default::default()
                },
                DocxRun {
                    comment_anchor: Some(wo_ooxml::model::CommentAnchor::End("1".into())),
                    ..Default::default()
                },
            ],
            ..Default::default()
        })];
        body.comments = vec![
            wo_ooxml::model::Comment {
                id: "1".into(),
                author: "Ada Lovelace".into(),
                date: "2026-12-05T09:00:00Z".into(),
                text: "Rewrite this opening.".into(),
                resolved: false,
                parent_id: None,
            },
            wo_ooxml::model::Comment {
                id: "2".into(),
                author: "Grace Hopper".into(),
                date: "2026-12-05T09:05:00Z".into(),
                text: "Tighten this sentence.".into(),
                resolved: false,
                parent_id: None,
            },
        ];
        body.settings = Some(wo_ooxml::model::DocxSettings {
            track_changes: Some(false),
            ..Default::default()
        });
        OoxmlSerializer::new()
            .serialize(&OoxmlDocument {
                format: wo_ooxml::model::OoxmlFormat::Docx,
                version: String::new(),
                content_types: Vec::new(),
                main_part: None,
                shared_strings: Vec::new(),
                part_count: 0,
                core_properties: Default::default(),
                relationships: Vec::new(),
                docx_body: Some(body),
                xlsx_workbook: None,
            })
            .expect("serialize the carrier")
    }

    /// X-BACKCLOSE-WIRE (the comments + settings rows — review.resolve / review.delete /
    /// review.comment / statusbar.btn-doc-review / review.display-mode / page.none…): a
    /// CARRIER's comments.xml and settings.xml are stale after the session resolved one
    /// comment, deleted another and turned Track Changes on — the saved package must carry the
    /// MODEL's bytes (before, the original's parts were kept verbatim and every one of those
    /// edits was lost on the save→reparse), and the parse leg reads the edits back.
    #[test]
    fn backclose_save_replaces_the_carriers_comments_and_settings_with_the_model_bytes() {
        let original = comments_settings_carrier();
        let parser = OoxmlParser::new();
        let mut ooxml = parser.parse(&original).expect("parse the carrier");
        let body = ooxml.docx_body.as_mut().unwrap();
        assert_eq!(body.comments.len(), 2, "the carrier booted two comments");
        assert_eq!(body.settings.as_ref().unwrap().track_changes, Some(false));

        // the session: resolve comment 1, delete comment 2 (its anchor markers go with it),
        // turn Track Changes on — the ops' own writers.
        body.comments[0].resolved = true;
        body.comments.truncate(1);
        body.settings.as_mut().unwrap().set_track_changes(true);

        let handle = next_doc_handle();
        insert_doc_model(handle, &original, ooxml);
        let saved = serialize_document(handle).expect("serialize");
        release_document(handle).ok();

        let comments_xml = part(&saved, "word/comments.xml");
        assert!(
            comments_xml.contains("Ada Lovelace") && !comments_xml.contains("Grace Hopper"),
            "the saved comments.xml must be the MODEL's: {comments_xml}"
        );
        assert!(
            part(&saved, "word/commentsExtended.xml").contains("w15:done=\"1\""),
            "the resolve rides commentsExtended"
        );
        assert!(
            part(&saved, "word/settings.xml").contains("<w:trackRevisions/>"),
            "the saved settings.xml must carry the typed switch: {}",
            part(&saved, "word/settings.xml")
        );
        // the parse leg reads the edits back off the saved package
        let back = parser.parse(&saved).expect("re-parse the saved package");
        let body = back.docx_body.expect("body");
        assert_eq!(body.comments.len(), 1, "one comment parses back");
        assert_eq!(body.comments[0].author, "Ada Lovelace");
        assert!(
            body.comments[0].resolved,
            "the resolve survives the save→reparse"
        );
        assert_eq!(
            body.settings.as_ref().unwrap().track_changes,
            Some(true),
            "Track Changes survives the save→reparse"
        );
        assert!(
            !part(&saved, "word/document.xml").contains("commentRangeStart w:id=\"2\""),
            "the deleted comment's anchors left the document"
        );
    }

    /// X-BACKCLOSE-WIRE (the header + footnote rows — ctx.edit-header / page.watermark /
    /// shortcut.insertpagenumber / references.footnote): a header the session created on a
    /// document whose package never carried one, the footnotes part the footnote op mints and
    /// the commentsExtended part the first resolve mints are GAINED parts — each must reach the
    /// saved package with its relationship (where the part has one) and its [Content_Types]
    /// Override, or the ?doc= reboot boots without them.
    #[test]
    fn backclose_save_gains_the_header_footnotes_and_comments_extended_parts() {
        let original = rich_original(); // no header, no footnotes, no comments at all
        let parser = OoxmlParser::new();
        let mut ooxml = parser.parse(&original).expect("parse");
        let body = ooxml.docx_body.as_mut().unwrap();
        assert!(body.header.is_none() && body.comments.is_empty());
        body.header = Some(wo_ooxml::model::HeaderFooter {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: "Backclose header probe".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            style_id: None,
        });
        body.footnotes_raw = Some(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:footnotes xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:footnote w:id=\"1\"><w:p><w:r><w:footnoteRef/></w:r></w:p></w:footnote></w:footnotes>"
                .into(),
        );
        body.comments = vec![wo_ooxml::model::Comment {
            id: "3".into(),
            author: "Current User".into(),
            date: "2026-12-22T17:31:22Z".into(),
            text: "Backclose probe comment".into(),
            resolved: true,
            parent_id: None,
        }];

        let handle = next_doc_handle();
        insert_doc_model(handle, &original, ooxml);
        let saved = serialize_document(handle).expect("serialize");
        release_document(handle).ok();

        let names = part_names(&saved);
        for p in [
            "word/header1.xml",
            "word/footnotes.xml",
            "word/comments.xml",
            "word/commentsExtended.xml",
        ] {
            assert!(
                names.iter().any(|n| n == p),
                "the gained part {p} must be saved: {names:?}"
            );
        }
        let rels = part(&saved, "word/_rels/document.xml.rels");
        for needle in [
            "relationships/header\"",
            "relationships/footnotes\"",
            "relationships/commentsExtended\"",
            "Target=\"header1.xml\"",
            "Target=\"footnotes.xml\"",
        ] {
            assert!(
                rels.contains(needle),
                "the gained part's relationship must ride ({needle}): {rels}"
            );
        }
        let types = part(&saved, "[Content_Types].xml");
        for (p, ct) in [
            ("/word/header1.xml", "wordprocessingml.header+xml"),
            ("/word/footnotes.xml", "wordprocessingml.footnotes+xml"),
            ("/word/comments.xml", "wordprocessingml.comments+xml"),
            (
                "/word/commentsExtended.xml",
                "wordprocessingml.commentsExtended+xml",
            ),
        ] {
            assert!(
                types.contains(&format!("PartName=\"{p}\"")) && types.contains(ct),
                "the gained part's Override must be patched in: {types}"
            );
        }
        // the document references its header; the parse leg boots with everything
        assert!(
            part(&saved, "word/document.xml").contains("<w:headerReference"),
            "the replaced document.xml carries the header reference"
        );
        let back = parser.parse(&saved).expect("re-parse the saved package");
        let body = back.docx_body.expect("body");
        let header = body.header.expect("the header parses back");
        let DocxBlock::Paragraph(p) = &header.blocks[0] else {
            panic!("a header paragraph");
        };
        assert_eq!(p.runs[0].text, "Backclose header probe");
        assert!(body
            .footnotes_raw
            .as_deref()
            .is_some_and(|f| f.contains("w:footnote w:id=\"1\"")));
        assert_eq!(body.comments.len(), 1);
        assert!(body.comments[0].resolved, "the resolve parses back");
        // the merge stays a merge: the unmodeled parts still ride
        for p in [
            "word/theme/theme1.xml",
            "word/media/image1.png",
            "word/numbering.xml",
        ] {
            assert!(names.iter().any(|n| n == p), "part {p} must still ride");
        }
    }
}

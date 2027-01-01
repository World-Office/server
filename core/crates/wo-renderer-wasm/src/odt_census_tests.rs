//! ODT-CENSUS: the model-identity contract the census-odt-acts walk judges.
//!
//! The walk's verdict per row: every model path the op changed must read back
//! EQUAL after `serialize_document_to_odt` -> `?doc=<saved>.odt` (the app's
//! own parse leg). The strongest form of that contract is MODEL IDENTITY: the
//! reloaded `DocxBody` equals the pre-save `DocxBody` under the same JSON
//! dump the probe reads (`dump_model`). Every fixture here is shaped exactly
//! the way the live op writes it (the block ops' empty page-break paragraph,
//! the Paragraph dialog's bare Auto rule, the direction op's bidi).
//!
//! Known-representation deltas the walk itself normalizes away are mirrored in
//! `normalize_model` (the chart `selected` view flag; nothing else).

use super::*;
use wo_ooxml::model::{
    DocxChart, DocxChartRotation, DocxChartSeries, DocxRevision, FieldMarker, LineSpacingRule,
    RevisionKind, RevisionMarker, UnderlineType, VerticalAlignment,
};
use serde_json::Value;

/// The model JSON the probe reads (`dump_model`), parsed and normalized the
/// way the census judge normalizes it: `charts[].selected` is view state and
/// the raw shadow paths (`raw_ppr` / `raw_rpr` / `raw_xml` — typed twins) are
/// recorded, never verdicts.
fn model_json(handle: u32) -> Value {
    let raw = dump_model(handle).expect("dump_model");
    let mut v: Value = serde_json::from_str(&raw).expect("model JSON");
    if let Some(charts) = v.get_mut("charts").and_then(|c| c.as_array_mut()) {
        for c in charts.iter_mut() {
            if let Some(obj) = c.as_object_mut() {
                obj.remove("selected");
            }
        }
    }
    strip_raw_shadows(&mut v);
    v
}

/// The raw shadows (`raw_ppr` / `raw_rpr` / `raw_xml`): the DOCX parse leg
/// keeps the raw pPr/rPr XML beside the typed fields, the ODT lane has no raw
/// OOXML to keep — the judge records those paths per row and never verdicts
/// on them, so the identity fixture normalizes them away the same way.
fn strip_raw_shadows(v: &mut Value) {
    match v {
        Value::Array(items) => items.iter_mut().for_each(strip_raw_shadows),
        Value::Object(map) => {
            for key in ["raw_ppr", "raw_rpr", "raw_xml"] {
                map.remove(key);
            }
            map.values_mut().for_each(strip_raw_shadows);
        }
        _ => {}
    }
}

/// The full lane, both halves, exactly as the walk drives them: a DOCX
/// fixture open -> the canonical ODT save -> the ODT open.
fn reboot_through_odt(body: &DocxBody) -> Value {
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties::default(),
        relationships: Vec::new(),
        docx_body: Some(body.clone()),
        xlsx_workbook: None,
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc)
        .expect("serialize the docx fixture");
    let handle = create_document(&bytes, "docx").expect("open the fixture");
    let odt = serialize_document_to_odt(handle).expect("the canonical ODT save");
    let reopened = create_document(&odt, "odt").expect("the saved ODT must re-open");
    model_json(reopened)
}

/// The one empty run the block ops write (`DocxRun::default()`).
fn empty_run_paragraph(page_break: bool) -> DocxBlock {
    DocxBlock::Paragraph(DocxParagraph {
        properties: DocxParagraphProperties {
            page_break_before: page_break,
            ..DocxParagraphProperties::default()
        },
        runs: vec![DocxRun::default()],
        ..DocxParagraph::default()
    })
}

fn text_paragraph(text: &str) -> DocxBlock {
    DocxBlock::Paragraph(DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            ..DocxRun::default()
        }],
        ..DocxParagraph::default()
    })
}

/// The styles rows: ONE paragraph carrying every run style class the
/// formatting ops write (the census judge's `MARKER_FMT` grammar — bold,
/// italic, underline, strikethrough, double_strikethrough, all_caps,
/// small_caps, color, highlight, font, font_size, font_size_cs,
/// vertical_alignment) — rebooted through the ODT lane. The rows closed
/// here are the seven the register still named (double strike, the caps
/// pair, the complex-script size, the underline SHAPE, and the character
/// classes on a marker run beside them): the judge compares every changed
/// path, so each class must read back EQUAL, not merely non-null.
///
/// THE LANE IS THE WALK'S: the live model after the op is the pre-save
/// truth (the save is a pure read of it), so the fixture below goes
/// straight to the canonical ODT save — exactly what
/// `serialize_document_to_odt` does with the store's body — and the
/// reboot is the app's own ODT parse leg. No DOCX detour: the DOCX parse
/// of a synthesized fixture is a different lane than the walk drives.
fn live_model(body: &DocxBody) -> Value {
    let mut v = serde_json::to_value(body).expect("the body dumps");
    // The chart selection flag is VIEW state — the judge normalizes it away
    // (the same rule `model_json` applies to the reloaded side).
    if let Some(charts) = v.get_mut("charts").and_then(|c| c.as_array_mut()) {
        for c in charts.iter_mut() {
            if let Some(obj) = c.as_object_mut() {
                obj.remove("selected");
            }
        }
    }
    strip_raw_shadows(&mut v);
    v
}

/// The canonical ODT save of a live body (the same call
/// `serialize_document_to_odt` makes with the store's body), then the
/// app's own ODT parse leg — the walk's reboot.
fn reboot_live_through_odt(body: &DocxBody) -> Value {
    let odt = serialize_body_to_odt(body);
    model_json(create_document(&odt, "odt").expect("the saved ODT must re-open"))
}

#[test]
fn every_run_style_class_reads_back_equal_through_the_odt_lane() {
    let run_with = |mutate: &dyn Fn(&mut DocxRun)| -> Value {
        let mut run = DocxRun {
            text: "styled".to_string(),
            ..DocxRun::default()
        };
        mutate(&mut run);
        let body = DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![run],
                ..DocxParagraph::default()
            })],
            ..DocxBody::default()
        };
        let pre_save = live_model(&body);
        let reloaded = reboot_live_through_odt(&body);
        let run = &reloaded["blocks"][0]["runs"][0];
        assert_eq!(
            run, &pre_save["blocks"][0]["runs"][0],
            "the styled run reads back field-exact"
        );
        run.clone()
    };

    // bold / italic / color / highlight / font / font_size — the classes the
    // first styles wave carried; re-pinned here beside the seven.
    let r = run_with(&|r| {
        r.bold = true;
        r.italic = true;
        r.color = Some("FF0000".to_string());
        r.highlight = Some("FFFF00".to_string());
        r.font = Some("Verdana".to_string());
        r.font_size = Some(28);
    });
    assert_eq!(r["bold"], serde_json::json!(true));
    assert_eq!(r["font_size"], serde_json::json!(28));

    // THE UNDERLINE SHAPE: every type the formatting op writes reads back
    // EQUAL (the old lane collapsed them all to single).
    for token in ["Single", "Double", "Thick", "Dotted", "Dashed", "DashDot", "Wave"] {
        let token = token.to_string();
        let r = run_with(&|r| {
            r.underline = Some(match token.as_str() {
                "Single" => UnderlineType::Single,
                "Double" => UnderlineType::Double,
                "Thick" => UnderlineType::Thick,
                "Dotted" => UnderlineType::Dotted,
                "Dashed" => UnderlineType::Dashed,
                "DashDot" => UnderlineType::DashDot,
                _ => UnderlineType::Wave,
            });
        });
        assert_eq!(
            r["underline"], serde_json::json!(token),
            "the underline shape {token} reads back"
        );
    }
    // The EXPLICIT no-underline (`UnderlineType::None`) is a value the model
    // carries — the reboot must read it back, not drop it to absent.
    let r = run_with(&|r| r.underline = Some(UnderlineType::None));
    assert_eq!(r["underline"], serde_json::json!("None"));

    // STRIKETHROUGH + DOUBLE STRIKETHROUGH: both flags read back, and the
    // double strike never demotes itself to the plain flag.
    let r = run_with(&|r| r.strikethrough = true);
    assert_eq!(r["strikethrough"], serde_json::json!(true));
    let r = run_with(&|r| r.double_strikethrough = true);
    assert_eq!(r["double_strikethrough"], serde_json::json!(true));
    assert_eq!(r["strikethrough"], serde_json::json!(false));

    // THE CAPS PAIR + THE COMPLEX-SCRIPT SIZE.
    let r = run_with(&|r| r.all_caps = true);
    assert_eq!(r["all_caps"], serde_json::json!(true));
    let r = run_with(&|r| r.small_caps = true);
    assert_eq!(r["small_caps"], serde_json::json!(true));
    let r = run_with(&|r| r.font_size_cs = Some(26));
    assert_eq!(r["font_size_cs"], serde_json::json!(26));

    // SUBSCRIPT / SUPERSCRIPT (the vertical_alignment class) and the
    // baseline restore.
    let r = run_with(&|r| r.vertical_alignment = Some(VerticalAlignment::Subscript));
    assert_eq!(r["vertical_alignment"], serde_json::json!("Subscript"));
    let r = run_with(&|r| r.vertical_alignment = Some(VerticalAlignment::Superscript));
    assert_eq!(r["vertical_alignment"], serde_json::json!("Superscript"));
    let r = run_with(&|r| r.vertical_alignment = Some(VerticalAlignment::Baseline));
    assert_eq!(r["vertical_alignment"], serde_json::json!("Baseline"));

    // EVERY CLASS AT ONCE on one run — the carrier dedupes by property set,
    // one style must carry all of it.
    let r = run_with(&|r| {
        r.bold = true;
        r.underline = Some(UnderlineType::Wave);
        r.double_strikethrough = true;
        r.small_caps = true;
        r.font_size_cs = Some(24);
        r.vertical_alignment = Some(VerticalAlignment::Subscript);
        r.highlight = Some("00FF00".to_string());
    });
    assert_eq!(r["bold"], serde_json::json!(true));
    assert_eq!(r["underline"], serde_json::json!("Wave"));
    assert_eq!(r["double_strikethrough"], serde_json::json!(true));
    assert_eq!(r["strikethrough"], serde_json::json!(false));
    assert_eq!(r["small_caps"], serde_json::json!(true));
    assert_eq!(r["font_size_cs"], serde_json::json!(24));
    assert_eq!(r["vertical_alignment"], serde_json::json!("Subscript"));
    assert_eq!(r["highlight"], serde_json::json!("00FF00"));
}

/// The same style classes on a MARKER run (a comment anchor / field
/// boundary): the run carries formatting beside the marker, and the marker
/// span's carrier must bring the formatting back too — the marker half of
/// the styles rows.
#[test]
fn a_marker_runs_carried_formatting_reads_back_with_it() {
    let marker_body = || DocxBody {
        blocks: vec![DocxBlock::Paragraph(DocxParagraph {
            runs: vec![
                DocxRun {
                    comment_anchor: Some(wo_ooxml::model::CommentAnchor::Start("7".into())),
                    bold: true,
                    underline: Some(UnderlineType::Double),
                    font_size: Some(22),
                    vertical_alignment: Some(VerticalAlignment::Superscript),
                    highlight: Some("FFFF00".to_string()),
                    ..DocxRun::default()
                },
                DocxRun {
                    text: "commented".to_string(),
                    ..DocxRun::default()
                },
                DocxRun {
                    comment_anchor: Some(wo_ooxml::model::CommentAnchor::End("7".into())),
                    ..DocxRun::default()
                },
            ],
            ..DocxParagraph::default()
        })],
        ..DocxBody::default()
    };
    let pre_save = live_model(&marker_body());
    let reloaded = reboot_live_through_odt(&marker_body());
    assert_eq!(
        reloaded["blocks"][0]["runs"], pre_save["blocks"][0]["runs"],
        "the marker run sequence — markers AND their formatting — reads back field-exact"
    );
}

#[test]
fn the_link_op_rid_and_rels_read_back_byte_equal() {
    // The ctx.link family: the op linked a selection spanning comment
    // anchors, a field boundary and plain text runs — every run carries the
    // SAME relationship id (`rId8`) beside one body relationship. The ODT
    // lane must bring the exact rid back on every run (marker runs included)
    // and one relationship — not a fresh mint per span.
    let linked_run = |text: &str| DocxRun {
        text: text.to_string(),
        hyperlink_rid: Some("rId8".to_string()),
        ..DocxRun::default()
    };
    let body = DocxBody {
        blocks: vec![
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        text: String::new(),
                        comment_anchor: Some(wo_ooxml::model::CommentAnchor::Start("1".into())),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                    linked_run("alpha beta gamma"),
                    DocxRun {
                        text: String::new(),
                        comment_anchor: Some(wo_ooxml::model::CommentAnchor::End("1".into())),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: String::new(),
                        comment_anchor: Some(wo_ooxml::model::CommentAnchor::Reference(
                            "1".into(),
                        )),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                ],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        field: Some(FieldMarker::Begin {
                            dirty: false,
                            locked: false,
                        }),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        field: Some(FieldMarker::Instruction(
                            " TOC \\o \"1-3\" \\h \\z \\u ".to_string(),
                        )),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        field: Some(FieldMarker::Separate),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                    linked_run("First chapter"),
                    DocxRun {
                        field: Some(FieldMarker::End),
                        hyperlink_rid: Some("rId8".to_string()),
                        ..DocxRun::default()
                    },
                ],
                ..DocxParagraph::default()
            }),
            text_paragraph("and an anchored comment for resolve and delete."),
        ],
        hyperlink_rels: vec![Relationship {
            id: "rId8".to_string(),
            rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink".to_string(),
            target: "https://example.com/persist".to_string(),
            target_mode: Some("External".to_string()),
        }],
        ..DocxBody::default()
    };
    let pre_save = model_json(
        create_document(
            &OoxmlSerializer::new()
                .serialize(&OoxmlDocument {
                    format: OoxmlFormat::Docx,
                    version: "1.0".to_string(),
                    content_types: Vec::new(),
                    main_part: Some("word/document.xml".to_string()),
                    shared_strings: Vec::new(),
                    part_count: 1,
                    core_properties: CoreProperties::default(),
                    relationships: Vec::new(),
                    docx_body: Some(body.clone()),
                    xlsx_workbook: None,
                })
                .expect("serialize the docx fixture"),
            "docx",
        )
        .expect("open the fixture"),
    );
    let doc = create_document(&serialize_document_to_odt_odt(&body), "odt").expect("the saved ODT must re-open");
    if std::env::var("WO_DBG").is_ok() {
        let odt = serialize_document_to_odt_odt(&body);
        std::fs::write("/tmp/p6-debug.odt", &odt).unwrap();
    }
    let reloaded = model_json(doc);
    assert_eq!(
        reloaded["blocks"][0]["runs"], pre_save["blocks"][0]["runs"],
        "block0's run sequence — comment markers AND hyperlink rid — reads back equal"
    );
    assert_eq!(
        reloaded["blocks"][1]["runs"], pre_save["blocks"][1]["runs"],
        "the TOC complex-field run sequence keeps its markers and its link"
    );
    assert_eq!(
        reloaded["hyperlink_rels"], pre_save["hyperlink_rels"],
        "exactly ONE relationship — the carried rid, never a per-span mint"
    );
}

/// The docx → canonical-ODT → open lane for a body built in memory.
/// The canonical ODT save of the store's body, exactly as
/// `serialize_document_to_odt` drives it (the bridge + the ODF serializer)
/// — the pure read the census walks.
fn serialize_body_to_odt(body: &DocxBody) -> Vec<u8> {
    let odf = odt_bridge::docx_body_to_odf(body, Default::default());
    wo_odf::OdfSerializer::new()
        .serialize(&odf)
        .expect("the canonical ODT save")
}

/// The same lane driven through a document HANDLE (a DOCX fixture open ->
/// the canonical ODT save) for fixtures shaped the way the walk boots them.
fn serialize_document_to_odt_odt(body: &DocxBody) -> Vec<u8> {
    let bytes = OoxmlSerializer::new()
        .serialize(&OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: Some("word/document.xml".to_string()),
            shared_strings: Vec::new(),
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: Vec::new(),
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        })
        .expect("serialize the docx fixture");
    let handle = create_document(&bytes, "docx").expect("open the fixture");
    serialize_document_to_odt(handle).expect("the canonical ODT save")
}

/// The tracked-change span boundary: an insertion and a deletion the review
/// engine wrote (Start metadata run, content runs, End boundary run — the
/// exact run sequence `ops::revisions` leaves in the body), rebooted through
/// the ODT lane.
#[test]
fn the_revision_markers_read_back_with_their_metadata() {
    let body = DocxBody {
        blocks: vec![
            text_paragraph("before"),
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        revision: Some(RevisionMarker::Start(DocxRevision {
                            kind: RevisionKind::Insertion,
                            id: Some("r1".to_string()),
                            author: Some("Ada".to_string()),
                            date: Some("2026-12-31T10:00:00Z".to_string()),
                        })),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "inserted".to_string(),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        revision: Some(RevisionMarker::End(RevisionKind::Insertion)),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        revision: Some(RevisionMarker::Start(DocxRevision {
                            kind: RevisionKind::Deletion,
                            id: Some("r2".to_string()),
                            author: Some("Ada".to_string()),
                            date: Some("2026-12-31T10:00:00Z".to_string()),
                        })),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        text: "deleted words".to_string(),
                        ..DocxRun::default()
                    },
                    DocxRun {
                        revision: Some(RevisionMarker::End(RevisionKind::Deletion)),
                        ..DocxRun::default()
                    },
                ],
                ..DocxParagraph::default()
            }),
            text_paragraph("after"),
        ],
        ..DocxBody::default()
    };
    let reloaded = reboot_through_odt(&body);
    let runs = &reloaded["blocks"][1]["runs"];
    let start = runs[0].get("revision").and_then(|r| r.get("Start"));
    assert_eq!(
        start.and_then(|s| s.get("kind")).and_then(|k| k.as_str()),
        Some("Insertion"),
        "the insertion kind reads back"
    );
    assert_eq!(
        start.and_then(|s| s.get("author")).and_then(|a| a.as_str()),
        Some("Ada"),
        "the author reads back"
    );
    assert_eq!(
        start
            .and_then(|s| s.get("date"))
            .and_then(|d| d.as_str()),
        Some("2026-12-31T10:00:00Z"),
        "the date reads back"
    );
    assert_eq!(
        runs[2].get("revision").and_then(|r| r.get("End")),
        Some(&serde_json::json!("Insertion")),
        "the insertion End boundary reads back at its run index"
    );
    assert_eq!(
        runs[3]
            .get("revision")
            .and_then(|r| r.get("Start"))
            .and_then(|s| s.get("kind"))
            .and_then(|k| k.as_str()),
        Some("Deletion"),
        "the deletion Start boundary reads back at its run index"
    );
    assert_eq!(
        runs[4].get("text").and_then(|t| t.as_str()),
        Some("deleted words"),
        "the tracked span's content run keeps its index and text"
    );
    assert_eq!(
        runs[5].get("revision").and_then(|r| r.get("End")),
        Some(&serde_json::json!("Deletion")),
        "the deletion End boundary reads back (the serde spelling the dump \
         reads — the same one the insertion End asserts above)"
    );
}

#[test]
fn the_embedded_chart_reads_back_field_exact() {
    // The chart lane (X-CHART-WIRE): the Chart Elements checklist's flags,
    // the wrap modes, the series/categories, the extent and the 3-D view all
    // ride the ODT lane — the draw:object's chart document reads back
    // field-exact (the judge compares every changed path, i.e. exactly the
    // flags the context menu toggles).
    let chart = DocxChart {
        chart_type: "column".to_string(),
        title: "Revenue".to_string(),
        series: vec![
            DocxChartSeries {
                name: "2025".to_string(),
                values: vec![120.0, 90.0, 160.0],
            },
            DocxChartSeries {
                name: "2026".to_string(),
                values: vec![140.0, 110.0, 130.0],
            },
        ],
        categories: vec!["Q1".to_string(), "Q2".to_string(), "Q3".to_string()],
        show_title: true,
        show_legend: true,
        legend_position: "right".to_string(),
        show_axes: true,
        show_data_labels: false,
        show_axis_titles: true,
        show_error_bars: false,
        show_trendline: false,
        show_up_down_bars: false,
        axis_title: "Quarter".to_string(),
        show_percent: false,
        gap_width: 150,
        rotation: DocxChartRotation::default(),
        width_emu: 5_486_400,
        height_emu: 3_200_400,
        wrap_mode: "square".to_string(),
        float: None,
        selected: true,
    };
    let body = DocxBody {
        blocks: vec![text_paragraph("the chart document")],
        charts: vec![chart],
        ..DocxBody::default()
    };
    let pre_save = model_json(
        create_document(
            &OoxmlSerializer::new()
                .serialize(&OoxmlDocument {
                    format: OoxmlFormat::Docx,
                    version: "1.0".to_string(),
                    content_types: Vec::new(),
                    main_part: Some("word/document.xml".to_string()),
                    shared_strings: Vec::new(),
                    part_count: 1,
                    core_properties: CoreProperties::default(),
                    relationships: Vec::new(),
                    docx_body: Some(body.clone()),
                    xlsx_workbook: None,
                })
                .expect("serialize the docx fixture"),
            "docx",
        )
        .expect("open the fixture"),
    );
    let reloaded = reboot_through_odt(&body);
    assert_eq!(
        reloaded["charts"], pre_save["charts"],
        "the chart reads back field-exact through the ODT lane (selected aside, view state)"
    );
}

#[test]
fn the_chart_elements_flags_and_wraps_flip_and_read_back() {
    // Every flag the context menu's Chart Elements checklist toggles, plus
    // both wrap modes the Wrap dropdown offers — each flips through its own
    // reboot and reads back.
    let base = |wrap: &str, mutate: &dyn Fn(&mut DocxChart)| {
        let mut chart = DocxChart {
            chart_type: "line".to_string(),
            title: String::new(),
            series: vec![DocxChartSeries {
                name: "s".to_string(),
                values: vec![1.0],
            }],
            categories: vec!["c".to_string()],
            width_emu: 5_486_400,
            height_emu: 3_200_400,
            wrap_mode: wrap.to_string(),
            ..DocxChart::default()
        };
        mutate(&mut chart);
        let reloaded = reboot_through_odt(&DocxBody {
            blocks: vec![text_paragraph("wrap")],
            charts: vec![chart],
            ..DocxBody::default()
        });
        let c = &reloaded["charts"][0];
        assert_eq!(c["wrap_mode"].as_str(), Some(wrap), "the wrap mode reads back");
        c.clone()
    };
    let c = base("square", &|c| c.show_data_labels = true);
    if std::env::var("WO_DBG").is_ok() {
        eprintln!("P6MODEL {}", serde_json::to_string(&c["show_data_labels"]).unwrap());
    }
    assert_eq!(c["show_data_labels"], serde_json::json!(true));
    let c = base("top-and-bottom", &|c| c.show_axis_titles = true);
    assert_eq!(c["show_axis_titles"], serde_json::json!(true));
    let c = base("square", &|c| c.show_error_bars = true);
    assert_eq!(c["show_error_bars"], serde_json::json!(true));
    let c = base("square", &|c| c.show_trendline = true);
    assert_eq!(c["show_trendline"], serde_json::json!(true));
    let c = base("top-and-bottom", &|c| c.show_up_down_bars = true);
    assert_eq!(c["show_up_down_bars"], serde_json::json!(true));
    let c = base("square", &|c| c.show_title = true);
    assert_eq!(c["show_title"], serde_json::json!(true));
    let c = base("square", &|c| c.show_legend = true);
    assert_eq!(c["show_legend"], serde_json::json!(true));
    let c = base("square", &|c| c.show_axes = true);
    assert_eq!(c["show_axes"], serde_json::json!(true));
}

/// The gallery: every engine chart token the Insert > Chart / Chart Design
/// type picker writes rides the ODT lane — the ODF `chart:class` is derived
/// from it on write, the EXACT token comes back off `wo:type` on read (the
/// column/bar/combo tokens all plot on ODF's bar class, so the carried token
/// is the only honest restore), beside the 3-D view angles.
#[test]
fn the_chart_gallery_tokens_and_the_3d_view_read_back_exact() {
    for token in [
        "column",
        "bar",
        "line",
        "pie",
        "area",
        "scatter",
        "combo",
        "radial",
    ] {
        let t = token.to_string();
        let chart = DocxChart {
            chart_type: t.clone(),
            title: format!("{token} chart"),
            series: vec![DocxChartSeries {
                name: "s".to_string(),
                values: vec![1.0, 2.0],
            }],
            categories: vec!["a".to_string(), "b".to_string()],
            width_emu: 5_486_400,
            height_emu: 3_200_400,
            wrap_mode: "square".to_string(),
            ..DocxChart::default()
        };
        let body = DocxBody {
            blocks: vec![text_paragraph("gallery")],
            charts: vec![chart],
            ..DocxBody::default()
        };
        let pre_save = live_model(&body);
        let reloaded = reboot_live_through_odt(&body);
        assert_eq!(
            reloaded["charts"][0], pre_save["charts"][0],
            "the {token} chart reads back field-exact (the gallery token included)"
        );
    }
    // The 3-D view: the rotation the 3-D chart settings write comes back.
    let body = DocxBody {
        blocks: vec![text_paragraph("3d")],
        charts: vec![DocxChart {
            chart_type: "column".to_string(),
            series: vec![DocxChartSeries {
                name: "s".to_string(),
                values: vec![1.0],
            }],
            categories: vec!["c".to_string()],
            width_emu: 5_486_400,
            height_emu: 3_200_400,
            wrap_mode: "square".to_string(),
            rotation: DocxChartRotation {
                rot_x: 20,
                rot_y: 45,
                rot_z: 10,
                perspective: 15,
            },
            ..DocxChart::default()
        }],
        ..DocxBody::default()
    };
    let pre_save = live_model(&body);
    let reloaded = reboot_live_through_odt(&body);
    assert_eq!(
        reloaded["charts"][0], pre_save["charts"][0],
        "the 3-D view angles read back exact"
    );
}

#[test]
fn the_page_break_paragraph_survives_the_odt_reboot_block_exact() {
    // The `page-break` op's shape: an empty paragraph with
    // `page_break_before: true` inserted BETWEEN two text paragraphs. The old
    // open half dropped the empty paragraph — every later block shifted by
    // one and the walk read the op as lost (insert.breaks, page.breaks,
    // shortcut.endparagraph / insertlinebreak*, ctx.page-break-before).
    let body = DocxBody {
        blocks: vec![
            text_paragraph("a field table of contents for update-toc,"),
            empty_run_paragraph(true),
            text_paragraph("and an anchored comment for resolve and delete."),
        ],
        ..DocxBody::default()
    };
    let reloaded = reboot_through_odt(&body);
    let pre_save = {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: Some("word/document.xml".to_string()),
            shared_strings: Vec::new(),
            part_count: 1,
            core_properties: CoreProperties::default(),
            relationships: Vec::new(),
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new()
            .serialize(&doc)
            .expect("serialize the docx fixture");
        model_json(create_document(&bytes, "docx").expect("open the fixture"))
    };
    assert_eq!(
        reloaded, pre_save,
        "the reloaded model must equal the pre-save model (block order included)"
    );
}

#[test]
fn an_enter_split_keeps_both_halves_in_order() {
    // The Enter ops (endparagraph / insertlinebreak*) split the paragraph so
    // the empty half stays BEFORE the text half. Both halves must come back
    // in order — the old open half returned the text without the empty half.
    let body = DocxBody {
        blocks: vec![
            text_paragraph("first"),
            empty_run_paragraph(false),
            text_paragraph("a field table of contents for update-toc,"),
            text_paragraph("last"),
        ],
        ..DocxBody::default()
    };
    let reloaded = reboot_through_odt(&body);
    let blocks = reloaded.get("blocks").and_then(|b| b.as_array()).unwrap();
    assert_eq!(blocks.len(), 4, "every block survives");
    let text_of = |i: usize| -> String {
        blocks[i]
            .get("runs")
            .and_then(|r| r.get(0))
            .and_then(|r| r.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string()
    };
    assert_eq!(text_of(1), "", "the empty half of the split stays at its index");
    assert_eq!(
        text_of(2),
        "a field table of contents for update-toc,",
        "the text half stays after it"
    );
}

#[test]
fn the_paragraph_dialogs_bare_auto_rule_survives() {
    // The Paragraph dialog writes `spacingRule auto` with NO `spacing_line`
    // (ctx.paragraph-advanced-settings) and the direction op writes `bidi`
    // (formatting.text-direction). Both must read back on the reopened model.
    let body = DocxBody {
        blocks: vec![
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    spacing_after: Some(360),
                    spacing_line_rule: Some(LineSpacingRule::Auto),
                    widow_control: Some(true),
                    ..DocxParagraphProperties::default()
                },
                runs: vec![DocxRun {
                    text: "settings paragraph".to_string(),
                    ..DocxRun::default()
                }],
                ..DocxParagraph::default()
            }),
            DocxBlock::Paragraph(DocxParagraph {
                properties: DocxParagraphProperties {
                    bidi: true,
                    ..DocxParagraphProperties::default()
                },
                runs: vec![DocxRun {
                    text: "rtl paragraph".to_string(),
                    ..DocxRun::default()
                }],
                ..DocxParagraph::default()
            }),
        ],
        ..DocxBody::default()
    };
    let reloaded = reboot_through_odt(&body);
    let blocks = reloaded.get("blocks").and_then(|b| b.as_array()).unwrap();
    let props0 = &blocks[0]["properties"];
    assert_eq!(
        props0.get("spacing_line_rule").and_then(|v| v.as_str()),
        Some("Auto"),
        "the bare Auto rule reads back"
    );
    assert!(
        props0.get("spacing_line").unwrap().is_null(),
        "no w:line is invented for the bare Auto rule"
    );
    let props1 = &blocks[1]["properties"];
    assert_eq!(
        props1.get("bidi").and_then(|v| v.as_bool()),
        Some(true),
        "the rtl paragraph reads back bidi"
    );
    let ltr = reboot_through_odt(&DocxBody {
        blocks: vec![DocxBlock::Paragraph(DocxParagraph {
            properties: DocxParagraphProperties {
                bidi: false,
                ..DocxParagraphProperties::default()
            },
            runs: vec![DocxRun {
                text: "ltr paragraph".to_string(),
                ..DocxRun::default()
            }],
            ..DocxParagraph::default()
        })],
        ..DocxBody::default()
    });
    assert_eq!(
        ltr["blocks"][0]["properties"]["bidi"],
        serde_json::json!(false),
        "the horizontal (ltr) direction reads back false"
    );
}

/// The plain multi-run paragraph: the replace op splits the run it rewrites
/// (formatting.replace-ctrl-h) and the accepted revision leaves its per-char
/// runs behind (ctx.accept-change / review.accept) — a paragraph of SEVERAL
/// carrier-less plain runs. Bare text is significant but unstructured in
/// ODF, so without a span boundary the adjacent plain runs merged into one
/// character run on re-open and every runs[N] path beyond the first read
/// null. Each plain run now references the identity carrier (an empty TS
/// style), and the exact run sequence reads back run for run.
#[test]
fn a_plain_multi_run_paragraph_reads_back_run_for_run() {
    // The replace op's shape: the run the replace rewrote, the replacement
    // run (explicit default flags, exactly what the op writes), the tail.
    let body = DocxBody {
        blocks: vec![DocxBlock::Paragraph(DocxParagraph {
            runs: vec![
                DocxRun {
                    text: "a ruPersist probe alpha ".to_string(),
                    ..DocxRun::default()
                },
                DocxRun {
                    text: "BRAVO".to_string(),
                    bold: false,
                    all_caps: false,
                    double_strikethrough: false,
                    ..DocxRun::default()
                },
                DocxRun {
                    text: " charlie delta. Echo foxtrot golf.".to_string(),
                    ..DocxRun::default()
                },
            ],
            ..DocxParagraph::default()
        })],
        ..DocxBody::default()
    };
    let reloaded = reboot_through_odt(&body);
    let runs = reloaded["blocks"][0]["runs"].as_array().expect("runs");
    assert_eq!(
        runs.len(),
        3,
        "the three plain runs read back as three runs, never merged"
    );
    assert_eq!(runs[0]["text"], serde_json::json!("a ruPersist probe alpha "));
    assert_eq!(runs[1]["text"], serde_json::json!("BRAVO"));
    assert_eq!(
        runs[1]["all_caps"], serde_json::json!(false),
        "the replacement run's explicit default flags read back"
    );
    assert_eq!(runs[2]["text"], serde_json::json!(" charlie delta. Echo foxtrot golf."));
    // The accepted revision's shape: the per-char runs acceptance leaves.
    let per_char = DocxBody {
        blocks: vec![DocxBlock::Paragraph(DocxParagraph {
            runs: "tracked"
                .chars()
                .map(|c| DocxRun {
                    text: c.to_string(),
                    ..DocxRun::default()
                })
                .collect(),
            ..DocxParagraph::default()
        })],
        ..DocxBody::default()
    };
    let reloaded = reboot_through_odt(&per_char);
    let runs = reloaded["blocks"][0]["runs"].as_array().expect("runs");
    let text: String = runs
        .iter()
        .map(|r| r["text"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        (runs.len(), text.as_str()),
        (7, "tracked"),
        "the per-char runs the accept op leaves read back one per character"
    );
}

#[test]
fn tmp_pkg() {
    let chart = DocxChart {
        chart_type: "column".to_string(),
        title: "Revenue".to_string(),
        series: vec![DocxChartSeries {
            name: "2025".to_string(),
            values: vec![1.0, 2.0],
        }],
        categories: vec!["Q1".to_string(), "Q2".to_string()],
        width_emu: 5_486_400,
        height_emu: 3_200_400,
        wrap_mode: "square".to_string(),
        ..DocxChart::default()
    };
    let body = DocxBody {
        blocks: vec![text_paragraph("pkg")],
        charts: vec![chart],
        ..DocxBody::default()
    };
    std::fs::write("/tmp/chart-pkg.odt", serialize_body_to_odt(&body)).unwrap();
}

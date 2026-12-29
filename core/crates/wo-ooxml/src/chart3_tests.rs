//! X-CHART3-WIRE: the chart survives the save — the two `c:chart` legs of the DOCX round
//! trip, pinned TDD-first (every test name carries `chart3`; the gate greps it).
//!
//! The chart plane was session state until this crate grew the legs: `DocxBody::charts` →
//! `word/charts/chartN.xml` parts + the chart's `w:drawing` (the `c:chart` graphic frame) in
//! `document.xml` + the `[Content_Types]` Override + the document relationship on save, and
//! the same legs read back on load in document order with the anchor's float/wrap/extent.
//! The RED run against the base dropped every chart (the serializer wrote no chart part and
//! the parser's own comment admitted the empty list); these tests are the GREEN contract.

use crate::model::*;
use crate::parser::OoxmlParser;
use crate::serializer::OoxmlSerializer;

use std::io::{Cursor, Read, Write};

fn read_zip_entry(bytes: &[u8], name: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut entry = archive.by_name(name).ok()?;
    let mut out = String::new();
    entry.read_to_string(&mut out).ok()?;
    Some(out)
}

fn zip_names(bytes: &[u8]) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("a zip");
    (0..archive.len())
        .filter_map(|i| {
            archive
                .by_index(i)
                .ok()
                .and_then(|e| e.name().ok().map(|n| n.into_owned()))
        })
        .collect()
}

/// A document whose body is one paragraph of text plus the given charts (the session's
/// shape: `insert-chart` appends to `DocxBody::charts`).
fn doc_with_charts(charts: Vec<DocxChart>) -> OoxmlDocument {
    let mut body = DocxBody::new();
    body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
        runs: vec![DocxRun {
            text: "Quarterly report.".into(),
            ..Default::default()
        }],
        ..Default::default()
    }));
    body.charts = charts;
    OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".into(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".into()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties::default(),
        relationships: Vec::new(),
        docx_body: Some(body),
        xlsx_workbook: None,
    }
}

/// EVERY field of the carrier set to a non-default value — the round trip must give this
/// exact struct back (`selected` is the click gesture's view state, not document content,
/// and stays at its default here).
fn chart3_full_chart() -> DocxChart {
    DocxChart {
        chart_type: "line".into(),
        title: "Quarterly sales".into(),
        series: vec![
            DocxChartSeries {
                name: "North".into(),
                values: vec![12.5, 30.0, 7.25, 44.0],
            },
            DocxChartSeries {
                name: "South".into(),
                values: vec![3.0, 18.0, 22.75, 9.0],
            },
        ],
        categories: vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()],
        show_title: true,
        show_legend: true,
        show_axes: false,
        show_data_labels: true,
        show_axis_titles: true,
        show_error_bars: true,
        show_trendline: true,
        show_up_down_bars: true,
        axis_title: "Fiscal quarter".into(),
        legend_position: "bottom".into(),
        show_percent: true,
        gap_width: 137,
        rotation: DocxChartRotation {
            rot_x: 20,
            rot_y: 330,
            rot_z: 5,
            perspective: 45,
        },
        width_emu: 4_572_000,
        height_emu: 2_286_000,
        wrap_mode: "top-and-bottom".into(),
        // A right-aligned float with no horizontal offset — the anchor's `wp:align` (the
        // schema expresses an align OR an offset for positionH, never both).
        float: Some(DocxImageFloat {
            align: "right".into(),
            offset_x: 0,
            offset_y: 190_500,
        }),
        selected: false,
    }
}

fn round_trip(chart: &DocxChart) -> DocxChart {
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![chart.clone()]))
        .expect("serialize");
    let doc = OoxmlParser::new().parse(&bytes).expect("re-parse");
    let body = doc.docx_body.expect("a docx body");
    let mut charts = body.charts;
    assert_eq!(charts.len(), 1, "exactly one chart comes back");
    charts.remove(0)
}

// --- THE ROUND TRIP -------------------------------------------------------------------------

/// The whole carrier survives `to_docx` → parse: every field, verbatim.
#[test]
fn chart3_round_trip_keeps_every_field_of_the_carrier() {
    let chart = chart3_full_chart();
    let back = round_trip(&chart);
    assert_eq!(back, chart, "the chart survives the save");
}

/// The gallery kinds each round-trip (the plot element the writer chooses reads back as the
/// same `chart_type` token). Two named deferrals are pinned, never guessed: a scatter plot's
/// string category labels ride the carrier extension (CT_ScatterSer has no `c:cat`), and a
/// `combo` is written as the column plot the renderer draws it as (the carrier holds one
/// kind for every series) — it reads back as `column`.
#[test]
fn chart3_round_trip_keeps_the_gallery_kind() {
    for kind in ["column", "bar", "line", "pie", "area", "scatter"] {
        let chart = DocxChart {
            chart_type: kind.into(),
            title: "k".into(),
            series: vec![DocxChartSeries {
                name: "s".into(),
                values: vec![1.0, 2.0],
            }],
            categories: vec!["a".into(), "b".into()],
            // The session's tokens (the raw carrier defaults "" are no position / no wrap:
            // the schema's defaults — legend right, square wrap — read back as such).
            legend_position: "right".into(),
            wrap_mode: "square".into(),
            ..Default::default()
        };
        let back = round_trip(&chart);
        assert_eq!(back.chart_type, kind, "gallery kind {kind}");
        assert_eq!(back, chart, "the {kind} chart survives the save");
    }
    let combo = DocxChart {
        chart_type: "combo".into(),
        title: "combo".into(),
        series: vec![DocxChartSeries {
            name: "s".into(),
            values: vec![1.0, 2.0],
        }],
        categories: vec!["a".into(), "b".into()],
        legend_position: "right".into(),
        wrap_mode: "square".into(),
        ..Default::default()
    };
    let back = round_trip(&combo);
    assert_eq!(
        back.chart_type, "column",
        "a combo is written as its column plot"
    );
    let mut expected = combo.clone();
    expected.chart_type = "column".into();
    assert_eq!(back, expected, "everything but the kind survives a combo");
}

/// The session's own shape — `float: None` (a float at the left margin, no offset) with a
/// wrap token — round-trips as exactly that: anchored at the default position, read back as
/// `None`. The "inline" token alone inlines (a foreign Word chart's shape).
#[test]
fn chart3_round_trip_keeps_a_default_float_and_an_inline_chart() {
    let floated = DocxChart {
        chart_type: "pie".into(),
        series: vec![DocxChartSeries {
            name: "s".into(),
            values: vec![1.0, 2.0],
        }],
        categories: vec!["a".into(), "b".into()],
        wrap_mode: "none".into(),
        float: None,
        legend_position: "right".into(),
        ..Default::default()
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![floated.clone()]))
        .expect("serialize");
    let document = read_zip_entry(&bytes, "word/document.xml").unwrap();
    assert!(
        document.contains("<wp:anchor"),
        "a floated chart anchors: {document}"
    );
    assert!(document.contains("<wp:wrapNone/>"));
    assert_eq!(round_trip(&floated), floated, "None reads back as None");

    let inline = DocxChart {
        wrap_mode: "inline".into(),
        float: None,
        ..floated.clone()
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![inline.clone()]))
        .expect("serialize");
    let document = read_zip_entry(&bytes, "word/document.xml").unwrap();
    assert!(
        document.contains("<wp:inline"),
        "the inline token inlines: {document}"
    );
    assert_eq!(round_trip(&inline), inline, "inline stays inline");

    // A left float WITH an offset is written as the offset (the align rides the carrier).
    let offset = DocxChart {
        float: Some(DocxImageFloat {
            align: "left".into(),
            offset_x: 95_250,
            offset_y: 0,
        }),
        ..floated.clone()
    };
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![offset.clone()]))
        .expect("serialize");
    let document = read_zip_entry(&bytes, "word/document.xml").unwrap();
    assert!(document.contains("<wp:posOffset>95250</wp:posOffset>"));
    assert_eq!(round_trip(&offset), offset);
}

/// Parse → serialize → parse reaches a fixed point on the chart list.
#[test]
fn chart3_round_trip_is_a_fixed_point() {
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![chart3_full_chart()]))
        .expect("serialize");
    let doc1 = OoxmlParser::new().parse(&bytes).expect("parse");
    let bytes2 = OoxmlSerializer::new()
        .serialize(&doc1)
        .expect("re-serialize");
    let doc2 = OoxmlParser::new().parse(&bytes2).expect("re-parse");
    assert_eq!(
        doc1.docx_body.as_ref().unwrap().charts,
        doc2.docx_body.as_ref().unwrap().charts,
        "the chart list is stable across a second cycle"
    );
    assert_eq!(
        read_zip_entry(&bytes, "word/charts/chart1.xml"),
        read_zip_entry(&bytes2, "word/charts/chart1.xml"),
        "the chart part is byte-stable"
    );
}

// --- THE SERIALIZE LEG ----------------------------------------------------------------------

/// `to_docx` writes the chart part, the chart's drawing in document.xml, the content-type
/// Override and the document relationship — and the part carries the model's data.
#[test]
fn chart3_serialize_writes_part_graphicframe_and_registry() {
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![chart3_full_chart()]))
        .expect("serialize");

    // The part, named by document order.
    let part = read_zip_entry(&bytes, "word/charts/chart1.xml").expect("the chart part");
    assert!(part.contains("<c:chartSpace"), "a chart space: {part}");
    assert!(
        part.contains("<c:lineChart>"),
        "the gallery kind's plot: {part}"
    );
    assert!(
        part.contains("<a:t>Quarterly sales</a:t>"),
        "the title: {part}"
    );
    assert!(part.contains("<c:v>North</c:v>") && part.contains("<c:v>South</c:v>"));
    assert!(part.contains("<c:v>Q3</c:v>"), "the categories: {part}");
    assert!(part.contains("<c:v>7.25</c:v>") && part.contains("<c:v>22.75</c:v>"));
    // (a line plot has no c:gapWidth slot — the gap width rides the extension, asserted below)
    assert!(
        part.contains("<c:legendPos val=\"b\"/>"),
        "legend bottom: {part}"
    );
    assert!(part.contains("<c:dLbls>") && part.contains("<c:showPercent val=\"1\"/>"));
    assert!(
        part.contains("<c:trendline>"),
        "the trendline element: {part}"
    );
    assert!(
        part.contains("<c:errBars>"),
        "the error bars element: {part}"
    );
    assert!(
        part.contains("<c:upDownBars>"),
        "the up/down bars element: {part}"
    );
    assert!(
        part.contains("<c:delete val=\"1\"/>"),
        "axes hidden: {part}"
    );
    assert!(
        part.contains("<a:t>Fiscal quarter</a:t>"),
        "the axis title: {part}"
    );
    // The 3-D view: `c:view3D` carries rotX / rotY / perspective (CT_View3D has no rotZ —
    // the exact angles ride the carrier extension, consumers ignore it by contract).
    assert!(
        part.contains("<c:view3D>")
            && part.contains("<c:rotX val=\"20\"/>")
            && part.contains("<c:rotY val=\"330\"/>")
            && part.contains("<c:perspective val=\"45\"/>"),
        "the 3-D view: {part}"
    );
    assert!(
        part.contains("urn:worldoffice:chart3:carrier")
            && part.contains("rotZ=\"5\"")
            && part.contains("gapWidth=\"137\"")
            && part.contains("upDownBars=\"1\""),
        "the carrier extension carries what the schema cannot: {part}"
    );
    // Chart styling and the embedded workbook are named deferrals: none is written.
    assert!(
        !part.contains("<c:externalData"),
        "no embedded workbook yet"
    );

    // The drawing in document.xml at the chart's body position: the Word chart frame.
    let document = read_zip_entry(&bytes, "word/document.xml").expect("document.xml");
    assert!(
        document.contains("drawingml/2006/chart"),
        "the c:chart graphicData: {document}"
    );
    assert!(
        document.contains("<c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"rIdChart1\"/>"),
        "the chart reference: {document}"
    );
    assert!(
        document.contains("<wp:anchor"),
        "a floated chart anchors: {document}"
    );
    assert!(
        document.contains("<wp:wrapTopAndBottom/>"),
        "its wrap mode: {document}"
    );
    assert!(document.contains("<wp:extent cx=\"4572000\" cy=\"2286000\"/>"));
    assert!(document.contains("<wp:align>right</wp:align>"));
    assert!(document.contains("<wp:posOffset>190500</wp:posOffset>"));
    assert!(
        document.find("Quarterly report.") < document.find("r:id=\"rIdChart1\""),
        "the chart sits after the body's blocks (insertion order)"
    );

    // The registry.
    let content_types = read_zip_entry(&bytes, "[Content_Types].xml").expect("content types");
    assert!(
        content_types.contains("<Override PartName=\"/word/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"),
        "the chart content type: {content_types}"
    );
    let rels = read_zip_entry(&bytes, "word/_rels/document.xml.rels").expect("rels");
    assert!(
        rels.contains("<Relationship Id=\"rIdChart1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"charts/chart1.xml\"/>"),
        "the chart relationship: {rels}"
    );
}

/// Two charts → two parts in document order (chart1, chart2), each with its own relationship.
#[test]
fn chart3_serialize_numbers_parts_in_document_order() {
    let mut a = chart3_full_chart();
    a.title = "first".into();
    let mut b = chart3_full_chart();
    b.title = "second".into();
    b.chart_type = "pie".into();
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(vec![a, b]))
        .expect("serialize");
    let first = read_zip_entry(&bytes, "word/charts/chart1.xml").expect("chart1");
    let second = read_zip_entry(&bytes, "word/charts/chart2.xml").expect("chart2");
    assert!(first.contains("<a:t>first</a:t>") && !first.contains("<a:t>second</a:t>"));
    assert!(second.contains("<a:t>second</a:t>") && second.contains("<c:pieChart>"));
    let document = read_zip_entry(&bytes, "word/document.xml").expect("document.xml");
    assert!(
        document.find("r:id=\"rIdChart1\"") < document.find("r:id=\"rIdChart2\""),
        "document order"
    );
    let rels = read_zip_entry(&bytes, "word/_rels/document.xml.rels").expect("rels");
    assert!(rels.contains("Id=\"rIdChart2\"") && rels.contains("Target=\"charts/chart2.xml\""));
    let content_types = read_zip_entry(&bytes, "[Content_Types].xml").expect("content types");
    assert!(content_types.contains("/word/charts/chart2.xml"));
}

/// A document without charts writes no chart part, relationship or Override (byte shape of
/// a chart-less document is unchanged).
#[test]
fn chart3_serialize_writes_nothing_for_a_chart_less_document() {
    let bytes = OoxmlSerializer::new()
        .serialize(&doc_with_charts(Vec::new()))
        .expect("serialize");
    assert!(!zip_names(&bytes)
        .iter()
        .any(|n| n.starts_with("word/charts/")));
    assert!(!read_zip_entry(&bytes, "word/document.xml")
        .unwrap()
        .contains("chart"));
    assert!(!read_zip_entry(&bytes, "[Content_Types].xml")
        .unwrap()
        .contains("chart"));
    assert!(!read_zip_entry(&bytes, "word/_rels/document.xml.rels")
        .unwrap()
        .contains("chart"));
}

/// Chart part numbering never collides with a chart part the package already carries in
/// the unmanaged bag (a header's chart, say): the modeled chart takes the first free slot.
#[test]
fn chart3_serialize_numbers_past_existing_chart_parts() {
    let mut doc = doc_with_charts(vec![chart3_full_chart()]);
    let body = doc.docx_body.as_mut().unwrap();
    body.unmanaged_parts.push(UnmanagedPart {
        name: "word/charts/chart1.xml".into(),
        bytes: b"<c:chartSpace/>".to_vec(),
        content_type: Some(XLSX_CHART_CONTENT_TYPE.into()),
    });
    let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
    let names = zip_names(&bytes);
    assert_eq!(
        names
            .iter()
            .filter(|n| *n == "word/charts/chart1.xml")
            .count(),
        1,
        "no duplicate entries: {names:?}"
    );
    assert!(
        names.iter().any(|n| n == "word/charts/chart2.xml"),
        "the free slot: {names:?}"
    );
    let bag = read_zip_entry(&bytes, "word/charts/chart1.xml").unwrap();
    assert_eq!(bag, "<c:chartSpace/>", "the bag part stays byte-identical");
    let modeled = read_zip_entry(&bytes, "word/charts/chart2.xml").unwrap();
    assert!(modeled.contains("<a:t>Quarterly sales</a:t>"));
    let rels = read_zip_entry(&bytes, "word/_rels/document.xml.rels").unwrap();
    assert!(rels.contains("Target=\"charts/chart2.xml\""), "{rels}");
    let content_types = read_zip_entry(&bytes, "[Content_Types].xml").unwrap();
    assert_eq!(
        content_types.matches("drawingml.chart+xml").count(),
        2,
        "{content_types}"
    );
}

// --- THE PARSE LEG --------------------------------------------------------------------------

const CHART_PART_A: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <c:chart>
    <c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>
    <c:plotArea><c:layout/>
      <c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>
        <c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>North</c:v></c:pt></c:strCache></c:strRef></c:tx>
          <c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt><c:pt idx="2"><c:v>Q3</c:v></c:pt></c:strCache></c:strRef></c:cat>
          <c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt><c:pt idx="2"><c:v>3.5</c:v></c:pt></c:numCache></c:numRef></c:val>
        </c:ser>
        <c:gapWidth val="150"/><c:axId val="111"/><c:axId val="222"/>
      </c:barChart>
      <c:catAx><c:axId val="111"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Quarter</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:crossAx val="222"/></c:catAx>
      <c:valAx><c:axId val="222"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="111"/></c:valAx>
    </c:plotArea>
    <c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>
    <c:plotVisOnly val="1"/>
  </c:chart>
  <c:externalData r:id="rId3"><c:autoUpdate val="0"/></c:externalData>
</c:chartSpace>"#;

const CHART_PART_B: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <c:chart>
    <c:autoTitleDeleted val="1"/>
    <c:plotArea><c:layout/>
      <c:pieChart><c:varyColors val="1"/>
        <c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Share</c:v></c:tx>
          <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>yes</c:v></c:pt><c:pt idx="1"><c:v>no</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>1</c:v></c:pt></c:numLit></c:val>
        </c:ser>
        <c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>
      </c:pieChart>
    </c:plotArea>
    <c:view3D><c:rotX val="30"/><c:rotY val="10"/><c:rAngAx val="0"/><c:perspective val="20"/></c:view3D>
  </c:chart>
</c:chartSpace>"#;

/// A hand-built Word package: text, chart A (anchored, wrap top-and-bottom, floated right),
/// a table whose cell holds chart B (inline), trailing text.
fn chart3_fixture_docx() -> Vec<u8> {
    let document = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <w:body>
    <w:p><w:r><w:t>Before</w:t></w:r></w:p>
    <w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:drawing>
      <wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="251658240" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">
        <wp:simplePos x="0" y="0"/>
        <wp:positionH relativeFrom="column"><wp:align>right</wp:align></wp:positionH>
        <wp:positionV relativeFrom="paragraph"><wp:posOffset>9525</wp:posOffset></wp:positionV>
        <wp:extent cx="5486400" cy="3200400"/>
        <wp:effectExtent l="0" t="0" r="0" b="0"/>
        <wp:wrapTopAndBottom/>
        <wp:docPr id="1" name="Chart 1"/>
        <a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId4"/></a:graphicData></a:graphic>
      </wp:anchor>
    </w:drawing></w:r></w:p>
    <w:tbl><w:tr><w:tc>
      <w:p><w:r><w:t>cell</w:t></w:r><w:r><w:drawing>
        <wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="3000000" cy="2000000"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:docPr id="2" name="Chart 2"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId5"/></a:graphicData></a:graphic></wp:inline>
      </w:drawing></w:r></w:p>
    </w:tc></w:tr></w:tbl>
    <w:p><w:r><w:t>After</w:t></w:r></w:p>
    <w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>
  </w:body>
</w:document>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart1.xml"/>
  <Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart2.xml"/>
</Relationships>"#;
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
  <Override PartName="/word/charts/chart2.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>
</Types>"#;
    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("[Content_Types].xml", content_types.as_bytes()),
            ("word/document.xml", document.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/charts/chart1.xml", CHART_PART_A.as_bytes()),
            ("word/charts/chart2.xml", CHART_PART_B.as_bytes()),
        ] {
            zip.start_file(name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    buf
}

/// The parser reads `word/charts/chartN.xml` through the document's chart drawings into
/// `DocxBody::charts` in DOCUMENT ORDER, each with its anchor's float / wrap / extent.
#[test]
fn chart3_parse_reads_word_charts_parts_in_document_order() {
    let doc = OoxmlParser::new()
        .parse(&chart3_fixture_docx())
        .expect("parse");
    let body = doc.docx_body.expect("body");
    let charts = &body.charts;
    assert_eq!(charts.len(), 2, "two charts, in document order: {charts:?}");

    // Chart A: anchored, top-and-bottom, floated right; a column chart with its data.
    let a = &charts[0];
    assert_eq!(a.chart_type, "column");
    assert_eq!(a.title, "Sales");
    assert_eq!(a.series.len(), 1);
    assert_eq!(a.series[0].name, "North");
    assert_eq!(a.series[0].values, vec![1.5, 2.0, 3.5]);
    assert_eq!(a.categories, vec!["Q1", "Q2", "Q3"]);
    assert!(a.show_title && a.show_legend && a.show_axes && a.show_axis_titles);
    assert!(!a.show_data_labels && !a.show_error_bars && !a.show_trendline && !a.show_up_down_bars);
    assert_eq!(a.axis_title, "Quarter");
    assert_eq!(a.legend_position, "right");
    assert!(!a.show_percent);
    assert_eq!(a.gap_width, 150);
    assert_eq!(a.rotation, DocxChartRotation::default(), "a flat 2-D chart");
    assert_eq!(a.width_emu, 5_486_400);
    assert_eq!(a.height_emu, 3_200_400);
    assert_eq!(a.wrap_mode, "top-and-bottom");
    let float = a.float.as_ref().expect("anchored = floated");
    assert_eq!(float.align, "right");
    assert_eq!(float.offset_x, 0);
    assert_eq!(float.offset_y, 9_525);

    // Chart B: inline (no float), a pie with literal data, data labels, a 3-D view.
    let b = &charts[1];
    assert_eq!(b.chart_type, "pie");
    assert_eq!(b.title, "");
    assert!(!b.show_title);
    assert_eq!(b.series[0].name, "Share");
    assert_eq!(b.series[0].values, vec![3.0, 1.0]);
    assert_eq!(b.categories, vec!["yes", "no"]);
    assert!(b.show_data_labels);
    assert_eq!(
        b.rotation,
        DocxChartRotation {
            rot_x: 30,
            rot_y: 10,
            rot_z: 0,
            perspective: 20
        }
    );
    assert_eq!(b.width_emu, 3_000_000);
    assert_eq!(b.height_emu, 2_000_000);
    assert_eq!(b.wrap_mode, "inline");
    assert!(b.float.is_none(), "inline = no float");

    // The modeled chart drawings are CONSUMED: no verbatim `w:drawing` of a chart stays on a
    // run (the serializer re-creates the drawing from the model — a verbatim one would
    // duplicate the chart), and a chart-only paragraph leaves no empty paragraph behind.
    for block in &body.blocks {
        match block {
            DocxBlock::Paragraph(p) => {
                for run in &p.runs {
                    assert!(
                        !run.drawing
                            .as_deref()
                            .is_some_and(|d| d.contains("drawingml/2006/chart")),
                        "no chart drawing left verbatim: {d:?}",
                        d = run.drawing
                    );
                }
            }
            DocxBlock::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        for p in &cell.paragraphs {
                            for run in &p.runs {
                                assert!(run.drawing.is_none(), "cell chart consumed");
                            }
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {}
        }
    }
    // The chart-only paragraph is gone; the cell keeps its text run; the other blocks stay.
    let texts: Vec<String> = body
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocxBlock::Paragraph(p) => Some(p.runs.iter().map(|r| r.text.clone()).collect()),
            DocxBlock::Table(_) => Some("<table>".to_string()),
            DocxBlock::Image(_) => None,
        })
        .collect();
    assert_eq!(
        texts,
        vec![
            "Before".to_string(),
            "<table>".to_string(),
            "After".to_string()
        ]
    );
    let cell = match &body.blocks[1] {
        DocxBlock::Table(t) => &t.rows[0].cells[0],
        _ => panic!("a table"),
    };
    assert_eq!(cell.paragraphs.len(), 1);
    assert_eq!(cell.paragraphs[0].runs.len(), 1);
    assert_eq!(cell.paragraphs[0].runs[0].text, "cell");

    // The modeled parts leave the unmanaged bag (the serializer writes them from the model).
    assert!(
        !body
            .unmanaged_parts
            .iter()
            .any(|p| p.name.starts_with("word/charts/")),
        "modeled chart parts are not bagged: {:?}",
        body.unmanaged_parts
            .iter()
            .map(|p| &p.name)
            .collect::<Vec<_>>()
    );
}

/// A parsed chart re-saves as the SAME model (parse → serialize → parse on a foreign package).
#[test]
fn chart3_parse_then_serialize_then_parse_keeps_the_charts() {
    let doc1 = OoxmlParser::new()
        .parse(&chart3_fixture_docx())
        .expect("parse");
    let bytes = OoxmlSerializer::new().serialize(&doc1).expect("serialize");
    let doc2 = OoxmlParser::new().parse(&bytes).expect("re-parse");
    assert_eq!(
        doc1.docx_body.unwrap().charts,
        doc2.docx_body.unwrap().charts
    );
    // The document.xml written from the model carries both chart references, in order.
    let document = read_zip_entry(&bytes, "word/document.xml").unwrap();
    assert_eq!(
        document
            .matches("uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"")
            .count(),
        2,
        "{document}"
    );
    assert!(document.find("r:id=\"rIdChart1\"") < document.find("r:id=\"rIdChart2\""));
    // And no verbatim chart drawing duplicates them.
    assert_eq!(document.matches("<c:chart ").count(), 2, "{document}");
}

/// A chart whose part is missing from the package is skipped honestly (never a guess).
#[test]
fn chart3_parse_skips_a_chart_drawing_without_its_part() {
    let mut buf: Vec<u8> = Vec::new();
    let mut archive = zip::ZipArchive::new(Cursor::new(chart3_fixture_docx())).unwrap();
    {
        let mut out = zip::ZipWriter::new(Cursor::new(&mut buf));
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            if name == "word/charts/chart2.xml" {
                continue;
            }
            out.start_file(&name, opts).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap();
    }
    let doc = OoxmlParser::new().parse(&buf).expect("parse");
    let body = doc.docx_body.unwrap();
    assert_eq!(body.charts.len(), 1, "only the chart whose part exists");
    assert_eq!(body.charts[0].title, "Sales");
}

/// A chart drawing in a header is not a body chart: its drawing stays verbatim on the
/// header's run and its OWN part stays in the unmanaged bag (the header is re-emitted
/// verbatim, so its chart part must survive the round trip byte-for-byte).
#[test]
fn chart3_parse_leaves_a_header_chart_verbatim_and_bagged() {
    let fixture = chart3_fixture_docx();
    let mut archive = zip::ZipArchive::new(Cursor::new(&fixture)).unwrap();
    let rels = read_zip_entry(&fixture, "word/_rels/document.xml.rels").unwrap();
    let mut buf = Vec::new();
    {
        let mut out = zip::ZipWriter::new(Cursor::new(&mut buf));
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            if name == "word/_rels/document.xml.rels" {
                let mut xml = rels.clone();
                xml.insert_str(
                    xml.rfind("</Relationships>").unwrap(),
                    "<Relationship Id=\"rIdHdr\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/><Relationship Id=\"rId9\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"charts/chart9.xml\"/>",
                );
                data = xml.into_bytes();
            }
            if name == "word/document.xml" {
                let xml = String::from_utf8(data.clone()).unwrap();
                let xml = xml.replace(
                    "<w:sectPr>",
                    "<w:sectPr><w:headerReference w:type=\"default\" r:id=\"rIdHdr\"/>",
                );
                data = xml.into_bytes();
            }
            if name == "[Content_Types].xml" {
                let xml = String::from_utf8(data.clone()).unwrap();
                let xml = xml.replace(
                    "</Types>",
                    "<Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/><Override PartName=\"/word/charts/chart9.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/></Types>",
                );
                data = xml.into_bytes();
            }
            out.start_file(&name, opts).unwrap();
            out.write_all(&data).unwrap();
        }
        out.start_file("word/header1.xml", opts).unwrap();
        out.write_all(
            br#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><w:p><w:r><w:t>H</w:t></w:r><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="1000" cy="1000"/><wp:docPr id="9" name="Chart 9"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId9"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p></w:hdr>"#,
        )
        .unwrap();
        out.start_file("word/charts/chart9.xml", opts).unwrap();
        out.write_all(CHART_PART_B.as_bytes()).unwrap();
        out.finish().unwrap();
    }
    let doc = OoxmlParser::new().parse(&buf).expect("parse");
    let body = doc.docx_body.as_ref().unwrap();
    // Body charts: chart1 (anchored) and chart2 (the cell) — the header's is not a body chart.
    assert_eq!(body.charts.len(), 2, "the header chart is not a body chart");
    let header = body.header.as_ref().expect("the header parsed");
    let DocxBlock::Paragraph(p) = &header.blocks[0] else {
        panic!("a header paragraph");
    };
    assert!(
        p.runs.iter().any(|r| r
            .drawing
            .as_deref()
            .is_some_and(|d| d.contains("drawingml/2006/chart"))),
        "the header's chart drawing stays verbatim"
    );
    let bagged: Vec<&str> = body
        .unmanaged_parts
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert!(
        bagged.contains(&"word/charts/chart9.xml"),
        "the header's chart part stays bagged (the header drawing references it): {bagged:?}"
    );
    assert!(
        !bagged.contains(&"word/charts/chart1.xml") && !bagged.contains(&"word/charts/chart2.xml"),
        "the modeled body chart parts are not bagged: {bagged:?}"
    );
    // And the saved package keeps both: the modeled chart1/chart2 from the model, chart9 from the bag.
    let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
    let names = zip_names(&bytes);
    for n in [
        "word/charts/chart1.xml",
        "word/charts/chart2.xml",
        "word/charts/chart9.xml",
    ] {
        assert_eq!(
            names.iter().filter(|x| *x == n).count(),
            1,
            "exactly one {n}: {names:?}"
        );
    }
}

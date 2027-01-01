//! Tests for the ConvertService-family converters (`families.rs`).
//!
//! The parity bar is "every new pair is a REAL conversion, tested": each
//! family proves the bytes that come out are the REAL downstream pipeline's
//! (a docx that the docx parser reads, a WoSpreadsheet the xlsx serializer
//! takes, html the html parser reads) — never a renamed blob.

use super::helpers::*;
use super::*;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use crate::spreadsheet_model::WoSpreadsheet;

/// A minimal plain docx package (the same [Content_Types].xml the F-400
/// test builds) with one paragraph of body text.
fn plain_docx(body_text: &str) -> Vec<u8> {
    let buf = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("[Content_Types].xml", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
    )
    .unwrap();
    zip.start_file("_rels/.rels", opts).unwrap();
    zip.write_all(br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)
        .unwrap();
    zip.start_file("word/document.xml", opts).unwrap();
    let doc_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{body_text}</w:t></w:r></w:p></w:body></w:document>"#
    );
    zip.write_all(doc_xml.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// Rename a package's docx main-part content type to the variant one, the
/// way Word writes docm/dotx/dotm.
fn with_content_types(data: &[u8], content_types: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        out.start_file(name.as_str(), opts).unwrap();
        if name == "[Content_Types].xml" {
            out.write_all(content_types.as_bytes()).unwrap();
        } else {
            std::io::copy(&mut entry, &mut out).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

use std::io::Write as _;

/// The docm/dotx/dotm normalizer produces a package the REAL docx parser
/// reads — body text survives, and the main-part override is plain docx.
#[test]
fn doc_variant_normalizes_to_a_real_docx_the_parser_reads() {
    for source in ["docm", "dotx", "dotm"] {
        let variant = with_content_types(
            &plain_docx("variant family body"),
            r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.ms-word.document.macroEnabled.12"/></Types>"#,
        );
        let router = crate::ConversionRouter::new();
        let result = router.convert(source, "docx", &variant);
        assert_eq!(
            result.status,
            crate::ConversionStatus::Success,
            "{source}->docx must convert: {:?}",
            result.error
        );
        let docx = result.output.unwrap();
        assert_eq!(docx.format, "docx");
        // The output parses as a REAL docx and carries the body text.
        let reparsed = wo_ooxml::OoxmlParser::new()
            .parse(&docx.data)
            .expect("normalized package must parse as docx");
        assert!(
            docx_body_to_text_lines(&reparsed)
                .join(" ")
                .contains("variant family body"),
            "{source} body text must survive the normalization"
        );
        // …and the chain keeps working: the variant reaches html/pdf too.
        let html = router.convert(source, "html", &variant);
        assert_eq!(html.status, crate::ConversionStatus::Success);
        assert!(
            String::from_utf8_lossy(&html.output.unwrap().data).contains("variant family body")
        );
    }
}

/// The wordprocessingml spelling of the template content type is covered
/// too (dotx as the ECMA long name).
#[test]
fn dotx_wordprocessingml_template_content_type_normalizes() {
    let variant = with_content_types(
        &plain_docx("long-name template"),
        r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml"/></Types>"#,
    );
    let router = crate::ConversionRouter::new();
    let result = router.convert("dotx", "txt", &variant);
    assert_eq!(result.status, crate::ConversionStatus::Success);
    assert!(
        String::from_utf8_lossy(&result.output.unwrap().data).contains("long-name template")
    );
}

/// A plain docx fed through the normalizer stays a valid docx (the rewrite
/// is a no-op on an already-plain family package).
#[test]
fn opc_normalizer_leaves_a_plain_package_valid() {
    let plain = plain_docx("already plain");
    let router = crate::ConversionRouter::new();
    let result = router.convert("docm", "txt", &plain);
    assert_eq!(result.status, crate::ConversionStatus::Success);
    assert!(String::from_utf8_lossy(&result.output.unwrap().data).contains("already plain"));
}

/// The xlsx variant families normalize onto the xlsx bridge — the workbook
/// reaches the WoSpreadsheet JSON (sheet names survive) like a native xlsx.
#[test]
fn sheet_variants_normalize_to_a_real_xlsx_the_parser_reads() {
    // A real minimal xlsx, then relabel its main part as the xlsm/xltx/xltm
    // content types.
    let xlsx = build_minimal_xlsx();
    for (source, content_type) in [
        ("xlsm", "application/vnd.ms-excel.sheet.macroEnabled.12"),
        (
            "xltx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        ),
        ("xltm", "application/vnd.ms-excel.template.macroEnabled.12"),
    ] {
        let variant = with_content_types(&xlsx, &format!(r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="{content_type}"/></Types>"#));
        let router = crate::ConversionRouter::new();
        let result = router.convert(source, "wo-spreadsheet", &variant);
        assert_eq!(
            result.status,
            crate::ConversionStatus::Success,
            "{source}->wo-spreadsheet must convert: {:?}",
            result.error
        );
        let wo: WoSpreadsheet = serde_json::from_slice(&result.output.unwrap().data)
            .expect("the bridge JSON is real");
        assert_eq!(wo.sheets[0].name, "Data", "{source} sheet must survive");
    }
}

/// The slides variant families normalize onto the pptx bridge.
#[test]
fn slides_variants_normalize_to_a_real_pptx_the_parser_reads() {
    let pptx = build_minimal_pptx();
    for (source, content_type) in [
        (
            "ppsx",
            "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
        ),
        ("ppsm", "application/vnd.ms-powerpoint.slideshow.macroEnabled.12"),
        ("pptm", "application/vnd.ms-powerpoint.presentation.macroEnabled.12"),
        (
            "potx",
            "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
        ),
        ("potm", "application/vnd.ms-powerpoint.template.macroEnabled.12"),
    ] {
        let variant = with_content_types(&pptx, &format!(r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/ppt/presentation.xml" ContentType="{content_type}"/></Types>"#));
        let router = crate::ConversionRouter::new();
        let result = router.convert(source, "wo-presentation", &variant);
        assert_eq!(
            result.status,
            crate::ConversionStatus::Success,
            "{source}->wo-presentation must convert: {:?}",
            result.error
        );
    }
}

/// csv → the frontend spreadsheet JSON: the delimited rows are REAL cells/// (numbers typed numeric, quoted commas kept inside one field), and the
/// whole downstream spreadsheet pipeline runs from them (xlsx/ods/pdf).
#[test]
fn csv_becomes_a_real_spreadsheet_the_pipeline_serves() {
    let csv = "Product,Amount\r\n\"Spanner, large\",7\r\nBolt,120\r\n";
    let router = crate::ConversionRouter::new();
    let result = router.convert("csv", "wo-spreadsheet", csv.as_bytes());
    assert_eq!(
        result.status,
        crate::ConversionStatus::Success,
        "{:?}",
        result.error
    );
    let wo: WoSpreadsheet =
        serde_json::from_slice(&result.output.unwrap().data).expect("bridge JSON");
    assert_eq!(wo.sheets.len(), 1);
    assert_eq!(wo.sheets[0].rows.len(), 3);
    // Quoted comma field stays ONE cell.
    assert_eq!(wo.sheets[0].rows[1].cells[0].v, "Spanner, large");
    // Numeric typing: 7 and 120 are numbers, "Product" is a string.
    assert_eq!(wo.sheets[0].rows[0].cells[0].t, "s");
    assert_eq!(wo.sheets[0].rows[1].cells[1].t, "n");
    assert_eq!(wo.sheets[0].rows[2].cells[1].v, "120");

    // …and the REAL downstream targets convert: xlsx bytes that the xlsx
    // parser re-reads, and the pdf/html chains.
    let xlsx = router.convert("csv", "xlsx", csv.as_bytes());
    assert_eq!(xlsx.status, crate::ConversionStatus::Success, "{:?}", xlsx.error);
    wo_ooxml::OoxmlParser::new()
        .parse(&xlsx.output.unwrap().data)
        .expect("csv→xlsx must produce a parseable workbook");
    let ods = router.convert("csv", "ods", csv.as_bytes());
    assert_eq!(ods.status, crate::ConversionStatus::Success, "{:?}", ods.error);
    let pdf = router.convert("csv", "pdf", csv.as_bytes());
    assert_eq!(pdf.status, crate::ConversionStatus::Success, "{:?}", pdf.error);
    assert!(
        pdf.output.unwrap().data.starts_with(b"%PDF"),
        "csv→pdf rides the real pdf emitter"
    );
}

/// Semicolon- and tab-delimited exports sniff their delimiter (a European
/// semicolon CSV must not collapse into one comma-column).
#[test]
fn csv_sniffs_semicolon_and_tab_delimiters() {
    let router = crate::ConversionRouter::new();
    let semi = "a;b\n1;2\n";
    let wo: WoSpreadsheet = serde_json::from_slice(
        &router
            .convert("csv", "wo-spreadsheet", semi.as_bytes())
            .output
            .unwrap()
            .data,
    )
    .unwrap();
    assert_eq!(wo.sheets[0].rows[0].cells.len(), 2);

    let tabbed = "a\tb\n1\t2\n";
    let wo: WoSpreadsheet = serde_json::from_slice(
        &router
            .convert("csv", "wo-spreadsheet", tabbed.as_bytes())
            .output
            .unwrap()
            .data,
    )
    .unwrap();
    assert_eq!(wo.sheets[0].rows[0].cells.len(), 2);
}

/// wo-spreadsheet → csv: the grid emits RFC 4180 (quoting only when the
/// grammar forces it, CRLF record ends), and round-trips through the csv
/// parser back into the same values.
#[test]
fn spreadsheet_emits_rfc4180_csv_that_round_trips() {
    let csv_in = "Name,Note\r\n\"Nut, 8mm\",\"say \"\"hi\"\"\"\r\n";
    let router = crate::ConversionRouter::new();
    let bridge = router.convert("csv", "wo-spreadsheet", csv_in.as_bytes());
    assert_eq!(bridge.status, crate::ConversionStatus::Success);
    let back = router.convert("wo-spreadsheet", "csv", &bridge.output.unwrap().data);
    assert_eq!(back.status, crate::ConversionStatus::Success, "{:?}", back.error);
    let csv_out = String::from_utf8(back.output.unwrap().data).unwrap();
    assert!(csv_out.starts_with("Name,Note\r\n"), "{csv_out}");
    assert!(csv_out.contains("\"Nut, 8mm\""), "comma field must be quoted: {csv_out}");
    assert!(csv_out.contains("\"say \"\"hi\"\"\""), "quotes must be doubled: {csv_out}");
    // The emitted csv parses back to the same values.
    let again = router.convert("csv", "wo-spreadsheet", csv_out.as_bytes());
    let wo: WoSpreadsheet =
        serde_json::from_slice(&again.output.unwrap().data).unwrap();
    assert_eq!(wo.sheets[0].rows[1].cells[0].v, "Nut, 8mm");
    assert_eq!(wo.sheets[0].rows[1].cells[1].v, "say \"hi\"");
}

/// mht → html: a multipart/related MHTML (Word's format) yields the
/// quoted-printable-encoded text/html part, decoded.
#[test]
fn mht_yields_the_quoted_printable_html_part() {
    let mht = concat!(
        "From: \"Tester\" <t@example.com>\r\n",
        "Subject: Report\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/related; type=\"text/html\"; boundary=\"----=_NextPart_01\"\r\n",
        "\r\n",
        "This is a multi-part message in MIME format.\r\n",
        "------=_NextPart_01\r\n",
        "Content-Type: text/html; charset=\"utf-8\"\r\n",
        "Content-Transfer-Encoding: quoted-printable\r\n",
        "\r\n",
        "<html><body><h1>=D0=9F=D1=80=D0=B8=D0=B2=D0=B5=D1=82</h1><p>Quarterly =\r\n",
        "report</p></body></html>\r\n",
        "------=_NextPart_01\r\n",
        "Content-Type: image/png\r\n",
        "Content-Transfer-Encoding: base64\r\n",
        "\r\n",
        "iVBORw0KGgo=\r\n",
        "------=_NextPart_01--\r\n",
    );
    let router = crate::ConversionRouter::new();
    let result = router.convert("mht", "html", mht.as_bytes());
    assert_eq!(
        result.status,
        crate::ConversionStatus::Success,
        "{:?}",
        result.error
    );
    let html = String::from_utf8(result.output.unwrap().data).unwrap();
    assert!(html.contains("Quarterly"), "soft line break must unbreak: {html}");
    assert!(html.contains("report"), "{html}");
    assert!(!html.contains("=\r\n"), "no transfer encoding may survive: {html}");
    assert!(html.contains("Привет"), "UTF-8 QP hex escapes decode: {html}");
    // …and the html pipeline runs on it (mht → docx chain).
    let docx = router.convert("mht", "docx", mht.as_bytes());
    assert_eq!(docx.status, crate::ConversionStatus::Success, "{:?}", docx.error);
}

/// mht → html: a base64-encoded single-part document decodes too.
#[test]
fn mht_base64_single_part_decodes() {
    use base64::Engine;
    let html_doc = b"<html><body><p>base64 mht body</p></body></html>";
    let mht = format!(
        "Content-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        base64::engine::general_purpose::STANDARD.encode(html_doc)
    );
    let router = crate::ConversionRouter::new();
    let result = router.convert("mht", "html", mht.as_bytes());
    assert_eq!(result.status, crate::ConversionStatus::Success, "{:?}", result.error);
    assert_eq!(result.output.unwrap().data, html_doc.to_vec());
}

/// htmlz → html: the zip container's html entry is pulled out (index.html
/// preferred over an asset), and the html pipeline runs on the result.
#[test]
fn htmlz_unwraps_its_html_entry() {
    let buf = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("mimetype", opts).unwrap();
    zip.write_all(b"application/html+zip").unwrap();
    zip.start_file("index.html", opts).unwrap();
    zip.write_all(b"<html><body><p>htmlz body text</p></body></html>")
        .unwrap();
    let htmlz = zip.finish().unwrap().into_inner();

    let router = crate::ConversionRouter::new();
    let result = router.convert("htmlz", "html", &htmlz);
    assert_eq!(
        result.status,
        crate::ConversionStatus::Success,
        "{:?}",
        result.error
    );
    let html = String::from_utf8(result.output.unwrap().data).unwrap();
    assert!(html.contains("htmlz body text"), "{html}");
    assert!(!html.contains("mimetype"), "the container entries stay behind");
    // …and the chain: htmlz → docx is a real conversion.
    let docx = router.convert("htmlz", "docx", &htmlz);
    assert_eq!(docx.status, crate::ConversionStatus::Success, "{:?}", docx.error);
    assert!(docx.output.unwrap().data.starts_with(b"PK"), "a docx package");
}

/// htmlz with an xhtml entry (Calibre's spelling) unwraps that too.
#[test]
fn htmlz_unwraps_an_xhtml_entry() {
    let buf = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(buf);
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("book.xhtml", opts).unwrap();
    zip.write_all(b"<html><body><p>xhtml inside htmlz</p></body></html>")
        .unwrap();
    let htmlz = zip.finish().unwrap().into_inner();
    let router = crate::ConversionRouter::new();
    let result = router.convert("htmlz", "txt", &htmlz);
    assert_eq!(result.status, crate::ConversionStatus::Success);
    assert!(String::from_utf8_lossy(&result.output.unwrap().data).contains("xhtml inside htmlz"));
}

/// Broken inputs fail loudly (parse errors, never empty "Success").
#[test]
fn broken_family_inputs_fail_loudly() {
    let router = crate::ConversionRouter::new();
    let r = router.convert("htmlz", "html", b"PK\x03\x04 not a zip");
    assert_eq!(r.status, crate::ConversionStatus::Failed);
    assert!(r.error.is_some());

    let r = router.convert("mht", "html", b"Content-Type: image/jpeg\r\n\r\n\xff\xff");
    assert_eq!(r.status, crate::ConversionStatus::Failed);

    let variant = with_content_types(
        &plain_docx("x"),
        r#"<?xml version="1.0"?><Types><Override PartName="/word/document.xml" ContentType="application/vnd.ms-word.document.macroEnabled.12"/></Types>"#,
    );
    // docm whose package is truncated mid-entry: the rewrite must fail loudly.
    let r = router.convert("docm", "docx", &variant[..variant.len() / 2]);
    assert_ne!(r.status, crate::ConversionStatus::Success);
}

// ── shared builders for the variant tests (real minimal packages) ──

/// A minimal REAL xlsx (one sheet named "Data", one cell), produced by the
/// crate's own xlsx bridge — the variant tests relabel its content types.
fn build_minimal_xlsx() -> Vec<u8> {
    let wo = serde_json::json!({
        "version": 1,
        "name": "Book",
        "sheetOrder": ["s1"],
        "sheets": [{
            "id": "s1",
            "name": "Data",
            "rowCount": 1,
            "columnCount": 1,
            "rows": [{"r": 1, "cells": [{"r": "A1", "t": "s", "v": "cell value"}]}],
            "merges": [],
        }],
        "sharedStrings": [],
    });
    let router = crate::ConversionRouter::new();
    let out = router.convert("wo-spreadsheet", "xlsx", wo.to_string().as_bytes());
    assert_eq!(out.status, crate::ConversionStatus::Success, "{:?}", out.error);
    out.output.unwrap().data
}

/// A minimal REAL pptx via the crate's own pptx bridge.
fn build_minimal_pptx() -> Vec<u8> {
    let wo = serde_json::json!({
        "version": 1,
        "slideSize": "9144000,6858000",
        "slides": [{
            "id": "slide-1",
            "title": "Variant Deck",
            "layout": "blank",
            "animations": [],
            "shapes": [],
        }],
    });
    let router = crate::ConversionRouter::new();
    let out = router.convert("wo-presentation", "pptx", wo.to_string().as_bytes());
    assert_eq!(out.status, crate::ConversionStatus::Success, "{:?}", out.error);
    out.output.unwrap().data
}

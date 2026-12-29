//! The hoisted merge-bridge's unit tests (WD-BRIDGE): the bridge wo-renderer-wasm proved
//! private (`merge_document_xml`, X-CHART3-WIRE pattern) now lives here as
//! [`crate::merge_package`], generalized — gained-parts detection covers ANY part, so the
//! X-CHART3 special cases (a minted numbering.xml, a fresh chart part) are instances of the
//! general rule instead of hardcoded lists.

use super::merge_package;
use std::io::{Cursor, Read, Write};
use zip::ZipArchive;

/// A package with exactly the parts given (name → bytes), Deflated, in order.
fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut out = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in parts {
            out.start_file(*name, opts).expect("start file");
            out.write_all(bytes).expect("write part");
        }
        out.finish().expect("finish");
    }
    buf.into_inner()
}

fn parts_of(bytes: &[u8]) -> Vec<String> {
    let z = ZipArchive::new(Cursor::new(bytes.to_vec())).expect("zip");
    let mut names: Vec<String> = z.file_names().flatten().map(String::from).collect();
    names.sort();
    names
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = ZipArchive::new(Cursor::new(bytes.to_vec())).expect("zip");
    let mut f = z.by_name(name).expect("part exists");
    let mut s = String::new();
    f.read_to_string(&mut s).expect("read");
    s
}

/// The original carrier: a document with the plumbing a real upload has, plus parts the
/// minimal model cannot represent (a theme, a media file) and a chart part it carries under
/// a name the model does not preserve (`chart3.xml` — the sample.docx defect).
fn original_carrier() -> Vec<u8> {
    package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/charts/chart3.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#[..]),
        ("_rels/.rels", &br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#[..]),
        ("word/document.xml", &b"<w:document><w:body><w:p><w:r><w:t>carrier</w:t></w:r></w:p></w:body></w:document>"[..]),
        ("word/_rels/document.xml.rels", &br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart3.xml"/></Relationships>"#[..]),
        ("word/charts/chart3.xml", &b"<c:chartSpace>carrier bytes</c:chartSpace>"[..]),
        ("word/theme/theme1.xml", &b"<theme>keep me byte-for-byte</theme>"[..]),
    ])
}

/// The fresh minimal serialization: a replaced document.xml (the edit) with a gained chart
/// part (`chart1.xml` — the model's freshly derived name), its relationship, and a minted
/// numbering part — plus the content types declaring them.
fn edited_minimal() -> Vec<u8> {
    package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body><w:p><w:r><w:t>carrier EDITED</w:t></w:r></w:p></w:body></w:document>"[..]),
        ("word/_rels/document.xml.rels", &br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdChart1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart1.xml"/></Relationships>"#[..]),
        ("word/charts/chart1.xml", &b"<c:chartSpace>model bytes</c:chartSpace>"[..]),
        ("word/numbering.xml", &b"<w:numbering/>"[..]),
    ])
}

/// The merge stays a merge: every original part rides byte-for-byte, document.xml comes
/// from the edit.
#[test]
fn merge_keeps_the_original_package_and_takes_the_edit_document() {
    let saved = merge_package(&original_carrier(), &edited_minimal()).expect("merge");
    let names = parts_of(&saved);
    for expected in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/_rels/document.xml.rels",
        "word/charts/chart3.xml",
        "word/theme/theme1.xml",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "{expected} must ride: {names:?}"
        );
    }
    assert!(
        part(&saved, "word/document.xml").contains("EDITED"),
        "document.xml must come from the edit"
    );
    assert_eq!(
        part(&saved, "word/theme/theme1.xml"),
        "<theme>keep me byte-for-byte</theme>",
        "unmodeled parts ride byte-for-byte"
    );
    assert!(
        part(&saved, "word/document.xml").contains("<w:t>carrier EDITED</w:t>"),
        "the edit must land"
    );
}

/// The GENERAL gained rule: a part only the minimal package carries rides, whatever it is —
/// a minted numbering.xml, a fresh chartN.xml — each with the [Content_Types] Override the
/// edited package declares it with.
#[test]
fn merge_carries_gained_parts_with_their_overrides() {
    let saved = merge_package(&original_carrier(), &edited_minimal()).expect("merge");
    let names = parts_of(&saved);
    assert!(
        names.iter().any(|n| n == "word/charts/chart1.xml"),
        "the gained chart part rides: {names:?}"
    );
    assert!(
        names.iter().any(|n| n == "word/numbering.xml"),
        "the minted numbering part rides (the DD-LIST case, now an instance of the general rule)"
    );
    let types = part(&saved, "[Content_Types].xml");
    assert!(
        types.contains("PartName=\"/word/charts/chart1.xml\"")
            && types.contains("drawingml.chart+xml"),
        "the gained chart's Override is patched in: {types}"
    );
    assert!(
        types.contains("PartName=\"/word/numbering.xml\"") && types.contains("numbering+xml"),
        "the gained numbering's Override is patched in: {types}"
    );
}

/// The gained rule also covers Default-declared parts (a media file), patched in with the
/// extension's Default when the original lacks it.
#[test]
fn merge_carries_a_gained_media_part_with_its_default() {
    let edited = package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Default Extension="png" ContentType="image/png"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/media/image1.png", &b"\x89PNG-fake"[..]),
    ]);
    let saved = merge_package(&original_carrier(), &edited).expect("merge");
    assert!(
        parts_of(&saved)
            .iter()
            .any(|n| n == "word/media/image1.png"),
        "the gained media part rides"
    );
    let types = part(&saved, "[Content_Types].xml");
    assert!(
        types.contains("Extension=\"png\"") && types.contains("image/png"),
        "the media Default rides with it: {types}"
    );
}

/// The edited rels are merged into the original's: a relationship the edit added rides when
/// its target is a part the merge saves; the original's own rels stay.
#[test]
fn merge_merges_the_relationships() {
    let saved = merge_package(&original_carrier(), &edited_minimal()).expect("merge");
    let rels = part(&saved, "word/_rels/document.xml.rels");
    assert!(
        rels.contains("Id=\"rId7\"") && rels.contains("charts/chart3.xml"),
        "the original's rels stay: {rels}"
    );
    assert!(
        rels.contains("Id=\"rIdChart1\"") && rels.contains("charts/chart1.xml"),
        "the edit's chart rel rides (its target is a gained part the merge saves): {rels}"
    );
}

/// A chart part the ORIGINAL carries under a name the model writes too is stale — the
/// model's bytes replace it (X-CHART3-PROBE: the carrier's axes edit must survive).
#[test]
fn merge_replaces_a_carrier_chart_part_with_the_model_bytes() {
    let original = package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/charts/chart1.xml", &b"<c:chartSpace>STALE carrier</c:chartSpace>"[..]),
    ]);
    let edited = package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/charts/chart1.xml", &b"<c:chartSpace>model bytes</c:chartSpace>"[..]),
    ]);
    let saved = merge_package(&original, &edited).expect("merge");
    assert_eq!(
        part(&saved, "word/charts/chart1.xml"),
        "<c:chartSpace>model bytes</c:chartSpace>",
        "the model's chart bytes replace the carrier's stale ones"
    );
}

/// The merge never invents a loss: a chart part the original carries that the edited
/// package no longer writes keeps the original's bytes.
#[test]
fn merge_keeps_a_chart_part_the_model_stopped_writing() {
    let original = package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/charts/chart3.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/charts/chart3.xml", &b"<c:chartSpace>carrier bytes</c:chartSpace>"[..]),
    ]);
    let edited = package(&[
        ("[Content_Types].xml", &br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
    ]);
    let saved = merge_package(&original, &edited).expect("merge");
    assert_eq!(
        part(&saved, "word/charts/chart3.xml"),
        "<c:chartSpace>carrier bytes</c:chartSpace>",
        "the original's chart bytes stay"
    );
}

/// WD-GATE (the gate's `comments` flow, red on the merged tree): the carrier's
/// `word/comments.xml` carried two comments and the session added a third — the merge kept the
/// carrier's part over the edited one and the new comment vanished on save (reopened: 2
/// comments, no `Check this list.` in comments.xml). The comments parts are model-owned: the
/// edited package's bytes replace the carrier's.
#[test]
fn merge_replaces_the_carrier_comments_part_with_the_model_bytes() {
    let original = package(&[
        ("[Content_Types].xml", &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/_rels/document.xml.rels", &br#"<Relationships><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/></Relationships>"#[..]),
        ("word/comments.xml", &b"<w:comments><w:comment w:id=\"1\"><w:p><w:r><w:t>Rewrite this opening.</w:t></w:r></w:p></w:comment></w:comments>"[..]),
        ("word/commentsExtended.xml", &b"<w15:commentsEx><w15:commentEx w15:paraId=\"1\" w15:done=\"0\"/></w15:commentsEx>"[..]),
        ("word/theme/theme1.xml", &b"<theme>keep me byte-for-byte</theme>"[..]),
    ]);
    let edited = package(&[
        ("[Content_Types].xml", &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body><w:commentRangeStart w:id=\"7\"/></w:body></w:document>"[..]),
        ("word/comments.xml", &b"<w:comments><w:comment w:id=\"1\"/><w:comment w:id=\"7\"><w:p><w:r><w:t>Check this list.</w:t></w:r></w:p></w:comment></w:comments>"[..]),
        ("word/commentsExtended.xml", &b"<w15:commentsEx><w15:commentEx w15:paraId=\"1\" w15:done=\"0\"/><w15:commentEx w15:paraId=\"7\" w15:done=\"0\"/></w15:commentsEx>"[..]),
    ]);
    let saved = merge_package(&original, &edited).expect("merge");
    let comments = part(&saved, "word/comments.xml");
    assert!(
        comments.contains("Check this list.") && comments.contains("w:id=\"7\""),
        "the session's new comment must reach the saved comments part: {comments}"
    );
    assert!(
        part(&saved, "word/commentsExtended.xml").contains("w15:paraId=\"7\""),
        "the comments part's extended twin is model-owned too"
    );
    assert_eq!(
        part(&saved, "word/theme/theme1.xml"),
        "<theme>keep me byte-for-byte</theme>",
        "unmodeled parts still ride byte-for-byte"
    );
}

/// The same rule for `word/numbering.xml`: a list `SetList` minted in the session lives in
/// `DocxBody::numbering`, which the serializer re-emits — the carrier's part never knows it,
/// so the edited package's definitions replace the carrier's.
#[test]
fn merge_replaces_the_carrier_numbering_part_with_the_model_bytes() {
    let original = package(&[
        ("[Content_Types].xml", &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/numbering.xml", &b"<w:numbering><w:abstractNum w:abstractNumId=\"0\"/><w:num w:numId=\"1\"/></w:numbering>"[..]),
    ]);
    let edited = package(&[
        ("[Content_Types].xml", &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..]),
        ("word/document.xml", &b"<w:document><w:body/></w:document>"[..]),
        ("word/numbering.xml", &b"<w:numbering><w:abstractNum w:abstractNumId=\"0\"/><w:num w:numId=\"1\"/><w:abstractNum w:abstractNumId=\"1\"/><w:num w:numId=\"2\"/></w:numbering>"[..]),
    ]);
    let saved = merge_package(&original, &edited).expect("merge");
    assert!(
        part(&saved, "word/numbering.xml").contains("w:numId=\"2\""),
        "the minted list definition must reach the saved numbering part"
    );
}

/// WD-GATE (the gate's `track` flow, the second red on the merged tree): Review › Track changes
/// writes `w:trackRevisions` into the model's settings (typed and into the raw capture), the
/// serializer emits that part — and the carrier's `word/settings.xml`, which still says the
/// switch is off, won. The settings part is model-owned: the edited bytes replace the carrier's.
#[test]
fn merge_replaces_the_carrier_settings_part_with_the_model_bytes() {
    let original = package(&[
        (
            "[Content_Types].xml",
            &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..],
        ),
        (
            "word/document.xml",
            &b"<w:document><w:body/></w:document>"[..],
        ),
        (
            "word/settings.xml",
            &br#"<w:settings><w:defaultTabStop w:val="720"/></w:settings>"#[..],
        ),
    ]);
    let edited = package(&[
        (
            "[Content_Types].xml",
            &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..],
        ),
        (
            "word/document.xml",
            &b"<w:document><w:body/></w:document>"[..],
        ),
        (
            "word/settings.xml",
            &br#"<w:settings><w:trackRevisions/><w:defaultTabStop w:val="720"/></w:settings>"#[..],
        ),
    ]);
    let saved = merge_package(&original, &edited).expect("merge");
    assert!(
        part(&saved, "word/settings.xml").contains("<w:trackRevisions/>"),
        "the session's Track changes switch must reach the saved settings part"
    );
}

/// The model-owned set is exactly that: the boilerplate the serializer writes without looking
/// at the opened document — the canned `word/styles.xml`, `docProps/core.xml` — never replaces
/// the carrier's, which carries the document's real styles and metadata. Nor does the page
/// furniture: the model's header re-serialization drops pictures, so the carrier's part stays.
#[test]
fn merge_keeps_the_carriers_styles_core_properties_and_furniture() {
    let original = package(&[
        (
            "[Content_Types].xml",
            &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..],
        ),
        (
            "word/document.xml",
            &b"<w:document><w:body/></w:document>"[..],
        ),
        (
            "word/styles.xml",
            &b"<w:styles><w:style w:styleId=\"Carrier\"/></w:styles>"[..],
        ),
        (
            "docProps/core.xml",
            &b"<cp:coreProperties><dc:title>Carrier title</dc:title></cp:coreProperties>"[..],
        ),
        (
            "word/header1.xml",
            &br#"<w:hdr><w:p><w:r><w:drawing>the letterhead logo</w:drawing></w:r></w:p></w:hdr>"#
                [..],
        ),
    ]);
    let edited = package(&[
        (
            "[Content_Types].xml",
            &br#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#[..],
        ),
        (
            "word/document.xml",
            &b"<w:document><w:body/></w:document>"[..],
        ),
        (
            "word/styles.xml",
            &b"<w:styles><w:style w:styleId=\"Canned\"/></w:styles>"[..],
        ),
        ("docProps/core.xml", &b"<cp:coreProperties/>"[..]),
        ("word/header1.xml", &br#"<w:hdr><w:p/></w:hdr>"#[..]),
    ]);
    let saved = merge_package(&original, &edited).expect("merge");
    assert!(
        part(&saved, "word/styles.xml").contains("Carrier"),
        "the carrier's styles stay — the serializer's canned stylesheet is not a statement about the document"
    );
    assert!(
        part(&saved, "docProps/core.xml").contains("Carrier title"),
        "the carrier's core properties stay"
    );
    assert!(
        part(&saved, "word/header1.xml").contains("letterhead logo"),
        "the carrier's page furniture stays — the model's re-serialization would drop its picture"
    );
}

/// A package the merge cannot read is an error that names the leg — the caller falls back
/// and says so, never a silent drop.
#[test]
fn merge_errors_name_the_leg() {
    let err = merge_package(b"not a zip", &edited_minimal()).expect_err("original zip");
    assert!(
        err.contains("original zip"),
        "the error names the leg: {err}"
    );
    let err = merge_package(&original_carrier(), b"not a zip").expect_err("edited zip");
    assert!(err.contains("edited zip"), "the error names the leg: {err}");
}

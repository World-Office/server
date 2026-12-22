//! Flow 5 — "round-trip five real `.docx` losslessly" (AGENTS.md done gate), natively: the
//! editor's own open → save path (`open_docx`, `current_docx`) on documents from outside this
//! crate. Loss means what a user can lose: a part of the package, a byte of a picture, a
//! paragraph's text, a table cell, an image anchor. The XML-level remainder (revision ids,
//! spell-check markers, …) is printed as a census, so it is known rather than assumed.
//! Run with `--nocapture` for the per-document report.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;

const DOCS: &[&str] = &[
    "../../../../assets/templates/sample/sample.docx",
    "../../../../assets/demo.docx",
    "../ribbon-leptos/tests/fixture/rich-fixture.docx",
    "tests/fixtures/hf-gate.docx",
    "tests/fixtures/image-gate.docx",
    "tests/fixtures/visual-gate.docx",
    // Synthetic stand-ins (WD-ROUNDTRIP): no document in this repository carries OMML
    // math or a content control, so the fixtures below are the smallest packages that
    // carry the feature — see the tests' doc comments for what they prove.
    "tests/fixtures/math-gate.docx",
    "tests/fixtures/sdt-gate.docx",
];

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).expect("a zip package");
    (0..archive.len())
        .filter_map(|i| {
            let mut file = archive.by_index(i).ok()?;
            if file.is_dir() {
                return None;
            }
            let mut data = Vec::new();
            file.read_to_end(&mut data).ok()?;
            Some((file.name().to_string(), data))
        })
        .collect()
}

/// Every tag of an XML document in order: `(position, name, position after the tag, kind)`
/// with kind 0 = open, 1 = close, 2 = self-closing.
fn tags(xml: &str) -> Vec<(usize, &str, usize, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(a) = xml[i..].find('<') {
        let a = i + a;
        let rest = &xml[a + 1..];
        let (closing, name_start) = match rest.as_bytes().first() {
            Some(b'/') => (true, 1),
            Some(b'?' | b'!') => {
                i = match rest.find('>') {
                    Some(e) => a + e + 1,
                    None => xml.len(),
                };
                continue;
            }
            _ => (false, 0),
        };
        let name_len = rest[name_start..]
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len() - name_start);
        let name = &rest[name_start..name_start + name_len];
        let end = a + 1 + rest.find('>').expect("tag end");
        let empty = xml.as_bytes()[end - 1] == b'/';
        out.push((
            a,
            name,
            end + 1,
            if closing {
                1
            } else if empty {
                2
            } else {
                0
            },
        ));
        i = end + 1;
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// What a reader sees in `document.xml`, in document order: every paragraph as
/// `(text/drawings)` — table paragraphs included — and the tables as grids of cell text.
fn structure(xml: &str) -> (Vec<String>, Vec<Vec<Vec<String>>>) {
    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut drawings = 0usize;
    let mut cell = String::new();
    let mut tables: Vec<Vec<Vec<String>>> = Vec::new();
    for &(_, name, after, kind) in tags(xml).iter() {
        match (name, kind) {
            ("w:p", 0) => depth += 1,
            ("w:p", 1) => {
                depth -= 1;
                if depth == 0 {
                    let text = format!("({}/{drawings})", current.trim());
                    current.clear();
                    drawings = 0;
                    cell.push_str(&text);
                    cell.push('\n');
                    paragraphs.push(text);
                }
            }
            ("w:drawing" | "w:pict" | "w:object", 0 | 2) => drawings += 1,
            ("w:t", 0) => {
                let text_end = xml[after..]
                    .find('<')
                    .map(|e| after + e)
                    .unwrap_or(xml.len());
                current.push_str(&unescape(&xml[after..text_end]));
            }
            ("w:tc", 1) => {
                if let Some(table) = tables.last_mut() {
                    table
                        .last_mut()
                        .expect("a row")
                        .push(std::mem::take(&mut cell));
                }
            }
            ("w:tr", 0) => {
                if let Some(table) = tables.last_mut() {
                    table.push(Vec::new());
                }
            }
            ("w:tbl", 0) => tables.push(Vec::new()),
            _ => {}
        }
    }
    (paragraphs, tables)
}

/// How often each element occurs.
fn census(xml: &str) -> BTreeMap<&str, usize> {
    let mut c = BTreeMap::new();
    for &(_, name, _, kind) in tags(xml).iter() {
        if kind != 1 {
            *c.entry(name).or_insert(0) += 1;
        }
    }
    c
}

/// Value of an attribute of the tag starting at `xml[at..]` (a `<`).
fn attr<'a>(xml: &'a str, at: usize, name: &str) -> Option<&'a str> {
    let end = at + xml[at..].find('>')?;
    let tag = &xml[at..end];
    let i = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = &tag[i..];
    Some(&value[..value.find('"')?])
}

/// The verbatim source of every `<name>…</name>` element, in document order.
/// Balanced: nested occurrences fold into their outermost element. A feature
/// the model captures as a verbatim XML subtree (OMML math, `w:sdtPr`) must
/// reappear byte-exact in the saved package — this is the probe.
fn elements<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for &(at, tag, after, kind) in tags(xml).iter() {
        if tag != name {
            continue;
        }
        match kind {
            0 => {
                if depth == 0 {
                    start = at;
                }
                depth += 1;
            }
            1 => {
                depth -= 1;
                if depth == 0 {
                    out.push(&xml[start..after]);
                }
            }
            _ => {
                if depth == 0 {
                    out.push(&xml[at..after]);
                }
            }
        }
    }
    out
}

/// Header and footer references of the package's `document.xml` that do not lead to a part.
fn unresolved_references(parts: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let text = |name: &str| {
        String::from_utf8_lossy(parts.get(name).map_or(b"".as_slice(), Vec::as_slice)).into_owned()
    };
    let rels = text("word/_rels/document.xml.rels");
    let targets: BTreeMap<&str, &str> = tags(&rels)
        .iter()
        .filter(|t| t.1 == "Relationship")
        .filter_map(|&(a, _, _, _)| Some((attr(&rels, a, "Id")?, attr(&rels, a, "Target")?)))
        .collect();
    let doc = text("word/document.xml");
    tags(&doc)
        .iter()
        .filter(|t| matches!(t.1, "headerReference" | "footerReference"))
        .filter_map(|&(a, name, _, _)| attr(&doc, a, "r:id").map(|id| (name, id)))
        .filter(|(_, id)| {
            !targets
                .get(id)
                .is_some_and(|target| parts.contains_key(&format!("word/{target}")))
        })
        .map(|(name, id)| format!("{name} → {id}"))
        .collect()
}

/// Relationship ids are the serializer's to choose (it names the header `rIdHdr`, the footer
/// `rIdFtr`); that they still resolve is `unresolved_references`' job. A directory entry's
/// content type (`docProps/` → `application/octet-stream` on save) is package plumbing.
fn plumbing_blurred(model: &str) -> String {
    let model = model.replace(
        "content_type: Some(\"application/octet-stream\")",
        "content_type: None",
    );
    let mut out = String::with_capacity(model.len());
    let mut rest = model.as_str();
    while let Some(at) = rest.find("r:id=\\\"") {
        out.push_str(&rest[..at + 7]);
        let tail = &rest[at + 7..];
        rest = &tail[tail.find('\\').unwrap_or(tail.len())..];
        out.push('?');
    }
    out.push_str(rest);
    out
}

/// The CI red this module exists for (WD-BRIDGE): sample.docx carries its chart as
/// `word/charts/chart3.xml` — a name the model does not preserve, so the save re-christens
/// it `chart1.xml` and the original part VANISHES (parts 19 → 19, missing
/// `["word/charts/chart3.xml"]`), while the chart's anchor paragraph empties into a husk and
/// the re-created chart paragraph lands at the end (paragraphs 9 → 10). A save that loses a
/// part of the document is the defect; the original package is the carrier the save merges
/// over, and the chart's anchor paragraph leaves no husk behind.
#[test]
fn chart3_fixture_survives_the_save() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let original = std::fs::read(root.join(DOCS[0])).expect("fixture present");
    let before = parts(&original);
    assert!(
        before.contains_key("word/charts/chart3.xml"),
        "the fixture must carry the chart part this test is about"
    );
    wo_word_dom::open_docx(&original).expect("the editor opens the document");
    let saved = wo_word_dom::current_docx().expect("the editor saves the document");
    let after = parts(&saved);

    let missing: Vec<&str> = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .map(String::as_str)
        .collect();
    assert!(
        missing.is_empty(),
        "the save lost parts of the original package: {missing:?}"
    );
    assert!(
        after.contains_key("word/charts/chart3.xml"),
        "word/charts/chart3.xml — the part the CI red names — must survive the save"
    );

    let xml = |m: &BTreeMap<String, Vec<u8>>| -> String {
        String::from_utf8_lossy(m.get("word/document.xml").expect("document.xml")).into_owned()
    };
    let (p0, t0) = structure(&xml(&before));
    let (p1, t1) = structure(&xml(&after));
    assert_eq!(p0, p1, "the chart's anchor paragraph must not husk or move");
    assert_eq!(t0, t1, "tables must survive the save");
}

/// WD-ROUNDTRIP: OMML math must survive the editor's open → save path.
///
/// This fixture is SYNTHETIC (`tests/fixtures/math-gate.docx`): no document in this
/// repository — the assets repo included — carries `m:oMath`, so the smallest package
/// that carries the feature stands in (content types + one `word/document.xml` with a
/// display `m:oMathPara` paragraph and an inline `m:oMath`). The typed model has no
/// math equivalent: the parser captures each math element's subtree verbatim and the
/// serializer re-emits it unchanged, so every `m:oMath` of the original must reappear
/// BYTE-EXACT in the saved `word/document.xml`. Anything else is a named failure —
/// a save that silently drops the document's equations is the defect this pins.
#[test]
fn math_omml_fixture_survives_the_save() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let original = std::fs::read(root.join(DOCS[6])).expect("fixture present");
    let before = parts(&original);
    assert!(
        before
            .get("word/document.xml")
            .is_some_and(|xml| !elements(String::from_utf8_lossy(xml).as_ref(), "m:oMath").is_empty()),
        "the fixture must carry the m:oMath math this test is about"
    );
    wo_word_dom::open_docx(&original).expect("the editor opens the document");
    let saved = wo_word_dom::current_docx().expect("the editor saves the document");
    let after = parts(&saved);

    let missing: Vec<&str> = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .map(String::as_str)
        .collect();
    let xml = |m: &BTreeMap<String, Vec<u8>>| -> String {
        String::from_utf8_lossy(m.get("word/document.xml").expect("document.xml")).into_owned()
    };
    let (x0, x1) = (xml(&before), xml(&after));
    let math = elements(&x0, "m:oMath");
    let math_after = elements(&x1, "m:oMath");
    let para = elements(&x0, "m:oMathPara");
    let kept_math = math.iter().filter(|m| x1.contains(**m)).count();
    let kept_para = para.iter().filter(|m| x1.contains(**m)).count();

    let (p0, t0) = structure(&x0);
    let (p1, t1) = structure(&x1);
    println!(
        "math-gate.docx: parts {} → {} (missing {missing:?}); m:oMath {}/{} byte-exact, \
         m:oMathPara {}/{} byte-exact; paragraphs {} → {}, tables {} → {}",
        before.len(),
        after.len(),
        kept_math,
        math.len(),
        kept_para,
        para.len(),
        p0.len(),
        p1.len(),
        t0.len(),
        t1.len(),
    );

    assert!(
        missing.is_empty(),
        "the save lost parts of the original package: {missing:?}"
    );
    assert_eq!(
        math_after.len(),
        math.len(),
        "the save must keep every m:oMath element"
    );
    assert_eq!(
        kept_math,
        math.len(),
        "every m:oMath subtree must survive the save byte-exact: lost {math:?}"
    );
    assert_eq!(
        kept_para,
        para.len(),
        "the display-math m:oMathPara wrapper must survive the save byte-exact: lost {para:?}"
    );
    assert_eq!(p0, p1, "the math paragraphs must keep their text and order");
    assert_eq!(t0, t1, "tables must survive the save");
}

/// WD-ROUNDTRIP: content controls (`w:sdt`) must survive the editor's open → save path.
///
/// This fixture is SYNTHETIC (`tests/fixtures/sdt-gate.docx`), for the same reason as the
/// math one: no document in this repository carries a `w:sdt`, so the smallest package
/// that carries the feature stands in — a block-level control wrapping two paragraphs
/// (P2-06 `DocxSdtWrap`) and an inline control wrapping a run inside a third paragraph
/// (marker runs carrying the verbatim `w:sdtPr`). The wrappers may be re-spelled by the
/// serializer, but their count must hold, every verbatim `w:sdtPr` must reappear
/// byte-exact, and the wrapped paragraphs must keep their text and order.
#[test]
fn content_control_sdt_fixture_survives_the_save() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let original = std::fs::read(root.join(DOCS[7])).expect("fixture present");
    let before = parts(&original);
    assert!(
        before
            .get("word/document.xml")
            .is_some_and(|xml| !elements(String::from_utf8_lossy(xml).as_ref(), "w:sdt").is_empty()),
        "the fixture must carry the w:sdt content control this test is about"
    );
    wo_word_dom::open_docx(&original).expect("the editor opens the document");
    let saved = wo_word_dom::current_docx().expect("the editor saves the document");
    let after = parts(&saved);

    let missing: Vec<&str> = before
        .keys()
        .filter(|k| !after.contains_key(*k))
        .map(String::as_str)
        .collect();
    let xml = |m: &BTreeMap<String, Vec<u8>>| -> String {
        String::from_utf8_lossy(m.get("word/document.xml").expect("document.xml")).into_owned()
    };
    let (x0, x1) = (xml(&before), xml(&after));
    let sdt = elements(&x0, "w:sdt").len();
    let sdt_after = elements(&x1, "w:sdt").len();
    let pr = elements(&x0, "w:sdtPr");
    let kept_pr = pr.iter().filter(|p| x1.contains(**p)).count();

    let (p0, t0) = structure(&x0);
    let (p1, t1) = structure(&x1);
    println!(
        "sdt-gate.docx: parts {} → {} (missing {missing:?}); w:sdt {sdt} → {sdt_after}, \
         w:sdtPr verbatim {kept_pr}/{}; paragraphs {} → {}, tables {} → {}",
        before.len(),
        after.len(),
        pr.len(),
        p0.len(),
        p1.len(),
        t0.len(),
        t1.len(),
    );

    assert!(
        missing.is_empty(),
        "the save lost parts of the original package: {missing:?}"
    );
    assert_eq!(
        sdt_after, sdt,
        "the save must keep every w:sdt content control"
    );
    assert_eq!(
        kept_pr,
        pr.len(),
        "every w:sdtPr must survive the save byte-exact: lost {pr:?}"
    );
    assert_eq!(
        p0, p1,
        "the paragraphs inside the content controls must keep their text and order"
    );
    assert_eq!(t0, t1, "tables must survive the save");
}

#[test]
fn real_documents_round_trip_losslessly() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut report = String::new();
    let mut failures = Vec::new();
    for doc in DOCS {
        let name = doc.rsplit('/').next().unwrap();
        let original = std::fs::read(root.join(doc)).expect("fixture present");
        let before = parts(&original);
        wo_word_dom::open_docx(&original).expect("the editor opens the document");
        let saved = wo_word_dom::current_docx().expect("the editor saves the document");
        let after = parts(&saved);
        let xml = |m: &BTreeMap<String, Vec<u8>>| -> String {
            String::from_utf8_lossy(m.get("word/document.xml").expect("document.xml")).into_owned()
        };
        let (x0, x1) = (xml(&before), xml(&after));
        let (p0, t0) = structure(&x0);
        let (p1, t1) = structure(&x1);

        let missing: Vec<&str> = before
            .keys()
            .filter(|k| !after.contains_key(*k))
            .map(String::as_str)
            .collect();
        let changed_media: Vec<&str> = before
            .iter()
            .filter(|(k, v)| k.starts_with("word/media/") && after.get(*k) != Some(v))
            .map(|(k, _)| k.as_str())
            .collect();
        let model_text = |bytes: &[u8]| {
            let mut doc = wo_ooxml::OoxmlParser::new()
                .parse(bytes)
                .expect("the document parses");
            // The unmanaged-parts bag is package plumbing, not the document's content: the
            // merge keeps the ORIGINAL package's parts verbatim, so a part the model
            // re-christened (sample.docx's word/charts/chart3.xml — the model writes its
            // chart as chart1.xml) rides the saved package as a bag part instead of a
            // modeled one. The bag's byte-preservation is asserted at the package level
            // above (missing parts, changed media); the model comparison here is about what
            // a reader gets: blocks, tables, charts, numbering.
            if let Some(body) = doc.docx_body.as_mut() {
                body.unmanaged_parts.clear();
            }
            format!("{:?}", doc.docx_body)
        };
        let (m0, m1) = (
            plumbing_blurred(&model_text(&original)),
            plumbing_blurred(&model_text(&saved)),
        );
        let fixed_point = m0 == m1;
        let first_difference = m0
            .bytes()
            .zip(m1.bytes())
            .position(|(a, b)| a != b)
            .map(|at| {
                let show = |m: &str| {
                    m[at.saturating_sub(90).min(at)..]
                        .chars()
                        .take(180)
                        .collect::<String>()
                };
                format!(
                    "\n  model, first difference at {at}:\n    before: {}\n    after:  {}",
                    show(&m0),
                    show(&m1)
                )
            })
            .unwrap_or_default();
        let unresolved = unresolved_references(&after);
        let same_text = p0 == p1;
        let same_tables = t0 == t1;

        report.push_str(&format!(
            "\n{name}: {} B → {} B; parts {} → {} (missing {missing:?}); changed media \
             {changed_media:?}; paragraphs {} → {}, tables {} → {}; text {}, tables {}, model \
             fixed point {fixed_point}{first_difference}\n  unresolved header/footer references \
             after save: {unresolved:?}\n",
            original.len(),
            saved.len(),
            before.len(),
            after.len(),
            p0.len(),
            p1.len(),
            t0.len(),
            t1.len(),
            if same_text { "kept" } else { "CHANGED" },
            if same_tables { "kept" } else { "CHANGED" },
        ));
        if !same_text {
            for (i, (a, b)) in p0.iter().zip(p1.iter()).enumerate() {
                if a != b {
                    report.push_str(&format!("  paragraph {i}: {a:?}\n           → {b:?}\n"));
                }
            }
            let extra = |l: usize, r: usize| (l.min(r)..r.max(l)).collect::<Vec<_>>();
            for i in extra(p0.len(), p1.len()) {
                report.push_str(&format!(
                    "  paragraph {i}: {:?} → {:?}\n",
                    p0.get(i).unwrap_or(&"—".into()),
                    p1.get(i).unwrap_or(&"—".into())
                ));
            }
        }
        if !same_tables {
            report.push_str(&format!(
                "  tables before: {t0:#?}\n  tables after:  {t1:#?}\n"
            ));
        }
        let (c0, c1) = (census(&x0), census(&x1));
        let lost: Vec<String> = c0
            .iter()
            .filter(|(k, v)| c1.get(**k).is_none_or(|n| n < *v))
            .map(|(k, v)| format!("{k}×{v}→{}", c1.get(*k).unwrap_or(&0)))
            .collect();
        report.push_str(&format!("  element census lost: {lost:?}\n"));

        if !missing.is_empty() {
            failures.push(format!("{name}: parts missing after save: {missing:?}"));
        }
        if !changed_media.is_empty() {
            failures.push(format!(
                "{name}: pictures changed after save: {changed_media:?}"
            ));
        }
        if !same_text {
            failures.push(format!("{name}: paragraph text changed"));
        }
        if !same_tables {
            failures.push(format!("{name}: tables changed"));
        }
        if !fixed_point {
            failures.push(format!(
                "{name}: the saved document parses to a different model (beyond relationship ids)"
            ));
        }
        if !unresolved.is_empty() {
            failures.push(format!(
                "{name}: header/footer references lost: {unresolved:?}"
            ));
        }
    }
    println!("{report}");
    assert!(failures.is_empty(), "{}\n{report}", failures.join("\n"));
}

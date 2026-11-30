//! Lang — engine ops of the lang family (`crate::ops`): language, hyphenation, line
//! numbering, columns and drop cap. Every op answers an honest `Err` — the model has not
//! grown what each one needs — and [`apply`] says exactly what is missing, op by op:
//!
//! * `set-document-language` — no language model: a run carries no `w:lang` and the body has
//!   no document default, so the document language is a DISPLAY value the host keeps
//!   (`ribbon::ops::lang`); the host never dispatches this op.
//! * `insert-drop-cap` — a dropped capital is a frame-bound run (Word puts the letter in a
//!   paragraph of its own under `w:framePr w:dropCap`), and the run model has no frame.
//! * `set-hyphenation` — the layout never breaks a word (`w:autoHyphenation` is not read; and
//!   no hyphenation dictionary is embedded — the spell family's gap).
//! * `set-line-numbers` — no line numbering: `w:lnNumType` is not read and the layout draws
//!   no numbers in the margin.
//! * `set-columns` — the layout flows ONE column: `SectionProperties.cols` exists, but the
//!   parser keeps `w:sectPr` verbatim (`raw_sect_pr`), the serializer re-emits it unchanged
//!   and nothing ever reads `cols`.
//!
//! [`lang_tests`] holds the tripwires: a document carrying every one of these settings is
//! parsed, and nothing typed comes out of it. The day wo-ooxml grows a field for one of them,
//! the test naming it fails and the reason here is stale — that is when the op gets
//! implemented. Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its
//! `pub(crate)` helpers (`paragraph_at_mut`, `split_run_at`, …) through [`OpCtx`] once an op
//! needs them. `lib.rs` stores the body, clears a consumed selection and re-lays out after
//! you return. Contract: an op that did nothing is an `Err` whose text does NOT start with
//! the op name — never a fake `Ok`. Unit tests live in [`lang_tests`] (inline).
use super::OpCtx;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "set-document-language",
    "insert-drop-cap",
    "set-hyphenation",
    "set-line-numbers",
    "set-columns",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, _value: &str, _ctx: &mut OpCtx) -> Result<(), String> {
    match gap(op) {
        Some(reason) => Err(format!("not implemented: {reason}")),
        None => Err(format!("unknown op for the lang family: `{op}`")),
    }
}

/// Why the engine cannot apply `op` yet (`None` for a name that is not this family's).
fn gap(op: &str) -> Option<&'static str> {
    match op {
        "set-document-language" => Some(
            "the engine has no language model — the document language is a display value the host keeps",
        ),
        "insert-drop-cap" => {
            Some("a dropped capital is a frame-bound run, and the run model has no frame")
        }
        "set-hyphenation" => Some("the engine has no hyphenation (the layout never breaks a word)"),
        "set-line-numbers" => {
            Some("the engine has no line numbering (the layout draws no line numbers)")
        }
        "set-columns" => Some(
            "the engine lays out one column (a section's `w:cols` is kept verbatim, never flowed)",
        ),
        _ => None,
    }
}

#[cfg(test)]
mod lang_tests {
    use super::*;
    use crate::CursorPos;
    use std::io::Write;
    use wo_ooxml::model::{DocxBlock, DocxBody, DocxParagraph, DocxRun, SectionProperties};
    use wo_ooxml::OoxmlParser;

    fn ctx() -> OpCtx<'static> {
        OpCtx {
            doc_handle: u32::MAX,
            body: Box::leak(Box::new(DocxBody::default())),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    /// Every op of the family answers `Err` — "not implemented", with its reason — and never
    /// starts with the op name (the host prefixes `"<command> failed — "`).
    #[test]
    fn every_op_refuses_with_its_reason() {
        assert!(!OPS.is_empty());
        for op in OPS {
            assert!(gap(op).is_some(), "`{op}` is registered but has no reason");
            let err = apply(op, "", &mut ctx()).expect_err("a stub never succeeds");
            assert!(err.starts_with("not implemented: "), "{op}: {err}");
            assert!(!err.starts_with(op), "{op}: {err}");
            assert_eq!(err, format!("not implemented: {}", gap(op).unwrap()));
            // The value changes nothing: a refused op refuses the same way with one.
            assert_eq!(apply(op, "de-DE", &mut ctx()).unwrap_err(), err);
        }
    }

    /// A name outside `OPS` is nobody's op — refused, never applied.
    #[test]
    fn a_foreign_op_is_refused() {
        let err = apply("set-run-language", "de-DE", &mut ctx()).expect_err("not a lang op");
        assert_eq!(err, "unknown op for the lang family: `set-run-language`");
        assert!(gap("").is_none());
    }

    /// A refusal touches nothing: the body is byte-for-byte the same after every op.
    #[test]
    fn a_refusal_leaves_the_body_alone() {
        let mut ctx = ctx();
        let before = serde_json::to_string(ctx.body).unwrap();
        for op in OPS {
            let _ = apply(op, "2", &mut ctx);
        }
        assert_eq!(serde_json::to_string(ctx.body).unwrap(), before);
    }

    // ── the tripwires: the model has NOT grown these ─────────────────────────────────────
    //
    // One document carries every setting the family would need — a dropped capital, a run
    // language, hyphenation, line numbers, two columns — and is parsed for real. Nothing typed
    // may come out of it: the day the parser grows one of these, the test naming it fails and
    // the reason in `gap` is stale.

    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

    /// The document of the tripwires: "T" as a dropped capital with a German run language,
    /// "he rest" after it, line numbering and two columns in the section.
    fn tripwire_docx() -> DocxBody {
        let document = format!(
            r#"<w:document xmlns:w="{W}"><w:body>
<w:p><w:pPr><w:framePr w:dropCap="drop" w:lines="3"/></w:pPr><w:r><w:rPr><w:lang w:val="de-DE"/></w:rPr><w:t>T</w:t></w:r></w:p>
<w:p><w:r><w:t>he rest</w:t></w:r></w:p>
<w:sectPr><w:lnNumType w:countBy="1"/><w:cols w:num="2" w:space="425"/></w:sectPr>
</w:body></w:document>"#
        );
        let settings = format!(
            r#"<w:settings xmlns:w="{W}"><w:autoHyphenation w:val="true"/><w:themeFontLang w:val="de-DE"/></w:settings>"#
        );
        let bytes = docx(&[
            ("word/document.xml", &document),
            ("word/settings.xml", &settings),
        ]);
        let doc = OoxmlParser::new()
            .parse(&bytes)
            .expect("the tripwire docx parses");
        let body = doc.docx_body.expect("a docx has a body");
        assert_eq!(body.blocks.len(), 2, "both paragraphs parsed");
        body
    }

    /// A minimal docx around `(part, xml)` pairs.
    fn docx(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("[Content_Types].xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>
</Types>"#,
        )
        .unwrap();
        for (name, xml) in parts {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn paragraphs(body: &DocxBody) -> Vec<&DocxParagraph> {
        body.blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// `insert-drop-cap`: the dropped paragraph has no frame and no drop cap — typed.
    #[test]
    fn the_model_has_no_drop_cap() {
        let body = tripwire_docx();
        let para = &serde_json::to_value(paragraphs(&body)[0]).unwrap();
        assert!(!has_key_naming(para, "frame"), "{para}");
        assert!(!has_key_naming(para, "drop"), "{para}");
        // The paragraphs' defaults do not carry one either (a fresh paragraph).
        assert!(!has_key_naming(
            &serde_json::to_value(DocxParagraph::default()).unwrap(),
            "frame"
        ));
        assert!(!has_key_naming(
            &serde_json::to_value(DocxParagraph::default()).unwrap(),
            "drop"
        ));
    }

    /// `set-document-language`: neither the run nor the settings typed the language.
    #[test]
    fn the_model_has_no_language() {
        let body = tripwire_docx();
        let run = &serde_json::to_value(&paragraphs(&body)[0].runs[0]).unwrap();
        assert_eq!(run["text"], "T", "the dropped letter is the run");
        assert!(!has_key_naming(run, "lang"), "{run}");
        assert!(!has_key_naming(
            &serde_json::to_value(DocxRun::default()).unwrap(),
            "lang"
        ));
        let settings =
            serde_json::to_value(body.settings.as_ref().expect("settings parsed")).unwrap();
        assert!(!has_key_naming(&settings, "lang"), "{settings}");
    }

    /// `set-hyphenation`: the settings keep `w:autoHyphenation` verbatim only.
    #[test]
    fn the_model_has_no_hyphenation() {
        let body = tripwire_docx();
        let settings = body.settings.expect("settings parsed");
        let typed = serde_json::to_value(&settings).unwrap();
        assert!(!has_key_naming(&typed, "hyphen"), "{typed}");
        assert!(settings
            .raw_xml
            .as_deref()
            .unwrap()
            .contains("autoHyphenation"));
    }

    /// `set-line-numbers` / `set-columns`: the section is verbatim — line numbering and the
    /// column count typed nowhere (no paragraph carries a typed section, and the body has no
    /// typed section of its own).
    #[test]
    fn the_section_is_verbatim_only() {
        let body = tripwire_docx();
        let raw = body
            .raw_sect_pr
            .as_deref()
            .expect("the body sectPr is kept");
        assert!(raw.contains("lnNumType") && raw.contains("w:cols"), "{raw}");
        for para in paragraphs(&body) {
            assert!(
                para.section_properties.is_none(),
                "a paragraph typed its section"
            );
        }
        assert!(!has_key_naming(&serde_json::to_value(&body).unwrap(), "ln"));
        // `cols` exists on the type, but nothing ever sets it from a document.
        assert!(!has_key_naming(
            &serde_json::to_value(&body).unwrap(),
            "cols"
        ));
        assert_eq!(
            serde_json::to_value(SectionProperties::default()).unwrap()["cols"],
            serde_json::Value::Null
        );
    }

    /// Does any key of the JSON tree contain `fragment` (case-insensitive)?
    fn has_key_naming(value: &serde_json::Value, fragment: &str) -> bool {
        let fragment = fragment.to_ascii_lowercase();
        match value {
            serde_json::Value::Object(map) => map.iter().any(|(k, v)| {
                k.to_ascii_lowercase().contains(&fragment) || has_key_naming(v, &fragment)
            }),
            serde_json::Value::Array(items) => items.iter().any(|v| has_key_naming(v, &fragment)),
            _ => false,
        }
    }
}

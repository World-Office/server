//! Lang — engine ops of the lang family (`crate::ops`): language, hyphenation, line
//! numbering, columns and drop cap. The stubs answer an honest `Err` — the model has not
//! grown what each one needs — and [`apply`] says exactly what is what, op by op:
//!
//! * `set-document-language` — no language model: a run carries no `w:lang` and the body has
//!   no document default, so the document language is a DISPLAY value the host keeps
//!   (`ribbon::ops::lang`); the host never dispatches this op.
//! * `insert-drop-cap` — a dropped capital is a frame-bound run (Word puts the letter in a
//!   paragraph of its own under `w:framePr w:dropCap`), and the run model has no frame.
//! * `set-hyphenation` — the document's hyphenation switches (R-HYPHENATION): the op
//!   writes `w:autoHyphenation` + `w:doNotHyphenateCaps` INTO the typed settings
//!   (`wo-ooxml::model::DocxSettings::set_hyphenation` — the typed fields AND a surgical
//!   rewrite of the verbatim `raw_xml`, since the serializer prefers the raw capture),
//!   and the LAYOUT honours it: with the setting on, a word that would overflow its line
//!   breaks at the hyphenation dictionary's break points (`crate::hyphenation`, the
//!   embedded en-US TEX patterns) instead of moving whole to the next line.
//! * `set-line-numbers` — no line numbering: `w:lnNumType` is not read and the layout draws
//!   no numbers in the margin.
//! * `set-columns` — the section's column flow (DD-COLUMNS): the op writes `w:cols`
//!   (count, gap, divider, optional per-column width) INTO the body's raw `sectPr`
//!   (`wo-ooxml::model::DocxBody::set_cols_tw` — the string-level surgery the page
//!   geometry uses), and the layout flows the body text column-wise from it. The
//!   parser keeps `w:sectPr` verbatim (`raw_sect_pr`) and the serializer re-emits it,
//!   so a save/reload keeps the setup; no typed body field ever carries it.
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
use wo_ooxml::model::DocxSettings;

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "set-document-language",
    "insert-drop-cap",
    "set-hyphenation",
    "set-line-numbers",
    "set-columns",
];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        // The applied ops of the family (DD-COLUMNS, R-HYPHENATION).
        "set-columns" => set_columns(value, ctx),
        "set-hyphenation" => set_hyphenation(value, ctx),
        op => match gap(op) {
            Some(reason) => Err(format!("not implemented: {reason}")),
            None => Err(format!("unknown op for the lang family: `{op}`")),
        },
    }
}

/// `set-columns` (DD-COLUMNS): write the section's column setup into the body's raw
/// `sectPr` (`w:cols` — wo-ooxml `DocxBody::set_cols_tw`), so the next layout flows the
/// body text column-wise and a save/reload keeps the setup. `value` is the host's JSON
/// `{"num":1-3,"space":<twips>,"sep":<bool>,"width":<twips>?}` (a bare `"2"` spells just
/// the count). An invalid value refuses honestly and touches nothing.
fn set_columns(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    // A bare number ("2") or a JSON number rides as just the count; an object spells
    // the full setup; anything else refuses.
    let v = match serde_json::from_str::<serde_json::Value>(value) {
        Ok(v) => v,
        Err(_) => match value.trim().parse::<i64>() {
            Ok(n) => serde_json::json!({ "num": n }),
            Err(_) => {
                return Err(format!(
                    "the columns value is neither JSON nor a count: `{value}`"
                ))
            }
        },
    };
    let v = if v.is_number() {
        serde_json::json!({ "num": v.as_i64().unwrap_or(1) })
    } else {
        v
    };
    // The count must be an integer 1..=3 when present at all — a non-numeric num
    // refuses (a silent "1 column" would fake the apply).
    let num = match v.get("num") {
        None => 1,
        Some(n) => n
            .as_i64()
            .filter(|n| (1..=3).contains(n))
            .ok_or_else(|| format!("the column count must be an integer 1-3, got: {n}"))?,
    };
    let space = v.get("space").and_then(|s| s.as_i64()).unwrap_or(720);
    if !(0..=20000).contains(&space) {
        return Err(format!("the column spacing {space} twips is out of range"));
    }
    let sep = v.get("sep").and_then(|s| s.as_bool()).unwrap_or(false);
    let width = v.get("width").and_then(|w| w.as_i64()).filter(|w| *w > 0);
    ctx.body
        .set_cols_tw(num as i32, space as i32, sep, width.map(|w| w as i32));
    Ok(())
}

/// `set-hyphenation` (R-HYPHENATION): write the document's hyphenation switches into the
/// typed settings (`w:autoHyphenation`, `w:doNotHyphenateCaps`) — the layout honours them
/// (`crate::hyphenation`). `value` is the host's JSON `{"auto":<bool>,"caps":<bool>}`
/// (`caps` = OO's "Hyphenate words in CAPS" checkbox, so `false` writes the
/// `w:doNotHyphenateCaps` element). An invalid value refuses honestly and touches nothing.
fn set_hyphenation(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let v: serde_json::Value = serde_json::from_str(value)
        .map_err(|_| format!("the hyphenation value is not JSON: `{value}`"))?;
    let auto = v
        .get("auto")
        .and_then(|a| a.as_bool())
        .ok_or("the hyphenation value needs a boolean \"auto\"")?;
    let caps = v
        .get("caps")
        .and_then(|c| c.as_bool())
        .ok_or("the hyphenation value needs a boolean \"caps\"")?;
    ctx.body
        .settings
        .get_or_insert_with(DocxSettings::default)
        .set_hyphenation(auto, caps);
    Ok(())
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
        "set-line-numbers" => {
            Some("the engine has no line numbering (the layout draws no line numbers)")
        }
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

    /// Every stub op of the family answers `Err` — "not implemented", with its reason — and
    /// never starts with the op name (the host prefixes `"<command> failed — "`). The applied
    /// ops (`set-columns`, DD-COLUMNS; `set-hyphenation`, R-HYPHENATION) are exercised in
    /// their own tests below.
    #[test]
    fn every_op_refuses_with_its_reason() {
        assert!(!OPS.is_empty());
        let stubs = ["set-columns", "set-hyphenation"];
        for op in OPS.iter().filter(|op| !stubs.contains(op)) {
            assert!(gap(op).is_some(), "`{op}` is registered but has no reason");
            let err = apply(op, "", &mut ctx()).expect_err("a stub never succeeds");
            assert!(err.starts_with("not implemented: "), "{op}: {err}");
            assert!(!err.starts_with(op), "{op}: {err}");
            assert_eq!(err, format!("not implemented: {}", gap(op).unwrap()));
            // The value changes nothing: a refused op refuses the same way with one.
            assert_eq!(apply(op, "de-DE", &mut ctx()).unwrap_err(), err);
        }
        // The applied ops are registered (the dispatcher routes by OPS) and have no gap.
        assert!(OPS.contains(&"set-columns"));
        assert!(gap("set-columns").is_none());
        assert!(OPS.contains(&"set-hyphenation"));
        assert!(gap("set-hyphenation").is_none());
    }

    /// `set-columns` writes `w:cols` into the body's raw sectPr — the JSON and the bare
    /// count both — and an invalid value refuses honestly and touches nothing.
    #[test]
    fn set_columns_writes_the_sectpr_cols() {
        let mut ctx = ctx();
        // The bare count form (the host's simplest value).
        apply("set-columns", "2", &mut ctx).expect("the count applies");
        let c = ctx.body.cols_tw();
        assert_eq!((c.num, c.space, c.sep, c.width), (2, 720, false, None));
        // The dialog's full JSON: count + spacing + divider.
        apply(
            "set-columns",
            r#"{"num":3,"space":425,"sep":true}"#,
            &mut ctx,
        )
        .expect("the JSON applies");
        let c = ctx.body.cols_tw();
        assert_eq!((c.num, c.space, c.sep, c.width), (3, 425, true, None));
        // An explicit width (the Width field with Equal column width off).
        apply(
            "set-columns",
            r#"{"num":2,"space":425,"width":2400}"#,
            &mut ctx,
        )
        .expect("the width applies");
        let c = ctx.body.cols_tw();
        assert_eq!(
            (c.num, c.space, c.sep, c.width),
            (2, 425, false, Some(2400))
        );
        // Back to one column (the dialog's "1" — Word's plain spelling, no divider).
        apply("set-columns", r#"{"num":1,"space":720}"#, &mut ctx).expect("one column");
        let c = ctx.body.cols_tw();
        assert_eq!((c.num, c.space, c.sep, c.width), (1, 720, false, None));
    }

    /// Out-of-range counts and garbage refuse without touching the section, and no error
    /// text starts with the op name (the host prefixes `"<command> failed — "`).
    #[test]
    fn set_columns_refuses_honestly() {
        let mut ctx = ctx();
        let before = serde_json::to_string(ctx.body).unwrap();
        for value in [
            "0",
            "4",
            "-1",
            "not a number",
            r#"{"num":7}"#,
            r#"{"num":"two"}"#,
        ] {
            let err =
                apply("set-columns", value, &mut ctx).expect_err(&format!("`{value}` must refuse"));
            assert!(!err.starts_with("set-columns"), "{value}: {err}");
        }
        assert_eq!(
            serde_json::to_string(ctx.body).unwrap(),
            before,
            "a refusal touches nothing"
        );
    }

    /// `set-hyphenation` (R-HYPHENATION) writes the typed pair — and the verbatim raw
    /// settings capture carries the same elements, so the saved file says what the model
    /// says. `caps` is OO's checkbox (true = hyphenate caps = NO doNotHyphenateCaps with
    /// `w:val="0"`), `auto` off spells `w:val="0"`.
    #[test]
    fn set_hyphenation_writes_the_settings_pair() {
        let mut ctx = ctx();
        apply("set-hyphenation", r#"{"auto":true,"caps":false}"#, &mut ctx)
            .expect("the dialog's JSON applies");
        let s = ctx.body.settings.as_ref().expect("settings written");
        assert_eq!(s.auto_hyphenation, Some(true));
        assert_eq!(
            s.do_not_hyphenate_caps,
            Some(true),
            "caps OFF = doNotHyphenateCaps"
        );
        let raw = s.raw_xml.as_deref().expect("the raw capture is rewritten");
        assert!(raw.contains("<w:autoHyphenation/>"), "{raw}");
        assert!(raw.contains("<w:doNotHyphenateCaps/>"), "{raw}");

        // Both on: the caps element flips to its `w:val="0"` spelling.
        apply("set-hyphenation", r#"{"auto":true,"caps":true}"#, &mut ctx).expect("caps on");
        let s = ctx.body.settings.as_ref().expect("settings");
        assert_eq!(s.do_not_hyphenate_caps, Some(false));
        assert!(
            s.raw_xml
                .as_deref()
                .unwrap()
                .contains(r#"<w:doNotHyphenateCaps w:val="0"/>"#),
            "{}",
            s.raw_xml.as_deref().unwrap()
        );

        // Off: auto spells `w:val="0"`.
        apply("set-hyphenation", r#"{"auto":false,"caps":true}"#, &mut ctx).expect("auto off");
        let s = ctx.body.settings.as_ref().expect("settings");
        assert_eq!(s.auto_hyphenation, Some(false));
        assert!(
            s.raw_xml
                .as_deref()
                .unwrap()
                .contains(r#"<w:autoHyphenation w:val="0"/>"#),
            "{}",
            s.raw_xml.as_deref().unwrap()
        );
    }

    /// `set-hyphenation` over a PARSED Word settings part rewrites the verbatim capture
    /// in place — the rest of the foreign settings survive, the old pair is replaced.
    #[test]
    fn set_hyphenation_rewrites_the_raw_capture_in_place() {
        let mut ctx = ctx();
        ctx.body.settings = Some(DocxSettings {
            raw_xml: Some(
                r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:zoom w:percent="100"/><w:autoHyphenation w:val="true"/><w:defaultTabStop w:val="708"/></w:settings>"#.to_string(),
            ),
            ..Default::default()
        });
        apply("set-hyphenation", r#"{"auto":true,"caps":false}"#, &mut ctx)
            .expect("applies over the parsed capture");
        let s = ctx.body.settings.as_ref().expect("settings");
        assert_eq!(s.auto_hyphenation, Some(true));
        let raw = s.raw_xml.as_deref().unwrap();
        assert!(raw.contains(r#"<w:zoom w:percent="100"/>"#), "{raw}");
        assert!(raw.contains(r#"<w:defaultTabStop w:val="708"/>"#), "{raw}");
        assert_eq!(raw.matches("autoHyphenation").count(), 1, "{raw}");
        assert!(raw.contains("<w:autoHyphenation/>"), "{raw}");
    }

    /// Garbage refuses honestly and touches nothing, and no error text starts with the op
    /// name (the host prefixes `"<command> failed — "`).
    #[test]
    fn set_hyphenation_refuses_honestly() {
        let mut ctx = ctx();
        let before = serde_json::to_string(ctx.body).unwrap();
        for value in [
            "",
            "on",
            r#"{"auto":true}"#,
            r#"{"auto":"yes","caps":true}"#,
        ] {
            let err = apply("set-hyphenation", value, &mut ctx)
                .expect_err(&format!("`{value}` must refuse"));
            assert!(!err.starts_with("set-hyphenation"), "{value}: {err}");
        }
        assert_eq!(
            serde_json::to_string(ctx.body).unwrap(),
            before,
            "a refusal touches nothing"
        );
    }

    /// End to end (R-HYPHENATION): the op writes the pair, a save/reload keeps it, and
    /// the RELOADED document lays out hyphenated — the setting survives the round trip
    /// and drives the line breaker.
    #[test]
    fn set_hyphenation_survives_a_save_reload_and_drives_the_layout() {
        use wo_ooxml::model::DocxRun;
        use wo_ooxml::serializer::OoxmlSerializer;
        use wo_ooxml::{OoxmlDocument, OoxmlFormat};

        let mut ctx = ctx();
        apply("set-hyphenation", r#"{"auto":true,"caps":false}"#, &mut ctx).expect("applies");
        let mut body = ctx.body.clone();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "go extraordinary home".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let doc = OoxmlDocument {
            format: OoxmlFormat::Unknown,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new()
            .serialize(&doc)
            .expect("the docx serializes");
        let reparsed = OoxmlParser::new().parse(&bytes).expect("re-parses");
        let body = reparsed.docx_body.expect("a docx has a body");
        let s = body.settings.as_ref().expect("the settings survive");
        assert_eq!(
            s.auto_hyphenation,
            Some(true),
            "{}",
            s.raw_xml.as_deref().unwrap_or("")
        );
        assert_eq!(
            s.do_not_hyphenate_caps,
            Some(true),
            "caps OFF rode doNotHyphenateCaps through the round trip"
        );
        // The reloaded document lays out hyphenated (the narrow page of the layout test).
        // The engine carries the app's embedded Liberation faces: where a word may break is
        // decided by the glyph advances, so an engine with no font library at all falls back
        // to a default metric and breaks at a different point on a different machine — which
        // is exactly how this test went red on CI while passing locally.
        let mut engine = crate::layout::LayoutEngine::new();
        // REPLACE the library, not add to it: `new()` scans the host's font directories and
        // `char_advance` resolves a `SansSerif` query against them, so an engine that only
        // `load_font`ed the embedded faces still measures with a system face — which is what
        // moved this break point by one glyph between machines.
        let mut lib = wo_renderer::FontLibrary::empty();
        for font in crate::canvas_bridge::LIBERATION_FONTS_HOST {
            lib.load_font(font);
        }
        engine.set_font_library(lib);
        let pages = engine.layout_document(&body, "A4", "portrait", 280.0);
        let hyphenated: Vec<String> = pages
            .iter()
            .flat_map(|p| p.paragraphs.iter())
            .flat_map(|para| para.lines.iter())
            .map(|l| l.chars.iter().map(|c| c.ch).collect::<String>())
            .filter(|t| t.ends_with('-'))
            .collect();
        assert!(
            !hyphenated.is_empty(),
            "the reloaded document lays out hyphenated: {hyphenated:?}"
        );
        assert!(
            hyphenated.iter().any(|t| t.contains("extraordi-")),
            "the break is the dictionary's di|nary point: {hyphenated:?}"
        );
    }

    /// A name outside `OPS` is nobody's op — refused, never applied.
    #[test]
    fn a_foreign_op_is_refused() {
        let err = apply("set-run-language", "de-DE", &mut ctx()).expect_err("not a lang op");
        assert_eq!(err, "unknown op for the lang family: `set-run-language`");
        assert!(gap("").is_none());
    }

    /// A refusal touches nothing: the body is byte-for-byte the same after every op
    /// (the applied ops — `set-columns`, `set-hyphenation` — are exercised in their own
    /// tests above).
    #[test]
    fn a_refusal_leaves_the_body_alone() {
        let mut ctx = ctx();
        let before = serde_json::to_string(ctx.body).unwrap();
        let stubs = ["set-columns", "set-hyphenation"];
        for op in OPS.iter().filter(|op| !stubs.contains(op)) {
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

    /// `set-hyphenation`: the tripwire FLIPPED (R-HYPHENATION) — the day the parser grew
    /// the typed pair, this test was the tripwire that fired. The new truth: the parsed
    /// settings carry the typed pair (auto on per the tripwire doc's bare element, caps
    /// NOT hyphenated per the absence default), and the raw capture still rides along.
    #[test]
    fn the_model_types_the_hyphenation_pair() {
        let body = tripwire_docx();
        let settings = body.settings.expect("settings parsed");
        assert_eq!(
            settings.auto_hyphenation,
            Some(true),
            "the bare element is on"
        );
        assert_eq!(
            settings.do_not_hyphenate_caps, None,
            "absent = Word's unticked CAPS box (do not hyphenate caps)"
        );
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

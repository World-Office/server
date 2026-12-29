//! Headers — engine ops of the headers family (`crate::ops`).
//!
//! Scope: page furniture that lives in `DocxBody` (`SectionProperties.header/footer/_first/_even`
//! are `HeaderFooter { blocks }`; the body keeps the default pair in `body.header`/`body.footer`,
//! which serialize as `word/header1.xml` / `word/footer1.xml` with the sectPr references) and the
//! section flags `<w:titlePg/>` / `<w:evenAndOddHeaders/>`, which the model carries only inside
//! the verbatim `body.raw_sect_pr`.
//!
//! The engine has no caret-in-header model (the cursor walks body blocks only), so the family's
//! "editing" ops take the region's TEXT as the op value (`value` — what the host's panel typed):
//! `edit-header` / `edit-footer` set that region's content to one paragraph carrying the text
//! (the panel edits the region wholesale), `set-watermark` puts its text into the header as a
//! large light-grey paragraph — a watermark lives in the header. `remove-header` /
//! `remove-footer` clear the region; `different-first-page` / `different-odd-even` take
//! `"true"`/`"false"` and toggle their sectPr flag; `close-header-footer` ends the editing
//! session (no model change — the session is the host's panel).
//!
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! through [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out
//! after you return. Contract: a missing region / missing value is an `Err` whose text does NOT
//! start with the op name; unit tests live in [`headers_tests`] (inline — this family's file).
use super::OpCtx;
use wo_ooxml::model::{DocxBlock, DocxParagraph, DocxRun, HeaderFooter};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "edit-header",
    "edit-footer",
    "close-header-footer",
    "remove-header",
    "remove-footer",
    "different-first-page",
    "different-odd-even",
    "set-watermark",
];

/// The watermark run's colour (silver — Word paints watermark text light grey) and size
/// (72 pt in half-points), so a watermark paragraph is recognisable in the model.
const WATERMARK_COLOR: &str = "C0C0C0";
const WATERMARK_SIZE: u32 = 144;

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "edit-header" => edit_region(Region::Header, value, ctx),
        "edit-footer" => edit_region(Region::Footer, value, ctx),
        // The editing session is the host's panel; the model has nothing to close.
        "close-header-footer" => Ok(()),
        "remove-header" => remove_region(Region::Header, ctx),
        "remove-footer" => remove_region(Region::Footer, ctx),
        "different-first-page" => set_sect_flag("titlePg", value, ctx),
        "different-odd-even" => set_sect_flag("evenAndOddHeaders", value, ctx),
        "set-watermark" => set_watermark(value, ctx),
        _ => Err(format!("unknown op for the headers family: `{op}`")),
    }
}

/// Which furniture a command addresses.
#[derive(Clone, Copy, PartialEq)]
enum Region {
    Header,
    Footer,
}

impl Region {
    fn name(self) -> &'static str {
        match self {
            Region::Header => "header",
            Region::Footer => "footer",
        }
    }

    /// The model slot of the region's default content.
    fn slot_mut(self, body: &mut wo_ooxml::model::DocxBody) -> &mut Option<HeaderFooter> {
        match self {
            Region::Header => &mut body.header,
            Region::Footer => &mut body.footer,
        }
    }
}

/// `edit-header` / `edit-footer`: the region's text becomes exactly `value` — one paragraph,
/// one run. The op value is what the host's header panel typed (the engine has no caret in the
/// region, so the panel edits the region's text wholesale).
fn edit_region(region: Region, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let text = value.trim();
    if text.is_empty() {
        return Err(format!("type the {} text", region.name()));
    }
    let hf = region
        .slot_mut(ctx.body)
        .get_or_insert_with(HeaderFooter::new);
    hf.blocks = vec![DocxBlock::Paragraph(DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            ..Default::default()
        }],
        ..Default::default()
    })];
    Ok(())
}

/// `remove-header` / `remove-footer`: the region's content is cleared (Word clears it even when
/// it is already empty — but there must BE a region: a document without one has nothing to
/// remove, and the op says so).
fn remove_region(region: Region, ctx: &mut OpCtx) -> Result<(), String> {
    let slot = region.slot_mut(ctx.body);
    if slot.is_none() {
        return Err(format!("there is no {} to remove", region.name()));
    }
    *slot = None;
    Ok(())
}

/// `different-first-page` / `different-odd-even`: the section flags `<w:titlePg/>` and
/// `<w:evenAndOddHeaders/>` are typed nowhere (`SectionProperties` carries only the
/// header/footer contents and the column count), so they live in the verbatim
/// `body.raw_sect_pr` the serializer re-emits. `value` is the checkbox's `"true"`/`"false"`.
fn set_sect_flag(flag: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let on = match value.trim() {
        "true" => true,
        "false" => false,
        _ => return Err("the toggle sends `true` or `false`".into()),
    };
    let tag = format!("<w:{flag}/>");
    let mut raw = ctx
        .body
        .raw_sect_pr
        .take()
        .unwrap_or_else(|| "<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr>".into());
    if on {
        if !raw.contains(&tag) {
            raw = raw.replace("</w:sectPr>", &format!("{tag}</w:sectPr>"));
        }
    } else {
        raw = raw.replace(&tag, "");
    }
    ctx.body.raw_sect_pr = Some(raw);
    Ok(())
}

/// `set-watermark`: the watermark's text goes INTO THE HEADER (a watermark is header
/// furniture): a large, light-grey paragraph — created when the document has no header, its
/// watermark paragraph replaced when it already carries one, a fresh paragraph appended next to
/// any other header content.
/// The watermark spec the op accepts: the plain text (the old contract) or a JSON
/// object `{text, font?, size?, color?}` — the fields the Page-decor panel shows for
/// the watermark (`size` in POINTS; the model's `w:sz` is half-points). Everything
/// unnamed keeps Word's watermark look (72 pt light grey, no embedded face).
#[derive(serde::Deserialize, Default)]
struct WatermarkSpec {
    #[serde(default)]
    text: String,
    #[serde(default)]
    font: Option<String>,
    /// Points — the model's half-points are ×2.
    #[serde(default)]
    size: Option<f32>,
    #[serde(default)]
    color: Option<String>,
}

impl WatermarkSpec {
    fn parse(value: &str) -> WatermarkSpec {
        value
            .trim()
            .parse::<serde_json::Value>()
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }
}

fn set_watermark(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    // Plain text (the panel's old contract) or the JSON spec — a non-object parses as
    // an empty spec, so the text falls back to the raw string either way.
    let spec = WatermarkSpec::parse(value);
    let text = if spec.text.is_empty() {
        value.trim().to_string()
    } else {
        spec.text.trim().to_string()
    };
    if text.is_empty() {
        return Err("type the watermark text".into());
    }
    let normalized_color = spec
        .color
        .as_deref()
        .map(|c| c.trim_start_matches('#').to_ascii_uppercase())
        .filter(|c| !c.is_empty());
    let run = || DocxRun {
        text: text.clone(),
        color: Some(
            normalized_color
                .clone()
                .unwrap_or_else(|| WATERMARK_COLOR.into()),
        ),
        font: spec.font.clone().filter(|f| !f.is_empty()),
        font_size: Some(
            spec.size
                .map(|pt| (pt * 2.0).round() as u32)
                .filter(|&hp| hp > 0)
                .unwrap_or(WATERMARK_SIZE),
        ),
        ..Default::default()
    };
    // A previous watermark is recognised by its furniture signature — a LARGE coloured
    // run in the header (watermarks are 36 pt+; headers run 9–12 pt) — so a re-apply
    // with a custom colour/size still replaces it instead of stacking a second one.
    let is_watermark = |r: &DocxRun| r.color.is_some() && r.font_size.is_some_and(|hp| hp >= 72);
    let hf = ctx.body.header.get_or_insert_with(HeaderFooter::new);
    for block in &mut hf.blocks {
        if let DocxBlock::Paragraph(para) = block {
            if para.runs.iter().any(is_watermark) {
                para.runs = vec![run()];
                return Ok(());
            }
        }
    }
    hf.blocks.push(DocxBlock::Paragraph(DocxParagraph {
        runs: vec![run()],
        ..Default::default()
    }));
    Ok(())
}

#[cfg(test)]
mod headers_tests {
    //! Unit tests of the headers family engine ops.

    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::{DocxBody, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A body with one paragraph carrying `text` (the ops never touch the body blocks, but the
    /// engine's dispatcher requires a non-empty body). Every context gets its own handle: the
    /// cursor store is global and the tests run in parallel.
    fn ctx_with(text: &'static str) -> OpCtx<'static> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(HANDLE);
        let handle = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        OpCtx {
            doc_handle: handle,
            body: Box::leak(Box::new(DocxBody {
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: text.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })],
                ..Default::default()
            })),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    /// Where the per-context handles start (above every real document handle).
    const HANDLE: u32 = 0x4EAD_0001;

    /// The texts of a region's first paragraph's runs.
    fn first_text(hf: &HeaderFooter) -> String {
        let DocxBlock::Paragraph(p) = &hf.blocks[0] else {
            panic!("first block is a paragraph");
        };
        p.runs.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn edit_header_writes_the_text_into_the_header() {
        let mut ctx = ctx_with("body");
        apply("edit-header", "  Confidential draft  ", &mut ctx).expect("edit");
        let hf = ctx.body.header.as_ref().expect("the header is created");
        assert_eq!(hf.blocks.len(), 1);
        assert_eq!(first_text(hf), "Confidential draft");
        assert!(hf.style_id.is_none());
        assert!(ctx.body.footer.is_none(), "the footer is untouched");
        assert_eq!(ctx.body.blocks.len(), 1, "the body is untouched");
    }

    #[test]
    fn edit_footer_writes_the_footer() {
        let mut ctx = ctx_with("body");
        apply("edit-footer", "Page footer", &mut ctx).expect("edit");
        let hf = ctx.body.footer.as_ref().expect("the footer is created");
        assert_eq!(first_text(hf), "Page footer");
        assert!(ctx.body.header.is_none());
    }

    #[test]
    fn a_blank_region_text_is_refused() {
        let mut ctx = ctx_with("body");
        let e = apply("edit-header", "   ", &mut ctx).expect_err("refused");
        assert_eq!(e, "type the header text");
        let e = apply("edit-footer", "", &mut ctx).expect_err("refused");
        assert_eq!(e, "type the footer text");
        assert!(ctx.body.header.is_none() && ctx.body.footer.is_none());
    }

    #[test]
    fn a_second_edit_replaces_the_text() {
        let mut ctx = ctx_with("body");
        apply("edit-header", "one", &mut ctx).expect("first");
        apply("edit-header", "two", &mut ctx).expect("second");
        let hf = ctx.body.header.as_ref().unwrap();
        assert_eq!(hf.blocks.len(), 1, "the panel edits the text wholesale");
        assert_eq!(first_text(hf), "two");
    }

    #[test]
    fn close_header_footer_changes_nothing_and_says_ok() {
        let mut ctx = ctx_with("body");
        apply("edit-header", "kept", &mut ctx).expect("edit");
        apply("close-header-footer", "", &mut ctx).expect("close is a no-op");
        assert_eq!(first_text(ctx.body.header.as_ref().unwrap()), "kept");
    }

    #[test]
    fn remove_header_clears_the_region() {
        let mut ctx = ctx_with("body");
        apply("edit-header", "gone", &mut ctx).expect("edit");
        apply("remove-header", "", &mut ctx).expect("remove");
        assert!(ctx.body.header.is_none(), "the header is gone");
    }

    #[test]
    fn removing_a_missing_region_is_refused() {
        let mut ctx = ctx_with("body");
        let e = apply("remove-header", "", &mut ctx).expect_err("refused");
        assert_eq!(e, "there is no header to remove");
        let e = apply("remove-footer", "", &mut ctx).expect_err("refused");
        assert_eq!(e, "there is no footer to remove");
    }

    #[test]
    fn the_section_flags_toggle_in_the_verbatim_sectpr() {
        let mut ctx = ctx_with("body");
        ctx.body.raw_sect_pr =
            Some("<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr>".into());
        apply("different-first-page", "true", &mut ctx).expect("on");
        let raw = ctx.body.raw_sect_pr.as_deref().unwrap();
        assert!(raw.contains("<w:titlePg/>"), "{raw}");
        assert!(!raw.contains("evenAndOddHeaders"), "{raw}");
        assert!(
            raw.contains("pgSz"),
            "the verbatim geometry survives: {raw}"
        );
        apply("different-odd-even", "true", &mut ctx).expect("on");
        let raw = ctx.body.raw_sect_pr.as_deref().unwrap();
        assert!(
            raw.contains("<w:titlePg/>") && raw.contains("<w:evenAndOddHeaders/>"),
            "{raw}"
        );
        apply("different-first-page", "false", &mut ctx).expect("off");
        apply("different-odd-even", "false", &mut ctx).expect("off");
        let raw = ctx.body.raw_sect_pr.as_deref().unwrap();
        assert!(
            !raw.contains("titlePg") && !raw.contains("evenAndOddHeaders"),
            "{raw}"
        );
        // Toggling on twice stays one flag.
        apply("different-first-page", "true", &mut ctx).expect("on");
        apply("different-first-page", "true", &mut ctx).expect("on again");
        assert_eq!(
            ctx.body
                .raw_sect_pr
                .as_deref()
                .unwrap()
                .matches("titlePg")
                .count(),
            1,
            "one flag"
        );
    }

    #[test]
    fn a_document_without_a_sectpr_gains_one() {
        let mut ctx = ctx_with("body");
        assert!(ctx.body.raw_sect_pr.is_none());
        apply("different-odd-even", "true", &mut ctx).expect("on");
        let raw = ctx.body.raw_sect_pr.as_deref().expect("a sectPr is made");
        assert!(
            raw.starts_with("<w:sectPr>") && raw.contains("<w:evenAndOddHeaders/>"),
            "{raw}"
        );
    }

    #[test]
    fn a_non_boolean_toggle_is_refused() {
        let mut ctx = ctx_with("body");
        let e = apply("different-first-page", "yes", &mut ctx).expect_err("refused");
        assert_eq!(e, "the toggle sends `true` or `false`");
        assert!(ctx.body.raw_sect_pr.is_none(), "no sectPr was made");
    }

    #[test]
    fn the_watermark_lives_in_the_header() {
        let mut ctx = ctx_with("body");
        apply("set-watermark", "  DRAFT  ", &mut ctx).expect("watermark");
        let hf = ctx.body.header.as_ref().expect("the header carries it");
        assert_eq!(first_text(hf), "DRAFT");
        let DocxBlock::Paragraph(p) = &hf.blocks[0] else {
            panic!("a watermark paragraph");
        };
        let run = &p.runs[0];
        assert_eq!(run.color.as_deref(), Some("C0C0C0"), "watermark grey");
        assert_eq!(run.font_size, Some(144), "72 pt in half-points");
    }

    #[test]
    fn a_second_watermark_replaces_the_first_and_keeps_the_rest() {
        let mut ctx = ctx_with("body");
        apply("set-watermark", "DRAFT", &mut ctx).expect("first");
        apply("edit-header", "Confidential", &mut ctx).expect("a text header");
        apply("set-watermark", "FINAL", &mut ctx).expect("second");
        let hf = ctx.body.header.as_ref().unwrap();
        // The text paragraph first (edit-header replaced the blocks), then the new watermark.
        assert_eq!(hf.blocks.len(), 2, "{:?}", hf.blocks);
        assert_eq!(first_text(hf), "Confidential");
        let DocxBlock::Paragraph(p) = &hf.blocks[1] else {
            panic!("the watermark paragraph");
        };
        assert_eq!(p.runs[0].text, "FINAL");
        assert_eq!(p.runs.len(), 1, "one watermark run");
    }

    #[test]
    fn a_blank_watermark_is_refused() {
        let mut ctx = ctx_with("body");
        let e = apply("set-watermark", "  ", &mut ctx).expect_err("refused");
        assert_eq!(e, "type the watermark text");
        assert!(ctx.body.header.is_none());
    }

    #[test]
    fn unknown_ops_are_refused_and_errors_never_start_with_the_op_name() {
        let mut ctx = ctx_with("body");
        let e = apply("no-such-op", "", &mut ctx).expect_err("refused");
        assert!(e.contains("headers family"), "{e}");
        for op in OPS {
            let mut ctx = ctx_with("body");
            // The refusal paths above; `close-header-footer` legitimately succeeds.
            if *op == "close-header-footer" {
                continue;
            }
            let e = apply(op, "", &mut ctx).expect_err("blank value is refused");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(!e.contains(" ok "), "{op}: {e}");
        }
    }

    #[test]
    fn the_header_and_the_watermark_serialize_as_ooxml() {
        let mut ctx = ctx_with("body");
        apply("edit-header", "Confidential", &mut ctx).expect("header");
        apply("edit-footer", "page footer", &mut ctx).expect("footer");
        let parts = serialized(ctx.body);
        let hdr = &parts["word/header1.xml"];
        assert!(
            hdr.contains("<w:t xml:space=\"preserve\">Confidential</w:t>"),
            "{hdr}"
        );
        let ftr = &parts["word/footer1.xml"];
        assert!(ftr.contains("page footer"), "{ftr}");
        let doc = &parts["word/document.xml"];
        assert!(
            doc.contains("<w:headerReference w:type=\"default\" r:id=\"rIdHdr\"/>"),
            "{doc}"
        );
        assert!(
            doc.contains("<w:footerReference w:type=\"default\" r:id=\"rIdFtr\"/>"),
            "{doc}"
        );
        assert!(
            parts["[Content_Types].xml"].contains("PartName=\"/word/header1.xml\""),
            "the header content type"
        );

        // The section flags ride the verbatim sectPr through serialization.
        let mut ctx = ctx_with("body");
        ctx.body.raw_sect_pr =
            Some("<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr>".into());
        apply("different-first-page", "true", &mut ctx).expect("on");
        let doc = serialized(ctx.body)["word/document.xml"].clone();
        assert!(doc.contains("<w:titlePg/>"), "{doc}");
    }

    /// The docx bytes of `body`, unzipped by part name.
    fn serialized(body: &DocxBody) -> std::collections::BTreeMap<String, String> {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut out = std::collections::BTreeMap::new();
        for i in 0..zip.len() {
            use std::io::Read;
            let mut file = zip.by_index(i).expect("entry");
            let mut s = String::new();
            file.read_to_string(&mut s).expect("utf-8");
            out.insert(file.name().unwrap().into_owned(), s);
        }
        out
    }
}

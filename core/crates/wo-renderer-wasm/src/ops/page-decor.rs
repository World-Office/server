//! Page Decor — engine ops of the page_decor family (`crate::ops`): `insert-content-control`,
//! the theme ops `set-document-colors` / `open-theme` (the ribbon's Colors / Theme picks,
//! landing on the document theme model in `crate::theme`), plus the honest stub
//! `set-page-color`.
//!
//! A content control is what OOXML makes of it: a block-level `w:sdt` wrapping the caret's
//! block — or the whole span of blocks a selection covers — recorded as a
//! `DocxSdtWrap` `{start, end, verbatim sdtPr}` in `DocxBody::sdt_wraps` (P2-06). The parser
//! reads exactly this shape back and the serializer re-wraps `blocks[start..=end]`, so the
//! wrap survives a round trip byte-for-byte. Word's own metadata rides the verbatim `sdtPr`:
//! a fresh `w:id` and, when the host carries one, the `w:alias` (the ribbon dropdown item's
//! label). An INLINE sdt over run ranges (`SdtMarker` on runs) is a different wrap model —
//! a control around a table (or inside a cell) is refused honestly until that exists.
//!
//! The theme ops edit `crate::theme` — a per-document color scheme the body model has no
//! field for (the theme is an unmanaged part): `set-document-colors` picks scheme colors
//! (the scheme is renamed `Custom`, like Word's), `open-theme` applies a gallery scheme.
//! The layout, the model dump and a save all honor what they set; `crate::theme`'s own tests
//! hold the model's contract, this file's hold the ops'.
//!
//! `set-page-color` has nothing to land in yet: a page background is `<w:background>` in
//! document.xml and the model has no field for it, so it answers the honest gap (the host's
//! swatch picker reports it). It stays registered here so the family's engine surface stays
//! complete and the reason lives with the op.
//!
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! (`flat_paragraphs`, …) through `OpCtx`; `lib.rs` stores the body, clears a consumed
//! selection and re-lays out after you return. Contract: an honest `Err` text does NOT start
//! with the op name; unit tests live in `page_decor_tests` (inline — this family's file).
use super::OpCtx;
use crate::{flat_paragraphs, theme, BlockPath};
use wo_ooxml::model::{DocxBody, DocxSdtWrap};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "set-page-color",
    "set-document-colors",
    "open-theme",
    "insert-content-control",
];

/// Ops the family does not implement (the model has no place for what they edit — see the
/// module docs). The `stubs_answer_honestly` test in `ops::tests` asserts they refuse.
pub const STUBS: &[&str] = &["set-page-color"];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-content-control" => insert_content_control(value.trim(), ctx),
        "set-page-color" => Err(
            "the engine has no page background — a page color is <w:background> in document.xml, which the model does not keep yet".into(),
        ),
        "set-document-colors" => theme::set_document_colors(ctx.doc_handle, value.trim()),
        "open-theme" => theme::open_theme(ctx.doc_handle, value.trim()),
        _ => Err(format!("unknown op for the page_decor family: `{op}`")),
    }
}

// ── content controls ────────────────────────────────────────────────────────────────────

/// A block-level content control around the caret's block — or, when a selection is live,
/// around every block the selection touches (`start..=end`, like Word wrapping the selected
/// content). The value is the control's alias (empty = none: a bare `w:id` marks it).
fn insert_content_control(alias: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let flat = flat_paragraphs(ctx.body);
    let caret = body_block(&flat, ctx.cursor.para)?;
    let range = match ctx.ranged {
        Some(anchor) => {
            let first = body_block(&flat, anchor.para.min(ctx.cursor.para))?;
            let last = body_block(&flat, anchor.para.max(ctx.cursor.para))?;
            first..=last
        }
        None => caret..=caret,
    };
    let id = next_sdt_id(ctx.body);
    ctx.body.sdt_wraps.push(DocxSdtWrap {
        start: *range.start(),
        end: *range.end(),
        pr: sdt_pr(id, alias),
    });
    Ok(())
}

/// The body-block index of flat paragraph `para` — a block-level wrap can only name body
/// blocks, so a paragraph inside a table cell is refused (an inline sdt would be needed).
fn body_block(flat: &[BlockPath], para: usize) -> Result<usize, String> {
    match flat.get(para) {
        Some(BlockPath::BodyBlock(b)) => Ok(*b),
        Some(BlockPath::TableCell { .. }) => Err(
            "a content control inside a table cell needs an inline sdt — the engine wraps body blocks only".into(),
        ),
        None => Err("there is no paragraph at the caret".into()),
    }
}

/// One past the highest `w:id` any wrap's sdtPr carries — 1 for a fresh document.
fn next_sdt_id(body: &DocxBody) -> u32 {
    let mut max = 0u32;
    for wrap in &body.sdt_wraps {
        let mut rest = wrap.pr.as_str();
        while let Some(i) = rest.find("<w:id ") {
            rest = &rest[i + "<w:id ".len()..];
            if let Some(id) = rest
                .split("w:val=\"")
                .nth(1)
                .and_then(|v| v.split('"').next())
                .and_then(|s| s.parse::<u32>().ok())
            {
                max = max.max(id);
            }
        }
    }
    max + 1
}

/// Word's shape for a fresh control's metadata: the verbatim `<w:sdtPr>` the serializer
/// re-emits between `<w:sdt>` and `<w:sdtContent>` — the `w:id` and, when named, the alias.
fn sdt_pr(id: u32, alias: &str) -> String {
    let mut pr = format!("<w:sdtPr><w:id w:val=\"{id}\"/>");
    if !alias.is_empty() {
        pr.push_str("<w:alias w:val=\"");
        pr.push_str(&escape_xml(alias));
        pr.push_str("\"/>");
    }
    pr.push_str("</w:sdtPr>");
    pr
}

/// The five characters an XML attribute cannot carry raw.
fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod page_decor_tests {
    //! Unit tests of the page_decor family engine ops.

    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::{DocxBlock, DocxParagraph, DocxRun, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::parser::OoxmlParser;
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A body with `n` plain paragraphs, the caret at flat paragraph `para`, selection anchor
    /// `ranged`. Every context gets its own handle: the cursor store is global and the tests
    /// run in parallel.
    fn ctx_with(n: usize, para: usize, ranged: Option<usize>) -> OpCtx<'static> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(HANDLE);
        let handle = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        OpCtx {
            doc_handle: handle,
            body: Box::leak(Box::new(DocxBody {
                blocks: (0..n)
                    .map(|i| {
                        DocxBlock::Paragraph(DocxParagraph {
                            runs: vec![DocxRun {
                                text: format!("para {i}"),
                                ..Default::default()
                            }],
                            ..Default::default()
                        })
                    })
                    .collect(),
                ..Default::default()
            })),
            cursor: CursorPos {
                para,
                ..Default::default()
            },
            ranged: ranged.map(|p| CursorPos {
                para: p,
                ..Default::default()
            }),
        }
    }

    /// Where the per-context handles start (above every real document handle).
    const HANDLE: u32 = 0x9DE_0001;

    /// The wraps as `(start, end)` pairs.
    fn wraps(body: &DocxBody) -> Vec<(usize, usize)> {
        body.sdt_wraps.iter().map(|w| (w.start, w.end)).collect()
    }

    #[test]
    fn a_bare_caret_wraps_its_own_block() {
        let mut ctx = ctx_with(3, 1, None);
        apply("insert-content-control", "", &mut ctx).expect("wrap");
        assert_eq!(wraps(ctx.body), vec![(1, 1)]);
        // Word's metadata: the id counts from 1; no alias when the host sent none.
        assert_eq!(
            ctx.body.sdt_wraps[0].pr,
            "<w:sdtPr><w:id w:val=\"1\"/></w:sdtPr>"
        );
    }

    #[test]
    fn a_selection_wraps_every_block_it_touches() {
        let mut ctx = ctx_with(4, 2, Some(1));
        apply("insert-content-control", "", &mut ctx).expect("wrap");
        assert_eq!(wraps(ctx.body), vec![(1, 2)]);
        // The anchor order does not matter (first..=last, whichever way the drag went).
        let mut ctx = ctx_with(4, 1, Some(2));
        apply("insert-content-control", "", &mut ctx).expect("wrap");
        assert_eq!(wraps(ctx.body), vec![(1, 2)]);
    }

    #[test]
    fn the_alias_rides_the_verbatim_sdtpr_and_xml_escapes() {
        let mut ctx = ctx_with(1, 0, None);
        apply("insert-content-control", "Signature & date", &mut ctx).expect("wrap");
        assert_eq!(
            ctx.body.sdt_wraps[0].pr,
            "<w:sdtPr><w:id w:val=\"1\"/><w:alias w:val=\"Signature &amp; date\"/></w:sdtPr>"
        );
    }

    #[test]
    fn ids_never_collide() {
        let mut ctx = ctx_with(3, 0, None);
        apply("insert-content-control", "", &mut ctx).expect("first");
        apply("insert-content-control", "", &mut ctx).expect("second");
        assert!(ctx.body.sdt_wraps[0].pr.contains("w:val=\"1\""));
        assert!(ctx.body.sdt_wraps[1].pr.contains("w:val=\"2\""));
    }

    #[test]
    fn a_table_selection_is_refused_and_nothing_is_wrapped() {
        // Flat paragraph 1 is the table's first cell paragraph (a one-cell table between two
        // paragraphs); the anchor reaches into it, so the wrap is refused.
        let mut ctx = ctx_with(2, 0, Some(1));
        ctx.body.blocks.insert(
            1,
            DocxBlock::Table(wo_ooxml::model::DocxTable {
                rows: vec![wo_ooxml::model::DocxTableRow {
                    cells: vec![wo_ooxml::model::DocxTableCell {
                        paragraphs: vec![DocxParagraph::default()],
                        ..Default::default()
                    }],
                    height: None,
                    is_header: false,
                }],
                ..Default::default()
            }),
        );
        let err = apply("insert-content-control", "", &mut ctx).expect_err("refused");
        assert!(!err.starts_with("insert-content-control"), "{err}");
        assert!(ctx.body.sdt_wraps.is_empty());
    }

    #[test]
    fn past_the_end_is_refused() {
        let mut ctx = ctx_with(1, 5, None);
        let err = apply("insert-content-control", "", &mut ctx).expect_err("refused");
        assert_eq!(err, "there is no paragraph at the caret");
    }

    /// The model promise: the wrap survives a serialize → parse round trip byte-for-byte
    /// (the serializer re-wraps `blocks[start..=end]`, the parser re-records it).
    #[test]
    fn a_wrap_round_trips_through_the_part() {
        let mut ctx = ctx_with(2, 1, None);
        apply("insert-content-control", "Round trip", &mut ctx).expect("wrap");
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: String::new(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(ctx.body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let reparsed = OoxmlParser::new().parse(&bytes).expect("parse");
        let body = reparsed.docx_body.expect("body");
        assert_eq!(body.sdt_wraps, ctx.body.sdt_wraps);
        assert_eq!(wraps(&body), vec![(1, 1)]);
        assert_eq!(body.blocks.len(), 2, "the wrapper adds no block of its own");
    }

    /// The stub refuses, honestly: no page background yet — and never an op-name-first text
    /// (the host prefixes `<command> failed — `). The theme ops are real now; their contract
    /// is the two tests below.
    #[test]
    fn the_model_gaps_refuse_honestly() {
        let mut ctx = ctx_with(1, 0, None);
        for op in STUBS {
            let err = apply(op, "4472C4", &mut ctx).expect_err("a stub never succeeds");
            assert!(!err.starts_with(op), "{op}: {err}");
            assert!(!err.contains(" ok "), "{op}: {err}");
        }
        let err = apply("unknown-op", "", &mut ctx).expect_err("unknown op");
        assert!(!err.starts_with("unknown-op"), "{err}");
    }

    /// The theme ops land: a gallery scheme applies (`open-theme`), a picked color lands on
    /// it (`set-document-colors`, renamed `Custom` like Word's) — the document theme carries
    /// exactly what the ops set.
    #[test]
    fn the_theme_ops_land_on_the_document_theme() {
        let mut ctx = ctx_with(1, 0, None);
        apply("open-theme", "Forest", &mut ctx).expect("theme");
        let t = theme::theme_json(ctx.doc_handle);
        assert_eq!(t["name"], "Forest");
        assert_eq!(t["colors"]["accent1"], "#3D6B35");
        apply("set-document-colors", "accent1=#112233", &mut ctx).expect("color");
        let t = theme::theme_json(ctx.doc_handle);
        assert_eq!(
            t["name"], "Custom",
            "a picked scheme is Custom, like Word's"
        );
        assert_eq!(t["colors"]["accent1"], "#112233");
        assert_eq!(
            t["colors"]["dk1"], "#142013",
            "the applied scheme's other slots stay"
        );
        theme::release(ctx.doc_handle);
    }

    /// Bad values refuse honestly — never op-name-first, and nothing is set.
    #[test]
    fn the_theme_ops_refuse_bad_values_honestly() {
        let mut ctx = ctx_with(1, 0, None);
        let err = apply("open-theme", "Nope", &mut ctx).expect_err("unknown theme");
        assert!(!err.starts_with("open-theme"), "{err}");
        let err = apply("set-document-colors", "accent9=#112233", &mut ctx).expect_err("slot");
        assert!(!err.starts_with("set-document-colors"), "{err}");
        let err = apply("set-document-colors", "accent1=zzz", &mut ctx).expect_err("color");
        assert!(!err.starts_with("set-document-colors"), "{err}");
        assert!(
            theme::theme_json(ctx.doc_handle).is_null(),
            "nothing was set"
        );
        theme::release(ctx.doc_handle);
    }
}

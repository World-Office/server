//! Two-pass page numbers + row links for the TOC / table-of-figures fields (DD-TOC).
//!
//! Word recalculates a TOC's page numbers by repaginating; this engine does the same two
//! passes. Pass 1 ([`block_pages`]) lays the CURRENT body out through the SAME page box
//! the live view gets ([`crate::layout_pages_with_geometry`]: the per-handle geometry
//! record when one was applied, else the legacy `A4 / portrait / 72 pt` tuple the host
//! boots with) and reads each body paragraph's page from the laid-out pages
//! (`LaidOutParagraph::path` → the page slice it landed in). Nothing re-invents
//! pagination — the layout is the only page-break oracle. Pass 2 is the toc family's op
//! (`ops/toc.rs`): it rebuilds the field's cached result and result runs from the
//! headings and those pages, after which the host's own layout pass reflows the document
//! with the numbers in.
//!
//! ROW LINKS (` TOC \h `): every entry run carries `hyperlink_anchor` pointing at the
//! heading's bookmark. The bookmarks are minted here ([`ensure_heading_bookmarks`],
//! Word's hidden `_Toc…` names) so the model needs nothing else — the Link machinery
//! (runs, serializer `w:hyperlink w:anchor`, catalogue) already exists.
//!
//! ROW SHAPE (what the layout right-aligns): the engine's builder separates the entry
//! text from the page number with a literal tab (`\t`) when the row is right-aligned
//! (the dialog's default), two spaces when the numbers sit inline. `layout.rs` reads the
//! tab of a paragraph carrying a TOC field as "the rest of this line is the right-aligned
//! number cell" and draws the dot leader between text and number at paint time. The row
//! text is the model truth — no hidden flag, the cached result spells what renders.
//!
//! `pub` to the crate only: `toc_page_numbers` is the one wasm export (the probe's
//! `[{text, level, page}]` oracle); everything else the toc ops call directly.
use crate::layout::{BlockPath, LaidOutPage};
use crate::{layout_engine_with_fonts, layout_pages_with_geometry, paragraph_at_mut};
use std::collections::BTreeMap;
use wo_ooxml::model::{BookmarkMarker, DocxBlock, DocxBody, DocxBookmark, DocxRun, FieldKind};

/// How the builder renders a row's page-number part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowOpts {
    /// Rows carry the entry's page number.
    pub pages: bool,
    /// The number is right-aligned (tab-separated cell; the layout draws the leader).
    pub right_align: bool,
    /// Entry runs are internal hyperlinks (` TOC \h `) to the entry's bookmark.
    pub links: bool,
    /// The right-aligned cell carries the dot-leader band (the dialog's Leader "dots" —
    /// the layout draws it at paint time). `false` = Leader "none": the cell still
    /// right-aligns, no dots are painted.
    pub leader: bool,
}

impl Default for RowOpts {
    fn default() -> Self {
        Self {
            pages: false,
            right_align: false,
            links: false,
            // The default look is Word's: the right tab draws dots.
            leader: true,
        }
    }
}

/// One TOC / figure entry the builder renders: the level (indent), the text, the page it
/// starts on (`None` = no number) and the bookmark anchor (`None` = a plain row).
pub(crate) struct RowEntry {
    pub level: u32,
    pub text: String,
    pub page: Option<u32>,
    pub anchor: Option<String>,
}

// ── pass 1: the measurement ─────────────────────────────────────────────────────────────

/// Body paragraph block index → 1-based page number, from the layout of the body AS IT IS
/// (the page the paragraph's first laid-out line lands on). Table-cell paragraphs never
/// map (a TOC entry's heading is a body paragraph).
pub(crate) fn block_pages(body: &DocxBody, doc_handle: u32) -> BTreeMap<usize, u32> {
    let mut engine = layout_engine_with_fonts();
    let pages: Vec<LaidOutPage> =
        layout_pages_with_geometry(&mut engine, body, doc_handle, "A4", "portrait", 72.0);
    let mut map = BTreeMap::new();
    for (pi, page) in pages.iter().enumerate() {
        for p in &page.paragraphs {
            if let BlockPath::BodyBlock(bi) = p.path {
                map.entry(bi).or_insert_with(|| (pi + 1) as u32);
            }
        }
    }
    map
}

/// The document's headings (outline level 1..=9, the way the Heading buttons set it),
/// in block order, skipping the paragraphs that carry a TOC themselves — with each one's
/// 1-based page from [`block_pages`]. A heading the layout dropped (overflow past the
/// last page) has no page and carries no number.
pub(crate) fn headings_with_pages(
    body: &DocxBody,
    doc_handle: u32,
) -> Vec<(usize, u32, String, u32)> {
    let pages = block_pages(body, doc_handle);
    body.blocks
        .iter()
        .enumerate()
        .filter_map(|(bi, b)| {
            let DocxBlock::Paragraph(p) = b else {
                return None;
            };
            if p.fields.iter().any(|f| f.kind == FieldKind::Toc) {
                return None;
            }
            let level = *p.properties.outline_level.as_ref()?;
            if !(1..=9).contains(&level) {
                return None;
            }
            let page = *pages.get(&bi)?;
            let text = p
                .runs
                .iter()
                .flat_map(|r| r.text.chars())
                .collect::<String>()
                .trim()
                .to_string();
            Some((bi, level, text, page))
        })
        .collect()
}

// ── the heading bookmarks (the ` TOC \h ` link targets) ────────────────────────────────

/// The hidden bookmark name the TOC links use for body block `bi` (Word mints `_Toc…`
/// marks per heading; ours are derived from the block index, so a re-mint is stable and
/// an existing one is reused, never duplicated).
fn toc_anchor_name(bi: usize) -> String {
    format!("_Toc{}", 1_000_000 + bi)
}

/// Is this catalogue bookmark one of the TOC's hidden heading marks?
fn is_toc_anchor(name: &str) -> bool {
    name.starts_with("_Toc")
}

/// Ensure every block in `blocks` carries its `_Toc…` bookmark (Start marker at the
/// paragraph's first run, End marker after the last), reusing the ones that exist, and
/// prune the catalogue's stale `_Toc…` entries (their heading paragraphs are gone — the
/// marker runs went with them). Returns one anchor name per block, in order.
pub(crate) fn ensure_heading_bookmarks(body: &mut DocxBody, blocks: &[usize]) -> Vec<String> {
    // Prune first: catalogue entries whose marker runs no longer exist anywhere.
    let live: std::collections::HashSet<String> = body
        .blocks
        .iter()
        .filter_map(|b| {
            let DocxBlock::Paragraph(p) = b else {
                return None;
            };
            let mut ids = Vec::new();
            for r in &p.runs {
                if let Some(BookmarkMarker::Start(bm)) = &r.bookmark {
                    ids.push(bm.id.clone());
                }
            }
            Some(ids)
        })
        .flatten()
        .collect();
    body.bookmarks
        .retain(|bm| !(is_toc_anchor(bm.name.as_deref().unwrap_or("")) && !live.contains(&bm.id)));

    let mut names = Vec::with_capacity(blocks.len());
    for bi in blocks {
        let name = toc_anchor_name(*bi);
        let exists = body
            .bookmarks
            .iter()
            .any(|b| b.name.as_deref() == Some(name.as_str()));
        if !exists {
            // A fresh id: max numeric id + 1, the way `insert_bookmark` mints them.
            let id = (body
                .bookmarks
                .iter()
                .filter_map(|b| b.id.parse::<u32>().ok())
                .max()
                .unwrap_or(0)
                + 1)
            .to_string();
            if let Some(para) = paragraph_at_mut(body, BlockPath::BodyBlock(*bi)) {
                para.runs.insert(
                    0,
                    DocxRun {
                        bookmark: Some(BookmarkMarker::Start(DocxBookmark {
                            id: id.clone(),
                            name: Some(name.clone()),
                        })),
                        ..Default::default()
                    },
                );
                para.runs.push(DocxRun {
                    bookmark: Some(BookmarkMarker::End(id.clone())),
                    ..Default::default()
                });
                body.bookmarks.push(DocxBookmark {
                    id,
                    name: Some(name.clone()),
                });
            }
        }
        names.push(name);
    }
    names
}

// ── pass 2: the rows ────────────────────────────────────────────────────────────────────

/// The rows for `entries`: one line per entry, sub-levels indented two spaces per level
/// below `base`, page numbers per [`RowOpts`] (tab cell for right-aligned, two spaces
/// inline), entry runs hyperlinked when `links` and the entry carries an anchor. Returns
/// `(cached result text, result runs)` — the exact same content in both shapes, so the
/// model, the serializer and the renderer never disagree.
pub(crate) fn build_rows(entries: &[RowEntry], base: u32, opts: RowOpts) -> (String, Vec<DocxRun>) {
    let mut text = String::new();
    let mut runs: Vec<DocxRun> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let last = i + 1 == entries.len();
        let nl = if last { "" } else { "\n" };
        let indent = "  ".repeat(e.level.saturating_sub(base) as usize);
        let head = format!("{indent}{}", e.text);
        let number = match (opts.pages, e.page) {
            (true, Some(p)) => p.to_string(),
            _ => String::new(),
        };
        let sep = match (opts.pages, opts.right_align) {
            (true, true) => "\t",
            (true, false) if !number.is_empty() => "  ",
            _ => "",
        };
        if opts.links {
            if let Some(anchor) = &e.anchor {
                runs.push(DocxRun {
                    text: format!("{head}{sep}"),
                    hyperlink_anchor: Some(anchor.clone()),
                    ..Default::default()
                });
                if number.is_empty() {
                    runs.last_mut().unwrap().text.push_str(nl);
                } else {
                    runs.push(DocxRun {
                        text: format!("{number}{nl}"),
                        ..Default::default()
                    });
                }
            } else {
                runs.push(DocxRun {
                    text: format!("{head}{sep}{number}{nl}"),
                    ..Default::default()
                });
            }
        } else {
            runs.push(DocxRun {
                text: format!("{head}{sep}{number}{nl}"),
                ..Default::default()
            });
        }
        text.push_str(&format!("{head}{sep}{number}{nl}"));
    }
    (text, runs)
}

/// The row options the CURRENT cached result spells (the bare `update-toc`'s flags — a
/// field that never had page numbers keeps none, one the dialog built with a right-aligned
/// tab cell keeps it). `links` is not detectable from text — the caller reads ` \h ` from
/// the instruction, the one real Word switch the field carries.
pub(crate) fn flags_from_result(result: &str) -> RowOpts {
    let mut opts = RowOpts::default();
    for line in result.lines() {
        if line.contains('\t') {
            // The right-aligned cell: entry text, tab, the number.
            opts.pages = true;
            opts.right_align = true;
        } else if let Some((_, tail)) = line.rsplit_once("  ") {
            // The inline mode we write: entry text, two spaces, the number.
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                opts.pages = true;
            }
        }
    }
    opts
}

// ── the wasm export (the probe's page-number oracle) ───────────────────────────────────

/// The document's TOC entries with their two-pass page numbers:
/// `[{"text":…, "level":…, "page":…}, …]` in document order — what the TOC builder's
/// pass 1 measures for the headings.
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn toc_page_numbers(doc_handle: u32) -> Result<String, String> {
    let body = crate::extract_body(doc_handle)?;
    let list: Vec<serde_json::Value> = headings_with_pages(&body, doc_handle)
        .into_iter()
        .map(|(_, level, text, page)| serde_json::json!({ "text": text, "level": level, "page": page }))
        .collect();
    Ok(serde_json::Value::Array(list).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{set_cursor, DOC_MODEL_STORE, NEXT_DOC_HANDLE};
    use std::collections::HashMap;
    use std::sync::{atomic::Ordering, Mutex};
    use wo_ooxml::model::{DocxParagraph, DocxParagraphProperties, OoxmlDocument, OoxmlFormat};

    fn para(text: &str, level: Option<u32>) -> DocxParagraph {
        DocxParagraph {
            runs: vec![DocxRun {
                text: text.to_string(),
                ..Default::default()
            }],
            properties: DocxParagraphProperties {
                outline_level: level,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Seed `body` into the model store under a fresh handle (the export reads DOC_STORE).
    fn seed_model(body: DocxBody) -> u32 {
        let handle = NEXT_DOC_HANDLE.fetch_add(1, Ordering::Relaxed);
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
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(handle, doc);
        set_cursor(handle, crate::CursorPos::default());
        handle
    }

    /// A body whose headings land on pages 1, 2, 3: each heading followed by enough
    /// one-line filler paragraphs to overflow the page (A4 at 72 pt margins fits ~46
    /// 12 pt lines; 55 filler paragraphs move every following block one page down).
    fn three_page_body() -> DocxBody {
        let filler = |n: usize| {
            (0..n)
                .map(|i| DocxBlock::Paragraph(para(&format!("filler line {}", i + 1), None)))
                .collect::<Vec<_>>()
        };
        let mut blocks: Vec<DocxBlock> = vec![DocxBlock::Paragraph(para("Alpha", Some(1)))];
        blocks.extend(filler(50));
        blocks.push(DocxBlock::Paragraph(para("Beta", Some(2))));
        blocks.extend(filler(50));
        blocks.push(DocxBlock::Paragraph(para("Gamma", Some(1))));
        DocxBody {
            blocks,
            ..Default::default()
        }
    }

    #[test]
    fn the_measurement_reads_the_pages_the_layout_made() {
        let body = three_page_body();
        let pages = block_pages(&body, u32::MAX);
        // u32::MAX never has a geometry record: the legacy tuple decides. Alpha is the
        // first paragraph, Beta sits past the first overflow, Gamma past the second.
        assert_eq!(pages.get(&0), Some(&1));
        assert!(
            pages.get(&51).copied().unwrap_or(0) > 1,
            "Beta is past page 1"
        );
        let hs = headings_with_pages(&body, u32::MAX);
        assert_eq!(hs.len(), 3, "{hs:?}");
        assert_eq!((hs[0].1, hs[0].2.as_str(), hs[0].3), (1, "Alpha", 1));
        assert_eq!(hs[1].2, "Beta");
        assert!(hs[1].3 > hs[0].3, "Beta is on a later page: {:?}", hs[1]);
        assert!(hs[2].3 > hs[1].3, "Gamma is on a later page: {:?}", hs[2]);
    }

    #[test]
    fn toc_page_numbers_export_spells_text_level_page() {
        let handle = seed_model(three_page_body());
        let out = toc_page_numbers(handle).expect("export");
        let v: serde_json::Value = serde_json::from_str(&out).expect("json");
        assert_eq!(v.as_array().unwrap().len(), 3);
        assert_eq!(v[0]["text"], "Alpha");
        assert_eq!(v[0]["level"], 1);
        assert_eq!(v[0]["page"], 1);
        assert!(v[2]["page"].as_u64().unwrap() > v[0]["page"].as_u64().unwrap());
    }

    #[test]
    fn the_builder_spells_the_row_shapes() {
        let entries = |pages: [Option<u32>; 2]| {
            vec![
                RowEntry {
                    level: 1,
                    text: "Alpha".into(),
                    page: pages[0],
                    anchor: Some("_Toc1000000".into()),
                },
                RowEntry {
                    level: 2,
                    text: "Beta".into(),
                    page: pages[1],
                    anchor: Some("_Toc1000001".into()),
                },
            ]
        };
        // Right-aligned numbers behind links: entry run (anchored, tab) + number run.
        let (text, runs) = build_rows(
            &entries([Some(1), Some(2)]),
            1,
            RowOpts {
                pages: true,
                right_align: true,
                links: true,
                ..Default::default()
            },
        );
        assert_eq!(text, "Alpha\t1\n  Beta\t2");
        assert_eq!(runs[0].text, "Alpha\t");
        assert_eq!(runs[0].hyperlink_anchor.as_deref(), Some("_Toc1000000"));
        assert_eq!(runs[1].text, "1\n");
        assert_eq!(runs[2].text, "  Beta\t");
        assert_eq!(runs[3].text, "2");

        // Inline numbers, no links: one plain run per row, two separating spaces.
        let (text, runs) = build_rows(
            &entries([Some(1), Some(2)]),
            1,
            RowOpts {
                pages: true,
                right_align: false,
                links: false,
                ..Default::default()
            },
        );
        assert_eq!(text, "Alpha  1\n  Beta  2");
        assert_eq!(runs.len(), 2);
        assert!(runs[0].hyperlink_anchor.is_none());

        // No pages: today's plain rows (the tabs and numbers never appear).
        let (text, runs) = build_rows(&entries([None, None]), 1, RowOpts::default());
        assert_eq!(text, "Alpha\n  Beta");
        assert_eq!(runs.len(), 2);
    }

    #[test]
    fn flags_come_back_out_of_the_result() {
        assert_eq!(flags_from_result("Alpha\n  Beta"), RowOpts::default());
        assert_eq!(
            flags_from_result("Alpha\t1\n  Beta\t2"),
            RowOpts {
                pages: true,
                right_align: true,
                ..Default::default()
            }
        );
        assert_eq!(
            flags_from_result("Alpha  1\n  Beta  2"),
            RowOpts {
                pages: true,
                right_align: false,
                ..Default::default()
            }
        );
        // A heading that just ENDS in digits is not a number cell.
        assert_eq!(flags_from_result("Chapter 2"), RowOpts::default());
    }

    #[test]
    fn bookmarks_are_minted_once_and_pruned_when_the_heading_goes() {
        let mut body = three_page_body();
        let names = ensure_heading_bookmarks(&mut body, &[0, 51, 102]);
        assert_eq!(names, ["_Toc1000000", "_Toc1000051", "_Toc1000102"]);
        assert_eq!(body.bookmarks.len(), 3);
        // The markers ride the heading paragraphs: Start first, End last.
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("heading");
        };
        assert!(matches!(p.runs[0].bookmark, Some(BookmarkMarker::Start(_))));
        assert!(matches!(
            p.runs.last().unwrap().bookmark,
            Some(BookmarkMarker::End(_))
        ));
        // Re-mint is stable (reuse, never duplicate).
        let again = ensure_heading_bookmarks(&mut body, &[0, 51, 102]);
        assert_eq!(again, names);
        assert_eq!(body.bookmarks.len(), 3);

        // A heading whose paragraph is gone loses its catalogue entry.
        body.blocks.remove(102);
        ensure_heading_bookmarks(&mut body, &[0, 51]);
        assert_eq!(body.bookmarks.len(), 2, "the pruned mark is gone");
    }
}

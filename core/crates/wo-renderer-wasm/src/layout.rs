//! Document layout engine — connects wo-ooxml model to wo-renderer canvas.
//!
//! Uses proper font metrics (via `FontLibrary::char_advance`) for line breaking,
//! page layout from section properties, and renders to the canvas.
//!
//! This is the "C++ layout engine" equivalent in ONLYOFFICE's architecture.

use crate::paragraph_at;
use std::sync::atomic::{AtomicBool, Ordering};
use wo_ooxml::model::{
    CommentAnchor, DocxBlock, DocxBody, DocxChart, DocxParagraph, DocxShape, FieldKind,
    FieldMarker, HeaderFooter, LineSpacingRule, RevisionKind, RevisionMarker, VerticalAlignment,
};

/// Where a laid-out paragraph lives in the `DocxBody` block structure.
///
/// Layout flattens body paragraphs and table-cell paragraphs into one
/// sequence; the path carries the provenance so the edit path can map a
/// hit-tested paragraph index back to its model location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockPath {
    /// Paragraph block at `body.blocks[block]`.
    BodyBlock(usize),
    /// Paragraph `para` of cell (`row`, `cell`) in the table at
    /// `body.blocks[table]`.
    TableCell {
        table: usize,
        row: usize,
        cell: usize,
        para: usize,
    },
}

impl Default for BlockPath {
    fn default() -> Self {
        BlockPath::BodyBlock(0)
    }
}

/// Paragraph paths in layout order: body paragraphs and table-cell
/// paragraphs (row-major), exactly the order `LayoutEngine::layout_document`
/// emits them. The edit path uses this to map flat paragraph indices
/// (`cursor.para`, hit-test indexing) back to model locations.
pub fn flat_paragraphs(body: &DocxBody) -> Vec<BlockPath> {
    let mut out = Vec::new();
    for (bi, block) in body.blocks.iter().enumerate() {
        match block {
            DocxBlock::Paragraph(_) => out.push(BlockPath::BodyBlock(bi)),
            DocxBlock::Table(t) => {
                for (ri, row) in t.rows.iter().enumerate() {
                    for (ci, cell) in row.cells.iter().enumerate() {
                        for pi in 0..cell.paragraphs.len() {
                            out.push(BlockPath::TableCell {
                                table: bi,
                                row: ri,
                                cell: ci,
                                para: pi,
                            });
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {
                // Images have no text content, so no paragraph paths
            }
        }
    }
    out
}
use wo_renderer::canvas::Canvas;
use wo_renderer::color::Color;
use wo_renderer::fonts::FontLibrary;

/// Page dimensions for common paper sizes (in points).
/// Paper sizes the engine lays out by NAME (`page_size_dimensions_pt`; case-insensitive,
/// an unknown name falls back to A4): the four boot presets plus the nine OO Size-menu
/// presets the ledger carries (page.a5 … page.super-b-a3), each at its Word-canonical
/// twips ÷ 20 — the same twips Word/OO write for the name, so `pt_to_twips` (×20, round)
/// re-derives them exactly (see the `page_size_table_matches_word_twips` test).
const PAGE_SIZES_PT: &[(&str, f32, f32)] = &[
    ("A4", 595.0, 842.0),
    ("A3", 842.0, 1191.0),
    ("Letter", 612.0, 792.0),
    ("Legal", 612.0, 1008.0),
    ("A5", 419.55, 595.3),                  // 8391 × 11906 tw (148 × 210 mm)
    ("B5", 515.9, 728.5),                   // 10318 × 14570 tw (182 × 257 mm)
    ("Envelope #10", 297.0, 684.0),         // 5940 × 13680 tw (4 1/8 × 9 1/2 in)
    ("Envelope DL", 311.8, 623.6),          // 6236 × 12472 tw (110 × 220 mm)
    ("Tabloid", 792.0, 1224.0),             // 15840 × 24480 tw (11 × 17 in)
    ("Tabloid Oversize", 792.0, 1296.0),    // 15840 × 25920 tw (11 × 18 in)
    ("ROC 16K", 558.5, 779.55),             // 11170 × 15591 tw (197 × 273 mm)
    ("Envelope Choukei 3", 340.15, 666.15), // 6803 × 13323 tw (120 × 235 mm)
    ("Super B/A3", 936.0, 1368.0),          // 18720 × 27360 tw (13 × 19 in)
];

/// A per-document page-geometry record (points): the page box AND the four margins,
/// each its own value — what a page-setup dialog applies. The engine keeps one per
/// document handle (`PAGE_GEOMETRY` in `lib.rs`) and every layout of that handle
/// prefers it over the legacy `(page_size, orientation, margin_pt)` tuple.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageGeometry {
    /// Page width (points).
    pub w: f32,
    /// Page height (points).
    pub h: f32,
    /// Top margin (points).
    pub t: f32,
    /// Bottom margin (points).
    pub b: f32,
    /// Left margin (points).
    pub l: f32,
    /// Right margin (points).
    pub r: f32,
}

impl PageGeometry {
    /// Portrait? (The `orient` attribute is a hint; width vs height is the truth.)
    pub fn is_landscape(&self) -> bool {
        self.w > self.h
    }
}

/// DPI for pixel conversion.
const PT_TO_PX: f32 = 96.0 / 72.0;

/// Default line height multiplier.
const LINE_HEIGHT_FACTOR: f32 = 1.2;

// ── Data structures ──────────────────────────────────────────────────

/// Formatting marks on/off (Word's Show/Hide ¶) — a host flag read by the painter, so the
/// model never changes and a re-render applies it. Off until `set_show_marks`.
pub(crate) static SHOW_MARKS: AtomicBool = AtomicBool::new(false);

/// Word's mark grey (`#9A9A9A`).
const MARKS_GREY: Color = Color::new(0.604, 0.604, 0.604, 1.0);

/// Word's comment orange (`#E36C09`) — the margin markers' ink. Distinct from the text's
/// black and a link's blue, so the pixels a comment puts in the margin are its own.
const COMMENT_INK: Color = Color::new(0.890, 0.424, 0.035, 1.0);

/// Word's tracked-change markup inks: an insertion's underline (`#0070C0`, Word's markup blue)
/// and a deletion's strikethrough (`#C00000`, Word's markup red). Word colours tracked changes
/// by author; the port fixes one ink per kind (the convention `COMMENT_INK` set), so the rules
/// the painter hangs under / through the text are their own pixels — never the glyph ink's,
/// which never moves.
const INSERTION_INK: Color = Color::new(0.0, 0.439, 0.753, 1.0);
const DELETION_INK: Color = Color::new(0.753, 0.0, 0.0, 1.0);

/// Word's field shading (`#D9D9D9`, the light grey Word puts behind a complex field's
/// computed result with field shading on): the painter fills exactly the result text's box —
/// never the begin/instruction plumbing, never plain text — so a TOC / index / SEQ / PAGE
/// result shows on the page as the field it is. Its own pixels, never the glyph ink's, which
/// never moves.
const FIELD_SHADE: Color = Color::new(0.851, 0.851, 0.851, 1.0);

/// The notes area's font (Word's footnote text style: one size down from a 12 pt body).
const NOTES_FONT_PT: f32 = 10.0;

/// Word's default header distance from the page top (`w:pgMar w:header`, 720 twips = 0.5"):
/// the header band's first line starts here, growing down toward the content box.
const HEADER_DIST_PX: f32 = 36.0 * PT_TO_PX;

/// Word's default footer distance from the page bottom (`w:pgMar w:footer`, 720 twips = 0.5"):
/// the footer band's last line ends here, the band growing up from it.
const FOOTER_DIST_PX: f32 = 36.0 * PT_TO_PX;

/// Word's default footnote separator: a two-inch rule above the notes.
const NOTES_SEPARATOR_PT: f32 = 144.0;

/// The gap between the separator rule and the first note line, px.
const NOTES_RULE_GAP_PX: f32 = 6.0;

/// Word's superscript (`w:vertAlign w:val="superscript"`): the run's glyphs draw at this
/// fraction of their size, raised by this fraction of the paragraph's size — a footnote's
/// reference mark and an endnote's display mark are exactly this, what Word renders there.
const SUPERSCRIPT_SCALE: f32 = 0.65;
const SUPERSCRIPT_RAISE: f32 = 0.25;
/// Subscript mirrors Word's `w:vertAlign=subscript`: same small scale, but the
/// glyphs LOWER below the line box — a negative raise (with `raise_px` consumed as
/// `cursor_y - raise_px`, the minus sign pushes their y DOWN). Was a declared
/// rendering gap until 2026-12-16 (gate/subscript.cjs pinned the non-lowering).
const SUBSCRIPT_RAISE: f32 = -0.25;

/// A single laid-out character with position and formatting.
#[derive(Debug, Clone)]
pub struct LaidOutChar {
    pub ch: char,
    pub x: f32,
    pub y: f32,
    pub font_size_pt: f32,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Text-highlight fill behind the glyph (Word "text highlight color",
    /// `run.highlight`). Parsed once per run at layout time — never per frame.
    ///
    /// NOTE for constructors: this struct is built exhaustively in two
    /// `#[cfg(test)]` helpers (`lib.rs` `one_line_page`,
    /// `selection_rects_tests.rs` `line`) — they need `highlight: None`.
    pub highlight: Option<Color>,
    /// The paragraph's last char (set at layout time): the painter puts Word's "¶"
    /// formatting mark after it when marks are shown.
    pub is_para_end: bool,
}

/// A laid-out line containing characters.
#[derive(Debug, Clone)]
pub struct LaidOutLine {
    pub chars: Vec<LaidOutChar>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The TOC row's dot-leader band (DD-TOC): `(from_x, to_x)` in page px between the
    /// entry text and its right-aligned page number — the painter draws the dots, the
    /// chars carry none of them (a leader is ink, not text). `None` for plain lines.
    pub leader: Option<(f32, f32)>,
}

/// A laid-out paragraph.
#[derive(Debug, Clone)]
pub struct LaidOutParagraph {
    pub lines: Vec<LaidOutLine>,
    pub y: f32,
    pub height: f32,
    pub style_id: Option<String>,
    /// Model location of this paragraph (body block or table cell).
    pub path: BlockPath,
    /// List marker for this paragraph (bullet, decimal, task). None if not a list paragraph.
    pub list_marker: Option<String>,
    /// X position in pixels for the list marker.
    pub marker_x: f32,
    /// Font size in points for the list marker.
    pub marker_font_size_pt: f32,
    /// Paragraph shading (`w:shd` on `w:pPr`): the fill behind the paragraph's whole box.
    /// Parsed once per paragraph at layout time — never per frame.
    pub shading: Option<Color>,
    /// Paragraph borders (`w:pBdr`): `[top, right, bottom, left]`, each drawn as a 1-px line on
    /// that side of the paragraph's content box.
    pub borders: Option<[bool; 4]>,
}

impl Default for LaidOutParagraph {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            y: 0.0,
            height: 0.0,
            style_id: None,
            path: BlockPath::default(),
            list_marker: None,
            marker_x: 0.0,
            marker_font_size_pt: 0.0,
            shading: None,
            borders: None,
        }
    }
}

/// Page layout information.
#[derive(Debug, Clone)]
pub struct PageLayout {
    pub width_px: u32,
    pub height_px: u32,
    pub margin_px: f32,
    pub content_x: f32,
    pub content_y: f32,
    pub content_width: f32,
    pub content_height: f32,
}

/// A laid-out image on a page.
#[derive(Debug, Clone)]
pub struct LaidOutImage {
    /// Image bytes (PNG, JPEG, etc.)
    pub bytes: Vec<u8>,
    /// X position in pixels
    pub x: f32,
    /// Y position in pixels
    pub y: f32,
    /// Width in pixels
    pub width: f32,
    /// Height in pixels
    pub height: f32,
    /// Original width in EMUs
    pub width_emu: u32,
    /// Original height in EMUs
    pub height_emu: u32,
    /// Float positioning: when present, text wraps around this image
    pub float: Option<LaidOutImageFloat>,
}

/// Float positioning for a laid-out floating image.
#[derive(Debug, Clone)]
pub struct LaidOutImageFloat {
    /// Horizontal alignment: "left" or "right"
    pub align: String,
    /// The left margin of the content box (to compute the float's x position)
    pub content_left: f32,
    /// The right margin of the content box (to compute the float's x position)
    pub content_right: f32,
}

/// A laid-out floating shape — the renderer's view of one [`wo_ooxml::model::DocxShape`]: its
/// rect beside the floated images and its Z-order (a later entry draws in front of an earlier
/// one). Shapes ride the engine (like [`CommentMark`]): `LaidOutPage` is a public struct the
/// edit path clones freely, so the shape tree's laid-out rects live on the engine that laid
/// the page out — [`LayoutEngine::shapes`], one slice per page.
#[derive(Debug, Clone)]
pub struct LaidOutShape {
    /// The auto-shape kind — the DrawingML preset geometry name ("rect", "roundRect", …).
    pub shape_type: String,
    /// Left edge in pixels.
    pub x: f32,
    /// Top edge in pixels.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
    /// Z-order: the shape's index in `DocxBody::shapes` — a later shape draws in front.
    pub z: u32,
    /// Selection state — the Draw panel's op target.
    pub selected: bool,
    /// The shape's text (its text box paragraphs joined), "" for a plain auto shape.
    pub text: String,
    /// Original width in EMUs.
    pub width_emu: u32,
    /// Original height in EMUs.
    pub height_emu: u32,
}

/// A laid-out chart — the renderer's view of one [`wo_ooxml::model::DocxChart`] (X-CHART-WIRE):
/// its rect on the page (a float at the EMU extent, placed by [`chart_rect`] like a shape)
/// and what the painter drew there — `wo_chart::render` rasterized to a PNG among the page's
/// images. Charts ride the engine exactly like [`LaidOutShape`] ([`LayoutEngine::charts`], one
/// slice per page); the selection flag is the Chart Design tab's `chartSelected` context.
#[derive(Debug, Clone)]
pub struct LaidOutChart {
    /// The chart's index in `DocxBody::charts` — the `chart-select` op target.
    pub index: usize,
    /// Left edge in pixels.
    pub x: f32,
    /// Top edge in pixels.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
    /// Selection state — set by clicking the chart, cleared by a click elsewhere.
    pub selected: bool,
    /// The chart's title text.
    pub title: String,
    /// The gallery kind as the ribbon spells it ("column", "pie", …).
    pub chart_type: String,
    /// Original width in EMUs.
    pub width_emu: u32,
    /// Original height in EMUs.
    pub height_emu: u32,
}

/// A floating rect (the engine's `wp:anchor` equivalent) that the line breaker wraps text
/// around. Laid out from a `DocxBlock::Image` whose `float` is set, carried by
/// [`LayoutEngine::layout_paragraph`] so each wrapping line's available width narrows exactly
/// over the rect's vertical band — text resumes the full line width below it, and a line at
/// the side of a `left` float starts at the float's right edge. This is the "float box in the
/// line breaker" the shapes family's wrap controls sit on top of; the model's parsed `wp:anchor`
/// wrap mode (`DocxImage.wrap_mode`) rides along and is honored by the line breaker.
#[derive(Debug, Clone)]
pub struct LaidOutFloat {
    /// Horizontal anchor: `"left"` or `"right"` (an `wp:anchor` `positionH` alignment).
    pub align: String,
    /// Left edge of the rect, in page px.
    pub x: f32,
    /// Top edge of the rect, in page px (the page's content-box coordinate the line breaker
    /// compares each line's top against).
    pub y: f32,
    /// Width of the rect, in page px.
    pub width: f32,
    /// Height of the rect, in page px.
    pub height: f32,
    /// The wrap mode the anchor asks for (`"square"` narrows both sides the rect touches;
    /// `"top-and-bottom"` narrows only over the band and never at the side; `"none"` is no
    /// wrap at all) — honored as far as the single-side anchor allows.
    pub wrap_mode: String,
}

impl LaidOutFloat {
    /// The bottom edge of the rect — a line whose top is at or below it no longer wraps.
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }
}

/// A comment anchor of a laid-out page, mapped to the line its marker run lands on. The
/// zero-width Start / End / Reference marker runs never add ink to the flow, so the painter
/// hangs each of them in the left margin at this line's box instead.
#[derive(Debug, Clone)]
pub struct CommentMark {
    /// The marker run's anchor — `Start` / `End` / `Reference`, carrying the comment's id.
    pub anchor: CommentAnchor,
    /// X of the flow position the marker sits at (the boundary char's x, line end for one
    /// past the last char).
    pub x: f32,
    /// Top of the line box the marker lands on.
    pub y: f32,
    /// Height of that line box.
    pub height: f32,
    /// The line's font size in points (the paragraph's) — the painter aligns the margin
    /// glyphs with the line's baseline.
    pub font_size_pt: f32,
}

/// One tracked-change segment a laid-out line carries: the model's revision spans
/// (`w:ins` / `w:del` / `w:moveFrom` / `w:moveTo`, `run.revision`'s Start..End marker runs)
/// mark the runs between their markers, and the painter draws that text from this box — an
/// insertion underlined, a deletion struck through. One mark per contiguous segment per line,
/// so a span that wraps yields one mark per line it crosses (exactly Word's markup view).
#[derive(Debug, Clone)]
pub struct RevisionMark {
    /// Which tracked change this is: `Insertion`/`MoveTo` underline, `Deletion`/`MoveFrom`
    /// strike through.
    pub kind: RevisionKind,
    /// Left edge of the segment's first glyph.
    pub x: f32,
    /// Top of the line box the segment sits on.
    pub y: f32,
    /// The segment's width: the first glyph's left edge to the last glyph's right edge.
    pub width: f32,
    /// Height of that line box.
    pub height: f32,
    /// The first glyph's font size in points — the rule's thickness and offset come from it.
    pub font_size_pt: f32,
}

/// One field-result segment a laid-out line carries: the computed cached result of a complex
/// field (the runs between its `separate` and `end` markers — exactly what the fields and toc
/// engines write, a TOC's entries, an index, a caption's SEQ number, a page number), and the
/// painter shows it as the field it is: Word's field-shading grey behind exactly that text.
/// One mark per contiguous segment per line, so a result that wraps yields one mark per line.
/// A field without a computed result (an XE mark: begin / instruction / end, no separate)
/// yields none — the honest path paints nothing.
#[derive(Debug, Clone)]
pub struct FieldResultMark {
    /// Left edge of the segment's first glyph.
    pub x: f32,
    /// Top of the line box the segment sits on.
    pub y: f32,
    /// The segment's width: the first glyph's left edge to the last glyph's right edge.
    pub width: f32,
    /// Height of that line box.
    pub height: f32,
    /// The first glyph's font size in points (the shade sits in this line's box).
    pub font_size_pt: f32,
}

/// The notes area of one laid-out page (Word's footnote pane): the separator rule at the foot
/// of the page's content box and, under it, one line per footnote the page's references
/// carry — each note's number (what its reference shows) then the note's text from the
/// verbatim part. Built at layout time; the painter draws it. An endnote is a display mark
/// with no part, so endnotes lay no notes here — exactly Word, which puts endnotes at the
/// document's end, not the page foot.
#[derive(Debug, Clone)]
pub struct NotesArea {
    /// Left edge of the rule and of every note line (the content box's).
    pub x: f32,
    /// Top of the separator rule (one pixel tall).
    pub separator_y: f32,
    /// Width of the separator rule (Word's two-inch default).
    pub separator_w: f32,
    /// The notes, in reference order.
    pub notes: Vec<NoteLine>,
}

/// One note line of a [`NotesArea`]: the note a page's reference points at.
#[derive(Debug, Clone)]
pub struct NoteLine {
    /// The note's number as the reference in the text shows it.
    pub number: String,
    /// The note's text — the part's `<w:t>` runs, XML entities unescaped. Empty for Word's
    /// fresh note (the mark and nothing after it).
    pub text: String,
    /// Top of the note's line box.
    pub y: f32,
    /// Height of the note's line box.
    pub height: f32,
    /// The notes font in points (smaller than the body's).
    pub font_size_pt: f32,
}

/// A fully laid-out page.
#[derive(Debug, Clone)]
pub struct LaidOutPage {
    pub layout: PageLayout,
    pub paragraphs: Vec<LaidOutParagraph>,
    /// Images laid out on this page
    pub images: Vec<LaidOutImage>,
    /// The page's multi-column flow (DD-COLUMNS) — the section's `w:cols` as laid out:
    /// the columns the body text flowed down, each one's width and the gap, plus the
    /// divider flag. `None` = the single-column flow (the default section).
    pub cols: Option<PageCols>,
}

/// One page's column setup (DD-COLUMNS): the widths of the columns the body text
/// flowed down — `widths_px[i]` is column i's width in px — the gap between
/// neighbours and whether the divider line is drawn between them. The painter draws
/// the dividers from it; the layout JSON carries it as the page's `cols`.
#[derive(Debug, Clone, PartialEq)]
pub struct PageCols {
    /// How many columns the body flowed down this page (≥ 2 — a single column is `None`).
    pub num: u32,
    /// Each column's width in px, in order (`widths_px.len() == num as usize`).
    pub widths_px: Vec<f32>,
    /// The gap between neighbouring columns in px (`w:cols/@w:space`).
    pub gap_px: f32,
    /// `w:cols/@w:sep` — a line is drawn between the columns.
    pub sep: bool,
}

impl PageCols {
    /// Column `i`'s left edge in page px: the content box's left edge plus the widths
    /// and gaps of every column before it.
    pub fn col_x(&self, content_x: f32, i: u32) -> f32 {
        content_x
            + self.widths_px[..(i as usize).min(self.widths_px.len())]
                .iter()
                .sum::<f32>()
            + i as f32 * self.gap_px
    }
}

/// The furniture of one laid-out page: the header band above the content box and the footer
/// band below it — the regions that page's number and the section's flags pick (first, even
/// or the default, see [`region_for`]). The bands' paragraphs lay out exactly as the body's
/// do (the same runs, the same font metrics, the content box's width), but they are never the
/// body flow: the content box never moves, the edit path never sees them and the layout JSON
/// never carries them — which is why they ride the engine ([`LayoutEngine::furniture`]), like
/// the notes areas, not the page struct.
#[derive(Debug, Clone, Default)]
pub struct PageFurniture {
    /// The header band's paragraphs, top-anchored at Word's header distance.
    pub header: Vec<LaidOutParagraph>,
    /// The footer band's, bottom-anchored at Word's footer distance.
    pub footer: Vec<LaidOutParagraph>,
}

/// A rectangular highlight for one line of a text selection, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Compute per-page selection highlight rectangles from anchor/head via lines.
///
/// The selection is an (page, para, char_idx) pair for each end. `char_idx`
/// is a character offset within the paragraph's concatenated text, mapped
/// through the laid-out lines (a line owns chars `[acc, acc + chars.len())`
/// of its paragraph). Each line that intersects the selection yields exactly
/// one rect — full-width for lines fully inside the selection, partial for
/// the first/last partial line — so rects never overlap.
///
/// Returns one `Vec<SelectionRect>` per page (empty when nothing is selected
/// on that page or in the whole document).
pub fn compute_selection_rects(
    pages: &[LaidOutPage],
    anchor: (u32, usize, usize),
    head: (u32, usize, usize),
) -> Vec<Vec<SelectionRect>> {
    let empty = || {
        pages
            .iter()
            .map(|_| Vec::new())
            .collect::<Vec<Vec<SelectionRect>>>()
    };
    if anchor == head {
        return empty();
    }
    let (start, end) = if anchor <= head {
        (anchor, head)
    } else {
        (head, anchor)
    };

    let mut out: Vec<Vec<SelectionRect>> = pages.iter().map(|_| Vec::new()).collect();
    for (pi, page) in pages.iter().enumerate() {
        if (pi as u32) < start.0 || (pi as u32) > end.0 {
            continue;
        }
        for (para_idx, para) in page.paragraphs.iter().enumerate() {
            let pos = (pi as u32, para_idx);
            if pos < (start.0, start.1) || pos > (end.0, end.1) {
                continue;
            }
            let para_chars: usize = para.lines.iter().map(|l| l.chars.len()).sum();
            let sel_start = if pos == (start.0, start.1) {
                start.2
            } else {
                0
            };
            let sel_end = if pos == (end.0, end.1) {
                end.2.min(para_chars)
            } else {
                para_chars
            };
            if sel_start >= para_chars || sel_start >= sel_end {
                continue;
            }

            let mut acc = 0usize;
            for line in &para.lines {
                let n = line.chars.len();
                let (line_s, line_e) = (acc, acc + n);
                acc = line_e;
                if sel_start >= line_e || sel_end <= line_s {
                    continue;
                }
                let local_s = sel_start.max(line_s) - line_s;
                let local_e = sel_end.min(line_e) - line_s;
                if local_s >= local_e || local_s >= n {
                    continue;
                }
                let start_x = line.chars[local_s].x;
                let end_x = if local_e < n {
                    line.chars[local_e].x
                } else {
                    line.x + line.width
                };
                out[pi].push(SelectionRect {
                    x: start_x,
                    y: line.y,
                    w: (end_x - start_x).max(1.0),
                    h: line.height.max(1.0),
                });
            }
        }
    }
    out
}

///
/// ── DD-COLUMNS: the one-page column balance ─────────────────────────────────────────────
///
/// Re-slot the laid paragraphs of a one-page columned section evenly by height — Word's
/// newspaper balance: the columns of a section that ends short of the page bottom spread
/// (six short paragraphs over three columns land 2-2-2, not 6-0-0). The flow laid the
/// paragraphs down column 1 first; this re-cuts the SAME flow order into `n` runs of
/// ≈ `used / n` height and shifts each run to its column's left edge at the content
/// edge, preserving the run's vertical rhythm (a uniform shift — every column's items
/// start at the content edge either way, so the per-run offsets survive the move).
// The mutable side-channels (comment/revision/field marks), the model and the two
// geometry records are eight genuinely distinct inputs; a `BalanceCtx` struct would just
// relocate this list to its constructor — the callers pass exactly these locals.
#[allow(clippy::too_many_arguments)]
pub fn balance_columns(
    page: &mut LaidOutPage,
    marks: &mut Vec<CommentMark>,
    revs: &mut Vec<RevisionMark>,
    fields: &mut Vec<FieldResultMark>,
    body: &DocxBody,
    fonts: &FontLibrary,
    cols: &PageCols,
    pl: &PageLayout,
) {
    let n = cols.num as usize;
    if n < 2 || page.paragraphs.is_empty() || !page.images.is_empty() {
        return; // nothing to balance — or floats/inline pictures a re-slot would misplace
    }
    // A paragraph of a table cell rides a non-body path (its slot is its cell's, not a
    // column's), and a bordered / shaded paragraph paints from the content box: a
    // section carrying either does not balance — the plain newspaper text Word balances.
    let balanceable = |p: &LaidOutParagraph| {
        matches!(p.path, BlockPath::BodyBlock(_)) && p.borders.is_none() && p.shading.is_none()
    };
    if !page.paragraphs.iter().all(balanceable) {
        return;
    }
    // Column of an item by its first line's x (the band containing it).
    let col_at = |x: f32| -> usize {
        (0..n)
            .find(|i| x < cols.col_x(pl.content_x, (*i + 1) as u32) - cols.gap_px / 2.0)
            .unwrap_or(n - 1)
    };
    let paras = std::mem::take(&mut page.paragraphs);
    let len = paras.len();
    // The vertical slot each item occupies: the step to its successor in the SAME
    // column (the layout's rhythm — spacing before/after included); at a column break
    // and for the last item, the item's own height.
    let mut slots = Vec::with_capacity(len);
    for (i, p) in paras.iter().enumerate() {
        let next = paras.get(i + 1);
        let same_next = next.is_some_and(|q| col_at(q.lines[0].x) == col_at(p.lines[0].x));
        slots.push(if same_next {
            (next.unwrap().y - p.y).max(p.height)
        } else {
            p.height
        });
    }
    let total: f32 = slots.iter().sum();
    let target = total / n as f32;
    // The n-1 cut points: column c takes items while they fit ≈ `target` (never empty
    // while items remain — the `col_h == 0.0` guard forces a first take); the last
    // column takes the rest.
    let mut cut = vec![0usize; n + 1];
    cut[n] = len;
    let mut taken = 0usize;
    for c in 0..n - 1 {
        let mut col_h = 0.0f32;
        while taken < len && (col_h == 0.0 || col_h + slots[taken] / 2.0 <= target) {
            col_h += slots[taken];
            taken += 1;
        }
        cut[c + 1] = taken;
    }
    // Re-slot column-major (the flow order): shift each run to its column's edge at the
    // content edge — dx between the run's old and new column, dy to the content top.
    let mut flow: Vec<LaidOutParagraph> = Vec::with_capacity(len);
    for c in 0..n {
        let (s, e) = (cut[c], cut[c + 1]);
        if s >= e {
            continue;
        }
        let dx = cols.col_x(pl.content_x, c as u32)
            - cols.col_x(pl.content_x, col_at(paras[s].lines[0].x) as u32);
        let dy = pl.content_y - paras[s].y;
        for item in &paras[s..e] {
            let mut p = item.clone();
            shift_laid_paragraph(&mut p, dx, dy);
            flow.push(p);
        }
    }
    page.paragraphs = flow;
    // The paragraph-anchored marks move with their paragraphs: rebuilt from the SAME
    // model paragraphs and the re-slotted laid ones (the flow loop built them the same
    // way, paragraph by paragraph in flow order).
    marks.clear();
    revs.clear();
    fields.clear();
    for p in &page.paragraphs {
        if let BlockPath::BodyBlock(bi) = p.path {
            if let Some(DocxBlock::Paragraph(para)) = body.blocks.get(bi) {
                marks.append(&mut comment_marks_for(para, std::slice::from_ref(p)));
                revs.extend(revision_marks_for(fonts, para, std::slice::from_ref(p)));
                fields.extend(field_marks_for(fonts, para, std::slice::from_ref(p)));
            }
        }
    }
}

/// Shift one laid paragraph and everything it paints (its lines, chars, dot-leader
/// band, list marker) by `(dx, dy)` — the column balance's move-to-column.
fn shift_laid_paragraph(p: &mut LaidOutParagraph, dx: f32, dy: f32) {
    p.y += dy;
    if p.marker_x != 0.0 {
        p.marker_x += dx;
    }
    for line in &mut p.lines {
        line.x += dx;
        line.y += dy;
        if let Some((a, b)) = line.leader.as_mut() {
            *a += dx;
            *b += dx;
        }
        for ch in &mut line.chars {
            ch.x += dx;
            ch.y += dy;
        }
    }
}

// ── Comment anchors ──────────────────────────────────────────────────

/// Map a paragraph's comment anchor marker runs onto its laid-out lines. The marker runs are
/// zero-width (empty text — the serializer hoists them to `commentRangeStart` / `End` /
/// `commentReference`), so the flow never shows them; their positions here let the painter
/// hang the markers in the left margin at the line each lands on. A marker sits at the char
/// offset of every run before it; the line owning that offset carries the mark, with the
/// mark's x at the boundary char (the line's end for one past the last char).
fn comment_marks_for(para: &DocxParagraph, laid: &[LaidOutParagraph]) -> Vec<CommentMark> {
    // The anchors in run order, with their char offset in the paragraph's text.
    let mut anchored: Vec<(&CommentAnchor, usize)> = Vec::new();
    let mut offset = 0usize;
    for run in &para.runs {
        if let Some(anchor) = &run.comment_anchor {
            anchored.push((anchor, offset));
        }
        offset += run.text.chars().count();
    }
    if anchored.is_empty() {
        return Vec::new();
    }

    // Walk the laid-out lines accumulating the same count; a mark lands on the line whose
    // char range covers its offset (the last line for an offset at the very end).
    let mut marks = Vec::new();
    let mut seen = 0usize;
    let mut lines = laid.iter().flat_map(|p| p.lines.iter());
    let mut line = lines.next();
    for (anchor, at) in anchored {
        while let Some(l) = line {
            let n = l.chars.len();
            if seen + n > at || lines.next().is_none() {
                let x = l.chars.get(at - seen).map(|c| c.x).unwrap_or(l.x + l.width);
                marks.push(CommentMark {
                    anchor: anchor.clone(),
                    x,
                    y: l.y,
                    height: l.height,
                    font_size_pt: l.chars.first().map(|c| c.font_size_pt).unwrap_or_default(),
                });
                break;
            }
            seen += n;
            line = lines.next();
        }
    }
    marks
}

// ── Revision marks ───────────────────────────────────────────────────

/// Per-char tracked-change state of a paragraph's laid-out text: the runs between a
/// `run.revision` `Start` and its `End` marker (the model's zero-width marker runs, which the
/// line loop skips — they have no text) carry that span's kind. Nested spans take the
/// innermost; an unclosed `Start` runs to the paragraph's end (the same tolerance the
/// revisions engine's walk has). `'\n'` is dropped because the line loop drops it too, so
/// index `i` here is the `i`-th char the laid-out lines hold.
fn revision_kinds(para: &DocxParagraph) -> Vec<Option<RevisionKind>> {
    let mut out = Vec::new();
    let mut open: Vec<RevisionKind> = Vec::new();
    for run in &para.runs {
        match &run.revision {
            Some(RevisionMarker::Start(rev)) => open.push(rev.kind),
            // Closes the innermost open span — a mismatched kind is malformed input, not a
            // reason to lose the rest of the paragraph's state.
            Some(RevisionMarker::End(_)) => {
                let _ = open.pop();
            }
            _ => {}
        }
        if !run.text.is_empty() {
            let kind = open.last().copied();
            out.extend(run.text.chars().filter(|c| *c != '\n').map(|_| kind));
        }
    }
    out
}

/// Map a paragraph's revision spans onto its laid-out lines: one [`RevisionMark`] per
/// contiguous same-kind segment per line (the painter's underline / strikethrough boxes), in
/// flow order. Mirrors [`comment_marks_for`] — same call sites, same flat paragraph order.
fn revision_marks_for(
    fonts: &FontLibrary,
    para: &DocxParagraph,
    laid: &[LaidOutParagraph],
) -> Vec<RevisionMark> {
    let kinds = revision_kinds(para);
    if !kinds.iter().any(Option::is_some) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = 0usize;
    for p in laid {
        for line in &p.lines {
            // `get` (not indexing): the line loop may drop trailing chars past the page bottom,
            // so the laid-out count can only be shorter — never longer, but never a panic.
            let kinds = kinds.get(seen..).unwrap_or(&[]);
            out.extend(revision_marks_of_line(fonts, line, kinds));
            seen += line.chars.len();
        }
    }
    out
}

/// The segments of one line: contiguous chars whose kind matches, each from the segment's
/// first glyph to its last (the advance the font library measures, spaces included).
fn revision_marks_of_line(
    fonts: &FontLibrary,
    line: &LaidOutLine,
    kinds: &[Option<RevisionKind>],
) -> Vec<RevisionMark> {
    let mut out = Vec::new();
    let mut seg: Option<(usize, RevisionKind)> = None;
    for i in 0..line.chars.len() {
        let kind = kinds.get(i).copied().flatten();
        if seg.is_some_and(|(_, k)| Some(k) == kind) {
            continue;
        }
        if let Some((s, k)) = seg {
            out.push(revision_mark(fonts, line, &line.chars[s..i], k));
        }
        seg = kind.map(|k| (i, k));
    }
    if let Some((s, k)) = seg {
        out.push(revision_mark(fonts, line, &line.chars[s..], k));
    }
    out
}

/// One segment's box: the first char's left edge, the segment's total advance as its width,
/// the line's box and the first char's font size (the rule's thickness and offset).
fn revision_mark(
    fonts: &FontLibrary,
    line: &LaidOutLine,
    chars: &[LaidOutChar],
    kind: RevisionKind,
) -> RevisionMark {
    let width: f32 = chars
        .iter()
        .map(|c| fonts.char_advance(c.ch, c.font_size_pt) * PT_TO_PX)
        .sum();
    RevisionMark {
        kind,
        x: chars.first().map(|c| c.x).unwrap_or(line.x),
        y: line.y,
        width,
        height: line.height,
        font_size_pt: chars.first().map(|c| c.font_size_pt).unwrap_or_default(),
    }
}

// ── Field results ────────────────────────────────────────────────────

/// Per-char field-result state of a paragraph's laid-out text: a char shows as a computed
/// field result when it sits between a complex field's `separate` and its `end` marker —
/// exactly the cached text the fields and toc engines write (a dialog field's name, a TOC's
/// entries, an index, a caption's SEQ number, a page number). The begin/instruction plumbing
/// and the runs outside any field never show. A field without a `separate` (an XE mark)
/// computes nothing, so nothing in it is a result — the honest path. Nested fields take the
/// parent's result side too (a nested field sits inside its parent's result). `'\n'` is
/// dropped because the line loop drops it too, so index `i` here is the `i`-th char the
/// laid-out lines hold.
fn field_result_chars(para: &DocxParagraph) -> Vec<bool> {
    let mut out = Vec::new();
    // One frame per open field: `true` once its `separate` has passed (the result's side).
    let mut open: Vec<bool> = Vec::new();
    for run in &para.runs {
        match &run.field {
            Some(FieldMarker::Begin { .. }) => open.push(false),
            // A mismatched `separate` is malformed input, not a reason to lose the state.
            Some(FieldMarker::Separate) => {
                if let Some(frame) = open.last_mut() {
                    *frame = true;
                }
            }
            Some(FieldMarker::End) => {
                open.pop();
            }
            _ => {}
        }
        if !run.text.is_empty() {
            let shown = open.iter().any(|frame| *frame);
            out.extend(run.text.chars().filter(|c| *c != '\n').map(|_| shown));
        }
    }
    out
}

/// Map a paragraph's computed field results onto its laid-out lines: one
/// [`FieldResultMark`] per contiguous shown segment per line (the painter's field-shading
/// boxes), in flow order. Mirrors [`revision_marks_for`] — same call sites, same flat
/// paragraph order.
fn field_marks_for(
    fonts: &FontLibrary,
    para: &DocxParagraph,
    laid: &[LaidOutParagraph],
) -> Vec<FieldResultMark> {
    let shown = field_result_chars(para);
    if !shown.iter().any(|s| *s) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = 0usize;
    for p in laid {
        for line in &p.lines {
            // `get` (not indexing): the line loop may drop trailing chars past the page
            // bottom, so the laid-out count can only be shorter — never longer, never a panic.
            let shown = shown.get(seen..).unwrap_or(&[]);
            out.extend(field_marks_of_line(fonts, line, shown));
            seen += line.chars.len();
        }
    }
    out
}

/// The segments of one line: contiguous chars whose shown flag matches, each from the
/// segment's first glyph to its last (the advance the font library measures, spaces
/// included).
fn field_marks_of_line(
    fonts: &FontLibrary,
    line: &LaidOutLine,
    shown: &[bool],
) -> Vec<FieldResultMark> {
    let mut out = Vec::new();
    let mut seg: Option<usize> = None;
    for i in 0..line.chars.len() {
        let is_shown = shown.get(i).copied().unwrap_or(false);
        if seg.is_some() == is_shown {
            continue;
        }
        if let Some(s) = seg {
            out.push(field_mark(fonts, line, &line.chars[s..i]));
            seg = None;
        }
        if is_shown {
            seg = Some(i);
        }
    }
    if let Some(s) = seg {
        out.push(field_mark(fonts, line, &line.chars[s..]));
    }
    out
}

/// One segment's box: the first char's left edge, the segment's total advance as its width,
/// the line's box and the first char's font size.
fn field_mark(fonts: &FontLibrary, line: &LaidOutLine, chars: &[LaidOutChar]) -> FieldResultMark {
    let width: f32 = chars
        .iter()
        .map(|c| fonts.char_advance(c.ch, c.font_size_pt) * PT_TO_PX)
        .sum();
    FieldResultMark {
        x: chars.first().map(|c| c.x).unwrap_or(line.x),
        y: line.y,
        width,
        height: line.height,
        font_size_pt: chars.first().map(|c| c.font_size_pt).unwrap_or_default(),
    }
}

// ── Notes areas ──────────────────────────────────────────────────────

/// The notes area of a laid-out page: the notes of the footnote references the page carries
/// (Word puts a footnote on the page its reference is on), one [`NoteLine`] per reference in
/// flow order, laid out at the foot of the page's content box — the block of note lines sits
/// on the content box's bottom edge, the separator rule a gap above it. The displayed number
/// is the reference run's own text (what the reader sees at the mark; Word's parsed
/// references carry none, so their id stands in), and the note text comes from the part by
/// id. `None` when the page carries no reference. Endnote marks have no `footnote_rid` and
/// no part — they lay no notes here, exactly Word (endnotes go at the document's end).
fn notes_area_for(
    body: &DocxBody,
    notes: &[(i64, String)],
    page: &LaidOutPage,
) -> Option<NotesArea> {
    let mut refs: Vec<(String, i64)> = Vec::new();
    for para in &page.paragraphs {
        let Some(model) = paragraph_at(body, para.path) else {
            continue;
        };
        for run in &model.runs {
            let Some(rid) = run
                .footnote_rid
                .as_deref()
                .and_then(|s| s.parse::<i64>().ok())
            else {
                continue;
            };
            if refs.iter().any(|(_, id)| *id == rid) {
                continue;
            }
            let number = if run.text.is_empty() {
                rid.to_string()
            } else {
                run.text.clone()
            };
            refs.push((number, rid));
        }
    }
    if refs.is_empty() {
        return None;
    }
    let line_h = NOTES_FONT_PT * LINE_HEIGHT_FACTOR * PT_TO_PX;
    let foot = page.layout.content_y + page.layout.content_height;
    let top = foot - refs.len() as f32 * line_h;
    Some(NotesArea {
        x: page.layout.content_x,
        separator_y: top - NOTES_RULE_GAP_PX,
        separator_w: NOTES_SEPARATOR_PT * PT_TO_PX,
        notes: refs
            .into_iter()
            .enumerate()
            .map(|(i, (number, rid))| NoteLine {
                text: notes
                    .iter()
                    .find(|(id, _)| *id == rid)
                    .map(|(_, t)| t.clone())
                    .unwrap_or_default(),
                number,
                y: top + i as f32 * line_h,
                height: line_h,
                font_size_pt: NOTES_FONT_PT,
            })
            .collect(),
    })
}

/// The notes of a verbatim `word/footnotes.xml` part: `(id, text)` per `<w:footnote>` that
/// is neither `separator` nor `continuationSeparator` — the concatenated `<w:t>` contents of
/// the note's paragraphs, XML entities unescaped. A part the parser refused to model (the
/// engine keeps it verbatim) is read here, the same way the notes ops read it. Word's
/// separators carry no text and no reference; a `<w:footnoteRef/>` is not a `<w:footnote>`
/// element (the next character decides) and never matches.
fn footnote_note_texts(raw: &str) -> Vec<(i64, String)> {
    const TAG: &str = "<w:footnote";
    let mut out: Vec<(i64, String)> = Vec::new();
    let mut rest = raw;
    while let Some(i) = rest.find(TAG) {
        let after = &rest[i + TAG.len()..];
        rest = after;
        match after.as_bytes().first() {
            Some(b' ') | Some(b'>') | Some(b'\n') | Some(b'\r') | Some(b'\t') => {}
            _ => continue,
        }
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let tag = &after[..tag_end];
        let typed = tag.split("w:type=\"").nth(1);
        if typed.is_some_and(|t| t.starts_with("separator") || t.starts_with("continuation")) {
            continue;
        }
        let Some(id) = tag
            .split("w:id=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .and_then(|s| s.parse::<i64>().ok())
        else {
            continue;
        };
        let inner = after.get(tag_end + 1..).unwrap_or("");
        let inner = match inner.find("</w:footnote>") {
            Some(e) => &inner[..e],
            None => inner,
        };
        let text = w_t_texts(inner);
        if let Some(slot) = out.iter_mut().find(|(i0, _)| *i0 == id) {
            slot.1.push_str(&text);
        } else {
            out.push((id, text));
        }
    }
    out
}

/// The concatenated `<w:t>` contents of an OOXML fragment, the five entities XML escapes
/// unescaped back (`&amp;` last, so it is not read as another entity's tail).
fn w_t_texts(fragment: &str) -> String {
    let mut out = String::new();
    let mut rest = fragment;
    while let Some(i) = rest.find("<w:t") {
        let after = &rest[i..];
        let Some(open_end) = after.find('>') else {
            break;
        };
        // A self-closing `<w:t/>` holds nothing; anything but `<w:t` (`<w:tab`, …) is skipped
        // by the closing-tag check below.
        let body = &after[open_end + 1..];
        let Some(close) = body.find("</w:t>") else {
            rest = body;
            continue;
        };
        out.push_str(&unescape_xml(&body[..close]));
        rest = &body[close + "</w:t>".len()..];
    }
    out
}

/// The inverse of the notes ops' `escape_xml`.
fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

// ── Page furniture ───────────────────────────────────────────────────

/// The section's first/even header and footer regions a paragraph-level `w:sectPr`
/// (`SectionProperties`) carries, merged across the body in document order — the later
/// section's set slot wins. The parser writes none of them (a first/even part arrives as a
/// `w:headerReference` the model never resolves into a typed slot; the typed pair it does
/// resolve is `body.header` / `body.footer`), so an honest document's slots are all empty and
/// the sectPr flags decide alone.
#[derive(Default)]
struct SectionSlots {
    header_first: Option<HeaderFooter>,
    header_even: Option<HeaderFooter>,
    footer_first: Option<HeaderFooter>,
    footer_even: Option<HeaderFooter>,
}

/// A set slot overrides the one an earlier section left (unset slots never clear).
fn merge<T: Clone>(slot: &mut Option<T>, value: &Option<T>) {
    if let Some(v) = value {
        *slot = Some(v.clone());
    }
}

/// Is the block adjacent to `bi` (the one before it, or the one after it, per `after`) a
/// paragraph of the SAME style as the block at `bi`? `w:contextualSpacing` ("Don't add
/// interval between paragraphs of the same style") suppresses this paragraph's space
/// before/after only against such an adjacent same-style paragraph; a table, an image or a
/// different style in between restores the spacing. Two paragraphs with no style carry the
/// same (absent) style — Word's Normal.
fn contextual_adjacent_same_style(body: &DocxBody, bi: usize, after: bool) -> bool {
    let DocxBlock::Paragraph(para) = &body.blocks[bi] else {
        return false;
    };
    let other = if after {
        body.blocks.get(bi + 1)
    } else {
        bi.checked_sub(1).and_then(|i| body.blocks.get(i))
    };
    match other {
        Some(DocxBlock::Paragraph(p)) => p.style_id == para.style_id,
        _ => false,
    }
}

/// The height the paragraph AFTER block `bi` needs for its first line (its spacing before
/// plus one line's pitch) — what "keep with next" reserves below this paragraph. `None`
/// when the next block is not a paragraph (a keep-with-next before a table or an image
/// stays where it is).
fn next_paragraph_first_line_h(body: &DocxBody, bi: usize) -> Option<f32> {
    let DocxBlock::Paragraph(next) = body.blocks.get(bi + 1)? else {
        return None;
    };
    let fs = next
        .runs
        .first()
        .and_then(|r| r.font_size)
        .map(|s| s as f32 / 2.0)
        .unwrap_or(12.0)
        .max(6.0);
    let factor = next
        .properties
        .spacing_line
        .map(|v| v as f32 / 240.0)
        .unwrap_or(1.15);
    let before = next
        .properties
        .spacing_before
        .map(|v| v as f32 * PT_TO_PX / 20.0)
        .unwrap_or(0.0);
    Some(before + fs * factor * PT_TO_PX)
}

/// The section's first/even slots ([`SectionSlots`]) read off the body's blocks.
fn section_slots(body: &DocxBody) -> SectionSlots {
    let mut slots = SectionSlots::default();
    for block in &body.blocks {
        let DocxBlock::Paragraph(p) = block else {
            continue;
        };
        let Some(sp) = &p.section_properties else {
            continue;
        };
        merge(&mut slots.header_first, &sp.header_first);
        merge(&mut slots.header_even, &sp.header_even);
        merge(&mut slots.footer_first, &sp.footer_first);
        merge(&mut slots.footer_even, &sp.footer_even);
    }
    slots
}

/// The section flag the verbatim sectPr carries — `<w:titlePg/>` (a different first page) or
/// `<w:evenAndOddHeaders/>` (even pages differ from odd): exactly the two the headers ops
/// toggle. Absent, or a body whose sectPr was never captured, reads false.
fn sect_flag(body: &DocxBody, tag: &str) -> bool {
    body.raw_sect_pr
        .as_deref()
        .is_some_and(|raw| raw.contains(tag))
}

/// The region a page uses, Word's section rules: the FIRST page takes the first-page region
/// when the section says the first page differs, an EVEN page the even one when even and odd
/// differ, every other page the default. A differing page with no region of its own paints
/// nothing — Word does not fall back to the default there.
fn region_for<'a>(
    page_index: usize,
    first_page_differs: bool,
    even_odd_differ: bool,
    first: Option<&'a HeaderFooter>,
    even: Option<&'a HeaderFooter>,
    default: Option<&'a HeaderFooter>,
) -> Option<&'a HeaderFooter> {
    if page_index == 0 && first_page_differs {
        first
    } else if page_index % 2 == 1 && even_odd_differ {
        even
    } else {
        default
    }
}

// ── Layout Engine ────────────────────────────────────────────────────

/// Layout engine that produces precise page layouts from OOXML document bodies.
pub struct LayoutEngine {
    font_library: FontLibrary,
    // Cache: (text, font_size_pt*100, bold, italic) → width in pt
    width_cache: std::collections::HashMap<(String, u32, bool, bool), f32>,
    /// Per page, the comment anchors mapped to their lines (see [`CommentMark`]). Filled by
    /// every `layout_document` run; the painter reads the page's slice through
    /// [`LayoutEngine::comment_marks`]. Lives on the engine because `LaidOutPage` is a
    /// public struct the edit path clones freely — the marks ride with the engine that
    /// laid the page out, and `render_laid_out_page` fetches exactly that engine.
    comment_marks: Vec<Vec<CommentMark>>,
    /// Per page, the tracked-change segments mapped to their lines (see [`RevisionMark`]) —
    /// the same deal as [`Self::comment_marks`], for the revisions the painter underlines /
    /// strikes through.
    revision_marks: Vec<Vec<RevisionMark>>,
    /// Per page, the computed field results mapped to their lines (see [`FieldResultMark`]) —
    /// the same deal as [`Self::comment_marks`], for the field shading the painter puts
    /// behind a TOC / index / SEQ / PAGE result.
    field_marks: Vec<Vec<FieldResultMark>>,
    /// Per page, the notes area laid out at the page foot (see [`NotesArea`]) — `None` when
    /// the page carries no footnote reference (or the document has no part).
    note_areas: Vec<Option<NotesArea>>,
    /// Per page, the header and footer bands (see [`PageFurniture`]) — empty bands for a
    /// document with no header and no footer, or a page whose section slot is empty.
    furniture: Vec<PageFurniture>,
    /// Per page, the shape tree's laid-out rects (see [`LaidOutShape`]) — the same deal as
    /// [`Self::comment_marks`], one slice per page, filled by every `layout_document` run.
    /// The shape tree parses into `DocxBody::shapes`; here each shape gets its floating rect
    /// beside the floated images (the text wraps around it through the same side-track).
    shapes: Vec<Vec<LaidOutShape>>,
    /// Per page, the charts' laid-out rects (see [`LaidOutChart`]) — the same deal, filled by
    /// every `layout_document` run from `DocxBody::charts` (X-CHART-WIRE): each chart is
    /// rasterized (`wo_chart::render`) among the page's images and registered as a float the
    /// text wraps around.
    charts: Vec<Vec<LaidOutChart>>,
    /// The document's hyphenation policy (R-HYPHENATION) — `Some` when the settings'
    /// `w:autoHyphenation` is on, carrying the CAPS flag; the paragraph line breaker
    /// consults it when a word would overflow its line. Reset from the body's settings
    /// by every `layout_document` run (nothing caches it across layouts).
    hyphenation: Option<crate::hyphenation::Policy>,
}

impl Default for LayoutEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutEngine {
    pub fn new() -> Self {
        Self {
            font_library: FontLibrary::new(),
            width_cache: std::collections::HashMap::new(),
            comment_marks: Vec::new(),
            revision_marks: Vec::new(),
            field_marks: Vec::new(),
            note_areas: Vec::new(),
            furniture: Vec::new(),
            shapes: Vec::new(),
            charts: Vec::new(),
            hyphenation: None,
        }
    }

    /// The comment anchors of page `page_index` (empty for an out-of-range index or a
    /// comment-free document).
    pub fn comment_marks(&self, page_index: usize) -> &[CommentMark] {
        self.comment_marks
            .get(page_index)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// The tracked-change segments of page `page_index` (empty for an out-of-range index or a
    /// revision-free document).
    pub fn revision_marks(&self, page_index: usize) -> &[RevisionMark] {
        self.revision_marks
            .get(page_index)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// The computed field results of page `page_index` (empty for an out-of-range index or a
    /// field-free document).
    pub fn field_marks(&self, page_index: usize) -> &[FieldResultMark] {
        self.field_marks
            .get(page_index)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// The notes area of page `page_index` (`None` for an out-of-range index or a page that
    /// carries no footnote reference).
    pub fn note_area(&self, page_index: usize) -> Option<&NotesArea> {
        self.note_areas.get(page_index).and_then(|a| a.as_ref())
    }

    /// The furniture of page `page_index` (`None` for an out-of-range index): its header and
    /// footer bands, empty when the page's section slot holds no region.
    pub fn furniture(&self, page_index: usize) -> Option<&PageFurniture> {
        self.furniture.get(page_index)
    }

    /// The shape tree's laid-out rects of page `page_index` — empty for an out-of-range index
    /// or a document without shapes. Each [`LaidOutShape`] is one `DocxBody::shapes` entry
    /// positioned beside the floated images, with its Z-order.
    pub fn shapes(&self, page_index: usize) -> &[LaidOutShape] {
        self.shapes
            .get(page_index)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// The charts laid out on page `page_index` (X-CHART-WIRE) — empty for an out-of-range
    /// index or a document without charts. Each [`LaidOutChart`] is one `DocxBody::charts`
    /// entry at its [`chart_rect`], the rect its raster was painted at.
    pub fn charts(&self, page_index: usize) -> &[LaidOutChart] {
        self.charts
            .get(page_index)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn load_font(&mut self, font_data: &[u8]) {
        self.font_library.load_font(font_data);
    }

    /// REPLACE the engine's font library. `LayoutEngine::new()` starts from
    /// `FontLibrary::new()`, which scans the host's font directories, and every advance
    /// (`char_advance` → `best_face_id` → a `SansSerif` query) resolves against whatever that
    /// scan found — so `load_font` alone does NOT make measurement deterministic: a `SansSerif`
    /// query still prefers a system face over the embedded ones. Anything that asserts an exact
    /// layout outcome (a line break, a page boundary, a hyphenation point) has to pin the library
    /// with this instead. The width cache is dropped with it, since every cached width was
    /// measured against the old faces.
    pub fn set_font_library(&mut self, lib: FontLibrary) {
        self.font_library = lib;
        self.width_cache.clear();
    }

    /// Measure text width in points using real font metrics.
    pub fn measure_text_width_pt(
        &mut self,
        text: &str,
        font_size_pt: f32,
        _bold: bool,
        _italic: bool,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let key = (
            text.to_string(),
            (font_size_pt * 100.0).round() as u32,
            _bold,
            _italic,
        );
        if let Some(&w) = self.width_cache.get(&key) {
            return w;
        }
        let width: f32 = text
            .chars()
            .map(|c| self.font_library.char_advance(c, font_size_pt))
            .sum();
        self.width_cache.insert(key, width);
        width
    }

    /// Measure a space width in points.
    pub fn space_width_pt(&self, font_size_pt: f32) -> f32 {
        self.font_library.space_advance(font_size_pt)
    }

    /// Get line height in points for a given font size.
    pub fn line_height_pt(&self, font_size_pt: f32) -> f32 {
        font_size_pt * LINE_HEIGHT_FACTOR
    }

    // ── Document layout ──────────────────────────────────────────────

    /// Layout a document body onto pages.
    pub fn layout_document(
        &mut self,
        body: &DocxBody,
        page_size: &str,
        orientation: &str,
        margin_pt: f32,
    ) -> Vec<LaidOutPage> {
        let (page_w_pt, page_h_pt) = self.page_dimensions_pt(page_size, orientation);
        self.layout_document_sized(
            body,
            PageGeometry {
                w: page_w_pt,
                h: page_h_pt,
                t: margin_pt,
                b: margin_pt,
                l: margin_pt,
                r: margin_pt,
            },
        )
    }

    /// Layout with a FULL per-handle geometry record (points): page width/height and the
    /// four margins independently (DD-PAGE). The per-handle record — `set_page_geometry`
    /// in `lib.rs` — is what a page-setup dialog applies; when no record exists the
    /// legacy `(page_size, orientation, margin_pt)` path above is the whole truth.
    pub fn layout_document_geometry(
        &mut self,
        body: &DocxBody,
        geo: &PageGeometry,
    ) -> Vec<LaidOutPage> {
        self.layout_document_sized(body, *geo)
    }

    /// The shared body of both entries: the page box and content block from the explicit
    /// point geometry (page w/h + the four margins, per side).
    fn layout_document_sized(&mut self, body: &DocxBody, geo: PageGeometry) -> Vec<LaidOutPage> {
        let (page_w_pt, page_h_pt) = (geo.w, geo.h);
        let (margin_top_pt, margin_bottom_pt) = (geo.t, geo.b);
        let (margin_left_pt, margin_right_pt) = (geo.l, geo.r);
        let margin_px = margin_left_pt * PT_TO_PX;
        let content_w_px = (page_w_pt - margin_left_pt - margin_right_pt) * PT_TO_PX;
        let content_h_px = (page_h_pt - margin_top_pt - margin_bottom_pt) * PT_TO_PX;

        // R-HYPHENATION: the document's hyphenation switches, read from the settings
        // EVERY layout (the typed pair is the one truth — `set-hyphenation` wrote it).
        // Off (None) is Word's default: words move whole, never broken.
        self.hyphenation = crate::hyphenation::policy(body.settings.as_ref());

        let pl = PageLayout {
            width_px: (page_w_pt * PT_TO_PX).round() as u32,
            height_px: (page_h_pt * PT_TO_PX).round() as u32,
            margin_px,
            content_x: margin_px,
            content_y: margin_top_pt * PT_TO_PX,
            content_width: content_w_px.max(100.0),
            content_height: content_h_px.max(100.0),
        };

        let max_content_y = pl.content_y + pl.content_height;

        // DD-COLUMNS: the section's column setup (`w:cols`), read from the body every
        // layout (the raw sectPr is the one truth — nothing caches it). `num` columns
        // of `col_widths_px` each, `col_gap_px` apart, optionally with a divider line.
        // Equal widths fill the content box; explicit `w:col` widths (what Word writes
        // for non-equal columns, and what the Columns dialog's Width field applies)
        // pack from the left edge at the size they carry. Body TEXT flows column-wise
        // (down column 1, then column 2, …); tables and images keep the full-width
        // flow (a columned section with either is laid out at the page's content box —
        // the honest limit of this flow, never claimed otherwise).
        let cols_cfg = body.cols_tw();
        let col_num = cols_cfg.num.max(1) as usize;
        let col_gap_px = cols_cfg.space.max(0) as f32 / 20.0 * PT_TO_PX;
        let col_widths_px: Vec<f32> = match cols_cfg.width {
            Some(w) if col_num > 1 => {
                vec![(w as f32 / 20.0 * PT_TO_PX).max(36.0); col_num]
            }
            _ if col_num > 1 => {
                let each = (pl.content_width - (col_num - 1) as f32 * col_gap_px) / col_num as f32;
                vec![each.max(60.0); col_num]
            }
            _ => Vec::new(), // one column: no flow, no divider band
        };
        let page_cols = (col_num > 1).then(|| PageCols {
            num: col_num as u32,
            widths_px: col_widths_px.clone(),
            gap_px: col_gap_px,
            sep: cols_cfg.sep,
        });
        // The column the body text flows down right now (0-based; 0 = the content box's
        // left edge). The paragraph branch below advances it when a column fills and
        // resets it at every page break.
        let mut col = 0usize;
        let col_x = |i: usize| -> f32 {
            match &page_cols {
                Some(c) => c.col_x(pl.content_x, i as u32),
                None => pl.content_x,
            }
        };
        let col_w = |i: usize| -> f32 {
            match &page_cols {
                Some(c) => c.widths_px.get(i).copied().unwrap_or(pl.content_width),
                None => pl.content_width,
            }
        };

        let mut pages: Vec<LaidOutPage> = Vec::new();
        let mut page = LaidOutPage {
            layout: pl.clone(),
            paragraphs: Vec::new(),
            images: Vec::new(),
            cols: page_cols.clone(),
        };
        // The page's comment anchors, flushed alongside `page` at every page break below and
        // parked on the engine at the end (`comment_marks`, one slice per page).
        let mut page_marks: Vec<CommentMark> = Vec::new();
        let mut pages_marks: Vec<Vec<CommentMark>> = Vec::new();
        // The page's tracked-change segments, flushed exactly alongside `page_marks`.
        let mut page_revs: Vec<RevisionMark> = Vec::new();
        let mut pages_revs: Vec<Vec<RevisionMark>> = Vec::new();
        // The page's computed field results, flushed exactly alongside `page_marks`.
        let mut page_fields: Vec<FieldResultMark> = Vec::new();
        let mut pages_fields: Vec<Vec<FieldResultMark>> = Vec::new();
        // The part's notes, parsed once per layout run (`id → note text`), and the pages'
        // notes areas built from it at every flush below.
        let note_texts = footnote_note_texts(body.footnotes_raw.as_deref().unwrap_or(""));
        let mut pages_notes: Vec<Option<NotesArea>> = Vec::new();
        // The page's laid-out shapes (the shape tree), flushed exactly alongside `page_marks`.
        let mut page_shapes: Vec<LaidOutShape> = Vec::new();
        let mut pages_shapes: Vec<Vec<LaidOutShape>> = Vec::new();
        // The page's laid-out charts (X-CHART-WIRE), flushed exactly alongside the shapes.
        let mut page_charts: Vec<LaidOutChart> = Vec::new();
        let mut pages_charts: Vec<Vec<LaidOutChart>> = Vec::new();
        let mut cursor_y = pl.content_y;

        //list counter: reset when level or num_id changes
        let mut prev_num_id: Option<u32> = None;
        let mut prev_ilvl: Option<u8> = None;
        let mut list_counters: [u32; 9] = [0; 9];

        // Float layout state: the floating rects text wraps around right now. A floated
        // `DocxBlock::Image` pushes its rect when it is laid out, each subsequent paragraph's
        // `layout_paragraph` narrows its wrapping lines over the rect's vertical band, and a
        // paragraph below the rect's bottom stops narrowing (floats never carry past their
        // band — the `square` wrap the shapes family's controls name).
        let mut active_floats: Vec<LaidOutFloat> = Vec::new();

        // Shape tree pre-pass: every `DocxShape` is anchored (wp:anchor) — place it at its
        // float's side and offsets over the content box (`shape_rect`, the placement rule the
        // draw-select hit-test shares), register it in the SAME side-track the floated images
        // use so the body text wraps around its rect too, and rasterize it to a PNG among the
        // page's images: the shape APPEARS on the page, painted behind the text (the painter
        // draws the images first), z-ordered by the tree. Shapes are floating, so they never
        // advance the cursor.
        {
            for (zi, shape) in body.shapes.iter().enumerate() {
                let (sh_x, sh_y, sh_w_px, sh_h_px) = shape_rect(shape, &pl, pl.content_y);
                if sh_w_px <= 0.0 || sh_h_px <= 0.0 {
                    continue;
                }
                let align = shape
                    .float
                    .as_ref()
                    .map(|f| f.align.as_str())
                    .unwrap_or("left");
                // Wrap resolve (SHAPES-MODEL x SHAPES-HOST-WRAP): the floated images' single
                // side-track became `active_floats` — the shape registers there too, so the
                // body text wraps around its rect like around a `square`-wrap float.
                active_floats.push(LaidOutFloat {
                    align: align.to_string(),
                    x: sh_x,
                    y: sh_y,
                    width: sh_w_px,
                    height: sh_h_px,
                    wrap_mode: "square".to_string(),
                });
                // The raster (geometry + selection ring + text, `canvas_bridge`): a real PNG
                // at the shape's rect among the images the painter draws behind the text. A
                // shape without one would be an invisible selection target — never painted.
                let raster = crate::canvas_bridge::rasterize_shape_png(
                    shape,
                    sh_w_px.round() as u32,
                    sh_h_px.round() as u32,
                );
                if !raster.is_empty() {
                    page.images.push(LaidOutImage {
                        bytes: raster,
                        x: sh_x,
                        y: sh_y,
                        width: sh_w_px,
                        height: sh_h_px,
                        width_emu: shape.width_emu,
                        height_emu: shape.height_emu,
                        float: None,
                    });
                }
                page_shapes.push(LaidOutShape {
                    shape_type: shape.shape_type.clone(),
                    x: sh_x,
                    y: sh_y,
                    width: sh_w_px,
                    height: sh_h_px,
                    z: zi as u32,
                    selected: shape.selected,
                    text: shape
                        .text
                        .iter()
                        .flat_map(|p| p.runs.iter().map(|r| r.text.as_str()))
                        .collect::<Vec<_>>()
                        .join(" "),
                    width_emu: shape.width_emu,
                    height_emu: shape.height_emu,
                });
            }
        }

        // Chart pre-pass (X-CHART-WIRE): every `DocxChart` is a document float — placed by
        // [`chart_rects`] over the content box (the first chart at the content top, each
        // next one below the previous — the same rule the `select_chart_at` hit-test shares,
        // so a click can never select a rect the page does not show), registered in the
        // floats side-track so the body text wraps around its rect at the chart's wrap mode,
        // and PAINTED: `wo_chart::render` rasterizes it to a PNG among the page's images
        // (the painter draws images first, behind the text). Charts float, so they never
        // advance the cursor. Like the shape tree, they anchor to the first page's content
        // box — the pre-pass runs once, before the block loop.
        for (ci, (cx, cy, cw_px, ch_px)) in chart_rects(&body.charts, &pl).into_iter().enumerate() {
            let chart = &body.charts[ci];
            if cw_px <= 0.0 || ch_px <= 0.0 {
                continue;
            }
            let align = chart
                .float
                .as_ref()
                .map(|f| f.align.as_str())
                .unwrap_or("left");
            active_floats.push(LaidOutFloat {
                align: align.to_string(),
                x: cx,
                y: cy,
                width: cw_px,
                height: ch_px,
                wrap_mode: chart.wrap_mode.clone(),
            });
            let raster = crate::canvas_bridge::rasterize_chart_png(
                chart,
                cw_px.round() as u32,
                ch_px.round() as u32,
            );
            if !raster.is_empty() {
                page.images.push(LaidOutImage {
                    bytes: raster,
                    x: cx,
                    y: cy,
                    width: cw_px,
                    height: ch_px,
                    width_emu: chart.width_emu,
                    height_emu: chart.height_emu,
                    float: None,
                });
            }
            page_charts.push(LaidOutChart {
                index: ci,
                x: cx,
                y: cy,
                width: cw_px,
                height: ch_px,
                selected: chart.selected,
                title: chart.title.clone(),
                chart_type: chart.chart_type.clone(),
                width_emu: chart.width_emu,
                height_emu: chart.height_emu,
            });
        }

        for (bi, block) in body.blocks.iter().enumerate() {
            match block {
                DocxBlock::Paragraph(para) => {
                    // Page break
                    if para.properties.page_break_before && cursor_y > pl.content_y + 5.0 {
                        pages_notes.push(notes_area_for(body, &note_texts, &page));
                        pages.push(LaidOutPage {
                            layout: pl.clone(),
                            paragraphs: std::mem::take(&mut page.paragraphs),
                            images: std::mem::take(&mut page.images),
                            cols: page_cols.clone(),
                        });
                        pages_marks.push(std::mem::take(&mut page_marks));
                        pages_shapes.push(std::mem::take(&mut page_shapes));
                        pages_charts.push(std::mem::take(&mut page_charts));
                        pages_revs.push(std::mem::take(&mut page_revs));
                        pages_fields.push(std::mem::take(&mut page_fields));
                        cursor_y = pl.content_y;
                        // A page break starts a fresh page: column 1.
                        col = 0;
                        // Floats never cross pages.
                        active_floats.clear();
                    }

                    // Spacing before — suppressed when this paragraph asks for it and the
                    // previous block is a paragraph of the SAME style (`w:contextualSpacing`,
                    // the dialog's "Don't add interval between paragraphs of the same style").
                    let contextual_prev = para.properties.contextual_spacing
                        && contextual_adjacent_same_style(body, bi, false);
                    cursor_y += if contextual_prev {
                        0.0
                    } else {
                        para.properties
                            .spacing_before
                            .map(|v| v as f32 * PT_TO_PX / 20.0)
                            .unwrap_or(0.0)
                    };

                    let default_fs = para
                        .runs
                        .first()
                        .and_then(|r| r.font_size)
                        .map(|s| s as f32 / 2.0)
                        .unwrap_or(12.0)
                        .max(6.0);
                    let spacing_line_factor = para
                        .properties
                        .spacing_line
                        .map(|v| v as f32 / 240.0)
                        .unwrap_or(1.15);
                    // The line rule (`w:spacing/@w:lineRule`) turns the raw `w:line` value
                    // into the line pitch: `auto` reads it in 240ths (a factor), `exact` and
                    // `atLeast` read it in twips — exact fixes the pitch, atLeast floors it.
                    let line_h_pt = match para.properties.spacing_line_rule {
                        Some(LineSpacingRule::Exact) => para
                            .properties
                            .spacing_line
                            .map(|v| v as f32 / 20.0)
                            .unwrap_or(default_fs * spacing_line_factor),
                        Some(LineSpacingRule::AtLeast) => para
                            .properties
                            .spacing_line
                            .map(|v| (v as f32 / 20.0).max(default_fs * spacing_line_factor))
                            .unwrap_or(default_fs * spacing_line_factor),
                        _ => default_fs * spacing_line_factor,
                    };

                    // Check if we've passed any floats (clear them when cursor goes below —
                    // a rect whose bottom sits above the current line wraps no further line).
                    active_floats.retain(|f| cursor_y < f.bottom());

                    // Check if this is a list paragraph
                    let is_list = para.properties.num_id.is_some();
                    let num_id = para.properties.num_id;
                    let ilvl = para.properties.ilvl.unwrap_or(0);

                    // DD-LIST: the paragraph's OWN numbering definition drives the list when
                    // the document carries one — numFmt/lvlText/start/isLgl spell the marker,
                    // w:ind places the marker (left − hanging) and the text (left). A list
                    // with no definition keeps the legacy synthesis below byte-for-byte
                    // (`legacy_level` mirrors it exactly: 1=•◦▪ bullet, 2=decimal "%1.",
                    // 3=task ☐, 18 pt + 18 pt per level with an 18 pt hanging).
                    let num_level = num_id
                        .and_then(|nid| {
                            crate::list_settings::resolved_level(body.numbering.as_ref(), nid, ilvl)
                        })
                        .or_else(|| {
                            num_id.and_then(|nid| crate::list_settings::legacy_level(nid, ilvl))
                        });
                    // The counter fmts spell numbers; bullet/none render the glyph only.
                    let counter_fmt = num_level
                        .as_ref()
                        .map(|l| {
                            if l.is_lgl {
                                "decimal"
                            } else {
                                l.num_fmt.as_deref().unwrap_or("decimal")
                            }
                        })
                        .filter(|f| *f != "bullet" && *f != "none")
                        .map(String::from);

                    // The floats are passed straight to `layout_paragraph`; per line it narrows
                    // only over each rect's vertical band (so lines below a float resume the
                    // full content width). The paragraph's own width is the full content width.
                    let (laid_paras, para_h, indent_left_px, indent_first_px, max_row_w) =
                        if is_list {
                            // List paragraph. Geometry comes from the level's `w:ind` when the
                            // definition carries one — text at `w:left`, marker at
                            // `w:left − w:hanging` (a `w:firstLine` level rides its line
                            // indent). No ind on the level → the legacy geometry:
                            // text_left = 18 pt + 18 pt * ilvl (0.25" + 0.25" per level),
                            // marker 18 pt * ilvl.
                            let (list_indent_pt, marker_indent_pt, level_start) = num_level
                                .as_ref()
                                .map(|l| {
                                    let left = l.indent_left.unwrap_or(360 + 360 * ilvl as i32)
                                        as f32
                                        / 20.0;
                                    let marker = match (l.indent_hanging, l.indent_first_line) {
                                        (Some(h), _) => (left - h as f32 / 20.0).max(0.0),
                                        (_, Some(_)) => left,
                                        _ => left - 18.0,
                                    };
                                    (left, marker, l.start)
                                })
                                .unwrap_or((18.0 + 18.0 * ilvl as f32, 18.0 * ilvl as f32, 1));
                            let list_indent_px = list_indent_pt * PT_TO_PX;

                            // Generate list marker. Counter formats (decimal, lowerLetter,
                            // roman, …) run the per-level counter — seeded with the level's
                            // `w:start` when the list (or a shallower level) begins, +1 while
                            // it continues; bullets / `none` render the glyph alone.
                            let level = ilvl as usize;
                            let marker: Option<String> =
                                match (counter_fmt.as_deref(), num_level.as_ref()) {
                                    (Some(fmt), Some(lvl)) if level < list_counters.len() => {
                                        // Reset counters when changing list or moving to a shallower
                                        // level (this level and the deeper ones start over).
                                        if let (Some(prev_nid), Some(prev_lvl)) =
                                            (prev_num_id, prev_ilvl)
                                        {
                                            if prev_nid != num_id.unwrap_or(0) || prev_lvl > ilvl {
                                                for item in list_counters.iter_mut().skip(level) {
                                                    *item = 0;
                                                }
                                            }
                                            // prev_lvl < ilvl: going deeper, no reset;
                                            // prev_lvl == ilvl: continuing at the same level.
                                        }
                                        list_counters[level] = if list_counters[level] == 0 {
                                            level_start.max(1)
                                        } else {
                                            list_counters[level] + 1
                                        };
                                        crate::list_settings::marker_text(
                                            lvl,
                                            &list_counters,
                                            level,
                                        )
                                        .or_else(|| {
                                            Some(crate::list_settings::format_counter(
                                                list_counters[level].max(1),
                                                fmt,
                                            ))
                                        })
                                    }
                                    (_, lvl) => lvl.and_then(|l| {
                                        crate::list_settings::marker_text(l, &list_counters, level)
                                    }),
                                };
                            let marker = marker.unwrap_or_default();

                            // Update previous list state
                            prev_num_id = num_id;
                            prev_ilvl = Some(ilvl);

                            // Layout with list indent
                            // For list paragraphs, all lines start at list_indent_px from content_x
                            // (plus a `w:firstLine` level's first-line offset), and the marker is
                            // drawn separately at content_x + marker_indent_px.
                            let first_line_px = num_level
                                .as_ref()
                                .and_then(|l| l.indent_first_line)
                                .map(|f| f as f32 * PT_TO_PX / 20.0)
                                .unwrap_or(0.0);
                            // DD-COLUMNS: the list flows in the CURRENT column — its text
                            // block is the column's width minus the level's indent, its x
                            // the column's left edge plus the indent (marker included).
                            let max_row_w = (col_w(col) - list_indent_px).max(0.0);
                            let (mut laid_paras, para_h) = self.layout_paragraph(
                                para,
                                BlockPath::BodyBlock(bi),
                                cursor_y,
                                col_x(col) + list_indent_px,
                                first_line_px,
                                max_row_w,
                                max_content_y,
                                default_fs,
                                line_h_pt,
                                &active_floats,
                            );

                            // Add list marker info to the paragraph (`none` numFmt draws no
                            // marker — the empty string stays unset). The marker is drawn at
                            // the column's left edge + marker_indent_px.
                            let marker_x = col_x(col) + marker_indent_pt * PT_TO_PX;
                            for p in &mut laid_paras {
                                if marker.is_empty() {
                                    p.list_marker = None;
                                } else {
                                    p.list_marker = Some(marker.to_string());
                                    p.marker_x = marker_x;
                                    p.marker_font_size_pt = default_fs;
                                }
                            }

                            (
                                laid_paras,
                                para_h,
                                list_indent_px,
                                if first_line_px > 0.0 {
                                    list_indent_px + first_line_px
                                } else {
                                    list_indent_px
                                },
                                max_row_w,
                            )
                        } else {
                            // Non-list paragraph: reset counters when moving to non-list from list
                            if prev_num_id.is_some() {
                                prev_num_id = None;
                                prev_ilvl = None;
                                list_counters = [0; 9];
                            }

                            let indent_left = para
                                .properties
                                .indent_left
                                .map(|v| v as f32 * PT_TO_PX / 20.0)
                                .unwrap_or(0.0);
                            // The special indent: `w:hanging` (first line LEFT of the body
                            // lines) wins over `w:firstLine` when a document carries both —
                            // laid out as a negative first-line offset.
                            let indent_first = if let Some(h) = para.properties.indent_hanging {
                                Some(-(h as f32) * PT_TO_PX / 20.0)
                            } else {
                                para.properties
                                    .indent_first_line
                                    .map(|v| v as f32 * PT_TO_PX / 20.0)
                            };
                            // The right indent shrinks the text block: every line stops
                            // `w:right` short of the content box's right edge.
                            let indent_right = para
                                .properties
                                .indent_right
                                .map(|v| v as f32 * PT_TO_PX / 20.0)
                                .unwrap_or(0.0);

                            // already px (twips / 20 = pt, × PT_TO_PX) — never scale again
                            let indent_left_px = indent_left;
                            let indent_first_px = indent_first.unwrap_or(0.0);
                            // DD-COLUMNS: the paragraph flows in the CURRENT column — the
                            // text block is the column's width minus the indents, its x the
                            // column's left edge plus the left indent.
                            let max_row_w = (col_w(col) - indent_left_px - indent_right).max(0.0);

                            let (laid_paras, para_h) = self.layout_paragraph(
                                para,
                                BlockPath::BodyBlock(bi),
                                cursor_y,
                                col_x(col) + indent_left_px,
                                indent_first_px,
                                max_row_w,
                                max_content_y,
                                default_fs,
                                line_h_pt,
                                &active_floats,
                            );

                            (
                                laid_paras,
                                para_h,
                                indent_left_px,
                                indent_first_px,
                                max_row_w,
                            )
                        };

                    // Check if paragraph fits on current page. `keep_next` adds "and the
                    // next paragraph's first line still fits below it": a paragraph with
                    // keep-with-next is never the LAST thing on a page. `keep_lines` and
                    // widow control hold by construction — the engine never splits a body
                    // paragraph across pages (an overflowing paragraph moves whole, the
                    // flush below), so its lines are always together (≥2 at a break).
                    let overflows =
                        cursor_y + para_h > max_content_y && cursor_y > pl.content_y + 5.0;
                    let breaks_next = para.properties.keep_next
                        && cursor_y > pl.content_y + 5.0
                        && next_paragraph_first_line_h(body, bi)
                            .is_some_and(|h| cursor_y + para_h + h > max_content_y);
                    if overflows || breaks_next {
                        // DD-COLUMNS: the column is full — the flow moves to the NEXT
                        // column of the same page when one is left (down column 1, then
                        // column 2, …), and breaks the page only after the LAST column.
                        if col + 1 < col_num {
                            col += 1;
                            cursor_y = pl.content_y;
                            // A float belongs to the band it was laid in — the next
                            // column's text wraps around nothing of it.
                            active_floats.clear();
                        } else {
                            pages_notes.push(notes_area_for(body, &note_texts, &page));
                            pages.push(LaidOutPage {
                                layout: pl.clone(),
                                paragraphs: std::mem::take(&mut page.paragraphs),
                                images: std::mem::take(&mut page.images),
                                cols: page_cols.clone(),
                            });
                            pages_marks.push(std::mem::take(&mut page_marks));
                            pages_shapes.push(std::mem::take(&mut page_shapes));
                            pages_charts.push(std::mem::take(&mut page_charts));
                            pages_revs.push(std::mem::take(&mut page_revs));
                            pages_fields.push(std::mem::take(&mut page_fields));
                            cursor_y = pl.content_y;
                            col = 0;
                            // Floats never cross pages.
                            active_floats.clear();
                        }
                        let (mut relaid, _) = self.layout_paragraph(
                            para,
                            BlockPath::BodyBlock(bi),
                            cursor_y,
                            col_x(col) + indent_left_px,
                            indent_first_px,
                            max_row_w,
                            max_content_y,
                            default_fs,
                            line_h_pt,
                            &active_floats,
                        );
                        // Add list marker info if this is a list paragraph
                        if is_list {
                            for p in &mut relaid {
                                p.list_marker =
                                    laid_paras.first().and_then(|lp| lp.list_marker.clone());
                                p.marker_x = laid_paras
                                    .first()
                                    .map(|lp| lp.marker_x)
                                    .unwrap_or(col_x(col));
                                p.marker_font_size_pt = laid_paras
                                    .first()
                                    .map(|lp| lp.marker_font_size_pt)
                                    .unwrap_or(default_fs);
                            }
                        }
                        if let Some(p) = relaid.first() {
                            cursor_y = p.y + p.height;
                        }
                        page_marks.append(&mut comment_marks_for(para, &relaid));
                        page_revs.extend(revision_marks_for(&self.font_library, para, &relaid));
                        page_fields.extend(field_marks_for(&self.font_library, para, &relaid));
                        page.paragraphs.extend(relaid);
                    } else {
                        if let Some(p) = laid_paras.first() {
                            cursor_y = p.y + p.height;
                        } else {
                            cursor_y += line_h_pt * PT_TO_PX;
                        }
                        page_marks.append(&mut comment_marks_for(para, &laid_paras));
                        page_revs.extend(revision_marks_for(&self.font_library, para, &laid_paras));
                        page_fields.extend(field_marks_for(&self.font_library, para, &laid_paras));
                        page.paragraphs.extend(laid_paras);
                    }

                    // Spacing after — suppressed the same way against a following
                    // same-style paragraph when this one asks for it.
                    let contextual_next = para.properties.contextual_spacing
                        && contextual_adjacent_same_style(body, bi, true);
                    cursor_y += if contextual_next {
                        0.0
                    } else {
                        para.properties
                            .spacing_after
                            .map(|v| v as f32 * PT_TO_PX / 20.0)
                            .unwrap_or(0.0)
                    };
                    cursor_y += default_fs * PT_TO_PX * 0.3;
                    // Inline pictures of this paragraph (image-bearing runs), after its text.
                    self.place_inline_images(
                        para,
                        body,
                        &pl,
                        &mut page,
                        &mut cursor_y,
                        max_content_y,
                    );
                }
                DocxBlock::Table(table) => {
                    if cursor_y > max_content_y - 20.0 {
                        pages_notes.push(notes_area_for(body, &note_texts, &page));
                        pages.push(LaidOutPage {
                            layout: pl.clone(),
                            paragraphs: std::mem::take(&mut page.paragraphs),
                            images: std::mem::take(&mut page.images),
                            cols: page_cols.clone(),
                        });
                        pages_marks.push(std::mem::take(&mut page_marks));
                        pages_shapes.push(std::mem::take(&mut page_shapes));
                        pages_charts.push(std::mem::take(&mut page_charts));
                        pages_revs.push(std::mem::take(&mut page_revs));
                        pages_fields.push(std::mem::take(&mut page_fields));
                        cursor_y = pl.content_y;
                    }

                    let table_w = table
                        .properties
                        .width
                        .map(|w| w as f32 * PT_TO_PX / 20.0)
                        .unwrap_or(pl.content_width);
                    let col_count = table
                        .rows
                        .first()
                        .map(|r| r.cells.len())
                        .unwrap_or(1)
                        .max(1);
                    let col_w = table_w / col_count as f32;
                    let table_indent = table
                        .properties
                        .indent
                        .map(|i| i as f32 * PT_TO_PX / 20.0)
                        .unwrap_or(0.0)
                        + pl.content_x;

                    for (ri, row) in table.rows.iter().enumerate() {
                        let row_h_pt = row.height.map(|h| h as f32).unwrap_or(24.0);
                        let row_h_px = row_h_pt * PT_TO_PX;

                        if cursor_y + row_h_px > max_content_y {
                            pages_notes.push(notes_area_for(body, &note_texts, &page));
                            pages.push(LaidOutPage {
                                layout: pl.clone(),
                                paragraphs: std::mem::take(&mut page.paragraphs),
                                images: std::mem::take(&mut page.images),
                                cols: page_cols.clone(),
                            });
                            pages_marks.push(std::mem::take(&mut page_marks));
                            pages_shapes.push(std::mem::take(&mut page_shapes));
                            pages_charts.push(std::mem::take(&mut page_charts));
                            pages_revs.push(std::mem::take(&mut page_revs));
                            pages_fields.push(std::mem::take(&mut page_fields));
                            cursor_y = pl.content_y;
                        }

                        for (ci, cell) in row.cells.iter().enumerate() {
                            let cell_x = table_indent + ci as f32 * col_w;
                            for (pi, cp) in cell.paragraphs.iter().enumerate() {
                                let cf = cp
                                    .runs
                                    .first()
                                    .and_then(|r| r.font_size)
                                    .map(|s| s as f32 / 2.0)
                                    .unwrap_or(11.0);
                                let cell_max_w = col_w - 8.0;
                                let (cl, _) = self.layout_paragraph(
                                    cp,
                                    BlockPath::TableCell {
                                        table: bi,
                                        row: ri,
                                        cell: ci,
                                        para: pi,
                                    },
                                    cursor_y,
                                    cell_x,
                                    0.0,
                                    cell_max_w,
                                    cursor_y + row_h_px,
                                    cf,
                                    cf * 1.15,
                                    &[], // a table cell's own column is already its bounds
                                );
                                page_marks.append(&mut comment_marks_for(cp, &cl));
                                page_revs.extend(revision_marks_for(&self.font_library, cp, &cl));
                                page_fields.extend(field_marks_for(&self.font_library, cp, &cl));
                                page.paragraphs.extend(cl);
                            }
                        }
                        cursor_y += row_h_px;
                    }
                    cursor_y += 12.0 * PT_TO_PX;
                }
                DocxBlock::Image(image) => {
                    // Image rendering for DM-7
                    // Convert EMUs to pixels: emu / 12700 * PT_TO_PX
                    // where 12700 EMUs = 1 point, PT_TO_PX = 96/72 = 4/3
                    let emu_to_px = PT_TO_PX / 12700.0;
                    let img_w_px = image.width_emu as f32 * emu_to_px;
                    let img_h_px = image.height_emu as f32 * emu_to_px;

                    // Check if this is a floated image
                    if let Some(ref float) = image.float {
                        // Floating image: position at the appropriate margin. A `left` float
                        // anchors at the content box's left edge, a `right` float at the right
                        // edge; the rect it occupies joins the line breaker's wrap set
                        // (`active_floats`) so following paragraphs' lines narrow exactly over
                        // its vertical band.
                        let x = if float.align == "left" {
                            pl.content_x
                        } else {
                            pl.content_x + pl.content_width - img_w_px
                        };

                        // Check if image fits on current page
                        if cursor_y + img_h_px > max_content_y && cursor_y > pl.content_y + 5.0 {
                            // Flush current page and start a new one
                            pages_notes.push(notes_area_for(body, &note_texts, &page));
                            pages.push(LaidOutPage {
                                layout: pl.clone(),
                                paragraphs: std::mem::take(&mut page.paragraphs),
                                images: std::mem::take(&mut page.images),
                                cols: page_cols.clone(),
                            });
                            pages_marks.push(std::mem::take(&mut page_marks));
                            pages_shapes.push(std::mem::take(&mut page_shapes));
                            pages_charts.push(std::mem::take(&mut page_charts));
                            pages_revs.push(std::mem::take(&mut page_revs));
                            pages_fields.push(std::mem::take(&mut page_fields));
                            cursor_y = pl.content_y;
                            // Clear floats when moving to a new page (floats don't cross pages)
                            active_floats.clear();
                        }

                        // Create laid-out float image
                        let laid_out_image = LaidOutImage {
                            bytes: image.bytes.clone(),
                            x,
                            y: cursor_y,
                            width: img_w_px,
                            height: img_h_px,
                            width_emu: image.width_emu,
                            height_emu: image.height_emu,
                            float: Some(LaidOutImageFloat {
                                align: float.align.clone(),
                                content_left: pl.content_x,
                                content_right: pl.content_x + pl.content_width,
                            }),
                        };
                        page.images.push(laid_out_image);

                        // Update float state for text wrapping: the rect wraps the lines whose
                        // boxes overlap its band, at the model's wrap mode. For floats, we
                        // don't advance the cursor vertically (text will flow beside the float).
                        active_floats.push(LaidOutFloat {
                            align: float.align.clone(),
                            x,
                            y: cursor_y,
                            width: img_w_px,
                            height: img_h_px,
                            wrap_mode: image.wrap_mode.clone(),
                        });
                    } else {
                        // Inline image: normal flow
                        // Check if image fits on current page
                        if cursor_y + img_h_px > max_content_y && cursor_y > pl.content_y + 5.0 {
                            pages_notes.push(notes_area_for(body, &note_texts, &page));
                            pages.push(LaidOutPage {
                                layout: pl.clone(),
                                paragraphs: std::mem::take(&mut page.paragraphs),
                                images: std::mem::take(&mut page.images),
                                cols: page_cols.clone(),
                            });
                            pages_marks.push(std::mem::take(&mut page_marks));
                            pages_shapes.push(std::mem::take(&mut page_shapes));
                            pages_charts.push(std::mem::take(&mut page_charts));
                            pages_revs.push(std::mem::take(&mut page_revs));
                            pages_fields.push(std::mem::take(&mut page_fields));
                            cursor_y = pl.content_y;
                        }

                        // Create laid-out image and add to current page
                        let laid_out_image = LaidOutImage {
                            bytes: image.bytes.clone(),
                            x: pl.content_x,
                            y: cursor_y,
                            width: img_w_px,
                            height: img_h_px,
                            width_emu: image.width_emu,
                            height_emu: image.height_emu,
                            float: None,
                        };
                        page.images.push(laid_out_image);

                        // Advance cursor
                        cursor_y += img_h_px;
                    }
                }
            }
        }
        // DD-COLUMNS: Word balances the columns of a section that FITS ONE PAGE — the
        // newspaper layout's "the text spreads evenly across the columns" (six short
        // paragraphs over three columns land 2-2-2, not 6-0-0). The flow above filled
        // column 1 to the page bottom first; when everything made the FIRST page, the
        // laid paragraphs (and their marks) re-slot evenly by height, each run keeping
        // its vertical rhythm (a uniform shift: every column's items start at the
        // content edge either way). A section that spans pages does not balance (pages
        // before the last are full — exactly Word), and neither do pages carrying
        // tables, images, shading or borders — a re-slot would misplace what paints
        // from the content box.
        if let Some(c) = page.cols.clone() {
            if pages.is_empty() && !page.paragraphs.is_empty() {
                balance_columns(
                    &mut page,
                    &mut page_marks,
                    &mut page_revs,
                    &mut page_fields,
                    body,
                    &self.font_library,
                    &c,
                    &pl,
                );
            }
        }
        pages_marks.push(page_marks);
        self.comment_marks = pages_marks;
        pages_revs.push(page_revs);
        self.revision_marks = pages_revs;
        pages_fields.push(page_fields);
        self.field_marks = pages_fields;
        pages_notes.push(notes_area_for(body, &note_texts, &page));
        self.note_areas = pages_notes;
        pages_shapes.push(page_shapes);
        self.shapes = pages_shapes;
        pages_charts.push(page_charts);
        self.charts = pages_charts;
        pages.push(page);
        // The pages' furniture: the header band above and the footer band below the content
        // box, the region each page's number and the section's flags pick (first / even / odd).
        let slots = section_slots(body);
        let first_page_differs = sect_flag(body, "<w:titlePg");
        let even_odd_differ = sect_flag(body, "<w:evenAndOddHeaders");
        let mut furniture = Vec::with_capacity(pages.len());
        for (i, p) in pages.iter().enumerate() {
            furniture.push(self.furniture_for(
                body,
                &slots,
                first_page_differs,
                even_odd_differ,
                i,
                &p.layout,
            ));
        }
        self.furniture = furniture;
        pages
    }

    /// One page's furniture ([`PageFurniture`]): the header region the page's number and the
    /// section's flags pick, laid out in the band above the content box, and the footer region
    /// in the band below it. Both bands hold only what the model's region carries — a page
    /// whose slot is empty paints nothing there, exactly Word (which does not fall back to the
    /// default for a differing page).
    fn furniture_for(
        &mut self,
        body: &DocxBody,
        slots: &SectionSlots,
        first_page_differs: bool,
        even_odd_differ: bool,
        page_index: usize,
        pl: &PageLayout,
    ) -> PageFurniture {
        let header = region_for(
            page_index,
            first_page_differs,
            even_odd_differ,
            slots.header_first.as_ref(),
            slots.header_even.as_ref(),
            body.header.as_ref(),
        )
        .map(|region| self.layout_band(region, pl, true))
        .unwrap_or_default();
        let footer = region_for(
            page_index,
            first_page_differs,
            even_odd_differ,
            slots.footer_first.as_ref(),
            slots.footer_even.as_ref(),
            body.footer.as_ref(),
        )
        .map(|region| self.layout_band(region, pl, false))
        .unwrap_or_default();
        PageFurniture { header, footer }
    }

    /// Lay out one furniture region's paragraphs into a band: the header's from Word's header
    /// distance down (stopping at the content box's top — Word grows the top margin there, the
    /// renderer keeps the body where the layout put it), the footer's bottom-anchored at Word's
    /// footer distance (laid out from 0, then shifted so its last line's box ends there). The
    /// paragraphs lay out exactly as the body's do — the content box's width and x, the same
    /// font metrics — but they carry no edit path: nothing in the band is body flow, so the
    /// cursor, the hit-test and the selection never reach them.
    fn layout_band(
        &mut self,
        region: &HeaderFooter,
        pl: &PageLayout,
        header: bool,
    ) -> Vec<LaidOutParagraph> {
        let mut out: Vec<LaidOutParagraph> = Vec::new();
        let mut y = if header { HEADER_DIST_PX } else { 0.0 };
        for block in &region.blocks {
            let DocxBlock::Paragraph(para) = block else {
                continue;
            };
            let default_fs = para
                .runs
                .first()
                .and_then(|r| r.font_size)
                .map(|s| s as f32 / 2.0)
                .unwrap_or(12.0)
                .max(6.0);
            let line_h_pt = default_fs
                * para
                    .properties
                    .spacing_line
                    .map(|v| v as f32 / 240.0)
                    .unwrap_or(1.15);
            let (laid, h) = self.layout_paragraph(
                para,
                BlockPath::default(),
                y,
                pl.content_x,
                0.0,
                pl.content_width,
                if header {
                    pl.content_y
                } else {
                    pl.height_px as f32
                },
                default_fs,
                line_h_pt,
                &[], // a header/footer band never wraps around a body float
            );
            y += h;
            out.extend(laid);
        }
        if !header {
            // Bottom-anchor the footer: its last line's box ends at the footer distance from
            // the page's bottom edge.
            let bottom = pl.height_px as f32 - FOOTER_DIST_PX;
            let height = out.last().map_or(0.0, |p| p.y + p.height);
            let shift = bottom - height;
            for p in &mut out {
                p.y += shift;
                for line in &mut p.lines {
                    line.y += shift;
                    for c in &mut line.chars {
                        c.y += shift;
                    }
                }
            }
        }
        out
    }

    /// Layout a single paragraph into lines with character-level positioning.
    // The paragraph, its y, the line geometry and the float rects are each distinct
    // inputs to one painter; a struct would just relocate this list to its constructor.
    #[allow(clippy::too_many_arguments)]
    /// Place the inline pictures of a paragraph (`DocxRun.image_rid` + `image_width_emu` /
    /// `image_height_emu`, captured at parse time) after the paragraph's text, each on its own
    /// baseline below it, advancing `cursor_y` by its height. The model has always kept these
    /// runs; the layout ignored them, so a loaded inline picture was invisible and the shapes
    /// family refused every insertion as unrenderable (see `ops/shapes.rs`). This is the
    /// smallest honest step: the picture is drawn at its stored extent, in flow, after its
    /// paragraph — not wrapped by text (`wrapping` stays an honest refusal until the line
    /// breaker knows floating objects). Returns the height consumed.
    ///
    /// `ponytail:` in-flow placement, not text wrap; upgrade path is a float box in
    /// `layout_paragraph`'s line breaker when a loaded document actually needs it.
    fn place_inline_images(
        &self,
        para: &DocxParagraph,
        body: &DocxBody,
        pl: &PageLayout,
        page: &mut LaidOutPage,
        cursor_y: &mut f32,
        max_content_y: f32,
    ) -> f32 {
        let emu_to_px = PT_TO_PX / 12700.0;
        let mut consumed = 0.0;
        for run in para.runs.iter().filter(|r| r.image_rid.is_some()) {
            let Some(rid) = run.image_rid.as_deref() else {
                continue;
            };
            let Some(part) = body
                .image_rels
                .iter()
                .find(|r| r.id == rid)
                .and_then(|rel| body.media.iter().find(|m| m.name.ends_with(&rel.target)))
            else {
                continue;
            };
            // No stored extent (a malformed `wp:extent`): a 1-px picture is invisible, so skip
            // rather than draw a lie.
            let (Some(w_emu), Some(h_emu)) = (run.image_width_emu, run.image_height_emu) else {
                continue;
            };
            let (w_px, h_px) = (w_emu as f32 * emu_to_px, h_emu as f32 * emu_to_px);
            if w_px <= 0.0 || h_px <= 0.0 {
                continue;
            }
            // Same page-fit rule as the body-level `DocxBlock::Image` arm.
            if *cursor_y + h_px > max_content_y && *cursor_y > pl.content_y + 5.0 {
                continue; // ponytail: a picture that does not fit is dropped from this page, not pushed to the next (the paragraph arm owns the page break)
            }
            page.images.push(LaidOutImage {
                bytes: part.bytes.clone(),
                x: pl.content_x,
                y: *cursor_y,
                width: w_px,
                height: h_px,
                width_emu: w_emu,
                height_emu: h_emu,
                float: None,
            });
            *cursor_y += h_px;
            consumed += h_px;
        }
        consumed
    }

    /// The text column a line whose box begins at `y` may use, given the paragraph's absolute
    /// left edge `indent_px`, its full width `max_width_px`, its first-line indent and the
    /// active [`LaidOutFloat`] rects. Returns the line's start x (the paragraph's column,
    /// pushed right of a `left` float whose vertical band the line's box overlaps) and the
    /// width available past it (the paragraph's full width, narrowed by a `right` float's
    /// intrusion). A float whose band the line does not overlap narrows nothing — text resumes
    /// the full width just below it: the wrap-around the shapes family's `wrapping` control
    /// names.
    // Six per-line scalars (y, height, indents, line number, max width) plus the float
    // rects, all from ONE call site; a `LineBox` struct would move the same list into its
    // constructor without removing the swap hazard between two same-typed f32s.
    #[allow(clippy::too_many_arguments)]
    fn line_text_bounds(
        &self,
        y: f32,
        line_h_px: f32,
        indent_px: f32,
        first_indent_px: f32,
        line_num: u32,
        max_width_px: f32,
        floats: &[LaidOutFloat],
    ) -> (f32, f32) {
        let base_left = indent_px + if line_num == 0 { first_indent_px } else { 0.0 };
        // The paragraph's right edge (absolute) — a float never widens a line.
        let right_edge = indent_px + max_width_px;
        let mut left = base_left;
        let mut right = right_edge;
        for f in floats {
            // Only a rect whose vertical band this line's box overlaps narrows the line.
            if y < f.bottom() && y + line_h_px > f.y {
                // `top-and-bottom` never wraps at the side; `none`/`behind-text` lets text run
                // across the rect instead of around it.
                if f.wrap_mode != "top-and-bottom" && f.wrap_mode != "none" {
                    if f.align == "left" {
                        left = left.max(f.x + f.width);
                    } else {
                        right = right.min(f.x);
                    }
                }
            }
        }
        (left, (right - left).max(0.0))
    }

    // The layout engine's core: the paragraph, its path, six positioning scalars and the
    // float rects are each read at their own point in ~300 lines of flow code; a
    // `ParagraphCtx` struct would churn the recursive call chain for no behavioural gain.
    #[allow(clippy::too_many_arguments)]
    fn layout_paragraph(
        &mut self,
        para: &DocxParagraph,
        path: BlockPath,
        start_y: f32,
        indent_px: f32,
        first_indent_px: f32,
        max_width_px: f32,
        max_y: f32,
        default_fs_pt: f32,
        line_h_pt: f32,
        floats: &[LaidOutFloat],
    ) -> (Vec<LaidOutParagraph>, f32) {
        let base_lh_px = line_h_pt * PT_TO_PX;
        let mut lines: Vec<LaidOutLine> = Vec::new();
        let mut cursor_y = start_y;
        let mut line_num = 0u32;

        // The available text column at the top of the current line: the paragraph's own (with
        // `first_indent` on its first line) column, narrowed by any `LaidOutFloat` whose
        // vertical band this line's box overlaps. `.0` is where the line's first glyph goes
        // (pushed right of a `left` float), `.1` how wide the line may run past it.
        let mut current_bounds = self.line_text_bounds(
            cursor_y,
            base_lh_px,
            indent_px,
            first_indent_px,
            line_num,
            max_width_px,
            floats,
        );

        // Collect formatted runs
        struct FormattedChunk<'a> {
            text: &'a str,
            font_size_pt: f32,
            color: String,
            bold: bool,
            italic: bool,
            underline: bool,
            highlight: Option<Color>,
            /// How far the chunk's glyphs raise above the line's box top, px — a superscript
            /// run (`w:vertAlign`), a footnote's reference mark or an endnote's display mark.
            raise_px: f32,
        }

        let chunks: Vec<FormattedChunk> = para
            .runs
            .iter()
            .filter(|r| !r.text.is_empty())
            .map(|r| {
                let fs = r
                    .font_size
                    .map(|s| s as f32 / 2.0)
                    .unwrap_or(default_fs_pt)
                    .max(6.0);
                // A link renders as a link — the Hyperlink style's blue and underline — unless
                // the run carries its own color / underline.
                let link = r.hyperlink_rid.is_some() || r.hyperlink_anchor.is_some();
                let c = r
                    .color
                    .as_ref()
                    .map(|c| {
                        if c.starts_with('#') {
                            c.clone()
                        } else {
                            format!("#{}", c)
                        }
                    })
                    .unwrap_or_else(|| {
                        if link {
                            "#0563C1".into()
                        } else {
                            "#000000".into()
                        }
                    });
                // Vertical alignment (Word's `w:vertAlign`): sub/superscript glyphs draw at a
                // fraction of the run size, shifted below (subscript) or above (superscript)
                // the line box by the same fraction of the paragraph's size. Baseline/None
                // paint at full size on the line.
                let vertical = r.vertical_alignment;
                let vert_scale = matches!(
                    vertical,
                    Some(VerticalAlignment::Superscript) | Some(VerticalAlignment::Subscript)
                );
                let vert_raise = match vertical {
                    Some(VerticalAlignment::Superscript) => fs * PT_TO_PX * SUPERSCRIPT_RAISE,
                    Some(VerticalAlignment::Subscript) => fs * PT_TO_PX * SUBSCRIPT_RAISE,
                    _ => 0.0,
                };
                FormattedChunk {
                    text: &r.text,
                    font_size_pt: if vert_scale {
                        fs * SUPERSCRIPT_SCALE
                    } else {
                        fs
                    },
                    color: c,
                    bold: r.bold,
                    italic: r.italic,
                    underline: r.underline.is_some() || link,
                    highlight: r.highlight.as_deref().and_then(highlight_color),
                    raise_px: vert_raise,
                }
            })
            .collect();

        // Paragraph decoration (`w:shd`, `w:pBdr`): read from the model once per layout.
        let shading = para.properties.shading.as_deref().and_then(shading_color);
        let borders = para.properties.borders.as_ref().map(|b| {
            [
                b.top.is_some(),
                b.right.is_some(),
                b.bottom.is_some(),
                b.left.is_some(),
            ]
        });

        if chunks.is_empty() {
            let empty_line = LaidOutLine {
                chars: vec![],
                x: indent_px,
                y: cursor_y + base_lh_px * 0.8,
                width: 0.0,
                height: base_lh_px,
                leader: None,
            };
            return (
                vec![LaidOutParagraph {
                    shading,
                    borders,
                    lines: vec![empty_line],
                    y: start_y,
                    height: base_lh_px,
                    style_id: para.style_id.clone(),
                    path,
                    list_marker: None,
                    marker_x: 0.0,
                    marker_font_size_pt: 0.0,
                }],
                base_lh_px,
            );
        }

        let mut current_line_chars: Vec<LaidOutChar> = Vec::new();
        // `current_bounds.0` is the current line's left edge (pushed right of a `left` float
        // whose band the line overlaps), `current_bounds.1` the width it may run past that.
        let mut cur_x = current_bounds.0;

        // The TOC row's page-number cell (DD-TOC): a paragraph carrying a TOC field is a
        // row table the engine's builder wrote, and a literal tab inside it starts the
        // RIGHT-ALIGNED number cell — every char after the tab shifts so its last glyph
        // lands on the content box's right edge, with a dot leader between text and
        // number (the right tab + leader Word's own TOC styles draw). Plain paragraphs
        // keep today's tab glyph; the row text itself is the model's truth.
        let is_toc_row = para.fields.iter().any(|f| f.kind == FieldKind::Toc);
        // The leader the field spells (the dialog's Leader "none"): ` \p "none" ` — the
        // toc builder's one private spelling (Word's separator switch) — means the
        // right-aligned cell keeps its position but the painter draws NO dot band. Any
        // other instruction carries the default dots.
        let toc_dots = !is_toc_row
            || !para
                .fields
                .iter()
                .any(|f| f.kind == FieldKind::Toc && f.instruction.contains(r#"\p "none""#));
        // `(chars index the cell starts at, pen x where it started)` — `None` before the
        // tab. The cell never wraps and is finalized (shifted) when the line flushes.
        let mut number_cell: Option<(usize, f32)> = None;
        // Flush the cell of the line that is about to be pushed: shift the number chars
        // right so the cell ends on the column's right edge and report the leader band.
        // A cell wider than the column (a number that cannot fit) stays inline.
        let finish_number_cell = |chars: &mut Vec<LaidOutChar>,
                                  cell: Option<(usize, f32)>,
                                  cur_x: f32,
                                  right: f32|
         -> Option<(f32, f32)> {
            let (start, cell_x) = cell?;
            let cell_w = cur_x - cell_x;
            if cell_w <= 0.0 || cell_x + cell_w > right {
                return None;
            }
            let delta = right - cur_x;
            for c in chars[start..].iter_mut() {
                c.x += delta;
            }
            // The leader band: from the (unmoved) text's end to the shifted cell's
            // start — the gap the painter fills with dots.
            Some((cell_x, right - cell_w))
        };

        for (chunk_i, chunk) in chunks.iter().enumerate() {
            let last_chunk = chunk_i + 1 == chunks.len();
            let _line_h_chunk_px = chunk.font_size_pt * LINE_HEIGHT_FACTOR * PT_TO_PX;
            let _space_w = self.space_width_pt(chunk.font_size_pt) * PT_TO_PX;
            let chars: Vec<char> = chunk.text.chars().collect();
            let mut ci = 0;

            while ci < chars.len() {
                if cursor_y > max_y {
                    break;
                }

                let ch = chars[ci];

                // The TOC row's tab starts the right-aligned number cell (nothing is
                // drawn for it — the leader is the painter's ink, the cell's chars shift
                // at the flush). Other paragraphs keep today's tab glyph.
                if ch == '\t' && is_toc_row {
                    number_cell = Some((current_line_chars.len(), cur_x));
                    ci += 1;
                    continue;
                }

                if ch == '\n' {
                    // Force line break
                    let line_w = cur_x - current_bounds.0;
                    if !current_line_chars.is_empty() {
                        let leader = finish_number_cell(
                            &mut current_line_chars,
                            number_cell,
                            cur_x,
                            current_bounds.0 + current_bounds.1,
                        );
                        let leader = if toc_dots { leader } else { None };
                        number_cell = None;
                        lines.push(LaidOutLine {
                            chars: std::mem::take(&mut current_line_chars),
                            x: current_bounds.0,
                            y: cursor_y,
                            width: line_w.max(0.0),
                            height: base_lh_px,
                            leader,
                        });
                        cursor_y += base_lh_px;
                        line_num += 1;
                        current_bounds = self.line_text_bounds(
                            cursor_y,
                            base_lh_px,
                            indent_px,
                            first_indent_px,
                            line_num,
                            max_width_px,
                            floats,
                        );
                        cur_x = current_bounds.0;
                    }
                    ci += 1;
                    continue;
                }

                let ch_w = self.font_library.char_advance(ch, chunk.font_size_pt) * PT_TO_PX;

                // Check if we need to wrap (for space characters) — never inside the
                // number cell (the cell belongs to THIS line; it shifts, not wraps).
                if ch == ' '
                    && !current_line_chars.is_empty()
                    && number_cell.is_none()
                    && cur_x + ch_w > current_bounds.0 + current_bounds.1
                {
                    // Wrap at this space
                    if !current_line_chars.is_empty() {
                        lines.push(LaidOutLine {
                            chars: std::mem::take(&mut current_line_chars),
                            x: current_bounds.0,
                            y: cursor_y,
                            width: cur_x - current_bounds.0,
                            height: base_lh_px,
                            leader: None,
                        });
                        cursor_y += base_lh_px;
                        line_num += 1;
                        current_bounds = self.line_text_bounds(
                            cursor_y,
                            base_lh_px,
                            indent_px,
                            first_indent_px,
                            line_num,
                            max_width_px,
                            floats,
                        );
                        cur_x = current_bounds.0;
                    }
                    ci += 1;
                    continue;
                }

                // For non-space: check if word exceeds line width (the number cell's
                // digits never wrap — see the space branch above).
                if ch != ' '
                    && number_cell.is_none()
                    && cur_x + ch_w > current_bounds.0 + current_bounds.1
                    && !current_line_chars.is_empty()
                {
                    // Check if this char starts a new word (preceded by space)
                    let starts_new_word = current_line_chars
                        .last()
                        .map(|lc| lc.ch == ' ')
                        .unwrap_or(true);

                    if starts_new_word && current_line_chars.len() == 1 {
                        // Single space on line — add the word anyway (it's wider than the line)
                    } else if !starts_new_word {
                        // We're mid-word — wrap before this word

                        // R-HYPHENATION: with the document's auto-hyphenation on, the word
                        // first tries to break at the dictionary's LAST break point that
                        // fits on THIS line — the first part + a hyphen stays here, the
                        // rest re-flows (Word's own behaviour). Off, all-caps-and-caps-off,
                        // a word crossing a run boundary, or no fitting point: the whole
                        // word moves, exactly as before.
                        let hyphen_split = self.hyphenation.and_then(|pol| {
                            // The laid part of the word: everything after the last space.
                            let laid_at = current_line_chars
                                .iter()
                                .rposition(|lc| lc.ch == ' ')
                                .map(|p| p + 1)
                                .unwrap_or(0);
                            // The upcoming part runs to the word's end — INSIDE this chunk
                            // only: a word that continues into the next run keeps today's
                            // whole-word wrap (the patterns would see a truncated word).
                            let mut upcoming: Vec<char> = Vec::new();
                            let mut k = ci;
                            while k < chars.len() {
                                let c2 = chars[k];
                                if c2 == ' ' || c2 == '\n' || c2 == '\t' {
                                    break;
                                }
                                upcoming.push(c2);
                                k += 1;
                            }
                            let word_ends_here = k < chars.len() || last_chunk;
                            // The laid chars must belong to THIS run (a formatting change
                            // mid-word — a different size — is the chunk boundary case).
                            let same_run = current_line_chars[laid_at..]
                                .first()
                                .map(|lc| lc.font_size_pt == chunk.font_size_pt)
                                .unwrap_or(false);
                            let full_word: String = current_line_chars[laid_at..]
                                .iter()
                                .map(|lc| lc.ch)
                                .chain(upcoming.iter().copied())
                                .collect();
                            let alphabetic: Vec<char> =
                                full_word.chars().filter(|c| c.is_alphabetic()).collect();
                            let caps_word = !alphabetic.is_empty()
                                && alphabetic.iter().all(|c| c.is_uppercase());
                            if !word_ends_here || !same_run || (caps_word && !pol.caps) {
                                return None;
                            }
                            let laid_count = current_line_chars.len() - laid_at;
                            // Only a point INSIDE the laid prefix can split now (the
                            // overflow char and beyond are not laid yet), the remainder is
                            // never empty, and the first part + hyphen must FIT the line.
                            // A dict point `i` puts the hyphen AFTER word[i] — the line
                            // keeps i+1 chars, the remainder starts at i+1.
                            let hyphen_w =
                                self.font_library.char_advance('-', chunk.font_size_pt) * PT_TO_PX;
                            let avail = current_bounds.1;
                            let mut best: Option<usize> = None;
                            for i in crate::hyphenation::break_points(&full_word) {
                                let kept = i + 1;
                                if kept >= laid_count {
                                    continue;
                                }
                                let fits = current_line_chars[laid_at..laid_at + kept]
                                    .iter()
                                    .map(|lc| {
                                        self.font_library.char_advance(lc.ch, lc.font_size_pt)
                                            * PT_TO_PX
                                    })
                                    .sum::<f32>()
                                    + hyphen_w
                                    <= avail;
                                if fits {
                                    best = Some(kept);
                                }
                            }
                            best.map(|kept| laid_at + kept)
                        });

                        if let Some(split) = hyphen_split {
                            // The line keeps everything up to the split plus the hyphen.
                            let mut line_chars: Vec<LaidOutChar> =
                                current_line_chars[..split].to_vec();
                            let mut hyphen = line_chars
                                .last()
                                .cloned()
                                .expect("a hyphen split leaves at least one char");
                            hyphen.ch = '-';
                            hyphen.x = cur_x;
                            line_chars.push(hyphen);
                            let line_w: f32 = line_chars
                                .iter()
                                .map(|lc| {
                                    self.font_library.char_advance(lc.ch, lc.font_size_pt)
                                        * PT_TO_PX
                                })
                                .sum();
                            lines.push(LaidOutLine {
                                chars: line_chars,
                                x: current_bounds.0,
                                y: cursor_y,
                                width: line_w,
                                height: base_lh_px,
                                leader: None,
                            });
                            cursor_y += base_lh_px;
                            line_num += 1;
                            // The word's tail re-flows onto the next line: re-seat its
                            // chars at the new line's left edge (they carry the old line's
                            // x positions), the pen after them.
                            current_line_chars = current_line_chars[split..].to_vec();
                            current_bounds = self.line_text_bounds(
                                cursor_y,
                                base_lh_px,
                                indent_px,
                                first_indent_px,
                                line_num,
                                max_width_px,
                                floats,
                            );
                            let rest_w: f32 = current_line_chars
                                .iter()
                                .map(|lc| {
                                    self.font_library.char_advance(lc.ch, lc.font_size_pt)
                                        * PT_TO_PX
                                })
                                .sum();
                            let shift = current_bounds.0
                                - current_line_chars
                                    .first()
                                    .map(|lc| lc.x)
                                    .unwrap_or(current_bounds.0);
                            for c in current_line_chars.iter_mut() {
                                c.x += shift;
                            }
                            cur_x = current_bounds.0 + rest_w;
                            // Don't advance ci — the overflowing char re-processes on the
                            // new line.
                            continue;
                        }

                        // Find where the word starts (after the last space)
                        let word_start = current_line_chars.iter().rposition(|lc| lc.ch == ' ');

                        if let Some(ws) = word_start {
                            // Split: first part (up to and including space) stays, rest goes to next line
                            let (keep, rest) = if ws + 1 < current_line_chars.len() {
                                let mut k = current_line_chars[..=ws].to_vec();
                                let r = current_line_chars[ws + 1..].to_vec();
                                k.pop(); // remove the trailing space
                                (k, r)
                            } else {
                                (current_line_chars.clone(), vec![])
                            };

                            if !keep.is_empty() {
                                let line_w: f32 = keep
                                    .iter()
                                    .map(|lc| {
                                        self.font_library.char_advance(lc.ch, lc.font_size_pt)
                                            * PT_TO_PX
                                    })
                                    .sum();
                                lines.push(LaidOutLine {
                                    chars: keep,
                                    x: current_bounds.0,
                                    y: cursor_y,
                                    width: line_w,
                                    height: base_lh_px,
                                    leader: None,
                                });
                            }
                            cursor_y += base_lh_px;
                            line_num += 1;
                            current_line_chars = rest;
                            current_bounds = self.line_text_bounds(
                                cursor_y,
                                base_lh_px,
                                indent_px,
                                first_indent_px,
                                line_num,
                                max_width_px,
                                floats,
                            );
                            cur_x = current_bounds.0
                                + current_line_chars
                                    .iter()
                                    .map(|lc| {
                                        self.font_library.char_advance(lc.ch, lc.font_size_pt)
                                            * PT_TO_PX
                                    })
                                    .sum::<f32>();
                            // Don't advance ci — re-process this char in new line context
                            continue;
                        } else {
                            // No space in current line — line is full, start new one
                            if !current_line_chars.is_empty() {
                                let line_w: f32 = current_line_chars
                                    .iter()
                                    .map(|lc| {
                                        self.font_library.char_advance(lc.ch, lc.font_size_pt)
                                            * PT_TO_PX
                                    })
                                    .sum();
                                lines.push(LaidOutLine {
                                    chars: std::mem::take(&mut current_line_chars),
                                    x: current_bounds.0,
                                    y: cursor_y,
                                    width: line_w,
                                    height: base_lh_px,
                                    leader: None,
                                });
                                cursor_y += base_lh_px;
                                line_num += 1;
                                current_bounds = self.line_text_bounds(
                                    cursor_y,
                                    base_lh_px,
                                    indent_px,
                                    first_indent_px,
                                    line_num,
                                    max_width_px,
                                    floats,
                                );
                                cur_x = current_bounds.0;
                            }
                        }
                    }
                }

                // Add character to current line
                let color = chunk.color.clone();
                current_line_chars.push(LaidOutChar {
                    ch,
                    x: cur_x,
                    y: cursor_y - chunk.raise_px,
                    font_size_pt: chunk.font_size_pt,
                    color,
                    bold: chunk.bold,
                    italic: chunk.italic,
                    underline: chunk.underline,
                    highlight: chunk.highlight,
                    // The paragraph's last char (across runs) — the painter's "¶" anchor.
                    is_para_end: last_chunk && ci + 1 == chars.len(),
                });
                cur_x += ch_w;

                ci += 1;
            }

            if cursor_y > max_y {
                break;
            }
        }

        // Finalize last line
        if !current_line_chars.is_empty() {
            let line_w: f32 = current_line_chars
                .iter()
                .map(|lc| self.font_library.char_advance(lc.ch, lc.font_size_pt) * PT_TO_PX)
                .sum();
            let leader = finish_number_cell(
                &mut current_line_chars,
                number_cell,
                cur_x,
                current_bounds.0 + current_bounds.1,
            );
            let leader = if toc_dots { leader } else { None };
            lines.push(LaidOutLine {
                chars: std::mem::take(&mut current_line_chars),
                x: current_bounds.0,
                y: cursor_y,
                width: line_w,
                height: base_lh_px,
                leader,
            });
            cursor_y += base_lh_px;
        }

        let para_h = cursor_y - start_y;
        (
            vec![LaidOutParagraph {
                shading,
                borders,
                lines,
                y: start_y,
                height: para_h.max(base_lh_px),
                style_id: para.style_id.clone(),
                path,
                list_marker: None,
                marker_x: 0.0,
                marker_font_size_pt: 0.0,
            }],
            para_h.max(base_lh_px),
        )
    }

    /// Render a laid-out page onto a `wo_renderer::Canvas`.
    ///
    /// `marks` is the page's comment anchors (see [`LayoutEngine::comment_marks`]) — the
    /// zero-width marker runs contribute no ink themselves, so the painter hangs them in the
    /// left margin. `revisions` is the page's tracked-change segments (see
    /// [`LayoutEngine::revision_marks`]): an insertion's text is underlined, a deletion's
    /// struck through, in the markup inks — the glyphs themselves never move. `notes` is the
    /// page's notes area (see [`LayoutEngine::note_area`]), `furniture` its header and footer
    /// bands (see [`LayoutEngine::furniture`]) — the regions the page's number and the
    /// section's flags picked, painted outside the content box so no body ink moves.
    #[allow(clippy::too_many_arguments)] // the painter's per-page passes, one parameter each
    pub fn render_page_to_canvas(
        &self,
        page: &LaidOutPage,
        marks: &[CommentMark],
        revisions: &[RevisionMark],
        fields: &[FieldResultMark],
        notes: Option<&NotesArea>,
        furniture: Option<&PageFurniture>,
        canvas: &mut Canvas,
    ) {
        // White background
        canvas.set_fill(wo_renderer::color::Paint::Color(Color::new(
            1.0, 1.0, 1.0, 1.0,
        )));
        canvas.fill_rect(
            0.0,
            0.0,
            page.layout.width_px as f32,
            page.layout.height_px as f32,
        );

        // DD-COLUMNS: the section's column dividers (`w:cols/@w:sep`) — a hairline in the
        // middle of every gap between the columns the body flowed down, over the page's
        // whole content height (what Word draws between newspaper columns).
        if let Some(c) = &page.cols {
            if c.sep {
                for i in 1..c.num {
                    let x = c.col_x(page.layout.content_x, i) - c.gap_px / 2.0;
                    canvas.set_fill(wo_renderer::color::Paint::Color(Color::BLACK));
                    canvas.fill_rect(x, page.layout.content_y, 1.0, page.layout.content_height);
                }
            }
        }

        // The page's furniture first (the header band above the content box, the footer band
        // below it): everything the body paints stays on top of it — a watermark is a 72 pt
        // grey paragraph in the header that spans the page behind the body, exactly where Word
        // puts it — and nothing of it is body flow, so the body's ink never moves.
        if let Some(f) = furniture {
            for para in f.header.iter().chain(f.footer.iter()) {
                for line in &para.lines {
                    self.paint_line(canvas, line);
                }
            }
        }

        // Render images (they go behind text)
        for img in &page.images {
            let _ = canvas.draw_image(&img.bytes, img.x, img.y, img.width, img.height);
        }

        for para in &page.paragraphs {
            // Paragraph shading: the fill behind the paragraph's whole content box — before
            // everything the paragraph contains.
            if let Some(fill) = para.shading {
                canvas.set_fill(wo_renderer::color::Paint::Color(fill));
                canvas.fill_rect(
                    page.layout.content_x,
                    para.y,
                    page.layout.content_width,
                    para.height,
                );
            }

            // Field shading (Word's field shading): a complex field's computed result — the
            // cached text between its `separate` and `end` markers (a TOC's entries, an index,
            // a caption's SEQ number, a page number) — shows as the field it is: the light
            // grey behind exactly that text, over the paragraph shading and behind the ink so
            // the glyphs stay readable and never move. Fields without a computed result (an
            // XE mark) fill nothing — the honest path.
            for f in fields {
                if f.y < para.y + para.height && para.y < f.y + f.height {
                    canvas.set_fill(wo_renderer::color::Paint::Color(FIELD_SHADE));
                    canvas.fill_rect(f.x, f.y, f.width, f.height);
                }
            }

            // Draw list marker if present (before the paragraph's lines)
            if let Some(ref marker) = para.list_marker {
                let font_size_px = (para.marker_font_size_pt * PT_TO_PX) as f64;
                let y_pos = (para.y + para.marker_font_size_pt * PT_TO_PX * 0.8) as f64;
                let color = Color::BLACK;
                canvas.set_fill(wo_renderer::color::Paint::Color(color));
                canvas.draw_text_weighted(
                    marker,
                    para.marker_x as f64,
                    y_pos,
                    font_size_px,
                    "sans-serif",
                    color,
                    false,
                );
            }

            for line in &para.lines {
                // Draw each character
                for lc in &line.chars {
                    let color = parse_color_hex(&lc.color).unwrap_or(Color::BLACK);
                    let text = lc.ch.to_string();
                    let font_size_px = (lc.font_size_pt * PT_TO_PX) as f64;
                    // Text highlight: a filled band behind THIS glyph (x .. advance, the line
                    // box), painted before the ink so the glyph stays readable on top.
                    if let Some(hc) = lc.highlight {
                        let advance =
                            self.font_library.char_advance(lc.ch, lc.font_size_pt) * PT_TO_PX;
                        canvas.set_fill(wo_renderer::color::Paint::Color(hc));
                        canvas.fill_rect(lc.x, lc.y, advance, line.height);
                    }
                    // Underline — the run's own or a link's: a rule just under the baseline,
                    // spanning the glyph's advance (spaces included), under the ink.
                    if lc.underline {
                        let advance =
                            self.font_library.char_advance(lc.ch, lc.font_size_pt) * PT_TO_PX;
                        let thickness = (lc.font_size_pt * PT_TO_PX * 0.08).max(1.0);
                        let y = lc.y + lc.font_size_pt * PT_TO_PX * 0.8 + thickness;
                        canvas.set_fill(wo_renderer::color::Paint::Color(color));
                        canvas.fill_rect(lc.x, y, advance, thickness);
                    }
                    let y_pos = (lc.y + lc.font_size_pt * PT_TO_PX * 0.8) as f64;
                    canvas.draw_text_weighted(
                        &text,
                        lc.x as f64,
                        y_pos,
                        font_size_px,
                        "sans-serif",
                        color,
                        lc.bold,
                    );
                }
            }

            // Formatting marks (Word's Show/Hide ¶, `set_show_marks`): grey overlays, never
            // chars — a dot centred in every space (a square of ≈0.2 em, so no font decides
            // whether it shows), a "→" in every tab (the layout keeps tab chars) and a "¶"
            // after the paragraph's last char. Drawn over the ink, so nothing in the layout,
            // the caret or the hit-test changes.
            if SHOW_MARKS.load(Ordering::Relaxed) {
                for line in &para.lines {
                    for lc in &line.chars {
                        let advance =
                            self.font_library.char_advance(lc.ch, lc.font_size_pt) * PT_TO_PX;
                        let em = (lc.font_size_pt * PT_TO_PX) as f64;
                        let baseline = (lc.y + lc.font_size_pt * PT_TO_PX * 0.8) as f64;
                        match lc.ch {
                            ' ' => {
                                let side = (em * 0.2).max(2.0);
                                let mid = (lc.x + advance / 2.0) as f64;
                                canvas.set_fill(wo_renderer::color::Paint::Color(MARKS_GREY));
                                canvas.fill_rect(
                                    (mid - side / 2.0) as f32,
                                    (baseline - em * 0.3 - side / 2.0) as f32,
                                    side as f32,
                                    side as f32,
                                );
                            }
                            '\t' => {
                                let text = "→".to_string();
                                let own =
                                    self.font_library.char_advance('→', lc.font_size_pt) * PT_TO_PX;
                                canvas.draw_text_weighted(
                                    &text,
                                    (lc.x + (advance - own) / 2.0) as f64,
                                    baseline,
                                    em,
                                    "sans-serif",
                                    MARKS_GREY,
                                    false,
                                );
                            }
                            _ if lc.is_para_end => {
                                let text = "¶".to_string();
                                canvas.draw_text_weighted(
                                    &text,
                                    (lc.x + advance) as f64,
                                    baseline,
                                    em,
                                    "sans-serif",
                                    MARKS_GREY,
                                    false,
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }

            // Paragraph borders: 1-px black lines on the requested sides of the content box
            // (`[top, right, bottom, left]`), over the paragraph's content. The coordinates are
            // floored so every line is exactly one pixel row/column, never a straddled two.
            if let Some(sides) = para.borders {
                canvas.set_fill(wo_renderer::color::Paint::Color(Color::BLACK));
                let x = page.layout.content_x.floor();
                let right = (page.layout.content_x + page.layout.content_width).floor() - 1.0;
                let top = para.y.floor();
                let bottom = (para.y + para.height).floor() - 1.0;
                let (w, h) = (right - x + 1.0, bottom - top + 1.0);
                if sides[0] {
                    canvas.fill_rect(x, top, w, 1.0);
                }
                if sides[2] {
                    canvas.fill_rect(x, bottom, w, 1.0);
                }
                if sides[3] {
                    canvas.fill_rect(x, top, 1.0, h);
                }
                if sides[1] {
                    canvas.fill_rect(right, top, 1.0, h);
                }
            }
        }

        // Tracked changes (Word's All Markup view): every revision segment the model carries —
        // an insertion underlined, a deletion struck through — drawn from its box in the markup
        // inks. Drawn after the ink so a strike crosses the glyphs (Word draws it on top); an
        // insertion's rule sits below the baseline like the run underline, so it never covers
        // a glyph, and neither moves any ink of the text itself.
        for r in revisions {
            let fs_px = r.font_size_pt * PT_TO_PX;
            let thickness = (fs_px * 0.08).max(1.0);
            let (ink, y) = match r.kind {
                RevisionKind::Insertion | RevisionKind::MoveTo => {
                    (INSERTION_INK, r.y + fs_px * 0.8 + thickness)
                }
                // Word's strikethrough: a rule through the glyphs' middle (the baseline minus a
                // quarter of the em).
                RevisionKind::Deletion | RevisionKind::MoveFrom => {
                    (DELETION_INK, r.y + fs_px * 0.8 - fs_px * 0.25)
                }
            };
            canvas.set_fill(wo_renderer::color::Paint::Color(ink));
            canvas.fill_rect(r.x, y, r.width, thickness);
        }

        // Comment markers/references: each Start / End / Reference hangs in the left margin
        // at the line its marker run lands on — a dot for the range's Start, a square for its
        // End and the comment's number for its Reference (Word's margin comment marks). The
        // glyphs never enter the text column, so the laid-out ink does not move.
        for m in marks {
            let fs_pt = if m.font_size_pt > 0.0 {
                m.font_size_pt
            } else {
                11.0
            };
            let baseline = m.y + fs_pt * PT_TO_PX * 0.8;
            let mid_y = m.y + m.height * 0.5;
            match &m.anchor {
                CommentAnchor::Start(_) => {
                    canvas.circle(page.layout.content_x - 14.0, mid_y, 3.0);
                    canvas.set_fill(wo_renderer::color::Paint::Color(COMMENT_INK));
                    canvas.fill();
                }
                CommentAnchor::End(_) => {
                    canvas.set_fill(wo_renderer::color::Paint::Color(COMMENT_INK));
                    canvas.fill_rect(page.layout.content_x - 26.0, mid_y - 3.0, 6.0, 6.0);
                }
                CommentAnchor::Reference(id) => {
                    let label: String = id.chars().filter(|c| c.is_ascii_digit()).collect();
                    if label.is_empty() {
                        continue;
                    }
                    let w: f32 = label
                        .chars()
                        .map(|c| self.font_library.char_advance(c, fs_pt) * PT_TO_PX)
                        .sum();
                    canvas.draw_text_weighted(
                        &label,
                        (page.layout.content_x - 6.0 - w) as f64,
                        baseline as f64,
                        (fs_pt * PT_TO_PX * 0.75) as f64,
                        "sans-serif",
                        COMMENT_INK,
                        false,
                    );
                }
            }
        }

        // The notes area at the page foot (Word's footnote pane): the separator rule, then
        // one line per note the page's references carry — the note's number superscripted
        // (the mark its reference in the text shows, repeated where Word repeats it), then
        // the note's text, in the smaller notes font. A page without references lays no area
        // and paints nothing.
        if let Some(area) = notes {
            canvas.set_fill(wo_renderer::color::Paint::Color(Color::BLACK));
            // Floored so the rule is exactly one pixel row, never a straddled two (the
            // borders pass' rule).
            canvas.fill_rect(area.x, area.separator_y.floor(), area.separator_w, 1.0);
            for n in &area.notes {
                let num_fs_pt = n.font_size_pt * SUPERSCRIPT_SCALE;
                let num_w: f32 = n
                    .number
                    .chars()
                    .map(|c| self.font_library.char_advance(c, num_fs_pt) * PT_TO_PX)
                    .sum();
                let num_baseline =
                    n.y + (n.font_size_pt * PT_TO_PX * 0.8) - (n.font_size_pt * PT_TO_PX * 0.15);
                canvas.draw_text_weighted(
                    &n.number,
                    area.x as f64,
                    num_baseline as f64,
                    (num_fs_pt * PT_TO_PX) as f64,
                    "sans-serif",
                    Color::BLACK,
                    false,
                );
                let baseline = n.y + n.font_size_pt * PT_TO_PX * 0.8;
                canvas.draw_text_weighted(
                    &n.text,
                    (area.x + num_w + 2.0) as f64,
                    baseline as f64,
                    (n.font_size_pt * PT_TO_PX) as f64,
                    "sans-serif",
                    Color::BLACK,
                    false,
                );
            }
        }
    }

    // ── Helpers ──────────────────────────────────────────────────────

    /// The glyphs of one laid-out line, the furniture's painter: the highlight band behind the
    /// glyph, the underline rule under the baseline, then the ink — the body's own three
    /// passes, on a line that is not body flow.
    fn paint_line(&self, canvas: &mut Canvas, line: &LaidOutLine) {
        // The TOC row's dot leader (DD-TOC): ink between the entry text and its
        // right-aligned page number — the band the layout recorded when it shifted the
        // number cell. Word's right tab leader, drawn at paint time (leader dots are not
        // text: the model, the selection and the caret never see them).
        if let Some((from, to)) = line.leader {
            let first = line.chars.first();
            let color = first
                .map(|c| parse_color_hex(&c.color).unwrap_or(Color::BLACK))
                .unwrap_or(Color::BLACK);
            let fs = first.map(|c| c.font_size_pt).unwrap_or(12.0);
            let y_pos = (first.map(|c| c.y).unwrap_or(line.y) + fs * PT_TO_PX * 0.8) as f64;
            let pitch = 6.0_f32.max(fs * PT_TO_PX * 0.5);
            let mut x = from + pitch * 0.75;
            while x + pitch <= to {
                canvas.draw_text_weighted(
                    ".",
                    x as f64,
                    y_pos,
                    (fs * PT_TO_PX) as f64,
                    "sans-serif",
                    color,
                    false,
                );
                x += pitch;
            }
        }
        for lc in &line.chars {
            let color = parse_color_hex(&lc.color).unwrap_or(Color::BLACK);
            let text = lc.ch.to_string();
            let font_size_px = (lc.font_size_pt * PT_TO_PX) as f64;
            // Text highlight: a filled band behind THIS glyph, painted before the ink.
            if let Some(hc) = lc.highlight {
                let advance = self.font_library.char_advance(lc.ch, lc.font_size_pt) * PT_TO_PX;
                canvas.set_fill(wo_renderer::color::Paint::Color(hc));
                canvas.fill_rect(lc.x, lc.y, advance, line.height);
            }
            // Underline — the run's own: a rule just under the baseline, under the ink.
            if lc.underline {
                let advance = self.font_library.char_advance(lc.ch, lc.font_size_pt) * PT_TO_PX;
                let thickness = (lc.font_size_pt * PT_TO_PX * 0.08).max(1.0);
                let y = lc.y + lc.font_size_pt * PT_TO_PX * 0.8 + thickness;
                canvas.set_fill(wo_renderer::color::Paint::Color(color));
                canvas.fill_rect(lc.x, y, advance, thickness);
            }
            let y_pos = (lc.y + lc.font_size_pt * PT_TO_PX * 0.8) as f64;
            canvas.draw_text_weighted(
                &text,
                lc.x as f64,
                y_pos,
                font_size_px,
                "sans-serif",
                color,
                lc.bold,
            );
        }
    }

    fn page_dimensions_pt(&self, page_size: &str, orientation: &str) -> (f32, f32) {
        page_size_dimensions_pt(page_size, orientation)
    }
}

/// `(w, h)` in points for a page size name + orientation — the one [`PAGE_SIZES_PT`]
/// lookup (A4 fallback), shared by [`LayoutEngine::page_dimensions_pt`] and by the
/// per-handle geometry store (`set_page_geometry_for_size` in `lib.rs`), so a tuple and
/// a record can never disagree about what "Letter" means.
pub(crate) fn page_size_dimensions_pt(page_size: &str, orientation: &str) -> (f32, f32) {
    let (w, h) = PAGE_SIZES_PT
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(page_size))
        .map(|(_, w, h)| (*w, *h))
        .unwrap_or((595.0, 842.0));
    if orientation == "landscape" {
        (h, w)
    } else {
        (w, h)
    }
}

// ── Shape placement ──────────────────────────────────────────────────
//
// THE placement rule for a floating `DocxShape`, shared by exactly two callers: the layout
// pre-pass (which positions the tree per page) and the `draw-select` op (whose hit-test must
// click on the same rects the layout drew). One function, so a click can never land on a
// rect the page did not paint.

/// The page geometry an op reasons about when no live layout exists: an A4 portrait page at
/// Word's default 72-pt (one inch) margin — the same numbers `layout_document` builds for
/// `("A4", "portrait", 72.0)`, the ribbon document's default.
pub(crate) fn default_page_layout() -> PageLayout {
    let (page_w_pt, page_h_pt) = PAGE_SIZES_PT
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case("A4"))
        .map(|(_, w, h)| (*w, *h))
        .unwrap_or((595.0, 842.0));
    let margin_px = 72.0 * PT_TO_PX;
    PageLayout {
        width_px: (page_w_pt * PT_TO_PX).round() as u32,
        height_px: (page_h_pt * PT_TO_PX).round() as u32,
        margin_px,
        content_x: margin_px,
        content_y: margin_px,
        content_width: ((page_w_pt - 2.0 * 72.0) * PT_TO_PX).max(100.0),
        content_height: ((page_h_pt - 2.0 * 72.0) * PT_TO_PX).max(100.0),
    }
}

/// A shape's page rect `(x, y, width, height)` in px: the width and height from the EMU
/// extent (÷ 9525 px per EMU-inch at 96 dpi — [`PT_TO_PX`] over 12700), the side from the
/// float's `align` (left at the content box's left edge plus its `offset_x`; right-aligned
/// to the content box's right edge; centred on it), the top at `base_y` (the anchor's flow
/// position — the content box's top for the pre-pass) plus its `offset_y`, kept inside the
/// content box. A zero extent rectifies to a zero rect at the content origin (the caller
/// skips it — never paints a lie).
pub(crate) fn shape_rect(shape: &DocxShape, pl: &PageLayout, base_y: f32) -> (f32, f32, f32, f32) {
    let emu_to_px = PT_TO_PX / 12700.0;
    let w = shape.width_emu as f32 * emu_to_px;
    let h = shape.height_emu as f32 * emu_to_px;
    if w <= 0.0 || h <= 0.0 {
        return (pl.content_x, base_y, 0.0, 0.0);
    }
    let (align, off_x, off_y) = shape
        .float
        .as_ref()
        .map(|f| (f.align.as_str(), f.offset_x, f.offset_y))
        .unwrap_or(("left", 0, 0));
    let x = match align {
        "right" => pl.content_x + pl.content_width - w,
        "center" | "centre" => pl.content_x + (pl.content_width - w) / 2.0,
        _ => pl.content_x + off_x as f32 * emu_to_px,
    };
    let y = (base_y + off_y as f32 * emu_to_px)
        .min(pl.content_y + pl.content_height - h)
        .max(pl.content_y);
    (x, y, w, h)
}

/// The `draw-select` hit-test: which shape of the tree lies under the page point `(x, y)`.
/// Rects come from [`shape_rect`] over [`default_page_layout`] — the same placement the
/// pre-pass paints — and the tree is walked BACK to front: a later entry draws in front of
/// an earlier one, so the topmost shape under the point wins. `None` is a miss (the op
/// clears the selection).
pub(crate) fn hit_test_shape(shapes: &[DocxShape], x: f32, y: f32) -> Option<usize> {
    let pl = default_page_layout();
    shapes
        .iter()
        .enumerate()
        .rev()
        .find(|(_, s)| {
            let (sx, sy, sw, sh) = shape_rect(s, &pl, pl.content_y);
            sw > 0.0 && x >= sx && x < sx + sw && y >= sy && y < sy + sh
        })
        .map(|(i, _)| i)
}

/// The gap between two stacked charts on a page, in px (X-CHART-WIRE).
const CHART_GAP_PX: f32 = 12.0;

/// A chart's page rect `(x, y, width, height)` in px from a `base_y` — [`shape_rect`]'s rule
/// over the chart's carrier (X-CHART-WIRE): the width and height from the EMU extent, the side
/// from the float's `align` (left at the content box's left edge plus `offset_x`; right-aligned
/// to the content box's right edge; centred), the top at `base_y` plus `offset_y`, kept inside
/// the content box. A zero extent rectifies to a zero rect (the caller skips it).
pub(crate) fn chart_rect(chart: &DocxChart, pl: &PageLayout, base_y: f32) -> (f32, f32, f32, f32) {
    let emu_to_px = PT_TO_PX / 12700.0;
    let w = chart.width_emu as f32 * emu_to_px;
    let h = chart.height_emu as f32 * emu_to_px;
    if w <= 0.0 || h <= 0.0 {
        return (pl.content_x, base_y, 0.0, 0.0);
    }
    let (align, off_x, off_y) = chart
        .float
        .as_ref()
        .map(|f| (f.align.as_str(), f.offset_x, f.offset_y))
        .unwrap_or(("left", 0, 0));
    let x = match align {
        "right" => pl.content_x + pl.content_width - w,
        "center" | "centre" => pl.content_x + (pl.content_width - w) / 2.0,
        _ => pl.content_x + off_x as f32 * emu_to_px,
    };
    let y = (base_y + off_y as f32 * emu_to_px)
        .min(pl.content_y + pl.content_height - h)
        .max(pl.content_y);
    (x, y, w, h)
}

/// The page rects of every `DocxBody::charts` entry, in order — THE chart placement rule
/// (X-CHART-WIRE): each chart by [`chart_rect`], STACKED down the content box (the first at the
/// content top, each next one [`CHART_GAP_PX`] below the previous one's bottom). The layout
/// pre-pass paints these rects and the `select_chart_at` hit-test reads the same list, so a
/// click can never select a rect the page does not show.
pub(crate) fn chart_rects(charts: &[DocxChart], pl: &PageLayout) -> Vec<(f32, f32, f32, f32)> {
    let mut next_y = pl.content_y;
    charts
        .iter()
        .map(|chart| {
            let rect = chart_rect(chart, pl, next_y);
            if rect.2 > 0.0 && rect.3 > 0.0 {
                next_y = rect.1 + rect.3 + CHART_GAP_PX;
            }
            rect
        })
        .collect()
}

/// The chart click gesture's hit-test: which `DocxBody::charts` entry lies under the page
/// point `(x, y)`. Rects come from [`chart_rects`] over [`default_page_layout`] — the same
/// placement the pre-pass paints — walked BACK to front (a later chart draws over an earlier
/// one). `None` is a miss (the click clears the selection).
pub(crate) fn hit_test_chart(charts: &[DocxChart], x: f32, y: f32) -> Option<usize> {
    let pl = default_page_layout();
    chart_rects(charts, &pl)
        .into_iter()
        .enumerate()
        .rev()
        .find(|(_, (cx, cy, cw, ch))| {
            *cw > 0.0 && x >= *cx && x < cx + cw && y >= *cy && y < cy + ch
        })
        .map(|(i, _)| i)
}

// ── Color parsing ────────────────────────────────────────────────────

/// Paragraph shading fill (`w:shd w:fill`: a hex colour without `#`). `none`, `auto` and
/// anything unparsable paint nothing.
fn shading_color(fill: &str) -> Option<Color> {
    if fill.eq_ignore_ascii_case("none") || fill.eq_ignore_ascii_case("auto") {
        return None;
    }
    parse_color_hex(fill)
}

/// Word "text highlight color" → the fill painted behind the glyph. The Word palette names
/// map to their classic RGB values (`yellow`, `darkGreen`, …); a hex string (with or without
/// `#`) passes through; `none` and an absent value mean no fill — exactly `w:highlight
/// w:val="none"` semantics.
fn highlight_color(name: &str) -> Option<Color> {
    let t = name.trim().trim_start_matches('#');
    let lower = t.to_ascii_lowercase();
    let hex = match lower.as_str() {
        "" | "none" => return None,
        "yellow" => "FFFF00",
        "green" => "00FF00",
        "cyan" => "00FFFF",
        "magenta" => "FF00FF",
        "blue" => "0000FF",
        "red" => "FF0000",
        "darkblue" => "000080",
        "darkcyan" => "008080",
        "darkgreen" => "008000",
        "darkmagenta" => "800080",
        "darkred" => "800000",
        "darkyellow" => "808000",
        "gray" | "grey" => "808080",
        "lightgray" | "lightgrey" => "C0C0C0",
        "black" => "000000",
        other => other,
    };
    parse_color_hex(hex)
}

fn parse_color_hex(hex: &str) -> Option<Color> {
    let hex = hex.trim_start_matches('#');
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Color::new(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            1.0,
        ))
    } else if hex.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        Some(Color::new(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            1.0,
        ))
    } else {
        None
    }
}

// ── Tests ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// An engine and a font library both carrying the app's embedded Liberation fonts —
    /// the engine to lay out with real advances, the library for the test canvas, without
    /// which a bare host `Canvas` draws no glyph ink at all.
    ///
    /// The library starts EMPTY, not from the system, and that is the point: `FontLibrary::new()`
    /// scans the host's font directories, so the two embedded faces were 2 of 156 and a
    /// `SansSerif` query could resolve to whatever the machine had installed. On ubuntu-26.04 CI
    /// it resolved to a face `swash` could not rasterise — `ShapedRun` came back empty,
    /// `draw_text_weighted` returned silently for every glyph and the page painted nothing, so
    /// the ink-scan tests below read the page height (1123px for A4) for both columns and failed
    /// with "1123 vs 1123" while passing here. Two faces, the same everywhere.
    ///
    /// The ENGINE gets the same two faces and nothing else, via `set_font_library` — its
    /// `new()` library is a system scan, and `load_font` only ADDS to it, so a `SansSerif`
    /// advance query would still resolve to a system face. That is what moved the two tests that
    /// assert an exact layout outcome (the keep-with-next page boundary, the hyphenation break
    /// point) one glyph between machines.
    fn test_fonts() -> (LayoutEngine, FontLibrary) {
        const FONTS: &[&[u8]] = &[
            include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Regular.ttf"),
            include_bytes!("../../../../assets/fonts/liberation/LiberationSans-Bold.ttf"),
        ];
        let mut engine = LayoutEngine::new();
        let mut lib = FontLibrary::empty();
        for font in FONTS {
            lib.load_font(font);
        }
        // FontLibrary is not Clone (it owns a fontdb Database), so the engine gets its own
        // library built from the same two byte slices.
        let mut engine_lib = FontLibrary::empty();
        for font in FONTS {
            engine_lib.load_font(font);
        }
        engine.set_font_library(engine_lib);
        (engine, lib)
    }

    #[test]
    fn test_page_dimensions() {
        let engine = LayoutEngine::new();
        assert_eq!(engine.page_dimensions_pt("A4", "portrait"), (595.0, 842.0));
        assert_eq!(engine.page_dimensions_pt("A4", "landscape"), (842.0, 595.0));
        assert_eq!(
            engine.page_dimensions_pt("Letter", "portrait"),
            (612.0, 792.0)
        );
    }

    /// The nine OO Size-menu presets the paper table carries (page.a5 … page.super-b-a3):
    /// each name resolves, and its points are Word's canonical twips ÷ 20 EXACTLY —
    /// `pt_to_twips` (×20, round) must re-derive the twips Word/OO write for the name, or
    /// the persisted `w:pgSz` would not be the document's canonical one (the ribbon's
    /// geometry record and the sectPr are one truth).
    #[test]
    fn page_size_table_matches_word_twips() {
        // name → (w_tw, h_tw), Word's canonical `w:pgSz` values.
        const TWIPS: &[(&str, i32, i32)] = &[
            ("A5", 8391, 11906),
            ("B5", 10318, 14570),
            ("Envelope #10", 5940, 13680),
            ("Envelope DL", 6236, 12472),
            ("Tabloid", 15840, 24480),
            ("Tabloid Oversize", 15840, 25920),
            ("ROC 16K", 11170, 15591),
            ("Envelope Choukei 3", 6803, 13323),
            ("Super B/A3", 18720, 27360),
        ];
        for (name, w_tw, h_tw) in TWIPS {
            let (w, h) = page_size_dimensions_pt(name, "portrait");
            assert_eq!(
                (crate::pt_to_twips(w), crate::pt_to_twips(h)),
                (*w_tw, *h_tw),
                "{name}: the table's points must re-derive Word's twips"
            );
        }
        // An unknown name still falls back to A4 — the fallback the dialogs' custom
        // fields rely on being honest about.
        assert_eq!(page_size_dimensions_pt("C9", "portrait"), (595.0, 842.0));
    }

    #[test]
    fn test_measure_text() {
        let mut engine = LayoutEngine::new();
        let w = engine.measure_text_width_pt("Hello", 12.0, false, false);
        assert!(w > 0.0);
    }

    #[test]
    fn test_layout_empty_body() {
        let mut engine = LayoutEngine::new();
        let body = DocxBody::default();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert!(!pages.is_empty());
        assert!(pages[0].paragraphs.is_empty());
    }

    #[test]
    fn test_parse_color_hex() {
        let c = parse_color_hex("#FF0000").unwrap();
        assert!((c.r - 1.0).abs() < 0.01);
        let c = parse_color_hex("#00FF00").unwrap();
        assert!((c.g - 1.0).abs() < 0.01);
        assert!(parse_color_hex("invalid").is_none());
    }

    #[test]
    fn test_highlight_color_names() {
        // Word names → their classic RGB values.
        let c = highlight_color("yellow").unwrap();
        assert!((c.r - 1.0).abs() < 0.01 && (c.g - 1.0).abs() < 0.01 && c.b < 0.01);
        let c = highlight_color("darkGreen").unwrap();
        assert!(c.r < 0.01 && (c.g - 128.0 / 255.0).abs() < 0.01 && c.b < 0.01);
        let c = highlight_color("lightGray").unwrap();
        assert!((c.r - 192.0 / 255.0).abs() < 0.01 && (c.b - 192.0 / 255.0).abs() < 0.01);
        // Hex (with or without `#`, any case) passes through the same parser.
        let c = highlight_color("#FFFF00").unwrap();
        assert!((c.r - 1.0).abs() < 0.01 && (c.g - 1.0).abs() < 0.01);
        assert!(highlight_color("ffff00").is_some());
        // `none` (and nothing) means no fill — `w:highlight w:val="none"`.
        assert!(highlight_color("none").is_none());
        assert!(highlight_color("").is_none());
        assert!(highlight_color("not-a-color").is_none());
    }

    /// A run with `highlight` laid out → every `LaidOutChar` carries the parsed fill, and the
    /// painter really puts it on the canvas before the glyph (pixel check, host rasterizer).
    #[test]
    fn test_highlight_laid_out_and_painted() {
        use wo_ooxml::model::{DocxBlock, DocxRun};

        let para_with_highlight = |hl: Option<&str>| {
            let mut para = DocxParagraph::default();
            let run = DocxRun {
                text: "hello".into(),
                highlight: hl.map(|s| s.to_string()),
                ..DocxRun::default()
            };
            para.runs.push(run);
            para
        };

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::default();
        body.blocks
            .push(DocxBlock::Paragraph(para_with_highlight(Some("FFFF00"))));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let line = &pages[0].paragraphs[0].lines[0];
        assert!(
            line.chars.iter().all(|c| c.highlight.is_some()),
            "layout must parse the highlight once per run, not per frame"
        );

        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let c0 = &line.chars[0];
        let (r, g, b, _) = canvas.get_pixel(c0.x as u32 + 1, line.y as u32 + 2);
        assert!(
            r > 200 && g > 200 && b < 80,
            "no yellow fill behind the glyph: got ({r},{g},{b})"
        );

        // Without a highlight nothing is filled: the same spot stays white.
        let mut body = DocxBody::default();
        body.blocks
            .push(DocxBlock::Paragraph(para_with_highlight(Some("none"))));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let line = &pages[0].paragraphs[0].lines[0];
        assert!(line.chars.iter().all(|c| c.highlight.is_none()));
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let c0 = &line.chars[0];
        let (r, g, b, _) = canvas.get_pixel(c0.x as u32 + 1, line.y as u32 + 2);
        assert!(
            r > 240 && g > 240 && b > 240,
            "unexpected fill: ({r},{g},{b})"
        );
    }

    /// Paragraph shading fills the paragraph's whole content box behind its text, and borders
    /// draw 1-px lines on exactly the requested sides — on the raster, not only in the model.
    #[test]
    fn test_paragraph_shading_and_borders_laid_out_and_painted() {
        use wo_ooxml::model::{DocxBlock, DocxBorder, DocxParagraphBorders, DocxRun};

        let para = |fill: Option<&str>, sides: Option<[bool; 4]>| {
            let mut para = DocxParagraph::default();
            let run = DocxRun {
                text: "hello".into(),
                ..DocxRun::default()
            };
            para.runs.push(run);
            para.properties.shading = fill.map(|s| s.to_string());
            let side = || DocxBorder {
                style: "single".into(),
                size: Some(8),
                color: Some("000000".into()),
                space: Some(1),
            };
            para.properties.borders = sides.map(|s| DocxParagraphBorders {
                top: s[0].then(side),
                right: s[1].then(side),
                bottom: s[2].then(side),
                left: s[3].then(side),
            });
            DocxBlock::Paragraph(para)
        };

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::default();
        body.blocks
            .push(para(Some("FFFF00"), Some([true, false, true, false])));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let p0 = &pages[0].paragraphs[0];
        assert!(p0.shading.is_some() && p0.borders == Some([true, false, true, false]));

        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let (x, w) = (pages[0].layout.content_x, pages[0].layout.content_width);
        let (y, h) = (p0.y, p0.height);
        let px = |cx: f32, cy: f32| {
            let (r, g, b, _) = canvas.get_pixel(cx as u32, cy as u32);
            (r, g, b)
        };
        // Shading: right of the text, inside the box — yellow; above the box — white.
        let (r, g, b) = px(x + w - 40.0, y + h / 2.0);
        assert!(
            r > 200 && g > 200 && b < 80,
            "no shading fill: ({r},{g},{b})"
        );
        let (r, g, b) = px(x + w - 40.0, y - 2.0);
        assert!(
            r > 240 && g > 240 && b > 240,
            "fill above the box: ({r},{g},{b})"
        );
        // Top and bottom lines: dark across the whole content width.
        for cy in [y, y + h - 1.0] {
            let (r, g, b) = px(x + w - 40.0, cy);
            assert!(
                r < 80 && g < 80 && b < 80,
                "no border line at y={cy}: ({r},{g},{b})"
            );
        }
        // No left/right sides: the content edge column stays yellow.
        let (r, g, b) = px(x, y + h / 2.0);
        assert!(r > 200 && g > 200, "unexpected left border: ({r},{g},{b})");

        // `none` on both: the same spot stays white, no lines.
        let mut body = DocxBody::default();
        body.blocks.push(para(Some("none"), Some([false; 4])));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let p0 = &pages[0].paragraphs[0];
        assert!(p0.shading.is_none() && p0.borders.is_some());
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let (r, g, b) = {
            let (r, g, b, _) = canvas.get_pixel(
                (pages[0].layout.content_x + pages[0].layout.content_width - 40.0) as u32,
                (p0.y + p0.height / 2.0) as u32,
            );
            (r, g, b)
        };
        assert!(
            r > 240 && g > 240 && b > 240,
            "unexpected fill: ({r},{g},{b})"
        );
    }

    /// Formatting marks: `is_para_end` is set at layout time on each paragraph's last char —
    /// across runs, and nowhere else — and the show flag is a plain off-by-default switch that
    /// the painter survives with no fonts (host raster: no glyphs, no panic).
    #[test]
    fn test_para_end_flag_and_show_marks_switch() {
        use wo_ooxml::model::DocxRun;
        let para = |texts: &[&str]| {
            let mut para = DocxParagraph::default();
            for t in texts {
                let run = DocxRun {
                    text: (*t).into(),
                    ..DocxRun::default()
                };
                para.runs.push(run);
            }
            DocxBlock::Paragraph(para)
        };
        let mut body = DocxBody::default();
        body.blocks.push(para(&["ab cd"]));
        body.blocks.push(para(&["e", "f"]));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let flags = |p: usize| {
            pages[0].paragraphs[p]
                .lines
                .iter()
                .flat_map(|l| l.chars.iter().map(|c| (c.ch, c.is_para_end)))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            flags(0),
            vec![
                ('a', false),
                ('b', false),
                (' ', false),
                ('c', false),
                ('d', true)
            ]
        );
        assert_eq!(flags(1), vec![('e', false), ('f', true)]);

        // The space's dot is a rasteriser rectangle (no font needed): the centre of the
        // space turns mark grey when shown and is white again when hidden.
        let space = &pages[0].paragraphs[0].lines[0].chars[2];
        assert_eq!(space.ch, ' ');
        let advance = engine.font_library.char_advance(' ', space.font_size_pt) * PT_TO_PX;
        let em = space.font_size_pt * PT_TO_PX;
        let px = (
            (space.x + advance / 2.0) as u32,
            (space.y + em * 0.8 - em * 0.3) as u32,
        );
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        assert!(!SHOW_MARKS.load(Ordering::Relaxed));
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        assert_eq!(
            canvas.get_pixel(px.0, px.1).2,
            255,
            "hidden: nothing painted"
        );

        crate::set_show_marks(true);
        assert!(SHOW_MARKS.load(Ordering::Relaxed));
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let (r, g, b, _) = canvas.get_pixel(px.0, px.1);
        assert!(
            (120..180).contains(&r)
                && (r as i16 - g as i16).abs() <= 2
                && (g as i16 - b as i16).abs() <= 2,
            "shown: the dot is mark grey, got {r},{g},{b}"
        );

        crate::set_show_marks(false);
        assert!(!SHOW_MARKS.load(Ordering::Relaxed));
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        assert_eq!(
            canvas.get_pixel(px.0, px.1).2,
            255,
            "hidden again: nothing painted"
        );
    }

    /// Body text starts at the page margin, and a paragraph's indent (twips) is scaled to px
    /// ONCE: 720 twips left (0.5" = 48 px) + 240 twips first line (16 px) after the 96 px margin.
    #[test]
    fn test_body_text_starts_at_the_margin_with_a_single_indent_scale() {
        use wo_ooxml::model::{DocxBlock, DocxRun};

        let para = |left: Option<i32>, first: Option<i32>| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: "indent me".into(),
                ..Default::default()
            });
            p.properties.indent_left = left;
            p.properties.indent_first_line = first;
            p
        };
        let first_glyph_x = |body: &DocxBody| {
            LayoutEngine::new().layout_document(body, "A4", "portrait", 72.0)[0].paragraphs[0].lines
                [0]
            .chars[0]
                .x
        };

        let mut plain = DocxBody::default();
        plain.blocks.push(DocxBlock::Paragraph(para(None, None)));
        assert!(
            (first_glyph_x(&plain) - 96.0).abs() < 0.01,
            "the first glyph sits at the 1\" margin, not glued to the paper edge: x {}",
            first_glyph_x(&plain)
        );

        let mut indented = DocxBody::default();
        indented
            .blocks
            .push(DocxBlock::Paragraph(para(Some(720), Some(240))));
        assert!(
            (first_glyph_x(&indented) - (96.0 + 48.0 + 16.0)).abs() < 0.01,
            "960 twips of indent = 64 px once, not 85 (scaled twice): x {}",
            first_glyph_x(&indented)
        );
    }

    /// A comment-anchored paragraph lays out with one mark per marker run, each on the line
    /// its boundary char occupies, and the marks ride the engine (per page) — not the page
    /// struct the edit path clones. The painter really paints them in the left margin, never
    /// inside the text column (pixel check, host rasterizer).
    #[test]
    fn test_comment_marks_laid_out_and_painted_in_the_margin() {
        use wo_ooxml::model::{CommentAnchor, DocxBlock, DocxRun};

        let mut para = DocxParagraph::default();
        let run = DocxRun {
            text: "abc ".into(),
            ..DocxRun::default()
        };
        para.runs.push(run);
        let run = DocxRun {
            text: "def".into(),
            ..DocxRun::default()
        };
        para.runs.push(run);
        let run = DocxRun {
            comment_anchor: Some(CommentAnchor::Start("7".into())),
            ..DocxRun::default()
        };
        para.runs.push(run);
        let run = DocxRun {
            comment_anchor: Some(CommentAnchor::End("7".into())),
            ..DocxRun::default()
        };
        para.runs.push(run);
        let run = DocxRun {
            comment_anchor: Some(CommentAnchor::Reference("7".into())),
            ..DocxRun::default()
        };
        para.runs.push(run);

        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);

        // One mark per marker run — Start, End, Reference — all on the line carrying "def":
        // the marker runs follow it (offset 7 = the text's length), so each mark sits one
        // past the last laid-out char, at the line's end.
        let marks = engine.comment_marks(0);
        assert_eq!(marks.len(), 3, "one mark per marker run: {marks:?}");
        let line = &pages[0].paragraphs[0].lines[0];
        let kinds: Vec<String> = marks
            .iter()
            .map(|m| match &m.anchor {
                CommentAnchor::Start(_) => "start".into(),
                CommentAnchor::End(_) => "end".into(),
                CommentAnchor::Reference(_) => "reference".into(),
            })
            .collect();
        assert_eq!(kinds, vec!["start", "end", "reference"]);
        assert!(
            marks.iter().all(|m| (m.y - line.y).abs() < 0.01),
            "every mark sits on the line its boundary char occupies: {marks:?}"
        );
        assert!(
            marks
                .iter()
                .all(|m| (m.x - (line.x + line.width)).abs() < 0.01),
            "every mark sits at its boundary char (the line's end here): {marks:?}"
        );

        // The anchor runs are zero-width: the paragraph's laid-out chars are exactly "abc def".
        assert_eq!(
            line.chars.iter().map(|c| c.ch).collect::<String>(),
            "abc def"
        );

        // The painter puts the marks in the left margin (x < content_x): ink appears in the
        // margin column and the text column's ink stays the text's own.
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let content_x = pages[0].layout.content_x;
        let non_white_in = |x0: u32, x1: u32| {
            let mut n = 0u32;
            for x in x0..x1 {
                for y in (line.y as u32)..(line.y as u32 + 20).min(pages[0].layout.height_px) {
                    let (r, g, b, _) = canvas.get_pixel(x, y);
                    if r < 245 || g < 245 || b < 245 {
                        n += 1;
                    }
                }
            }
            n
        };
        let margin = non_white_in(1, content_x as u32);
        assert!(
            margin > 0,
            "the margin holds the comment's marks ({margin} px)"
        );
        // And the mark ink is the comment's orange, not the text's black: the margin's
        // darkest pixel has a red channel well above its blue one.
        let mut orange = 0u32;
        for x in 1..content_x as u32 {
            for y in (line.y as u32)..(line.y as u32 + 20) {
                let (r, g, b, _) = canvas.get_pixel(x, y);
                if r > 150 && b < 120 && g < 180 {
                    orange += 1;
                }
            }
        }
        assert!(
            orange > 0,
            "the marks paint in the comment's orange ({orange} px)"
        );
    }

    /// A comment-free document lays out with no marks, and the painter with an empty mark
    /// slice leaves the margin blank — the margin ink really comes from the anchors.
    #[test]
    fn test_no_comment_no_margin_mark() {
        use wo_ooxml::model::{DocxBlock, DocxRun};

        let mut para = DocxParagraph::default();
        para.runs.push(DocxRun {
            text: "plain".into(),
            ..Default::default()
        });
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert!(engine.comment_marks(0).is_empty());
        assert!(engine.comment_marks(99).is_empty(), "out-of-range → empty");

        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let line = &pages[0].paragraphs[0].lines[0];
        for x in 1..pages[0].layout.content_x as u32 {
            for y in (line.y as u32)..(line.y as u32 + 20) {
                let (r, g, b, _) = canvas.get_pixel(x, y);
                assert!(
                    r > 245 && g > 245 && b > 245,
                    "unexpected ink in the margin at ({x},{y}): ({r},{g},{b})"
                );
            }
        }
    }

    /// Tracked changes render from the model's revision spans: the runs between a
    /// `run.revision` Start marker and its End carry the span's kind, so the layout maps each
    /// contiguous segment to a box and the painter underlines an insertion (just under the
    /// baseline, Word's markup blue) and strikes a deletion through the glyphs (markup red) —
    /// while the glyphs' own ink never moves.
    #[test]
    fn test_revision_marks_laid_out_and_painted() {
        use wo_ooxml::model::{DocxRevision, DocxRun, RevisionMarker};

        // `before` + a `kind` span over `spanned` + `after`, as the revisions engine writes it
        // (zero-width marker runs around the changed text).
        let spanned = |before: &str, spanned: &str, after: &str, kind: RevisionKind| {
            let mut para = DocxParagraph::default();
            let text = |t: &str| DocxRun {
                text: t.into(),
                ..Default::default()
            };
            let marker = |m: RevisionMarker| DocxRun {
                revision: Some(m),
                ..Default::default()
            };
            para.runs.push(text(before));
            para.runs.push(marker(RevisionMarker::Start(DocxRevision {
                kind,
                id: Some("1".into()),
                author: Some("Current User".into()),
                date: None,
            })));
            para.runs.push(text(spanned));
            para.runs.push(marker(RevisionMarker::End(kind)));
            para.runs.push(text(after));
            para
        };

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(spanned(
            "ab",
            "cd",
            "ef",
            RevisionKind::Insertion,
        )));
        body.blocks.push(DocxBlock::Paragraph(spanned(
            "gh",
            "ij",
            "kl",
            RevisionKind::Deletion,
        )));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let marks = engine.revision_marks(0);
        assert_eq!(
            marks.iter().map(|m| m.kind).collect::<Vec<_>>(),
            vec![RevisionKind::Insertion, RevisionKind::Deletion],
            "one mark per span, in flow order"
        );

        // Geometry: the insertion's box is exactly the "cd" glyphs — the first char's left
        // edge, the last char's right edge (chars[i].x + its advance = chars[i+1].x), the
        // line's box and the first char's font size.
        let ins = &marks[0];
        let line = &pages[0].paragraphs[0].lines[0];
        assert!((ins.x - line.chars[2].x).abs() < 0.01, "x = {}", ins.x);
        assert!((ins.y - line.y).abs() < 0.01);
        assert!((ins.height - line.height).abs() < 0.01);
        assert!((ins.font_size_pt - line.chars[2].font_size_pt).abs() < 0.01);
        assert!(
            (ins.x + ins.width - line.chars[4].x).abs() < 0.01,
            "the segment ends at 'e' left edge: {} vs {}",
            ins.x + ins.width,
            line.chars[4].x
        );

        // Paint: the underline sits under the baseline over "cd" only, the strike through the
        // middle of "ij" — in the markup inks, never where the glyph ink is.
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let fs_px = ins.font_size_pt * PT_TO_PX;
        let underline_y = (ins.y + fs_px * 0.8 + (fs_px * 0.08).max(1.0)) as u32;
        let strike_y = (marks[1].y + fs_px * 0.8 - fs_px * 0.25) as u32;
        let is = |x: u32, y: u32, want: Color| {
            let (r, g, b, _) = canvas.get_pixel(x, y);
            let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            (r - want.r).abs() < 0.05 && (g - want.g).abs() < 0.05 && (b - want.b).abs() < 0.05
        };
        assert!(
            is(ins.x as u32 + 1, underline_y, INSERTION_INK),
            "no insertion underline under 'c'"
        );
        assert!(
            is(marks[1].x as u32 + 1, strike_y, DELETION_INK),
            "no deletion strike through 'i'"
        );
        // Outside the spans the same rows stay clean: "ab" is not underlined, "gh" not struck.
        assert!(
            !is(line.chars[0].x as u32 + 1, underline_y, INSERTION_INK)
                && !is(
                    pages[0].paragraphs[1].lines[0].chars[0].x as u32 + 1,
                    strike_y,
                    DELETION_INK
                ),
            "the markup stops at the span boundaries"
        );

        // Nothing else in the line box is inked: the whole glyph row band of the first line
        // outside the two rules stays white, so the markup added exactly its two rules.
        for x in (line.chars[0].x as u32)..(line.chars[5].x as u32 + 2) {
            for y in (line.y as u32 + 2)..underline_y {
                let (r, g, b, _) = canvas.get_pixel(x, y);
                assert!(
                    r > 245 && g > 245 && b > 245,
                    "unexpected markup at ({x},{y}): ({r},{g},{b})"
                );
            }
        }
    }

    /// A span that wraps yields one mark per line it crosses, and a plain paragraph yields
    /// none — the marks are the model's, never the layout's guess.
    #[test]
    fn test_revision_marks_wrap_and_plain() {
        use wo_ooxml::model::{DocxRevision, DocxRun, RevisionMarker};

        // One long word wrapped over several lines, with a deletion over the whole text.
        let mut para = DocxParagraph::default();
        para.runs.push(DocxRun {
            revision: Some(RevisionMarker::Start(DocxRevision {
                kind: RevisionKind::Deletion,
                id: Some("1".into()),
                author: None,
                date: None,
            })),
            ..Default::default()
        });
        para.runs.push(DocxRun {
            text: "w".repeat(300),
            ..Default::default()
        });
        para.runs.push(DocxRun {
            revision: Some(RevisionMarker::End(RevisionKind::Deletion)),
            ..Default::default()
        });

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let lines = &pages[0].paragraphs[0].lines;
        assert!(lines.len() > 1, "the paragraph must wrap for this test");
        let marks = engine.revision_marks(0);
        assert_eq!(
            marks.len(),
            lines.len(),
            "one segment per line the span crosses"
        );
        for (m, l) in marks.iter().zip(lines) {
            assert_eq!(m.kind, RevisionKind::Deletion);
            assert!((m.y - l.y).abs() < 0.01);
            assert!((m.x - l.chars[0].x).abs() < 0.01);
        }

        // A plain paragraph (and an unclosed marker that closes nothing) yields no marks.
        let mut body = DocxBody::default();
        let mut plain = DocxParagraph::default();
        plain.runs.push(DocxRun {
            text: "plain".into(),
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Paragraph(plain));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert!(engine.revision_marks(0).is_empty());
        assert!(
            engine.revision_marks(99).is_empty(),
            "out-of-range page → empty"
        );
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
    }

    // ── Field results ────────────────────────────────────────────────

    use wo_ooxml::model::DocxRun;

    /// A run of a complex field, exactly the shape the fields and toc engines write:
    /// `marker` run with `text` (or None).
    fn field_run(field: Option<FieldMarker>, text: &str) -> DocxRun {
        DocxRun {
            field,
            text: text.into(),
            ..Default::default()
        }
    }

    /// A computed field result shows as the field it is: its chars map as result chars, they
    /// become one [`FieldResultMark`] on the engine, and the painter fills Word's field
    /// shading behind exactly that text — never behind the plain runs around it (pixel
    /// check, host rasterizer).
    #[test]
    fn test_field_result_laid_out_and_shaded() {
        use wo_ooxml::model::{DocxBlock, FieldMarker};

        let begin = FieldMarker::Begin {
            dirty: false,
            locked: false,
        };
        let mut para = DocxParagraph::default();
        para.runs.push(field_run(None, "abc "));
        para.runs.push(field_run(Some(begin.clone()), ""));
        para.runs.push(field_run(
            Some(FieldMarker::Instruction(" NUMPAGES ".into())),
            "",
        ));
        para.runs.push(field_run(Some(FieldMarker::Separate), ""));
        para.runs.push(field_run(None, "NUMPAGES"));
        para.runs.push(field_run(Some(FieldMarker::End), ""));
        para.runs.push(field_run(None, " tail"));

        // The per-char state of the MODEL paragraph: the plumbing carries nothing, exactly
        // the cached text shows.
        let shown = field_result_chars(&para);
        assert_eq!(shown.len(), 4 + 8 + 5, "every glyph laid out");
        assert!(
            !shown[..4].iter().any(|s| *s)
                && shown[4..12].iter().all(|s| *s)
                && !shown[12..].iter().any(|s| *s),
            "exactly the result chars show: {shown:?}"
        );

        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let line = &pages[0].paragraphs[0].lines[0];

        // One mark, exactly the result's box: the first result glyph's left edge to its last
        // right edge, the line's box and font size.
        let marks = engine.field_marks(0);
        assert_eq!(marks.len(), 1, "one segment: {marks:?}");
        let m = &marks[0];
        assert!((m.x - line.chars[4].x).abs() < 0.01, "x = {}", m.x);
        assert!(
            (m.x + m.width - line.chars[12].x).abs() < 0.01,
            "the shade ends where ' tail' starts: {} vs {}",
            m.x + m.width,
            line.chars[12].x
        );
        assert!((m.y - line.y).abs() < 0.01);
        assert!((m.height - line.height).abs() < 0.01);
        assert!((m.font_size_pt - line.chars[4].font_size_pt).abs() < 0.01);

        // Paint: the shade sits behind the result glyphs (its own grey), the plain runs
        // around it stay unshaded, and the glyphs keep their ink on top.
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let is_shade = |x: u32, y: u32| {
            let (r, g, b, _) = canvas.get_pixel(x, y);
            (r as f32 / 255.0 - FIELD_SHADE.r).abs() < 0.05
                && (g as f32 / 255.0 - FIELD_SHADE.g).abs() < 0.05
                && (b as f32 / 255.0 - FIELD_SHADE.b).abs() < 0.05
        };
        assert!(
            is_shade(m.x as u32 + 1, line.y as u32 + 2),
            "no field shading behind the result"
        );
        let is_white = |x: u32, y: u32| {
            let (r, g, b, _) = canvas.get_pixel(x, y);
            r > 245 && g > 245 && b > 245
        };
        assert!(
            is_white(line.chars[0].x as u32 + 1, line.y as u32 + 2),
            "plain text must not shade"
        );
        assert!(
            is_white(line.chars[13].x as u32 + 1, line.y as u32 + 2),
            "the run after the field must not shade"
        );
        assert!(
            is_shade((m.x + m.width - 1.0) as u32, line.y as u32 + 2),
            "the shade reaches the result's last glyph"
        );
    }

    /// The header's shape — "Page 1 of 1" as plain runs around TWO fields — shades the two
    /// results and nothing else: one mark per computed result, never the words between them.
    #[test]
    fn test_two_results_two_marks_and_the_words_between_unshaded() {
        use wo_ooxml::model::{DocxBlock, FieldMarker};

        let begin = FieldMarker::Begin {
            dirty: false,
            locked: false,
        };
        let mut para = DocxParagraph::default();
        para.runs.push(field_run(None, "Page "));
        para.runs.push(field_run(Some(begin.clone()), ""));
        para.runs.push(field_run(
            Some(FieldMarker::Instruction(" PAGE ".into())),
            "",
        ));
        para.runs.push(field_run(Some(FieldMarker::Separate), ""));
        para.runs.push(field_run(None, "1"));
        para.runs.push(field_run(Some(FieldMarker::End), ""));
        para.runs.push(field_run(None, " of "));
        para.runs.push(field_run(Some(begin), ""));
        para.runs.push(field_run(
            Some(FieldMarker::Instruction(" NUMPAGES ".into())),
            "",
        ));
        para.runs.push(field_run(Some(FieldMarker::Separate), ""));
        para.runs.push(field_run(None, "1"));
        para.runs.push(field_run(Some(FieldMarker::End), ""));

        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let marks = engine.field_marks(0);
        assert_eq!(marks.len(), 2, "one mark per result: {marks:?}");
        let line = &pages[0].paragraphs[0].lines[0];
        // "Page " is 5 chars (indexes 0-4), the first "1" at 5, " of " at 6..10, the second
        // "1" at index 10.
        assert!((marks[0].x - line.chars[5].x).abs() < 0.01);
        assert!((marks[1].x - line.chars[10].x).abs() < 0.01);
        assert!(
            marks[0].x + marks[0].width <= line.chars[6].x + 0.01,
            "the first shade stops before ' of '"
        );
    }

    /// A field WITHOUT a computed result (an XE mark: begin / instruction / end — no
    /// separate) paints nothing: the honest path shades nothing, wraps nothing, moves
    /// nothing.
    #[test]
    fn test_a_field_without_a_result_shades_nothing() {
        use wo_ooxml::model::{DocxBlock, FieldMarker};

        let mut para = DocxParagraph::default();
        para.runs.push(field_run(None, "abc "));
        para.runs.push(field_run(
            Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            "",
        ));
        para.runs.push(field_run(
            Some(FieldMarker::Instruction(" XE \"Rust\" ".into())),
            "",
        ));
        para.runs.push(field_run(Some(FieldMarker::End), ""));
        para.runs.push(field_run(None, "def"));

        assert!(field_result_chars(&para).iter().all(|s| !s));

        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert!(engine.field_marks(0).is_empty());
        assert!(engine.field_marks(99).is_empty(), "out-of-range → empty");

        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let line = &pages[0].paragraphs[0].lines[0];
        let (r, g, b, _) = canvas.get_pixel(line.chars[0].x as u32 + 1, line.y as u32 + 2);
        assert!(
            r > 245 && g > 245 && b > 245,
            "unexpected shading: ({r},{g},{b})"
        );
    }

    /// A result that wraps yields one mark per line it crosses (the shade follows the text),
    /// and a multi-line cached result (a TOC's entries) shades every entry line.
    #[test]
    fn test_field_marks_wrap_and_multi_line_results() {
        use wo_ooxml::model::{DocxBlock, FieldMarker};

        // One long cached result wrapped over several lines.
        let mut para = DocxParagraph::default();
        para.runs.push(field_run(
            Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            "",
        ));
        para.runs.push(field_run(
            Some(FieldMarker::Instruction(" TOC \\o \"1-3\" \\h ".into())),
            "",
        ));
        para.runs.push(field_run(Some(FieldMarker::Separate), ""));
        para.runs.push(field_run(None, "w".repeat(300).as_str()));
        para.runs.push(field_run(Some(FieldMarker::End), ""));

        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let laid = &pages[0].paragraphs[0];
        let marks = engine.field_marks(0);
        assert!(
            laid.lines.len() > 1,
            "the fixture must wrap: {} lines",
            laid.lines.len()
        );
        assert_eq!(
            marks.len(),
            laid.lines.len(),
            "one mark per line the result crosses: {marks:?}"
        );
        for (m, l) in marks.iter().zip(&laid.lines) {
            assert!((m.y - l.y).abs() < 0.01);
            assert!((m.x - l.chars[0].x).abs() < 0.01, "each line shades from 0");
        }

        // A TOC's cached result is one text with '\n' between the entries — the line loop
        // drops the '\n', so the entries shade line by line.
        let mut para = DocxParagraph::default();
        para.runs.push(field_run(
            Some(FieldMarker::Begin {
                dirty: false,
                locked: false,
            }),
            "",
        ));
        para.runs.push(field_run(
            Some(FieldMarker::Instruction(" TOC \\o \"1-3\" \\h ".into())),
            "",
        ));
        para.runs.push(field_run(Some(FieldMarker::Separate), ""));
        para.runs.push(field_run(None, "One\nTwo\nThree"));
        para.runs.push(field_run(Some(FieldMarker::End), ""));

        let mut body = DocxBody::default();
        body.blocks.clear();
        body.blocks.push(DocxBlock::Paragraph(para));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let laid = &pages[0].paragraphs[0];
        assert_eq!(laid.lines.len(), 3, "one line per entry");
        let marks = engine.field_marks(0);
        assert_eq!(marks.len(), 3, "one shade per entry line: {marks:?}");
        for (m, l) in marks.iter().zip(&laid.lines) {
            assert!((m.y - l.y).abs() < 0.01);
            assert!((m.x - l.chars[0].x).abs() < 0.01);
        }
    }

    /// The TOC row's page-number cell (DD-TOC): in a paragraph carrying a TOC field the
    /// engine's row builder separates the entry text from the number with a literal tab;
    /// the layout reads the tab as "the rest of this line is the right-aligned number
    /// cell" — the digits shift so their last glyph lands on the content box's right
    /// edge, the line records the dot-leader band, and the painter draws dots in it. A
    /// row without a tab (inline numbers, or the legacy no-numbers rows) lays out plain.
    #[test]
    fn test_toc_row_page_number_is_right_aligned_with_a_leader() {
        use wo_ooxml::model::{DocxBlock, DocxField};

        let toc_para = |rows: &[&str]| {
            let mut para = DocxParagraph::default();
            para.runs.push(field_run(
                Some(FieldMarker::Begin {
                    dirty: false,
                    locked: false,
                }),
                "",
            ));
            para.runs.push(field_run(
                Some(FieldMarker::Instruction(" TOC \\o \"1-3\" \\h ".into())),
                "",
            ));
            para.runs.push(field_run(Some(FieldMarker::Separate), ""));
            let mut first = true;
            for row in rows {
                if !first {
                    para.runs.push(field_run(None, "\n"));
                }
                // "entry\tN" — the row the builder writes: the entry run ENDS with the
                // tab, the number is its own run. An inline row ("entry  N") has no tab.
                match row.split_once('\t') {
                    Some((text, num)) => {
                        para.runs.push(field_run(None, &format!("{text}\t")));
                        para.runs.push(field_run(None, num));
                    }
                    None => para.runs.push(field_run(None, row)),
                }
                first = false;
            }
            para.runs.push(field_run(Some(FieldMarker::End), ""));
            para.fields.push(DocxField::new(r#" TOC \o "1-3" \h "#));
            para
        };

        let mut body = DocxBody::default();
        body.blocks
            .push(DocxBlock::Paragraph(toc_para(&["Alpha\t1", "  Beta\t12"])));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let laid = &pages[0].paragraphs[0];
        assert_eq!(laid.lines.len(), 2, "one row per entry");
        let right = pages[0].layout.content_x + pages[0].layout.content_width;
        for line in &laid.lines {
            // The last char of the row is the number's last digit, its RIGHT edge ON the
            // column edge (x is the glyph's left edge — add its advance).
            let last = line.chars.last().unwrap();
            let advance = engine.font_library.char_advance(last.ch, last.font_size_pt) * PT_TO_PX;
            assert!(
                (last.x + advance - right).abs() < 1.0,
                "the number's right edge is the column edge: {} vs {right} (char {:?})",
                last.x + advance,
                last.ch
            );
            let leader = line.leader.expect("the row records its leader band");
            assert!(leader.0 > line.chars[0].x, "the band starts after the text");
            assert!(leader.1 <= right + 0.5);
        }

        // The painter draws the dots: the band between text and number carries ink on a
        // painted canvas where the model's own chars put none.
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        // The painter's dots: the recorded band is what paint_line walks — wide enough
        // for at least one leader dot, inside the column, after the text. (The host
        // test canvas has no font library — draw_text_weighted is a no-op there — so
        // the ink itself is the browser gate's pixel check.)
        let line = &laid.lines[0];
        let leader = line.leader.unwrap();
        assert!(
            leader.1 - leader.0 >= 6.0,
            "the band fits a dot pitch: {:?}",
            leader
        );
        assert!(leader.0 > line.chars[0].x, "the band starts after the text");

        // Without the tab the row lays out plain: no cell, no leader, no shift.
        let mut body = DocxBody::default();
        body.blocks
            .push(DocxBlock::Paragraph(toc_para(&["Alpha  1"])));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let line = &pages[0].paragraphs[0].lines[0];
        assert!(line.leader.is_none(), "an inline row has no leader band");
        assert!(
            (line.chars.last().unwrap().x - right).abs() > 8.0,
            "an inline number stays inline"
        );
    }

    /// The figures dialog's Leader "none" (R-FIGURES): the instruction's ` \p "none" ` —
    /// the toc builder's one private spelling — keeps the right-aligned number cell but
    /// records NO leader band, so the painter draws no dots.
    #[test]
    fn test_toc_row_leader_none_keeps_the_cell_without_the_band() {
        use wo_ooxml::model::{DocxBlock, DocxField};

        let toc_para = |instruction: &str| {
            let mut para = DocxParagraph::default();
            para.runs.push(field_run(
                Some(FieldMarker::Begin {
                    dirty: false,
                    locked: false,
                }),
                "",
            ));
            para.runs.push(field_run(
                Some(FieldMarker::Instruction(instruction.into())),
                "",
            ));
            para.runs.push(field_run(Some(FieldMarker::Separate), ""));
            para.runs.push(field_run(None, "Figure 1\t"));
            para.runs.push(field_run(None, "7"));
            para.runs.push(field_run(Some(FieldMarker::End), ""));
            para.fields.push(DocxField::new(instruction));
            para
        };

        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(toc_para(
            r#" TOC \c "Figure" \h \p "none" "#,
        )));
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let laid = &pages[0].paragraphs[0];
        let right = pages[0].layout.content_x + pages[0].layout.content_width;
        let line = &laid.lines[0];
        // The cell still right-aligns (the number's right edge on the column edge)…
        let last = line.chars.last().unwrap();
        let advance = engine.font_library.char_advance(last.ch, last.font_size_pt) * PT_TO_PX;
        assert!(
            (last.x + advance - right).abs() < 1.0,
            "leader none keeps the right-aligned cell: {} vs {right}",
            last.x + advance
        );
        // …but no band is recorded, so paint draws no dots.
        assert!(line.leader.is_none(), "leader none records no leader band");

        // The default spelling (no ` \p ` switch) keeps the band.
        let mut body = DocxBody::default();
        body.blocks
            .push(DocxBlock::Paragraph(toc_para(r#" TOC \c "Figure" \h "#)));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert!(
            pages[0].paragraphs[0].lines[0].leader.is_some(),
            "the default leader is dots"
        );
    }

    // ── Notes: reference marks and the notes area at the page foot ──────

    /// The verbatim part parses to `(id, note text)`: Word's separators yield nothing, a
    /// note's `<w:t>` runs concatenate, entities come back unescaped, and a
    /// `<w:footnoteRef/>` inside a note is not a `<w:footnote>` element.
    #[test]
    fn footnote_note_texts_read_the_verbatim_part() {
        let raw = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:footnotes>\
<w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>\
<w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>\
<w:footnote w:id=\"1\"><w:p><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:footnoteRef/></w:r>\
<w:r><w:t xml:space=\"preserve\">See </w:t></w:r><w:r><w:t>Smith &amp; Co &lt;Ltd&gt;</w:t></w:r></w:p></w:footnote>\
<w:footnote w:id=\"2\"><w:p><w:r><w:t>two</w:t></w:r></w:p></w:footnote>\
</w:footnotes>";
        let notes = footnote_note_texts(raw);
        assert_eq!(
            notes,
            vec![
                (1, "See Smith & Co <Ltd>".to_string()),
                (2, "two".to_string())
            ],
            "the separators carry no note, the texts concatenate unescaped: {notes:?}"
        );
        // No part at all: no notes — the honest empty.
        assert!(footnote_note_texts("").is_empty());
    }

    /// A superscript run (a footnote's reference mark, an endnote's display mark) lays its
    /// glyphs raised above the line box and at Word's smaller size, the plain text around it
    /// untouched — what the painter draws, so the pixels need no per-frame knowledge.
    #[test]
    fn a_superscript_run_raises_and_shrinks_its_glyphs() {
        use wo_ooxml::model::DocxRun;

        let (mut engine, lib) = test_fonts();
        let mut para = DocxParagraph::default();
        let plain = DocxRun {
            text: "abc".into(),
            ..DocxRun::default()
        };
        para.runs.push(plain);
        let mark = DocxRun {
            text: "1".into(),
            vertical_alignment: Some(VerticalAlignment::Superscript),
            ..DocxRun::default()
        };
        para.runs.push(mark);
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let line = &pages[0].paragraphs[0].lines[0];
        let plain_c = &line.chars[0];
        let mark_c = line.chars.last().expect("the mark is laid");
        assert_eq!(mark_c.ch, '1');
        assert!(
            (mark_c.font_size_pt - plain_c.font_size_pt * SUPERSCRIPT_SCALE).abs() < 0.01,
            "the mark draws smaller: {} vs {}",
            mark_c.font_size_pt,
            plain_c.font_size_pt
        );
        assert!(
            (mark_c.y - (plain_c.y - plain_c.font_size_pt * PT_TO_PX * SUPERSCRIPT_RAISE)).abs()
                < 0.01,
            "the mark raises above the line box: {} vs {}",
            mark_c.y,
            plain_c.y
        );

        // And the pixels say so: the mark's ink starts above the plain glyphs' ink.
        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        canvas.set_font_library(lib);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let height = pages[0].layout.height_px;
        let top_ink = |x0: u32, x1: u32| -> u32 {
            for y in 0..height {
                for x in x0..x1 {
                    let (r, g, _b, _) = canvas.get_pixel(x, y);
                    if r < 128 && g < 128 {
                        return y;
                    }
                }
            }
            height
        };
        let (mark_top, plain_top) = (
            top_ink(mark_c.x as u32, (mark_c.x + 8.0) as u32),
            top_ink(plain_c.x as u32, (plain_c.x + 8.0) as u32),
        );
        assert!(
            mark_top < plain_top,
            "the raised mark's ink starts higher: {mark_top} vs {plain_top}"
        );
    }

    /// A subscript run (Word's `w:vertAlign=subscript`): the glyphs draw small AND below
    /// the line box — the declared gap (gate/subscript.cjs pinned the same-baseline lag,
    /// "only the superscript raise exists") closed 2026-12-16. The plain neighbors stay put,
    /// the subscript mark's ink starts LOWER than theirs.
    #[test]
    fn a_subscript_run_lowers_and_shrinks_its_glyphs() {
        use wo_ooxml::model::DocxRun;

        let (mut engine, _lib) = test_fonts();
        let mut para = DocxParagraph::default();
        let plain = DocxRun {
            text: "abc".into(),
            ..DocxRun::default()
        };
        para.runs.push(plain);
        let mark = DocxRun {
            text: "2".into(),
            vertical_alignment: Some(VerticalAlignment::Subscript),
            ..DocxRun::default()
        };
        para.runs.push(mark);
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let line = &pages[0].paragraphs[0].lines[0];
        let plain_c = &line.chars[0];
        let mark_c = line.chars.last().expect("the mark is laid");
        assert_eq!(mark_c.ch, '2');
        assert!(
            (mark_c.font_size_pt - plain_c.font_size_pt * SUPERSCRIPT_SCALE).abs() < 0.01,
            "the subscript draws smaller: {} vs {}",
            mark_c.font_size_pt,
            plain_c.font_size_pt
        );
        assert!(
            (mark_c.y - (plain_c.y - plain_c.font_size_pt * PT_TO_PX * SUBSCRIPT_RAISE)).abs()
                < 0.01,
            "the subscript lowers below the line box: {} vs {}",
            mark_c.y,
            plain_c.y
        );
        assert!(
            mark_c.y > plain_c.y,
            "the lowered mark's y sits BELOW the plain glyphs: {} vs {}",
            mark_c.y,
            plain_c.y
        );
    }

    /// The notes area: a body with a footnote reference and the part lays it at the foot of
    /// the page's content box — the rule first, then the note's line with the number the
    /// reference shows and the note's text from the part; a page without references lays
    /// none; and the painter really draws rule and text there (pixel check).
    #[test]
    fn the_notes_area_lays_at_the_page_foot_and_paints() {
        use wo_ooxml::model::DocxRun;

        let (mut engine, lib) = test_fonts();
        let mut para = DocxParagraph::default();
        let plain = DocxRun {
            text: "abc def".into(),
            ..DocxRun::default()
        };
        para.runs.push(plain);
        let mark = DocxRun {
            text: "1".into(),
            footnote_rid: Some("1".into()),
            vertical_alignment: Some(VerticalAlignment::Superscript),
            ..DocxRun::default()
        };
        para.runs.push(mark);
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        body.footnotes_raw = Some(
            "<?xml version=\"1.0\"?><w:footnotes>\
<w:footnote w:type=\"separator\" w:id=\"-1\"/><w:footnote w:id=\"1\"><w:p><w:r><w:footnoteRef/></w:r>\
<w:r><w:t>See Smith</w:t></w:r></w:p></w:footnote></w:footnotes>"
                .into(),
        );
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let area = engine.note_area(0).expect("the page lays its notes area");
        let pl = &pages[0].layout;
        let foot = pl.content_y + pl.content_height;
        let line_h = NOTES_FONT_PT * LINE_HEIGHT_FACTOR * PT_TO_PX;
        assert_eq!(area.notes.len(), 1, "{area:?}");
        assert_eq!(area.notes[0].number, "1", "the number the reference shows");
        assert_eq!(area.notes[0].text, "See Smith", "the note's text");
        assert!(
            (area.notes[0].y + line_h - foot).abs() < 0.01,
            "at the foot"
        );
        assert!(
            (area.separator_y + NOTES_RULE_GAP_PX - area.notes[0].y).abs() < 0.01,
            "the rule a gap above the notes"
        );
        assert!((area.x - pl.content_x).abs() < 0.01);
        assert!((area.separator_w - NOTES_SEPARATOR_PT * PT_TO_PX).abs() < 0.01);
        // A page without references lays none — even with the part present.
        assert!(engine.note_area(99).is_none());

        let mut canvas = Canvas::new(pages[0].layout.width_px, pages[0].layout.height_px);
        canvas.set_font_library(lib);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let dark = |x: u32, y: u32| -> bool {
            let (r, g, _b, _) = canvas.get_pixel(x, y);
            r < 128 && g < 128
        };
        // The separator rule: dark along its width, white just above and below it.
        let sy = area.separator_y.floor() as u32;
        assert!(
            dark(area.x as u32 + 2, sy) && dark((area.x + 40.0) as u32, sy),
            "no rule at the foot"
        );
        assert!(!dark(area.x as u32 + 2, sy - 2) && !dark(area.x as u32 + 2, sy + 2));
        // The note's text: ink inside the note's line box, none above the rule.
        let note_band_has_ink = (0..40u32).any(|dx| {
            (0..line_h as u32).any(|dy| dark(area.x as u32 + dx, area.notes[0].y as u32 + dy))
        });
        assert!(note_band_has_ink, "the note's text never drew");
        let above_rule_has_ink = (0..40u32).any(|dx| {
            (0..(NOTES_RULE_GAP_PX - 2.0) as u32).any(|dy| dark(area.x as u32 + dx, sy - 2 - dy))
        });
        assert!(
            !above_rule_has_ink,
            "ink above the rule: nothing lays there"
        );
    }

    /// Word's parsed references carry no number text: the notes area still shows a line per
    /// reference, its id standing in as the number, with the note text from the part.
    #[test]
    fn a_parsed_reference_numbers_its_note_by_id() {
        use wo_ooxml::model::DocxRun;

        let mut engine = LayoutEngine::new();
        let mut para = DocxParagraph::default();
        let mark = DocxRun {
            footnote_rid: Some("3".into()),
            ..DocxRun::default()
        };
        para.runs.push(mark);
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));
        body.footnotes_raw = Some(
            "<w:footnotes><w:footnote w:id=\"3\"><w:p><w:r><w:t>parsed</w:t></w:r></w:p>\
</w:footnote></w:footnotes>"
                .into(),
        );
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let area = engine.note_area(0).expect("lays");
        assert_eq!(area.notes[0].number, "3", "{area:?}");
        assert_eq!(area.notes[0].text, "parsed");
        // At the foot of the page's content box, like every notes area.
        let pl = &pages[0].layout;
        let line_h = NOTES_FONT_PT * LINE_HEIGHT_FACTOR * PT_TO_PX;
        assert!(
            (area.notes[0].y + line_h - (pl.content_y + pl.content_height)).abs() < 0.01,
            "{area:?}"
        );
    }

    // ── Page furniture: the header and footer bands ────────────────────

    /// A furniture region holding one paragraph of `text`.
    fn region(text: &str) -> HeaderFooter {
        HeaderFooter {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.into(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            style_id: None,
        }
    }

    /// The band's laid-out text (its paragraphs' chars, in flow order).
    fn band_text(band: &[LaidOutParagraph]) -> String {
        band.iter()
            .flat_map(|p| p.lines.iter())
            .flat_map(|l| l.chars.iter())
            .map(|c| c.ch)
            .collect()
    }

    /// Dark-ink pixel count of a canvas rect.
    fn ink_count(canvas: &Canvas, x0: u32, x1: u32, y0: u32, y1: u32) -> u32 {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let (r, g, _b, _) = canvas.get_pixel(x, y);
                if r < 128 && g < 128 {
                    n += 1;
                }
            }
        }
        n
    }

    /// The topmost dark-ink row of a canvas column strip, from `y0` down (`height` when it is
    /// blank) — the caller scopes the band it cares about.
    fn top_ink_row(canvas: &Canvas, y0: u32, height: u32, x0: u32, x1: u32) -> u32 {
        for y in y0..height {
            for x in x0..x1 {
                let (r, g, _b, _) = canvas.get_pixel(x, y);
                if r < 128 && g < 128 {
                    return y;
                }
            }
        }
        height
    }

    /// The furniture: the default header and footer paint on EVERY page — the header band
    /// above the content box, top-anchored at Word's header distance, the footer band below
    /// it, bottom-anchored at Word's footer distance — and the body never moves. The section
    /// then picks a page's region: a different first page leaves the FIRST page's bands empty
    /// (there is no first-page region in the model — Word does not fall back to the default
    /// there), even-and-odd leaves the EVEN page's empty, and a `SectionProperties` slot that
    /// IS set paints on its page.
    #[test]
    fn the_furniture_lays_both_bands_and_the_section_picks_the_page_s_region() {
        let para = |text: &str, break_before: bool| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: text.into(),
                ..Default::default()
            });
            p.properties.page_break_before = break_before;
            p
        };
        let (mut engine, _lib) = test_fonts();
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para("one", false)));
        body.blocks.push(DocxBlock::Paragraph(para("two", true)));
        body.header = Some(region("every page"));
        body.footer = Some(region("the foot"));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert_eq!(pages.len(), 2, "two pages");
        for (i, page) in pages.iter().enumerate() {
            let f = engine.furniture(i).expect("every page has furniture");
            assert_eq!(band_text(&f.header), "every page", "page {}", i + 1);
            assert_eq!(band_text(&f.footer), "the foot", "page {}", i + 1);
            let h = &f.header[0];
            assert!(
                (h.lines[0].chars[0].x - page.layout.content_x).abs() < 0.01,
                "the band starts at the content box's left edge"
            );
            assert!(
                (h.y - HEADER_DIST_PX).abs() < 0.01,
                "the header band's top is Word's header distance"
            );
            let ft = &f.footer[0];
            assert!(
                (ft.y + ft.height - (page.layout.height_px as f32 - FOOTER_DIST_PX)).abs() < 0.01,
                "the footer band's last line ends at Word's footer distance"
            );
            // The furniture is not body flow: the body's first line is still at the content
            // box's top, exactly where it laid out with no header and no footer.
            assert!((page.paragraphs[0].y - page.layout.content_y).abs() < 0.01);
        }
        assert!(
            engine.furniture(99).is_none(),
            "an out-of-range page has no furniture"
        );

        // A different first page: the first page has no first-page region, so its bands paint
        // nothing; the second page keeps the default pair.
        body.raw_sect_pr = Some("<w:sectPr><w:titlePg/></w:sectPr>".into());
        engine.layout_document(&body, "A4", "portrait", 72.0);
        let first = engine.furniture(0).expect("page 1");
        assert!(
            first.header.is_empty() && first.footer.is_empty(),
            "{first:?}"
        );
        let second = engine.furniture(1).expect("page 2");
        assert_eq!(band_text(&second.header), "every page");
        assert_eq!(band_text(&second.footer), "the foot");

        // Even and odd: the even page has no even region, so its bands paint nothing; the odd
        // (first) page keeps the default pair.
        body.raw_sect_pr = Some("<w:sectPr><w:evenAndOddHeaders/></w:sectPr>".into());
        engine.layout_document(&body, "A4", "portrait", 72.0);
        assert_eq!(
            band_text(&engine.furniture(0).unwrap().header),
            "every page"
        );
        let second = engine.furniture(1).expect("page 2");
        assert!(
            second.header.is_empty() && second.footer.is_empty(),
            "{second:?}"
        );

        // A `SectionProperties` slot that IS set paints on its page: the first page's header,
        // the even page's footer.
        if let DocxBlock::Paragraph(p) = &mut body.blocks[0] {
            p.section_properties = Some(wo_ooxml::model::SectionProperties {
                header_first: Some(region("first page")),
                footer_even: Some(region("even foot")),
                ..Default::default()
            });
        }
        body.raw_sect_pr = Some("<w:sectPr><w:titlePg/><w:evenAndOddHeaders/></w:sectPr>".into());
        engine.layout_document(&body, "A4", "portrait", 72.0);
        let first = engine.furniture(0).expect("page 1");
        assert_eq!(band_text(&first.header), "first page");
        assert!(first.footer.is_empty(), "no footer_first: {first:?}");
        let second = engine.furniture(1).expect("page 2");
        assert!(second.header.is_empty(), "no header_even: {second:?}");
        assert_eq!(band_text(&second.footer), "even foot");
    }

    /// The painter really draws the furniture, and only there: the bands above and below the
    /// content box are blank while the document has no header and no footer, gain ink when it
    /// has them, and the body's own ink never moves (pixel check, host rasterizer).
    #[test]
    fn the_painter_draws_the_bands_and_never_moves_the_body() {
        let (mut engine, lib) = test_fonts();
        let mut body = DocxBody::default();
        let mut p = DocxParagraph::default();
        p.runs.push(DocxRun {
            text: "body text".into(),
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Paragraph(p));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let pl = pages[0].layout.clone();
        let mut canvas = Canvas::new(pl.width_px, pl.height_px);
        canvas.set_font_library(lib);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let strip = (pl.content_x as u32, (pl.content_x + 300.0) as u32);
        let foot = (pl.content_y + pl.content_height) as u32;
        let body_top = top_ink_row(&canvas, pl.content_y as u32, pl.height_px, strip.0, strip.1);
        assert!(
            body_top >= pl.content_y as u32,
            "the body's ink starts inside the content box: {body_top}"
        );
        assert_eq!(
            ink_count(&canvas, strip.0, strip.1, 0, pl.content_y as u32),
            0,
            "no header band without a header"
        );
        assert_eq!(
            ink_count(&canvas, strip.0, strip.1, foot, pl.height_px),
            0,
            "no footer band without a footer"
        );

        // The regions land: ink appears in both bands, and the body's ink stays where it was.
        body.header = Some(region("hdr"));
        body.footer = Some(region("ftr"));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        assert!(
            ink_count(&canvas, strip.0, strip.1, 0, pl.content_y as u32) > 0,
            "the header band drew nothing"
        );
        assert!(
            ink_count(&canvas, strip.0, strip.1, foot, pl.height_px) > 0,
            "the footer band drew nothing"
        );
        assert_eq!(
            top_ink_row(&canvas, pl.content_y as u32, pl.height_px, strip.0, strip.1),
            body_top,
            "the body's ink never moves"
        );

        // The watermark's grey is furniture ink too: the header's second paragraph, large and
        // silver, drawn behind the body (never over its glyphs).
        body.header = Some(HeaderFooter {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "hdr".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "DRAFT".into(),
                        color: Some("C0C0C0".into()),
                        font_size: Some(144),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            ],
            style_id: None,
        });
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        engine.render_page_to_canvas(
            &pages[0],
            engine.comment_marks(0),
            engine.revision_marks(0),
            engine.field_marks(0),
            engine.note_area(0),
            engine.furniture(0),
            &mut canvas,
        );
        let grey = |x0: u32, x1: u32, y0: u32, y1: u32| -> u32 {
            let mut n = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let (r, g, b, _) = canvas.get_pixel(x, y);
                    if (150..215).contains(&r)
                        && (r as i16 - g as i16).abs() <= 6
                        && (g as i16 - b as i16).abs() <= 6
                    {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(
            grey(0, pl.width_px, 0, pl.content_y as u32) > 100,
            "the watermark's silver drew in the header band"
        );
        assert_eq!(
            top_ink_row(&canvas, pl.content_y as u32, pl.height_px, strip.0, strip.1),
            body_top,
            "the watermark never moves the body's ink"
        );
    }

    /// A floated image positions at the left margin, and text wraps around it with a.
    /// narrowed line width.
    #[test]
    fn a_floated_image_positions_at_left_margin_and_text_wraps() {
        use wo_ooxml::model::{DocxImage, DocxImageFloat};

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::new();

        // Add a paragraph
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "This is some text that will wrap around the float.".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });

        // Add a floated image
        body.blocks.push(DocxBlock::Image(DocxImage {
            bytes: vec![1, 2, 3, 4],
            width_emu: 12700 * 100, // 100 pixels wide
            height_emu: 12700 * 50, // 50 pixels high
            wrap_mode: "square".to_string(),
            float: Some(DocxImageFloat {
                align: "left".to_string(),
                offset_x: 0,
                offset_y: 0,
            }),
        }));

        // Add another paragraph
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "This is more text that wraps.".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });

        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert!(!pages.is_empty(), "Should have at least one page");

        // Check that the floated image is positioned at the left margin
        let page = &pages[0];
        assert!(!page.images.is_empty(), "Should have at least one image");
        let img = &page.images[0];
        assert!(
            img.x < page.layout.content_x + 1.0,
            "Floated image should be at left margin"
        );
        assert!(img.float.is_some(), "Image should have float info");

        // The image width should be ~133.33 pixels (100 points * 4/3)
        let img_w_px = img.width;
        assert!(
            (img_w_px - 133.333).abs() < 1.0,
            "Image width should be ~133.33px (100 points)"
        );

        // Text in the following paragraphs should be laid out - we can't easily verify
        // the narrowed width without more complex assertions, but at least verify
        // the layout didn't crash
        assert!(!page.paragraphs.is_empty(), "Should have paragraphs");
    }

    /// `layout_paragraph` wraps text around a `LaidOutFloat` rect: a line whose box overlaps
    /// a `left` float's vertical band starts at the float's right edge and wraps within the
    /// remaining column; a line beside a `right` float keeps the paragraph's left edge but
    /// clips at the float's left edge; and a line below the float's bottom resumes the full
    /// column — the `square` wrap the shapes family's controls name. The same text without a
    /// float lays out on fewer, full-width lines.
    #[test]
    fn layout_paragraph_wraps_text_around_a_laid_out_float() {
        use wo_ooxml::model::{DocxParagraph, DocxRun};

        let (mut engine, _) = test_fonts();
        let para = DocxParagraph {
            runs: vec![DocxRun {
                text: "The quick brown fox jumps over the lazy dog. ".repeat(12),
                ..Default::default()
            }],
            ..Default::default()
        };
        // A 200×120 px `left` float at the top of a 600 px-wide column.
        let left = [LaidOutFloat {
            align: "left".into(),
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 120.0,
            wrap_mode: "square".into(),
        }];
        let (wrapped, _) = engine.layout_paragraph(
            &para,
            BlockPath::default(),
            0.0,    // start_y
            0.0,    // indent_px
            0.0,    // first_indent_px
            600.0,  // max_width_px
            5000.0, // max_y
            12.0,   // default_fs_pt
            14.4,   // line_h_pt
            &left,
        );
        let wrapped = &wrapped[0].lines;

        // A line at the side of the float starts at its right edge and wraps inside the
        // narrowed column (never across the float).
        let beside: Vec<_> = wrapped.iter().filter(|l| l.y < 120.0).collect();
        assert!(!beside.is_empty(), "some lines sit beside the float");
        for l in &beside {
            assert!(
                (l.x - 200.0).abs() < 0.01,
                "a line at a left float's side starts at its right edge (x={})",
                l.x
            );
            assert!(
                l.x + l.width <= 600.0 + 0.01,
                "the side line wraps within the narrowed column (right={})",
                l.x + l.width
            );
        }

        // A line below the float's band returns to the paragraph's left edge and runs wide.
        let below: Vec<_> = wrapped.iter().filter(|l| l.y >= 120.0).collect();
        assert!(!below.is_empty(), "text resumes below the float's band");
        for l in &below {
            assert!(
                (l.x - 0.0).abs() < 0.01 && l.width > 500.0,
                "a line below the float resumes the full column (x={}, w={})",
                l.x,
                l.width
            );
        }

        // The same text with no float: fewer, full-width lines from the paragraph's edge.
        let (plain, _) = engine.layout_paragraph(
            &para,
            BlockPath::default(),
            0.0,
            0.0,
            0.0,
            600.0,
            5000.0,
            12.0,
            14.4,
            &[],
        );
        assert!(
            plain[0].lines.len() < wrapped.len(),
            "no float -> fewer lines (plain {} vs wrapped {})",
            plain[0].lines.len(),
            wrapped.len()
        );
        assert!(
            plain[0].lines.iter().all(|l| (l.x - 0.0).abs() < 0.01),
            "no float -> every line starts at the paragraph's left edge"
        );

        // A `right` float mirrors the narrowing from the paragraph's right edge.
        let right = [LaidOutFloat {
            align: "right".into(),
            x: 400.0,
            y: 0.0,
            width: 200.0,
            height: 120.0,
            wrap_mode: "square".into(),
        }];
        let (rwrapped, _) = engine.layout_paragraph(
            &para,
            BlockPath::default(),
            0.0,
            0.0,
            0.0,
            600.0,
            5000.0,
            12.0,
            14.4,
            &right,
        );
        for l in rwrapped[0].lines.iter().filter(|l| l.y < 120.0) {
            assert!(
                (l.x - 0.0).abs() < 0.01,
                "a line beside a right float keeps the paragraph's left edge"
            );
            assert!(
                l.x + l.width <= 400.0 + 0.01,
                "lines beside a right float clip at its left edge (right={})",
                l.x + l.width
            );
        }
    }

    /// Pin for the merged wrap impl (cfcd7a53): the model's `wrap_mode` reaches the line
    /// breaker — `square` narrows the band's lines at the rect's edge, while `none` and
    /// `top-and-bottom` never narrow a line's sides: their layout is exactly the no-float
    /// baseline (the shapes family's `wrapping` control rests on this contract).
    #[test]
    fn wrap_mode_contract_square_narrows_none_and_top_and_bottom_do_not() {
        use wo_ooxml::model::{DocxParagraph, DocxRun};

        let (mut engine, _) = test_fonts();
        let para = DocxParagraph {
            runs: vec![DocxRun {
                text: "The quick brown fox jumps over the lazy dog. ".repeat(12),
                ..Default::default()
            }],
            ..Default::default()
        };
        let float = |wrap_mode: &str| LaidOutFloat {
            align: "left".into(),
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 120.0,
            wrap_mode: wrap_mode.into(),
        };
        // `(start x, width)` of every line of `para` in a 600 px column.
        let mut geometry = |floats: &[LaidOutFloat]| -> Vec<(f32, f32)> {
            let (out, _) = engine.layout_paragraph(
                &para,
                BlockPath::default(),
                0.0,
                0.0,
                0.0,
                600.0,
                5000.0,
                12.0,
                14.4,
                floats,
            );
            out[0].lines.iter().map(|l| (l.x, l.width)).collect()
        };

        let plain = geometry(&[]);
        for mode in ["none", "top-and-bottom"] {
            // Neither mode narrows a side: line-identical to the no-float baseline.
            let laid = geometry(&[float(mode)]);
            assert_eq!(laid.len(), plain.len(), "{mode}: same count as no float");
            assert_eq!(laid[0], plain[0], "{mode}: first line off the baseline");
            assert_eq!(
                laid.last(),
                plain.last(),
                "{mode}: tail line off the baseline"
            );
        }
        // `square` wraps: band lines start at the rect's right edge -> more, narrower lines.
        let square = geometry(&[float("square")]);
        assert!(
            square.len() > plain.len(),
            "square: narrower lines -> more lines"
        );
        assert_eq!(
            square[0].0, 200.0,
            "square: first band line at the float's edge"
        );
    }

    /// A floating shape is laid out beside the floats: its rect sits at the requested margin
    /// (EMU → px, right-aligned to the content box), the engine's per-page shape list carries
    /// it with its Z-order, and the body text still flows beside it.
    #[test]
    fn a_floating_shape_lays_out_beside_the_floats() {
        use wo_ooxml::model::{DocxShape, DocxShapeFloat};

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::new();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Text that wraps around the floating shape.".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.shapes.push(DocxShape {
            shape_type: "roundRect".to_string(),
            width_emu: 12700 * 100, // 100 pt wide
            height_emu: 12700 * 50, // 50 pt high
            float: Some(DocxShapeFloat {
                align: "right".to_string(),
                offset_x: 0,
                offset_y: 0,
            }),
            ..Default::default()
        });

        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert_eq!(pages.len(), 1, "one page");
        let page = &pages[0];

        // The shape tree's laid-out rect rides the engine, one slice per page.
        let laid = engine.shapes(0);
        assert_eq!(laid.len(), 1, "the shape is laid out once");
        let shape = &laid[0];
        assert_eq!(shape.shape_type, "roundRect");
        assert_eq!(shape.z, 0, "first shape in the tree = z-order 0");
        assert!(shape.x >= page.layout.content_x, "at/after the left margin");

        // EMU → px: width_emu / 12700 × 4/3.
        assert!((shape.width - 133.333).abs() < 1.0, "100 pt ≈ 133.33 px");
        assert!((shape.height - 66.666).abs() < 1.0, "50 pt ≈ 66.67 px");

        // Right-aligned float: the shape's right edge is the content box's right edge.
        let content_right = page.layout.content_x + page.layout.content_width;
        assert!(
            (shape.x + shape.width - content_right).abs() < 1.0,
            "right-aligned to the content box (right edge {})",
            shape.x + shape.width
        );

        // Wrapping still lays out the paragraph (text flows beside the shape).
        assert!(!page.paragraphs.is_empty(), "text wraps beside the shape");
    }

    /// `shape_rect` is THE placement rule — the layout pre-pass and the `draw-select`
    /// hit-test both derive a shape's page rect through it: the side from the float's
    /// `align`, the offsets EMU → px over the content box, kept inside the page.
    #[test]
    fn shape_rect_places_a_shape_at_its_float_side_and_offsets() {
        use wo_ooxml::model::{DocxShape, DocxShapeFloat};
        let pl = default_page_layout();
        let at = |align: &str, off_x: u32, off_y: u32| {
            let (x, y, w, h) = shape_rect(
                &DocxShape {
                    shape_type: "rect".into(),
                    width_emu: 9525 * 100,
                    height_emu: 9525 * 50,
                    float: Some(DocxShapeFloat {
                        align: align.into(),
                        offset_x: off_x,
                        offset_y: off_y,
                    }),
                    ..Default::default()
                },
                &pl,
                pl.content_y,
            );
            (x, y, w, h)
        };
        // A left float sits at the content box's left edge plus its offset (EMU ÷ 9525 = px).
        let (x, y, w, h) = at("left", 9525 * 30, 9525 * 20);
        assert!((x - (pl.content_x + 30.0)).abs() < 0.01, "{x}");
        assert!((y - (pl.content_y + 20.0)).abs() < 0.01, "{y}");
        assert!((w - 100.0).abs() < 0.01 && (h - 50.0).abs() < 0.01);
        // A right float's right edge is the content box's right edge (the offset rides along
        // as the margin choice, never a second displacement).
        let (x, _, w, _) = at("right", 9525 * 500, 0);
        assert!(
            (x + w - (pl.content_x + pl.content_width)).abs() < 0.01,
            "right-aligned to the content box"
        );
        // A centred float shares the content box's centre.
        let (x, _, w, _) = at("center", 0, 0);
        assert!(
            (x + w / 2.0 - (pl.content_x + pl.content_width / 2.0)).abs() < 0.01,
            "centred on the content box"
        );
    }

    /// End to end: a shape in the tree lays out ON the page — a positioned rect in the
    /// engine's per-page shape list AND a raster among the page's images (the painter draws
    /// the images first, so the shape appears behind the text).
    #[test]
    fn an_inserted_shape_lays_out_positioned_and_rasterized() {
        use wo_ooxml::model::{DocxShape, DocxShapeFloat};
        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::new();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Body text the shape floats over.".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.shapes.push(DocxShape {
            shape_type: "rect".into(),
            width_emu: 9525 * 120,
            height_emu: 9525 * 80,
            float: Some(DocxShapeFloat {
                align: "left".into(),
                offset_x: 9525 * 10,
                offset_y: 9525 * 5,
            }),
            fill: Some("2E74B5".into()),
            selected: true,
            wrap_mode: "square".into(),
            ..Default::default()
        });

        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert_eq!(pages.len(), 1);
        // The positioned rect: at its float side and offsets, selected.
        let laid = engine.shapes(0);
        assert_eq!(laid.len(), 1, "the shape is laid out once");
        let s = &laid[0];
        assert!(
            (s.x - (pages[0].layout.content_x + 10.0)).abs() < 0.01,
            "x at the offset ({})",
            s.x
        );
        assert!(
            (s.y - (pages[0].layout.content_y + 5.0)).abs() < 0.01,
            "y at the offset ({})",
            s.y
        );
        assert!((s.width - 120.0).abs() < 0.01 && (s.height - 80.0).abs() < 0.01);
        assert!(s.selected);
        // The raster: a real PNG among the page's images, at the same rect.
        let img = pages[0]
            .images
            .iter()
            .find(|i| i.width_emu == 9525 * 120)
            .expect("the shape rasterized onto the page");
        assert_eq!(&img.bytes[..4], &[0x89, b'P', b'N', b'G'], "a PNG");
        assert!((img.x - s.x).abs() < 0.01 && (img.y - s.y).abs() < 0.01);
        assert!((img.width - 120.0).abs() < 0.01 && (img.height - 80.0).abs() < 0.01);
    }

    /// The `draw-select` hit-test: the point inside the TOPMOST shape wins (a later tree
    /// entry draws in front of an earlier one), a point under no rect misses.
    #[test]
    fn hit_test_shape_returns_the_topmost_shape_under_the_point() {
        use wo_ooxml::model::{DocxShape, DocxShapeFloat};
        let shape = |off_x: u32| DocxShape {
            shape_type: "rect".into(),
            width_emu: 9525 * 100,
            height_emu: 9525 * 50,
            float: Some(DocxShapeFloat {
                align: "left".into(),
                offset_x: off_x,
                offset_y: 0,
            }),
            ..Default::default()
        };
        // Two overlapping shapes: [0] at the left edge, [1] 30 px further right — both own
        // the point 60 px in, so the LATER one (in front) wins.
        let shapes = vec![shape(0), shape(9525 * 30)];
        let pl = default_page_layout();
        let inside = (pl.content_x + 60.0, pl.content_y + 25.0);
        assert_eq!(
            hit_test_shape(&shapes, inside.0, inside.1),
            Some(1),
            "the topmost (last) shape under the point"
        );
        // A point only the FIRST shape owns (past the second's right edge).
        let only_first = pl.content_x + 10.0;
        assert_eq!(
            hit_test_shape(&shapes, only_first, pl.content_y + 10.0),
            Some(0)
        );
        // A point under no rect misses.
        assert_eq!(hit_test_shape(&shapes, 0.0, 0.0), None, "the page margin");
        assert_eq!(
            hit_test_shape(&shapes, pl.content_x + 300.0, pl.content_y + 25.0),
            None,
            "past both shapes"
        );
    }

    /// End to end: a floated `DocxImage` enters the line breaker's wrap set, so the paragraph
    /// that follows it wraps around the laid-out rect — a line over the rect's band is pushed
    /// right of a `left` float, and the paragraph's tail resumes its left edge below the band.
    #[test]
    fn floated_image_end_to_end_wraps_following_paragraph() {
        use wo_ooxml::model::{DocxImage, DocxImageFloat};

        let mut engine = LayoutEngine::new();
        let mut body = DocxBody::new();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "lead-in.".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Image(DocxImage {
            bytes: vec![1, 2, 3, 4],
            width_emu: 12700 * 150, // 150 pt ≈ 200 px
            height_emu: 12700 * 80, // 80 pt ≈ 106 px
            wrap_mode: "square".into(),
            float: Some(DocxImageFloat {
                align: "left".into(),
                offset_x: 0,
                offset_y: 0,
            }),
        }));
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "The quick brown fox jumps over the lazy dog. ".repeat(12),
                ..Default::default()
            }],
            ..Default::default()
        });

        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let page = &pages[0];
        let img = page
            .images
            .iter()
            .find(|i| i.float.is_some())
            .expect("the floated image is laid out");
        assert!(
            (img.x - page.layout.content_x).abs() < 1.0,
            "the float anchors at the content box's left edge"
        );

        // The paragraph after the float: lines over the rect's band start at its right edge.
        let wrap = &page.paragraphs[1];
        let beside: Vec<_> = wrap
            .lines
            .iter()
            .filter(|l| l.y < img.y + img.height && l.y + l.height > img.y)
            .collect();
        assert!(
            !beside.is_empty(),
            "some lines sit beside the laid-out float"
        );
        for l in &beside {
            assert!(
                l.x >= img.x + img.width - 1.0,
                "a line beside a left float starts right of it (x={}, float right={})",
                l.x,
                img.x + img.width
            );
        }

        // The paragraph's tail resumes the full column once it passes the float's bottom.
        let below: Vec<_> = wrap
            .lines
            .iter()
            .filter(|l| l.y >= img.y + img.height)
            .collect();
        if let Some(last) = below.last() {
            assert!(
                last.x < img.x + img.width - 1.0,
                "text below the float returns to the column's left (x={})",
                last.x
            );
        }
    }

    // ── DD-PARAGRAPH: the Paragraph dialog's honored layout ─────────────────────────────────

    /// `w:ind w:right` shrinks the text block: the same text wraps to MORE lines, and no
    /// laid line runs past the content box's right edge minus the right indent.
    #[test]
    fn indent_right_shrinks_the_text_block() {
        let para = |right: Option<i32>| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: "the quick brown fox jumps over the lazy dog again and again".into(),
                ..Default::default()
            });
            p.properties.indent_right = right;
            p
        };
        let (mut engine, _lib) = test_fonts();
        let mut lay = |body: &DocxBody| engine.layout_document(body, "A4", "portrait", 72.0);

        let mut plain = DocxBody::default();
        plain.blocks.push(DocxBlock::Paragraph(para(None)));
        let plain_pages = lay(&plain);
        let mut indented = DocxBody::default();
        indented.blocks.push(DocxBlock::Paragraph(para(Some(5670)))); // 10 cm
        let ind_pages = lay(&indented);

        let plain_lines = &plain_pages[0].paragraphs[0].lines;
        let ind_lines = &ind_pages[0].paragraphs[0].lines;
        assert!(
            ind_lines.len() > plain_lines.len(),
            "a right indent must wrap earlier: {} lines vs {}",
            ind_lines.len(),
            plain_lines.len()
        );
        // 10 cm = 378 px; the content box starts at the 1" margin (96 px).
        let right_edge = 96.0 + plain_pages[0].layout.content_width - 378.0;
        for l in ind_lines {
            let last = l.chars.last().expect("chars on a laid line");
            let line_right = last.x + 8.0; // one glyph box of slack
            assert!(
                line_right <= right_edge + 1.0,
                "line runs to x {} past the indented right edge {}",
                line_right,
                right_edge
            );
        }
    }

    /// `w:ind w:hanging`: the FIRST line starts LEFT of the paragraph's body lines —
    /// laid out as a negative first-line offset, with the body lines at the left indent.
    #[test]
    fn indent_hanging_pulls_the_first_line_left_of_the_body_lines() {
        let para = |hanging: Option<i32>| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: "alpha beta gamma delta epsilon zeta eta theta iota kappa \
                       lambda mu nu xi omicron pi rho sigma tau upsilon"
                    .into(),
                ..Default::default()
            });
            p.properties.indent_left = Some(1134); // 2 cm body indent
            p.properties.indent_hanging = hanging;
            p
        };
        let (mut engine, _lib) = test_fonts();
        let mut lay = |body: &DocxBody| engine.layout_document(body, "A4", "portrait", 72.0);

        let mut with = DocxBody::default();
        with.blocks.push(DocxBlock::Paragraph(para(Some(567)))); // 1 cm hanging
        let pages = lay(&with);
        let lines = &pages[0].paragraphs[0].lines;
        assert!(lines.len() >= 2, "the sample text must wrap to >= 2 lines");
        let cm = |tw: f32| tw * PT_TO_PX / 20.0;
        let body_x = 96.0 + cm(1134.0);
        assert!(
            (lines[0].x - (body_x - cm(567.0))).abs() < 1.0,
            "first line sits 1 cm left of the body indent: x {} vs {}",
            lines[0].x,
            body_x - cm(567.0)
        );
        for l in &lines[1..] {
            assert!(
                (l.x - body_x).abs() < 1.0,
                "body lines sit at the 2 cm indent: x {} vs {}",
                l.x,
                body_x
            );
        }
    }

    /// Which pages carry the laid LINES containing `needle` — (first, last) page index.
    /// Line text is reconstructed from the laid chars, so a whole WORD (never split across
    /// lines by the breaker) identifies a paragraph unambiguously.
    fn word_pages(pages: &[LaidOutPage], needle: &str) -> (usize, usize) {
        let mut first_page = None;
        let mut last_page = None;
        for (pi, page) in pages.iter().enumerate() {
            for para in &page.paragraphs {
                for line in &para.lines {
                    let t: String = line.chars.iter().map(|c| c.ch).collect();
                    if t.contains(needle) {
                        if first_page.is_none() {
                            first_page = Some(pi);
                        }
                        last_page = Some(pi);
                    }
                }
            }
        }
        (
            first_page.unwrap_or_else(|| panic!("needle {needle:?} not laid")),
            last_page.unwrap_or_else(|| panic!("needle {needle:?} not laid")),
        )
    }

    /// `w:keepLines` / orphan control: a multi-line paragraph parked across the page break
    /// moves WHOLE to the next page — its first and last chars share a page (the engine
    /// never splits a body paragraph, which is exactly the guarantee both flags ask for).
    #[test]
    fn keep_lines_and_widow_control_keep_every_line_on_one_page() {
        let mk = |text: &str, keep: bool, widow: bool| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: text.into(),
                ..Default::default()
            });
            p.properties.keep_lines = keep;
            p.properties.widow_control = Some(widow);
            p
        };
        let target = "Kalpha Kbeta Kgamma Kdelta Kepsilon Kzeta Keta Ktheta Kiota Klambda";
        let (mut engine, _lib) = test_fonts();
        let mut lay = |repeats: usize, keep: bool, widow: bool| {
            let mut body = DocxBody::default();
            body.blocks.push(DocxBlock::Paragraph(mk(
                &"filler line ".repeat(repeats),
                false,
                false,
            )));
            body.blocks
                .push(DocxBlock::Paragraph(mk(target, keep, widow)));
            engine.layout_document(&body, "A4", "portrait", 72.0)
        };
        // Sweep the filler until the target parks ON the page break: it ends up whole on
        // page 2 (index 1) while the document stays two pages. The fixture proves the
        // move-whole behavior the two flags need; if a split ever creeps in, the first and
        // last char land on different pages and the assertion catches it.
        let mut repeats = None;
        for r in 200..600 {
            let pages = lay(r, false, false);
            if pages.len() != 2 {
                continue;
            }
            let (fp, lp) = (
                word_pages(&pages, "Kalpha").0,
                word_pages(&pages, "Klambda").1,
            );
            if fp == 1 && lp == 1 {
                repeats = Some(r);
                break;
            }
        }
        let Some(r) = repeats else {
            panic!("no filler length parks the target on the page break");
        };

        for (keep, widow) in [(true, false), (false, true), (true, true)] {
            let pages = lay(r, keep, widow);
            assert_eq!(pages.len(), 2, "fixture: two pages at {} repeats", r);
            let (fp, lp) = (
                word_pages(&pages, "Kalpha").0,
                word_pages(&pages, "Klambda").1,
            );
            assert_eq!(
                fp, lp,
                "keep_lines={} widow_control={}: every line of the target on ONE page",
                keep, widow
            );
        }
    }

    /// DD-COLUMNS: the section's `w:cols` flows the body text column-wise — paragraphs
    /// fill column 1, continue in column 2, then column 3; every column's lines start at
    /// its own left edge; the page carries the `PageCols` the painter draws the divider
    /// from; equal widths + gaps re-assemble the content box.
    #[test]
    fn columns_flow_the_body_down_then_across() {
        let (mut engine, _lib) = test_fonts();
        let mut body = DocxBody {
            raw_sect_pr: Some(r#"<w:sectPr><w:cols w:num="3" w:space="240"/></w:sectPr>"#.into()),
            ..DocxBody::default()
        };
        for i in 0..120 {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: format!("para{i} word"),
                ..Default::default()
            });
            body.blocks.push(DocxBlock::Paragraph(p));
        }
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let p0 = &pages[0];
        let cols = p0.cols.as_ref().expect("a 3-column page carries its cols");
        assert_eq!(cols.num, 3);
        assert!(!cols.sep, "no w:sep in the sectPr, no divider");
        // Equal widths: the three columns and their two gaps re-assemble the box.
        let sum: f32 = cols.widths_px.iter().sum();
        assert!(
            (sum + 2.0 * cols.gap_px - p0.layout.content_width).abs() < 1.0,
            "widths {:?} + gaps {} ≈ content width {}",
            cols.widths_px,
            cols.gap_px,
            p0.layout.content_width
        );
        // Lines land in the three columns: each column's left edge is the first line's
        // x of SOME paragraph (a full flow — 120 one-liners fill all of them).
        for i in 0..3u32 {
            let want = cols.col_x(p0.layout.content_x, i);
            assert!(
                p0.paragraphs
                    .iter()
                    .any(|p| p.lines.first().is_some_and(|l| (l.x - want).abs() < 3.0)),
                "no paragraph starts at column {i}'s edge {want}"
            );
        }
        // Reading order is column-wise: the first paragraph is in column 1, and once a
        // paragraph starts at column 2's edge, everything after stays right of column 1
        // (the flow never jumps back).
        let first_x = p0.paragraphs[0].lines[0].x;
        let col1_x = cols.col_x(p0.layout.content_x, 1);
        let mut seen_col2 = false;
        for p in &p0.paragraphs {
            let x = p.lines[0].x;
            if (x - col1_x).abs() < 3.0 {
                seen_col2 = true;
            } else if seen_col2 {
                assert!(
                    (x - first_x).abs() >= 3.0,
                    "the flow jumped back to column 1 after starting column 2"
                );
            }
        }
        assert!(seen_col2, "the flow reached column 2 at all");
    }

    /// DD-COLUMNS: `w:sep="1"` rides the page's `PageCols` (the painter's divider flag),
    /// an explicit `w:col` width lays the columns at that width packed from the left,
    /// and a single-column section carries NO cols at all (the default flow, unchanged).
    #[test]
    fn cols_flags_and_widths_travel_and_one_column_is_the_default() {
        let (mut engine, _lib) = test_fonts();
        // sep + an explicit per-column width (what the Width field applies).
        let mut body = DocxBody {
            raw_sect_pr: Some(
                r#"<w:sectPr><w:cols w:num="2" w:space="120" w:sep="1"><w:col w:w="4000" w:space="120"/><w:col w:w="4000" w:space="120"/></w:cols></w:sectPr>"#.into(),
            ),
            ..DocxBody::default()
        };
        let mut p = DocxParagraph::default();
        p.runs.push(DocxRun {
            text: "narrow measure".into(),
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Paragraph(p));
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let cols = pages[0].cols.as_ref().expect("two columns");
        assert_eq!(cols.num, 2);
        assert!(cols.sep, "w:sep rides the page");
        // The explicit width (4000 twips = 200 pt ≈ 266.7 px) wins over the fill.
        let want = 4000.0 / 20.0 * PT_TO_PX;
        assert!(
            cols.widths_px.iter().all(|w| (*w - want).abs() < 0.5),
            "explicit widths {:?} ≈ {want}",
            cols.widths_px
        );
        assert!(
            (pages[0].paragraphs[0].lines[0].x - pages[0].layout.content_x).abs() < 1.0,
            "column 1 starts at the content edge"
        );

        // One column (Word's plain `<w:cols w:space>` or nothing): no cols, full-width
        // flow — every existing document keeps its layout.
        for sect in [
            None,
            Some(r#"<w:sectPr><w:cols w:space="720"/></w:sectPr>"#),
            Some(r#"<w:sectPr><w:cols w:num="1"/></w:sectPr>"#),
        ] {
            let mut body = DocxBody {
                raw_sect_pr: sect.map(String::from),
                ..DocxBody::default()
            };
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: "plain flow".into(),
                ..Default::default()
            });
            body.blocks.push(DocxBlock::Paragraph(p));
            let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
            assert!(
                pages[0].cols.is_none(),
                "{sect:?}: one column carries no cols"
            );
            assert!((pages[0].paragraphs[0].lines[0].x - pages[0].layout.content_x).abs() < 1.0);
        }
    }

    /// DD-COLUMNS: the one-page balance — six short paragraphs over three columns land
    /// 2-2-2 (Word's newspaper balance: a section that ends short of the page bottom
    /// spreads evenly), each column's items start at its own left edge at the content
    /// edge, and reading order stays column-major. A page-spanning section does NOT
    /// balance (pages before the last are full).
    #[test]
    fn one_page_columns_balance_evenly() {
        let (mut engine, _lib) = test_fonts();
        let mut body = DocxBody {
            raw_sect_pr: Some(
                r#"<w:sectPr><w:cols w:num="3" w:space="240" w:sep="1"/></w:sectPr>"#.into(),
            ),
            ..DocxBody::default()
        };
        for i in 0..6 {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: format!("para{i} word"),
                ..Default::default()
            });
            body.blocks.push(DocxBlock::Paragraph(p));
        }
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert_eq!(pages.len(), 1, "six one-liners fit one page");
        let p0 = &pages[0];
        let cols = p0.cols.as_ref().expect("three columns");
        let counts = [0usize; 3];
        let mut per_col = vec![0usize; 3];
        for p in &p0.paragraphs {
            let x = p.lines[0].x;
            let c = (0..3)
                .find(|i| x < cols.col_x(p0.layout.content_x, (*i + 1) as u32) - cols.gap_px / 2.0)
                .expect("the line sits in a column band");
            per_col[c] += 1;
            assert!(
                (p.y - p0.layout.content_y).abs() < 3.0 || p.y > p0.layout.content_y,
                "the item sits at or below the content edge"
            );
        }
        assert_eq!(per_col, vec![2, 2, 2], "2-2-2, not 6-0-0");
        // Reading order column-major: paragraphs 0-1 in column 1, 2-3 in column 2, 4-5
        // in column 3 (the model text order maps to the column order).
        for (i, p) in p0.paragraphs.iter().enumerate() {
            let text: String = p
                .lines
                .iter()
                .flat_map(|l| l.chars.iter().map(|c| c.ch))
                .collect();
            assert!(text.starts_with(&format!("para{i}")), "order: {text}");
        }
        let _ = counts;
        // And a multi-page section does not balance: the earlier pages are full.
        let mut big = DocxBody {
            raw_sect_pr: Some(r#"<w:sectPr><w:cols w:num="3" w:space="240"/></w:sectPr>"#.into()),
            ..DocxBody::default()
        };
        for i in 0..160 {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: format!("filler{i} word"),
                ..Default::default()
            });
            big.blocks.push(DocxBlock::Paragraph(p));
        }
        let pages = engine.layout_document(&big, "A4", "portrait", 72.0);
        assert!(pages.len() >= 2, "the fill spills past one page");
        // The flow (not the balance) decides: full columns down the page, and the page's
        // first item starts at the content edge in column 1.
        assert!((pages[0].paragraphs[0].lines[0].x - pages[0].layout.content_x).abs() < 3.0);
    }

    /// `w:keepNext`: the paragraph never ends up as the last thing on a page — when the
    /// next paragraph's first line would not fit below it, it moves to the next page too.
    #[test]
    fn keep_next_moves_the_paragraph_to_its_next_paragraphs_page() {
        let mk = |text: &str, keep: bool| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: text.into(),
                ..Default::default()
            });
            p.properties.keep_next = keep;
            p
        };
        let (mut engine, _lib) = test_fonts();
        let mut lay = |repeats: usize, keep: bool| {
            let mut body = DocxBody::default();
            body.blocks.push(DocxBlock::Paragraph(mk(
                &"filler line ".repeat(repeats),
                false,
            )));
            body.blocks.push(DocxBlock::Paragraph(mk("Amark", keep)));
            body.blocks.push(DocxBlock::Paragraph(mk("Bmark", false)));
            engine.layout_document(&body, "A4", "portrait", 72.0)
        };
        // Find a filler length that parks A at the page bottom WITHOUT keep-with-next:
        // A's chars on page 0, B's on page 1. With keep-with-next A must join B.
        let mut found = None;
        for r in 300..600 {
            let pages = lay(r, false);
            if pages.len() != 2 {
                continue;
            }
            let (fa, _) = word_pages(&pages, "Amark");
            let (fb2, _) = word_pages(&pages, "Bmark");
            if fa == 0 && fb2 == 1 {
                found = Some(r);
                break;
            }
        }
        let Some(r) = found else {
            panic!("no filler length reproduces the page-boundary fixture");
        };
        let without = lay(r, false);
        let (fa0, _) = word_pages(&without, "Amark");
        let (fb0, _) = word_pages(&without, "Bmark");
        assert_eq!(
            (fa0, fb0),
            (0, 1),
            "fixture: A last on page 1, B first on page 2"
        );

        let with = lay(r, true);
        let (fa1, _) = word_pages(&with, "Amark");
        let (fb1, _) = word_pages(&with, "Bmark");
        assert_eq!(
            fa1, fb1,
            "keep-with-next: A is never the last thing on a page — it joins B on {}",
            fb1
        );
    }

    /// `w:contextualSpacing` ("Don't add interval between paragraphs of the same style"):
    /// the same-style pair loses the between-paragraph space; a different style in between
    /// restores it.
    #[test]
    fn contextual_spacing_suppresses_interval_between_same_style_paragraphs() {
        let mk = |text: &str, style: Option<&str>, contextual: bool| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: text.into(),
                ..Default::default()
            });
            p.style_id = style.map(|s| s.to_string());
            p.properties.spacing_after = Some(567); // 1 cm after
            p.properties.contextual_spacing = contextual;
            p
        };
        let (mut engine, _lib) = test_fonts();
        let mut lay = |blocks: Vec<DocxBlock>| {
            let body = DocxBody {
                blocks,
                ..DocxBody::default()
            };
            engine.layout_document(&body, "A4", "portrait", 72.0)
        };
        let gap = |pages: &[LaidOutPage]| {
            let p = &pages[0].paragraphs;
            p[1].lines[0].y - p[0].lines[0].y
        };
        let cm = 567.0 * PT_TO_PX / 20.0;

        // Same style + contextual on the FIRST (suppresses its after against the next)…
        let same = lay(vec![
            DocxBlock::Paragraph(mk("one", Some("Sty"), true)),
            DocxBlock::Paragraph(mk("two", Some("Sty"), false)),
        ]);
        // …and the same pair WITHOUT the flag, for the control gap.
        let plain = lay(vec![
            DocxBlock::Paragraph(mk("one", Some("Sty"), false)),
            DocxBlock::Paragraph(mk("two", Some("Sty"), false)),
        ]);
        assert!(
            (gap(&plain) - gap(&same) - cm).abs() < 1.0,
            "the 1 cm after-space collapses between same-style paragraphs: plain {} vs contextual {}",
            gap(&plain),
            gap(&same)
        );

        // A different style in between restores the spacing even with the flag on.
        let mixed = lay(vec![
            DocxBlock::Paragraph(mk("one", Some("Sty"), true)),
            DocxBlock::Paragraph(mk("two", Some("Other"), false)),
        ]);
        assert!(
            (gap(&mixed) - gap(&plain)).abs() < 1.0,
            "a different-style neighbour keeps the interval: mixed {} vs plain {}",
            gap(&mixed),
            gap(&plain)
        );
    }

    /// The line rule (`w:lineRule`) turns `w:line` into the real pitch: `exact` fixes it,
    /// `atLeast` floors it at the natural height, `auto` keeps the 240ths factor.
    #[test]
    fn line_rule_exact_and_at_least_set_the_line_pitch() {
        let para = |line: Option<i32>, rule: Option<LineSpacingRule>| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: "alpha beta gamma delta epsilon zeta eta theta iota kappa \
                       lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega"
                    .into(),
                ..Default::default()
            });
            p.properties.spacing_line = line;
            p.properties.spacing_line_rule = rule;
            p
        };
        let (mut engine, _lib) = test_fonts();
        let mut lay = |line: Option<i32>, rule: Option<LineSpacingRule>| {
            let mut body = DocxBody::default();
            body.blocks.push(DocxBlock::Paragraph(para(line, rule)));
            engine.layout_document(&body, "A4", "portrait", 72.0)
        };
        let pitch = |pages: &[LaidOutPage]| {
            let l = &pages[0].paragraphs[0].lines;
            l[1].y - l[0].y
        };
        let auto = lay(Some(240), Some(LineSpacingRule::Auto));
        // exact 24pt = 32px pitch, regardless of the font's natural line
        let exact = lay(Some(480), Some(LineSpacingRule::Exact));
        assert!(
            (pitch(&exact) - 24.0 * PT_TO_PX).abs() < 1.0,
            "exact 480 twips = 24 pt pitch: {}",
            pitch(&exact)
        );
        // atLeast 480 twips floors the pitch above the natural single line
        let at_least = lay(Some(480), Some(LineSpacingRule::AtLeast));
        assert!(
            pitch(&at_least) > pitch(&auto),
            "atLeast 24 pt exceeds the natural pitch: {} vs {}",
            pitch(&at_least),
            pitch(&auto)
        );
    }

    // ── R-HYPHENATION: the layout breaks overflowing words at the dictionary's points ──

    /// The line texts of a layout's first page.
    fn line_texts(pages: &[LaidOutPage]) -> Vec<String> {
        pages
            .iter()
            .flat_map(|p| p.paragraphs.iter())
            .flat_map(|para| para.lines.iter())
            .map(|l| l.chars.iter().map(|c| c.ch).collect::<String>())
            .collect()
    }

    /// A narrow page (wide margins) whose overflow word must break at a dictionary
    /// point when `w:autoHyphenation` is on — first part + '-' stays on the line, the
    /// rest re-flows — and must NOT when the setting is off or the word is in CAPS with
    /// the CAPS box unticked (the unticked box is Word's default).
    #[test]
    fn auto_hyphenation_breaks_the_overflowing_word_at_a_dictionary_point() {
        let text = "go extraordinary home";
        let body_with = |settings: Option<wo_ooxml::model::DocxSettings>| {
            let mut body = DocxBody::default();
            body.push_paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            });
            body.settings = settings;
            body
        };
        let lines_of = |engine: &mut LayoutEngine, body: &DocxBody, margin: f32| -> Vec<String> {
            line_texts(&engine.layout_document(body, "A4", "portrait", margin))
        };

        // OFF (Word's default): the word moves whole — no line ends in a hyphen.
        let (mut engine, _lib) = test_fonts();
        let off = lines_of(&mut engine, &body_with(None), 280.0);
        assert!(
            off.iter().all(|l| !l.ends_with('-')),
            "no hyphen with the setting off: {off:?}"
        );

        // ON: some line ends in a hyphen, the break lands on one of the dictionary's
        // points of "extraordinary", and the remainder re-flows onto the next line.
        let mut settings = wo_ooxml::model::DocxSettings {
            auto_hyphenation: Some(true),
            ..wo_ooxml::model::DocxSettings::default()
        };
        let on = lines_of(&mut engine, &body_with(Some(settings.clone())), 280.0);
        let at = on
            .iter()
            .position(|l| l.ends_with('-'))
            .expect("a hyphenated line with the setting on");
        let hyphen_line = &on[at];
        let word_at = hyphen_line.rfind(' ').map(|i| i + 1).unwrap_or(0);
        let kept = hyphen_line[word_at..].trim_end_matches('-').chars().count();
        assert!(
            crate::hyphenation::break_points("extraordinary").contains(&(kept - 1)),
            "the break after word char {} is a dictionary point: {on:?}",
            kept - 1
        );
        // The next line carries the remainder: re-join the hyphenated flow (hyphens
        // dropped, spaces gone) and the original text comes back.
        let rejoined: String = on[at..]
            .iter()
            .map(|l| l.trim_end_matches('-'))
            .collect::<Vec<_>>()
            .concat();
        assert_eq!(
            rejoined.replace(' ', ""),
            text.replace(' ', ""),
            "the hyphenated break re-joins to the original text: {on:?}"
        );

        // ON for a CAPS word with the CAPS box unticked (absent doNotHyphenateCaps —
        // Word's unticked box): no hyphen.
        let caps = "GO EXTRAORDINARY HOME";
        let mut body = DocxBody::default();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: caps.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.settings = Some(settings.clone());
        let caps_off = lines_of(&mut engine, &body, 280.0);
        assert!(
            caps_off.iter().all(|l| !l.ends_with('-')),
            "a caps word is not hyphenated by default: {caps_off:?}"
        );

        // The CAPS box TICKED (`w:doNotHyphenateCaps w:val="0"`): the caps word breaks.
        settings.do_not_hyphenate_caps = Some(false);
        let mut body = DocxBody::default();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: caps.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.settings = Some(settings);
        let caps_on = lines_of(&mut engine, &body, 280.0);
        assert!(
            caps_on.iter().any(|l| l.ends_with('-')),
            "the ticked CAPS box hyphenates the caps word: {caps_on:?}"
        );
    }
}

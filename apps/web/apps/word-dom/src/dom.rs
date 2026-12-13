//! The DOM projection of a `DocxBody`: render, reconcile in place, and map the browser's
//! Selection ↔ model `(block, char_offset)`.
//!
//! Design rule that makes the caret stable: a paragraph's `<p>` element is created ONCE
//! (keyed by block index in `DomCtx::paras`) and afterwards only its child text/span nodes
//! are rewritten. Leptos never re-renders this subtree — `contenteditable` is the browser's.

use std::collections::HashMap;

use wasm_bindgen::JsCast;
use web_sys::{CssStyleDeclaration, Document as DomDocument, Element, HtmlElement, Node, Text};

use wo_ooxml::model::{
    CommentAnchor, DocxBlock, DocxBody, DocxNumbering, DocxParagraph, DocxParagraphProperties,
    DocxRun, DocxRunProperties, DocxStyleChain, DocxStyles, RevisionKind, RevisionMarker,
    SectPrGeometry,
};
use wo_ooxml_ops::PAGE_BREAK;

/// Which paragraph in the model a caret or op addresses: top-level body or inside a table cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Body(usize),
    Cell {
        table: usize,
        row: usize,
        cell: usize,
        para: usize,
    },
}

/// How a list paragraph shows its marker, resolved from the document's numbering definitions
/// and the list items before it (an item's number depends on them). The DOM carries the text in
/// `data-marker` and the indents in the `style`; see index.html for the `::before` that paints it.
#[derive(Clone, Debug, PartialEq)]
pub struct ListVisual {
    /// `true` for a bullet glyph, `false` for a counter — what `data-list` says.
    pub bullet: bool,
    /// The level (`w:ilvl`), 0-based.
    pub level: u8,
    /// The marker text: the level's glyph, or its `lvlText` mask with every `%N` substituted.
    pub marker: String,
    /// Left indent of the text in twips: the paragraph's own `w:ind`, else the level's.
    pub left_tw: i32,
    /// The hanging gutter the marker sits in (twips); 0 when the paragraph sets a first-line
    /// indent instead.
    pub hanging_tw: i32,
}

/// Word's list indents when neither the paragraph nor the level says (the html→docx template's):
/// half an inch for the first level, a quarter more per level, a quarter-inch hanging gutter.
const LIST_INDENT_BASE: i32 = 720;
const LIST_INDENT_STEP: i32 = 360;
const LIST_HANGING: i32 = 360;

/// Twips as CSS px at 96 dpi: 1440 twips to the inch, 96 px to the inch — a twip is a
/// fifteenth of a pixel (A4's 11906 × 16838 → 793.73 × 1122.53 px, Letter's 12240 × 15840
/// → 816 × 1056, Word's 1440-twip Normal margin → 96 px, the 2880 Wide → 192).
fn twips_px(twips: i32) -> f64 {
    f64::from(twips) / 15.0
}

/// The inline style of a sheet laid out as the section's page says: its width and its
/// min-height from `w:pgSz`, and — when the section states its setup
/// ([`DocxBody::page_setup_stated`]) — its padding, the margins the text flows in, from
/// `w:pgMar`. Without the padding the `.page.sheet` rule in index.html keeps its own
/// margins (Word's classic 2.54 cm × 3.17 cm), the look such a page always had.
pub fn sheet_style(g: &SectPrGeometry, margins: bool) -> String {
    let mut css = format!(
        "width:{:.2}px;min-height:{:.2}px;",
        twips_px(g.w),
        twips_px(g.h)
    );
    if margins {
        css.push_str(&format!(
            "padding:{:.2}px {:.2}px {:.2}px {:.2}px;",
            twips_px(g.top),
            twips_px(g.right),
            twips_px(g.bottom),
            twips_px(g.left)
        ));
    }
    css
}

/// One block as a sheet shows it: whole, or — when a page break splits a paragraph across
/// two sheets — that paragraph's characters `[start, end)`. A whole block carries no range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub block: usize,
    /// `None` for a whole block; `Some(k)` for part `k` (0-based) of a paragraph a page break
    /// splits — part 0 is the paragraph's own `<p>`, each further part opens a new sheet.
    pub part: Option<usize>,
    pub start: usize,
    pub end: usize,
}

/// The pages the body lays out on: for every sheet, the pieces of block on it, in order. A
/// page break — [`PAGE_BREAK`] in a paragraph's text — ends the sheet there: the text after
/// it in the same paragraph opens the next sheet, and so does the next block when the break
/// ends the paragraph. A last part that holds no text is nothing to show (no empty line
/// opens the next page), and a break that ends the document leaves no empty sheet.
pub fn page_layout(body: &DocxBody) -> Vec<Vec<Piece>> {
    let mut sheets: Vec<Vec<Piece>> = vec![Vec::new()];
    let push = |sheets: &mut Vec<Vec<Piece>>, piece| {
        sheets
            .last_mut()
            .expect("a sheet is always open")
            .push(piece)
    };
    let whole = |block: usize| Piece {
        block,
        part: None,
        start: 0,
        end: 0,
    };
    for (i, block) in body.blocks.iter().enumerate() {
        let DocxBlock::Paragraph(p) = block else {
            push(&mut sheets, whole(i));
            continue;
        };
        let text: Vec<char> = p.runs.iter().flat_map(|r| r.text.chars()).collect();
        if !text.contains(&PAGE_BREAK) {
            push(&mut sheets, whole(i));
            continue;
        }
        let parts: Vec<&[char]> = text.split(|c| *c == PAGE_BREAK).collect();
        let mut start = 0usize;
        for (k, part) in parts.iter().enumerate() {
            let end = start + part.len();
            if k > 0 {
                sheets.push(Vec::new());
            }
            if !(k + 1 == parts.len() && part.is_empty()) {
                push(
                    &mut sheets,
                    Piece {
                        block: i,
                        part: Some(k),
                        start,
                        end,
                    },
                );
            }
            start = end + 1;
        }
    }
    if sheets.len() > 1 && sheets.last().is_some_and(Vec::is_empty) {
        sheets.pop();
    }
    sheets
}

/// A caret position in model coordinates: paragraph target + Unicode char offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub target: Target,
    pub offset: usize,
}

/// A DOM selection mapped into the model.
#[derive(Clone)]
pub enum ModelRange {
    Within {
        target: Target,
        start: usize,
        end: usize,
    },
    AcrossBlocks,
}

/// A collapsed range at `c` — "the caret was here before the edit".
pub fn caret_range(c: Caret) -> ModelRange {
    ModelRange::Within {
        target: c.target,
        start: c.offset,
        end: c.offset,
    }
}

#[derive(Default)]
pub struct DomCtx {
    pub page: Option<Element>,
    /// The comment margin beside the page: one card per comment, laid out by
    /// [`layout_comments`] after every render and reconcile.
    pub margin: Option<Element>,
    /// Every rendered `<p>` (body and table-cell) keyed by its model target.
    pub paras: HashMap<Target, Element>,
    pub rendered_paras: usize,
    /// The block count the page was rendered from — a block that comes or goes without a
    /// paragraph (a picture) still needs the full render that renumbers `data-block`.
    pub rendered_blocks: usize,
    /// The sheets the page was rendered from ([`page_layout`]): a page break that comes or
    /// goes, or moves, changes which sheet a block is on — a full render, not a reconcile.
    pub layout: Vec<Vec<Piece>>,
    pub revision: u64,
}

/// Total number of paragraphs (body + table cells) — used to detect splits/merges.
pub fn count_paras(body: &DocxBody) -> usize {
    body.blocks
        .iter()
        .map(|b| match b {
            DocxBlock::Paragraph(_) => 1,
            DocxBlock::Table(t) => t
                .rows
                .iter()
                .flat_map(|r| &r.cells)
                .map(|c| c.paragraphs.len())
                .sum(),
            DocxBlock::Image(_) => 0,
        })
        .sum()
}

/// Look up a paragraph in `body` by its `Target`.
pub fn get_para(body: &DocxBody, target: Target) -> Option<&DocxParagraph> {
    match target {
        Target::Body(i) => match body.blocks.get(i) {
            Some(DocxBlock::Paragraph(p)) => Some(p),
            _ => None,
        },
        Target::Cell {
            table,
            row,
            cell,
            para,
        } => match body.blocks.get(table) {
            Some(DocxBlock::Table(t)) => t
                .rows
                .get(row)
                .and_then(|r| r.cells.get(cell))
                .and_then(|c| c.paragraphs.get(para)),
            _ => None,
        },
    }
}

impl DomCtx {
    /// Full render: the page's children are replaced. Only on open, when the paragraph COUNT
    /// changes (Enter / merge), when a block comes or goes, or when the sheets change (a
    /// page break) — never on plain typing.
    ///
    /// The page is the contenteditable host; inside it, one `<div class="page sheet">` per
    /// sheet of [`page_layout`], stacked: the text after a page break starts on the next.
    pub fn render_all(&mut self, body: &DocxBody) {
        let Some(page) = self.page.clone() else {
            return;
        };
        let Some(doc) = page.owner_document() else {
            return;
        };
        page.set_inner_html("");
        self.paras.clear();
        index_images(body);
        index_links(body);
        let lists = list_visuals(body);
        self.layout = page_layout(body);
        for (n, sheet) in self.layout.clone().iter().enumerate() {
            let el = doc.create_element("div").unwrap();
            el.set_class_name("page sheet");
            el.set_attribute("data-page", &(n + 1).to_string()).ok();
            for piece in sheet {
                let node = render_piece(&doc, body, *piece, &lists, &mut self.paras);
                el.append_child(&node).ok();
            }
            page.append_child(&el).ok();
        }
        self.rendered_paras = self.paras.len();
        self.rendered_blocks = body.blocks.len();
        self.revision += 1;
        self.apply_page_geometry(body);
    }

    /// Lay the sheets out as the body's section says ([`sheet_style`]): paper and turn
    /// from `w:pgSz`, the margins from `w:pgMar` once the section states its setup, and
    /// the host as wide as the page so a Letter or a sideways page stays centred. A
    /// section without a stated setup keeps the page's own margins — the look it had
    /// before the Layout tab — until the Layout tab writes it; a body without any
    /// `w:pgSz` keeps the page's own defaults whole. Runs on a full render and after
    /// every page-layout op; the caret is untouched (a sheet's padding and size move the
    /// text, not the model).
    pub fn apply_page_geometry(&mut self, body: &DocxBody) {
        let Some(page) = self.page.clone() else {
            return;
        };
        let stated = body.page_setup_stated();
        let geometry = body.page_geometry_tw();
        let style = geometry.as_ref().map(|g| sheet_style(g, stated));
        if let Ok(sheets) = page.query_selector_all(".page.sheet") {
            for i in 0..sheets.length() {
                let Some(sheet) = sheets.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                    continue;
                };
                match &style {
                    Some(css) => {
                        sheet.set_attribute("style", css).ok();
                    }
                    None => {
                        sheet.remove_attribute("style").ok();
                    }
                }
            }
        }
        let Ok(host) = page.dyn_into::<HtmlElement>() else {
            return;
        };
        // A property, not the attribute: the zoom control's `style: zoom` lives there too.
        let host_style = host.style();
        match geometry {
            Some(g) => {
                host_style
                    .set_property("width", &format!("{:.2}px", twips_px(g.w)))
                    .ok();
            }
            None => {
                host_style.remove_property("width").ok();
            }
        }
    }

    /// Whether the sheets as rendered still lay out the body the way `layout` ([`page_layout`])
    /// says: the same pieces on the same sheets. A piece's text may grow or shrink — a
    /// reconcile rewrites it in place — but no piece may change sheet, come or go, or start
    /// at another model offset (that is where the caret maps a part of a split paragraph).
    pub fn lays_out(&self, layout: &[Vec<Piece>]) -> bool {
        self.layout.len() == layout.len()
            && self.layout.iter().zip(layout).all(|(was, is)| {
                was.len() == is.len()
                    && was
                        .iter()
                        .zip(is)
                        .all(|(a, b)| a.block == b.block && a.part == b.part && a.start == b.start)
            })
    }

    /// Force the next `reconcile_para` to rewrite `target` (used after native IME preedit).
    pub fn invalidate_para(&self, target: Target) {
        if let Some(el) = self.paras.get(&target) {
            let _ = el.remove_attribute("data-sig");
        }
    }
}

/// One piece of a block as a semantic element: a whole block through [`render_block`], or a
/// part of a paragraph a page break splits across sheets through [`render_para_part`].
fn render_piece(
    doc: &DomDocument,
    body: &DocxBody,
    piece: Piece,
    lists: &HashMap<Target, ListVisual>,
    paras: &mut HashMap<Target, Element>,
) -> Element {
    match piece.part {
        None => render_block(piece.block, &body.blocks[piece.block], lists, paras),
        Some(_) => {
            let DocxBlock::Paragraph(p) = &body.blocks[piece.block] else {
                unreachable!("only a paragraph has parts")
            };
            render_para_part(doc, piece.block, p, piece, lists, paras)
        }
    }
}

/// One part of a paragraph a page break splits across sheets. Part 0 is the paragraph's own
/// `<p data-block="i">` — the element the caret maps through. Each further part is a `<p>` of
/// the same block on a later sheet; its `data-off` is the model offset the part starts at,
/// which the caret mapping adds to a position inside it.
fn render_para_part(
    doc: &DomDocument,
    i: usize,
    p: &DocxParagraph,
    piece: Piece,
    lists: &HashMap<Target, ListVisual>,
    paras: &mut HashMap<Target, Element>,
) -> Element {
    let el = render_para_el_in(
        doc,
        p,
        Some((piece.start, piece.end)),
        lists.get(&Target::Body(i)),
        resolve_style(p).as_ref(),
    );
    el.set_attribute("data-block", &i.to_string()).ok();
    if piece.part.unwrap_or(0) > 0 {
        el.set_attribute("data-off", &piece.start.to_string()).ok();
    } else {
        paras.insert(Target::Body(i), el.clone());
    }
    el
}

/// One block as a semantic element. Paragraphs: `<p data-block="i">` with one `<span>` per
/// run (text runs) — marker runs (comment anchors, field chars, bookmarks, sdt, revisions)
/// are emitted as hidden `<span class="marker">` so their model position stays visible to
/// the mapping code without being selectable text.
pub fn render_block(
    i: usize,
    block: &DocxBlock,
    lists: &HashMap<Target, ListVisual>,
    paras: &mut HashMap<Target, Element>,
) -> Element {
    let doc = web_sys::window().unwrap().document().unwrap();
    match block {
        DocxBlock::Paragraph(p) => {
            let el = render_para_el(
                &doc,
                p,
                lists.get(&Target::Body(i)),
                resolve_style(p).as_ref(),
            );
            el.set_attribute("data-block", &i.to_string()).ok();
            paras.insert(Target::Body(i), el.clone());
            el
        }
        DocxBlock::Table(t) => {
            let el = doc.create_element("table").unwrap();
            el.set_attribute("data-block", &i.to_string()).ok();
            for (r, row) in t.rows.iter().enumerate() {
                let tr = doc.create_element("tr").unwrap();
                for (c, cell) in row.cells.iter().enumerate() {
                    let td = doc.create_element("td").unwrap();
                    td.set_attribute("data-cell", &format!("{r}:{c}")).ok();
                    for (pi, p) in cell.paragraphs.iter().enumerate() {
                        let target = Target::Cell {
                            table: i,
                            row: r,
                            cell: c,
                            para: pi,
                        };
                        let pe =
                            render_para_el(&doc, p, lists.get(&target), resolve_style(p).as_ref());
                        pe.set_attribute("data-cell-para", &pi.to_string()).ok();
                        paras.insert(target, pe.clone());
                        td.append_child(&pe).ok();
                    }
                    tr.append_child(&td).ok();
                }
                el.append_child(&tr).ok();
            }
            el
        }
        DocxBlock::Image(img) => {
            let el = doc.create_element("p").unwrap();
            el.set_attribute("data-block", &i.to_string()).ok();
            let image = doc.create_element("img").unwrap();
            let mime = sniff_mime(&img.bytes);
            image
                .set_attribute("src", &format!("data:{mime};base64,{}", b64(&img.bytes)))
                .ok();
            // EMU → CSS px (÷9525 at 96 dpi), the same mapping the converters use.
            image
                .set_attribute("width", &(img.width_emu / 9525).to_string())
                .ok();
            image
                .set_attribute("height", &(img.height_emu / 9525).to_string())
                .ok();
            el.append_child(&image).ok();
            el
        }
    }
}

fn render_para_el(
    doc: &DomDocument,
    p: &DocxParagraph,
    list: Option<&ListVisual>,
    style: Option<&DocxStyleChain>,
) -> Element {
    render_para_el_in(doc, p, None, list, style)
}

/// A `<p>` for the whole of `p` (`range` `None`) or for its characters `[start, end)` — a
/// part of a paragraph a page break splits across sheets.
fn render_para_el_in(
    doc: &DomDocument,
    p: &DocxParagraph,
    range: Option<(usize, usize)>,
    list: Option<&ListVisual>,
    style: Option<&DocxStyleChain>,
) -> Element {
    let el = doc.create_element("p").unwrap();
    apply_style_attr(&el, p);
    fill_para_el(&el, doc, p, range, list, style);
    el
}

/// A paragraph element's content from the model: its look (properties, list marker) and one
/// node per run of the part `range` shows. Also what a reconcile rewrites.
fn fill_para_el(
    el: &Element,
    doc: &DomDocument,
    p: &DocxParagraph,
    range: Option<(usize, usize)>,
    list: Option<&ListVisual>,
    style: Option<&DocxStyleChain>,
) {
    el.set_attribute("data-sig", &para_signature(p, list)).ok();
    apply_para_css(el, &p.properties, list, style);
    apply_list_attrs(el, list);
    let runs = cut_runs(p, range);
    // The comments anchored in this part of the paragraph (any marker of theirs), for the
    // margin to find the paragraph a comment hangs beside; and the range that is open at
    // each run — the text between a Start and its End is highlighted as Word does.
    let mut ids: Vec<&str> = Vec::new();
    for (run, _) in &runs {
        if let Some(id) = run_anchor_id(run)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    match ids.is_empty() {
        true => el.remove_attribute("data-comments").ok(),
        false => el.set_attribute("data-comments", &ids.join(" ")).ok(),
    };
    let mut open: Option<String> = None;
    for (run, rev) in &runs {
        let inside = open.clone();
        if let Some(CommentAnchor::Start(id)) = &run.comment_anchor {
            open = Some(id.clone());
        }
        el.append_child(&run_node(doc, run, inside.as_deref(), *rev))
            .ok();
        if let Some(CommentAnchor::End(_)) = &run.comment_anchor {
            open = None;
        }
    }
    if runs.iter().all(|(r, _)| r.text.is_empty()) {
        // A paragraph without characters has no text node to put a caret in — the blank
        // template's paragraph has one empty run. Keep it caret-able.
        el.append_child(&doc.create_text_node("\u{200B}")).ok();
    }
}

/// The runs of paragraph `p` as the part `[start, end)` shows them — the whole paragraph for
/// `None` — each with the revision span it sits in (`rev-ins` / `rev-del` markup comes from
/// it). A run that straddles the part's edge is cut, each half keeping the run's formatting.
/// A page break is never text in the DOM (it is a place where the page ends): it is dropped
/// here, and counts as the one model character it is.
fn cut_runs(
    p: &DocxParagraph,
    range: Option<(usize, usize)>,
) -> Vec<(DocxRun, Option<RevisionKind>)> {
    let (start, end) = range.unwrap_or((0, usize::MAX));
    let mut out = Vec::new();
    // The model offset of the character the walk is at.
    let mut pos = 0usize;
    // The revision spans open over the run being walked (innermost last). A part that starts
    // inside a span never sees its Start marker, so the state comes from the whole paragraph.
    let mut open: Vec<RevisionKind> = Vec::new();
    for run in &p.runs {
        match &run.revision {
            Some(RevisionMarker::Start(rev)) => open.push(rev.kind),
            Some(RevisionMarker::End(kind)) => {
                if let Some(k) = open.iter().rposition(|k| *k == *kind) {
                    open.truncate(k);
                }
            }
            None => {}
        }
        let rev = open.last().copied();
        // The run's text between its page breaks, so a cut never joins text across one.
        for (k, piece) in run.text.split(PAGE_BREAK).enumerate() {
            if k > 0 {
                pos += 1;
            }
            let len = piece.chars().count();
            let from = start.saturating_sub(pos).min(len);
            let to = end.saturating_sub(pos).min(len);
            if from < to {
                out.push((
                    DocxRun {
                        text: piece.chars().skip(from).take(to - from).collect(),
                        ..run.clone()
                    },
                    rev,
                ));
            } else if len == 0 && run.text.is_empty() && start <= pos && pos <= end {
                // A run without text (a comment anchor, a field char, a bookmark, a revision
                // marker, a picture) is shown where it sits; it takes no character.
                out.push((run.clone(), rev));
            }
            pos += len;
        }
    }
    out
}

/// The paragraph's inline style: the look its style resolves to in the document (font, size,
/// weight, colour, alignment, indents, spacing before / after — the paragraph's own
/// properties win over the style's layers), a list paragraph's text sitting at the list
/// indent with its marker in the hanging gutter. twips → pt (÷20).
fn apply_para_css(
    el: &Element,
    props: &DocxParagraphProperties,
    list: Option<&ListVisual>,
    style: Option<&DocxStyleChain>,
) {
    let mut css = String::new();
    let pt = |tw: i32| format!("{}pt", tw as f32 / 20.0);
    // The paragraph properties to paint: the resolved chain's when the paragraph has a style
    // the document defines (it already carries the direct layer on top), else the direct ones.
    let props = match style {
        Some(chain) => &chain.paragraph_properties,
        None => props,
    };
    let (align, before, after) = (props.alignment, props.spacing_before, props.spacing_after);
    if let Some(chain) = style {
        css.push_str(&style_run_css(&chain.run_properties));
    }
    if let Some(a) = align {
        css.push_str(match a {
            wo_ooxml::model::TextAlignment::Left => "text-align:left;",
            wo_ooxml::model::TextAlignment::Center => "text-align:center;",
            wo_ooxml::model::TextAlignment::Right => "text-align:right;",
            wo_ooxml::model::TextAlignment::Both => "text-align:justify;",
        });
    }
    if let Some(list) = list {
        // The list's own indent, not the paragraph's margin: the first line starts one gutter
        // to the left (where the marker is), the rest at the text indent.
        css.push_str(&format!("padding-left:{};", pt(list.left_tw)));
        if list.hanging_tw > 0 {
            css.push_str(&format!(
                "text-indent:-{};--hang:{};",
                pt(list.hanging_tw),
                pt(list.hanging_tw)
            ));
        }
    }
    if list.is_none()
        && let Some(v) = props.indent_left
    {
        css.push_str(&format!("margin-left:{};", pt(v)));
    }
    if list.is_none_or(|l| l.hanging_tw == 0)
        && let Some(v) = props.indent_first_line
    {
        css.push_str(&format!("text-indent:{};", pt(v)));
    }
    if let Some(v) = before {
        css.push_str(&format!("margin-top:{}pt;", v as f32 / 20.0));
    }
    if let Some(v) = after {
        css.push_str(&format!("margin-bottom:{}pt;", v as f32 / 20.0));
    }
    // Always written: a paragraph that lost its last property must not keep the old style.
    if css.is_empty() {
        el.remove_attribute("style").ok();
    } else {
        el.set_attribute("style", &css).ok();
    }
}

/// The comment an anchor run belongs to, whatever kind of marker it is.
fn run_anchor_id(run: &DocxRun) -> Option<&str> {
    match &run.comment_anchor {
        Some(CommentAnchor::Start(id)) | Some(CommentAnchor::End(id)) => Some(id),
        Some(CommentAnchor::Reference(id)) => Some(id),
        None => None,
    }
}

/// Word's markup colour for a tracked change: the one colour the first author's insertions
/// and deletions show in (index.html's `.rev-ins` / `.rev-del` carry the same).
pub const REVISION_COLOR: &str = "C00000";

/// A run as a DOM node. Marker runs (no text, a `comment_anchor`/`field`/`bookmark`/`sdt`/
/// `revision`) are hidden spans; text runs are `<span>`s carrying their formatting as a
/// `style`. A text run inside a comment's range (`comment`, the open comment's id) is
/// highlighted as Word marks commented text, with the id in `data-comment`. A run inside a
/// revision span (`rev`) shows Word's markup: an insertion (`rev-ins`) underlined and
/// coloured, a deletion (`rev-del`) struck through and coloured. A linked run
/// (`hyperlink_rid`, an address the document's relationships know) shows its content inside
/// an `<a href>` — a link a person can copy or Ctrl+click — in Word's hyperlink look,
/// underlined and blue, where the run sets neither itself (its own formatting wins, as in
/// Word).
fn run_node(
    doc: &DomDocument,
    run: &DocxRun,
    comment: Option<&str>,
    rev: Option<RevisionKind>,
) -> Node {
    let is_marker = run.text.is_empty()
        && (run.comment_anchor.is_some()
            || run.field.is_some()
            || run.bookmark.is_some()
            || run.sdt.is_some()
            || run.revision.is_some());
    let el = doc.create_element("span").unwrap();
    if is_marker {
        el.set_attribute("class", "marker").ok();
        if let Some(a) = &run.comment_anchor {
            el.set_attribute("data-comment", &format!("{a:?}")).ok();
        }
        el.dyn_into::<Node>().unwrap()
    } else {
        // The classes the CSS and the gate read: a commented run, a tracked one.
        let mut classes: Vec<&str> = Vec::new();
        if comment.is_some() || run.comment_anchor.is_some() {
            classes.push("comment-hl");
        }
        match rev {
            Some(RevisionKind::Insertion) | Some(RevisionKind::MoveTo) => classes.push("rev-ins"),
            Some(RevisionKind::Deletion) | Some(RevisionKind::MoveFrom) => classes.push("rev-del"),
            None => {}
        }
        if !classes.is_empty() {
            el.set_attribute("class", &classes.join(" ")).ok();
        }
        if let Some(id) = comment.or_else(|| run_anchor_id(run)) {
            el.set_attribute("data-comment", id).ok();
        }
        let mut css = String::new();
        if run.bold {
            css.push_str("font-weight:bold;");
        }
        if run.italic {
            css.push_str("font-style:italic;");
        }
        if run.underline.is_some() {
            css.push_str("text-decoration:underline;");
        }
        if run.strikethrough {
            css.push_str("text-decoration:line-through;");
        }
        if let Some(f) = &run.font {
            css.push_str(&format!("font-family:'{f}';"));
        }
        if let Some(sz) = run.font_size {
            css.push_str(&format!("font-size:{}pt;", sz as f32 / 2.0));
        }
        if let Some(c) = &run.color {
            css.push_str(&format!("color:#{c};"));
        }
        // A tracked run in Word's markup: the insertion underlined, the deletion struck
        // through (both lines when the run carries the other), the author's colour where the
        // run sets none of its own.
        let tracked = rev.is_some();
        if tracked {
            match rev {
                Some(RevisionKind::Insertion) | Some(RevisionKind::MoveTo)
                    if run.underline.is_none() =>
                {
                    if run.strikethrough {
                        css.push_str("text-decoration:line-through underline;");
                    } else {
                        css.push_str("text-decoration:underline;");
                    }
                }
                Some(RevisionKind::Deletion) | Some(RevisionKind::MoveFrom)
                    if !run.strikethrough =>
                {
                    if run.underline.is_some() {
                        css.push_str("text-decoration:underline line-through;");
                    } else {
                        css.push_str("text-decoration:line-through;");
                    }
                }
                _ => {}
            }
            if run.color.is_none() {
                css.push_str(&format!("color:#{REVISION_COLOR};"));
            }
        }
        let link = run.hyperlink_rid.as_deref().and_then(link_url);
        if link.is_some() {
            el.set_attribute("data-link", "1").ok();
            if run.underline.is_none() {
                css.push_str("text-decoration:underline;");
            }
            if run.color.is_none() {
                css.push_str("color:#0563C1;");
            }
        }
        if !css.is_empty() {
            el.set_attribute("style", &css).ok();
        }
        // What the run shows — its text, its picture — goes inside the link when it is one,
        // else straight into the span.
        let anchor = link.map(|url| {
            let a = doc.create_element("a").unwrap();
            a.set_attribute("href", &url).ok();
            a.set_attribute("rel", "noopener").ok();
            el.append_child(&a).ok();
            a
        });
        let host = anchor.as_ref().unwrap_or(&el);
        if !run.text.is_empty() {
            host.append_child(&doc.create_text_node(&run.text)).ok();
        }
        if run.image_rid.is_some()
            && let Some(img) = image_for_run(run)
        {
            host.append_child(&img).ok();
        }
        el.dyn_into::<Node>().unwrap()
    }
}

thread_local! {
    /// rId → data URI, built at open from `DocxBody::image_rels` + `media`.
    static IMAGES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// rId → address, from `DocxBody::hyperlink_rels`: refreshed on every render and
    /// reconcile, since Insert › Link adds a relationship between them.
    static LINKS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

use std::cell::RefCell;

/// Register the body's hyperlink relationships so a linked run can render its `<a href>`.
pub fn index_links(body: &DocxBody) {
    LINKS.with(|l| {
        *l.borrow_mut() = body
            .hyperlink_rels
            .iter()
            .map(|r| (r.id.clone(), r.target.clone()))
            .collect();
    });
}

/// The address relationship `rid` targets, as far as the page knows it.
fn link_url(rid: &str) -> Option<String> {
    LINKS.with(|l| l.borrow().get(rid).cloned())
}

/// Register the body's images so runs with `image_rid` can render `<img>`.
pub fn index_images(body: &DocxBody) {
    IMAGES.with(|m| {
        let mut m = m.borrow_mut();
        m.clear();
        for rel in &body.image_rels {
            if let Some(part) = body.media.iter().find(|p| {
                p.name.ends_with(rel.target.trim_start_matches("/word/")) || p.name == rel.target
            }) {
                m.insert(
                    rel.id.clone(),
                    format!(
                        "data:{};base64,{}",
                        sniff_mime(&part.bytes),
                        b64(&part.bytes)
                    ),
                );
            }
        }
    });
}

fn image_for_run(run: &DocxRun) -> Option<Element> {
    let src = IMAGES.with(|m| {
        run.image_rid
            .as_ref()
            .and_then(|r| m.borrow().get(r).cloned())
    })?;
    let img = web_sys::window()?.document()?.create_element("img").ok()?;
    img.set_attribute("src", &src).ok();
    if let (Some(w), Some(h)) = (run.image_width_emu, run.image_height_emu) {
        img.set_attribute("width", &(w / 9525).to_string()).ok();
        img.set_attribute("height", &(h / 9525).to_string()).ok();
    }
    Some(img)
}

fn sniff_mime(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, ..] => "image/jpeg",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'B', b'M', ..] => "image/bmp",
        _ => "application/octet-stream",
    }
}

/// Minimal base64 (no dependency): the standard alphabet with padding.
fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

// ── styles: the look of a styled paragraph comes from the document's own styles.xml ──────────

thread_local! {
    /// The document's style definitions (`word/styles.xml`), indexed at open — the same
    /// way the images are. What a paragraph's style looks like is read from here, never
    /// from a hard-coded rule: a document without a definition for a style shows it as body
    /// text, which is what OOXML says an unknown style is.
    static STYLES: RefCell<Option<DocxStyles>> = const { RefCell::new(None) };
}

/// Keep the document's styles for [`resolve_style`]; `None` when the package has none.
pub fn index_styles(styles: Option<DocxStyles>) {
    STYLES.with(|s| *s.borrow_mut() = styles);
}

/// The look a paragraph's style gives it: the document's resolved chain (`w:docDefaults` →
/// the `w:basedOn` ancestors → the style, with the paragraph's own properties on top, so
/// direct alignment or spacing still wins). `None` for a paragraph without a style, or one
/// whose style the document does not define.
pub fn resolve_style(p: &DocxParagraph) -> Option<DocxStyleChain> {
    let id = p.style_id.as_deref()?;
    STYLES.with(|s| {
        let styles = s.borrow();
        let styles = styles.as_ref()?;
        styles.paragraph_style(id)?;
        Some(styles.resolve_paragraph_chain(Some(id), Some(&p.properties)))
    })
}

/// A style's look on its own (no paragraph under it) — what a gallery tile previews.
pub fn style_look(style_id: &str) -> Option<DocxStyleChain> {
    STYLES.with(|s| {
        let styles = s.borrow();
        let styles = styles.as_ref()?;
        styles.paragraph_style(style_id)?;
        Some(styles.resolve_paragraph_chain(Some(style_id), None))
    })
}

/// The run properties of a resolved style as CSS for the paragraph element: font, size,
/// weight, slant, colour. A run's own formatting still wins — the spans carry theirs inline.
pub fn style_run_css(run: &DocxRunProperties) -> String {
    let mut css = String::new();
    match run.bold {
        Some(true) => css.push_str("font-weight:bold;"),
        Some(false) => css.push_str("font-weight:normal;"),
        None => {}
    }
    match run.italic {
        Some(true) => css.push_str("font-style:italic;"),
        Some(false) => css.push_str("font-style:normal;"),
        None => {}
    }
    if let Some(f) = &run.font {
        css.push_str(&format!("font-family:'{f}';"));
    }
    if let Some(sz) = run.font_size {
        css.push_str(&format!("font-size:{}pt;", sz as f32 / 2.0));
    }
    if let Some(c) = &run.color {
        css.push_str(&format!("color:#{c};"));
    }
    css
}

/// `data-style`: the paragraph's style id, for the CSS — absent for a paragraph without one.
fn apply_style_attr(el: &Element, p: &DocxParagraph) {
    match &p.style_id {
        Some(id) => el.set_attribute("data-style", id).ok(),
        None => el.remove_attribute("data-style").ok(),
    };
}

// ── reconcile: the paragraph's <p> element is kept, its children are rewritten ──────────────

/// After a `DocOp`, sync every rendered paragraph (body or table cell) whose text/formatting
/// changed with the model. Because the `<p>` node identity is preserved, the browser's Selection
/// (which is anchored to text nodes inside it) is re-pointed by the caller's `caret_dom`.
pub fn reconcile_para(dom: &mut DomCtx, body: &DocxBody) {
    // The sheets are the ones rendered (the caller checked); the pieces are as the body is
    // now, so each part shows its own characters.
    dom.layout = page_layout(body);
    let lists = list_visuals(body);
    index_links(body);
    // A paragraph a page break splits across sheets is more than one element: its own `<p>`
    // shows part 0, each further part is a `<p data-off>` on a later sheet. Every part shows
    // the characters of its piece.
    let mut first_parts: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut to_sync: Vec<ElementToSync> = dom
        .paras
        .clone()
        .into_iter()
        .map(|(target, el)| ElementToSync {
            target,
            el,
            range: None,
        })
        .collect();
    if let Some(page) = dom.page.clone() {
        for piece in dom
            .layout
            .iter()
            .flatten()
            .filter(|piece| piece.part.is_some())
        {
            let range = (piece.start, piece.end);
            if piece.part == Some(0) {
                first_parts.insert(piece.block, range);
                continue;
            }
            let found = page
                .query_selector_all(&format!("[data-block=\"{}\"][data-off]", piece.block))
                .ok();
            if let Some(el) = found
                .and_then(|f| f.item((piece.part.unwrap_or(0) - 1) as u32))
                .and_then(|n| n.dyn_into::<Element>().ok())
            {
                // Text that came or went before the break moves where this part starts.
                el.set_attribute("data-off", &piece.start.to_string()).ok();
                to_sync.push(ElementToSync {
                    target: Target::Body(piece.block),
                    el,
                    range: Some(range),
                });
            }
        }
    }
    for item in &mut to_sync {
        // The paragraph's own element shows its first part when the break splits it.
        if let ElementToSync {
            target: Target::Body(block),
            range: range @ None,
            ..
        } = item
        {
            *range = first_parts.get(block).copied();
        }
    }
    for ElementToSync { target, el, range } in to_sync {
        let Some(p) = get_para(body, target) else {
            continue;
        };
        let list = lists.get(&target);
        apply_style_attr(&el, p);
        // Compare the run SIGNATURE (text AND formatting), not just the text: a FormatRun
        // changes no text, and a text-only comparison left the DOM showing the old style
        // (the spike's 6th finding). Paragraph properties (alignment, indents, spacing) and
        // the list marker are part of what a person sees — a SetParagraphProps, a new list
        // item before this one, must re-render them too.
        let want = para_signature(p, list);
        if el.get_attribute("data-sig").as_deref() == Some(want.as_str()) {
            continue;
        }
        el.set_attribute("data-sig", &want).ok();
        el.set_inner_html("");
        let Some(doc) = el.owner_document() else {
            continue;
        };
        fill_para_el(&el, &doc, p, range, list, resolve_style(p).as_ref());
    }
    dom.revision += 1;
}

/// One element a reconcile brings in step with the model: the paragraph it shows, and — for a
/// part of a paragraph a page break splits across sheets — the characters it shows (`None`:
/// the whole paragraph).
struct ElementToSync {
    target: Target,
    el: Element,
    range: Option<(usize, usize)>,
}

/// Everything the DOM projection of a paragraph depends on: its style, its properties, its
/// list marker and its runs.
fn para_signature(p: &DocxParagraph, list: Option<&ListVisual>) -> String {
    format!(
        "{:?}|{:?}|{:?}|{}",
        p.style_id,
        p.properties,
        list,
        p.runs
            .iter()
            .map(run_signature)
            .collect::<Vec<_>>()
            .join("|")
    )
}

/// The attributes the CSS reads a list paragraph's marker from: `data-marker` (the text),
/// `data-list` (bullet or number) and `data-level`. A plain paragraph carries none.
fn apply_list_attrs(el: &Element, list: Option<&ListVisual>) {
    for attr in ["data-marker", "data-list", "data-level"] {
        el.remove_attribute(attr).ok();
    }
    if let Some(list) = list {
        el.set_attribute("data-list", if list.bullet { "bullet" } else { "number" })
            .ok();
        el.set_attribute("data-level", &list.level.to_string()).ok();
        el.set_attribute("data-marker", &list.marker).ok();
    }
}

/// Every list paragraph's marker: one pass over the body (and each table cell, which numbers
/// on its own) counting list items the way Word does — a paragraph continues the list of the
/// `numId` it names, an item one level up restarts the deeper levels, anything else ends it.
pub fn list_visuals(body: &DocxBody) -> HashMap<Target, ListVisual> {
    let mut out = HashMap::new();
    let Some(numbering) = body.numbering.as_ref().filter(|n| !n.is_empty()) else {
        return out;
    };
    // Non-paragraph blocks break the body's list runs: number each run of paragraphs alone.
    let mut targets: Vec<Target> = Vec::new();
    let mut run: Vec<&DocxParagraph> = Vec::new();
    let flush = |run: &mut Vec<&DocxParagraph>,
                 targets: &mut Vec<Target>,
                 out: &mut HashMap<Target, ListVisual>| {
        // One visual per paragraph, the `None`s included: flattening them would shift every
        // marker onto an earlier paragraph whenever a plain one precedes a list item.
        let visuals = visuals_in(run, numbering);
        out.extend(
            targets
                .drain(..)
                .zip(visuals)
                .filter_map(|(t, v)| v.map(|v| (t, v))),
        );
        run.clear();
    };
    for (i, block) in body.blocks.iter().enumerate() {
        match block {
            DocxBlock::Paragraph(p) => {
                run.push(p);
                targets.push(Target::Body(i));
            }
            DocxBlock::Table(t) => {
                flush(&mut run, &mut targets, &mut out);
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        let paras: Vec<&DocxParagraph> = cell.paragraphs.iter().collect();
                        let visuals = visuals_in(&paras, numbering);
                        out.extend(
                            (0..cell.paragraphs.len())
                                .map(|pi| Target::Cell {
                                    table: i,
                                    row: r,
                                    cell: c,
                                    para: pi,
                                })
                                .zip(visuals)
                                .filter_map(|(t, v)| v.map(|v| (t, v))),
                        );
                    }
                }
            }
            DocxBlock::Image(_) => flush(&mut run, &mut targets, &mut out),
        }
    }
    flush(&mut run, &mut targets, &mut out);
    out
}

/// The marker of each paragraph in one run of consecutive paragraphs (`None` for a plain one,
/// or a list paragraph whose definition the document does not carry).
fn visuals_in(paras: &[&DocxParagraph], numbering: &DocxNumbering) -> Vec<Option<ListVisual>> {
    let mut out = Vec::with_capacity(paras.len());
    // The list being counted (`numId`) and, per level, how many items of it were seen since
    // the level last restarted.
    let mut current: Option<u32> = None;
    let mut counts: Vec<u32> = Vec::new();
    for p in paras {
        let Some(num_id) = p.properties.num_id.filter(|n| *n != 0) else {
            current = None;
            out.push(None);
            continue;
        };
        let level = p.properties.ilvl.unwrap_or(0);
        let Some(def) = numbering.level_for(num_id, u32::from(level)) else {
            current = None;
            out.push(None);
            continue;
        };
        if current != Some(num_id) {
            current = Some(num_id);
            counts.clear();
        }
        counts.resize(usize::from(level) + 1, 0);
        counts[usize::from(level)] += 1;
        let values: Vec<u32> = counts
            .iter()
            .enumerate()
            .map(|(ilvl, seen)| {
                let start = numbering
                    .start_override(num_id, ilvl as u32)
                    .or_else(|| {
                        numbering
                            .level_for(num_id, ilvl as u32)
                            .and_then(|l| l.start)
                    })
                    .unwrap_or(1);
                start + seen - 1
            })
            .collect();
        let num_fmt = def.num_fmt.as_deref().unwrap_or("decimal");
        if num_fmt == "none" {
            out.push(None);
            continue;
        }
        let bullet = num_fmt == "bullet";
        let marker = if bullet {
            def.lvl_text
                .clone()
                .unwrap_or_else(|| "\u{2022}".to_string())
        } else {
            let mask = def
                .lvl_text
                .clone()
                .unwrap_or_else(|| format!("%{}", level + 1));
            fill_mask(&mask, num_id, &values, numbering)
        };
        let ilvl = i32::from(level);
        let left_tw = p
            .properties
            .indent_left
            .or(def.indent_left)
            .unwrap_or(LIST_INDENT_BASE + LIST_INDENT_STEP * ilvl);
        let hanging_tw = if p.properties.indent_first_line.is_some() {
            0
        } else {
            p.properties
                .indent_hanging
                .or(def.indent_hanging)
                .unwrap_or(LIST_HANGING)
        };
        out.push(Some(ListVisual {
            bullet,
            level,
            marker,
            left_tw,
            hanging_tw,
        }));
    }
    out
}

/// A `lvlText` mask with its `%N` placeholders filled: N is 1-based and names the level whose
/// counter (and number format) is used — `%1.%2` renders "2.1".
fn fill_mask(mask: &str, num_id: u32, values: &[u32], numbering: &DocxNumbering) -> String {
    let mut out = String::new();
    let mut chars = mask.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%'
            && let Some(d) = chars.peek().and_then(|d| d.to_digit(10)).filter(|d| *d > 0)
        {
            chars.next();
            let ilvl = d - 1;
            let value = values.get(ilvl as usize).copied().unwrap_or(1);
            let fmt = numbering
                .level_for(num_id, ilvl)
                .and_then(|l| l.num_fmt.clone())
                .unwrap_or_else(|| "decimal".to_string());
            out.push_str(&format_number(&fmt, value));
        } else {
            out.push(c);
        }
    }
    out
}

/// A counter in a `numFmt`: the formats Word's lists use, decimal for anything else.
fn format_number(num_fmt: &str, value: u32) -> String {
    let letters = |upper: bool| -> String {
        let mut s = String::new();
        let mut n = value.max(1);
        while n > 0 {
            let letter = (b'a' + ((n - 1) % 26) as u8) as char;
            s.insert(
                0,
                if upper {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                },
            );
            n = (n - 1) / 26;
        }
        s
    };
    let roman = |upper: bool| -> String {
        const TABLE: [(u32, &str); 13] = [
            (1000, "m"),
            (900, "cm"),
            (500, "d"),
            (400, "cd"),
            (100, "c"),
            (90, "xc"),
            (50, "l"),
            (40, "xl"),
            (10, "x"),
            (9, "ix"),
            (5, "v"),
            (4, "iv"),
            (1, "i"),
        ];
        let mut n = value.max(1);
        let mut s = String::new();
        for (v, sym) in TABLE {
            while n >= v {
                s.push_str(sym);
                n -= v;
            }
        }
        if upper { s.to_uppercase() } else { s }
    };
    match num_fmt {
        "lowerLetter" => letters(false),
        "upperLetter" => letters(true),
        "lowerRoman" => roman(false),
        "upperRoman" => roman(true),
        "decimalZero" => format!("{value:02}"),
        _ => value.to_string(),
    }
}

/// Everything the DOM projection of a run depends on — its revision marker too, so an
/// Accept or Reject that only moves markers repaints the paragraph.
fn run_signature(r: &DocxRun) -> String {
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        r.text,
        r.bold,
        r.italic,
        r.underline,
        r.strikethrough,
        r.font,
        r.font_size,
        r.color,
        r.comment_anchor,
        r.hyperlink_rid,
        r.revision
    )
}

// ── the comment margin: one card per comment, beside the paragraph it anchors ────────────────

/// How far the comment margin sits from the page's right edge, and how wide it is (CSS px —
/// index.html's `.comments-margin` carries the same width).
pub const MARGIN_GAP_PX: f64 = 12.0;
const MARGIN_WIDTH_PX: f64 = 220.0;
const CARD_GAP_PX: f64 = 4.0;

/// Lay the comment cards out beside the page: the margin's left edge is one gap right of the
/// page, and every comment's card sits at the top of the paragraph its range starts in (its
/// end marker, else its reference, when the start is not rendered — a reply, a point
/// comment). A card that would touch the card above it is pushed below it, so cards never
/// overlap; the paragraph's own line is kept as a connector. Cards are rebuilt from the
/// model — the margin is never edited in place. A hidden margin (the Comments switch off) is
/// shown for the measurement and hidden again, so the stacking is right when it comes back.
pub fn layout_comments(dom: &DomCtx, body: &DocxBody) {
    let Some(margin) = dom.margin.clone() else {
        return;
    };
    let Some(page) = dom.page.clone() else {
        return;
    };
    let Some(host) = margin.parent_element() else {
        return;
    };
    let Some(doc) = margin.owner_document() else {
        return;
    };
    let was_hidden = margin.class_list().contains("hidden");
    let margin_css = css_of(&margin);
    if was_hidden && let Some(css) = &margin_css {
        css.set_property("display", "block").ok();
    }
    margin.set_inner_html("");
    // Positions count from the host's padding-box origin, the way `top` of an absolutely
    // positioned child does; the host's scroll offset brings a scrolled document along.
    let host_rect = host.get_bounding_client_rect();
    let page_rect = page.get_bounding_client_rect();
    let scroll_top = host.scroll_top() as f64;
    let scroll_left = host.scroll_left() as f64;
    if let Some(css) = &margin_css {
        css.set_property(
            "left",
            &format!(
                "{:.2}px",
                page_rect.right() - host_rect.left() + scroll_left + MARGIN_GAP_PX
            ),
        )
        .ok();
        css.set_property("width", &format!("{MARGIN_WIDTH_PX}px"))
            .ok();
    }
    // Every comment with a rendered anchor: where its paragraph starts, and which block
    // that paragraph is in (the card carries it, as the page's paragraphs do).
    let mut anchors: Vec<(f64, usize, String)> = Vec::new();
    for (i, c) in body.comments.iter().enumerate() {
        if let Some((el, block)) = anchor_paragraph(&page, &c.id) {
            let r = el.get_bounding_client_rect();
            anchors.push((r.top() - host_rect.top() + scroll_top, i, block));
        }
    }
    anchors.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
    let mut cursor = 0.0f64;
    for (top, i, block) in anchors {
        let c = &body.comments[i];
        let card = doc.create_element("div").unwrap();
        card.set_class_name("comment-card");
        card.set_attribute("data-comment", &c.id).ok();
        card.set_attribute("data-block", &block).ok();
        card.set_attribute("role", "comment").ok();
        card.set_attribute("aria-label", &format!("Comment by {}", c.author))
            .ok();
        let y = top.max(cursor);
        if let Some(css) = css_of(&card) {
            css.set_property("top", &format!("{y:.2}px")).ok();
        }
        let who = doc.create_element("span").unwrap();
        who.set_class_name("cauthor");
        who.set_attribute("aria-hidden", "true").ok();
        who.set_text_content(Some(&initials(&c.author)));
        let text = doc.create_element("span").unwrap();
        text.set_class_name("ctext");
        text.set_text_content(Some(&c.text));
        card.append_child(&who).ok();
        card.append_child(&text).ok();
        margin.append_child(&card).ok();
        cursor = y + card.get_bounding_client_rect().height() + CARD_GAP_PX;
    }
    if was_hidden && let Some(css) = margin_css {
        css.remove_property("display").ok();
    }
}

/// An element's inline style declaration (`None` for a non-HTML element).
fn css_of(el: &Element) -> Option<CssStyleDeclaration> {
    el.dyn_ref::<HtmlElement>().map(|h| h.style())
}

/// The author's initials, as Word's comment bubbles show them ("Ada Lovelace" → "AL").
fn initials(author: &str) -> String {
    let init: String = author
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect();
    match init.is_empty() {
        true => author.chars().take(2).collect(),
        false => init,
    }
}

/// The paragraph showing comment `id`'s range: the one holding its start marker, else its
/// end marker, else its reference run — and the `data-block` of the block it sits in (the
/// paragraph itself, or the table a cell paragraph belongs to).
fn anchor_paragraph(page: &Element, id: &str) -> Option<(Element, String)> {
    for kind in ["Start", "End", "Reference"] {
        let selector = format!(r#"span.marker[data-comment='{kind}("{id}")']"#);
        if let Ok(Some(marker)) = page.query_selector(&selector)
            && let Ok(Some(p)) = marker.closest("p")
            && let Some(block) = p
                .closest("[data-block]")
                .ok()
                .flatten()
                .and_then(|b| b.get_attribute("data-block"))
        {
            return Some((p, block));
        }
    }
    None
}

// ── Selection ↔ model ───────────────────────────────────────────────────────────────────────

/// The caret (anchor == focus) as `(Target, char_offset)`. A range selection returns the
/// focus; callers that need both ends use [`selection_to_model`].
pub fn caret_to_model(page: &Element) -> Option<Caret> {
    let sel = web_sys::window()?.get_selection().ok().flatten()?;
    if sel.range_count() == 0 {
        return None;
    }
    let range = sel.get_range_at(0).ok()?;
    let node = range.end_container().ok()?;
    let off = range.end_offset().ok()? as usize;
    let (target, p) = ancestor_target(node.clone(), page)?;
    let offset = offset_in_block(&p, &node, off);
    Some(Caret { target, offset })
}

/// The selection as a model range; `AcrossBlocks` when anchor and focus sit in different
/// paragraphs (the spike's format/paste paths only act within one paragraph).
pub fn selection_to_model(page: &Element) -> Option<ModelRange> {
    let sel = web_sys::window()?.get_selection().ok().flatten()?;
    if sel.range_count() == 0 {
        return None;
    }
    let range = sel.get_range_at(0).ok()?;
    let an = range.start_container().ok()?;
    let ao = range.start_offset().ok()? as usize;
    let fn_ = range.end_container().ok()?;
    let fo = range.end_offset().ok()? as usize;
    let (ta, pa) = ancestor_target(an.clone(), page)?;
    let (tf, pf) = ancestor_target(fn_.clone(), page)?;
    if ta != tf {
        return Some(ModelRange::AcrossBlocks);
    }
    let s = offset_in_block(&pa, &an, ao);
    let e = offset_in_block(&pf, &fn_, fo);
    Some(ModelRange::Within {
        target: ta,
        start: s,
        end: e,
    })
}

/// Select the model range `[start, end)` of paragraph `target` in the page — a caret when both
/// ends are equal.
pub fn sel_dom(page: &Element, target: Target, start: usize, end: usize) {
    let Some(doc) = page.owner_document() else {
        return;
    };
    let parts = find_p(page, target);
    if parts.is_empty() {
        return;
    }
    // The element that shows model offset `off`: the last part of the paragraph that starts
    // at or before it — the text after a page break is a part of its own on the next sheet.
    let point = |off: usize| -> Option<(Node, usize)> {
        let mut part = None;
        for p in &parts {
            if off >= part_offset(p) {
                part = Some(p);
            }
        }
        let p = part.or(parts.last())?;
        dom_point(p, off - part_offset(p))
    };
    let (Some((a_node, a_off)), Some((b_node, b_off))) = (point(start), point(end)) else {
        return;
    };
    let Ok(range) = doc.create_range() else {
        return;
    };
    let Some(sel) = web_sys::window().and_then(|w| w.get_selection().ok().flatten()) else {
        return;
    };
    let _ = range.set_start(&a_node, a_off as u32);
    let _ = range.set_end(&b_node, b_off as u32);
    let _ = sel.remove_all_ranges();
    let _ = sel.add_range(&range);
}

/// Place the caret at a model offset inside the page's paragraph `c.target`.
pub fn caret_dom(page: &Element, c: Caret) {
    sel_dom(page, c.target, c.offset, c.offset);
}

/// Every element that shows `target`'s paragraph, in document order: its own `<p>`, then one
/// more per page break that splits the paragraph across sheets. (A table or picture block is
/// one element.)
fn find_p(page: &Element, target: Target) -> Vec<Element> {
    let selector = match target {
        Target::Body(block) => format!("[data-block=\"{block}\"]"),
        Target::Cell {
            table,
            row,
            cell,
            para,
        } => format!(
            "[data-block=\"{table}\"] [data-cell=\"{row}:{cell}\"] [data-cell-para=\"{para}\"]"
        ),
    };
    let Ok(found) = page.query_selector_all(&selector) else {
        return Vec::new();
    };
    (0..found.length())
        .filter_map(|i| found.item(i)?.dyn_into::<Element>().ok())
        .collect()
}

/// The model offset a paragraph part starts at: 0 for the paragraph's own element, the
/// `data-off` of a part a page break put on a later sheet.
fn part_offset(el: &Element) -> usize {
    el.get_attribute("data-off")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Walk up from `node` to the enclosing `<p>` — either a cell `<p data-cell-para>` inside
/// `<td data-cell="r:c">` inside `<table data-block="t">`, or a top-level `<p data-block="i">`.
fn ancestor_target(mut node: Node, page: &Element) -> Option<(Target, Element)> {
    let mut cell_para: Option<(usize, Element)> = None;
    let mut cell_rc: Option<(usize, usize)> = None;
    loop {
        if node.node_type() == Node::ELEMENT_NODE
            && let Some(el) = node.dyn_ref::<Element>()
        {
            if cell_para.is_none()
                && let Some(pi) = el
                    .get_attribute("data-cell-para")
                    .and_then(|s| s.parse().ok())
            {
                cell_para = Some((pi, el.clone()));
            }
            if cell_rc.is_none()
                && let Some(rc) = el.get_attribute("data-cell")
                && let Some((r, c)) = rc.split_once(':')
                && let (Ok(r), Ok(c)) = (r.parse(), c.parse())
            {
                cell_rc = Some((r, c));
            }
            if let Some(block) = el.get_attribute("data-block").and_then(|s| s.parse().ok()) {
                if let (Some((para, pe)), Some((row, cell))) = (cell_para, cell_rc) {
                    return Some((
                        Target::Cell {
                            table: block,
                            row,
                            cell,
                            para,
                        },
                        pe,
                    ));
                }
                return Some((Target::Body(block), el.clone()));
            }
            if el.is_same_node(Some(page)) {
                return None;
            }
        }
        node = node.parent_node()?;
    }
}

/// Unicode char offset of `(node, dom_offset)` inside its block element — skipping hidden
/// marker spans (they contribute 0 model chars) and the zero-width space of an empty `<p>` —
/// counted from where the element's part of the paragraph starts (`data-off`).
fn offset_in_block(p: &Element, node: &Node, dom_off: usize) -> usize {
    let mut off = part_offset(p);
    let mut done = false;
    walk_text(p, &mut |t: &Text, is_marker: bool| {
        if done {
            return;
        }
        let len = t.length() as usize;
        if is_marker {
            return;
        }
        if t.is_same_node(Some(node)) {
            // Count the characters before the DOM offset, minus a leading ZWSP if present.
            let s: String = t.data().chars().take(dom_off.min(len)).collect();
            off += s.chars().filter(|c| *c != '\u{200B}').count();
            done = true;
        } else {
            off += t.data().chars().filter(|c| *c != '\u{200B}').count();
        }
    });
    if !done {
        // Offset is on an element (e.g. the <p> itself): count all text before that child.
        off = part_offset(p);
        let children = p.child_nodes();
        for i in 0..children.length() {
            let child = children.item(i).unwrap();
            if child.is_same_node(Some(node)) {
                break;
            }
            count_text(&child, &mut off);
        }
    }
    off
}

fn count_text(node: &Node, off: &mut usize) {
    if let Some(t) = node.dyn_ref::<Text>() {
        *off += t.data().chars().filter(|c| *c != '\u{200B}').count();
        return;
    }
    if let Some(el) = node.dyn_ref::<Element>() {
        if el.get_attribute("class") == Some("marker".into()) {
            return;
        }
        let cs = el.child_nodes();
        for i in 0..cs.length() {
            count_text(&cs.item(i).unwrap(), off);
        }
    }
}

/// The DOM point `(node, offset)` for a model char offset inside block `p`.
fn dom_point(p: &Element, model_off: usize) -> Option<(Node, usize)> {
    let mut remaining = model_off;
    let mut result: Option<(Node, usize)> = None;
    walk_text(p, &mut |t: &Text, is_marker: bool| {
        if result.is_some() || is_marker {
            return;
        }
        let data = t.data();
        let chars: Vec<char> = data.chars().filter(|c| *c != '\u{200B}').collect();
        if remaining <= chars.len() {
            // Map the filtered index back to a DOM offset (ZWSP occupies one UTF-16 unit).
            let dom_idx = if data.starts_with('\u{200B}') {
                remaining + 1
            } else {
                remaining
            };
            result = Some((t.clone().dyn_into().unwrap(), dom_idx));
        } else {
            remaining -= chars.len();
        }
    });
    // Past the part's last character — the caret after a page break that ends the paragraph,
    // which shows nothing: the end of the element is where that is.
    result.or_else(|| {
        Some((
            p.clone().dyn_into().ok()?,
            p.child_nodes().length() as usize,
        ))
    })
}

/// Visit every text node under `root`, reporting whether it lives inside a hidden marker span.
fn walk_text(root: &Element, f: &mut dyn FnMut(&Text, bool)) {
    fn go(node: &Node, marker: bool, f: &mut dyn FnMut(&Text, bool)) {
        if let Some(t) = node.dyn_ref::<Text>() {
            f(t, marker);
            return;
        }
        let marker = marker
            || node
                .dyn_ref::<Element>()
                .is_some_and(|e| e.get_attribute("class") == Some("marker".into()));
        let cs = node.child_nodes();
        for i in 0..cs.length() {
            go(&cs.item(i).unwrap(), marker, f);
        }
    }
    let cs = root.child_nodes();
    for i in 0..cs.length() {
        go(&cs.item(i).unwrap(), false, f);
    }
}

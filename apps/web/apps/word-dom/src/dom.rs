//! The DOM projection of a `DocxBody`: render, reconcile in place, and map the browser's
//! Selection ↔ model `(block, char_offset)`.
//!
//! Design rule that makes the caret stable: a paragraph's `<p>` element is created ONCE
//! (keyed by block index in `DomCtx::paras`) and afterwards only its child text/span nodes
//! are rewritten. Leptos never re-renders this subtree — `contenteditable` is the browser's.

use std::collections::HashMap;

use wasm_bindgen::JsCast;
use web_sys::{Document as DomDocument, Element, Node, Text};

use wo_ooxml::model::{DocxBlock, DocxBody, DocxParagraph, DocxRun};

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
    /// Every rendered `<p>` (body and table-cell) keyed by its model target.
    pub paras: HashMap<Target, Element>,
    pub rendered_paras: usize,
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
    /// Full render: the page's children are replaced. Only on open and when the paragraph COUNT
    /// changes (Enter / merge), never on plain typing.
    pub fn render_all(&mut self, body: &DocxBody) {
        let Some(page) = self.page.clone() else {
            return;
        };
        page.set_inner_html("");
        self.paras.clear();
        index_images(body);
        for (i, block) in body.blocks.iter().enumerate() {
            let el = render_block(i, block, &mut self.paras);
            page.append_child(&el).ok();
        }
        self.rendered_paras = self.paras.len();
        self.revision += 1;
    }

    /// Force the next `reconcile_para` to rewrite `target` (used after native IME preedit).
    pub fn invalidate_para(&self, target: Target) {
        if let Some(el) = self.paras.get(&target) {
            let _ = el.remove_attribute("data-sig");
        }
    }
}

/// One block as a semantic element. Paragraphs: `<p data-block="i">` with one `<span>` per
/// run (text runs) — marker runs (comment anchors, field chars, bookmarks, sdt, revisions)
/// are emitted as hidden `<span class="marker">` so their model position stays visible to
/// the mapping code without being selectable text.
pub fn render_block(i: usize, block: &DocxBlock, paras: &mut HashMap<Target, Element>) -> Element {
    let doc = web_sys::window().unwrap().document().unwrap();
    match block {
        DocxBlock::Paragraph(p) => {
            let el = render_para_el(&doc, p);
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
                        let pe = render_para_el(&doc, p);
                        pe.set_attribute("data-cell-para", &pi.to_string()).ok();
                        paras.insert(
                            Target::Cell {
                                table: i,
                                row: r,
                                cell: c,
                                para: pi,
                            },
                            pe.clone(),
                        );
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

fn render_para_el(doc: &DomDocument, p: &DocxParagraph) -> Element {
    let el = doc.create_element("p").unwrap();
    if let Some(style) = &p.style_id {
        el.set_attribute("data-style", style).ok();
    }
    el.set_attribute(
        "data-sig",
        &p.runs
            .iter()
            .map(run_signature)
            .collect::<Vec<_>>()
            .join("|"),
    )
    .ok();
    apply_para_css(&el, &p.properties);
    for run in &p.runs {
        el.append_child(&run_node(doc, run)).ok();
    }
    if p.runs.iter().all(|r| r.text.is_empty()) {
        // A paragraph without characters has no text node to put a caret in — the blank
        // template's paragraph has one empty run. Keep it caret-able.
        el.append_child(&doc.create_text_node("\u{200B}")).ok();
    }
    el
}

fn apply_para_css(el: &Element, props: &wo_ooxml::model::DocxParagraphProperties) {
    let mut css = String::new();
    if let Some(a) = props.alignment {
        css.push_str(match a {
            wo_ooxml::model::TextAlignment::Left => "text-align:left;",
            wo_ooxml::model::TextAlignment::Center => "text-align:center;",
            wo_ooxml::model::TextAlignment::Right => "text-align:right;",
            wo_ooxml::model::TextAlignment::Both => "text-align:justify;",
        });
    }
    // twips → pt (÷20).
    if let Some(v) = props.indent_left {
        css.push_str(&format!("margin-left:{}pt;", v as f32 / 20.0));
    }
    if let Some(v) = props.indent_first_line {
        css.push_str(&format!("text-indent:{}pt;", v as f32 / 20.0));
    }
    if let Some(v) = props.spacing_before {
        css.push_str(&format!("margin-top:{}pt;", v as f32 / 20.0));
    }
    if let Some(v) = props.spacing_after {
        css.push_str(&format!("margin-bottom:{}pt;", v as f32 / 20.0));
    }
    if !css.is_empty() {
        el.set_attribute("style", &css).ok();
    }
}

/// A run as a DOM node. Marker runs (no text, a `comment_anchor`/`field`/`bookmark`/`sdt`) are
/// hidden spans; text runs are `<span>`s carrying their formatting as a `style`.
fn run_node(doc: &DomDocument, run: &DocxRun) -> Node {
    let is_marker = run.text.is_empty()
        && (run.comment_anchor.is_some()
            || run.field.is_some()
            || run.bookmark.is_some()
            || run.sdt.is_some());
    let el = doc.create_element("span").unwrap();
    if is_marker {
        el.set_attribute("class", "marker").ok();
        if let Some(a) = &run.comment_anchor {
            el.set_attribute("data-comment", &format!("{a:?}")).ok();
        }
        el.dyn_into::<Node>().unwrap()
    } else {
        if run.comment_anchor.is_some() {
            el.set_attribute("class", "comment-hl").ok();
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
        if run.hyperlink_rid.is_some() {
            el.set_attribute("data-link", "1").ok();
        }
        if !css.is_empty() {
            el.set_attribute("style", &css).ok();
        }
        if !run.text.is_empty() {
            el.append_child(&doc.create_text_node(&run.text)).ok();
        }
        if run.image_rid.is_some() {
            if let Some(img) = image_for_run(run) {
                el.append_child(&img).ok();
            }
        }
        el.dyn_into::<Node>().unwrap()
    }
}

thread_local! {
    /// rId → data URI, built at open from `DocxBody::image_rels` + `media`.
    static IMAGES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

use std::cell::RefCell;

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

// ── reconcile: the paragraph's <p> element is kept, its children are rewritten ──────────────

/// After a `DocOp`, sync every rendered paragraph (body or table cell) whose text/formatting
/// changed with the model. Because the `<p>` node identity is preserved, the browser's Selection
/// (which is anchored to text nodes inside it) is re-pointed by the caller's `caret_dom`.
pub fn reconcile_para(dom: &mut DomCtx, body: &DocxBody) {
    for (target, el) in dom.paras.clone() {
        let Some(p) = get_para(body, target) else {
            continue;
        };
        // Compare the run SIGNATURE (text AND formatting), not just the text: a FormatRun
        // changes no text, and a text-only comparison left the DOM showing the old style
        // (the spike's 6th finding).
        let want = p
            .runs
            .iter()
            .map(run_signature)
            .collect::<Vec<_>>()
            .join("|");
        if el.get_attribute("data-sig").as_deref() == Some(want.as_str()) {
            continue;
        }
        el.set_attribute("data-sig", &want).ok();
        el.set_inner_html("");
        let doc = web_sys::window().unwrap().document().unwrap();
        for run in &p.runs {
            el.append_child(&run_node(&doc, run)).ok();
        }
        if p.runs.iter().all(|r| r.text.is_empty()) {
            el.append_child(&doc.create_text_node("\u{200B}")).ok();
        }
    }
    dom.revision += 1;
}

/// Everything the DOM projection of a run depends on.
fn run_signature(r: &DocxRun) -> String {
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        r.text, r.bold, r.italic, r.underline, r.strikethrough, r.font, r.font_size, r.color
    )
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
    let Some(p) = find_p(page, target) else {
        return;
    };
    let (Some((a_node, a_off)), Some((b_node, b_off))) = (dom_point(&p, start), dom_point(&p, end))
    else {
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

fn find_p(page: &Element, target: Target) -> Option<Element> {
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
    page.query_selector(&selector).ok().flatten()
}

/// Walk up from `node` to the enclosing `<p>` — either a cell `<p data-cell-para>` inside
/// `<td data-cell="r:c">` inside `<table data-block="t">`, or a top-level `<p data-block="i">`.
fn ancestor_target(mut node: Node, page: &Element) -> Option<(Target, Element)> {
    let mut cell_para: Option<(usize, Element)> = None;
    let mut cell_rc: Option<(usize, usize)> = None;
    loop {
        if node.node_type() == Node::ELEMENT_NODE {
            if let Some(el) = node.dyn_ref::<Element>() {
                if cell_para.is_none() {
                    if let Some(pi) = el
                        .get_attribute("data-cell-para")
                        .and_then(|s| s.parse().ok())
                    {
                        cell_para = Some((pi, el.clone()));
                    }
                }
                if cell_rc.is_none() {
                    if let Some(rc) = el.get_attribute("data-cell") {
                        if let Some((r, c)) = rc.split_once(':') {
                            if let (Ok(r), Ok(c)) = (r.parse(), c.parse()) {
                                cell_rc = Some((r, c));
                            }
                        }
                    }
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
        }
        node = node.parent_node()?;
    }
}

/// Unicode char offset of `(node, dom_offset)` inside its block element — skipping hidden
/// marker spans (they contribute 0 model chars) and the zero-width space of an empty `<p>`.
fn offset_in_block(p: &Element, node: &Node, dom_off: usize) -> usize {
    let mut off = 0usize;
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
        off = 0;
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
    result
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

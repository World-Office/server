//! The pdf app's command layer: one [`AppCtx`] (all state as signals), the four
//! [`wo_editor_shell::command_bus::OpModule`]s that own the command bar's command set, and
//! the [`wo_editor_shell::app_frame::BarTab`] spec that drives it — the visio reference
//! port's shape, kept 1:1.
//!
//! The invariant the word app generalized (ADR-F4, enforced by [`CommandBus::audit`]): the
//! command bar and the bus own/dispatch EXACTLY the same command names, and every command
//! answers a human sentence — `Ok(detail)` for a real effect, `Err(reason)` for an honest
//! refusal. No command ever fakes success. All document mutations go through
//! [`AppCtx::mutate`] so undo snapshots exist for exactly the commands that changed it.
//!
//! What a mutation means HERE: this editor edits a PDF's ANNOTATIONS. The page content is
//! immutable (the raw bytes never change); every command mutates
//! `doc.pages[*].annotations`, so undo snapshots are per-page annotation matrices and
//! restoring one is exact — no re-serialize loss.
//!
//! Everything here runs on the host (`cargo test`) — signals are leptos's, the bus is the
//! shell's, the DOM and pdf.js never show up below `lib.rs`/`pdfjs.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use leptos::prelude::*;
use wo_editor_shell::app_frame::{BarControl, BarTab, DocSession};
use wo_editor_shell::canvas::{PagePixels, Pages};
use wo_editor_shell::command_bus::{Command, CommandBus, OpModule};
use wo_editor_shell::model::{Marker, Rect};
use wo_pdf::model::{PdfAnnotation, PdfDocument, PdfPage};
use wo_pdf::{PdfParser, PdfSerializer};

/// The zoom percents the React zoom combo offers (ViewTab zoom options).
pub const ZOOM_OPTIONS: &[&str] = &["50", "75", "100", "125", "150", "200"];

/// 96 dpi is the canvas geometry the whole wasm editor line renders at; zoom multiplies it.
pub const DPI: f64 = 96.0;

/// PDF pages are measured in points (1/72 in) — the conversion between the engine's world
/// and the canvas grid.
pub const PT_PER_IN: f64 = 72.0;

/// New annotations land at the React tool's fixed footprint (150×40 canvas px at 96 dpi,
/// i.e. 112.5×30 pt) with their top-left corner at the click point.
pub const ANNOT_W_PT: f32 = 112.5;
pub const ANNOT_H_PT: f32 = 30.0;

/// A pdf.js text item, in PDF pt with y already flipped to top-origin (the glue's `text()`
/// contract). `y` is the box TOP, not the baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct TextItem {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The annotation tools the React AnnotationEditor offers (h/s/u/t/m/g shortcuts).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Highlight,
    StrikeOut,
    Underline,
    TextNote,
    Stamp,
    FreeText,
}

impl Tool {
    /// `toggle*` bar command → tool.
    pub fn from_command(name: &str) -> Option<Self> {
        match name {
            "toggleHighlight" => Some(Self::Highlight),
            "toggleStrikeout" => Some(Self::StrikeOut),
            "toggleUnderline" => Some(Self::Underline),
            "toggleTextNote" => Some(Self::TextNote),
            "toggleStamp" => Some(Self::Stamp),
            "toggleFreeText" => Some(Self::FreeText),
            _ => None,
        }
    }

    /// The /Subtype the annotation-conversion round-trip writes (React `toolToSubtype`).
    pub fn subtype(self) -> &'static str {
        match self {
            Self::Highlight => "Highlight",
            Self::StrikeOut => "StrikeOut",
            Self::Underline => "Underline",
            Self::TextNote => "Text",
            Self::Stamp => "Stamp",
            Self::FreeText => "FreeText",
        }
    }

    /// The React tool's color, as PDF RGB ratios (annotation-conversion.ts's hexToRgb).
    pub fn color(self) -> [f32; 3] {
        match self {
            Self::Highlight => [1.0, 0.92, 0.23], // #FFEB3B
            Self::StrikeOut => [0.96, 0.26, 0.21], // #F44336
            Self::Underline => [0.13, 0.59, 0.95], // #2196F3
            Self::TextNote => [1.0, 0.60, 0.0],   // #FF9800
            Self::Stamp => [0.61, 0.15, 0.69],    // #9C27B0
            Self::FreeText => [0.30, 0.69, 0.31], // #4CAF50
        }
    }

    /// The lowercase tool name the React store uses (status lines + the marker label).
    pub fn name(self) -> &'static str {
        match self {
            Self::Highlight => "highlight",
            Self::StrikeOut => "strikeout",
            Self::Underline => "underline",
            Self::TextNote => "text note",
            Self::Stamp => "stamp",
            Self::FreeText => "free text",
        }
    }
}

/// One undo step: the per-page annotation matrix BEFORE a mutation. The raw bytes never
/// change, so restoring a matrix is exact.
pub type AnnotSnapshot = Vec<Vec<PdfAnnotation>>;

// ── app context ─────────────────────────────────────────────────────────────────────────────

/// Every piece of app state, all signals so the frame repaints only when pixels change.
/// `Mutex` (not `RefCell`) for everything the pixel closure touches: `PagePixels` must be
/// `Send + Sync`, and `Mutex` is Sync.
pub struct AppCtx {
    /// The parsed document — the SOURCE OF TRUTH for pages, sizes, text and annotations.
    pub doc: RwSignal<PdfDocument>,
    /// The ORIGINAL pdf bytes, immutable after open (undo never re-serializes, so page
    /// content can never degrade).
    pub raw: RwSignal<Vec<u8>>,
    pub pages: Pages,
    pub status: RwSignal<String>,
    pub session: DocSession,
    /// The boot's "ready — …" sentence; pdf.js progress appends to it, never replaces it.
    pub ready_detail: RwSignal<String>,
    /// The active annotation tool (None = clicks only select).
    pub tool: RwSignal<Option<Tool>>,
    /// The selected annotation: (page, index in page).
    pub selected: RwSignal<Option<(usize, usize)>>,
    /// The page the next command targets (set by clicks, thumbnails, next/prev).
    pub current_page: RwSignal<usize>,
    pub zoom: RwSignal<u32>,
    pub thumbs: RwSignal<bool>,
    /// pdf.js text items per page (empty on the host — no pdf.js there).
    pub text_items: RwSignal<Vec<Vec<TextItem>>>,
    /// The active search term (lowercased; drives overlay hit markers).
    pub query: RwSignal<String>,
    /// pdf.js has an OPEN document — page renders may be kicked (before that, a kick would
    /// only be refused by the glue and marked failed before its chance to run).
    pub render_ready: RwSignal<bool>,
    /// The view EPOCH: bumped by [`AppCtx::set_sizes`] and [`AppCtx::sync_overlay`]. The
    /// shell's CanvasPageView keys its pages and markers by INDEX, so a changed value at
    /// the same index never re-renders (zoom sizes, moved markers); the app remounts its
    /// whole document subtree per epoch — canvases repaint from the pixel cache, markers
    /// rebuild — and the shell stays untouched.
    pub view_epoch: RwSignal<u64>,
    pub undo: Mutex<Vec<AnnotSnapshot>>,
    pub redo: Mutex<Vec<AnnotSnapshot>>,
    /// Finished page renders: (page, width px) → RGBA (pdf.js is async; the sync paint seam
    /// serves what it has and kicks the rest).
    pub rendered: Mutex<HashMap<(u32, u32), Vec<u8>>>,
    pub pending: Mutex<HashSet<(u32, u32)>>,
    /// Render failures stay failed — a retry loop would spin the rev forever.
    pub failed: Mutex<HashMap<(u32, u32), String>>,
    /// Pages whose text layer has been loaded (loaded once; pdf.js is not free).
    pub text_loaded: Mutex<HashSet<usize>>,
}

impl AppCtx {
    pub fn new(status: RwSignal<String>) -> Self {
        let bytes = blank_pdf();
        let doc = PdfParser::new()
            .parse(&bytes)
            .unwrap_or_else(|_| PdfDocument {
                version: String::new(),
                page_count: 1,
                metadata: Default::default(),
                pages: vec![PdfPage {
                    number: 1,
                    width: Some(612.0),
                    height: Some(792.0),
                    text: Some(String::new()),
                    rotation: 0,
                    annotations: vec![],
                }],
                objects: vec![],
                linearized: false,
                xref_type: Default::default(),
                encryption: None,
            });
        let ctx = Self {
            doc: RwSignal::new(doc),
            raw: RwSignal::new(bytes),
            pages: Pages::new(),
            status,
            session: DocSession::new(),
            ready_detail: RwSignal::new(String::new()),
            tool: RwSignal::new(None),
            selected: RwSignal::new(None),
            current_page: RwSignal::new(0),
            zoom: RwSignal::new(100),
            thumbs: RwSignal::new(false),
            text_items: RwSignal::new(vec![]),
            query: RwSignal::new(String::new()),
            undo: Mutex::new(vec![]),
            redo: Mutex::new(vec![]),
            rendered: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashSet::new()),
            failed: Mutex::new(HashMap::new()),
            text_loaded: Mutex::new(HashSet::new()),
            render_ready: RwSignal::new(false),
            view_epoch: RwSignal::new(0),
        };
        ctx.set_sizes();
        ctx
    }

    /// Canvas size of every page at the current zoom: pt × (96/72 dpi) × zoom.
    pub fn set_sizes(&self) {
        let scale = px_per_pt(self.zoom.get_untracked());
        let sizes: Vec<(u32, u32)> = self
            .doc
            .with_untracked(|d| {
                d.pages
                    .iter()
                    .map(|p| {
                        let (w, h) = page_pt(p);
                        (
                            (w * scale).round().max(1.0) as u32,
                            (h * scale).round().max(1.0) as u32,
                        )
                    })
                    .collect()
            });
        self.pages.sizes.set(sizes);
        self.pages.rev.set(self.pages.rev.get_untracked() + 1);
        self.view_epoch.set(self.view_epoch.get_untracked() + 1);
    }

    /// The shell's paint seam: page `page` at exactly `w×h` px. pdf.js renders ASYNC — the
    /// seam serves the cache when the render has landed (white placeholder before that) and
    /// kicks exactly one render per `(page, width)`; the rev bump repaints when it lands.
    /// The width decides the scale, so the same closure paints main pages AND thumbnails.
    pub fn pixels(self_arc: &std::sync::Arc<AppCtx>) -> PagePixels {
        let ctx = std::sync::Arc::downgrade(self_arc);
        std::sync::Arc::new(move |page, w, h| {
            let ctx = ctx
                .upgrade()
                .ok_or_else(|| "app context gone".to_string())?;
            let key = (page, w);
            if let Some(rgba) = ctx.rendered.lock().expect("render lock").get(&key) {
                return Ok(rgba.clone());
            }
            let white = vec![255u8; (w as usize) * (h as usize) * 4];
            // A render that failed ONCE stays failed: retrying would spin the rev forever
            // (fail → repaint → miss → respawn), and the honest sentence is already on the
            // status line via render_failure(). And before pdf.js has its document open,
            // a kick would only be refused — the mount paints white until it is ready.
            let fresh = ctx.render_ready.get_untracked()
                && !ctx.failed.lock().expect("failed lock").contains_key(&key)
                && ctx.pending.lock().expect("pending lock").insert(key);
            if fresh {
                // The pdf.js scale is CANVAS PX PER PT: target width over the page's width
                // in pt (the same rule the sizes were derived from).
                let ptw = ctx.doc.with_untracked(|d| {
                    d.pages
                        .get(key.0 as usize)
                        .map(|p| page_pt(p).0)
                        .unwrap_or(612.0)
                });
                let scale = f64::from(key.1) / ptw;
                let ctx2 = ctx.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let out = crate::pdfjs::render_rgba(key.0 + 1, scale).await;
                    let mut failed = ctx2.failed.lock().expect("failed lock");
                    match out {
                        Ok(rgba) => {
                            ctx2.rendered.lock().expect("render lock").insert(key, rgba);
                        }
                        Err(e) => {
                            // A failed page render is user-visible (the honest sentence),
                            // not a silent white page.
                            ctx2
                                .status
                                .set(format!("render page {} failed — {e}", key.0 + 1));
                            failed.insert(key, e);
                        }
                    }
                    drop(failed);
                    ctx2.pending.lock().expect("pending lock").remove(&key);
                    ctx2.pages.rev.set(ctx2.pages.rev.get_untracked() + 1);
                });
            }
            let _ = h;
            Ok(white)
        })
    }

    /// A render failure sentence for page `page` (the paint effect surfaces it once).
    pub fn render_failure(&self, page: u32, w: u32) -> Option<String> {
        self.failed.lock().expect("failed lock").get(&(page, w)).cloned()
    }

    /// Store pdf.js text items for one page and refresh the overlay (text + search hits).
    pub fn install_text_items(&self, page: usize, items: Vec<TextItem>) {
        self.text_loaded.lock().expect("text lock").insert(page);
        self.text_items.update_untracked(|v| {
            if v.len() <= page {
                v.resize(page + 1, vec![]);
            }
            v[page] = items;
        });
        self.sync_overlay();
    }

    /// The overlay: annotation markers (class per /Subtype), the text layer (transparent
    /// `.txt` spans), search hits, and the selection outline — in canvas px, top-left origin.
    pub fn sync_overlay(&self) {
        let scale = px_per_pt(self.zoom.get_untracked());
        let query = self.query.get_untracked().to_lowercase();
        let mut markers: Vec<Marker> = Vec::new();
        self.doc.with_untracked(|d| {
            for (pi, page) in d.pages.iter().enumerate() {
                let (_, pth) = page_pt(page);
                for (ai, a) in page.annotations.iter().enumerate() {
                    let r = annot_px_rect(a, pth, scale);
                    let contents = a.contents.as_deref().unwrap_or_default();
                    let label = format!(
                        "{} annotation \"{}\" — rect ({:.0}, {:.0}, {:.0}, {:.0}) pt",
                        a.subtype, contents, a.rect[0], a.rect[1], a.rect[2], a.rect[3]
                    );
                    let mut m = Marker::new(pi, r, format!("ann-{}", annot_class(&a.subtype)));
                    m.label = Some(label);
                    if self.selected.get_untracked() == Some((pi, ai)) {
                        // Selected: the outline marker paints on top of the tinted one.
                        markers.push(Marker::new(pi, r, "ann-sel"));
                    }
                    markers.push(m);
                }
                // The text layer: one transparent span per pdf.js item; a hit gets a
                // highlight marker INSTEAD (both would double-paint the same spot).
                if let Some(items) = self.text_items.get_untracked().get(pi) {
                    for it in items {
                        let is_hit = !query.is_empty() && it.text.to_lowercase().contains(&query);
                        let rect = Rect::new(
                            it.x * scale as f32,
                            it.y * scale as f32,
                            (it.w * scale as f32).max(2.0),
                            (it.h * scale as f32).max(2.0),
                        );
                        let mut m = if is_hit {
                            Marker::new(pi, rect, "search-hit")
                        } else {
                            Marker::new(pi, rect, "txt")
                        };
                        m.label = Some(it.text.clone());
                        markers.push(m);
                    }
                }
            }
        });
        self.pages.overlay.update(|o| o.markers = markers);
        self.view_epoch.set(self.view_epoch.get_untracked() + 1);
    }

    /// Canvas-px click → PDF pt with y up (the annotation geometry the engine stores).
    /// `None` when the page does not exist.
    pub fn canvas_to_pdf(&self, page: usize, x: f32, y: f32) -> Option<(f32, f32)> {
        let scale = px_per_pt(self.zoom.get_untracked()) as f32;
        let p = self.doc.with_untracked(|d| d.pages.get(page).cloned());
        let (_, pth) = page_pt(&p?);
        Some((x / scale, (pth - f64::from(y / scale)) as f32))
    }

    /// Topmost annotation under canvas-px `(x, y)` on `page`: `(index, name)`.
    pub fn hit_test(&self, page: usize, x: f32, y: f32) -> Option<(usize, String)> {
        let scale = px_per_pt(self.zoom.get_untracked());
        self.doc.with_untracked(|d| {
            let p = d.pages.get(page)?;
            let (_, pth) = page_pt(p);
            for (i, a) in p.annotations.iter().enumerate().rev() {
                let r = annot_px_rect(a, pth, scale);
                if f64::from(x) >= f64::from(r.x)
                    && f64::from(y) >= f64::from(r.y)
                    && f64::from(x) <= f64::from(r.x + r.w)
                    && f64::from(y) <= f64::from(r.y + r.h)
                {
                    let name = a
                        .name
                        .clone()
                        .unwrap_or_else(|| format!("{} annotation", a.subtype));
                    return Some((i, name));
                }
            }
            None
        })
    }

    /// Snapshot the annotations for undo, clear redo, run `f` on the doc, repaint the
    /// overlay. The ONE mutation path — commands never touch `ctx.doc` directly. The raw
    /// bytes are intentionally untouched: page content is immutable in this editor.
    fn mutate(
        &self,
        f: impl FnOnce(&mut PdfDocument) -> Result<String, String>,
    ) -> Result<String, String> {
        {
            let mut undo = self.undo.lock().expect("undo lock");
            undo.push(self.snapshot_annots());
            if undo.len() > 100 {
                undo.remove(0);
            }
        }
        self.redo.lock().expect("redo lock").clear();
        let detail = self.doc.update_untracked(|d| f(d));
        match &detail {
            Ok(_) => {
                self.sync_overlay();
            }
            Err(_) => {
                // Refused mutations roll the snapshot back out: undo must only ever reach
                // states the document really had.
                self.undo.lock().expect("undo lock").pop();
            }
        }
        detail
    }

    fn snapshot_annots(&self) -> AnnotSnapshot {
        self.doc.with_untracked(|d| {
            d.pages
                .iter()
                .map(|p| p.annotations.clone())
                .collect::<Vec<_>>()
        })
    }

    /// Restore a per-page annotation matrix (undo/redo). Sizes cannot change, so only the
    /// overlay repaints.
    fn install_annots(&self, snap: AnnotSnapshot) {
        self.doc.update_untracked(|d| {
            for (page, annots) in d.pages.iter_mut().zip(snap) {
                page.annotations = annots;
            }
        });
        self.selected.set(None);
        self.sync_overlay();
    }

    /// The annotation COUNT sentence every mutating command ends its detail with.
    pub fn annot_count(&self) -> usize {
        self.doc
            .with_untracked(|d| d.pages.iter().map(|p| p.annotations.len()).sum())
    }

    /// Open raw PDF bytes: parse, install, reset selection/undo, repaint.
    /// `Err` carries the parser's sentence (the caller puts it on the status line).
    pub fn open_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        let detail = self.install_bytes(bytes)?;
        self.undo.lock().expect("undo lock").clear();
        self.redo.lock().expect("redo lock").clear();
        Ok(detail)
    }

    /// Parse + install + repaint, WITHOUT touching the undo/redo stacks (kept for the
    /// raw-bytes install path; the undo walk itself restores annotation matrices).
    fn install_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        if !wo_pdf::is_pdf_file(bytes) {
            return Err("not a PDF (the file does not start with %PDF-)".to_string());
        }
        let doc = PdfParser::new()
            .parse(bytes)
            .map_err(|e| format!("not a readable PDF ({e})"))?;
        let detail = format!(
            "{} page(s), {} annotation(s) — zoom {}%",
            doc.pages.len(),
            doc.pages.iter().map(|p| p.annotations.len()).sum::<usize>(),
            self.zoom.get_untracked()
        );
        let items_len = doc.pages.len();
        self.doc.update_untracked(|cur| *cur = doc);
        self.raw.update_untracked(|cur| *cur = bytes.to_vec());
        self.tool.set(None);
        self.selected.set(None);
        self.current_page.set(0);
        self.query.set(String::new());
        self.pages.overlay.update(|o| *o = Default::default());
        self.text_items.set(vec![]);
        self.text_loaded.lock().expect("text lock").clear();
        self.rendered.lock().expect("render lock").clear();
        self.pending.lock().expect("pending lock").clear();
        self.failed.lock().expect("failed lock").clear();
        let _ = items_len;
        self.set_sizes();
        Ok(detail)
    }
}

// ── geometry ────────────────────────────────────────────────────────────────────────────────

/// Canvas px per PDF pt at `zoom` percent: 96 dpi over 72 pt/in, zoom-scaled.
pub fn px_per_pt(zoom: u32) -> f64 {
    DPI / PT_PER_IN * f64::from(zoom) / 100.0
}

/// The page's size in pt (the engine stores `Option<f32>`; a page without a MediaBox is
/// US Letter, pdf.js's own fallback).
pub fn page_pt(p: &PdfPage) -> (f64, f64) {
    (
        f64::from(p.width.unwrap_or(612.0)),
        f64::from(p.height.unwrap_or(792.0)),
    )
}

/// The marker CSS class for an annotation /Subtype (`ann-Highlight`, …) — the classes the
/// stylesheet in index.html styles per tool color.
fn annot_class(subtype: &str) -> &'static str {
    match subtype {
        "Highlight" => "Highlight",
        "StrikeOut" => "StrikeOut",
        "Underline" => "Underline",
        "Text" => "Text",
        "Stamp" => "Stamp",
        "FreeText" => "FreeText",
        _ => "Other",
    }
}

/// A PDF rect ([llx, lly, urx, ury], y up) → a canvas-px Rect (y down) for the overlay.
pub fn annot_px_rect(a: &PdfAnnotation, page_h_pt: f64, scale: f64) -> Rect {
    let [llx, lly, urx, ury] = a.rect;
    let x = f64::from(llx) * scale;
    let y = (page_h_pt - f64::from(ury)) * scale;
    let w = (f64::from(urx) - f64::from(llx)) * scale;
    let h = (f64::from(ury) - f64::from(lly)) * scale;
    Rect::new(x as f32, y as f32, (w as f32).max(2.0), (h as f32).max(2.0))
}

/// A new annotation's rect for a click at PDF-pt `(x, y)` (the TOP-LEFT corner): y up.
pub fn annot_rect_at(x: f32, y: f32) -> [f32; 4] {
    [x, y - ANNOT_H_PT, x + ANNOT_W_PT, y]
}

/// The quadPoints the text-markup subtypes carry (React annotation-conversion.ts: the
/// rect's 4 corners, y up, in the quad order).
pub fn quad_points(rect: &[f32; 4]) -> Vec<f32> {
    let [llx, lly, urx, ury] = *rect;
    vec![llx, lly, urx, lly, llx, ury, urx, ury]
}

// ── the document model ──────────────────────────────────────────────────────────────────────

/// A fresh one-page blank PDF — what "New" means for THIS app (generated by the real
/// engine's serializer, so `is_pdf_file` and any parser accept it).
pub fn blank_pdf() -> Vec<u8> {
    let doc = PdfDocument {
        version: String::new(),
        page_count: 1,
        metadata: Default::default(),
        pages: vec![PdfPage {
            number: 1,
            width: Some(612.0),
            height: Some(792.0),
            text: Some(String::new()),
            rotation: 0,
            annotations: vec![],
        }],
        objects: vec![],
        linearized: false,
        xref_type: Default::default(),
        encryption: None,
    };
    PdfSerializer::new()
        .serialize(&doc)
        .unwrap_or_else(|_| b"%PDF-1.7\n%%EOF\n".to_vec())
}

/// Next free annotation name across the whole document ("wo-annot-3" when 1 and 2 exist).
fn next_annot_name(doc: &PdfDocument) -> String {
    let max = doc
        .pages
        .iter()
        .flat_map(|p| p.annotations.iter())
        .filter_map(|a| {
            a.name
                .as_deref()?
                .strip_prefix("wo-annot-")?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("wo-annot-{}", max + 1)
}

// ── search / replace (the plain Leptos search box — no Monaco in this port) ─────────────────

/// Search the document TEXT (the engine extracted it per page at parse time) and mark the
/// pdf.js text items that match. The status answers with pages and counts — honestly, even
/// when nothing matches.
pub fn search(ctx: &AppCtx, q: &str) -> Result<String, String> {
    let term = q.trim().to_string();
    if term.is_empty() {
        return Err("type something into the search box first".to_string());
    }
    let lower = term.to_lowercase();
    let mut hits: Vec<String> = vec![];
    let mut total = 0usize;
    ctx.doc.with_untracked(|d| {
        for (i, p) in d.pages.iter().enumerate() {
            let n = p
                .text
                .as_deref()
                .map(|t| {
                    let hay = t.to_lowercase();
                    let mut n = 0;
                    let mut at = 0;
                    while let Some(pos) = hay[at..].find(&lower) {
                        n += 1;
                        at += pos + lower.len();
                    }
                    n
                })
                .unwrap_or(0);
            if n > 0 {
                hits.push(format!("page {} ({n} match{})", i + 1, if n == 1 { "" } else { "es" }));
            }
            total += n;
        }
    });
    ctx.query.set(term.clone());
    ctx.sync_overlay();
    if total == 0 {
        return Err(format!("\"{term}\" — not found in the document text"));
    }
    Ok(format!(
        "\"{term}\" found: {} — {} match{} in total",
        hits.join(", "),
        total,
        if total == 1 { "" } else { "es" }
    ))
}

/// Replace the SELECTED annotation's note text — the only text this editor can honestly
/// replace (page content is immutable). A plain Leptos box drives it, no Monaco.
pub fn replace_selected(ctx: &AppCtx, value: &str) -> Result<String, String> {
    let sel = ctx.selected.get_untracked();
    let (page, idx) =
        sel.ok_or("replace — select an annotation first (click it on the page)")?;
    let value = value.to_string();
    ctx.mutate(move |d| {
        let a = d
            .pages
            .get_mut(page)
            .and_then(|p| p.annotations.get_mut(idx))
            .ok_or("replace — the selected annotation is gone (the document changed)")?;
        a.contents = Some(value.clone());
        let name = a.name.clone().unwrap_or_else(|| a.subtype.clone());
        Ok(format!(
            "\"{name}\" on page {} now reads \"{value}\"",
            page + 1
        ))
    })
}

// ── module: file ────────────────────────────────────────────────────────────────────────────

pub const FILE_OWNED: &[&str] = &["newDocument", "saveDocument", "exportPdf", "exportPng"];

fn file_exec(cmd: &Command, _ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "newDocument" | "saveDocument" | "exportPdf" | "exportPng" => Some(Err(
            "the file verbs are async docserver round-trips — this sync fallback exists only so the bus's ownership covers the bar (lib.rs dispatches them before the bus)".to_string(),
        )),
        _ => None,
    }
}

// ── module: annotate ────────────────────────────────────────────────────────────────────────

pub const ANNOTATE_OWNED: &[&str] = &[
    "toggleHighlight",
    "toggleStrikeout",
    "toggleUnderline",
    "toggleTextNote",
    "toggleStamp",
    "toggleFreeText",
    "deleteAnnotation",
    "clearAnnotations",
];

fn annotate_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "toggleHighlight" | "toggleStrikeout" | "toggleUnderline" | "toggleTextNote"
        | "toggleStamp" | "toggleFreeText" => {
            let tool = Tool::from_command(cmd.name.as_str())?;
            let active = ctx.tool.get_untracked() == Some(tool);
            ctx.tool.set(if active { None } else { Some(tool) });
            Some(Ok(if active {
                format!("{} tool off — clicks select annotations again", tool.name())
            } else {
                format!(
                    "{} tool active — click a page to place a {} (112.5×30 pt)",
                    tool.name(),
                    tool.name()
                )
            }))
        }
        "deleteAnnotation" => Some(delete_annotation(ctx)),
        "clearAnnotations" => Some(clear_annotations(ctx)),
        _ => None,
    }
}

/// Place a new annotation of `tool` at PDF-pt `(x, y)` (the click point, top-left corner).
pub fn place_annotation(ctx: &AppCtx, page: usize, x: f32, y: f32, tool: Tool) -> Result<String, String> {
    ctx.mutate(move |d| {
        // The name must be derived BEFORE the mutable page borrow (next_annot_name walks
        // the whole document immutably).
        let name = next_annot_name(d);
        let p = d
            .pages
            .get_mut(page)
            .ok_or("the document has no such page")?;
        let rect = annot_rect_at(x, y);
        let is_markup = matches!(
            tool,
            Tool::Highlight | Tool::StrikeOut | Tool::Underline
        );
        p.annotations.push(PdfAnnotation {
            subtype: tool.subtype().to_string(),
            rect,
            contents: if tool == Tool::TextNote || tool == Tool::FreeText {
                Some(String::new())
            } else {
                None
            },
            author: Some("User".to_string()),
            modified: None,
            quad_points: if is_markup {
                Some(quad_points(&rect))
            } else {
                None
            },
            color: Some(tool.color()),
            opacity: Some(0.8),
            open: None,
            name: Some(name.clone()),
            border: if tool == Tool::FreeText {
                Some(vec![0.0, 0.0, 0.0])
            } else {
                None
            },
        });
        ctx.selected.set(Some((page, p.annotations.len() - 1)));
        Ok(format!(
            "{} {}×{} pt at ({x:.1}, {y:.1}) on page {} — \"{}\", {} annotation(s) total",
            tool.name(),
            ANNOT_W_PT,
            ANNOT_H_PT,
            page + 1,
            name,
            d.pages.iter().map(|p| p.annotations.len()).sum::<usize>()
        ))
    })
}

fn delete_annotation(ctx: &AppCtx) -> Result<String, String> {
    let sel = ctx.selected.get_untracked();
    let (page, idx) =
        sel.ok_or("deleteAnnotation — select an annotation first (click it on the page)")?;
    ctx.mutate(move |d| {
        let a = d
            .pages
            .get_mut(page)
            .and_then(|p| {
                if idx < p.annotations.len() {
                    Some(p.annotations.remove(idx))
                } else {
                    None
                }
            })
            .ok_or("deleteAnnotation — the selected annotation is gone (the document changed)")?;
        let left = d.pages.iter().map(|p| p.annotations.len()).sum::<usize>();
        let name = a.name.clone().unwrap_or_else(|| a.subtype.clone());
        Ok(format!(
            "\"{name}\" on page {} deleted — {left} annotation(s) left",
            page + 1
        ))
    })
}

fn clear_annotations(ctx: &AppCtx) -> Result<String, String> {
    ctx.mutate(|d| {
        let mut n = 0;
        for p in &mut d.pages {
            n += p.annotations.len();
            p.annotations.clear();
        }
        if n == 0 {
            return Err("clearAnnotations — the document has no annotations".to_string());
        }
        Ok(format!("{n} annotation(s) cleared — the pages themselves are untouched"))
    })
}

// ── module: view ────────────────────────────────────────────────────────────────────────────

pub const VIEW_OWNED: &[&str] = &[
    "zoom",
    "zoomIn",
    "zoomOut",
    "nextPage",
    "prevPage",
    "toggleThumbnails",
];

fn view_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "zoom" => Some(zoom_to(ctx, cmd.get("value"))),
        "zoomIn" | "zoomOut" => Some(zoom_step(ctx, cmd.name.as_str() == "zoomIn")),
        "nextPage" | "prevPage" => Some(step_page(ctx, cmd.name.as_str() == "nextPage")),
        "toggleThumbnails" => {
            let on = !ctx.thumbs.get_untracked();
            ctx.thumbs.set(on);
            Some(Ok(if on {
                "thumbnails on — click one to make its page current".to_string()
            } else {
                "thumbnails off".to_string()
            }))
        }
        _ => None,
    }
}

fn zoom_to(ctx: &AppCtx, value: Option<&str>) -> Result<String, String> {
    let v = value.ok_or("zoom — no value given (the combo dispatches zoom value=…)")?;
    let pct: u32 = v
        .trim()
        .trim_end_matches('%')
        .parse()
        .map_err(|_| format!("zoom — \"{v}\" is not a percent"))?;
    if !(10..=400).contains(&pct) {
        return Err(format!("zoom — {pct}% is out of range (10–400)"));
    }
    ctx.zoom.set(pct);
    ctx.set_sizes();
    ctx.sync_overlay();
    Ok(format!("zoom {pct}%"))
}

fn zoom_step(ctx: &AppCtx, grow: bool) -> Result<String, String> {
    let cur = ctx.zoom.get_untracked();
    let mut options = ZOOM_OPTIONS
        .iter()
        .filter_map(|o| o.parse::<u32>().ok())
        .collect::<Vec<_>>();
    options.sort_unstable();
    let next = if grow {
        options
            .into_iter()
            .find(|o| *o > cur)
            .ok_or("zoomIn — already at the maximum zoom")?
    } else {
        options
            .into_iter()
            .rev()
            .find(|o| *o < cur)
            .ok_or("zoomOut — already at the minimum zoom")?
    };
    zoom_to(ctx, Some(&next.to_string()))
}

fn step_page(ctx: &AppCtx, forward: bool) -> Result<String, String> {
    let count = ctx.doc.with_untracked(|d| d.pages.len());
    let cur = ctx.current_page.get_untracked();
    if count == 0 {
        return Err(format!(
            "{} — the document has no pages",
            if forward { "nextPage" } else { "prevPage" }
        ));
    }
    let (next, at_edge) = if forward {
        (cur + 1, cur + 1 >= count)
    } else {
        (cur.saturating_sub(1), cur == 0)
    };
    if at_edge {
        return Err(format!(
            "{} — page {} is already the {} ({count} page(s) in the document)",
            if forward { "nextPage" } else { "prevPage" },
            cur + 1,
            if forward { "last" } else { "first" }
        ));
    }
    ctx.current_page.set(next);
    Ok(format!("page {} of {count} is current", next + 1))
}

// ── module: edit ────────────────────────────────────────────────────────────────────────────

pub const EDIT_OWNED: &[&str] = &["undo", "redo"];

fn edit_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "undo" => Some(undo(ctx)),
        "redo" => Some(redo(ctx)),
        _ => None,
    }
}

fn undo(ctx: &AppCtx) -> Result<String, String> {
    let step = ctx
        .undo
        .lock()
        .expect("undo lock")
        .pop()
        .ok_or("undo — nothing to undo (no annotation changed yet)")?;
    ctx.redo.lock().expect("redo lock").push(ctx.snapshot_annots());
    ctx.install_annots(step);
    Ok(format!(
        "one step back — {} annotation(s) now",
        ctx.annot_count()
    ))
}

fn redo(ctx: &AppCtx) -> Result<String, String> {
    let step = ctx
        .redo
        .lock()
        .expect("redo lock")
        .pop()
        .ok_or("redo — nothing to redo (undo first)")?;
    ctx.undo.lock().expect("undo lock").push(ctx.snapshot_annots());
    ctx.install_annots(step);
    Ok(format!(
        "one step forward — {} annotation(s) now",
        ctx.annot_count()
    ))
}

// ── the bus + the bar ───────────────────────────────────────────────────────────────────────

/// The four modules: file / annotate / view / edit. Ownership is disjoint by construction
/// (asserted by the audit test).
pub fn build_bus() -> Result<CommandBus<AppCtx>, String> {
    CommandBus::from_modules(vec![
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("annotate", ANNOTATE_OWNED, annotate_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
    ])
}

/// The command bar spec — plain data, `&'static str` all the way down. The ids are the
/// probes' contract (`#cmd-…`); the commands are the bus's owners. Modeled on the React
/// pdf editor's toolbar: the annotation tool checkboxes, the zoom combo, page stepping and
/// the undo/redo pair.
pub fn bar_tabs() -> Vec<BarTab> {
    vec![
        BarTab {
            id: "file",
            label: "File",
            controls: vec![
                BarControl::button("cmd-new", "New", "newDocument"),
                BarControl::button("cmd-save", "Save", "saveDocument"),
                BarControl::separator(),
                BarControl::button(
                    "cmd-export-pdf",
                    "Export PDF (annotations merged)",
                    "exportPdf",
                ),
                BarControl::button("cmd-export-png", "Export PNG", "exportPng"),
            ],
        },
        BarTab {
            id: "annotate",
            label: "Annotate",
            controls: vec![
                BarControl::checkbox("cmd-toggle-highlight", "Highlight", "toggleHighlight"),
                BarControl::checkbox("cmd-toggle-strikeout", "Strikeout", "toggleStrikeout"),
                BarControl::checkbox("cmd-toggle-underline", "Underline", "toggleUnderline"),
                BarControl::checkbox("cmd-toggle-textnote", "Text note", "toggleTextNote"),
                BarControl::checkbox("cmd-toggle-stamp", "Stamp", "toggleStamp"),
                BarControl::checkbox("cmd-toggle-freetext", "Free text", "toggleFreeText"),
                BarControl::separator(),
                BarControl::button(
                    "cmd-delete-annotation",
                    "Delete selected annotation",
                    "deleteAnnotation",
                ),
                BarControl::button(
                    "cmd-clear-annotations",
                    "Clear all annotations",
                    "clearAnnotations",
                ),
            ],
        },
        BarTab {
            id: "view",
            label: "View",
            controls: vec![
                BarControl::select("cmd-zoom", "Zoom", "zoom", ZOOM_OPTIONS),
                BarControl::button("cmd-zoom-in", "Zoom in", "zoomIn"),
                BarControl::button("cmd-zoom-out", "Zoom out", "zoomOut"),
                BarControl::separator(),
                BarControl::button("cmd-prev-page", "Previous page", "prevPage"),
                BarControl::button("cmd-next-page", "Next page", "nextPage"),
                BarControl::separator(),
                BarControl::checkbox(
                    "cmd-toggle-thumbnails",
                    "Toggle Thumbnails",
                    "toggleThumbnails",
                ),
            ],
        },
        BarTab {
            id: "edit",
            label: "Edit",
            controls: vec![
                BarControl::button("cmd-undo", "Undo", "undo"),
                BarControl::button("cmd-redo", "Redo", "redo"),
            ],
        },
    ]
}

// ── the annotation-conversion round-trip (host-tested JSON half) ─────────────────────────────

/// Merge the editor's annotations into a `wo-pdf-document` JSON (the docserver's
/// `pdf → wo-pdf-document` conversion output). This is the Rust port of the React app's
/// `lib/annotation-conversion.ts`: replace each page's annotation list by the model's,
/// mapped to the wire fields (subtype/rect/contents/author/color/opacity/name + quadPoints
/// for the markup subtypes + border for FreeText). Returns the merged annotation count.
pub fn merge_annotations_json(target: &mut serde_json::Value, doc: &PdfDocument) -> Result<usize, String> {
    let pages = target
        .get_mut("pages")
        .and_then(|v| v.as_array_mut())
        .ok_or("the wo-pdf-document JSON has no pages array")?;
    let mut merged = 0usize;
    for page in pages.iter_mut() {
        let number = page
            .get("number")
            .and_then(|v| v.as_u64())
            .ok_or("a wo-pdf-document page carries no number")?;
        let annots = doc
            .pages
            .iter()
            .find(|p| u64::from(p.number) == number)
            .map(|p| annotations_to_json(&p.annotations))
            .unwrap_or_default();
        merged += annots.len();
        if let Some(obj) = page.as_object_mut() {
            obj.insert("annotations".to_string(), serde_json::Value::Array(annots));
        }
    }
    Ok(merged)
}

fn annotations_to_json(annots: &[PdfAnnotation]) -> Vec<serde_json::Value> {
    annots
        .iter()
        .map(|a| {
            let mut o = serde_json::Map::new();
            o.insert("subtype".into(), serde_json::json!(a.subtype));
            o.insert("rect".into(), serde_json::json!(a.rect));
            if let Some(c) = &a.contents {
                o.insert("contents".into(), serde_json::json!(c));
            }
            if let Some(t) = &a.author {
                o.insert("author".into(), serde_json::json!(t));
            }
            if let Some(c) = a.color {
                o.insert("color".into(), serde_json::json!(c));
            }
            if let Some(v) = a.opacity {
                o.insert("opacity".into(), serde_json::json!(v));
            }
            if let Some(n) = &a.name {
                o.insert("name".into(), serde_json::json!(n));
            }
            if let Some(q) = &a.quad_points {
                o.insert("quadPoints".into(), serde_json::json!(q));
            }
            if let Some(b) = &a.border {
                o.insert("border".into(), serde_json::json!(b));
            }
            serde_json::Value::Object(o)
        })
        .collect()
}

// ── tests ───────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixture/sample.pdf");

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    fn ok(cmd: &str, ctx: &AppCtx) -> String {
        let bus = build_bus().expect("bus builds");
        match bus.exec(&Command::new(cmd), ctx) {
            Some(Ok(detail)) => detail,
            Some(Err(reason)) => panic!("{cmd} refused: {reason}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    fn ok_arg(cmd: &str, key: &str, value: &str, ctx: &AppCtx) -> String {
        let bus = build_bus().expect("bus builds");
        let c = Command::new(cmd).arg(key, value);
        match bus.exec(&c, ctx) {
            Some(Ok(detail)) => detail,
            Some(Err(reason)) => panic!("{cmd} refused: {reason}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    fn refused(cmd: &str, ctx: &AppCtx) -> String {
        let bus = build_bus().expect("bus builds");
        match bus.exec(&Command::new(cmd), ctx) {
            Some(Err(reason)) => reason,
            Some(Ok(_)) => panic!("{cmd} must refuse, not fake success"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    fn annots(ctx: &AppCtx) -> usize {
        ctx.annot_count()
    }

    // ── wiring ──────────────────────────────────────────────────────────────────────────

    #[test]
    fn bus_and_bar_agree_exactly_no_void_no_dead_ownership() {
        let bus = build_bus().expect("bus builds");
        let dispatched = wo_editor_shell::app_frame::bar_commands(&bar_tabs());
        let audit = bus.audit(&dispatched);
        assert!(
            audit.is_clean(),
            "void={:?} dead={:?}",
            audit.unowned_dispatched,
            audit.owned_undispatched
        );
        assert_eq!(dispatched.len(), 20, "the bar ships 20 commands");
    }

    #[test]
    fn dispatch_unknown_command_reports_not_owned() {
        let bus = build_bus().expect("bus builds");
        let ctx = ctx();
        assert!(
            bus.exec(&Command::new("makeCoffee"), &ctx).is_none(),
            "unowned commands must fall through, not fake"
        );
    }

    #[test]
    fn file_verbs_are_owned_but_answer_honestly_through_the_sync_bus() {
        let bus = build_bus().expect("bus builds");
        let ctx = ctx();
        for &name in FILE_OWNED {
            let res = bus
                .exec(&Command::new(name), &ctx)
                .unwrap_or_else(|| panic!("{name} must be owned"));
            assert!(res.is_err(), "{name} must not fake success on the host");
        }
    }

    // ── the fixture + blank document ────────────────────────────────────────────────────

    #[test]
    fn the_committed_fixture_is_a_real_two_page_pdf_with_text_and_an_annotation() {
        assert!(wo_pdf::is_pdf_file(FIXTURE), "the fixture is a real PDF");
        let doc = PdfParser::new()
            .parse(FIXTURE)
            .expect("the fixture parses with the real engine");
        assert_eq!(doc.pages.len(), 2, "two pages");
        assert_eq!(doc.pages[0].number, 1);
        let t1 = doc.pages[0].text.as_deref().unwrap_or_default();
        assert!(t1.contains("World-Office PDF fixture"), "page 1 text: {t1:?}");
        let t2 = doc.pages[1].text.as_deref().unwrap_or_default();
        assert!(t2.contains("page 2 of 2"), "page 2 text: {t2:?}");
        assert_eq!(
            doc.pages.iter().map(|p| p.annotations.len()).sum::<usize>(),
            1,
            "the fixture carries one /Annots entry"
        );
        assert_eq!(doc.pages[0].annotations[0].subtype, "Text");
        assert!(
            doc.pages[0].annotations[0].contents.as_deref().unwrap_or_default().contains("parsed from the fixture"),
            "the annotation's contents parse"
        );
    }

    #[test]
    fn fixture_sizes_are_us_letter_points() {
        let doc = PdfParser::new().parse(FIXTURE).expect("parses");
        let (w, h) = page_pt(&doc.pages[0]);
        assert_eq!((w, h), (612.0, 792.0));
    }

    #[test]
    fn the_blank_document_is_a_real_engine_round_trip() {
        let bytes = blank_pdf();
        assert!(wo_pdf::is_pdf_file(&bytes), "blank is a real PDF");
        let doc = PdfParser::new()
            .parse(&bytes)
            .expect("the blank parses back");
        assert_eq!(doc.pages.len(), 1);
        assert!(doc.pages[0].annotations.is_empty());
    }

    #[test]
    fn open_bytes_reports_pages_and_refuses_non_pdfs_honestly() {
        let ctx = ctx();
        let detail = ctx.open_bytes(FIXTURE).expect("fixture opens");
        assert!(detail.contains("2 page(s)"), "{detail}");
        assert!(detail.contains("1 annotation(s)"), "{detail}");
        let err = ctx.open_bytes(b"not a pdf at all").unwrap_err();
        assert!(err.contains("not a PDF"), "{err}");
    }

    // ── tools + placement ───────────────────────────────────────────────────────────────

    #[test]
    fn tool_toggles_flip_and_are_reported_honestly() {
        let ctx = ctx();
        let d = ok("toggleHighlight", &ctx);
        assert!(d.contains("highlight tool active"), "{d}");
        assert_eq!(ctx.tool.get_untracked(), Some(Tool::Highlight));
        let d = ok("toggleHighlight", &ctx);
        assert!(d.contains("tool off"), "{d}");
        assert_eq!(ctx.tool.get_untracked(), None);
    }

    #[test]
    fn place_annotation_lands_a_real_engine_shape() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let d = place_annotation(&ctx, 0, 100.0, 700.0, Tool::Highlight).expect("places");
        assert!(d.contains("112.5×30 pt"), "{d}");
        assert!(d.contains("page 1"), "{d}");
        assert!(d.contains("2 annotation(s) total"), "{d}");
        let a = ctx
            .doc
            .with_untracked(|d| d.pages[0].annotations[1].clone());
        assert_eq!(a.subtype, "Highlight");
        assert_eq!(a.rect, [100.0, 670.0, 212.5, 700.0], "click is the top-left corner, y up");
        assert_eq!(a.color, Some(Tool::Highlight.color()));
        assert!(a.quad_points.is_some(), "markup subtypes carry quadPoints");
        assert!(a.name.as_deref().is_some_and(|n| n.starts_with("wo-annot-")));
        // The new annotation is selected — delete works right after placing.
        assert_eq!(ctx.selected.get_untracked(), Some((0, 1)));
    }

    #[test]
    fn local_serialize_round_trips_annotation_free_documents_but_not_annotated_ones() {
        // The app uses the LOCAL serializer ONLY for the blank document (File > New's
        // fallback) — annotation-free, so the engine's round trip is exact there.
        let blank = blank_pdf();
        let back = PdfParser::new()
            .parse(&blank)
            .expect("the engine reparses its own blank output");
        assert_eq!(back.pages.len(), 1);
        assert_eq!(back.pages[0].annotations.len(), 0);

        // Annotated documents do NOT survive a local serialize → parse round trip today:
        // wo-pdf's serializer reserves annotation object numbers starting at 1, colliding
        // with the catalog (next_obj is never advanced past the page objects). This is the
        // ENGINE's gap (core/crates/wo-pdf — out of this app's scope), and it is exactly
        // why save/export ride the docserver conversion round-trip
        // (pdf → wo-pdf-document → merge → pdf, the React app's annotation-conversion.ts
        // flow) instead of the local serializer. Pinned loudly: when the engine is fixed,
        // flip this assertion to the round trip.
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        place_annotation(&ctx, 1, 72.0, 400.0, Tool::FreeText).expect("places");
        let doc = ctx.doc.get_untracked();
        let bytes = PdfSerializer::new()
            .serialize(&doc)
            .expect("the engine serializes (a PDF header at least)");
        assert!(wo_pdf::is_pdf_file(&bytes));
        let reparsed = PdfParser::new().parse(&bytes).expect("parses");
        let annotated_round_trip = reparsed
            .pages
            .iter()
            .flat_map(|p| p.annotations.iter().map(|a| a.subtype.clone()))
            .collect::<Vec<_>>();
        assert!(
            !(annotated_round_trip.contains(&"Text".to_string())
                && annotated_round_trip.contains(&"FreeText".to_string())),
            "the engine's annotated round trip does not survive yet (got {annotated_round_trip:?}); \
             if wo-pdf's serializer numbering is fixed, flip this test to assert both subtypes"
        );
    }

    #[test]
    fn select_and_delete_walk_the_annotation_hit_test() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(refused("deleteAnnotation", &ctx).contains("select an annotation first"));
        // The fixture's Text annotation at rect [440,640,560,700] pt; canvas px at 100%:
        // scale = 4/3 px/pt. Click its center.
        let scale = px_per_pt(100) as f32;
        let x = 500.0 * scale;
        let y = (792.0 - 670.0) * scale;
        let hit = ctx.hit_test(0, x, y).expect("the fixture annotation is hit");
        ctx.selected.set(Some((0, hit.0)));
        let d = ok("deleteAnnotation", &ctx);
        assert!(d.contains("deleted"), "{d}");
        assert_eq!(annots(&ctx), 0);
    }

    #[test]
    fn clear_annotations_refuses_when_empty_and_clears_when_not() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        ok("clearAnnotations", &ctx);
        assert_eq!(annots(&ctx), 0);
        let err = refused("clearAnnotations", &ctx);
        assert!(err.contains("no annotations"), "{err}");
    }

    // ── undo / redo ─────────────────────────────────────────────────────────────────────

    #[test]
    fn undo_redo_walk_the_real_annotation_states() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(refused("undo", &ctx).contains("nothing to undo"));
        place_annotation(&ctx, 0, 50.0, 50.0, Tool::Highlight).expect("places");
        place_annotation(&ctx, 1, 60.0, 60.0, Tool::Stamp).expect("places");
        assert_eq!(annots(&ctx), 3);
        let d = ok("undo", &ctx);
        assert!(d.contains("2 annotation(s) now"), "{d}");
        assert_eq!(annots(&ctx), 2);
        ok("undo", &ctx);
        assert_eq!(annots(&ctx), 1);
        assert!(refused("undo", &ctx).contains("nothing to undo"));
        // Two undo steps are walkable back (the redo stack holds both pre-states).
        let d = ok("redo", &ctx);
        assert!(d.contains("2 annotation(s) now"), "{d}");
        let d = ok("redo", &ctx);
        assert!(d.contains("3 annotation(s) now"), "{d}");
        assert!(refused("redo", &ctx).contains("nothing to redo"));
    }

    #[test]
    fn a_refused_mutation_leaves_undo_empty() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        ctx.selected.set(None);
        assert!(bus_run("deleteAnnotation", &ctx).is_err());
        assert!(refused("undo", &ctx).contains("nothing to undo"), "a refusal must not push a snapshot");
    }

    fn bus_run(cmd: &str, ctx: &AppCtx) -> Result<String, String> {
        let bus = build_bus().expect("bus builds");
        bus.exec(&Command::new(cmd), ctx)
            .unwrap_or_else(|| panic!("{cmd} not owned"))
    }

    // ── view ────────────────────────────────────────────────────────────────────────────

    #[test]
    fn zoom_changes_page_px_sizes_and_repaints() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let before = ctx.pages.sizes.get_untracked();
        assert_eq!(before[0], (816, 1056), "612×792 pt at 4/3 px/pt");
        let d = ok_arg("zoom", "value", "150", &ctx);
        assert!(d.contains("zoom 150%"), "{d}");
        let after = ctx.pages.sizes.get_untracked();
        assert_eq!(after[0], (1224, 1584), "612×792 pt at 150% — 6 px/pt");
        ok_arg("zoom", "value", "200", &ctx);
        assert!(refused("zoomIn", &ctx).contains("maximum"), "200 is the top option");
    }

    #[test]
    fn zoom_select_honest_edges() {
        let ctx = ctx();
        ok_arg("zoom", "value", "200", &ctx);
        assert!(refused("zoomIn", &ctx).contains("maximum"), "200 is the top option");
        ok_arg("zoom", "value", "50", &ctx);
        assert!(refused("zoomOut", &ctx).contains("minimum"), "50 is the bottom option");
        assert!(refused("zoom", &ctx).contains("no value"));
        // A non-numeric value is refused, not coerced.
        let bus = build_bus().expect("bus builds");
        let bad = bus.exec(&Command::new("zoom").arg("value", "abc"), &ctx);
        match bad {
            Some(Err(e)) => assert!(e.contains("not a percent"), "{e}"),
            other => panic!("zoom abc must refuse, got {other:?}"),
        }
    }

    #[test]
    fn page_stepping_reports_the_current_page_honestly() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(refused("prevPage", &ctx).contains("already the first"));
        let d = ok("nextPage", &ctx);
        assert!(d.contains("page 2 of 2 is current"), "{d}");
        assert_eq!(ctx.current_page.get_untracked(), 1);
        assert!(refused("nextPage", &ctx).contains("already the last"));
        ok("prevPage", &ctx);
        assert_eq!(ctx.current_page.get_untracked(), 0);
    }

    #[test]
    fn thumbnails_toggle() {
        let ctx = ctx();
        assert!(!ctx.thumbs.get_untracked());
        assert!(ok("toggleThumbnails", &ctx).contains("thumbnails on"));
        assert!(ctx.thumbs.get_untracked());
        assert!(ok("toggleThumbnails", &ctx).contains("thumbnails off"));
    }

    // ── search / replace ────────────────────────────────────────────────────────────────

    #[test]
    fn search_finds_the_fixture_text_and_reports_pages_and_counts() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let d = search(&ctx, "searchable").expect("found");
        assert!(d.contains("page 1 (1 match)"), "{d}");
        assert!(d.contains("page 2 (1 match)"), "{d}");
        assert!(d.contains("2 matches in total"), "{d}");
        assert_eq!(ctx.query.get_untracked(), "searchable");
    }

    #[test]
    fn search_refuses_empty_and_reports_missing_honestly() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(search(&ctx, "   ").unwrap_err().contains("type something"));
        let e = search(&ctx, "nonexistent-needle").unwrap_err();
        assert!(e.contains("not found"), "{e}");
    }

    #[test]
    fn search_hit_markers_replace_the_text_layer_on_match() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        ctx.install_text_items(
            0,
            vec![
                TextItem { text: "page 1 of 2 - this text is searchable".into(), x: 72.0, y: 60.0, w: 200.0, h: 12.0 },
                TextItem { text: "unrelated line".into(), x: 72.0, y: 90.0, w: 100.0, h: 12.0 },
            ],
        );
        let hits = |ctx: &AppCtx| {
            ctx.pages
                .overlay
                .get_untracked()
                .markers
                .iter()
                .filter(|m| m.class == "search-hit")
                .count()
        };
        assert_eq!(hits(&ctx), 0, "no query: no hit markers");
        search(&ctx, "searchable").expect("found");
        assert_eq!(hits(&ctx), 1, "exactly the matching item is highlighted");
        // The matching text item itself is in the overlay (transparent .txt spans).
        let hit_label = ctx
            .pages
            .overlay
            .get_untracked()
            .markers
            .iter()
            .find(|m| m.class == "search-hit")
            .map(|m| m.label.clone().unwrap_or_default())
            .unwrap_or_default();
        assert!(hit_label.contains("searchable"), "hit carries its item text: {hit_label}");
        // The non-matching items stay plain text-layer spans.
        let texts: Vec<String> = ctx
            .pages
            .overlay
            .get_untracked()
            .markers
            .iter()
            .filter(|m| m.class == "txt")
            .map(|m| m.label.clone().unwrap_or_default())
            .collect();
        assert!(texts.iter().all(|t| !t.contains("searchable")), "no .txt carries the hit: {texts:?}");
    }

    #[test]
    fn replace_edits_the_selected_annotations_note_text() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(replace_selected(&ctx, "hello").unwrap_err().contains("select an annotation first"));
        ctx.selected.set(Some((0, 0)));
        let d = replace_selected(&ctx, "replaced note").expect("replaces");
        assert!(d.contains("now reads \"replaced note\""), "{d}");
        let contents = ctx
            .doc
            .with_untracked(|d| d.pages[0].annotations[0].contents.clone());
        assert_eq!(contents.as_deref(), Some("replaced note"));
        ok("undo", &ctx);
        let contents = ctx
            .doc
            .with_untracked(|d| d.pages[0].annotations[0].contents.clone());
        assert_eq!(
            contents.as_deref(),
            Some("This annotation was parsed from the fixture by wo-pdf"),
            "undo restores the original note text"
        );
    }

    // ── geometry ────────────────────────────────────────────────────────────────────────

    #[test]
    fn canvas_to_pdf_flips_y_and_scales_by_zoom() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let (x, y) = ctx.canvas_to_pdf(0, 816.0, 1056.0).expect("page 0 exists");
        assert!((x - 612.0).abs() < 0.01 && (y - 0.0).abs() < 0.01, "canvas bottom-right is pdf (w, 0): ({x}, {y})");
        let (x, y) = ctx.canvas_to_pdf(0, 0.0, 0.0).expect("exists");
        assert!((x - 0.0).abs() < 0.01 && (y - 792.0).abs() < 0.01, "canvas top-left is pdf (0, h): ({x}, {y})");
        ok_arg("zoom", "value", "50", &ctx);
        let (x, _) = ctx.canvas_to_pdf(0, 204.0, 0.0).expect("exists");
        assert!((x - 306.0).abs() < 0.01, "at 50% the scale halves (2/3 px per pt): {x}");
    }

    #[test]
    fn annot_px_rect_maps_pdf_rects_to_canvas_px() {
        let a = PdfAnnotation {
            subtype: "Highlight".into(),
            rect: [100.0, 670.0, 212.5, 700.0],
            contents: None,
            author: None,
            modified: None,
            quad_points: None,
            color: None,
            opacity: None,
            open: None,
            name: None,
            border: None,
        };
        let r = annot_px_rect(&a, 792.0, 4.0 / 3.0);
        assert!((r.x - 133.333).abs() < 0.01, "llx × scale: {}", r.x);
        assert!((r.y - 122.667).abs() < 0.01, "(page_h − ury) × scale: {}", r.y);
        assert!((r.w - 150.0).abs() < 0.01, "(urx − llx) × scale — 112.5 pt = 150 px at 96 dpi: {}", r.w);
        assert!((r.h - 40.0).abs() < 0.01);
    }

    // ── the annotation-conversion round-trip ────────────────────────────────────────────

    #[test]
    fn merge_annotations_json_ports_the_react_conversion_shape() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        place_annotation(&ctx, 1, 72.0, 700.0, Tool::Highlight).expect("places");
        let doc = ctx.doc.get_untracked();
        let mut target: serde_json::Value = serde_json::json!({
            "pages": [
                { "number": 1, "annotations": [] },
                { "number": 2, "annotations": [] },
            ]
        });
        let merged = merge_annotations_json(&mut target, &doc).expect("merges");
        assert_eq!(merged, 2, "the fixture's Text annot + the placed Highlight");
        // The placed annotation carries the editor's identity; the fixture's parsed one
        // carries the fields the engine extracted (/Subtype /Rect /Contents).
        let p2 = &target["pages"][1]["annotations"];
        assert_eq!(p2[0]["subtype"], "Highlight");
        assert!(p2[0]["name"].as_str().is_some_and(|n| n.starts_with("wo-annot-")));
        assert!(p2[0]["quadPoints"].is_array(), "markup carries quadPoints");
        assert!(
            (p2[0]["opacity"].as_f64().unwrap() - 0.8).abs() < 1e-3,
            "the React conversion's opacity"
        );
        let p1 = &target["pages"][0]["annotations"];
        assert_eq!(p1[0]["subtype"], "Text");
        assert!(p1[0]["contents"]
            .as_str()
            .is_some_and(|c| c.contains("parsed from the fixture")));
    }

    #[test]
    fn merge_annotations_json_refuses_a_non_wo_pdf_document() {
        let ctx = ctx();
        let doc = ctx.doc.get_untracked();
        let mut target = serde_json::json!({ "nope": true });
        let e = merge_annotations_json(&mut target, &doc).unwrap_err();
        assert!(e.contains("no pages array"), "{e}");
    }
}

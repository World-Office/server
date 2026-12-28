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

/// The annotation tools the React AnnotationEditor offers (h/s/u/t/m/g shortcuts), plus the
/// spec's shape comment (pdf-ribbon.ts `annotationShapeComment`) — the annotation layer is
/// the model, and a Square /Annots entry is a real engine shape the parser/serializer
/// round-trip carries, so the shape-comment control dispatches a REAL placement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Highlight,
    StrikeOut,
    Underline,
    TextNote,
    Stamp,
    FreeText,
    ShapeComment,
}

impl Tool {
    /// `annotation*`/`toggle*` bar command → tool (the spec's comment-tab commands).
    pub fn from_command(name: &str) -> Option<Self> {
        match name {
            "annotationHighlight" => Some(Self::Highlight),
            "annotationStrikeout" => Some(Self::StrikeOut),
            "annotationUnderline" => Some(Self::Underline),
            "annotationTextComment" => Some(Self::TextNote),
            "annotationStamp" => Some(Self::Stamp),
            "annotationShapeComment" => Some(Self::ShapeComment),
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
            Self::ShapeComment => "Square",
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
            Self::ShapeComment => [0.66, 0.33, 0.97], // #A854F7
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
            Self::ShapeComment => "shape",
        }
    }
}

/// One undo step: the per-page annotation matrix BEFORE a mutation. The raw bytes never
/// change, so restoring a matrix is exact.
pub type AnnotSnapshot = Vec<Vec<PdfAnnotation>>;

/// The spec's zoom fits (pdf-ribbon.ts `toggleFitToPage` / `toggleFitToWidth`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    Page,
    Width,
}

impl Fit {
    /// The command that toggles this fit.
    pub fn command(self) -> &'static str {
        match self {
            Self::Page => "toggleFitToPage",
            Self::Width => "toggleFitToWidth",
        }
    }

    /// The human name for status lines.
    pub fn label(self) -> &'static str {
        match self {
            Self::Page => "fit to page",
            Self::Width => "fit to width",
        }
    }
}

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
    /// The spec's edit-mode switch (pdf-ribbon.ts `ctx.isEditMode`): OFF, only the
    /// annotation/view planes show; ON, the Insert/Redact/Forms tabs join the bar.
    pub edit_mode: RwSignal<bool>,
    /// Chrome visibility (the spec's View > Show/Hide checkboxes): toolbar, status bar.
    pub toolbar: RwSignal<bool>,
    pub statusbar: RwSignal<bool>,
    /// The interface theme: false = the default light, true = dark (data-theme on <html>).
    pub dark: RwSignal<bool>,
    /// The viewport the zoom fits compute against (px): lib.rs seeds it from the window at
    /// boot; the host tests use the default. (width, height) of the browser viewport.
    pub viewport: RwSignal<(u32, u32)>,
    /// The active zoom fit (the spec's toggleable fit-page / fit-width), if any.
    pub fit: RwSignal<Option<Fit>>,
    /// The annotation clipboard: cut/copy hold the selected annotation here, paste re-places
    /// it on the current page (the annotation layer is this editor's editable content).
    pub clipboard: Mutex<Option<PdfAnnotation>>,
    /// The search lane's terms (the SearchBox binds these; `find`/`replace` bar commands
    /// read them so the spec's Editing group drives the same lane the boxes drive).
    pub find_term: RwSignal<String>,
    pub replace_term: RwSignal<String>,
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
            edit_mode: RwSignal::new(false),
            toolbar: RwSignal::new(true),
            statusbar: RwSignal::new(true),
            dark: RwSignal::new(false),
            viewport: RwSignal::new((1024, 768)),
            fit: RwSignal::new(None),
            clipboard: Mutex::new(None),
            find_term: RwSignal::new(String::new()),
            replace_term: RwSignal::new(String::new()),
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
        "Square" => "Square",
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

/// The file verbs are the DECLARED DIVERGENCE survivors (the spec defers file operations to
/// the WOPI-gated cloud tab, which this standalone port does not run): a standalone editor
/// still needs new/save/export. The gate names each of them in its divergence list.
pub const FILE_OWNED: &[&str] = &["newDocument", "saveDocument", "exportPdf", "exportPng"];

fn file_exec(cmd: &Command, _ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "newDocument" | "saveDocument" | "exportPdf" | "exportPng" => Some(Err(
            "the file verbs are async docserver round-trips — this sync fallback exists only so the bus's ownership covers the bar (lib.rs dispatches them before the bus)".to_string(),
        )),
        _ => None,
    }
}

// ── module: annotate (the spec's Comment tab) ───────────────────────────────────────────────

/// The Comment tab's annotation tools at their SPEC command names (pdf-ribbon.ts
/// annotation*), plus the app's FreeText tool and the selection verbs — the latter two are
/// the declared-divergence survivors (no spec row: the census counts them extraLive).
pub const ANNOTATE_OWNED: &[&str] = &[
    "annotationHighlight",
    "annotationStrikeout",
    "annotationUnderline",
    "annotationTextComment",
    "annotationStamp",
    "annotationShapeComment",
    "toggleFreeText",
    "deleteAnnotation",
    "clearAnnotations",
];

fn annotate_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "annotationHighlight" | "annotationStrikeout" | "annotationUnderline"
        | "annotationTextComment" | "annotationStamp" | "annotationShapeComment"
        | "toggleFreeText" => {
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
            contents: if tool == Tool::TextNote
                || tool == Tool::FreeText
                || tool == Tool::ShapeComment
            {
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

// ── module: home (the spec's Home tab) ──────────────────────────────────────────────────────

/// The Home tab at its SPEC command names: navigation (goTo*), zoom (setZoom + the two
/// fits), the edit-mode switch, the tools, the annotation clipboard and the editing lane
/// (find/replace ride the search box; selectAll is honestly refused — see below).
pub const HOME_OWNED: &[&str] = &[
    "goToFirstPage",
    "goToPrevPage",
    "goToNextPage",
    "goToLastPage",
    "setZoom",
    "toggleFitToPage",
    "toggleFitToWidth",
    "toggleEditMode",
    "toggleSelect",
    "toggleHand",
    "cut",
    "copy",
    "paste",
    "find",
    "replace",
    "selectAll",
];

fn home_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "goToFirstPage" => Some(go_to_page(ctx, 0)),
        "goToLastPage" => {
            let last = ctx.doc.with_untracked(|d| d.pages.len()).checked_sub(1);
            Some(match last {
                Some(i) => go_to_page(ctx, i),
                None => Err("goToLastPage — the document has no pages".to_string()),
            })
        }
        "goToPrevPage" | "goToNextPage" => {
            Some(step_page(ctx, cmd.name.as_str() == "goToNextPage"))
        }
        "setZoom" => Some(zoom_to(ctx, cmd.get("value"))),
        "toggleFitToPage" | "toggleFitToWidth" => Some(toggle_fit(ctx, cmd.name.as_str())),
        "toggleEditMode" => {
            let on = !ctx.edit_mode.get_untracked();
            ctx.edit_mode.set(on);
            Some(Ok(if on {
                "edit mode on — the Insert, Redact and Forms tabs are live".to_string()
            } else {
                "edit mode off — the Insert/Redact/Forms tabs hide (annotations still work)".to_string()
            }))
        }
        // The select tool is this editor's DEFAULT mode: clicks hit-test and select. It is
        // real (it deactivates any placement tool), never a stub.
        "toggleSelect" => {
            let was = ctx.tool.get_untracked();
            ctx.tool.set(None);
            Some(Ok(match was {
                Some(t) => format!(
                    "select tool active — clicks select annotations again (the {} tool is off)",
                    t.name()
                ),
                None => "select tool active — clicks select annotations".to_string(),
            }))
        }
        "toggleHand" => Some(Err(
            "toggleHand — no pan plane in this port (the canvas is click-driven; scroll the page rail or use the thumbnails to move around)".to_string(),
        )),
        "cut" => Some(clipboard_cut(ctx)),
        "copy" => Some(clipboard_copy(ctx)),
        "paste" => Some(clipboard_paste(ctx)),
        // The editing lane: the same search/replace functions the boxes drive. The dispatch
        // carries the box's term (lib.rs enriches the command with it).
        "find" => Some(search(ctx, cmd.get("term").unwrap_or(""))),
        "replace" => Some(replace_selected(ctx, cmd.get("value").unwrap_or(""))),
        "selectAll" => Some(Err(
            "selectAll — this editor keeps a single-annotation selection (click one on the page; delete/cut/replace act on it, clearAnnotations empties the document)".to_string(),
        )),
        _ => None,
    }
}

/// Absolute navigation (the spec's goTo* commands). `index` is 0-based.
fn go_to_page(ctx: &AppCtx, index: usize) -> Result<String, String> {
    let count = ctx.doc.with_untracked(|d| d.pages.len());
    if count == 0 {
        return Err("goToFirstPage — the document has no pages".to_string());
    }
    if index >= count {
        return Err(format!(
            "goToFirstPage — page {} does not exist ({count} page(s) in the document)",
            index + 1
        ));
    }
    ctx.current_page.set(index);
    Ok(format!("page {} of {count} is current", index + 1))
}

/// The zoom fit toggle: ON computes the zoom that fits the page (or its width) into the
/// viewport and applies it; OFF returns to 100%. Real state, honestly reported.
fn toggle_fit(ctx: &AppCtx, name: &str) -> Result<String, String> {
    let fit = match name {
        "toggleFitToPage" => Fit::Page,
        _ => Fit::Width,
    };
    if ctx.fit.get_untracked() == Some(fit) {
        ctx.fit.set(None);
        ctx.zoom.set(100);
        ctx.set_sizes();
        ctx.sync_overlay();
        return Ok(format!("{} off — zoom back to 100%", fit.label()));
    }
    let zoom = fit_zoom(ctx, fit)?;
    ctx.fit.set(Some(fit));
    ctx.zoom.set(zoom);
    ctx.set_sizes();
    ctx.sync_overlay();
    let (vw, vh) = ctx.viewport.get_untracked();
    Ok(format!(
        "{} on — zoom {zoom}% (the page fits the {vw}×{vh} px viewport)",
        fit.label()
    ))
}

/// The zoom percent that fits the current page into the viewport (clamped to the zoom
/// combo's 10–400 range). Host-testable: the viewport is app state, not the DOM's.
fn fit_zoom(ctx: &AppCtx, fit: Fit) -> Result<u32, String> {
    let index = ctx.current_page.get_untracked();
    let (ptw, pth) = ctx
        .doc
        .with_untracked(|d| d.pages.get(index).map(|p| page_pt(p)))
        .ok_or("fit — the document has no pages")?;
    let (vw, vh) = ctx.viewport.get_untracked();
    // The workspace padding (the .pages rail's 24px pad + shadow breathing room, twice).
    const PAD: u32 = 64;
    let avail_w = vw.saturating_sub(PAD).max(100) as f64;
    let avail_h = vh.saturating_sub(160).max(100) as f64; // bar + search box + status bar
    let scale = px_per_pt(100); // px per pt at 100%
    let zoom_w = (avail_w / (ptw * scale) * 100.0).round() as u32;
    let fit_zoom = match fit {
        Fit::Width => zoom_w,
        Fit::Page => zoom_w.min((avail_h / (pth * scale) * 100.0).round() as u32),
    };
    Ok(fit_zoom.clamp(10, 400))
}

/// Copy: the selected annotation goes to the clipboard (a real model read; nothing moves).
fn clipboard_copy(ctx: &AppCtx) -> Result<String, String> {
    let sel = ctx.selected.get_untracked();
    let (page, idx) = sel.ok_or("copy — select an annotation first (click it on the page)")?;
    let annot = ctx
        .doc
        .with_untracked(|d| {
            d.pages
                .get(page)
                .and_then(|p| p.annotations.get(idx))
                .cloned()
        })
        .ok_or("copy — the selected annotation is gone (the document changed)")?;
    let name = annot.name.clone().unwrap_or_else(|| annot.subtype.clone());
    *ctx.clipboard.lock().expect("clipboard lock") = Some(annot);
    Ok(format!(
        "copied \"{name}\" from page {} — paste re-places it on the current page",
        page + 1
    ))
}

/// Cut: copy + a REAL delete through the one mutation path (undoable like any mutation).
fn clipboard_cut(ctx: &AppCtx) -> Result<String, String> {
    let detail = clipboard_copy(ctx).map_err(|e| e.replace("copy —", "cut —"))?;
    let deleted = delete_annotation(ctx).map_err(|e| e.replace("deleteAnnotation —", "cut —"))?;
    Ok(format!("{detail}; {deleted}"))
}

/// Paste: the clipboard's annotation lands on the CURRENT page with a fresh name, through
/// the one mutation path (so undo reaches it).
fn clipboard_paste(ctx: &AppCtx) -> Result<String, String> {
    let stored = ctx
        .clipboard
        .lock()
        .expect("clipboard lock")
        .clone()
        .ok_or("paste — the clipboard is empty (copy or cut an annotation first)")?;
    let page = ctx.current_page.get_untracked();
    ctx.mutate(move |d| {
        if d.pages.get(page).is_none() {
            return Err("paste — the document has no such page".to_string());
        }
        // The name must be derived BEFORE the mutable page borrow (next_annot_name walks
        // the whole document immutably).
        let name = next_annot_name(d);
        let p = d.pages.get_mut(page).expect("page checked above");
        let (_, pth) = page_pt(p);
        let pth = pth as f32;
        let mut annot = stored.clone();
        // Same footprint, nudged 12 pt down-right so pastes stack visibly; y clamped into
        // the page.
        annot.rect = [
            annot.rect[0] + 12.0,
            (annot.rect[1] - 12.0).max(0.0).min(pth - 30.0),
            annot.rect[2] + 12.0,
            (annot.rect[3] - 12.0).max(30.0).min(pth),
        ];
        annot.name = Some(name.clone());
        p.annotations.push(annot);
        ctx.selected.set(Some((page, p.annotations.len() - 1)));
        Ok(format!(
            "pasted \"{name}\" onto page {} — {} annotation(s) total",
            page + 1,
            d.pages.iter().map(|p| p.annotations.len()).sum::<usize>()
        ))
    })
}

// ── module: planes (the spec's Insert / Redact / Forms planes — honest refusals) ────────────

/// The spec's Insert/Redact/Forms controls render (presence is the census's contract) but
/// THIS engine cannot honestly execute them: page content is immutable (the raw bytes
/// never change — annotations are the only editable layer), and there is no form-field
/// model and no redaction model. Every command answers an honest refusal that NAMES the
/// unwired plane — never silent, never a fake ok (the house rule: a silent stub that
/// greens a census is a defect).
pub const PLANES_OWNED: &[&str] = &[
    "insertTable",
    "insertImage",
    "insertShape",
    "insertText",
    "insertEquation",
    "insertChart",
    "insertSmartArt",
    "insertTextArt",
    "insertSymbol",
    "insertHyperlink",
    "addFormField",
    "markRedaction",
    "redactPages",
    "applyRedactions",
    "findRedact",
];

const INSERT_PLANE: &str = "no insert plane — page content is immutable in this editor (annotations are the only editable layer; the raw bytes never change)";
const FORM_PLANE: &str = "no form-field plane — the engine parses no AcroForm widgets and the annotation layer carries no field model";
const REDACT_PLANE: &str = "no redaction plane — marking and applying redaction burn content into the page stream, and page content is immutable here";

fn planes_exec(cmd: &Command, _ctx: &AppCtx) -> Option<Result<String, String>> {
    let name = cmd.name.as_str();
    let reason = match name {
        "insertTable" | "insertImage" | "insertShape" | "insertText" | "insertEquation"
        | "insertChart" | "insertSmartArt" | "insertTextArt" | "insertSymbol"
        | "insertHyperlink" => INSERT_PLANE,
        "addFormField" => FORM_PLANE,
        "markRedaction" | "redactPages" | "applyRedactions" | "findRedact" => REDACT_PLANE,
        _ => return None,
    };
    Some(Err(format!("{name} — {reason}")))
}

// ── module: view ────────────────────────────────────────────────────────────────────────────

/// The View tab: the spec's show/hide + theme + code-editor commands, plus the zoom-step /
/// thumbnails survivors (extraLive, named in the gate).
pub const VIEW_OWNED: &[&str] = &[
    "zoomIn",
    "zoomOut",
    "toggleThumbnails",
    "toggleTheme",
    "toggleCompactToolbar",
    "toggleStatusbar",
    "toggleLeftPanel",
    "toggleRightPanel",
    "toggleWordWrap",
    "toggleMinimap",
];

fn view_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "zoomIn" | "zoomOut" => Some(zoom_step(ctx, cmd.name.as_str() == "zoomIn")),
        "toggleThumbnails" => Some(toggle_thumbs(ctx, "thumbnails")),
        // The thumbnails rail doubles as the minimap — the React app maps toggleMinimap to
        // the same left panel (pdf-commands.ts: toggleMinimap → toggleLeftPanel).
        "toggleMinimap" => Some(toggle_thumbs(ctx, "minimap (the thumbnails rail — the React mapping)")),
        "toggleTheme" => {
            let dark = !ctx.dark.get_untracked();
            ctx.dark.set(dark);
            Some(Ok(if dark {
                "interface theme — dark (data-theme=dark on <html>)".to_string()
            } else {
                "interface theme — light".to_string()
            }))
        }
        "toggleCompactToolbar" => {
            let on = !ctx.toolbar.get_untracked();
            ctx.toolbar.set(on);
            Some(Ok(if on {
                "toolbar shown — the command bar is back".to_string()
            } else {
                "toolbar hidden — click View > Always show toolbar again to bring it back".to_string()
            }))
        }
        "toggleStatusbar" => {
            let on = !ctx.statusbar.get_untracked();
            ctx.statusbar.set(on);
            Some(Ok(if on {
                "status bar shown".to_string()
            } else {
                "status bar hidden — commands still report; the sentence is just not visible".to_string()
            }))
        }
        // The thumbnails rail IS the left panel (the React store's toggleLeftPanel maps it
        // to "thumbnails").
        "toggleLeftPanel" => Some(toggle_thumbs(ctx, "left panel (the thumbnails rail)")),
        "toggleRightPanel" => Some(Err(
            "toggleRightPanel — no right-panel plane in this port (the React app's annotation properties panel; edit the selection through the search lane and the tools)".to_string(),
        )),
        "toggleWordWrap" => Some(Err(
            "toggleWordWrap — no code-editor plane (the pdf port has no Monaco host; the text layer is read-only)".to_string(),
        )),
        _ => None,
    }
}

/// The thumbnails rail toggle, shared by the three commands that drive it (the direct
/// survivor, the minimap mapping, and the left panel).
fn toggle_thumbs(ctx: &AppCtx, what: &str) -> Result<String, String> {
    let on = !ctx.thumbs.get_untracked();
    ctx.thumbs.set(on);
    Ok(if on {
        format!("{what} shown — click one to make its page current")
    } else {
        format!("{what} hidden")
    })
}

fn zoom_to(ctx: &AppCtx, value: Option<&str>) -> Result<String, String> {
    let v = value.ok_or("setZoom — no value given (the zoom combo dispatches setZoom value=…)")?;
    let pct: u32 = v
        .trim()
        .trim_end_matches('%')
        .parse()
        .map_err(|_| format!("setZoom — \"{v}\" is not a percent"))?;
    if !(10..=400).contains(&pct) {
        return Err(format!("setZoom — {pct}% is out of range (10–400)"));
    }
    ctx.zoom.set(pct);
    ctx.fit.set(None);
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
            if forward { "goToNextPage" } else { "goToPrevPage" }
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
            if forward { "goToNextPage" } else { "goToPrevPage" },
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

/// The modules: file / annotate (the Comment tab) / home / view / edit. Ownership is
/// disjoint by construction (asserted by the audit test).
pub fn build_bus() -> Result<CommandBus<AppCtx>, String> {
    CommandBus::from_modules(vec![
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("annotate", ANNOTATE_OWNED, annotate_exec),
        OpModule::new("home", HOME_OWNED, home_exec),
        OpModule::new("planes", PLANES_OWNED, planes_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
    ])
}

/// One row of the app's OWN ribbon spec — the transcription of the pinned
/// `packages/editor-common/src/ribbon/specs/pdf-ribbon.ts` (sha256
/// f698aaad7eec50e77c85cd8b764de2c822cd055a51bb4ce2bfcb51cc8a4e2ff3) the bar renders.
/// Six scored tabs (the WOPI-gated cloud tab stays out by the artifact's declared
/// divergence), 57 controls. The app is implemented TO this table — never the reverse.
pub struct BarSpecRow {
    pub tab: &'static str,
    pub group: &'static str,
    pub id: &'static str,
    pub command: &'static str,
}

/// The 57 spec controls at their spec tab/group/id/command (pdf-ribbon.ts, in spec order).
pub const BAR_SPEC: &[BarSpecRow] = &[
    // ── home (16) ──
    BarSpecRow { tab: "home", group: "navigation", id: "first-page", command: "goToFirstPage" },
    BarSpecRow { tab: "home", group: "navigation", id: "prev-page", command: "goToPrevPage" },
    BarSpecRow { tab: "home", group: "navigation", id: "next-page", command: "goToNextPage" },
    BarSpecRow { tab: "home", group: "navigation", id: "last-page", command: "goToLastPage" },
    BarSpecRow { tab: "home", group: "zoom", id: "zoom-level", command: "setZoom" },
    BarSpecRow { tab: "home", group: "zoom", id: "fit-page", command: "toggleFitToPage" },
    BarSpecRow { tab: "home", group: "zoom", id: "fit-width", command: "toggleFitToWidth" },
    BarSpecRow { tab: "home", group: "edit-mode", id: "toggle-edit-mode", command: "toggleEditMode" },
    BarSpecRow { tab: "home", group: "tools", id: "select-tool", command: "toggleSelect" },
    BarSpecRow { tab: "home", group: "tools", id: "hand-tool", command: "toggleHand" },
    BarSpecRow { tab: "home", group: "clipboard", id: "cut", command: "cut" },
    BarSpecRow { tab: "home", group: "clipboard", id: "copy", command: "copy" },
    BarSpecRow { tab: "home", group: "clipboard", id: "paste", command: "paste" },
    BarSpecRow { tab: "home", group: "editing", id: "find", command: "find" },
    BarSpecRow { tab: "home", group: "editing", id: "replace", command: "replace" },
    BarSpecRow { tab: "home", group: "editing", id: "select-all", command: "selectAll" },
    // ── comment (6) ──
    BarSpecRow { tab: "comment", group: "annotations", id: "text-comment", command: "annotationTextComment" },
    BarSpecRow { tab: "comment", group: "annotations", id: "stamp", command: "annotationStamp" },
    BarSpecRow { tab: "comment", group: "annotations", id: "shape-comment", command: "annotationShapeComment" },
    BarSpecRow { tab: "comment", group: "markup", id: "highlight", command: "annotationHighlight" },
    BarSpecRow { tab: "comment", group: "text-markup", id: "strikeout", command: "annotationStrikeout" },
    BarSpecRow { tab: "comment", group: "text-markup", id: "underline-annotation", command: "annotationUnderline" },
    // ── insert (10; the spec gates the tab on ctx.isEditMode) ──
    BarSpecRow { tab: "insert", group: "insert-objects", id: "insert-table", command: "insertTable" },
    BarSpecRow { tab: "insert", group: "insert-objects", id: "insert-image", command: "insertImage" },
    BarSpecRow { tab: "insert", group: "insert-objects", id: "insert-shape", command: "insertShape" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-text", command: "insertText" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-equation", command: "insertEquation" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-chart", command: "insertChart" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-smartart", command: "insertSmartArt" },
    BarSpecRow { tab: "insert", group: "insert-special", id: "insert-textart", command: "insertTextArt" },
    BarSpecRow { tab: "insert", group: "insert-special", id: "insert-symbol", command: "insertSymbol" },
    BarSpecRow { tab: "insert", group: "insert-special", id: "insert-hyperlink", command: "insertHyperlink" },
    // ── redact (4; edit-mode gated) ──
    BarSpecRow { tab: "redact", group: "redact-mark", id: "mark-redaction", command: "markRedaction" },
    BarSpecRow { tab: "redact", group: "redact-pages", id: "redact-pages-btn", command: "redactPages" },
    BarSpecRow { tab: "redact", group: "redact-apply", id: "apply-redactions", command: "applyRedactions" },
    BarSpecRow { tab: "redact", group: "redact-search", id: "find-redact", command: "findRedact" },
    // ── forms (11; edit-mode gated) — one dispatch, eleven spec controls ──
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-text", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-combobox", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-dropdown", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-checkbox", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-radio", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-picture", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-email", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-phone", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-datetime", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-zipcode", command: "addFormField" },
    BarSpecRow { tab: "forms", group: "form-fields", id: "form-credit", command: "addFormField" },
    // ── view (10) ──
    BarSpecRow { tab: "view", group: "view-zoom", id: "view-zoom-level", command: "setZoom" },
    BarSpecRow { tab: "view", group: "view-zoom", id: "view-fit-page", command: "toggleFitToPage" },
    BarSpecRow { tab: "view", group: "view-zoom", id: "view-fit-width", command: "toggleFitToWidth" },
    BarSpecRow { tab: "view", group: "view-theme", id: "interface-theme", command: "toggleTheme" },
    BarSpecRow { tab: "view", group: "view-show-hide", id: "show-toolbar", command: "toggleCompactToolbar" },
    BarSpecRow { tab: "view", group: "view-show-hide", id: "show-statusbar", command: "toggleStatusbar" },
    BarSpecRow { tab: "view", group: "view-show-hide", id: "show-left-panel", command: "toggleLeftPanel" },
    BarSpecRow { tab: "view", group: "view-show-hide", id: "show-right-panel", command: "toggleRightPanel" },
    BarSpecRow { tab: "view", group: "view-code", id: "toggle-word-wrap", command: "toggleWordWrap" },
    BarSpecRow { tab: "view", group: "view-code", id: "toggle-minimap", command: "toggleMinimap" },
];

/// The DOM id a spec control renders at (the probes' contract: `cmd-<spec-id>`; the census
/// pairs spec ids against the live bar by suffix).
pub fn bar_control_id(spec_id: &str) -> String {
    format!("cmd-{spec_id}")
}

/// The tabs the spec itself gates on `ctx.isEditMode` (pdf-ribbon.ts visible: on the
/// insert/redact/forms tabs) — hidden until [`AppCtx::edit_mode`] is on.
pub const EDIT_GATED_TABS: &[&str] = &["insert", "redact", "forms"];

/// The bar at the given edit-mode state: OFF shows the base tabs (the annotation and view
/// planes), ON adds the spec's Insert/Redact/Forms tabs.
pub fn bar_tabs_visible(edit_mode: bool) -> Vec<BarTab> {
    bar_tabs()
        .into_iter()
        .filter(|t| edit_mode || !EDIT_GATED_TABS.contains(&t.id))
        .collect()
}

/// The command bar spec — plain data, `&'static str` all the way down. The ids are the
/// probes' contract (`cmd-<spec-id>`); the commands are the bus's owners. The six scored
/// tabs render the app's OWN pinned ribbon spec ([`BAR_SPEC`], 57 controls at their spec
/// tab/group/id/command); the File/Edit tabs carry the declared-divergence survivors (live
/// commands with no spec row — the spec defers file operations to the WOPI-gated cloud tab
/// and has no undo/selection rows; named in the gate's divergence list, never deleted).
pub fn bar_tabs() -> Vec<BarTab> {
    vec![
        // ── survivor tab: the file verbs (declared divergence — see FILE_OWNED) ──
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
        // ── home: navigation / zoom / edit-mode / tools / clipboard / editing ──
        BarTab {
            id: "home",
            label: "Home",
            controls: vec![
                BarControl::button("cmd-first-page", "First", "goToFirstPage"),
                BarControl::button("cmd-prev-page", "Previous", "goToPrevPage"),
                BarControl::button("cmd-next-page", "Next", "goToNextPage"),
                BarControl::button("cmd-last-page", "Last", "goToLastPage"),
                BarControl::separator(),
                BarControl::select("cmd-zoom-level", "Zoom", "setZoom", ZOOM_OPTIONS),
                BarControl::checkbox("cmd-fit-page", "Fit to Page", "toggleFitToPage"),
                BarControl::checkbox("cmd-fit-width", "Fit to Width", "toggleFitToWidth"),
                BarControl::separator(),
                BarControl::checkbox("cmd-toggle-edit-mode", "Edit Mode", "toggleEditMode"),
                BarControl::separator(),
                BarControl::checkbox("cmd-select-tool", "Select", "toggleSelect"),
                BarControl::checkbox("cmd-hand-tool", "Hand", "toggleHand"),
                BarControl::separator(),
                BarControl::button("cmd-cut", "Cut", "cut"),
                BarControl::button("cmd-copy", "Copy", "copy"),
                BarControl::button("cmd-paste", "Paste", "paste"),
                BarControl::separator(),
                BarControl::button("cmd-find", "Find", "find"),
                BarControl::button("cmd-replace", "Replace", "replace"),
                BarControl::button("cmd-select-all", "Select All", "selectAll"),
            ],
        },
        // ── comment: the annotation tools at their SPEC tab (the census's 6 placement
        //    findings fixed: they used to live on the app's own Annotate tab) ──
        BarTab {
            id: "comment",
            label: "Comment",
            controls: vec![
                BarControl::checkbox("cmd-text-comment", "Text Comment", "annotationTextComment"),
                BarControl::checkbox("cmd-stamp", "Stamp", "annotationStamp"),
                BarControl::checkbox("cmd-shape-comment", "Shape Comment", "annotationShapeComment"),
                BarControl::separator(),
                BarControl::checkbox("cmd-highlight", "Highlight", "annotationHighlight"),
                BarControl::separator(),
                BarControl::checkbox("cmd-strikeout", "Strikeout", "annotationStrikeout"),
                BarControl::checkbox("cmd-underline-annotation", "Underline", "annotationUnderline"),
                BarControl::separator(),
                // Survivor: the boxed FreeText tool has no spec row (the spec's Text
                // Comment covers the note plane); kept, named in the gate.
                BarControl::checkbox("cmd-toggle-freetext", "Free text", "toggleFreeText"),
            ],
        },
        // ── insert (edit-mode gated): honest refusals — page content is immutable ──
        BarTab {
            id: "insert",
            label: "Insert",
            controls: vec![
                BarControl::button("cmd-insert-table", "Table", "insertTable"),
                BarControl::button("cmd-insert-image", "Image", "insertImage"),
                BarControl::button("cmd-insert-shape", "Shape", "insertShape"),
                BarControl::separator(),
                BarControl::button("cmd-insert-text", "Text", "insertText"),
                BarControl::button("cmd-insert-equation", "Equation", "insertEquation"),
                BarControl::separator(),
                BarControl::button("cmd-insert-chart", "Chart", "insertChart"),
                BarControl::button("cmd-insert-smartart", "SmartArt", "insertSmartArt"),
                BarControl::separator(),
                BarControl::button("cmd-insert-textart", "TextArt", "insertTextArt"),
                BarControl::button("cmd-insert-symbol", "Symbol", "insertSymbol"),
                BarControl::button("cmd-insert-hyperlink", "Hyperlink", "insertHyperlink"),
            ],
        },
        // ── redact (edit-mode gated): honest refusals — no redaction plane ──
        BarTab {
            id: "redact",
            label: "Redact",
            controls: vec![
                BarControl::button("cmd-mark-redaction", "Mark for Redaction", "markRedaction"),
                BarControl::separator(),
                BarControl::button("cmd-redact-pages-btn", "Redact Pages", "redactPages"),
                BarControl::separator(),
                BarControl::checkbox("cmd-apply-redactions", "Apply Redactions", "applyRedactions"),
                BarControl::separator(),
                BarControl::button("cmd-find-redact", "Find to Redact", "findRedact"),
            ],
        },
        // ── forms (edit-mode gated): one dispatch (addFormField), eleven spec controls ──
        BarTab {
            id: "forms",
            label: "Forms",
            controls: vec![
                BarControl::button("cmd-form-text", "Text Field", "addFormField"),
                BarControl::button("cmd-form-combobox", "Combo", "addFormField"),
                BarControl::button("cmd-form-dropdown", "Dropdown", "addFormField"),
                BarControl::button("cmd-form-checkbox", "Checkbox", "addFormField"),
                BarControl::button("cmd-form-radio", "Radio", "addFormField"),
                BarControl::button("cmd-form-picture", "Image", "addFormField"),
                BarControl::button("cmd-form-email", "Email", "addFormField"),
                BarControl::button("cmd-form-phone", "Phone", "addFormField"),
                BarControl::button("cmd-form-datetime", "DateTime", "addFormField"),
                BarControl::button("cmd-form-zipcode", "ZipCode", "addFormField"),
                BarControl::button("cmd-form-credit", "Credit Card", "addFormField"),
            ],
        },
        // ── view: the spec's zoom/theme/show-hide/code groups + the zoom-step/thumbnails
        //    survivors ──
        BarTab {
            id: "view",
            label: "View",
            controls: vec![
                BarControl::select("cmd-view-zoom-level", "Zoom", "setZoom", ZOOM_OPTIONS),
                BarControl::checkbox("cmd-view-fit-page", "Fit to Page", "toggleFitToPage"),
                BarControl::checkbox("cmd-view-fit-width", "Fit to Width", "toggleFitToWidth"),
                BarControl::separator(),
                BarControl::button("cmd-interface-theme", "Interface Theme", "toggleTheme"),
                BarControl::separator(),
                BarControl::checkbox("cmd-show-toolbar", "Always show toolbar", "toggleCompactToolbar"),
                BarControl::checkbox("cmd-show-statusbar", "Status Bar", "toggleStatusbar"),
                BarControl::checkbox("cmd-show-left-panel", "Left Panel", "toggleLeftPanel"),
                BarControl::checkbox("cmd-show-right-panel", "Right Panel", "toggleRightPanel"),
                BarControl::separator(),
                BarControl::button("cmd-toggle-word-wrap", "Toggle Word Wrap", "toggleWordWrap"),
                BarControl::button("cmd-toggle-minimap", "Toggle Minimap", "toggleMinimap"),
                BarControl::separator(),
                BarControl::button("cmd-zoom-in", "Zoom in", "zoomIn"),
                BarControl::button("cmd-zoom-out", "Zoom out", "zoomOut"),
                BarControl::checkbox(
                    "cmd-toggle-thumbnails",
                    "Toggle Thumbnails",
                    "toggleThumbnails",
                ),
            ],
        },
        // ── survivor tab: undo/redo + the selection verbs (no spec rows — named) ──
        BarTab {
            id: "edit",
            label: "Edit",
            controls: vec![
                BarControl::button("cmd-undo", "Undo", "undo"),
                BarControl::button("cmd-redo", "Redo", "redo"),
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
    ]
}

/// The OLD bar (kept as a compile-checked count of what the bar shipped before the spec
/// landing): 20 commands. The spec bar ships 56 unique commands.
pub const BAR_COMMANDS_BEFORE_SPEC: usize = 20;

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

    fn refused_arg(cmd: &str, key: &str, value: &str, ctx: &AppCtx) -> String {
        let bus = build_bus().expect("bus builds");
        let c = Command::new(cmd).arg(key, value);
        match bus.exec(&c, ctx) {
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
        assert_eq!(dispatched.len(), 56, "the bar ships 56 unique commands");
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
        let d = ok("annotationHighlight", &ctx);
        assert!(d.contains("highlight tool active"), "{d}");
        assert_eq!(ctx.tool.get_untracked(), Some(Tool::Highlight));
        let d = ok("annotationHighlight", &ctx);
        assert!(d.contains("tool off"), "{d}");
        assert_eq!(ctx.tool.get_untracked(), None);
    }

    #[test]
    fn the_shape_comment_tool_places_a_real_square_annotation() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let d = ok("annotationShapeComment", &ctx);
        assert!(d.contains("shape tool active"), "{d}");
        place_annotation(&ctx, 0, 80.0, 600.0, Tool::ShapeComment).expect("places");
        let a = ctx.doc.with_untracked(|d| d.pages[0].annotations[1].clone());
        assert_eq!(a.subtype, "Square", "the shape comment's /Subtype");
        assert_eq!(
            a.contents.as_deref(),
            Some(""),
            "the shape comment's note is editable through the replace lane"
        );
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
    fn local_serialize_round_trips_annotated_documents_gpdfsave() {
        // The app uses the LOCAL serializer ONLY for the blank document (File > New's
        // fallback) — annotation-free, so the engine's round trip is exact there.
        let blank = blank_pdf();
        let back = PdfParser::new()
            .parse(&blank)
            .expect("the engine reparses its own blank output");
        assert_eq!(back.pages.len(), 1);
        assert_eq!(back.pages[0].annotations.len(), 0);

        // Annotated documents DO survive the local serialize → parse round trip now:
        // wo-pdf's serializer numbers the annotation objects AFTER the page objects
        // (G-PDFSAVE — it used to reserve them from 1, colliding with the catalog and
        // the page tree, which is what made annotated saves re-open with 0 pages).
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        place_annotation(&ctx, 1, 72.0, 400.0, Tool::FreeText).expect("places");
        let doc = ctx.doc.get_untracked();
        let bytes = PdfSerializer::new()
            .serialize(&doc)
            .expect("the engine serializes (a PDF header at least)");
        assert!(wo_pdf::is_pdf_file(&bytes));
        let reparsed = PdfParser::new().parse(&bytes).expect("parses");
        assert_eq!(
            reparsed.pages.len(),
            doc.pages.len(),
            "the page count survives the annotated round trip"
        );
        let annotated_round_trip = reparsed
            .pages
            .iter()
            .flat_map(|p| p.annotations.iter().map(|a| a.subtype.clone()))
            .collect::<Vec<_>>();
        assert!(
            annotated_round_trip.contains(&"Text".to_string())
                && annotated_round_trip.contains(&"FreeText".to_string()),
            "the fixture's Text and the placed FreeText survive (got {annotated_round_trip:?})"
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
        let d = ok_arg("setZoom", "value", "150", &ctx);
        assert!(d.contains("zoom 150%"), "{d}");
        let after = ctx.pages.sizes.get_untracked();
        assert_eq!(after[0], (1224, 1584), "612×792 pt at 150% — 6 px/pt");
        ok_arg("setZoom", "value", "200", &ctx);
        assert!(refused("zoomIn", &ctx).contains("maximum"), "200 is the top option");
    }

    #[test]
    fn zoom_select_honest_edges() {
        let ctx = ctx();
        ok_arg("setZoom", "value", "200", &ctx);
        assert!(refused("zoomIn", &ctx).contains("maximum"), "200 is the top option");
        ok_arg("setZoom", "value", "50", &ctx);
        assert!(refused("zoomOut", &ctx).contains("minimum"), "50 is the bottom option");
        assert!(refused("setZoom", &ctx).contains("no value"));
        // A non-numeric value is refused, not coerced.
        let bus = build_bus().expect("bus builds");
        let bad = bus.exec(&Command::new("setZoom").arg("value", "abc"), &ctx);
        match bad {
            Some(Err(e)) => assert!(e.contains("not a percent"), "{e}"),
            other => panic!("setZoom abc must refuse, got {other:?}"),
        }
    }

    #[test]
    fn page_stepping_reports_the_current_page_honestly() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(refused("goToPrevPage", &ctx).contains("already the first"));
        let d = ok("goToNextPage", &ctx);
        assert!(d.contains("page 2 of 2 is current"), "{d}");
        assert_eq!(ctx.current_page.get_untracked(), 1);
        assert!(refused("goToNextPage", &ctx).contains("already the last"));
        ok("goToPrevPage", &ctx);
        assert_eq!(ctx.current_page.get_untracked(), 0);
    }

    #[test]
    fn the_spec_navigation_jumps_first_and_last() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let d = ok("goToLastPage", &ctx);
        assert!(d.contains("page 2 of 2 is current"), "{d}");
        assert_eq!(ctx.current_page.get_untracked(), 1);
        let d = ok("goToFirstPage", &ctx);
        assert!(d.contains("page 1 of 2 is current"), "{d}");
        assert_eq!(ctx.current_page.get_untracked(), 0);
    }

    #[test]
    fn the_zoom_fits_compute_from_the_viewport_and_toggle_off() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        // Default viewport 1024×768: width fit = (1024−64) / (612 pt × 4/3 px/pt) ≈ 118%,
        // page fit additionally bounded by height → 58%.
        let d = ok("toggleFitToWidth", &ctx);
        assert!(d.contains("fit to width on — zoom 118%"), "{d}");
        assert_eq!(ctx.zoom.get_untracked(), 118);
        assert_eq!(ctx.fit.get_untracked(), Some(Fit::Width));
        let d = ok("toggleFitToWidth", &ctx);
        assert!(d.contains("fit to width off — zoom back to 100%"), "{d}");
        assert_eq!(ctx.zoom.get_untracked(), 100);
        let d = ok("toggleFitToPage", &ctx);
        assert!(d.contains("fit to page on — zoom 58%"), "{d}");
        assert_eq!(ctx.pages.sizes.get_untracked()[0], (816 * 58 / 100, 1056 * 58 / 100));
        // A manual setZoom clears the active fit (the combo wins).
        ok_arg("setZoom", "value", "150", &ctx);
        assert_eq!(ctx.fit.get_untracked(), None);
    }

    #[test]
    fn edit_mode_switch_gates_the_spec_tabs() {
        let ctx = ctx();
        assert!(!ctx.edit_mode.get_untracked());
        let base = bar_tabs_visible(false);
        assert!(
            !base.iter().any(|t| EDIT_GATED_TABS.contains(&t.id)),
            "edit mode off: no gated tabs"
        );
        assert_eq!(base.len(), 5, "file + home + comment + view + edit");
        let d = ok("toggleEditMode", &ctx);
        assert!(d.contains("edit mode on"), "{d}");
        let full = bar_tabs_visible(true);
        assert_eq!(full.len(), 8, "the three gated tabs join");
        for gated in EDIT_GATED_TABS {
            assert!(full.iter().any(|t| t.id == *gated), "{gated} is in the full bar");
        }
        let d = ok("toggleEditMode", &ctx);
        assert!(d.contains("edit mode off"), "{d}");
    }

    #[test]
    fn the_select_tool_is_real_and_the_hand_tool_names_its_missing_plane() {
        let ctx = ctx();
        ok("annotationStamp", &ctx);
        assert_eq!(ctx.tool.get_untracked(), Some(Tool::Stamp));
        let d = ok("toggleSelect", &ctx);
        assert!(d.contains("select tool active"), "{d}");
        assert!(d.contains("the stamp tool is off"), "{d}");
        assert_eq!(ctx.tool.get_untracked(), None);
        let err = refused("toggleHand", &ctx);
        assert!(err.contains("no pan plane"), "{err}");
    }

    #[test]
    fn the_annotation_clipboard_copies_cuts_and_pastes_through_the_model() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        assert!(refused("copy", &ctx).contains("select an annotation first"));
        assert!(refused("paste", &ctx).contains("clipboard is empty"));
        ctx.selected.set(Some((0, 0)));
        let d = ok("copy", &ctx);
        assert!(d.contains("copied"), "{d}");
        assert_eq!(annots(&ctx), 1, "copy moves nothing");
        ok("goToLastPage", &ctx);
        let d = ok("paste", &ctx);
        assert!(d.contains("pasted") && d.contains("page 2"), "{d}");
        assert_eq!(annots(&ctx), 2, "the paste landed a real annotation");
        let d = ok("undo", &ctx);
        assert!(d.contains("1 annotation(s) now"), "{d}");
        // Cut removes the selected annotation AND arms the clipboard.
        ctx.selected.set(Some((0, 0)));
        ok("goToFirstPage", &ctx);
        let d = ok("cut", &ctx);
        assert!(d.contains("deleted"), "{d}");
        assert_eq!(annots(&ctx), 0);
        let d = ok("paste", &ctx);
        assert!(d.contains("page 1"), "{d}");
        assert_eq!(annots(&ctx), 1);
    }

    #[test]
    fn the_editing_lane_drives_the_same_search_and_replace() {
        let ctx = ctx();
        ctx.open_bytes(FIXTURE).expect("opens");
        let d = ok_arg("find", "term", "searchable", &ctx);
        assert!(d.contains("2 matches in total"), "{d}");
        assert_eq!(ctx.query.get_untracked(), "searchable");
        assert!(refused("find", &ctx).contains("type something"));
        assert!(refused_arg("replace", "value", "x", &ctx).contains("select an annotation first"));
        ctx.selected.set(Some((0, 0)));
        let d = ok_arg("replace", "value", "replaced", &ctx);
        assert!(d.contains("now reads \"replaced\""), "{d}");
    }

    #[test]
    fn select_all_names_its_single_selection_model() {
        let ctx = ctx();
        let err = refused("selectAll", &ctx);
        assert!(err.contains("single-annotation selection"), "{err}");
    }

    #[test]
    fn every_unwired_plane_refuses_and_names_itself() {
        let ctx = ctx();
        for &name in PLANES_OWNED {
            let err = refused(name, &ctx);
            let named = match name {
                "addFormField" => err.contains("no form-field plane"),
                "markRedaction" | "redactPages" | "applyRedactions" | "findRedact" => {
                    err.contains("no redaction plane")
                }
                _ => err.contains("no insert plane"),
            };
            assert!(named, "{name} must NAME its unwired plane: {err}");
        }
    }

    #[test]
    fn the_view_chrome_toggles_are_real_and_the_missing_planes_refuse() {
        let ctx = ctx();
        assert!(!ctx.dark.get_untracked());
        assert!(ok("toggleTheme", &ctx).contains("dark"));
        assert!(ctx.dark.get_untracked());
        assert!(ok("toggleTheme", &ctx).contains("light"));
        assert!(ctx.toolbar.get_untracked());
        assert!(ok("toggleCompactToolbar", &ctx).contains("toolbar hidden"));
        assert!(!ctx.toolbar.get_untracked());
        ok("toggleCompactToolbar", &ctx);
        assert!(ok("toggleStatusbar", &ctx).contains("status bar hidden"));
        assert!(!ctx.statusbar.get_untracked());
        ok("toggleStatusbar", &ctx);
        assert!(!ctx.thumbs.get_untracked());
        assert!(ok("toggleLeftPanel", &ctx).contains("left panel"), "the rail IS the left panel");
        assert!(ctx.thumbs.get_untracked());
        ok("toggleMinimap", &ctx);
        assert!(!ctx.thumbs.get_untracked(), "the minimap maps onto the same rail (the React mapping)");
        ok("toggleThumbnails", &ctx);
        let err = refused("toggleRightPanel", &ctx);
        assert!(err.contains("no right-panel plane"), "{err}");
        let err = refused("toggleWordWrap", &ctx);
        assert!(err.contains("no code-editor plane"), "{err}");
    }

    #[test]
    fn the_bar_renders_the_pinned_57_control_spec_exactly() {
        // The transcription of the sha256-pinned spec (packages/editor-common/src/ribbon/
        // specs/pdf-ribbon.ts): 57 controls, six scored tabs, each at its spec
        // tab/group/id/command. The app implements TO the spec — this test pins it.
        assert_eq!(BAR_SPEC.len(), 57, "16 home + 6 comment + 10 insert + 4 redact + 11 forms + 10 view");
        let ids: Vec<_> = BAR_SPEC.iter().map(|r| r.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids.len(), sorted.len(), "spec ids are distinct");

        let tabs = bar_tabs();
        let mut survivors: Vec<String> = vec![];
        for row in BAR_SPEC {
            let want_id = bar_control_id(row.id);
            let mut hits = 0;
            for tab in &tabs {
                let mut in_tab = false;
                for c in &tab.controls {
                    if c.id == want_id {
                        hits += 1;
                        in_tab = true;
                        assert_eq!(
                            c.command(),
                            Some(row.command),
                            "{} must dispatch {}",
                            want_id,
                            row.command
                        );
                    }
                }
                if in_tab {
                    assert_eq!(tab.id, row.tab, "{} renders at its spec tab", want_id);
                }
            }
            assert_eq!(hits, 1, "{} renders exactly once", want_id);
        }
        // The shared zoom-level: BOTH spec ids (home/zoom-level and view/view-zoom-level)
        // render, both dispatch setZoom — the census's shared row resolves.
        assert_eq!(
            bar_control_id("zoom-level") , "cmd-zoom-level",
            "the home zoom-level pairs by the cmd-<spec-id> suffix contract"
        );
        // Spec order: within each tab, the spec controls appear in BAR_SPEC order
        // (survivors may interleave/appended — the subsequence must match).
        for tab_id in ["home", "comment", "insert", "redact", "forms", "view"] {
            let live: Vec<&str> = tabs
                .iter()
                .find(|t| t.id == tab_id)
                .expect("spec tab present")
                .controls
                .iter()
                .filter(|c| c.command().is_some())
                .map(|c| c.id)
                .collect();
            let spec: Vec<String> = BAR_SPEC
                .iter()
                .filter(|r| r.tab == tab_id)
                .map(|r| bar_control_id(r.id))
                .collect();
            let mut i = 0;
            for id in &live {
                if i < spec.len() && *id == spec[i] {
                    i += 1;
                }
            }
            assert_eq!(i, spec.len(), "{tab_id}: spec controls out of spec order: {live:?}");
            // Survivors: the live ids that carry no spec row, THIS tab only.
            for id in live {
                if !spec.iter().any(|s| s == id) {
                    survivors.push(id.to_string());
                }
            }
        }
        // The two survivor tabs (File/Edit) carry ONLY declared-divergence commands — no
        // spec command may hide there.
        for tab_id in ["file", "edit"] {
            for c in &tabs.iter().find(|t| t.id == tab_id).expect("tab").controls {
                if let Some(cmd) = c.command() {
                    assert!(
                        !BAR_SPEC.iter().any(|r| r.command == cmd),
                        "{tab_id}:{cmd} — a spec command must not hide in a survivor tab"
                    );
                    survivors.push(c.id.to_string());
                }
            }
        }
        // The 12 declared-divergence survivors (extraLive): named, kept, asserted — never
        // deleted to game a count.
        survivors.sort();
        assert_eq!(
            survivors,
            vec![
                "cmd-clear-annotations",
                "cmd-delete-annotation",
                "cmd-export-pdf",
                "cmd-export-png",
                "cmd-new",
                "cmd-redo",
                "cmd-save",
                "cmd-toggle-freetext",
                "cmd-toggle-thumbnails",
                "cmd-undo",
                "cmd-zoom-in",
                "cmd-zoom-out",
            ],
            "the survivor set is exactly the 12 the census measured extraLive"
        );
    }

    #[test]
    fn thumbnails_toggle() {
        let ctx = ctx();
        assert!(!ctx.thumbs.get_untracked());
        assert!(ok("toggleThumbnails", &ctx).contains("thumbnails shown"));
        assert!(ctx.thumbs.get_untracked());
        assert!(ok("toggleThumbnails", &ctx).contains("thumbnails hidden"));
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
        ok_arg("setZoom", "value", "50", &ctx);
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

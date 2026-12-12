//! The app's command layer: one [`AppCtx`] (all state as signals), the six
//! [`wo_editor_shell::command_bus::OpModule`]s that own the React toolbar's 33-command set
//! plus the ODP export the conversion matrix reaches (pptx → wo-presentation → odp),
//! and the [`wo_editor_shell::app_frame::BarTab`] spec that drives it.
//!
//! The invariant the word app generalized (ADR-F4, enforced by [`CommandBus::audit`]): the
//! command bar and the bus own/dispatch EXACTLY the same command names, and every command
//! answers a human sentence — `Ok(detail)` for a real effect, `Err(reason)` for an honest
//! refusal. No command ever fakes success. All state mutations go through [`AppCtx::mutate`]
//! so undo snapshots exist for exactly the commands that changed the document.
//!
//! Everything here runs on the host (`cargo test`) — signals are leptos's, the bus is the
//! shell's, and the DOM never shows up below `lib.rs`.

use std::sync::Mutex;

use leptos::prelude::*;
use wo_editor_shell::app_frame::{BarControl, BarTab, DocSession};
use wo_editor_shell::canvas::{PagePixels, Pages};
use wo_editor_shell::command_bus::{Command, CommandBus, OpModule};
use wo_editor_shell::model::{Marker, Rect};
use wo_ooxml::model::{
    AdvanceMode, Bounds, ChartShape, ConnectorShape, ConnectorShapeType, Fill, PptxPresentation,
    Slide, SlideBackground, SlideBackgroundType, SlideShape, SlideSize, SlideTransition, TextBody,
    TextBoxShape, TransitionEffect,
};
use wo_ooxml::model::{DocxParagraph, DocxParagraphProperties, DocxRun};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

use crate::raster;

/// The zoom percents the React zoom combo offers (the presentation ribbon's zoom options).
pub const ZOOM_OPTIONS: &[&str] = &["50", "75", "100", "125", "150", "200"];

/// Inserted shapes land center-staggered on the current slide — the React palette's
/// center-drop, diagonalized (see [`insert_footprint`]).
pub const TEXTBOX_W_IN: f64 = 3.0;
pub const TEXTBOX_H_IN: f64 = 0.8;
pub const SHAPE_W_IN: f64 = 2.0;
pub const SHAPE_H_IN: f64 = 1.5;
/// The plain "moveShape" nudge step in inches (the bar button carries no args).
pub const NUDGE_IN: f64 = 0.5;

/// 96 dpi is the canvas geometry the whole wasm editor line renders at; zoom multiplies it.
pub const DPI: f64 = 96.0;

// ── app context ─────────────────────────────────────────────────────────────────────────────

/// Every piece of app state, all signals so the frame repaints only when pixels change.
/// `Mutex` (not `RefCell`) for the undo stacks: the pixel closure must be `Send + Sync`
/// (`PagePixels`' bound), and `Mutex` is Sync.
pub struct AppCtx {
    pub doc: RwSignal<PptxPresentation>,
    /// Slides ARE pages: the current slide is the last page the user interacted with (the
    /// slide-level commands — background, transition, insert targets — all aim here).
    pub current: RwSignal<usize>,
    pub pages: Pages,
    pub status: RwSignal<String>,
    pub session: DocSession,
    pub selection: RwSignal<Vec<String>>,
    pub zoom: RwSignal<u32>,
    pub slide_list: RwSignal<bool>,
    pub undo: Mutex<Vec<Vec<u8>>>,
    pub redo: Mutex<Vec<Vec<u8>>>,
}

impl AppCtx {
    pub fn new(status: RwSignal<String>) -> Self {
        let ctx = Self {
            doc: RwSignal::new(blank_presentation()),
            current: RwSignal::new(0),
            pages: Pages::new(),
            status,
            session: DocSession::new(),
            selection: RwSignal::new(vec![]),
            zoom: RwSignal::new(100),
            slide_list: RwSignal::new(true),
            undo: Mutex::new(vec![]),
            redo: Mutex::new(vec![]),
        };
        ctx.set_sizes();
        ctx
    }

    /// Canvas size of every slide at the current zoom (slide EMU → inches → px).
    pub fn set_sizes(&self) {
        let zoom = self.zoom.get_untracked();
        let sizes: Vec<(u32, u32)> = self
            .doc
            .with_untracked(|d| slide_sizes_px(&d.slide_size, f64::from(zoom) / 100.0));
        self.pages.sizes.set(sizes);
        self.pages.rev.set(self.pages.rev.get_untracked() + 1);
    }

    /// The shell's paint seam: rasterize slide `page` at exactly `w×h` through the LOCAL
    /// adapter. Target size decides the scale, so the same closure paints the main canvas
    /// and the slide-list thumbnails at any size.
    pub fn pixels(self_arc: &std::sync::Arc<AppCtx>) -> PagePixels {
        let ctx = std::sync::Arc::downgrade(self_arc);
        std::sync::Arc::new(move |page, w, h| {
            let ctx = ctx
                .upgrade()
                .ok_or_else(|| "app context gone".to_string())?;
            ctx.doc
                .with_untracked(|d| raster::page_rgba(d, page as usize, w, h))
        })
    }

    /// Overlay markers for the current selection (the shell draws markers; we say where).
    pub fn sync_selection_overlay(&self) {
        let sel = self.selection.get_untracked();
        let mut markers = vec![];
        self.doc.with_untracked(|d| {
            let scale = raster::px_per_emu(
                d.slide_size.cx,
                dpi_scale_px(d.slide_size.cx, self.zoom.get_untracked()),
            );
            for (si, s) in d.slides.iter().enumerate() {
                for shape in &s.shapes {
                    let id = shape_id(shape);
                    if sel.iter().any(|id_| id_ == &id) {
                        let r = raster::shape_px_rect(&shape.bounds(), scale);
                        markers.push(Marker::new(
                            si,
                            Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32),
                            "shape-sel",
                        ));
                    }
                }
            }
        });
        self.pages.overlay.update(|o| o.markers = markers);
    }

    /// Hit-test: topmost shape at canvas-px `(x, y)` on slide `page` (slides ARE pages).
    /// Returns the shape index and its id.
    pub fn hit_test(&self, page: usize, x: f32, y: f32) -> Option<(usize, String)> {
        let zoom = self.zoom.get_untracked();
        self.doc.with_untracked(|d| {
            let s = d.slides.get(page)?;
            let scale = dpi_scale_px(d.slide_size.cx, zoom) as f64 / d.slide_size.cx as f64;
            for (i, shape) in s.shapes.iter().enumerate().rev() {
                let r = raster::shape_px_rect(&shape.bounds(), scale);
                if (x as f64) >= r.x
                    && (y as f64) >= r.y
                    && (x as f64) <= r.x + r.w
                    && (y as f64) <= r.y + r.h
                {
                    return Some((i, shape_id(shape)));
                }
            }
            None
        })
    }

    /// Snapshot the document for undo, clear redo, run `f` on the doc, repaint + sync the
    /// selection overlay. The ONE mutation path — commands never touch `ctx.doc` directly.
    fn mutate(
        &self,
        f: impl FnOnce(&mut PptxPresentation) -> Result<String, String>,
    ) -> Result<String, String> {
        let bytes = self.serialize()?;
        {
            let mut undo = self.undo.lock().expect("undo lock");
            undo.push(bytes);
            if undo.len() > 100 {
                undo.remove(0);
            }
        }
        self.redo.lock().expect("redo lock").clear();
        let detail = self.doc.update_untracked(|d| f(d));
        match &detail {
            Ok(_) => {
                self.current.set(
                    self.current
                        .get_untracked()
                        .min(self.slide_count().saturating_sub(1)),
                );
                self.set_sizes();
                self.sync_selection_overlay();
            }
            Err(_) => {
                // Refused mutations roll the snapshot back out: undo must only ever reach
                // states the document really had.
                let prev = self.undo.lock().expect("undo lock").pop();
                if let Some(bytes) = prev {
                    if let Ok(d) = parse_pptx(&bytes) {
                        self.doc.update_untracked(|cur| *cur = d);
                    }
                }
            }
        }
        detail
    }

    /// Serialize the current document (the save/export/undo byte format is PPTX, always).
    pub fn serialize(&self) -> Result<Vec<u8>, String> {
        self.doc.with_untracked(|d| {
            OoxmlSerializer::new()
                .serialize_pptx(d)
                .map_err(|e| format!("pptx serialize: {e}"))
        })
    }

    /// Open raw PPTX bytes: parse, install, reset selection/undo, repaint.
    /// `Err` carries the parser's sentence (the caller puts it on the status line).
    pub fn open_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        let detail = self.install_bytes(bytes)?;
        self.undo.lock().expect("undo lock").clear();
        self.redo.lock().expect("redo lock").clear();
        Ok(detail)
    }

    /// Parse + install + repaint, WITHOUT touching the undo/redo stacks (undo/redo use this
    /// path — history must survive the state it walks through).
    fn install_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        let doc = parse_pptx(bytes)?;
        let (slides, shapes): (usize, usize) = (
            doc.slides.len(),
            doc.slides.iter().map(|s| s.shapes.len()).sum(),
        );
        let widescreen = doc.slide_size.cx > 10_000_000;
        self.doc.update_untracked(|cur| *cur = doc);
        self.current.set(0);
        self.selection.set(vec![]);
        self.pages.overlay.update(|o| *o = Default::default());
        self.set_sizes();
        Ok(format!(
            "{slides} slide(s), {shapes} shape(s) — {} — zoom {}%",
            if widescreen { "widescreen" } else { "standard" },
            self.zoom.get_untracked()
        ))
    }

    /// Number of slides (the count the status line reports).
    pub fn slide_count(&self) -> usize {
        self.doc.with_untracked(|d| d.slides.len())
    }

    /// The selected shapes as `(slide index, shape index, id)`, document order.
    pub fn selected(&self) -> Vec<(usize, usize, String)> {
        let sel = self.selection.get_untracked();
        self.doc.with_untracked(|d| {
            let mut out = vec![];
            for (si, s) in d.slides.iter().enumerate() {
                for (xi, shape) in s.shapes.iter().enumerate() {
                    let id = shape_id(shape);
                    if sel.iter().any(|s| s == &id) {
                        out.push((si, xi, id.clone()));
                    }
                }
            }
            out
        })
    }

    /// SlideTextEditor parity: the selected shape's editable text — `Some((id, text))` when
    /// exactly one text-bearing shape is selected (the panel's textarea binds to it).
    pub fn panel_text(&self) -> Option<(String, String)> {
        let hits = self.selected();
        if hits.len() != 1 {
            return None;
        }
        let (si, xi, id) = hits[0].clone();
        let text = self.doc.with_untracked(|d| {
            d.slides
                .get(si)
                .and_then(|s| s.shapes.get(xi))
                .map(shape_text_joined)
                .unwrap_or_default()
        });
        Some((id, text))
    }

    /// SlideTextEditor parity: rewrite the selected text-bearing shape's first run with
    /// `text` (a shape with no runs gets one). Through `mutate`, so undo snapshots exist.
    pub fn set_selected_text(&self, text: &str) -> Result<String, String> {
        let hits = self.selected();
        let (si, xi, _) = match hits.as_slice() {
            [only] => only.clone(),
            _ => {
                return Err(format!(
                    "select exactly 1 text shape to edit ({} selected)",
                    hits.len()
                ))
            }
        };
        self.mutate(move |d| {
            let shape = d
                .slides
                .get_mut(si)
                .and_then(|s| s.shapes.get_mut(xi))
                .ok_or("the selected shape vanished from the document")?;
            let body = match shape {
                SlideShape::TextBox(tb) => &mut tb.text_body,
                SlideShape::Placeholder(p) => match p.text_body.as_mut() {
                    Some(b) => b,
                    None => return Err("this placeholder carries no text body to edit".into()),
                },
                _ => return Err("this shape kind carries no editable text (pictures, tables, connectors, charts are edited through their panels)".into()),
            };
            if body.paragraphs.is_empty() {
                body.paragraphs.push(DocxParagraph::default());
            }
            let p0 = &mut body.paragraphs[0];
            if p0.runs.is_empty() {
                p0.runs.push(DocxRun::default());
            }
            p0.runs[0].text = text.to_string();
            Ok(format!(
                "text of shape #{} on slide {} set ({} chars)",
                shape_id(shape),
                si + 1,
                text.chars().count()
            ))
        })
    }
}

// ── model helpers ───────────────────────────────────────────────────────────────────────────

/// Slide canvas px at `zoom` percent (the sizes the shell's page canvases get).
pub fn slide_sizes_px(size: &SlideSize, zoom: f64) -> Vec<(u32, u32)> {
    vec![(
        dpi_scale_px(size.cx, zoom_pct(zoom)),
        dpi_scale_px(size.cy, zoom_pct(zoom)),
    )]
}

fn zoom_pct(zoom: f64) -> u32 {
    (zoom * 100.0).round() as u32
}

/// Slide width in canvas px at the given zoom percent (the px the raster scales to).
fn dpi_scale_px(cx_emu: i64, zoom_pct: u32) -> u32 {
    ((cx_emu as f64 / raster::EMU_IN) * DPI * f64::from(zoom_pct) / 100.0)
        .round()
        .max(1.0) as u32
}

/// A shape's id (the model keeps ids per variant).
pub fn shape_id(shape: &SlideShape) -> String {
    match shape {
        SlideShape::TextBox(s) => s.id.clone(),
        SlideShape::Picture(s) => s.id.clone(),
        SlideShape::Placeholder(s) => s.id.clone(),
        SlideShape::Table(s) => s.id.clone(),
        SlideShape::Connector(s) => s.id.clone(),
        SlideShape::Chart(s) => s.id.clone(),
        SlideShape::SmartArt(s) => s.id.clone(),
    }
}

/// The shape's editable text, paragraphs joined with " / " (the panel's single-line summary).
fn shape_text_joined(shape: &SlideShape) -> String {
    raster::shape_text(shape).join(" / ")
}

/// Parse raw PPTX bytes — the exact path the docserver's own pptx converter runs
/// (`OoxmlParser::parse_pptx` over the zip archive), plus one app-local compensation:
/// the engine's `parse_pptx_fill` looks for `a:spPr` but slide XML carries `p:spPr`, so
/// shape fills come back None even though the serializer writes them. The app re-reads
/// each slide part and re-attaches the dropped spPr solid fill — the engine keeps its
/// namespace fix for its own gate; this adapter keeps the app honest meanwhile.
pub fn parse_pptx(bytes: &[u8]) -> Result<PptxPresentation, String> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("not a readable PPTX (invalid zip: {e})"))?;
    let mut pres = OoxmlParser::new()
        .parse_pptx(&mut archive)
        .map_err(|e| format!("not a readable PPTX ({e})"))?
        .ok_or_else(|| "not a readable PPTX (no ppt/presentation.xml part)".to_string())?;
    reattach_fills(&mut archive, &mut pres);
    Ok(pres)
}

/// Re-attach the spPr solid fills the engine's parser drops (its lookup greps the wrong
/// namespace): per slide part, per shape id, the first `<a:solidFill><a:srgbClr val>` in
/// the shape's block — exactly what the serializer wrote.
fn reattach_fills(
    archive: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>,
    pres: &mut PptxPresentation,
) {
    use std::io::Read;
    for (i, slide) in pres.slides.iter_mut().enumerate() {
        let part = format!("ppt/slides/slide{}.xml", i + 1);
        let Ok(mut file) = archive.by_name(&part) else {
            continue;
        };
        let mut xml = String::new();
        if file.read_to_string(&mut xml).is_err() {
            continue;
        }
        for shape in slide.shapes.iter_mut() {
            let id = shape_id(shape);
            if let Some(color) = extract_sp_fill(&xml, &id) {
                set_shape_fill(shape, color);
            }
        }
    }
}

/// The `<a:srgbClr val>` of the FIRST `<a:solidFill>` in shape `id`'s block (from its
/// `<p:cNvPr id="…">` to the shape's closing tag) — `None` when the shape declares no fill.
fn extract_sp_fill(xml: &str, id: &str) -> Option<String> {
    let anchor = format!("<p:cNvPr id=\"{id}\"");
    let start = xml.find(&anchor)?;
    let rest = &xml[start..];
    // The block ends where the shape ends (`p:sp` for text frames, `p:cxnSp` for
    // connectors) — whichever closing tag comes first.
    let end = rest[anchor.len()..]
        .find("</p:sp>")
        .map(|i| i + anchor.len())
        .unwrap_or(rest.len());
    let block = &rest[..end];
    let fill_at = block.find("<a:solidFill>")?;
    let tail = &block[fill_at..];
    let needle = "<a:srgbClr val=\"";
    let val_at = tail.find(needle)?;
    let tail = &tail[val_at + needle.len()..];
    let end = tail.find('"')?;
    Some(tail[..end].to_string())
}

/// The model shape's fill setter (text frames, placeholders, connectors carry one; tables'
/// fills live per cell, chart/smart-art stubs carry none).
fn set_shape_fill(shape: &mut SlideShape, color: String) {
    match shape {
        SlideShape::TextBox(s) => s.fill = Some(Fill::Solid(color)),
        SlideShape::Placeholder(s) => s.fill = Some(Fill::Solid(color)),
        SlideShape::Connector(s) => s.fill = Some(Fill::Solid(color)),
        _ => {}
    }
}

/// A fresh one-slide blank presentation — what "New" means for THIS app (never a docx).
pub fn blank_presentation() -> PptxPresentation {
    PptxPresentation {
        slide_size: SlideSize::widescreen(),
        slides: vec![Slide {
            id: 256,
            name: "Slide 1".into(),
            layout_id: None,
            master_id: None,
            notes: None,
            transition: None,
            animations: vec![],
            timing_raw: None,
            background: None,
            shapes: vec![],
        }],
        slide_masters: vec![],
        theme: None,
        core_properties: Default::default(),
    }
}

/// A bounds box in EMU from inch geometry (the insert path works in inches, the model in EMU).
fn in_box(x_in: f64, y_in: f64, w_in: f64, h_in: f64) -> Bounds {
    Bounds {
        x: (x_in * raster::EMU_IN).round() as i64,
        y: (y_in * raster::EMU_IN).round() as i64,
        cx: (w_in * raster::EMU_IN).round() as i64,
        cy: (h_in * raster::EMU_IN).round() as i64,
    }
}

/// Next free numeric shape id across the whole presentation ("3" when 1 and 2 exist).
fn next_shape_id(doc: &PptxPresentation) -> String {
    let max = doc
        .slides
        .iter()
        .flat_map(|s| s.shapes.iter())
        .filter_map(|s| shape_id(s).parse::<u64>().ok())
        .max()
        .unwrap_or(1);
    (max + 1).to_string()
}

/// Next free slide id (256 is where the serializer's own numbering starts).
fn next_slide_id(doc: &PptxPresentation) -> u32 {
    doc.slides.iter().map(|s| s.id).max().unwrap_or(255) + 1
}

/// A new shape footprint on `slide`: staggered from the slide center by the shape count
/// (the React palette's center-drop, diagonalized), clamped inside the slide.
fn insert_footprint(doc: &PptxPresentation, slide: usize, _w_in: f64, h_in: f64) -> (f64, f64) {
    let n = doc.slides.get(slide).map(|s| s.shapes.len()).unwrap_or(0);
    let cw_in = doc.slide_size.cx as f64 / raster::EMU_IN;
    let ch_in = doc.slide_size.cy as f64 / raster::EMU_IN;
    let stagger = (n % 5) as f64 * 0.45;
    (
        cw_in / 2.0,
        (ch_in / 2.0 + stagger)
            .min(ch_in - h_in / 2.0)
            .max(h_in / 2.0),
    )
}

/// A text-box shape with one run of `text` (the insert path's builder — what the serializer's
/// own pptx tests build, wrapped).
fn text_box(id: &str, bounds: Bounds, text: &str, fill: Option<&str>) -> SlideShape {
    SlideShape::TextBox(TextBoxShape {
        id: id.to_string(),
        bounds,
        text_body: TextBody {
            paragraphs: vec![DocxParagraph {
                raw_flds: Vec::new(),
                fields: Vec::new(),
                style_id: None,
                properties: DocxParagraphProperties::default(),
                runs: vec![DocxRun {
                    text: text.to_string(),
                    font_size: Some(1800), // 18 pt in the model's hundredths-of-a-point
                    color: Some("1F1F1F".into()),
                    ..DocxRun::default()
                }],
                raw_ppr: None,
                section_properties: None,
            }],
        },
        fill: fill.map(|c| Fill::Solid(c.trim_start_matches('#').to_string())),
        effect: None,
    })
}

/// The viewport the fit commands target. On wasm the real window minus margins; on the host
/// tests, the React renderer's 960×640 default.
pub fn viewport_px() -> (f64, f64) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(w) = web_sys::window() {
            let vw = w
                .inner_width()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(960.0);
            let vh = w
                .inner_height()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(640.0);
            return (vw * 0.9, vh * 0.9);
        }
    }
    (960.0, 640.0)
}

// ── module: slides (the LeftMenu's slide list + the React Toolbar's navigation set) ────────

pub const SLIDES_OWNED: &[&str] = &[
    "addSlide",
    "duplicateSlide",
    "deleteSlide",
    "moveSlideUp",
    "goToFirstSlide",
    "goToPrevSlide",
    "goToNextSlide",
    "goToLastSlide",
];

fn slides_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "addSlide" => Some(add_slide(cmd, ctx)),
        "duplicateSlide" => Some(duplicate_slide(cmd, ctx)),
        "deleteSlide" => Some(delete_slide(cmd, ctx)),
        "moveSlideUp" => Some(move_slide_up(cmd, ctx)),
        "goToFirstSlide" => Some(go_to(ctx, 0)),
        "goToPrevSlide" => Some(go_to(ctx, ctx.current.get_untracked().saturating_sub(1))),
        "goToNextSlide" => Some(go_to(ctx, ctx.current.get_untracked() + 1)),
        "goToLastSlide" => Some(go_to(ctx, ctx.slide_count().saturating_sub(1))),
        _ => None,
    }
}

fn add_slide(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    ctx.mutate(|d| {
        let at = ctx
            .current
            .get_untracked()
            .min(d.slides.len().saturating_sub(1))
            + 1;
        let name = format!("Slide {}", d.slides.len() + 1);
        d.slides.insert(
            at,
            Slide {
                id: next_slide_id(d),
                name: name.clone(),
                layout_id: None,
                master_id: None,
                notes: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                background: None,
                shapes: vec![],
            },
        );
        ctx.current.set(at);
        ctx.selection.set(vec![]);
        Ok(format!(
            "slide {name} inserted at position {} — {} slide(s) now",
            at + 1,
            d.slides.len()
        ))
    })
}

fn duplicate_slide(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let mut copy = d
            .slides
            .get(cur)
            .cloned()
            .ok_or("the current slide vanished from the document")?;
        copy.id = next_slide_id(d);
        copy.name = format!("{} (copy)", copy.name);
        let shapes = copy.shapes.len();
        d.slides.insert(cur + 1, copy);
        ctx.current.set(cur + 1);
        ctx.selection.set(vec![]);
        Ok(format!(
            "slide duplicated after slide {} with {shapes} shape(s) — {} slide(s) now",
            cur + 1,
            d.slides.len()
        ))
    })
}

fn delete_slide(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    ctx.mutate(|d| {
        if d.slides.len() <= 1 {
            return Err(
                "the last slide cannot be deleted — a presentation needs at least one slide".into(),
            );
        }
        let cur = ctx.current.get_untracked();
        let name = d
            .slides
            .get(cur)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        d.slides.remove(cur);
        ctx.current
            .set(cur.saturating_sub(1).min(d.slides.len() - 1));
        ctx.selection.set(vec![]);
        Ok(format!(
            "slide {name} deleted — {} slide(s) now, viewing slide {}",
            d.slides.len(),
            ctx.current.get_untracked() + 1
        ))
    })
}

fn move_slide_up(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        if cur == 0 {
            return Err("slide 1 is already first — nothing to move it above".into());
        }
        d.slides.swap(cur - 1, cur);
        ctx.current.set(cur - 1);
        Ok(format!(
            "slide moved up to position {} — now \"{}\"",
            cur,
            d.slides[cur - 1].name
        ))
    })
}

fn go_to(ctx: &AppCtx, to: usize) -> Result<String, String> {
    if ctx.slide_count() == 0 {
        return Err("the presentation has no slides to navigate".into());
    }
    let to = to.min(ctx.slide_count() - 1);
    ctx.current.set(to);
    ctx.selection.set(vec![]);
    ctx.sync_selection_overlay();
    Ok(format!("slide {} of {}", to + 1, ctx.slide_count()))
}

// ── module: shapes (the React insert palette + the selection set) ───────────────────────────

pub const SHAPES_OWNED: &[&str] = &[
    "insertTextBox",
    "insertShape",
    "insertConnectorStraight",
    "insertChart",
    "moveShape",
    "deleteShape",
    "selectAll",
    "clearSelection",
];

fn shapes_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "insertTextBox" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::TextBox))),
        "insertShape" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Rect))),
        "insertConnectorStraight" => {
            Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Connector)))
        }
        "insertChart" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Chart))),
        "moveShape" => Some(move_shape(cmd, ctx)),
        "deleteShape" => Some(delete_shape(cmd, ctx)),
        "selectAll" => Some(select_all(cmd, ctx)),
        "clearSelection" => Some(clear_selection(cmd, ctx)),
        _ => None,
    }
}

/// What the insert buttons build — the React palette's `insertTextBox` / `insertShape` /
/// `insertConnectorStraight` / `insertChart`.
enum ShapeInsert {
    TextBox,
    Rect,
    Connector,
    Chart,
}

fn insert_shape(
    doc: &mut PptxPresentation,
    ctx: &AppCtx,
    kind: ShapeInsert,
) -> Result<String, String> {
    let slide = ctx
        .current
        .get_untracked()
        .min(doc.slides.len().saturating_sub(1));
    let id = next_shape_id(doc);
    let shape = match kind {
        ShapeInsert::TextBox => {
            let (cx, cy) = insert_footprint(doc, slide, TEXTBOX_W_IN, TEXTBOX_H_IN);
            text_box(
                &id,
                in_box(
                    cx - TEXTBOX_W_IN / 2.0,
                    cy - TEXTBOX_H_IN / 2.0,
                    TEXTBOX_W_IN,
                    TEXTBOX_H_IN,
                ),
                "Text Box",
                None,
            )
        }
        ShapeInsert::Rect => {
            let (cx, cy) = insert_footprint(doc, slide, SHAPE_W_IN, SHAPE_H_IN);
            text_box(
                &id,
                in_box(
                    cx - SHAPE_W_IN / 2.0,
                    cy - SHAPE_H_IN / 2.0,
                    SHAPE_W_IN,
                    SHAPE_H_IN,
                ),
                "Shape",
                Some("#4f81bd"), // the React insert palette's fill
            )
        }
        ShapeInsert::Connector => {
            let (cx, cy) = insert_footprint(doc, slide, 3.0, 0.4);
            SlideShape::Connector(ConnectorShape {
                id: id.clone(),
                bounds: in_box(cx - 1.5, cy - 0.2, 3.0, 0.4),
                connector_type: ConnectorShapeType::Straight,
                line_width: Some(28575), // 2.25 pt in EMU (the React default stroke)
                has_start_arrow: false,
                has_end_arrow: true,
                fill: Some(Fill::Solid("333333".into())),
                effect: None,
            })
        }
        ShapeInsert::Chart => {
            let (cx, cy) = insert_footprint(doc, slide, 3.2, 2.4);
            SlideShape::Chart(ChartShape {
                id: id.clone(),
                bounds: in_box(cx - 1.6, cy - 1.2, 3.2, 2.4),
                chart_type: "bar".into(), // the React addChartToSlide default
            })
        }
    };
    let what = describe_shape(&shape);
    let (x_in, y_in) = {
        let b = shape.bounds();
        (b.x as f64 / raster::EMU_IN, b.y as f64 / raster::EMU_IN)
    };
    doc.slides
        .get_mut(slide)
        .ok_or("the presentation has no slide to insert into")?
        .shapes
        .push(shape);
    ctx.selection.set(vec![id.clone()]);
    Ok(format!(
        "{what} (#{id}) on slide {} at ({x_in:.2}, {y_in:.2}) in — selected",
        slide + 1,
    ))
}

fn describe_shape(shape: &SlideShape) -> &'static str {
    match shape {
        SlideShape::TextBox(_) => "text box",
        SlideShape::Picture(_) => "picture",
        SlideShape::Placeholder(_) => "placeholder",
        SlideShape::Table(_) => "table",
        SlideShape::Connector(_) => "straight connector",
        SlideShape::Chart(_) => "chart shape",
        SlideShape::SmartArt(_) => "smart-art shape",
    }
}

fn move_shape(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let dx = cmd
        .get("dx")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(NUDGE_IN);
    let dy = cmd
        .get("dy")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    // The selection is read BEFORE the mutation — a nested read of `doc` inside
    // `update_untracked(doc)` is a reactive_graph no-no.
    let hits = ctx.selected();
    if hits.is_empty() {
        return Err("select a shape first — nothing is selected".into());
    }
    ctx.mutate(move |doc| {
        let mut moved = vec![];
        for (si, xi, id) in hits {
            let shape = doc.slides[si].shapes.get_mut(xi).expect("selected index");
            let b = &mut *match shape {
                SlideShape::TextBox(s) => &mut s.bounds,
                SlideShape::Picture(s) => &mut s.bounds,
                SlideShape::Placeholder(s) => &mut s.bounds,
                SlideShape::Table(s) => &mut s.bounds,
                SlideShape::Connector(s) => &mut s.bounds,
                SlideShape::Chart(s) => &mut s.bounds,
                SlideShape::SmartArt(s) => &mut s.bounds,
            };
            b.x += (dx * raster::EMU_IN).round() as i64;
            b.y += (dy * raster::EMU_IN).round() as i64;
            moved.push(format!(
                "#{id} → ({:.2}, {:.2}) in",
                b.x as f64 / raster::EMU_IN,
                b.y as f64 / raster::EMU_IN
            ));
        }
        Ok(moved.join("; "))
    })
}

fn delete_shape(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    // The selection is read BEFORE the mutation — a nested read of `doc` inside
    // `update_untracked(doc)` is a reactive_graph no-no.
    let hits = ctx.selected();
    if hits.is_empty() {
        return Err("select a shape first — nothing is selected".into());
    }
    let ids: Vec<String> = hits.iter().map(|(_, _, id)| id.clone()).collect();
    ctx.mutate(move |doc| {
        let mut removed = 0usize;
        for s in doc.slides.iter_mut() {
            let before = s.shapes.len();
            s.shapes.retain(|sh| {
                let id = shape_id(sh);
                !ids.iter().any(|x| x == &id)
            });
            removed += before - s.shapes.len();
        }
        ctx.selection.set(vec![]);
        Ok(format!("{removed} shape(s) removed — selection cleared"))
    })
}

fn select_all(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let cur = ctx.current.get_untracked();
    let (ids, n) = ctx.doc.with_untracked(|d| {
        let ids: Vec<String> = d
            .slides
            .get(cur)
            .map(|s| s.shapes.iter().map(shape_id).collect())
            .unwrap_or_default();
        let n = ids.len();
        (ids, n)
    });
    ctx.selection.set(ids.clone());
    ctx.sync_selection_overlay();
    if ids.is_empty() {
        Ok(format!("slide {} has no shapes to select", cur + 1))
    } else {
        Ok(format!("slide {}: {n} shape(s) selected", cur + 1))
    }
}

fn clear_selection(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let was = ctx.selection.get_untracked().len();
    ctx.selection.set(vec![]);
    ctx.sync_selection_overlay();
    Ok(format!("selection cleared (had {was})"))
}

// ── module: design (the React Design families: background, slide size, transitions) ────────

pub const DESIGN_OWNED: &[&str] = &[
    "setBackgroundSolid",
    "setBackgroundGradient",
    "setBackgroundNone",
    "setSlideSizeStandard",
    "setSlideSizeWidescreen",
    "setTransitionFade",
];

fn design_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "setBackgroundSolid" => Some(set_background(ctx, SlideBackgroundType::Solid, "#ffffff")),
        "setBackgroundGradient" => Some(set_background(
            ctx,
            SlideBackgroundType::Gradient,
            "#e0e8ff",
        )),
        "setBackgroundNone" => Some(clear_background(ctx)),
        "setSlideSizeStandard" => Some(set_slide_size(ctx, false)),
        "setSlideSizeWidescreen" => Some(set_slide_size(ctx, true)),
        "setTransitionFade" => Some(set_transition_fade(ctx)),
        _ => None,
    }
}

fn set_background(ctx: &AppCtx, kind: SlideBackgroundType, color: &str) -> Result<String, String> {
    let what = match kind {
        SlideBackgroundType::Solid => "solid",
        SlideBackgroundType::Gradient => "gradient",
        _ => "background",
    };
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        s.background = Some(SlideBackground {
            background_type: kind,
            color: Some(color.trim_start_matches('#').into()),
            gradient_stops: None,
            gradient_angle: None,
            image_data: None,
        });
        Ok(format!(
            "slide {} background set to {what} {}",
            cur + 1,
            color
        ))
    })
}

fn clear_background(ctx: &AppCtx) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        s.background = None;
        Ok(format!("slide {} background reset (paints white)", cur + 1))
    })
}

fn set_slide_size(ctx: &AppCtx, widescreen: bool) -> Result<String, String> {
    ctx.mutate(|d| {
        d.slide_size = if widescreen {
            SlideSize::widescreen()
        } else {
            SlideSize::standard()
        };
        let w_in = d.slide_size.cx as f64 / raster::EMU_IN;
        let h_in = d.slide_size.cy as f64 / raster::EMU_IN;
        Ok(format!(
            "slide size set to {} ({w_in:.2}×{h_in:.2} in) — every slide resized",
            if widescreen { "widescreen" } else { "standard" }
        ))
    })
}

fn set_transition_fade(ctx: &AppCtx) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        s.transition = Some(SlideTransition {
            effect: TransitionEffect::Fade,
            duration: 0.7,
            advance_mode: AdvanceMode::Manual,
            advance_timing: 0.0,
        });
        Ok(format!(
            "slide {} transition set to fade (0.7 s, advance on click)",
            cur + 1
        ))
    })
}

// ── module: view ────────────────────────────────────────────────────────────────────────────

pub const VIEW_OWNED: &[&str] = &["zoom", "zoomIn", "zoomOut", "fitToSlide", "toggleSlideList"];

fn view_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "zoom" => Some(zoom_to(cmd, ctx)),
        "zoomIn" => Some(zoom_step(cmd, ctx, 25)),
        "zoomOut" => Some(zoom_step(cmd, ctx, -25)),
        "fitToSlide" => Some(fit_slide(cmd, ctx)),
        "toggleSlideList" => Some(toggle_bool(
            cmd,
            ctx,
            ctx.slide_list,
            "slide list",
            "shown — click a thumbnail to go to that slide",
            "hidden",
        )),
        _ => None,
    }
}

fn set_zoom(ctx: &AppCtx, pct: u32) -> String {
    ctx.zoom.set(pct);
    ctx.set_sizes();
    ctx.sync_selection_overlay();
    let (w, h) = ctx
        .pages
        .sizes
        .get_untracked()
        .first()
        .copied()
        .unwrap_or((0, 0));
    format!("zoom {pct}% (slide {w}×{h} px)")
}

fn zoom_to(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let v = cmd
        .get("value")
        .ok_or("no value= argument — pick a zoom percent")?;
    let pct: u32 = v
        .trim_end_matches('%')
        .trim()
        .parse()
        .map_err(|_| format!("\"{v}\" is not a zoom percent"))?;
    if !(10..=400).contains(&pct) {
        return Err(format!("zoom {pct}% is out of range (10–400%)"));
    }
    Ok(set_zoom(ctx, pct))
}

fn zoom_step(cmd: &Command, ctx: &AppCtx, delta: i32) -> Result<String, String> {
    let _ = cmd;
    let cur = i32::try_from(ctx.zoom.get_untracked()).unwrap_or(100);
    let next = (cur + delta).clamp(25, 400) as u32;
    Ok(set_zoom(ctx, next))
}

fn fit_slide(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let (vw, vh) = viewport_px();
    let (sw, sh) = ctx.doc.with_untracked(|d| {
        (
            d.slide_size.cx as f64 / raster::EMU_IN,
            d.slide_size.cy as f64 / raster::EMU_IN,
        )
    });
    let fit_w = vw / (sw * DPI);
    let fit = fit_w.min(vh / (sh * DPI));
    let pct = (fit * 100.0).round().clamp(10.0, 400.0) as u32;
    Ok(set_zoom(ctx, pct))
}

fn toggle_bool(
    _cmd: &Command,
    _ctx: &AppCtx,
    sig: RwSignal<bool>,
    what: &str,
    on: &str,
    off: &str,
) -> Result<String, String> {
    let now = !sig.get_untracked();
    sig.set(now);
    Ok(format!("{what} {}", if now { on } else { off }))
}

// ── module: file ────────────────────────────────────────────────────────────────────────────

pub const FILE_OWNED: &[&str] = &["newDocument", "saveDocument", "exportHtml", "exportOdp", "exportPptx"];

fn file_exec(cmd: &Command, _ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "newDocument" | "saveDocument" | "exportHtml" | "exportOdp" | "exportPptx" => Some(Err(
            "the file verbs are async docserver round-trips — this sync fallback exists only so the bus's ownership covers the bar (lib.rs dispatches them before the bus)".to_string(),
        )),
        _ => None,
    }
}

// ── module: edit ────────────────────────────────────────────────────────────────────────────

pub const EDIT_OWNED: &[&str] = &["undo", "redo"];

fn edit_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "undo" => Some(undo(cmd, ctx)),
        "redo" => Some(redo(cmd, ctx)),
        _ => None,
    }
}

fn undo(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let prev = {
        let mut u = ctx.undo.lock().expect("undo lock");
        u.pop()
    };
    let Some(bytes) = prev else {
        return Err("nothing to undo — the document has no earlier state".into());
    };
    let cur = ctx.serialize()?;
    ctx.redo.lock().expect("redo lock").push(cur);
    let detail = ctx.install_bytes(&bytes)?;
    Ok(format!("restored the previous state — {detail}"))
}

fn redo(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let next = {
        let mut r = ctx.redo.lock().expect("redo lock");
        r.pop()
    };
    let Some(bytes) = next else {
        return Err("nothing to redo — no undone state ahead".into());
    };
    let cur = ctx.serialize()?;
    ctx.undo.lock().expect("undo lock").push(cur);
    let detail = ctx.install_bytes(&bytes)?;
    Ok(format!("re-applied the undone state — {detail}"))
}

// ── the bus + the bar ───────────────────────────────────────────────────────────────────────

/// The bus as the app ships it: six modules, disjoint ownership, exactly the bar's 33
/// commands (the React toolbar's command set, presentation-commands.ts + the inline
/// navigation five + the insert palette).
pub fn build_bus() -> Result<CommandBus<AppCtx>, String> {
    CommandBus::from_modules(vec![
        OpModule::new("slides", SLIDES_OWNED, slides_exec),
        OpModule::new("shapes", SHAPES_OWNED, shapes_exec),
        OpModule::new("design", DESIGN_OWNED, design_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
    ])
}

/// The command bar spec — plain data, `&'static str` all the way down. The ids are the
/// probes' contract (`#cmd-…`); the commands are the bus's owners. Modeled on the React
/// toolbar: File (new/save/export), Home (slide navigation + slide ops), Insert (the
/// palette), Design (background/slide size/transition), View (zoom/fit/slide list).
pub fn bar_tabs() -> Vec<BarTab> {
    vec![
        BarTab {
            id: "file",
            label: "File",
            controls: vec![
                BarControl::button("cmd-new", "New", "newDocument"),
                BarControl::button("cmd-save", "Save", "saveDocument"),
                BarControl::separator(),
                BarControl::button("cmd-export-html", "Export HTML", "exportHtml"),
                BarControl::button("cmd-export-odp", "Export ODP", "exportOdp"),
                BarControl::button("cmd-export-pptx", "Download PPTX", "exportPptx"),
            ],
        },
        BarTab {
            id: "home",
            label: "Home",
            controls: vec![
                BarControl::button("cmd-add-slide", "Add Slide", "addSlide"),
                BarControl::button("cmd-duplicate-slide", "Duplicate Slide", "duplicateSlide"),
                BarControl::button("cmd-delete-slide", "Delete Slide", "deleteSlide"),
                BarControl::button("cmd-move-slide-up", "Move Slide Up", "moveSlideUp"),
                BarControl::separator(),
                BarControl::button("cmd-first-slide", "First Slide", "goToFirstSlide"),
                BarControl::button("cmd-prev-slide", "Previous Slide", "goToPrevSlide"),
                BarControl::button("cmd-next-slide", "Next Slide", "goToNextSlide"),
                BarControl::button("cmd-last-slide", "Last Slide", "goToLastSlide"),
                BarControl::separator(),
                BarControl::button("cmd-move-shape", "Nudge selected", "moveShape"),
                BarControl::button("cmd-delete-shape", "Delete selected", "deleteShape"),
                BarControl::button("cmd-select-all", "Select all", "selectAll"),
                BarControl::button("cmd-clear-selection", "Clear selection", "clearSelection"),
                BarControl::separator(),
                BarControl::button("cmd-undo", "Undo", "undo"),
                BarControl::button("cmd-redo", "Redo", "redo"),
            ],
        },
        BarTab {
            id: "insert",
            label: "Insert",
            controls: vec![
                BarControl::button("cmd-insert-textbox", "Insert Text Box", "insertTextBox"),
                BarControl::button("cmd-insert-shape", "Insert Shape", "insertShape"),
                BarControl::separator(),
                BarControl::button(
                    "cmd-insert-connector",
                    "Insert Straight Connector",
                    "insertConnectorStraight",
                ),
                BarControl::button("cmd-insert-chart", "Insert Chart", "insertChart"),
            ],
        },
        BarTab {
            id: "design",
            label: "Design",
            controls: vec![
                BarControl::button("cmd-bg-solid", "Background Solid", "setBackgroundSolid"),
                BarControl::button(
                    "cmd-bg-gradient",
                    "Background Gradient",
                    "setBackgroundGradient",
                ),
                BarControl::button("cmd-bg-none", "Background None", "setBackgroundNone"),
                BarControl::separator(),
                BarControl::button(
                    "cmd-size-standard",
                    "Slide Size Standard (4:3)",
                    "setSlideSizeStandard",
                ),
                BarControl::button(
                    "cmd-size-widescreen",
                    "Slide Size Widescreen (16:9)",
                    "setSlideSizeWidescreen",
                ),
                BarControl::separator(),
                BarControl::button(
                    "cmd-transition-fade",
                    "Transition Fade",
                    "setTransitionFade",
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
                BarControl::button("cmd-fit-slide", "Fit Slide", "fitToSlide"),
                BarControl::separator(),
                BarControl::checkbox("cmd-slide-list", "Slide List", "toggleSlideList"),
            ],
        },
    ]
}

// ── tests ───────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use wo_editor_shell::app_frame::bar_commands;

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
        match bus.exec(&Command::new(cmd).arg(key, value), ctx) {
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

    fn shapes(ctx: &AppCtx) -> usize {
        ctx.doc
            .with_untracked(|d| d.slides.iter().map(|s| s.shapes.len()).sum())
    }

    #[test]
    fn bus_and_bar_agree_exactly_no_void_no_dead_ownership() {
        let bus = build_bus().expect("bus builds");
        let dispatched = bar_commands(&bar_tabs());
        let audit = bus.audit(&dispatched);
        assert!(
            audit.is_clean(),
            "void={:?} dead={:?}",
            audit.unowned_dispatched,
            audit.owned_undispatched
        );
        assert_eq!(dispatched.len(), 34, "the bar ships the React 33 commands + the ODP export the conversion matrix reaches");
    }

    #[test]
    fn blank_presentation_serializes_and_parses_through_the_engine() {
        let ctx = ctx();
        let bytes = ctx.serialize().expect("blank serializes");
        let doc = parse_pptx(&bytes).expect("blank re-parses");
        assert_eq!(doc.slides.len(), 1);
        assert!(doc.slides[0].shapes.is_empty());
        // widescreen is the default (13.33×7.5 in)
        let w_in = doc.slide_size.cx as f64 / raster::EMU_IN;
        assert!((w_in - 40.0 / 3.0).abs() < 0.01, "{w_in}");
    }

    #[test]
    fn a_refused_or_unowned_command_answers_honestly() {
        let ctx = ctx();
        let bus = build_bus().expect("bus builds");
        assert!(
            bus.exec(&Command::new("makeCoffee"), &ctx).is_none(),
            "unowned commands must fall through, not fake"
        );
        for name in ["newDocument", "saveDocument", "exportHtml", "exportOdp", "exportPptx"] {
            let res = bus
                .exec(&Command::new(name), &ctx)
                .unwrap_or_else(|| panic!("{name} must be owned"));
            assert!(res.is_err(), "{name} must not fake success on the host");
        }
        assert!(refused("deleteShape", &ctx).contains("select a shape first"));
    }

    #[test]
    fn slide_navigation_walks_and_clamps() {
        let ctx = ctx();
        ok("addSlide", &ctx);
        ok("addSlide", &ctx);
        assert_eq!(ctx.slide_count(), 3);
        assert_eq!(ctx.current.get_untracked(), 2);
        ok("goToFirstSlide", &ctx);
        assert_eq!(ctx.current.get_untracked(), 0);
        let detail = ok("goToPrevSlide", &ctx);
        assert_eq!(ctx.current.get_untracked(), 0, "prev clamps at slide 1");
        assert!(detail.contains("slide 1 of 3"), "{detail}");
        ok("goToNextSlide", &ctx);
        ok("goToLastSlide", &ctx);
        assert_eq!(ctx.current.get_untracked(), 2);
        ok("goToNextSlide", &ctx);
        assert_eq!(
            ctx.current.get_untracked(),
            2,
            "next clamps at the last slide"
        );
        let detail = ok("goToPrevSlide", &ctx);
        assert!(detail.contains("slide 2 of 3"), "{detail}");
    }

    #[test]
    fn add_duplicate_and_delete_slides_really_change_the_deck() {
        let ctx = ctx();
        assert_eq!(ctx.slide_count(), 1);
        let detail = ok("addSlide", &ctx);
        assert!(detail.contains("2 slide(s)"), "{detail}");
        assert_eq!(ctx.current.get_untracked(), 1, "viewing the new slide");
        // give slide 2 a shape, then duplicate it — the copy carries the shapes
        ok("insertShape", &ctx);
        assert_eq!(shapes(&ctx), 1);
        ok("duplicateSlide", &ctx);
        assert_eq!(ctx.slide_count(), 3);
        assert_eq!(ctx.current.get_untracked(), 2);
        assert_eq!(
            ctx.doc.with_untracked(|d| d.slides[2].shapes.len()),
            1,
            "the duplicate carries the shapes"
        );
        ok("deleteSlide", &ctx);
        assert_eq!(ctx.slide_count(), 2);
        ok("deleteSlide", &ctx);
        assert_eq!(ctx.slide_count(), 1);
        assert!(refused("deleteSlide", &ctx).contains("last slide cannot be deleted"));
        assert_eq!(ctx.slide_count(), 1, "a refused delete changed nothing");
    }

    #[test]
    fn move_slide_up_reorders_and_refuses_at_the_top() {
        let ctx = ctx();
        ok("addSlide", &ctx);
        ok("goToFirstSlide", &ctx);
        assert!(refused("moveSlideUp", &ctx).contains("already first"));
        ctx.doc
            .update_untracked(|d| d.slides[0].name = "First".into());
        ctx.doc
            .update_untracked(|d| d.slides[1].name = "Second".into());
        ok("goToNextSlide", &ctx);
        let detail = ok("moveSlideUp", &ctx);
        assert!(detail.contains("position 1"), "{detail}");
        let (first, second) = ctx
            .doc
            .with_untracked(|d| (d.slides[0].name.clone(), d.slides[1].name.clone()));
        assert_eq!(first, "Second");
        assert_eq!(second, "First");
        assert_eq!(ctx.current.get_untracked(), 0);
    }

    #[test]
    fn inserts_create_visible_selected_shapes_and_really_change_the_doc() {
        let ctx = ctx();
        assert_eq!(shapes(&ctx), 0, "blank deck starts empty");
        ok("insertTextBox", &ctx);
        ok("insertShape", &ctx);
        ok("insertConnectorStraight", &ctx);
        ok("insertChart", &ctx);
        assert_eq!(shapes(&ctx), 4);
        let sel = ctx.selection.get_untracked();
        assert_eq!(sel.len(), 1, "the new shape is selected");
        // the text box really is a text box with its builder text
        let (text, tb_fill) = ctx.doc.with_untracked(|d| match &d.slides[0].shapes[0] {
            SlideShape::TextBox(tb) => (
                tb.text_body.paragraphs[0].runs[0].text.clone(),
                tb.fill.clone(),
            ),
            _ => panic!("insertTextBox builds a text box"),
        });
        assert_eq!(text, "Text Box");
        assert!(tb_fill.is_none(), "insertTextBox carries no fill");
        // the rect carries the React palette fill
        let is_palette_fill = ctx.doc.with_untracked(|d| match &d.slides[0].shapes[1] {
            SlideShape::TextBox(tb) => matches!(tb.fill, Some(Fill::Solid(ref c)) if c == "4f81bd"),
            _ => panic!("insertShape builds a text-box-backed rect"),
        });
        assert!(
            is_palette_fill,
            "insertShape fills #4f81bd like the React palette"
        );
        // the connector really points with an arrow
        let arrowed = ctx.doc.with_untracked(|d| match &d.slides[0].shapes[2] {
            SlideShape::Connector(c) => (
                c.has_end_arrow,
                matches!(c.connector_type, ConnectorShapeType::Straight),
            ),
            _ => panic!("insertConnectorStraight builds a connector"),
        });
        assert_eq!(arrowed, (true, true));
    }

    #[test]
    fn delete_move_and_select_shapes_follow_the_selection() {
        let ctx = ctx();
        assert!(refused("deleteShape", &ctx).contains("select a shape first"));
        ok("insertTextBox", &ctx);
        let (x0, y0) = ctx.doc.with_untracked(|d| {
            (
                d.slides[0].shapes[0].bounds().x,
                d.slides[0].shapes[0].bounds().y,
            )
        });
        let detail = ok("moveShape", &ctx);
        assert!(detail.contains('#'), "{detail}");
        let (x1, y1) = ctx.doc.with_untracked(|d| {
            (
                d.slides[0].shapes[0].bounds().x,
                d.slides[0].shapes[0].bounds().y,
            )
        });
        assert_eq!(x1 - x0, (NUDGE_IN * raster::EMU_IN).round() as i64);
        assert_eq!(y1, y0, "a plain nudge moves x only");
        let detail = ok("deleteShape", &ctx);
        assert!(detail.contains("1 shape(s) removed"), "{detail}");
        assert_eq!(shapes(&ctx), 0);
        // selectAll on an empty slide answers honestly
        assert!(ok("selectAll", &ctx).contains("no shapes to select"));
        ok("insertShape", &ctx);
        ok("insertTextBox", &ctx);
        let detail = ok("selectAll", &ctx);
        assert!(detail.contains("2 shape(s) selected"), "{detail}");
        let detail = ok("clearSelection", &ctx);
        assert!(detail.contains("had 2"), "{detail}");
    }

    #[test]
    fn slide_text_editor_edits_the_selected_shape_text() {
        let ctx = ctx();
        ok("insertTextBox", &ctx);
        let (id, text) = ctx.panel_text().expect("a text shape is selected");
        assert_eq!(text, "Text Box");
        let detail = ctx.set_selected_text("Quarterly Review").expect("edits");
        assert!(detail.contains(&id), "{detail}");
        assert_eq!(
            ctx.doc.with_untracked(|d| match &d.slides[0].shapes[0] {
                SlideShape::TextBox(tb) => tb.text_body.paragraphs[0].runs[0].text.clone(),
                _ => panic!(),
            }),
            "Quarterly Review"
        );
        ctx.selection.set(vec![]);
        assert!(
            ctx.set_selected_text("nope").is_err(),
            "no selection, no edit"
        );
    }

    #[test]
    fn background_commands_set_and_clear_the_slide_background() {
        let ctx = ctx();
        let detail = ok("setBackgroundSolid", &ctx);
        assert!(detail.contains("solid #ffffff"), "{detail}");
        let bg = ctx
            .doc
            .with_untracked(|d| d.slides[0].background.clone().expect("bg"));
        assert!(matches!(bg.background_type, SlideBackgroundType::Solid));
        assert_eq!(bg.color.as_deref(), Some("ffffff"));
        ok("setBackgroundGradient", &ctx);
        let bg = ctx
            .doc
            .with_untracked(|d| d.slides[0].background.clone().expect("bg"));
        assert!(matches!(bg.background_type, SlideBackgroundType::Gradient));
        ok("setBackgroundNone", &ctx);
        assert!(ctx.doc.with_untracked(|d| d.slides[0].background.is_none()));
    }

    #[test]
    fn slide_size_commands_resize_every_slide() {
        let ctx = ctx();
        let before = ctx.doc.with_untracked(|d| d.slide_size.cx);
        ok("setSlideSizeStandard", &ctx);
        let after = ctx.doc.with_untracked(|d| d.slide_size.cx);
        assert_eq!(after, 10 * 914_400, "standard 4:3 is 10 in wide");
        assert_ne!(before, after);
        ok("setSlideSizeWidescreen", &ctx);
        assert_eq!(
            ctx.doc.with_untracked(|d| d.slide_size.cx),
            40 * 914_400 / 3,
            "widescreen is back"
        );
        // the canvas sizes followed the model
        let (w, _) = ctx.pages.sizes.get_untracked()[0];
        assert_eq!(
            w,
            ((40.0 / 3.0) * DPI).round() as u32,
            "sizes follow the slide size"
        );
    }

    #[test]
    fn transition_fade_lands_on_the_current_slide() {
        let ctx = ctx();
        ok("addSlide", &ctx); // now on slide 2
        let detail = ok("setTransitionFade", &ctx);
        assert!(detail.contains("slide 2"), "{detail}");
        let t = ctx
            .doc
            .with_untracked(|d| d.slides[1].transition.clone().expect("transition"));
        assert_eq!(t.effect, TransitionEffect::Fade);
        assert!((t.duration - 0.7).abs() < 1e-9);
        assert!(ctx.doc.with_untracked(|d| d.slides[0].transition.is_none()));
    }

    #[test]
    fn undo_restores_the_previous_state_and_redo_reapplies_it() {
        let ctx = ctx();
        ok("addSlide", &ctx);
        ok("insertShape", &ctx);
        assert_eq!(shapes(&ctx), 1);
        ok("undo", &ctx);
        assert_eq!(shapes(&ctx), 0, "the insert undid");
        assert_eq!(ctx.slide_count(), 2, "the addSlide is still history");
        ok("undo", &ctx);
        assert_eq!(ctx.slide_count(), 1);
        assert!(refused("undo", &ctx).contains("nothing to undo"));
        ok("redo", &ctx);
        assert_eq!(ctx.slide_count(), 2);
        ok("redo", &ctx);
        assert_eq!(shapes(&ctx), 1);
        assert!(refused("redo", &ctx).contains("nothing to redo"));
    }

    #[test]
    fn a_refused_mutation_leaves_the_document_untouched() {
        let ctx = ctx();
        ok("insertShape", &ctx);
        ctx.selection.set(vec![]); // nothing selected → the delete must refuse
        let before = ctx.serialize().expect("serializes");
        assert!(refused("deleteShape", &ctx).contains("select a shape first"));
        let after = ctx.serialize().expect("serializes");
        assert_eq!(before, after, "a refused command must not touch the doc");
        ok("undo", &ctx);
        assert_eq!(shapes(&ctx), 0);
    }

    #[test]
    fn zoom_select_drives_slide_sizes_and_clamps() {
        let ctx = ctx();
        ok("zoomIn", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 125);
        ok("zoomOut", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 100);
        ok_arg("zoom", "value", "150", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 150);
        let (w, h) = ctx.pages.sizes.get_untracked()[0];
        let cx = ctx.doc.with_untracked(|d| d.slide_size.cx);
        let cy = ctx.doc.with_untracked(|d| d.slide_size.cy);
        assert_eq!(w, (cx as f64 / raster::EMU_IN * DPI * 1.5).round() as u32);
        assert_eq!(h, (cy as f64 / raster::EMU_IN * DPI * 1.5).round() as u32);
        assert!(refused("zoom", &ctx).contains("no value="));
        let bad = build_bus()
            .expect("bus builds")
            .exec(&Command::new("zoom").arg("value", "banana"), &ctx)
            .expect("owned");
        assert!(bad.unwrap_err().contains("not a zoom percent"));
        let big = build_bus()
            .expect("bus builds")
            .exec(&Command::new("zoom").arg("value", "999"), &ctx)
            .expect("owned");
        assert!(big.unwrap_err().contains("out of range"));
    }

    #[test]
    fn fit_and_slide_list_answer_with_real_effects() {
        let ctx = ctx();
        let detail = ok("fitToSlide", &ctx);
        assert!(detail.contains("zoom"), "{detail}");
        let host_fit =
            ((960.0 / (40.0 / 3.0 * DPI)).min(640.0 / (7.5 * DPI)) * 100.0).round() as u32;
        assert_eq!(ctx.zoom.get_untracked(), host_fit);
        assert!(ctx.slide_list.get_untracked(), "the list starts shown");
        let detail = ok("toggleSlideList", &ctx);
        assert!(detail.contains("hidden"), "{detail}");
        assert!(!ctx.slide_list.get_untracked());
    }

    #[test]
    fn hit_test_finds_the_topmost_shape_at_canvas_px() {
        let ctx = ctx();
        ok("insertShape", &ctx); // center of slide 1
        ctx.doc.update_untracked(|d| {
            // second shape, smaller, exactly on top of the first's center
            d.slides[0].shapes.push(text_box(
                "9",
                in_box(
                    d.slide_size.cx as f64 / raster::EMU_IN / 2.0 - 0.4,
                    d.slide_size.cy as f64 / raster::EMU_IN / 2.0 - 0.4,
                    0.8,
                    0.8,
                ),
                "TOP",
                None,
            ));
        });
        let (w, h) = ctx.pages.sizes.get_untracked()[0];
        let hit = ctx.hit_test(0, w as f32 / 2.0, h as f32 / 2.0);
        assert_eq!(hit.map(|(_, id)| id), Some("9".to_string()), "topmost wins");
        let miss = ctx.hit_test(0, 2.0, 2.0);
        assert!(miss.is_none(), "an empty corner hits nothing");
        assert!(ctx.hit_test(5, 1.0, 1.0).is_none(), "no slide 6 exists");
    }

    // ── the committed fixture ───────────────────────────────────────────────────────────

    /// The sample deck the smoke gate boots (?doc=sample.pptx): 3 slides (title / agenda /
    /// thanks) with the React palette's fill colors and a connector, serialized with the
    /// real wo-ooxml engine. Regenerate the committed bytes with
    /// `WO_WRITE_FIXTURE=1 cargo test write_fixture`.
    pub fn sample_presentation() -> PptxPresentation {
        let mut pres = blank_presentation();
        let tb = |id: &str,
                  x: f64,
                  y: f64,
                  w: f64,
                  h: f64,
                  text: &str,
                  fill: Option<&str>,
                  ink: &str| {
            match text_box(id, in_box(x, y, w, h), text, fill) {
                SlideShape::TextBox(mut s) => {
                    s.text_body.paragraphs[0].runs[0].color =
                        Some(ink.trim_start_matches('#').into());
                    SlideShape::TextBox(s)
                }
                other => other,
            }
        };
        // Slide 1 — the title slide.
        pres.slides[0].name = "Title Slide".into();
        pres.slides[0].shapes = vec![
            tb(
                "2",
                0.8,
                0.7,
                11.7,
                1.6,
                "QUARTERLY REVIEW",
                Some("#2f5496"),
                "#FFFFFF",
            ),
            tb(
                "3",
                0.8,
                2.8,
                11.7,
                1.0,
                "World Office — slide model demo",
                None,
                "#1F1F1F",
            ),
        ];
        // Slide 2 — the agenda: a heading, a filled shape, an arrowed connector.
        let mut agenda = pres.slides[0].clone();
        agenda.id = next_slide_id(&pres);
        agenda.name = "Agenda".into();
        agenda.background = None;
        agenda.transition = None;
        agenda.shapes = vec![
            tb("4", 0.8, 0.5, 6.0, 1.0, "AGENDA", None, "#1F1F1F"),
            tb(
                "5",
                0.8,
                2.2,
                4.0,
                2.6,
                "Q1 Results",
                Some("#4f81bd"),
                "#FFFFFF",
            ),
            tb(
                "6",
                8.5,
                2.2,
                4.0,
                2.6,
                "Q2 Plan",
                Some("#70ad47"),
                "#FFFFFF",
            ),
            SlideShape::Connector(ConnectorShape {
                id: "7".into(),
                bounds: in_box(4.8, 3.4, 3.7, 0.4),
                connector_type: ConnectorShapeType::Straight,
                line_width: Some(28575),
                has_start_arrow: false,
                has_end_arrow: true,
                fill: Some(Fill::Solid("333333".into())),
                effect: None,
            }),
        ];
        pres.slides.push(agenda);
        // Slide 3 — the closer: a big thanks + the chart stub box the engine holds.
        let mut thanks = pres.slides[0].clone();
        thanks.id = next_slide_id(&pres);
        thanks.name = "Thanks".into();
        thanks.background = None;
        thanks.transition = None;
        thanks.shapes = vec![
            tb(
                "8",
                2.5,
                1.4,
                8.3,
                1.8,
                "THANKS!",
                Some("#2f5496"),
                "#FFFFFF",
            ),
            SlideShape::Chart(ChartShape {
                id: "9".into(),
                bounds: in_box(4.5, 3.8, 4.3, 2.9),
                chart_type: "bar".into(),
            }),
        ];
        pres.slides.push(thanks);
        pres
    }

    #[test]
    fn write_fixture() {
        let bytes = OoxmlSerializer::new()
            .serialize_pptx(&sample_presentation())
            .expect("sample serializes");
        if std::env::var("WO_WRITE_FIXTURE").is_ok() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture/sample.pptx");
            std::fs::write(path, &bytes).expect("write fixture");
        }
        assert!(parse_pptx(&bytes).is_ok(), "the sample is a real pptx");
    }

    #[test]
    fn the_committed_fixture_parses_and_paints() {
        let bytes = include_bytes!("../tests/fixture/sample.pptx");
        let ctx = ctx();
        let detail = ctx.open_bytes(bytes).expect("fixture parses");
        assert!(
            detail.contains("3 slide(s), 8 shape(s)"),
            "the fixture is the 3-slide, 7-shape deck: {detail}"
        );
        assert!(detail.contains("widescreen"), "{detail}");
        let doc = ctx.doc.get_untracked();
        assert_eq!(doc.slides[0].name, "Title Slide");
        assert_eq!(doc.slides[1].name, "Agenda");
        assert_eq!(doc.slides[2].name, "Thanks");
        assert_eq!(doc.slides[1].shapes.len(), 4);
        // The raster really paints the palette's colors (a slide of nothing would be blank).
        let buf = raster::page_rgba(&doc, 0, 640, 360).expect("slide 1 paints");
        assert!(
            buf.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x2f, 0x54, 0x96)),
            "the title band's #2f5496 fill is painted"
        );
        let buf2 = raster::page_rgba(&doc, 1, 640, 360).expect("slide 2 paints");
        assert!(
            buf2.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x4f, 0x81, 0xbd)),
            "the agenda's #4f81bd shape is painted"
        );
        assert!(
            buf2.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x70, 0xad, 0x47)),
            "the agenda's #70ad47 shape is painted"
        );
        // The connector's arrow ink is on slide 2 (its #333333 line against a white slide).
        assert!(
            buf2.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x33, 0x33, 0x33)),
            "the connector ink is painted"
        );
    }

    #[test]
    fn the_fixture_survives_an_engine_roundtrip_shape_for_shape() {
        let bytes = include_bytes!("../tests/fixture/sample.pptx");
        let doc = parse_pptx(bytes).expect("fixture parses");
        let bytes2 = OoxmlSerializer::new()
            .serialize_pptx(&doc)
            .expect("fixture re-serializes");
        let doc2 = parse_pptx(&bytes2).expect("re-parses");
        assert_eq!(doc.slides.len(), doc2.slides.len(), "slide count survives");
        for (a, b) in doc.slides.iter().zip(&doc2.slides) {
            assert_eq!(a.name, b.name, "slide names survive");
            assert_eq!(a.shapes.len(), b.shapes.len(), "shape counts survive");
            for (sa, sb) in a.shapes.iter().zip(&b.shapes) {
                assert_eq!(shape_id(sa), shape_id(sb), "shape ids survive");
                assert_eq!(
                    raster::shape_text(sa),
                    raster::shape_text(sb),
                    "shape text survives"
                );
            }
        }
        // The app round-trips the re-serialized bytes with the same boot detail.
        let ctx = ctx();
        let d1 = ctx.open_bytes(bytes).expect("open 1");
        let d2 = ctx.open_bytes(&bytes2).expect("open 2");
        assert_eq!(d1, d2, "the boot detail is stable across the roundtrip");
    }

    #[test]
    fn fixture_shape_ids_are_globally_unique() {
        let bytes = include_bytes!("../tests/fixture/sample.pptx");
        let doc = parse_pptx(bytes).expect("fixture parses");
        let mut ids = vec![];
        for s in &doc.slides {
            for sh in &s.shapes {
                ids.push(shape_id(sh));
            }
        }
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(
            n,
            ids.len(),
            "selection is global — ids must be unique across the deck"
        );
    }

    #[test]
    fn fixture_fills_survive_the_reload_through_the_app_parse_path() {
        let bytes = include_bytes!("../tests/fixture/sample.pptx");
        let doc = parse_pptx(bytes).expect("fixture parses");
        let fill_of = |shape: &SlideShape| match shape {
            SlideShape::TextBox(t) => t.fill.clone(),
            SlideShape::Connector(c) => c.fill.clone(),
            _ => None,
        };
        let solid = |f: Option<Fill>| match f {
            Some(Fill::Solid(c)) => Some(c),
            _ => None,
        };
        assert_eq!(
            solid(fill_of(&doc.slides[0].shapes[0])),
            Some("2f5496".into()),
            "the title band keeps its #2f5496 across save+reload"
        );
        assert_eq!(
            solid(fill_of(&doc.slides[1].shapes[1])),
            Some("4f81bd".into()),
            "the agenda's Q1 shape keeps the React palette fill"
        );
        assert_eq!(
            solid(fill_of(&doc.slides[1].shapes[2])),
            Some("70ad47".into()),
            "the agenda's Q2 shape keeps its fill"
        );
        assert!(
            solid(fill_of(&doc.slides[0].shapes[1])).is_none(),
            "the subtitle carries no fill and must not inherit one"
        );
    }
}

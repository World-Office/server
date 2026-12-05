//! The app's command layer: one [`AppCtx`] (all state as signals), the five
//! [`wo_editor_shell::command_bus::OpModule`]s that own the React toolbar's command set, and
//! the [`wo_editor_shell::app_frame::BarTab`] spec that drives it.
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
use wo_visio::{VisioConnector, VisioDocument, VisioShape};

use crate::raster;

/// The zoom percents the React zoom combo offers (view ribbon `zoom-level` options).
pub const ZOOM_OPTIONS: &[&str] = &["50", "75", "100", "125", "150", "200"];

/// Inserted shapes land on a 0.25 in grid when snap is on — the React app's grid size.
pub const GRID_IN: f64 = 0.25;

/// The default step a plain "moveShape" nudge takes (the bar button carries no args).
pub const NUDGE_IN: f64 = 0.5;

/// Insert/new-shape footprint in inches — the React palette's default node size.
pub const SHAPE_W_IN: f64 = 2.5;
pub const SHAPE_H_IN: f64 = 1.2;

/// 96 dpi is the canvas geometry the whole wasm editor line renders at; zoom multiplies it.
pub const DPI: f64 = 96.0;

// ── app context ─────────────────────────────────────────────────────────────────────────────

/// Every piece of app state, all signals so the frame repaints only when pixels change.
/// `Mutex` (not `RefCell`) for the undo stacks: the pixel closure must be `Send + Sync`
/// (`PagePixels`' bound), and `Mutex` is Sync.
pub struct AppCtx {
    pub doc: RwSignal<VisioDocument>,
    pub pages: Pages,
    pub status: RwSignal<String>,
    pub session: DocSession,
    pub selection: RwSignal<Vec<String>>,
    pub zoom: RwSignal<u32>,
    pub snap: RwSignal<bool>,
    pub minimap: RwSignal<bool>,
    pub undo: Mutex<Vec<Vec<u8>>>,
    pub redo: Mutex<Vec<Vec<u8>>>,
}

impl AppCtx {
    pub fn new(status: RwSignal<String>) -> Self {
        let ctx = Self {
            doc: RwSignal::new(blank_diagram()),
            pages: Pages::new(),
            status,
            session: DocSession::new(),
            selection: RwSignal::new(vec![]),
            zoom: RwSignal::new(100),
            snap: RwSignal::new(false),
            minimap: RwSignal::new(false),
            undo: Mutex::new(vec![]),
            redo: Mutex::new(vec![]),
        };
        ctx.set_sizes();
        ctx
    }

    /// Canvas size of every page at the current zoom (inches × dpi × zoom).
    pub fn set_sizes(&self) {
        let zoom = self.zoom.get_untracked();
        let sizes: Vec<(u32, u32)> = self.doc.with_untracked(|d| {
            d.pages
                .iter()
                .map(|p| {
                    (
                        (p.width * DPI * f64::from(zoom) / 100.0).round().max(1.0) as u32,
                        (p.height * DPI * f64::from(zoom) / 100.0).round().max(1.0) as u32,
                    )
                })
                .collect()
        });
        self.pages.sizes.set(sizes);
        self.pages.rev.set(self.pages.rev.get_untracked() + 1);
    }

    /// The shell's paint seam: rasterize page `page` at exactly `w×h` through the LOCAL
    /// adapter. Target size decides the scale, so the same closure paints canvases and the
    /// minimap at any zoom.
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
            let szi = DPI * f64::from(self.zoom.get_untracked()) / 100.0;
            for (page, p) in d.pages.iter().enumerate() {
                for s in &p.shapes {
                    if sel.iter().any(|id| id == &s.id) {
                        let r = raster::shape_px_rect(s, p.height, szi);
                        markers.push(Marker::new(
                            page,
                            Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32),
                            "shape-sel",
                        ));
                    }
                }
            }
        });
        self.pages.overlay.update(|o| o.markers = markers);
    }

    /// Hit-test: topmost shape at canvas-px `(x, y)` on page `page` (canvas px → inches via
    /// the same scale the raster used — `raster::page_xy`-style, here through the sizes).
    pub fn hit_test(&self, page: usize, x: f32, y: f32) -> Option<(usize, String)> {
        let zoom = self.zoom.get_untracked();
        let szi = DPI * f64::from(zoom) / 100.0;
        self.doc.with_untracked(|d| {
            let p = d.pages.get(page)?;
            for (i, s) in p.shapes.iter().enumerate().rev() {
                let r = raster::shape_px_rect(s, p.height, szi);
                if x as f64 >= r.x
                    && y as f64 >= r.y
                    && x as f64 <= r.x + r.w
                    && y as f64 <= r.y + r.h
                {
                    return Some((i, s.id.clone()));
                }
            }
            None
        })
    }

    /// Snapshot the document for undo, clear redo, run `f` on the doc, repaint + sync the
    /// selection overlay. The ONE mutation path — commands never touch `ctx.doc` directly.
    fn mutate(
        &self,
        f: impl FnOnce(&mut VisioDocument) -> Result<String, String>,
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
                self.set_sizes();
                self.sync_selection_overlay();
            }
            Err(_) => {
                // Refused mutations roll the snapshot back out: undo must only ever reach
                // states the document really had.
                let prev = self.undo.lock().expect("undo lock").pop();
                if let Some(bytes) = prev {
                    if let Ok(d) = wo_visio::VisioParser::new().parse(&bytes) {
                        self.doc.update_untracked(|cur| *cur = d);
                    }
                }
            }
        }
        detail
    }

    /// Serialize the current document (the save/export/undo byte format is VSDX, always).
    pub fn serialize(&self) -> Result<Vec<u8>, String> {
        self.doc.with_untracked(|d| {
            wo_visio::VisioSerializer::new()
                .serialize(d)
                .map_err(|e| format!("vsdx serialize: {e}"))
        })
    }

    /// Open raw VSDX bytes: parse, install, reset selection/undo, repaint.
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
        let doc = wo_visio::VisioParser::new()
            .parse(bytes)
            .map_err(|e| format!("not a readable VSDX ({e})"))?;
        let (pages, shapes): (usize, usize) = (
            doc.pages.len(),
            doc.pages.iter().map(|p| p.shapes.len()).sum(),
        );
        self.doc.update_untracked(|cur| *cur = doc);
        self.selection.set(vec![]);
        self.pages.overlay.update(|o| *o = Default::default());
        self.set_sizes();
        Ok(format!(
            "{pages} page(s), {shapes} shape(s) — zoom {}%",
            self.zoom.get_untracked()
        ))
    }

    fn snap_round(&self, v: f64) -> f64 {
        if self.snap.get_untracked() {
            (v / GRID_IN).round() * GRID_IN
        } else {
            v
        }
    }
}

/// A fresh one-page blank diagram — what "New" means for THIS app (never a docx).
pub fn blank_diagram() -> VisioDocument {
    VisioDocument {
        version: "16.0".into(),
        properties: wo_visio::VisioProperties {
            title: Some("Untitled diagram".into()),
            subject: None,
            creator: Some("wo-visio-leptos".into()),
            description: None,
        },
        pages: vec![wo_visio::VisioPage {
            id: "0".into(),
            name: "Page-1".into(),
            width: 8.5,
            height: 11.0,
            shapes: vec![],
            connectors: vec![],
            background_page_id: None,
        }],
        masters: vec![],
        theme_colors: vec![],
    }
}

// ── helpers ─────────────────────────────────────────────────────────────────────────────────

/// Next free numeric shape id across the whole document ("3" when 1 and 2 exist).
fn next_shape_id(doc: &VisioDocument) -> String {
    let max = doc
        .pages
        .iter()
        .flat_map(|p| p.shapes.iter())
        .filter_map(|s| s.id.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    (max + 1).to_string()
}

fn next_connector_id(doc: &VisioDocument) -> String {
    let max = doc
        .pages
        .iter()
        .flat_map(|p| p.connectors.iter())
        .filter_map(|c| c.id.trim_start_matches('c').parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("c{}", max + 1)
}

/// A new shape footprint, placed without overlapping the existing ones too badly: staggered
/// from the page center by the shape count (the React palette's center-drop, diagonalized).
fn insert_footprint(doc: &VisioDocument, page: usize) -> (f64, f64) {
    let n = doc.pages.get(page).map(|p| p.shapes.len()).unwrap_or(0);
    let (pw, ph) = doc
        .pages
        .get(page)
        .map(|p| (p.width, p.height))
        .unwrap_or((8.5, 11.0));
    let stagger = (n % 5) as f64 * SHAPE_H_IN;
    (
        pw / 2.0,
        (ph / 2.0 + stagger)
            .min(ph - SHAPE_H_IN / 2.0)
            .max(SHAPE_H_IN / 2.0),
    )
}

/// The shapes named by the current selection: `(page index, index in page, id)`.
fn selected(doc: &VisioDocument, sel: &[String]) -> Vec<(usize, usize, String)> {
    let mut out = vec![];
    for (pi, p) in doc.pages.iter().enumerate() {
        for (si, s) in p.shapes.iter().enumerate() {
            if sel.iter().any(|id| id == &s.id) {
                out.push((pi, si, s.id.clone()));
            }
        }
    }
    out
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

// ── module: shapes ──────────────────────────────────────────────────────────────────────────

pub const SHAPES_OWNED: &[&str] = &[
    "insertRectangle",
    "insertProcess",
    "insertDecision",
    "insertEllipse",
    "duplicateShape",
    "moveShape",
    "deleteShape",
];

fn shapes_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    let kind_name = match cmd.name.as_str() {
        "insertRectangle" => "Rectangle",
        "insertProcess" => "Process",
        "insertDecision" => "Decision",
        "insertEllipse" => "Ellipse",
        "duplicateShape" | "moveShape" | "deleteShape" => {
            return Some(match cmd.name.as_str() {
                "duplicateShape" => duplicate(cmd, ctx),
                "moveShape" => move_shape(cmd, ctx),
                _ => delete_shape(cmd, ctx),
            });
        }
        _ => return None,
    };
    Some(ctx.mutate(|doc| insert_shape(doc, ctx, kind_name)))
}

fn insert_shape(doc: &mut VisioDocument, ctx: &AppCtx, kind_name: &str) -> Result<String, String> {
    let page = 0; // inserts land on page 1; multi-page insert targets arrive with page tabs
    let (cx, cy) = insert_footprint(doc, page);
    let (cx, cy) = (ctx.snap_round(cx), ctx.snap_round(cy));
    let id = next_shape_id(doc);
    let n = doc
        .pages
        .iter()
        .flat_map(|p| p.shapes.iter())
        .filter(|s| s.name.as_deref().is_some_and(|m| m.starts_with(kind_name)))
        .count()
        + 1;
    let name = format!("{kind_name}.{n}");
    doc.pages
        .get_mut(page)
        .ok_or("the document has no page to insert into")?
        .shapes
        .push(VisioShape {
            id: id.clone(),
            name: Some(name.clone()),
            unique_id: None,
            master_id: None,
            x: cx,
            y: cy,
            width: SHAPE_W_IN,
            height: SHAPE_H_IN,
            rotation: 0.0,
            text: Some(name.split('.').next().unwrap_or(kind_name).to_string()),
            fill_color: Some("#4472c4".into()),
            fill_foreground: None,
            fill_background: None,
            stroke_color: Some("#1f1f1f".into()),
            stroke_width: Some(0.01),
            stroke_pattern: None,
            shadow_color: None,
            shadow_offset_x: None,
            shadow_offset_y: None,
            layer_member: None,
            geometry: None,
            sub_shapes: vec![],
            style: None,
            formatting: None,
        });
    ctx.selection.set(vec![id.clone()]);
    Ok(format!(
        "shape {name} (#{id}) on page {} at ({cx:.2}, {cy:.2}) in — selected",
        page + 1
    ))
}

fn duplicate(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    ctx.mutate(|doc| {
        let sel = ctx.selection.get_untracked();
        let hits = selected(doc, &sel);
        if hits.len() != 1 {
            return Err(format!(
                "select exactly 1 shape to duplicate ({} selected)",
                hits.len()
            ));
        }
        let (pi, si, _) = hits[0];
        let mut copy = doc.pages[pi].shapes[si].clone();
        let id = next_shape_id(doc);
        let name = format!(
            "{} (copy)",
            copy.name.clone().unwrap_or_else(|| "Shape".into())
        );
        copy.id = id.clone();
        copy.name = Some(name.clone());
        copy.x += SHAPE_W_IN / 2.0;
        copy.y -= SHAPE_H_IN / 2.0;
        let count = doc.pages[pi].shapes.len() + 1;
        doc.pages[pi].shapes.push(copy);
        ctx.selection.set(vec![id]);
        Ok(format!(
            "duplicated as {name} — page {} now has {count} shapes",
            pi + 1
        ))
    })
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
    ctx.mutate(|doc| {
        let sel = ctx.selection.get_untracked();
        let hits = selected(doc, &sel);
        if hits.is_empty() {
            return Err("select a shape first — nothing is selected".into());
        }
        let mut moved = vec![];
        for (pi, si, id) in hits {
            let s = &mut doc.pages[pi].shapes[si];
            s.x = ctx.snap_round(s.x + dx);
            s.y = ctx.snap_round(s.y + dy);
            moved.push(format!(
                "{} → ({:.2}, {:.2}) in",
                s.name.as_deref().unwrap_or(&id),
                s.x,
                s.y
            ));
        }
        Ok(moved.join("; "))
    })
}

fn delete_shape(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    ctx.mutate(|doc| {
        let sel = ctx.selection.get_untracked();
        let hits = selected(doc, &sel);
        if hits.is_empty() {
            return Err("select a shape first — nothing is selected".into());
        }
        let ids: Vec<String> = hits.iter().map(|(_, _, id)| id.clone()).collect();
        let mut shapes = 0usize;
        let mut connectors = 0usize;
        for p in doc.pages.iter_mut() {
            let before = p.shapes.len();
            p.shapes.retain(|s| !ids.contains(&s.id));
            shapes += before - p.shapes.len();
            let cbefore = p.connectors.len();
            p.connectors.retain(|c| {
                !(c.from_shape_id
                    .as_deref()
                    .is_some_and(|f| ids.iter().any(|id| id == f))
                    || c.to_shape_id
                        .as_deref()
                        .is_some_and(|t| ids.iter().any(|id| id == t)))
            });
            connectors += cbefore - p.connectors.len();
        }
        ctx.selection.set(vec![]);
        Ok(format!(
            "{shapes} shape(s) removed{maybe_conn} — selection cleared",
            maybe_conn = if connectors > 0 {
                format!(" with {connectors} glued connector(s)")
            } else {
                String::new()
            }
        ))
    })
}

// ── module: connectors ──────────────────────────────────────────────────────────────────────

pub const CONNECT_OWNED: &[&str] = &["connectShapes"];

fn connect_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    if cmd.name != "connectShapes" {
        return None;
    }
    Some(ctx.mutate(|doc| {
        let sel = ctx.selection.get_untracked();
        let hits = selected(doc, &sel);
        if hits.len() != 2 {
            return Err(format!(
                "select exactly 2 shapes to connect ({} selected)",
                hits.len()
            ));
        }
        let (a, b) = ((&hits[0]).clone(), (&hits[1]).clone());
        let page = a.0;
        if page != b.0 {
            return Err(
                "cross-page connectors are not supported yet — select both shapes on the same page"
                    .into(),
            );
        }
        let id = next_connector_id(doc);
        let a_name = doc.pages[page].shapes[a.1]
            .name
            .clone()
            .unwrap_or_else(|| a.2.clone());
        let b_name = doc.pages[page].shapes[b.1]
            .name
            .clone()
            .unwrap_or_else(|| b.2.clone());
        doc.pages[page].connectors.push(VisioConnector {
            id,
            name: None,
            from_shape_id: Some(a.2),
            to_shape_id: Some(b.2),
            from_connection: None,
            to_connection: None,
            arrow_type: Some("13".into()),
            routing_style: None,
            geometry: None,
            text: None,
        });
        Ok(format!(
            "{a_name} → {b_name} on page {} ({} connectors on the page)",
            page + 1,
            doc.pages[page].connectors.len()
        ))
    }))
}

// ── module: selection ───────────────────────────────────────────────────────────────────────

pub const SELECT_OWNED: &[&str] = &["selectAll", "clearSelection"];

fn select_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "selectAll" => Some(select_all(cmd, ctx)),
        "clearSelection" => Some(clear_selection(cmd, ctx)),
        _ => None,
    }
}

fn select_all(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let mut ids = vec![];
    let mut page = 0;
    ctx.doc.with_untracked(|d| {
        if let Some(p) = d.pages.first() {
            page = 1;
            ids = p.shapes.iter().map(|s| s.id.clone()).collect();
        }
    });
    ctx.selection.set(ids.clone());
    ctx.sync_selection_overlay();
    if ids.is_empty() {
        Ok(format!("page {page} has no shapes to select"))
    } else {
        Ok(format!("{page} page: {} shape(s) selected", ids.len()))
    }
}

fn clear_selection(cmd: &Command, ctx: &AppCtx) -> Result<String, String> {
    let _ = cmd;
    let was = ctx.selection.get_untracked().len();
    ctx.selection.set(vec![]);
    ctx.sync_selection_overlay();
    Ok(format!("selection cleared (had {was})"))
}

// ── module: view ────────────────────────────────────────────────────────────────────────────

pub const VIEW_OWNED: &[&str] = &[
    "zoom",
    "zoomIn",
    "zoomOut",
    "fitToPageVisio",
    "fitToWidthVisio",
    "toggleMinimap",
    "toggleSnapToGrid",
    "toggleThemeVisio",
    "toggleWordWrap",
    "toggleEditorMode",
];

fn view_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "zoom" => Some(zoom_to(cmd, ctx)),
        "zoomIn" => Some(zoom_step(cmd, ctx, 25)),
        "zoomOut" => Some(zoom_step(cmd, ctx, -25)),
        "fitToPageVisio" => Some(fit(cmd, ctx, true)),
        "fitToWidthVisio" => Some(fit(cmd, ctx, false)),
        "toggleMinimap" => Some(toggle_bool(
            cmd,
            ctx,
            ctx.minimap,
            "minimap",
            "shown",
            "hidden",
        )),
        "toggleSnapToGrid" => Some(toggle_bool(
            cmd,
            ctx,
            ctx.snap,
            "snap to grid",
            "on — inserts and nudges land on the 0.25 in grid",
            "off",
        )),
        // Honest refusals — the React app's Monaco-hosted toggles have no host here (ADR-F4:
        // an unimplemented command answers honestly, never a fake ok).
        "toggleThemeVisio" => Some(Err(
            "the interface theme is not implemented in this app yet — the canvas paints light only"
                .into(),
        )),
        "toggleWordWrap" => Some(Err(
            "this app has no code editor to wrap — word wrap is a Monaco toggle in the React app"
                .into(),
        )),
        "toggleEditorMode" => Some(Err(
            "this app has no code-editor mode — the canvas IS the editor here".into(),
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
    format!("zoom {pct}% (page {w}×{h} px)")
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

fn fit(cmd: &Command, ctx: &AppCtx, whole_page: bool) -> Result<String, String> {
    let _ = cmd;
    let (vw, vh) = viewport_px();
    let (pw, ph) = ctx.doc.with_untracked(|d| {
        d.pages
            .first()
            .map(|p| (p.width, p.height))
            .ok_or("the document has no page to fit".to_string())
    })?;
    let fit_w = vw / (pw * DPI);
    let fit = if whole_page {
        fit_w.min(vh / (ph * DPI))
    } else {
        fit_w
    };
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

pub const FILE_OWNED: &[&str] = &["newDocument", "saveDocument", "exportSvg", "exportPng"];

fn file_exec(cmd: &Command, _ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "newDocument" | "saveDocument" | "exportSvg" | "exportPng" => Some(Err(
            "the file verbs are async docserver round-trips — this sync fallback exists only so the bus's ownership covers the bar (lib.rs dispatches them before the bus)".to_string(),
        )),
        _ => None,
    }
}

// ── module: edit ────────────────────────────────────────────────────────────────────────────

pub const EDIT_OWNED: &[&str] = &[
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "find",
    "replace",
    "formatDocument",
];

fn edit_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "undo" => Some(undo(cmd, ctx)),
        "redo" => Some(redo(cmd, ctx)),
        // Honest refusals: clipboard/find hosts are not wired in this app yet (the React
        // app's cut/copy/paste/find/replace/format are Monaco code-editor commands anyway).
        "cut" => Some(Err("no clipboard host yet — select the shape and use deleteShape".into())),
        "copy" => Some(Err("no clipboard host yet — use duplicateShape to copy a selected shape".into())),
        "paste" => Some(Err("no clipboard host yet — nothing was ever copied in this session".into())),
        "find" => Some(Err("no text find host — shape labels are edited through the engine model, not a find bar (yet)".into())),
        "replace" => Some(Err("no text replace host — the find bar is not implemented (yet)".into())),
        "formatDocument" => Some(Err("no document-wide format op — shapes carry their own fill/stroke".into())),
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

/// The bus as the app ships it: five modules, disjoint ownership, exactly the bar's commands.
pub fn build_bus() -> Result<CommandBus<AppCtx>, String> {
    CommandBus::from_modules(vec![
        OpModule::new("shapes", SHAPES_OWNED, shapes_exec),
        OpModule::new("connect", CONNECT_OWNED, connect_exec),
        OpModule::new("select", SELECT_OWNED, select_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
    ])
}

/// The command bar spec — plain data, `&'static str` all the way down. The ids are the
/// probes' contract (`#cmd-…`); the commands are the bus's owners. Modeled on the React
/// toolbar (File/View tabs, the visio ribbon's zoom combo + fit toggles, the context menu's
/// insert/connect/delete verbs, the Monaco command set as honest refusals).
pub fn bar_tabs() -> Vec<BarTab> {
    vec![
        BarTab {
            id: "file",
            label: "File",
            controls: vec![
                BarControl::button("cmd-new", "New", "newDocument"),
                BarControl::button("cmd-save", "Save", "saveDocument"),
                BarControl::separator(),
                BarControl::button("cmd-export-svg", "Export SVG", "exportSvg"),
                BarControl::button("cmd-export-png", "Export PNG", "exportPng"),
            ],
        },
        BarTab {
            id: "home",
            label: "Home",
            controls: vec![
                BarControl::button(
                    "cmd-insert-rectangle",
                    "Insert Rectangle",
                    "insertRectangle",
                ),
                BarControl::button("cmd-insert-process", "Insert Process", "insertProcess"),
                BarControl::button(
                    "cmd-insert-decision",
                    "Insert Decision (diamond)",
                    "insertDecision",
                ),
                BarControl::button("cmd-insert-ellipse", "Insert Ellipse", "insertEllipse"),
                BarControl::separator(),
                BarControl::button("cmd-duplicate", "Duplicate selected", "duplicateShape"),
                BarControl::button("cmd-move", "Nudge selected", "moveShape"),
                BarControl::button("cmd-delete", "Delete selected", "deleteShape"),
                BarControl::separator(),
                BarControl::button(
                    "cmd-connect",
                    "Connect the 2 selected shapes",
                    "connectShapes",
                ),
                BarControl::button("cmd-select-all", "Select all", "selectAll"),
                BarControl::button("cmd-clear-selection", "Clear selection", "clearSelection"),
                BarControl::separator(),
                BarControl::button("cmd-undo", "Undo", "undo"),
                BarControl::button("cmd-redo", "Redo", "redo"),
            ],
        },
        BarTab {
            id: "view",
            label: "View",
            controls: vec![
                BarControl::select("cmd-zoom", "Zoom", "zoom", ZOOM_OPTIONS),
                BarControl::button("cmd-zoom-in", "Zoom in", "zoomIn"),
                BarControl::button("cmd-zoom-out", "Zoom out", "zoomOut"),
                BarControl::button("cmd-fit-page", "Fit to Page", "fitToPageVisio"),
                BarControl::button("cmd-fit-width", "Fit to Width", "fitToWidthVisio"),
                BarControl::separator(),
                BarControl::button("cmd-minimap", "Toggle Minimap", "toggleMinimap"),
                BarControl::checkbox("cmd-snap", "Snap to Grid", "toggleSnapToGrid"),
                BarControl::separator(),
                BarControl::button("cmd-theme", "Interface Theme", "toggleThemeVisio"),
                BarControl::button("cmd-word-wrap", "Toggle Word Wrap", "toggleWordWrap"),
                BarControl::button("cmd-editor-mode", "Toggle Mode", "toggleEditorMode"),
            ],
        },
        BarTab {
            id: "edit",
            label: "Edit",
            controls: vec![
                BarControl::button("cmd-cut", "Cut", "cut"),
                BarControl::button("cmd-copy", "Copy", "copy"),
                BarControl::button("cmd-paste", "Paste", "paste"),
                BarControl::button("cmd-find", "Find", "find"),
                BarControl::button("cmd-replace", "Replace", "replace"),
                BarControl::button("cmd-format", "Format document", "formatDocument"),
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
            .with_untracked(|d| d.pages.iter().map(|p| p.shapes.len()).sum())
    }

    fn connectors(ctx: &AppCtx) -> usize {
        ctx.doc
            .with_untracked(|d| d.pages.iter().map(|p| p.connectors.len()).sum())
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
        assert_eq!(dispatched.len(), 32, "the bar ships 32 commands");
    }

    #[test]
    fn inserts_create_visible_selected_shapes_and_really_change_the_doc() {
        let ctx = ctx();
        assert_eq!(shapes(&ctx), 0, "blank diagram starts empty");
        ok("insertRectangle", &ctx);
        ok("insertDecision", &ctx);
        assert_eq!(shapes(&ctx), 2);
        let sel = ctx.selection.get_untracked();
        assert_eq!(sel.len(), 1, "the new shape is selected");
        let named = ctx
            .doc
            .with_untracked(|d| d.pages[0].shapes[1].name.clone().unwrap_or_default());
        assert_eq!(named, "Decision.1", "kind-named like the palette");
    }

    #[test]
    fn delete_without_selection_is_refused_honestly() {
        let ctx = ctx();
        assert!(refused("deleteShape", &ctx).contains("select a shape first"));
        ok("insertRectangle", &ctx);
        let detail = ok("deleteShape", &ctx);
        assert_eq!(shapes(&ctx), 0);
        assert!(detail.contains("1 shape(s) removed"), "{detail}");
    }

    #[test]
    fn connect_needs_exactly_two_shapes() {
        let ctx = ctx();
        assert!(refused("connectShapes", &ctx).contains("0 selected"));
        ok("insertRectangle", &ctx);
        assert!(refused("connectShapes", &ctx).contains("1 selected"));
        ok("insertEllipse", &ctx);
        // inserts select the NEW shape — select BOTH to glue them.
        ctx.selection.set(vec!["1".into(), "2".into()]);
        let detail = ok("connectShapes", &ctx);
        assert_eq!(connectors(&ctx), 1);
        assert!(detail.contains("Rectangle.1 → Ellipse.1"), "{detail}");
        // A third shape: still refuses (2 selected? no — still 2! selection was NOT cleared).
        ok("insertDecision", &ctx);
        assert_eq!(ctx.selection.get_untracked().len(), 1);
        assert!(refused("connectShapes", &ctx).contains("1 selected"));
    }

    #[test]
    fn connect_refuses_cross_page_pairs() {
        let ctx = ctx();
        {
            let mut doc = blank_diagram();
            doc.pages.push(wo_visio::VisioPage {
                id: "1".into(),
                name: "Page-2".into(),
                width: 8.5,
                height: 11.0,
                shapes: vec![],
                connectors: vec![],
                background_page_id: None,
            });
            ctx.doc.update_untracked(|d| *d = doc);
        }
        ok("insertRectangle", &ctx);
        ok("insertEllipse", &ctx);
        // Move the second insert to page 2 by hand (inserts land on page 1).
        ctx.doc.update_untracked(|d| {
            let s = d.pages[0].shapes.pop().expect("a shape to move");
            d.pages[1].shapes.push(s);
        });
        ctx.selection.set(vec!["1".into(), "2".into()]);
        assert!(refused("connectShapes", &ctx).contains("same page"));
    }

    #[test]
    fn move_nudges_selected_shape_and_snap_rounds_to_the_grid() {
        let ctx = ctx();
        ok("insertRectangle", &ctx);
        let detail = ok("moveShape", &ctx);
        assert!(detail.contains("→ (4.75, 5.50) in"), "{detail}");
        ctx.snap.set(true);
        ok("moveShape", &ctx);
        let (x, y) = ctx
            .doc
            .with_untracked(|d| (d.pages[0].shapes[0].x, d.pages[0].shapes[0].y));
        assert_eq!(
            (x, y),
            (5.25, 5.5),
            "0.5 in nudges land exactly on the 0.25 grid"
        );
    }

    #[test]
    fn duplicate_copies_the_selection() {
        let ctx = ctx();
        ok("insertRectangle", &ctx);
        let detail = ok("duplicateShape", &ctx);
        assert_eq!(shapes(&ctx), 2);
        assert!(detail.contains("Rectangle.1 (copy)"), "{detail}");
    }

    #[test]
    fn undo_restores_the_previous_state_and_redo_reapplies_it() {
        let ctx = ctx();
        ok("insertRectangle", &ctx);
        ok("insertEllipse", &ctx);
        assert_eq!(shapes(&ctx), 2);
        ok("undo", &ctx);
        assert_eq!(shapes(&ctx), 1);
        ok("undo", &ctx);
        assert_eq!(shapes(&ctx), 0);
        assert!(refused("undo", &ctx).contains("nothing to undo"));
        ok("redo", &ctx);
        assert_eq!(shapes(&ctx), 1);
        ok("redo", &ctx);
        assert_eq!(shapes(&ctx), 2);
        assert!(refused("redo", &ctx).contains("nothing to redo"));
    }

    #[test]
    fn a_refused_mutation_leaves_the_document_untouched() {
        let ctx = ctx();
        ok("insertRectangle", &ctx);
        ctx.selection.set(vec![]); // nothing selected → the delete must refuse
        let before = ctx.serialize().expect("serializes");
        assert!(refused("deleteShape", &ctx).contains("select a shape first"));
        let after = ctx.serialize().expect("serializes");
        assert_eq!(before, after, "a refused command must not touch the doc");
        // undo still points at the REAL earlier state only.
        ok("undo", &ctx);
        assert_eq!(shapes(&ctx), 0);
    }

    #[test]
    fn zoom_select_drives_page_sizes_and_clamps() {
        let ctx = ctx();
        ok("zoomIn", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 125);
        ok("zoomOut", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 100);
        let bus = build_bus().expect("bus builds");
        let res = bus
            .exec(&Command::new("zoom").arg("value", "150"), &ctx)
            .expect("owned");
        assert!(res.is_ok());
        assert_eq!(ctx.zoom.get_untracked(), 150);
        let (w, h) = ctx.pages.sizes.get_untracked()[0];
        assert_eq!(w, (8.5 * DPI * 1.5).round() as u32, "sizes follow zoom");
        assert_eq!(h, (11.0 * DPI * 1.5).round() as u32);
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
    fn fit_commands_compute_zoom_from_the_default_host_viewport() {
        let ctx = ctx();
        // host viewport is the React renderer default 960×640.
        let detail = ok("fitToWidthVisio", &ctx);
        let expect_w = ((960.0 / (8.5 * DPI)) * 100.0).round() as u32;
        assert_eq!(ctx.zoom.get_untracked(), expect_w.clamp(10, 400));
        assert!(detail.contains(&format!("zoom {expect_w}%")), "{detail}");
        ok("fitToPageVisio", &ctx);
        let expect_page = ((960.0 / (8.5 * DPI)).min(640.0 / (11.0 * DPI)) * 100.0).round() as u32;
        assert_eq!(ctx.zoom.get_untracked(), expect_page.clamp(10, 400));
    }

    #[test]
    fn toggles_flip_honestly_and_stubs_refuse_without_faking() {
        let ctx = ctx();
        let d1 = ok("toggleMinimap", &ctx);
        assert!(d1.contains("minimap shown"));
        let d2 = ok("toggleMinimap", &ctx);
        assert!(d2.contains("minimap hidden"));
        assert!(ok("toggleSnapToGrid", &ctx).contains("on"));
        assert!(ok("toggleSnapToGrid", &ctx).contains("off"));
        for honest in [
            "toggleThemeVisio",
            "toggleWordWrap",
            "toggleEditorMode",
            "cut",
            "copy",
            "paste",
            "find",
            "replace",
            "formatDocument",
        ] {
            let r = refused(honest, &ctx);
            assert!(!r.is_empty(), "{honest} must explain itself");
        }
    }

    #[test]
    fn select_all_and_clear_report_honest_counts() {
        let ctx = ctx();
        let d = ok("selectAll", &ctx);
        assert!(d.contains("no shapes"), "{d}");
        ok("insertRectangle", &ctx);
        ok("insertRectangle", &ctx);
        let d = ok("selectAll", &ctx);
        assert!(d.contains("2 shape(s) selected"), "{d}");
        let d = ok("clearSelection", &ctx);
        assert!(d.contains("had 2"), "{d}");
        assert!(ctx.selection.get_untracked().is_empty());
    }

    #[test]
    fn open_bytes_roundtrips_through_the_engine_and_reports_the_truth() {
        let ctx = ctx();
        let bytes = ctx.serialize().expect("blank serializes");
        let d = ctx.open_bytes(&bytes).expect("parses");
        assert!(d.contains("1 page(s), 0 shape(s)"), "{d}");
        assert!(ctx.open_bytes(b"not a vsdx").is_err());
    }

    #[test]
    fn pixels_closure_paints_through_the_local_adapter() {
        let ctx = std::sync::Arc::new(ctx());
        ok_arc("insertRectangle", &ctx);
        let pixels = AppCtx::pixels(&ctx);
        let buf = pixels(0, 170, 220).expect("paints");
        assert_eq!(buf.len(), 170 * 220 * 4);
        assert!(
            buf.chunks(4).any(|c| c[0] == 0x44 && c[2] == 0xc4),
            "the inserted #4472c4 shape is on the canvas"
        );
    }

    fn ok_arc(cmd: &str, ctx: &std::sync::Arc<AppCtx>) -> String {
        let bus = build_bus().expect("bus builds");
        match bus.exec(&Command::new(cmd), ctx.as_ref()) {
            Some(Ok(detail)) => detail,
            other => panic!("{cmd}: expected ok, got {other:?}"),
        }
    }

    // ── the committed fixture ───────────────────────────────────────────────────────────

    /// The sample diagram the smoke gate boots (?doc=sample.vsdx): the flowchart palette
    /// (start → process → decision with a branch), serialized with the real wo-visio engine.
    /// Regenerate the committed bytes with `WO_WRITE_FIXTURE=1 cargo test write_fixture`.
    pub fn sample_diagram() -> VisioDocument {
        let mut doc = blank_diagram();
        doc.properties.title = Some("Order flow (sample)".into());
        let page = &mut doc.pages[0];
        let mk = |id: &str, name: &str, x: f64, y: f64, fill: &str, text: &str| VisioShape {
            id: id.into(),
            name: Some(name.into()),
            unique_id: None,
            master_id: None,
            x,
            y,
            width: 2.5,
            height: 1.2,
            rotation: 0.0,
            text: Some(text.into()),
            fill_color: Some(fill.into()),
            fill_foreground: None,
            fill_background: None,
            stroke_color: Some("#1f1f1f".into()),
            stroke_width: Some(0.01),
            stroke_pattern: None,
            shadow_color: None,
            shadow_offset_x: None,
            shadow_offset_y: None,
            layer_member: None,
            geometry: None,
            sub_shapes: vec![],
            style: None,
            formatting: None,
        };
        page.shapes = vec![
            mk("1", "Start.1", 4.25, 9.6, "#34a853", "Start"),
            mk("2", "Process.2", 4.25, 7.4, "#4285f4", "Process Data"),
            mk("3", "Decision.3", 4.25, 5.0, "#fbbc04", "Valid?"),
            mk("4", "Process.4", 1.9, 2.6, "#ea4335", "Handle Error"),
        ];
        let conn = |id: &str, from: &str, to: &str| VisioConnector {
            id: id.into(),
            name: None,
            from_shape_id: Some(from.into()),
            to_shape_id: Some(to.into()),
            from_connection: None,
            to_connection: None,
            arrow_type: Some("13".into()),
            routing_style: None,
            geometry: None,
            text: None,
        };
        page.connectors = vec![
            conn("c1", "1", "2"),
            conn("c2", "2", "3"),
            conn("c3", "3", "4"),
        ];
        doc
    }

    #[test]
    fn write_fixture() {
        let bytes = wo_visio::VisioSerializer::new()
            .serialize(&sample_diagram())
            .expect("sample serializes");
        if std::env::var("WO_WRITE_FIXTURE").is_ok() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture/sample.vsdx");
            std::fs::write(path, &bytes).expect("write fixture");
        }
        assert!(wo_visio::is_visio_file(&bytes));
    }

    #[test]
    fn the_committed_fixture_parses_and_paints() {
        let bytes = include_bytes!("../tests/fixture/sample.vsdx");
        assert!(wo_visio::is_visio_file(bytes), "the fixture is a VSDX");
        let ctx = ctx();
        let detail = ctx.open_bytes(bytes).expect("fixture parses");
        assert!(detail.contains("1 page(s), 4 shape(s)"), "{detail}");
        let doc = ctx.doc.get_untracked();
        assert_eq!(doc.pages[0].connectors.len(), 3);
        let buf = raster::page_rgba(&doc, 0, 400, 520).expect("paints");
        // Non-blank: the palette's colored shapes are on the page.
        assert!(
            buf.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x34, 0xa8, 0x53)),
            "the green Start shape is painted"
        );
        assert!(
            buf.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x42, 0x85, 0xf4)),
            "the blue Process shape is painted"
        );
    }
}

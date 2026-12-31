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

use std::collections::HashMap;
use std::sync::Mutex;

use leptos::prelude::*;
use wo_editor_shell::app_frame::{BarControl, BarTab, DocSession};
use wo_editor_shell::canvas::{PagePixels, Pages};
use wo_editor_shell::command_bus::{Command, CommandBus, OpModule};
use wo_editor_shell::model::{Marker, Rect};
use wo_ooxml::model::{
    AdvanceMode, AnimationData, Bounds, ChartShape, ConnectorShape, ConnectorShapeType, Fill,
    GradientStop, LineSpacingRule, PptxPresentation, PictureShape, Slide, SlideBackground,
    SlideBackgroundType, SlideShape, SlideSize, TableShape, TableCell, TableColumn,
    TextAlignment, TextBullet, TextBody, TextBoxShape, Theme, TransitionEffect, TableRow,
    UnderlineType,
};
use wo_ooxml::model::{ColorScheme, DocxParagraph, DocxParagraphProperties, DocxRun, EffectList, FontScheme, GlowEffect};
use wo_ooxml::model::{ReflectionDirection, ReflectionEffect, ShadowEffect};
use wo_ooxml::{OoxmlParser, OoxmlSerializer};

use crate::raster;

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
    /// The ribbon spec's own ctx gate (`presentation-ribbon.ts` `visible: (ctx) =>
    /// ctx.isEditMode` on the insert + design tabs). A LOCAL boot IS an editing session —
    /// it starts ON so the gated tabs are live (the sheet app's rule); the flag exists so
    /// the spec's predicate is honored, never deleted.
    pub edit_mode: RwSignal<bool>,
    /// The shape clipboard: `copy` clones the selected shapes here, `cut` clones + removes
    /// them, `paste` re-inserts the clones on the current slide under fresh ids.
    pub clipboard: Mutex<Vec<SlideShape>>,
    /// The format painter's armed state: `Some(capture)` between the arming click (a
    /// selected source's style bundle captured) and the paint — the next canvas click on
    /// another shape — or the disarm (a second painter click, Esc, an empty-canvas
    /// click). The paint rides [`AppCtx::mutate`], so one undo entry holds the revert.
    pub painter: Mutex<Option<PainterCapture>>,
    pub undo: Mutex<Vec<Vec<u8>>>,
    pub redo: Mutex<Vec<Vec<u8>>>,
    /// The text frame's `a:bodyPr` vertical anchor per (slide id, shape id) — the rich
    /// slide-body field the FLAT slide model cannot carry (wo-ooxml's `TextBody` has no
    /// anchor field, and core/crates/wo-ooxml sits outside this app's file scope). The
    /// app holds the one rich attribute itself: captured from every deck it opens
    /// ([`OoxmlParser::parse_pptx_text_bodies`]), re-emitted on every serialize through
    /// the engine's rich slide writer ([`OoxmlSerializer::build_slide_xml_with_text_bodies`])
    /// so the align-top/middle/bottom plane survives save/reload for real.
    pub body_anchor: Mutex<HashMap<(u32, String), String>>,
    /// The paragraphs' DrawingML bullets (`a:buChar` / `a:buAutoNum`) per
    /// (slide id, shape id) — one `Option<TextBullet>` per paragraph of that shape's
    /// body. The same rich-body plane as [`AppCtx::body_anchor`] (the flat `TextBody`
    /// cannot carry a bullet), so the bullets/numbering commands write here, the
    /// serialize path re-emits them through the engine's rich slide writer, and every
    /// open re-reads them — the plane survives save/reload for real.
    pub body_bullets: Mutex<HashMap<(u32, String), Vec<Option<TextBullet>>>>,
    /// The find plane's cursor: the live term and its match stops across the deck (one
    /// stop per occurrence, slide order), plus the position the next find advances to.
    /// `find` builds/advances it and SELECTS the stop's shape; `replace` drops it (the
    /// text under the cursor just changed).
    pub find_cursor: Mutex<Option<FindCursor>>,
    /// The transition sound per slide id — the rich transition field the FLAT
    /// `SlideTransition` model cannot carry (wo-ooxml's struct is
    /// `{ effect, duration, advance_mode, advance_timing }` and the engine crate sits
    /// outside this app's file scope). The same rich-body plane as
    /// [`AppCtx::body_anchor`]: the sound commands write here, the serialize path
    /// re-emits it into the slide part's `<p:transition>` (`p:sndAc`/`p:snd`), and
    /// every open re-reads it — the sound survives save/reload for real.
    pub transition_sound: Mutex<HashMap<u32, String>>,
    /// The transition sound chooser's open state (the app DOM panel the bar's Sound
    /// button opens — the stocked-sound select + the file-path box). App-local view
    /// state, exactly like [`AppCtx::slide_list`].
    pub sound_chooser: RwSignal<bool>,
    /// The animation pane's open state (the side panel listing the current slide's
    /// animation records). App-local view state, toggled by `openAnimationPane`.
    pub anim_pane: RwSignal<bool>,
    /// The slideshow player's state: whether the full-screen show is live and which
    /// slide (0-based deck index) it is staged on. `startPresentation` activates it,
    /// the player surface (lib.rs) advances/backs it, Esc or the last advance ends it.
    pub player: RwSignal<PlayerState>,
}

/// The slideshow player's stage: active + the slide (0-based) it is showing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerState {
    pub active: bool,
    pub slide: usize,
}

/// One find cursor: the term it was built for, the deck-wide match stops (slide index,
/// shape index, shape id — document order), and the position (0-based) the next find
/// advances to.
pub struct FindCursor {
    pub term: String,
    pub stops: Vec<(usize, usize, String)>,
    pub pos: usize,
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
            edit_mode: RwSignal::new(true),
            clipboard: Mutex::new(vec![]),
            painter: Mutex::new(None),
            undo: Mutex::new(vec![]),
            redo: Mutex::new(vec![]),
            body_anchor: Mutex::new(HashMap::new()),
            body_bullets: Mutex::new(HashMap::new()),
            find_cursor: Mutex::new(None),
            transition_sound: Mutex::new(HashMap::new()),
            sound_chooser: RwSignal::new(false),
            anim_pane: RwSignal::new(false),
            player: RwSignal::new(PlayerState::default()),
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
            ctx.doc.with_untracked(|d| {
                let anchors = ctx.body_anchor.lock().expect("body-anchor lock");
                let bullets = ctx.body_bullets.lock().expect("body-bullets lock");
                raster::page_rgba(d, page as usize, w, h, &anchors, &bullets)
            })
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
                // states the document really had. The anchor map rolls back with it — it
                // is a pure function of the bytes being restored.
                let prev = self.undo.lock().expect("undo lock").pop();
                if let Some(bytes) = prev {
                    if let Ok(d) = parse_pptx(&bytes) {
                        let slide_ids: Vec<u32> = d.slides.iter().map(|s| s.id).collect();
                        self.refresh_rich_bodies(&bytes, &slide_ids);
                        self.doc.update_untracked(|cur| *cur = d);
                    }
                }
            }
        }
        detail
    }

    /// Serialize the current document (the save/export/undo byte format is PPTX, always).
    /// Shapes carrying a `bodyPr` anchor or paragraph bullets serialize through the
    /// engine's rich slide writer (the slide parts are rewritten inside the plain
    /// package); transition sounds re-emit into the slide parts' `<p:transition>` the
    /// same way. Neither plane touched → the plain bytes stand byte-for-byte.
    pub fn serialize(&self) -> Result<Vec<u8>, String> {
        self.doc.with_untracked(|d| {
            let flat = OoxmlSerializer::new()
                .serialize_pptx(d)
                .map_err(|e| format!("pptx serialize: {e}"))?;
            let anchors = self.body_anchor.lock().expect("body-anchor lock");
            let bullets = self.body_bullets.lock().expect("body-bullets lock");
            let flat = if anchors.is_empty() && bullets.is_empty() {
                flat
            } else {
                write_with_rich_bodies(&flat, d, &anchors, &bullets)?
            };
            let sounds = self.transition_sound.lock().expect("transition-sound lock");
            if sounds.is_empty() {
                Ok(flat)
            } else {
                write_with_transition_sounds(&flat, d, &sounds)
            }
        })
    }

    /// Open raw PPTX bytes: parse, install, reset selection/undo, repaint.
    /// `Err` carries the parser's sentence (the caller puts it on the status line).
    pub fn open_bytes(&self, bytes: &[u8]) -> Result<String, String> {
        let detail = self.install_bytes(bytes)?;
        self.undo.lock().expect("undo lock").clear();
        self.redo.lock().expect("redo lock").clear();
        // A reopened deck never opens with a half-armed paint mode (the woSetup reset
        // and every boot/file round-trip run through here).
        painter_disarm_quiet(self);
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
        // The rich body plane rides alongside: the anchor + bullet maps are pure
        // functions of the bytes, so EVERY install (boot, open, undo, redo) re-reads
        // them from the same snapshot it installs — undo/redo restore exactly the
        // state they walk through.
        let slide_ids: Vec<u32> = doc.slides.iter().map(|s| s.id).collect();
        self.refresh_rich_bodies(bytes, &slide_ids);
        self.refresh_transition_sounds(bytes, &slide_ids);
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

    /// Re-read the rich-body maps (the `a:bodyPr` anchors + the paragraph bullets) from
    /// deck `bytes` (slide order matches the parser's slide order: both walk
    /// `ppt/slides/slideN.xml` sorted by N). Every deck the app opens — and every undo
    /// snapshot, which is serialize() output — passes through here, so the maps can
    /// never drift from the installed document.
    fn refresh_rich_bodies(&self, bytes: &[u8], slide_ids: &[u32]) {
        {
            let mut map = self.body_anchor.lock().expect("body-anchor lock");
            map.clear();
        }
        {
            let mut map = self.body_bullets.lock().expect("body-bullets lock");
            map.clear();
        }
        let Ok(per_slide) = OoxmlParser::new().parse_pptx_text_bodies(bytes) else {
            return; // a deck whose rich bodies do not parse paints/anchors nothing
        };
        for (i, bodies) in per_slide.iter().enumerate() {
            let Some(slide_id) = slide_ids.get(i) else { continue };
            for body in bodies {
                if let Some(anchor) = body.body_pr.as_ref().and_then(|bp| bp.anchor.clone()) {
                    self.body_anchor
                        .lock()
                        .expect("body-anchor lock")
                        .insert((*slide_id, body.shape_id.clone()), anchor);
                }
                if body.paragraphs.iter().any(|p| p.bullet.is_some()) {
                    self.body_bullets
                        .lock()
                        .expect("body-bullets lock")
                        .insert(
                            (*slide_id, body.shape_id.clone()),
                            body.paragraphs.iter().map(|p| p.bullet.clone()).collect(),
                        );
                }
            }
        }
    }

    /// Number of slides (the count the status line reports).
    pub fn slide_count(&self) -> usize {
        self.doc.with_untracked(|d| d.slides.len())
    }

    /// Re-read the transition sounds (the `<p:snd>` names the slide parts carry) from
    /// deck `bytes`, mapped to slide ids (slide ORDER matches the parser's: both walk
    /// `ppt/slides/slideN.xml` sorted by N). Every deck the app opens — and every undo
    /// snapshot, which is serialize() output — passes through [`AppCtx::install_bytes`],
    /// so the sound map can never drift from the installed document.
    fn refresh_transition_sounds(&self, bytes: &[u8], slide_ids: &[u32]) {
        let mut map = self.transition_sound.lock().expect("transition-sound lock");
        map.clear();
        for (i, sound) in extract_transition_sounds(bytes) {
            if let Some(slide_id) = slide_ids.get(i) {
                map.insert(*slide_id, sound);
            }
        }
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

/// A `SlideShape`'s bounds mutably (the one match every geometry op needs).
fn bounds_mut(shape: &mut SlideShape) -> &mut Bounds {
    match shape {
        SlideShape::TextBox(s) => &mut s.bounds,
        SlideShape::Picture(s) => &mut s.bounds,
        SlideShape::Placeholder(s) => &mut s.bounds,
        SlideShape::Table(s) => &mut s.bounds,
        SlideShape::Connector(s) => &mut s.bounds,
        SlideShape::Chart(s) => &mut s.bounds,
        SlideShape::SmartArt(s) => &mut s.bounds,
    }
}

/// A shape's `a:bodyPr` anchor from the map (`slide id, shape id` keyed), if any.
fn body_anchor_of(
    anchors: &HashMap<(u32, String), String>,
    slide_id: u32,
    shape: &SlideShape,
) -> Option<String> {
    let id = match shape {
        SlideShape::TextBox(s) => Some(&s.id),
        SlideShape::Placeholder(s) => Some(&s.id),
        _ => None,
    }?;
    anchors.get(&(slide_id, id.clone())).cloned()
}

/// The rich slide text bodies for shapes that carry a `bodyPr` anchor OR paragraph
/// bullets: the CURRENT flat paragraphs lifted into the typed view (never a stale
/// parsed body — text edits must survive) with the anchor attached and the bullets
/// per paragraph. Shapes with neither stay on the flat path, so decks that never
/// touch these planes serialize exactly as before.
fn rich_bodies(
    slide: &Slide,
    anchors: &HashMap<(u32, String), String>,
    bullets: &HashMap<(u32, String), Vec<Option<TextBullet>>>,
) -> Vec<wo_ooxml::model::SlideTextBody> {
    let mut bodies = Vec::new();
    for shape in &slide.shapes {
        let anchor = body_anchor_of(anchors, slide.id, shape);
        let shape_bullets = shape_bullets_of(bullets, slide.id, shape);
        if anchor.is_none() && shape_bullets.is_none() {
            continue; // neither rich plane touched → the flat path stands
        }
        let text_body = match shape {
            SlideShape::TextBox(tb) => Some(&tb.text_body),
            SlideShape::Placeholder(p) => p.text_body.as_ref(),
            _ => None,
        };
        let Some(text_body) = text_body else { continue };
        bodies.push(wo_ooxml::model::SlideTextBody {
            shape_id: shape_id(shape),
            body_pr: anchor.map(|a| anchored_body_pr(&a)),
            paragraphs: text_body
                .paragraphs
                .iter()
                .enumerate()
                .map(|(i, p)| wo_ooxml::model::SlideParagraph {
                    paragraph: p.clone(),
                    bullet: shape_bullets
                        .as_ref()
                        .and_then(|bs| bs.get(i).cloned().flatten()),
                })
                .collect(),
        });
    }
    bodies
}

/// A shape's paragraphs' bullets from the map (`slide id, shape id` keyed): `Some` when
/// at least one paragraph carries a bullet (a shape with no bullet rides the flat path).
fn shape_bullets_of(
    bullets: &HashMap<(u32, String), Vec<Option<TextBullet>>>,
    slide_id: u32,
    shape: &SlideShape,
) -> Option<Vec<Option<TextBullet>>> {
    let id = match shape {
        SlideShape::TextBox(s) => Some(&s.id),
        SlideShape::Placeholder(s) => Some(&s.id),
        _ => None,
    }?;
    let vec = bullets.get(&(slide_id, id.clone()))?;
    if vec.iter().any(Option::is_some) {
        Some(vec.clone())
    } else {
        None
    }
}

/// The `a:bodyPr` the anchor command writes: one attribute, the vertical anchor
/// (`"t"` / `"ctr"` / `"b"` — the OOXML spellings the parse-back reads).
fn anchored_body_pr(anchor: &str) -> wo_ooxml::model::SlideBodyProperties {
    wo_ooxml::model::SlideBodyProperties {
        anchor: Some(anchor.to_string()),
        ..Default::default()
    }
}

/// Re-emit the slide parts that carry anchors or bullets through the engine's rich slide
/// writer, repacking the plain package. Everything else (presentation.xml, theme,
/// masters, rels) rides the plain bytes untouched — this is a slide-part swap, not a
/// second writer.
fn write_with_rich_bodies(
    flat: &[u8],
    d: &PptxPresentation,
    anchors: &HashMap<(u32, String), String>,
    bullets: &HashMap<(u32, String), Vec<Option<TextBullet>>>,
) -> Result<Vec<u8>, String> {
    repack_slide_parts(flat, d, &mut |name, data, slide| {
        let _ = name;
        let bodies = rich_bodies(slide, anchors, bullets);
        if bodies.is_empty() {
            return None;
        }
        Some(
            OoxmlSerializer::new()
                .build_slide_xml_with_text_bodies(slide, &bodies)
                .into_bytes(),
        )
    })
}

/// Re-emit the slide parts whose transition carries a sound: the `<p:sndAc><p:snd …/>`
/// block is spliced into the part's `<p:transition>` element (the OOXML spelling — the
/// engine's flat writer cannot emit it, see [`AppCtx::transition_sound`]). Slides with
/// no transition element in the part carry nothing — the sound rides the transition.
fn write_with_transition_sounds(
    flat: &[u8],
    d: &PptxPresentation,
    sounds: &HashMap<u32, String>,
) -> Result<Vec<u8>, String> {
    repack_slide_parts(flat, d, &mut |name, data, slide| {
        let Some(sound) = sounds.get(&slide.id) else {
            return None;
        };
        let sound_xml = format!(
            "<p:sndAc><p:snd name=\"{}\"/></p:sndAc>",
            escape_xml_attr(sound)
        );
        splice_transition_sound(&String::from_utf8_lossy(data), name, &sound_xml)
            .map(String::into_bytes)
    })
}

/// The one slide-part repack loop (the anchor writer's shape): walk the package, hand
/// each `ppt/slides/slideN.xml` part's bytes + its `Slide` to `rewrite`, write back
/// whatever `Some(bytes)` it returns, copy every other part untouched.
fn repack_slide_parts(
    flat: &[u8],
    d: &PptxPresentation,
    rewrite: &mut dyn FnMut(&str, &[u8], &Slide) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(flat))
        .map_err(|e| format!("pptx slide-part repack: {e}"))?;
    let buf = std::io::Cursor::new(Vec::new());
    let mut out = zip::ZipWriter::new(buf);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for i in 0..archive.len() {
        let name = {
            let f = archive
                .by_index(i)
                .map_err(|e| format!("pptx slide-part repack: {e}"))?;
            f.name().map(|n| n.to_string()).unwrap_or_default()
        };
        let mut data = Vec::new();
        {
            let mut f = archive
                .by_index(i)
                .map_err(|e| format!("pptx slide-part repack: {e}"))?;
            std::io::Read::read_to_end(&mut f, &mut data)
                .map_err(|e| format!("pptx slide-part repack: {e}"))?;
        }
        // A slide part this document still holds → let the rewrite speak.
        if let Some(rest) = name.strip_prefix("ppt/slides/slide") {
            if let Some(n) = rest.strip_suffix(".xml").and_then(|s| s.parse::<usize>().ok()) {
                if let Some(slide) = d.slides.get(n.saturating_sub(1)) {
                    if let Some(new_data) = rewrite(&name, &data, slide) {
                        data = new_data;
                    }
                }
            }
        }
        out.start_file(&name, options)
            .map_err(|e| format!("pptx slide-part repack: {e}"))?;
        use std::io::Write as _;
        out.write_all(&data).map_err(|e| format!("pptx slide-part repack: {e}"))?;
    }
    out.finish()
        .map(|c| c.into_inner())
        .map_err(|e| format!("pptx slide-part repack: {e}"))
}

/// Splice `sound_xml` into the slide part's `<p:transition> … </p:transition>` block —
/// right before its closing tag, so the element order stays `<{effect}/> <p:sndAc/>`.
/// `None` when the part carries no transition element (nothing to splice into).
fn splice_transition_sound(xml: &str, _name: &str, sound_xml: &str) -> Option<String> {
    let open = xml.find("<p:transition")?;
    let close = xml[open..].find("</p:transition>")? + open;
    let mut out = String::with_capacity(xml.len() + sound_xml.len());
    out.push_str(&xml[..close]);
    out.push_str(sound_xml);
    out.push_str(&xml[close..]);
    Some(out)
}

/// The five XML attribute escapes, the serializer's `escape_xml` spellings (the sound
/// is a user-supplied name/path — never splice it raw into a part).
fn escape_xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Read the transition sounds back out of deck `bytes`: per slide part, the `name`
/// attribute of the `<p:snd>` inside the `<p:transition>` block — slide ORDER index →
/// sound (the caller maps indices to slide ids). The parse-path twin of
/// [`write_with_transition_sounds`].
pub fn extract_transition_sounds(bytes: &[u8]) -> HashMap<usize, String> {
    let mut out = HashMap::new();
    let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
        return out;
    };
    for i in 0..archive.len() {
        let Ok(mut f) = archive.by_index(i) else { continue };
        let name = f.name().map(|n| n.to_string()).unwrap_or_default();
        let Some(rest) = name.strip_prefix("ppt/slides/slide") else {
            continue;
        };
        let Some(n) = rest.strip_suffix(".xml").and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        let mut xml_bytes = Vec::new();
        if std::io::Read::read_to_end(&mut f, &mut xml_bytes).is_err() {
            continue;
        }
        let xml = String::from_utf8_lossy(&xml_bytes);
        if let Some(sound) = read_transition_sound(&xml) {
            out.insert(n.saturating_sub(1), sound);
        }
    }
    out
}

/// The `name` of the `<p:snd>` inside the part's `<p:transition>` block, unescaped.
fn read_transition_sound(xml: &str) -> Option<String> {
    let open = xml.find("<p:transition")?;
    let close = xml[open..].find("</p:transition>")? + open;
    let block = &xml[open..close];
    let snd_at = block.find("<p:snd ")?;
    let tail = &block[snd_at..];
    let name_at = tail.find("name=\"")? + "name=\"".len();
    let rest = &tail[name_at..];
    let end = rest.find('"')?;
    let raw = &rest[..end];
    let unescaped = raw
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    if unescaped.is_empty() {
        None
    } else {
        Some(unescaped)
    }
}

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
    reattach_effects(&mut archive, &mut pres);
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

/// Re-attach the `a:effectLst` shape effects the engine's parser drops: its
/// `parse_pptx_effect_list` greps `a:spPr`, but slide XML carries `p:spPr`, so a shape's
/// shadow/glow/reflection come back None even though the serializer wrote them into the
/// slide part — the same namespace gap [`reattach_fills`] works around for fills, and
/// the plane the quick-styles presets (and every real deck with styled shapes) ride.
/// Per slide part, per shape id, the `<a:outerShdw>` / `<a:glow>` / `<a:reflection>`
/// elements inside the shape's block — exactly what the serializer wrote.
fn reattach_effects(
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
            if let Some(effect) = extract_sp_effect(&xml, &id) {
                set_shape_effect(shape, effect);
            }
        }
    }
}

/// The shape `id`'s `a:effectLst` (from its `<p:cNvPr id="…">` to the shape's closing
/// tag): `None` when the block carries no effect list or no effect element inside it.
fn extract_sp_effect(xml: &str, id: &str) -> Option<EffectList> {
    let anchor = format!("<p:cNvPr id=\"{id}\"");
    let start = xml.find(&anchor)?;
    let rest = &xml[start..];
    // The block ends at the shape's own closing tag (`p:sp` text frames,
    // `p:cxnSp` connectors, `p:pic` pictures — whichever comes first), so an effect
    // can never be read off a LATER shape.
    let after_anchor = &rest[anchor.len()..];
    let end = ["</p:sp>", "</p:cxnSp>", "</p:pic>"]
        .iter()
        .filter_map(|tag| after_anchor.find(tag))
        .min()
        .map(|i| i + anchor.len())
        .unwrap_or(rest.len());
    let block = &rest[..end];
    let lst_at = block.find("<a:effectLst>")?;
    let tail = &block[lst_at..];
    let lst_end = tail.find("</a:effectLst>")?;
    let lst = &tail[..lst_end];

    let shadow = element(lst, "outerShdw").map(|el| ShadowEffect {
        dx: attr(&el, "dx").and_then(|v| v.parse().ok()).unwrap_or(0),
        dy: attr(&el, "dy").and_then(|v| v.parse().ok()).unwrap_or(0),
        blur_radius: attr(&el, "blurRad")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        color: child_attr(&el, "srgbClr", "val").unwrap_or_else(|| "000000".into()),
        opacity: child_attr(&el, "alpha", "val")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|a| a / 1000.0)
            .unwrap_or(1.0),
    });
    let glow = element(lst, "glow").map(|el| GlowEffect {
        radius: attr(&el, "rad").and_then(|v| v.parse().ok()).unwrap_or(0),
        color: child_attr(&el, "srgbClr", "val").unwrap_or_else(|| "000000".into()),
        opacity: child_attr(&el, "alpha", "val")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|a| a / 1000.0)
            .unwrap_or(1.0),
    });
    let reflection = element(lst, "reflection").map(|el| ReflectionEffect {
        blur_radius: attr(&el, "blurRad")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        start_opacity: attr(&el, "stA")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|a| a / 1000.0)
            .unwrap_or(1.0),
        end_pos: attr(&el, "pos")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|a| a / 1000.0)
            .unwrap_or(0.0),
        direction: if attr(&el, "dir").as_deref() == Some("fade") {
            ReflectionDirection::Fade
        } else {
            ReflectionDirection::Mirror
        },
    });
    if shadow.is_some() || glow.is_some() || reflection.is_some() {
        Some(EffectList {
            shadow,
            glow,
            reflection,
        })
    } else {
        None
    }
}

/// One element's full span in `lst`, located by tag name: the opening tag through its
/// closing tag (`a:outerShdw`/`a:glow` carry children), or through the self-close for
/// an `a:reflection`. The span carries both the attributes (opening tag) and the color
/// / alpha children the outerShdw/glow nest.
fn element(lst: &str, tag: &str) -> Option<String> {
    let open = format!("<a:{tag}");
    let at = lst.find(&open)?;
    let rest = &lst[at..];
    let tag_end = rest.find('>')?;
    if rest[..tag_end].ends_with('/') {
        return Some(rest[..=tag_end].to_string()); // self-closing: `<a:reflection … />`
    }
    let close = format!("</a:{tag}>");
    let close_at = rest[tag_end..].find(&close)?;
    Some(rest[..tag_end + close_at + close.len()].to_string())
}

/// `name="…"` inside an element's OPENING tag (attributes live only there; the leading
/// space keeps `dx` from matching inside a longer attribute name).
fn attr(span: &str, name: &str) -> Option<String> {
    let tag_end = span.find('>')?;
    let needle = format!(" {name}=\"");
    let at = span[..tag_end].find(&needle)?;
    let tail = &span[at + needle.len()..];
    let end = tail.find('"')?;
    Some(tail[..end].to_string())
}

/// The first `<tag …>` child's `attr` value inside an element block (the color and
/// alpha the outerShdw/glow carry).
fn child_attr(el: &str, tag: &str, name: &str) -> Option<String> {
    let open = format!("<a:{tag}");
    let at = el.find(&open)?;
    attr(&el[at..], name)
}

/// The model shape's effect setter (the stylable shapes the quick-styles gallery and
/// `a:effectLst` decks carry).
fn set_shape_effect(shape: &mut SlideShape, effect: EffectList) {
    match shape {
        SlideShape::TextBox(s) => s.effect = Some(effect),
        SlideShape::Placeholder(s) => s.effect = Some(effect),
        SlideShape::Picture(s) => s.effect = Some(effect),
        SlideShape::Connector(s) => s.effect = Some(effect),
        _ => {}
    }
}

/// `#rrggbb` / `rrggbb` → the model's bare-hex spelling (`None` on anything else — the
/// color combos only offer real colors, so a miss is an honest argument error).
fn normalize_hex_color(v: &str) -> Option<String> {
    let hex = v.trim().trim_start_matches('#');
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hex.to_ascii_uppercase())
    } else {
        None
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

/// An empty table cell (one empty paragraph — the serializer's own table tests' shape).
fn empty_cell() -> TableCell {
    TableCell {
        text_body: TextBody {
            paragraphs: vec![DocxParagraph::default()],
        },
        row_span: None,
        col_span: None,
        fill_color: None,
    }
}

/// One styled run in one paragraph (the insert-text family's builder).
fn styled_paragraph(text: &str, font_size: u32, color: &str) -> DocxParagraph {
    DocxParagraph {
        raw_flds: Vec::new(),
        fields: Vec::new(),
        style_id: None,
        properties: DocxParagraphProperties::default(),
        runs: vec![DocxRun {
            text: text.to_string(),
            font_size: Some(font_size),
            color: Some(color.to_string()),
            ..DocxRun::default()
        }],
        raw_ppr: None,
        section_properties: None,
    }
}

/// Today's UTC date, ISO-8601 (proleptic Gregorian day-count → y/m/d — the standard
/// civil-from-days algorithm; no date crate on purpose).
fn utc_date_string() -> String {
    // The clock: std's SystemTime does not EXIST on wasm32-unknown-unknown (calling it
    // panics and aborts the instance — the one trap the browser must never see), so the
    // wasm build reads js_sys::Date; the native test build keeps std.
    #[cfg(target_arch = "wasm32")]
    let days = (js_sys::Date::now() / 86_400_000.0) as i64;
    #[cfg(not(target_arch = "wasm32"))]
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// A minimal valid PNG with one solid color: 8-byte signature, IHDR, a single
/// stored-block zlib stream of filtered scanlines, IEND — CRC32 per chunk. The engine
/// round-trips image bytes byte-faithfully; the raster paints the honest no-decoder box.
fn placeholder_png(w: u32, h: u32, rgb: u32) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }
    fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let crc = crc32(&out[4..]);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }
    let mut raw = Vec::with_capacity((w as usize + 1) * h as usize);
    for _ in 0..h {
        raw.push(0); // filter: none
        let px = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
        for _ in 0..w {
            raw.extend_from_slice(&px);
        }
    }
    // zlib: stored deflate blocks (no compression), then the adler-32.
    let mut z = vec![0x78, 0x01];
    let mut at = 0usize;
    while at < raw.len() {
        let n = (raw.len() - at).min(65_535);
        let last = if at + n >= raw.len() { 1u8 } else { 0u8 };
        z.push(last);
        z.extend_from_slice(&(n as u16).to_le_bytes());
        z.extend_from_slice(&(!n as u16).to_le_bytes());
        z.extend_from_slice(&raw[at..at + n]);
        at += n;
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit depth, truecolor RGB
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&chunk(b"IDAT", &z));
    out.extend_from_slice(&chunk(b"IEND", &[]));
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
    // the spec's slideshow row: owned + wired — `startPresentation` raises the
    // full-screen player (lib.rs renders the surface, these ops stage it).
    "startPresentation",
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
        "startPresentation" => Some(start_presentation(ctx)),
        _ => None,
    }
}

// ── the slideshow player (the spec's slideshow row, for real) ─────────────────────────────
// `startPresentation` stages the FULL-SCREEN player on the current slide; the surface
// (lib.rs) drives the staged advance through the app's ONE raster seam (the same
// `PagePixels` the editor canvas and the thumbnails paint through), click / → advances,
// ← steps back, Esc or the last advance ends the show and lands the editor back on the
// slide the show stopped on. These ops are the pure state machine the surface rides —
// host-testable, no DOM below lib.rs.

/// Raise the player on the current slide. A deck always has a slide to show (the boot
/// guarantees one), so the only honest refusal is an empty document.
pub fn start_presentation(ctx: &AppCtx) -> Result<String, String> {
    let cur = ctx.current.get_untracked();
    let count = ctx.slide_count();
    if count == 0 {
        return Err("there is no slide to present — the deck is empty".into());
    }
    ctx.player.set(PlayerState { active: true, slide: cur });
    Ok(format!(
        "the show is live — slide {} of {count} full-screen (click or → advances, ← steps back, Esc exits)",
        cur + 1
    ))
}

/// The player is up?
pub fn player_active(ctx: &AppCtx) -> bool {
    ctx.player.get_untracked().active
}

/// Stage forward: the next slide, or the end of the deck (the show ends and the editor
/// lands on the slide the show stopped on).
pub fn player_advance(ctx: &AppCtx) {
    let p = ctx.player.get_untracked();
    if !p.active {
        return;
    }
    let count = ctx.slide_count();
    let next = p.slide + 1;
    if next >= count {
        player_end(ctx, &format!("the show ended after {count} slide(s) — back in the editor"));
    } else {
        ctx.player.set(PlayerState { active: true, slide: next });
        ctx.status.set(format!(
            "slideshow — slide {} of {count} (click or → advances, Esc exits)",
            next + 1
        ));
    }
}

/// Stage back (never past the first slide).
pub fn player_back(ctx: &AppCtx) {
    let p = ctx.player.get_untracked();
    if !p.active {
        return;
    }
    let prev = p.slide.saturating_sub(1);
    let count = ctx.slide_count();
    ctx.player.set(PlayerState { active: true, slide: prev });
    ctx.status.set(format!(
        "slideshow — back on slide {} of {count} (click or → advances, Esc exits)",
        prev + 1
    ));
}

/// Exit the show (Esc): the editor lands on the slide the show stopped on.
pub fn player_exit(ctx: &AppCtx) {
    let p = ctx.player.get_untracked();
    if !p.active {
        return;
    }
    player_end(
        ctx,
        &format!(
            "the show exited on slide {} — back in the editor",
            p.slide + 1
        ),
    );
}

/// The one end-the-show path: the player drops, the editor navigates to the slide the
/// show stopped on (the real decks' behavior — the show leaves you where it stopped).
fn player_end(ctx: &AppCtx, sentence: &str) {
    let p = ctx.player.get();
    ctx.player.set(PlayerState { active: false, slide: 0 });
    let at = p.slide.min(ctx.slide_count().saturating_sub(1));
    ctx.current.set(at);
    ctx.selection.set(vec![]);
    ctx.sync_selection_overlay();
    ctx.status.set(sentence.to_string());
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

// ── module: shapes (the insert palette + the selection set + the shape clipboard) ──────────

pub const SHAPES_OWNED: &[&str] = &[
    "insertTextBox",
    "insertShape",
    "insertConnectorStraight",
    "insertConnectorBent",
    "insertConnectorCurved",
    "insertChart",
    "insertTable",
    "insertPicture",
    "insertWordArt",
    "insertDateTime",
    "insertSlideNumber",
    "insertSymbol",
    "arrange",
    "cut",
    "copy",
    "paste",
    "formatPainter",
    // The icon catalog: insertIcon serves the BUILT-IN geometric catalog (src/icons.rs —
    // code-native path data, no external service, no asset pack).
    "insertIcon",
    // the remaining external-service planes: owned so the bar's dispatches are covered —
    // and every one answers the HONEST refusal naming the boundary, never a fake success.
    "insert3dModel",
    "insertOnlinePicture",
    "insertPhotoAlbum",
    "insertLink",
    "insertHeaderFooter",
    "insertEquation",
    "insertVideo",
    "insertAudio",
    "quickStyles",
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
            Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::ConnectorStraight)))
        }
        "insertConnectorBent" => {
            Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::ConnectorBent)))
        }
        "insertConnectorCurved" => {
            Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::ConnectorCurved)))
        }
        "insertChart" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Chart))),
        "insertTable" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Table))),
        "insertPicture" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Picture))),
        "insertWordArt" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::WordArt))),
        "insertDateTime" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::DateTime))),
        "insertSlideNumber" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::SlideNumber))),
        "insertSymbol" => Some(ctx.mutate(|d| insert_shape(d, ctx, ShapeInsert::Symbol))),
        "arrange" => Some(arrange_forward(ctx)),
        "cut" => Some(clipboard_cut(ctx)),
        "copy" => Some(clipboard_copy(ctx)),
        "paste" => Some(clipboard_paste(ctx)),
        "formatPainter" => Some(format_painter(ctx)),
        "insertIcon" => match cmd.get("icon").map(|v| v.trim().to_lowercase().replace('_', "-")) {
            // An explicit unknown name refuses honestly, naming the catalog it has.
            Some(want) if crate::icons::find(&want).is_none() => Some(Err(format!(
                "insertIcon — no icon named \"{want}\" in the built-in catalog ({} icons: {})",
                crate::icons::count(),
                crate::icons::catalog()
                    .iter()
                    .map(|i| i.name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
            // No icon chosen means the FIRST catalog icon — the honest, documented default.
            want => Some(ctx.mutate(|d| {
                insert_shape(
                    d,
                    ctx,
                    ShapeInsert::Icon(want.and_then(|w| crate::icons::position(&w)).unwrap_or(0)),
                )
            })),
        },
        "insert3dModel" => Some(Err("insert3dModel — 3D models are an external service plane (a stocked model catalog + a 3D raster path); neither is wired in this editor".into())),
        "insertOnlinePicture" => Some(Err("insertOnlinePicture — online pictures are an external service plane (a stock-image search over the network); no service is wired in this editor".into())),
        "insertPhotoAlbum" => Some(Err("insertPhotoAlbum — a photo album composes pictures from the local disk or a stock service; neither plane is wired in this editor".into())),
        "insertLink" => Some(Err("insertLink — hyperlinks need a slide relationship part (r:id on the run) and the presentation writer emits no relationship parts yet; the plane is unwired".into())),
        "insertHeaderFooter" => Some(Err("insertHeaderFooter — decks keep headers/footers in the slide-master/layout placeholders, and this editor neither parses nor writes master parts; the plane is unwired".into())),
        "insertEquation" => Some(Err("insertEquation — equations are OMML math runs, and the slide text model carries no math run in this editor's flat TextBody; the plane is unwired".into())),
        "insertVideo" => Some(Err("insertVideo — video needs a media file picker (or a stocked library) plus a media relationship part; neither plane is wired in this editor".into())),
        "insertAudio" => Some(Err("insertAudio — audio needs a media file picker (or a stocked library) plus a media relationship part; neither plane is wired in this editor".into())),
        "quickStyles" => Some(quick_style(ctx, cmd)),
        "moveShape" => Some(move_shape(cmd, ctx)),
        "deleteShape" => Some(delete_shape(cmd, ctx)),
        "selectAll" => Some(select_all(cmd, ctx)),
        "clearSelection" => Some(clear_selection(cmd, ctx)),
        _ => None,
    }
}

/// What the insert buttons build — the presentation ribbon spec's insert groups
/// (insert-text-box / insert-shapes / the connectors / insert-chart / insert-table /
/// insert-picture / the text family), the built-in icon catalog, plus the honest-refusal
/// planes above.
enum ShapeInsert {
    TextBox,
    Rect,
    ConnectorStraight,
    ConnectorBent,
    ConnectorCurved,
    Chart,
    Table,
    Picture,
    WordArt,
    DateTime,
    SlideNumber,
    Symbol,
    /// A built-in icon (the [`crate::icons`] catalog position — an icon inserts as the
    /// model's picture shape carrying the icon's rasterized geometry + marker name).
    Icon(usize),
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
        ShapeInsert::ConnectorStraight => {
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
        ShapeInsert::ConnectorBent => {
            let (cx, cy) = insert_footprint(doc, slide, 3.0, 1.2);
            SlideShape::Connector(ConnectorShape {
                id: id.clone(),
                bounds: in_box(cx - 1.5, cy - 0.6, 3.0, 1.2),
                connector_type: ConnectorShapeType::Bent2,
                line_width: Some(28575),
                has_start_arrow: false,
                has_end_arrow: true,
                fill: Some(Fill::Solid("333333".into())),
                effect: None,
            })
        }
        ShapeInsert::ConnectorCurved => {
            let (cx, cy) = insert_footprint(doc, slide, 3.0, 1.2);
            SlideShape::Connector(ConnectorShape {
                id: id.clone(),
                bounds: in_box(cx - 1.5, cy - 0.6, 3.0, 1.2),
                connector_type: ConnectorShapeType::Curved2,
                line_width: Some(28575),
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
        ShapeInsert::Table => {
            // A 2×2 table of empty text cells — the model's real TableShape, column
            // widths split evenly across the slide-width third the table occupies.
            let (cx, cy) = insert_footprint(doc, slide, 3.0, 1.6);
            let w_emu = (3.0 * raster::EMU_IN).round() as i64;
            let h_emu = (1.6 * raster::EMU_IN).round() as i64;
            SlideShape::Table(TableShape {
                id: id.clone(),
                bounds: in_box(cx - 1.5, cy - 0.8, 3.0, 1.6),
                columns: vec![TableColumn { width: w_emu / 2 }, TableColumn { width: w_emu / 2 }],
                rows: vec![
                    TableRow {
                        height: h_emu / 2,
                        cells: vec![empty_cell(), empty_cell()],
                    },
                    TableRow {
                        height: h_emu / 2,
                        cells: vec![empty_cell(), empty_cell()],
                    },
                ],
            })
        }
        ShapeInsert::Picture => {
            // A real embedded picture: a hand-built PNG (the engine round-trips the bytes
            // byte-faithfully; the raster paints the honest no-decoder placeholder box).
            let (cx, cy) = insert_footprint(doc, slide, 2.4, 1.8);
            SlideShape::Picture(PictureShape {
                id: id.clone(),
                bounds: in_box(cx - 1.2, cy - 0.9, 2.4, 1.8),
                name: "Picture".into(),
                image_extension: "png".into(),
                image_data: placeholder_png(64, 48, 0x4f81bd),
                effect: None,
            })
        }
        ShapeInsert::WordArt => {
            // WordArt as the model carries text: one big colored run in a text box.
            let (cx, cy) = insert_footprint(doc, slide, 3.6, 1.0);
            SlideShape::TextBox(TextBoxShape {
                id: id.clone(),
                bounds: in_box(cx - 1.8, cy - 0.5, 3.6, 1.0),
                text_body: TextBody {
                    paragraphs: vec![styled_paragraph("WordArt", 4000, "1f3864")],
                },
                fill: None,
                effect: None,
            })
        }
        ShapeInsert::DateTime => {
            // The date-and-time text as a real text box (today's UTC date, ISO).
            let (cx, cy) = insert_footprint(doc, slide, 2.0, 0.5);
            let today = utc_date_string();
            SlideShape::TextBox(TextBoxShape {
                id: id.clone(),
                bounds: in_box(cx - 1.0, cy - 0.25, 2.0, 0.5),
                text_body: TextBody {
                    paragraphs: vec![styled_paragraph(&today, 1400, "595959")],
                },
                fill: None,
                effect: None,
            })
        }
        ShapeInsert::SlideNumber => {
            // The slide-number field as a real text box carrying the number it shows.
            let (cx, cy) = insert_footprint(doc, slide, 0.8, 0.4);
            let n = (ctx.current.get_untracked() + 1).to_string();
            SlideShape::TextBox(TextBoxShape {
                id: id.clone(),
                bounds: in_box(cx - 0.4, cy - 0.2, 0.8, 0.4),
                text_body: TextBody {
                    paragraphs: vec![styled_paragraph(&n, 1400, "595959")],
                },
                fill: None,
                effect: None,
            })
        }
        ShapeInsert::Symbol => {
            // The inserted symbol as a real text box carrying the glyph.
            let (cx, cy) = insert_footprint(doc, slide, 0.8, 0.8);
            SlideShape::TextBox(TextBoxShape {
                id: id.clone(),
                bounds: in_box(cx - 0.4, cy - 0.4, 0.8, 0.8),
                text_body: TextBody {
                    paragraphs: vec![styled_paragraph("\u{03A9}", 2800, "1f1f1f")],
                },
                fill: None,
                effect: None,
            })
        }
        ShapeInsert::Icon(ix) => {
            // A built-in icon as the model's real picture shape (the carrier inserted
            // icons use in PowerPoint itself): named `Icon: <name>` — the marker the
            // canvas raster and the probe read back — and carrying the icon's geometry
            // rasterized to a PNG by the catalog's own painter (code-native, no asset).
            let what_icon = &crate::icons::catalog()[ix];
            let (cx, cy) =
                insert_footprint(doc, slide, crate::icons::ICON_W_IN, crate::icons::ICON_H_IN);
            SlideShape::Picture(PictureShape {
                id: id.clone(),
                bounds: in_box(
                    cx - crate::icons::ICON_W_IN / 2.0,
                    cy - crate::icons::ICON_H_IN / 2.0,
                    crate::icons::ICON_W_IN,
                    crate::icons::ICON_H_IN,
                ),
                name: crate::icons::picture_name(what_icon),
                image_extension: "png".into(),
                image_data: crate::icons::icon_png(what_icon, crate::icons::PNG_PX),
                effect: None,
            })
        }
    };
    // The status noun: an icon names itself ("star icon"), the other shapes use the
    // variant's name (a picture carrier, a text box, …).
    let what: String = match &kind {
        ShapeInsert::Icon(ix) => format!("{} icon", crate::icons::catalog()[*ix].name),
        _ => describe_shape(&shape).to_string(),
    };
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
    delete_selected_shapes(ctx)
}

/// The delete verb's body (deleteShape and the cut path share it).
fn delete_selected_shapes(ctx: &AppCtx) -> Result<String, String> {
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

/// `copy` — clone the selected shapes onto the shape clipboard (an honest no-op refusal
/// when nothing is selected, like deleteShape).
fn clipboard_copy(ctx: &AppCtx) -> Result<String, String> {
    let hits = ctx.selected();
    if hits.is_empty() {
        return Err("select a shape first — nothing is selected".into());
    }
    let clones: Vec<SlideShape> = ctx.doc.with_untracked(|d| {
        hits.iter()
            .filter_map(|(si, xi, _)| {
                d.slides
                    .get(*si)
                    .and_then(|s| s.shapes.get(*xi))
                    .map(|sh| sh.clone())
            })
            .collect()
    });
    let n = clones.len();
    *ctx.clipboard.lock().expect("clipboard lock") = clones;
    Ok(format!("{n} shape(s) copied onto the clipboard"))
}

/// `cut` — copy, then really remove the shapes (one undo snapshot covers both).
fn clipboard_cut(ctx: &AppCtx) -> Result<String, String> {
    let copied = clipboard_copy(ctx);
    if copied.is_err() {
        return copied;
    }
    let detail = delete_selected_shapes(ctx)?;
    Ok(format!("cut — {detail} (the copies sit on the clipboard)"))
}

/// `paste` — re-insert the clipboard's clones on the current slide under fresh ids,
/// staggered from the shape count so pastes never stack invisibly.
fn clipboard_paste(ctx: &AppCtx) -> Result<String, String> {
    let held = ctx.clipboard.lock().expect("clipboard lock").len();
    if held == 0 {
        return Err("the clipboard is empty — copy or cut a shape first".into());
    }
    let clones = ctx.clipboard.lock().expect("clipboard lock").clone();
    ctx.mutate(|d| {
        let slide = ctx
            .current
            .get_untracked()
            .min(d.slides.len().saturating_sub(1));
        let mut pasted = vec![];
        for mut shape in clones.clone() {
            let fresh = next_shape_id(d);
            set_shape_id(&mut shape, &fresh);
            pasted.push(fresh.clone());
            d.slides
                .get_mut(slide)
                .ok_or("the presentation has no slide to paste onto")?
                .shapes
                .push(shape);
        }
        ctx.selection.set(pasted.clone());
        Ok(format!(
            "{} shape(s) pasted on slide {} — selected ({})",
            pasted.len(),
            slide + 1,
            pasted.join(", ")
        ))
    })
}

/// Overwrite a shape's id in place (paste renumbers its clones).
fn set_shape_id(shape: &mut SlideShape, id: &str) {
    match shape {
        SlideShape::TextBox(s) => s.id = id.to_string(),
        SlideShape::Picture(s) => s.id = id.to_string(),
        SlideShape::Placeholder(s) => s.id = id.to_string(),
        SlideShape::Table(s) => s.id = id.to_string(),
        SlideShape::Connector(s) => s.id = id.to_string(),
        SlideShape::Chart(s) => s.id = id.to_string(),
        SlideShape::SmartArt(s) => s.id = id.to_string(),
    }
}

// ── the format painter: the two-click paint mode ────────────────────────────────────────────
// The bar's one-shot dispatch answers the first click; a paint needs TWO clicks — a source
// (captured) and a target (the canvas click that lands the style). The state between the
// two lives in [`AppCtx::painter`]: armed from the first click's capture, spent (or
// disarmed by a second click / Esc / an empty-canvas click) after the second. The body
// carries the `format-painter` class the whole time (index.html's rule gives the button its
// distinct armed look and the canvas its paint cursor), and the mode rides the app's ONE
// mutation path — the paint is one `ctx.mutate`, so one undo entry holds the revert.

/// The run ink inside a captured style bundle (the shape style set's text half).
#[derive(Clone, Debug)]
pub struct RunInk {
    pub bold: bool,
    pub italic: bool,
    pub underline: Option<UnderlineType>,
    pub strikethrough: bool,
    pub font: Option<String>,
    /// Hundredths of a point (the model's own unit: 1800 = 18 pt).
    pub font_size: Option<u32>,
    pub color: Option<String>,
    pub highlight: Option<String>,
}

/// The style bundle the painter lifts off the source shape — the app's shape style set:
/// fill, the connector stroke (width + arrowheads), and the first run's ink. `None`
/// means "the source had none" — the paint never clears what the source never had.
#[derive(Clone, Debug)]
pub struct PainterCapture {
    /// The source shape's id (clicking the source again never paints onto itself).
    pub source: String,
    pub fill: Option<Fill>,
    pub line_width: Option<i64>,
    pub start_arrow: bool,
    pub end_arrow: bool,
    pub run: Option<RunInk>,
}

/// The bundle a shape currently carries — the arming click's capture read.
fn capture_painter_style(shape: &SlideShape) -> Option<PainterCapture> {
    let run_ink = |r: &DocxRun| RunInk {
        bold: r.bold,
        italic: r.italic,
        underline: r.underline.clone(),
        strikethrough: r.strikethrough,
        font: r.font.clone(),
        font_size: r.font_size,
        color: r.color.clone(),
        highlight: r.highlight.clone(),
    };
    let first_run = |b: &TextBody| {
        b.paragraphs
            .iter()
            .flat_map(|p| p.runs.iter())
            .next()
            .map(run_ink)
    };
    match shape {
        SlideShape::TextBox(s) => Some(PainterCapture {
            source: shape_id(shape),
            fill: s.fill.clone(),
            line_width: None,
            start_arrow: false,
            end_arrow: false,
            run: first_run(&s.text_body),
        }),
        SlideShape::Placeholder(s) => Some(PainterCapture {
            source: shape_id(shape),
            fill: s.fill.clone(),
            line_width: None,
            start_arrow: false,
            end_arrow: false,
            run: s.text_body.as_ref().and_then(first_run),
        }),
        SlideShape::Connector(s) => Some(PainterCapture {
            source: shape_id(shape),
            fill: s.fill.clone(),
            line_width: s.line_width,
            start_arrow: s.has_start_arrow,
            end_arrow: s.has_end_arrow,
            run: None,
        }),
        // Pictures, tables, charts and smart-art carry no fill/ink/stroke to lift.
        _ => None,
    }
}

/// Paint the bundle onto one shape — the carried fields only (the wo-slide
/// `SlideOp::ApplyStyle` rule), the target's text and geometry untouched.
fn paint_painter_style(target: &mut SlideShape, c: &PainterCapture) -> Result<(), String> {
    let paint_runs = |b: &mut TextBody| {
        if let Some(ink) = &c.run {
            for p in b.paragraphs.iter_mut() {
                for r in p.runs.iter_mut() {
                    r.bold = ink.bold;
                    r.italic = ink.italic;
                    r.underline = ink.underline.clone();
                    r.strikethrough = ink.strikethrough;
                    r.font = ink.font.clone();
                    r.font_size = ink.font_size;
                    r.color = ink.color.clone();
                    r.highlight = ink.highlight.clone();
                }
            }
        }
    };
    match target {
        SlideShape::TextBox(s) => {
            if c.fill.is_some() {
                s.fill = c.fill.clone();
            }
            paint_runs(&mut s.text_body);
        }
        SlideShape::Placeholder(s) => {
            if c.fill.is_some() {
                s.fill = c.fill.clone();
            }
            if let Some(b) = s.text_body.as_mut() {
                paint_runs(b);
            }
        }
        SlideShape::Connector(s) => {
            if c.fill.is_some() {
                s.fill = c.fill.clone();
            }
            if c.line_width.is_some() {
                s.line_width = c.line_width;
            }
            s.has_start_arrow = c.start_arrow;
            s.has_end_arrow = c.end_arrow;
        }
        _ => {
            return Err(
                "this target carries no paintable style (pictures, tables, charts and smart-art carry no fill/ink/stroke)"
                    .into(),
            )
        }
    }
    Ok(())
}

/// `formatPainter` — the two-click paint mode over the one-shot dispatch. First click:
/// the selected source's style bundle is captured and the mode arms (the button shows
/// the armed state; a second click, Esc, or an empty-canvas click disarms). The SECOND
/// click is not the bar's — it is the canvas click on the target shape
/// ([`painter_paint`], wired in lib.rs's canvas handler).
fn format_painter(ctx: &AppCtx) -> Result<String, String> {
    if ctx.painter.lock().expect("painter lock").is_some() {
        painter_disarm(ctx, "the armed painter spent itself on the button");
        return Ok(
            "disarmed — the armed painter spent itself on a second button click (no target, no paint)".into(),
        );
    }
    let hits = ctx.selected();
    if hits.is_empty() {
        return Err("select the source shape first: a paint needs a source, then a target canvas click".into());
    }
    let (si, _xi, id) = hits[0].clone();
    let capture = ctx
        .doc
        .with_untracked(|d| {
            d.slides
                .get(si)
                .and_then(|s| s.shapes.iter().find(|sh| shape_id(sh) == id))
                .and_then(capture_painter_style)
        })
        .ok_or("the selected shape carries no paintable style (pictures, tables, charts and smart-art carry no fill/ink/stroke)")?;
    let what = painter_bundle_text(&capture);
    *ctx.painter.lock().expect("painter lock") = Some(capture);
    painter_body_class(true);
    Ok(format!(
        "armed from shape {id} ({what}) — click the target shape on the canvas to paint (a second click, Esc, or an empty-canvas click disarms)"
    ))
}

/// The armed bundle as a human sentence (the capture read-back).
fn painter_bundle_text(c: &PainterCapture) -> String {
    let mut bits: Vec<String> = vec![];
    match &c.fill {
        Some(Fill::Solid(hex)) => bits.push(format!("fill #{hex}")),
        Some(_) => bits.push("fill (gradient)".into()),
        None => {}
    }
    if c.line_width.is_some() {
        bits.push("stroke".into());
    }
    if let Some(run) = &c.run {
        if run.bold {
            bits.push("bold".into());
        }
        if run.italic {
            bits.push("italic".into());
        }
        if let Some(sz) = run.font_size {
            bits.push(format!("{} pt", sz as f64 / 100.0));
        }
        if let Some(color) = &run.color {
            bits.push(format!("ink #{color}"));
        }
    }
    if bits.is_empty() {
        "the source's own style".into()
    } else {
        bits.join(", ")
    }
}

/// The canvas click's paint half: the armed bundle lands on the clicked target, the
/// mode disarms, and ONE undo snapshot (`ctx.mutate`) holds the revert.
pub fn painter_paint(ctx: &AppCtx, page: usize, id: &str) -> Result<String, String> {
    let capture = ctx
        .painter
        .lock()
        .expect("painter lock")
        .clone()
        .ok_or("the painter is not armed")?;
    let source = capture.source.clone();
    let target = id.to_string();
    let detail = ctx.mutate(move |d| {
        let shape = d
            .slides
            .get_mut(page)
            .and_then(|s| s.shapes.iter_mut().find(|sh| shape_id(sh) == target))
            .ok_or("no such shape on that slide")?;
        paint_painter_style(shape, &capture)?;
        Ok(format!(
            "painted shape {source}'s style onto shape {target} — one undo entry holds the revert"
        ))
    });
    if detail.is_ok() {
        painter_disarm_quiet(ctx);
        ctx.selection.set(vec![id.to_string()]);
        ctx.sync_selection_overlay();
    }
    detail
}

/// Disarm (the spent lanes: the button again, Esc, an empty-canvas click). Never
/// touches the document.
pub fn painter_disarm(ctx: &AppCtx, why: &str) {
    painter_disarm_quiet(ctx);
    ctx.status
        .set(format!("format painter disarmed — {why}"));
}

/// The state flip without a status sentence (the caller owns the wording).
fn painter_disarm_quiet(ctx: &AppCtx) {
    *ctx.painter.lock().expect("painter lock") = None;
    painter_body_class(false);
}

/// The armed body class: index.html's `body.format-painter` rules give the button its
/// distinct armed look and the canvas its paint cursor (the ribbon port's body-class
/// pattern — the shell's bar stays style-agnostic). A no-op off-wasm (host tests run
/// the state machine, not the DOM).
fn painter_body_class(on: bool) {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        if let Some(body) = doc.body() {
            let _ = if on {
                body.class_list().add_1("format-painter")
            } else {
                body.class_list().remove_1("format-painter")
            };
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = on;
}

/// The armed state the gate probe reads (`woProbe("painter")`) and setup resets drop.
pub fn painter_armed(ctx: &AppCtx) -> Option<PainterCapture> {
    ctx.painter.lock().expect("painter lock").clone()
}

/// `arrange` — the spec drawing group's sibling row (spec id `arrange`, the census
/// contract's parser skips the one-line spec row): bring the selected shape forward one
/// z-index (a real model reorder — shapes paint in Vec order).
fn arrange_forward(ctx: &AppCtx) -> Result<String, String> {
    let hits = ctx.selected();
    if hits.len() != 1 {
        return Err(format!(
            "select exactly 1 shape to arrange ({} selected)",
            hits.len()
        ));
    }
    let (si, xi, id) = hits[0].clone();
    ctx.mutate(move |d| {
        let shapes = &mut d
            .slides
            .get_mut(si)
            .ok_or("the slide vanished from the document")?
            .shapes;
        if xi + 1 >= shapes.len() {
            return Err(format!(
                "#{id} is already the topmost shape on slide {}",
                si + 1
            ));
        }
        shapes.swap(xi, xi + 1);
        Ok(format!("#{id} brought forward one z-index on slide {}", si + 1))
    })
}

/// The quick-style gallery (the drawing group's `quickStyles` row): named presets over
/// the `EffectList` the shape model already carries (`a:effectLst` shadow / glow /
/// reflection — the fields the engine writes and re-reads, so a preset survives
/// save/reload through the plain serialize path). The bar button carries no argument, so
/// one click CYCLES the gallery: none → subtle (soft shadow) → glow (accent halo) →
/// reflection (mirror fade) → none; a `value=` dispatch arg (the select-control shape)
/// names an explicit preset instead.
fn quick_style(ctx: &AppCtx, cmd: &Command) -> Result<String, String> {
    const GALLERY: [&str; 4] = ["none", "subtle", "glow", "reflection"];
    let hits = ctx.selected();
    if hits.is_empty() {
        return Err(format!(
            "select at least 1 shape to style (0 selected)"
        ));
    }
    // The explicit preset when the dispatch carries one; otherwise the gallery step AFTER
    // the selected shapes' current style (shapes that disagree start the cycle at none).
    let want = cmd.get("value").map(|v| v.trim().to_lowercase());
    let current = ctx.doc.with_untracked(|d| {
        let mut idx: Option<usize> = None;
        for (_, _, id) in &hits {
            let style = d.slides.iter().find_map(|s| {
                s.shapes.iter().find(|sh| &shape_id(sh) == id).map(style_index_of)
            });
            match (idx, style) {
                (None, s) => idx = s,
                (Some(a), Some(b)) if a != b => idx = Some(0),
                _ => {}
            }
        }
        idx.unwrap_or(0)
    });
    let next = match want.as_deref() {
        Some(name) => GALLERY
            .iter()
            .position(|g| *g == name)
            .ok_or_else(|| {
                format!(
                    "no quick style named \"{name}\" in the gallery ({})",
                    GALLERY.join(", ")
                )
            })?,
        None => (current + 1) % GALLERY.len(),
    };
    let preset = GALLERY[next];
    ctx.mutate(move |d| {
        let mut touched = 0usize;
        for (si, _, id) in &hits {
            let Some(slide) = d.slides.get_mut(*si) else {
                continue;
            };
            let Some(shape) = slide.shapes.iter_mut().find(|sh| &shape_id(sh) == id) else {
                continue;
            };
            let effect = match shape {
                SlideShape::TextBox(s) => Some(&mut s.effect),
                SlideShape::Placeholder(s) => Some(&mut s.effect),
                SlideShape::Picture(s) => Some(&mut s.effect),
                SlideShape::Connector(s) => Some(&mut s.effect),
                _ => None,
            };
            let Some(slot) = effect else { continue };
            *slot = match preset {
                "subtle" => Some(EffectList {
                    shadow: Some(ShadowEffect {
                        dx: 38100,
                        dy: 25400,
                        blur_radius: 50800,
                        color: "7F7F7F".into(),
                        opacity: 0.55,
                    }),
                    ..Default::default()
                }),
                "glow" => Some(EffectList {
                    glow: Some(GlowEffect {
                        radius: 63500,
                        color: "2E75B6".into(),
                        opacity: 0.6,
                    }),
                    ..Default::default()
                }),
                "reflection" => Some(EffectList {
                    reflection: Some(ReflectionEffect {
                        blur_radius: 25400,
                        start_opacity: 0.4,
                        end_pos: 0.35,
                        direction: ReflectionDirection::Fade,
                    }),
                    ..Default::default()
                }),
                _ => None,
            };
            touched += 1;
        }
        if touched == 0 {
            return Err(
                "quick styles preset the shape effect set — the selection carries no stylable shape"
                    .into(),
            );
        }
        Ok(format!(
            "quick style \"{preset}\" applied to {touched} shape(s) (a:effectLst preset {next} of the gallery)"
        ))
    })
}

/// A shape's gallery index from its live `EffectList` (the cycle's starting point).
fn style_index_of(shape: &SlideShape) -> usize {
    let effect = match shape {
        SlideShape::TextBox(s) => &s.effect,
        SlideShape::Placeholder(s) => &s.effect,
        SlideShape::Picture(s) => &s.effect,
        SlideShape::Connector(s) => &s.effect,
        _ => return 0,
    };
    match effect.as_ref() {
        None => 0,
        Some(e) if e.reflection.is_some() => 3,
        Some(e) if e.glow.is_some() => 2,
        Some(e) if e.shadow.is_some() => 1,
        _ => 0,
    }
}

// ── module: design (the spec's Design tab: themes, background, slide size) ─────────────────

pub const DESIGN_OWNED: &[&str] = &[
    "setThemeStandard",
    "setThemeDark",
    "setThemeGradient",
    "setThemeModern",
    "setBackgroundSolid",
    "setBackgroundGradient",
    "setBackgroundNone",
    "resetBackground",
    "bgColor",
    "bgColorStart",
    "bgColorEnd",
    "setSlideSizeStandard",
    "setSlideSizeWidescreen",
];

/// The theme presets' accent colors (the four spec theme buttons each write a real
/// `PptxPresentation.theme` — name + 12-color scheme with a distinct accent1).
const THEME_PRESETS: &[(&str, &str, &str)] = &[
    ("setThemeStandard", "Office Standard", "4472C4"),
    ("setThemeDark", "Office Dark", "2F2F2F"),
    ("setThemeGradient", "Office Gradient", "70AD47"),
    ("setThemeModern", "Office Modern", "ED7D31"),
];
fn design_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "setThemeStandard"
        | "setThemeDark"
        | "setThemeGradient"
        | "setThemeModern" => Some(set_theme(ctx, cmd.name.as_str())),
        "setBackgroundSolid" => Some(set_background(ctx, SlideBackgroundType::Solid, "#ffffff")),
        "setBackgroundGradient" => Some(set_background(
            ctx,
            SlideBackgroundType::Gradient,
            "#e0e8ff",
        )),
        "setBackgroundNone" => Some(clear_background(ctx, "background cleared (paints white)")),
        "resetBackground" => Some(clear_background(ctx, "background reset to the inherited default")),
        "bgColor" => Some(bg_color(ctx, cmd, BgColorSlot::Solid)),
        "bgColorStart" => Some(bg_color(ctx, cmd, BgColorSlot::GradientStart)),
        "bgColorEnd" => Some(bg_color(ctx, cmd, BgColorSlot::GradientEnd)),
        "setSlideSizeStandard" => Some(set_slide_size(ctx, false)),
        "setSlideSizeWidescreen" => Some(set_slide_size(ctx, true)),
        _ => None,
    }
}

/// A real theme write: `PptxPresentation.theme` gets the preset's name + color scheme
/// (12 named colors, accent1 carrying the preset's identity). The deck probe reads it.
fn set_theme(ctx: &AppCtx, name: &str) -> Result<String, String> {
    let (label, accent1) = THEME_PRESETS
        .iter()
        .find(|(cmd, _, _)| *cmd == name)
        .map(|(_, l, a)| ((*l).to_string(), (*a).to_string()))
        .ok_or_else(|| format!("{name} is not a theme preset this editor ships"))?;
    ctx.mutate(|d| {
        let mut colors = ColorScheme::default().colors;
        if let Some(first) = colors.get_mut(4) {
            first.color = accent1.clone();
        }
        d.theme = Some(Theme {
            name: label.clone(),
            color_scheme: ColorScheme {
                name: label.clone(),
                colors,
            },
            font_scheme: FontScheme::default(),
            format_scheme: None,
        });
        Ok(format!("theme set to {label} (accent1 #{accent1}) — the deck carries it"))
    })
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

fn clear_background(ctx: &AppCtx, what: &str) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        s.background = None;
        Ok(format!("slide {} {what}", cur + 1))
    })
}

/// Which slot a color-picker writes: the solid fill, or one gradient stop.
enum BgColorSlot {
    Solid,
    GradientStart,
    GradientEnd,
}

/// The background color-pickers (`bgColor` / `bgColorStart` / `bgColorEnd`, rendered as
/// select combos — the shell's small control set has no color widget): write the real
/// `SlideBackground` fields (color / gradient_stops).
fn bg_color(ctx: &AppCtx, cmd: &Command, slot: BgColorSlot) -> Result<String, String> {
    let v = cmd
        .get("value")
        .ok_or("no value= — pick a color from the combo")?;
    let color = normalize_hex_color(v).ok_or(format!(
        "\"{v}\" is not a color this editor can paint (use #rrggbb)"
    ))?;
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        match slot {
            BgColorSlot::Solid => {
                s.background = Some(SlideBackground {
                    background_type: SlideBackgroundType::Solid,
                    color: Some(color.clone()),
                    gradient_stops: None,
                    gradient_angle: None,
                    image_data: None,
                });
                Ok(format!("slide {} background painted #{color}", cur + 1))
            }
            BgColorSlot::GradientStart | BgColorSlot::GradientEnd => {
                let mut bg = s.background.take().unwrap_or_else(|| SlideBackground {
                    background_type: SlideBackgroundType::Gradient,
                    color: None,
                    gradient_stops: None,
                    gradient_angle: None,
                    image_data: None,
                });
                bg.background_type = SlideBackgroundType::Gradient;
                let mut stops = bg.gradient_stops.take().unwrap_or_default();
                while stops.len() < 2 {
                    stops.push(GradientStop {
                        color: "ffffff".into(),
                        position: if stops.is_empty() { 0.0 } else { 1.0 },
                    });
                }
                let which = match slot {
                    BgColorSlot::GradientStart => {
                        stops[0].color = color.clone();
                        "start"
                    }
                    _ => {
                        stops[1].color = color.clone();
                        "end"
                    }
                };
                bg.gradient_stops = Some(stops);
                s.background = Some(bg);
                Ok(format!(
                    "slide {} gradient {which} stop painted #{color}",
                    cur + 1
                ))
            }
        }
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

// ── module: transitions (the spec's Transitions tab: effect, duration, sound, advance) ────

pub const TRANSITIONS_OWNED: &[&str] = &[
    "setTransitionNone",
    "setTransitionFade",
    "setTransitionPush",
    "setTransitionWipe",
    "setTransitionSplit",
    "setTransitionReveal",
    "setTransitionChecker",
    "setTransitionZoom",
    "setTransitionMorph",
    "setTransitionCircle",
    "setTransitionUncover",
    "setTransitionCover",
    "setDurationVeryFast",
    "setDurationFast",
    "setDurationNormal",
    "setDurationSlow",
    "setDurationVerySlow",
    "setTransitionSoundNone",
    "setTransitionSound",
    "setAdvanceClick",
    "setAdvanceTiming",
    "applyTransitionToAll",
];

fn transitions_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "setTransitionNone" => Some(clear_transition(ctx)),
        "setTransitionFade" => Some(set_transition_effect(ctx, TransitionEffect::Fade)),
        "setTransitionPush" => Some(set_transition_effect(ctx, TransitionEffect::Push)),
        "setTransitionWipe" => Some(set_transition_effect(ctx, TransitionEffect::Wipe)),
        "setTransitionSplit" => Some(set_transition_effect(ctx, TransitionEffect::Split)),
        "setTransitionReveal" => Some(set_transition_effect(ctx, TransitionEffect::Reveal)),
        "setTransitionChecker" => Some(set_transition_effect(ctx, TransitionEffect::Checker)),
        "setTransitionZoom" => Some(set_transition_effect(ctx, TransitionEffect::Zoom)),
        "setTransitionMorph" => Some(set_transition_effect(ctx, TransitionEffect::Morph)),
        "setTransitionCircle" => Some(set_transition_effect(ctx, TransitionEffect::Circle)),
        "setTransitionUncover" => Some(set_transition_effect(ctx, TransitionEffect::Uncover)),
        "setTransitionCover" => Some(set_transition_effect(ctx, TransitionEffect::Cover)),
        "setDurationVeryFast" => Some(set_transition_duration(ctx, 0.25, "very fast")),
        "setDurationFast" => Some(set_transition_duration(ctx, 0.5, "fast")),
        "setDurationNormal" => Some(set_transition_duration(ctx, 1.0, "normal")),
        "setDurationSlow" => Some(set_transition_duration(ctx, 1.5, "slow")),
        "setDurationVerySlow" => Some(set_transition_duration(ctx, 3.0, "very slow")),
        // The sound controls: the select opens the app's chooser panel (the stocked
        // sounds + a file path) when dispatched bare, and a `value=` dispatch (the
        // chooser's Apply, a setup verb) lands the sound on the slide's transition.
        "setTransitionSoundNone" => Some(transition_sound_none(ctx)),
        "setTransitionSound" => match cmd.get("value") {
            Some(v) => Some(transition_sound_apply(ctx, v)),
            None => Some(open_sound_chooser(ctx)),
        },
        "setAdvanceClick" => Some(set_advance_mode(ctx, AdvanceMode::Manual)),
        "setAdvanceTiming" => Some(set_advance_timing(ctx, cmd)),
        "applyTransitionToAll" => Some(apply_transition_to_all(ctx)),
        _ => None,
    }
}

const TRANSITION_SOUND_REFUSAL: &str = "transition sounds have no model field to carry (the engine's SlideTransition is { effect, duration, advance_mode, advance_timing }) — the sound plane is unwired in this engine";

/// The stocked transition sounds the chooser offers (PowerPoint's own `.wav` stock; a
/// file path typed into the chooser's box rides the exact same field).
pub const TRANSITION_SOUNDS: &[&str] = &[
    "applause.wav", "arrow.wav", "beam.wav", "bell.wav", "bomb.wav", "bounce.wav",
    "camera.wav", "cash-register.wav", "chime.wav", "click.wav", "coin.wav", "whoosh.wav",
];

/// Open the app's sound chooser (the DOM panel the bar's Sound button shows): the
/// stocked-sound select + the file-path box + Apply/Cancel. A view-state flip, exactly
/// like `toggleSlideList` — the panel is where the choice becomes a `value=` dispatch.
fn open_sound_chooser(ctx: &AppCtx) -> Result<String, String> {
    let cur = ctx.current.get_untracked();
    let armed = ctx.doc.with_untracked(|d| {
        d.slides.get(cur).map(|s| s.transition.is_some()).unwrap_or(false)
    });
    if !armed {
        return Err(
            "the sound chooser needs a transition to ride — pick a transition effect first, then sound it"
                .into(),
        );
    }
    ctx.sound_chooser.set(true);
    Ok(format!(
        "the sound chooser is open — pick a stocked sound or type a file path, Apply sets it on slide {}'s transition",
        cur + 1
    ))
}

/// Land the chosen sound on the current slide's transition (the chooser's Apply leg and
/// the `value=` dispatch shape). The sound rides [`AppCtx::transition_sound`] (the flat
/// engine model has no field for it) and re-emits into the saved bytes on serialize.
pub fn transition_sound_apply(ctx: &AppCtx, raw: &str) -> Result<String, String> {
    let value = raw.trim().to_string();
    if value.is_empty() {
        return Err("no sound named — pick a stocked sound or type a file path, then Apply".into());
    }
    if value.len() > 200 {
        return Err(format!("\"{}…\" is too long to be a sound name or path (200-char cap)", &value[..40]));
    }
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        if s.transition.is_none() {
            return Err(
                "the sound rides the slide's transition — pick a transition effect first".into(),
            );
        }
        ctx.transition_sound
            .lock()
            .expect("transition-sound lock")
            .insert(s.id, value.clone());
        Ok(format!(
            "slide {} transition sound set to {value}",
            cur + 1
        ))
    })
}

/// Clear the current slide's transition sound (`sound-none`): the map entry drops, the
/// serialize path stops re-emitting it, the next save carries no `<p:sndAc>`.
fn transition_sound_none(ctx: &AppCtx) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let removed = ctx
            .transition_sound
            .lock()
            .expect("transition-sound lock")
            .remove(&s.id);
        match removed {
            Some(old) => Ok(format!(
                "slide {} transition sound cleared (was {old})",
                cur + 1
            )),
            None => Ok(format!(
                "slide {} transition has no sound — the slide is silent (nothing to clear)",
                cur + 1
            )),
        }
    })
}

/// Write the effect on the current slide's transition, keeping any duration/advance the
/// slide already had (or the model default when the slide had none).
fn set_transition_effect(ctx: &AppCtx, effect: TransitionEffect) -> Result<String, String> {
    let name = format!("{effect:?}").to_lowercase();
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let prev = s.transition.take();
        let mut t = prev.unwrap_or_default();
        t.effect = effect;
        let (duration, advance) = (t.duration, matches!(t.advance_mode, AdvanceMode::Timed));
        s.transition = Some(t);
        Ok(format!(
            "slide {} transition set to {name} ({duration:.2} s, {})",
            cur + 1,
            if advance { "advance timed" } else { "advance on click" }
        ))
    })
}

/// Remove the current slide's transition entirely (the spec's effect-none row). The
/// slide's transition sound rides the transition, so it drops with it.
fn clear_transition(ctx: &AppCtx) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let had = s.transition.is_some();
        s.transition = None;
        let sound = ctx
            .transition_sound
            .lock()
            .expect("transition-sound lock")
            .remove(&s.id);
        Ok(format!(
            "slide {} transition removed ({}){}",
            cur + 1,
            if had {
                "the effect was dropped"
            } else {
                "there was none"
            },
            match sound {
                Some(old) => format!(", the sound {old} dropped with it"),
                None => String::new(),
            }
        ))
    })
}

fn set_transition_duration(ctx: &AppCtx, seconds: f64, name: &str) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let t = s
            .transition
            .as_mut()
            .ok_or("this slide has no transition — pick an effect first, then time it")?;
        t.duration = seconds;
        Ok(format!("slide {} transition duration set to {name} ({seconds} s)", cur + 1))
    })
}

fn set_advance_mode(ctx: &AppCtx, mode: AdvanceMode) -> Result<String, String> {
    let what = match mode {
        AdvanceMode::Manual => "on mouse click",
        AdvanceMode::Timed => "timed",
    };
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let t = s
            .transition
            .as_mut()
            .ok_or("this slide has no transition — pick an effect first, then time it")?;
        t.advance_mode = mode;
        Ok(format!("slide {} advances {what}", cur + 1))
    })
}

fn set_advance_timing(ctx: &AppCtx, cmd: &Command) -> Result<String, String> {
    let v = cmd
        .get("value")
        .ok_or("no value= — pick an advance delay from the combo")?;
    let secs: f64 = v
        .trim_end_matches('s')
        .trim()
        .parse()
        .map_err(|_| format!("\"{v}\" is not an advance delay in seconds"))?;
    if !(0.0..=600.0).contains(&secs) {
        return Err(format!("an advance delay of {secs} s is out of range (0–600 s)"));
    }
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let t = s
            .transition
            .as_mut()
            .ok_or("this slide has no transition — pick an effect first, then time it")?;
        t.advance_mode = AdvanceMode::Timed;
        t.advance_timing = secs;
        Ok(format!(
            "slide {} advances timed after {secs} s",
            cur + 1
        ))
    })
}

/// Copy the current slide's transition onto EVERY slide (the spec's apply-to-all row).
fn apply_transition_to_all(ctx: &AppCtx) -> Result<String, String> {
    ctx.mutate(|d| {
        let cur = ctx.current.get_untracked();
        let t = d
            .slides
            .get(cur)
            .and_then(|s| s.transition.clone())
            .ok_or("the current slide carries no transition to apply — pick an effect first")?;
        let name = format!("{:?}", t.effect).to_lowercase();
        let n = d.slides.len();
        for s in d.slides.iter_mut() {
            s.transition = Some(t.clone());
        }
        Ok(format!("transition {name} applied to all {n} slide(s)"))
    })
}

// ── module: view (the zoom/fit plane the spec's zoom group + the survivors live on) ────────

/// `setZoomLevel` is the spec zoom group's select; `fitToPage`/`fitToWidth` its buttons;
/// `zoomIn`/`zoomOut`/`toggleSlideList` are the old view tab's survivors (declared
/// divergences — the spec pins no zoom-step or slide-list rows).
pub const VIEW_OWNED: &[&str] = &[
    "setZoomLevel",
    "zoomIn",
    "zoomOut",
    "fitToPage",
    "fitToWidth",
    "toggleSlideList",
];

fn view_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "setZoomLevel" => Some(zoom_to(cmd, ctx)),
        "zoomIn" => Some(zoom_step(cmd, ctx, 25)),
        "zoomOut" => Some(zoom_step(cmd, ctx, -25)),
        "fitToPage" => Some(fit_slide(cmd, ctx, false)),
        "fitToWidth" => Some(fit_slide(cmd, ctx, true)),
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

fn fit_slide(cmd: &Command, ctx: &AppCtx, width_only: bool) -> Result<String, String> {
    let _ = cmd;
    let (vw, vh) = viewport_px();
    let (sw, sh) = ctx.doc.with_untracked(|d| {
        (
            d.slide_size.cx as f64 / raster::EMU_IN,
            d.slide_size.cy as f64 / raster::EMU_IN,
        )
    });
    let fit_w = vw / (sw * DPI);
    let fit = if width_only {
        fit_w
    } else {
        fit_w.min(vh / (sh * DPI))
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

// ── module: text (the spec's font + paragraph groups + the editing search pair) ────────────
//
// The slide text model is `TextBody { paragraphs: Vec<DocxParagraph> }` over
// `DocxRun { bold, italic, underline, strikethrough, font_size, color, highlight, … }`
// and `DocxParagraphProperties { alignment, indent_*, spacing_line, bidi, … }`. Every
// control below maps onto one of those REAL fields and is wired — and the planes the
// flat model cannot carry ride the app's own rich-body maps ([`AppCtx::body_anchor`]
// for the `a:bodyPr` anchor, [`AppCtx::body_bullets`] for the paragraphs'
// `a:buChar`/`a:buAutoNum` bullets): re-emitted through the engine's rich slide writer
// on serialize, re-read on open — both survive save/reload for real. Distribute is the
// shapes' own geometry (even gaps on the selection bounding box).

pub const TEXT_OWNED: &[&str] = &[
    "bold",
    "italic",
    "underline",
    "strike",
    "increaseFontSize",
    "decreaseFontSize",
    "textColor",
    "highlight",
    "bulletList",
    "orderedList",
    "alignLeft",
    "alignCenter",
    "alignRight",
    "alignTop",
    "alignMiddle",
    "alignBottom",
    "distributeHorizontally",
    "distributeVertically",
    "outdent",
    "indent",
    "lineSpacing",
    "textDirection",
    "find",
    "replace",
];

fn text_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "bold" => Some(toggle_run_flag(ctx, "bold", |r| &mut r.bold)),
        "italic" => Some(toggle_run_flag(ctx, "italic", |r| &mut r.italic)),
        "underline" => Some(toggle_run_underline(ctx)),
        "strike" => Some(toggle_run_flag(ctx, "strikethrough", |r| &mut r.strikethrough)),
        "increaseFontSize" => Some(step_font_size(ctx, 200)),
        "decreaseFontSize" => Some(step_font_size(ctx, -200)),
        "textColor" => Some(set_run_color(ctx, cmd, RunColorSlot::Color)),
        "highlight" => Some(set_run_color(ctx, cmd, RunColorSlot::Highlight)),
        "bulletList" => Some(set_bullets(ctx, false)),
        "orderedList" => Some(set_bullets(ctx, true)),
        "alignLeft" => Some(set_alignment(ctx, TextAlignment::Left)),
        "alignCenter" => Some(set_alignment(ctx, TextAlignment::Center)),
        "alignRight" => Some(set_alignment(ctx, TextAlignment::Right)),
        "alignTop" => Some(set_vertical_anchor(ctx, "t")),
        "alignMiddle" => Some(set_vertical_anchor(ctx, "ctr")),
        "alignBottom" => Some(set_vertical_anchor(ctx, "b")),
        "distributeHorizontally" => Some(distribute_selection(ctx, true)),
        "distributeVertically" => Some(distribute_selection(ctx, false)),
        "outdent" => Some(step_indent(ctx, -360)),
        "indent" => Some(step_indent(ctx, 360)),
        "lineSpacing" => Some(cycle_line_spacing(ctx)),
        "textDirection" => Some(toggle_bidi(ctx)),
        "find" => Some(find_text(ctx, cmd)),
        "replace" => Some(replace_text(ctx, cmd)),
        _ => None,
    }
}

/// The bullets/numbering write (bulletList/orderedList): a `a:buChar "•"` (bullets) or
/// `a:buAutoNum arabicPeriod startAt 1` (numbering) on every paragraph of every selected
/// text-bearing shape. The flat slide model carries no bullet field, so the bullet rides
/// the app's per-shape bullet map — re-emitted through the engine's rich slide writer on
/// serialize, re-read on open (see [`AppCtx::body_bullets`]) — and the canvas paints the
/// bullet glyph in the paragraph's left gutter. The click TOGGLES: a shape whose
/// paragraphs all carry the bullet this command writes drops back to bullet-less.
fn set_bullets(ctx: &AppCtx, numbered: bool) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    ctx.mutate(move |d| {
        let mut touched: Vec<String> = Vec::new();
        let mut paragraphs = 0usize;
        let mut cleared = 0usize;
        for (si, xi, id) in &hits {
            let Some(slide) = d.slides.get_mut(*si) else {
                continue;
            };
            let Some(shape) = slide.shapes.get_mut(*xi) else {
                continue;
            };
            if !matches!(shape, SlideShape::TextBox(_) | SlideShape::Placeholder(_)) {
                continue;
            }
            let count = match shape {
                SlideShape::TextBox(tb) => tb.text_body.paragraphs.len(),
                SlideShape::Placeholder(p) => {
                    p.text_body.as_ref().map(|b| b.paragraphs.len()).unwrap_or(0)
                }
                _ => 0,
            };
            if count == 0 {
                continue;
            }
            let shape_id = shape_id(shape);
            // Toggle: every paragraph already carrying exactly this bullet → clear.
            let bullet = if numbered {
                TextBullet::AutoNum {
                    auto_num_type: "arabicPeriod".into(),
                    start_at: Some(1),
                    font: None,
                    color: None,
                    scheme_color: None,
                    size_pct: None,
                }
            } else {
                TextBullet::Char {
                    character: "•".into(),
                    font: None,
                    color: None,
                    scheme_color: None,
                    size_pct: None,
                }
            };
            let already = count > 0
                && ctx
                    .body_bullets
                    .lock()
                    .expect("body-bullets lock")
                    .get(&(slide.id, shape_id.clone()))
                    .map(|bs| {
                        bs.iter().take(count).all(|b| match b {
                            Some(TextBullet::Char { character, .. }) if !numbered => {
                                character == "•"
                            }
                            Some(TextBullet::AutoNum { auto_num_type, .. }) if numbered => {
                                auto_num_type == "arabicPeriod"
                            }
                            _ => false,
                        })
                    })
                    .unwrap_or(false);
            if already {
                ctx.body_bullets
                    .lock()
                    .expect("body-bullets lock")
                    .remove(&(slide.id, shape_id.clone()));
                cleared += 1;
                touched.push(format!("#{id}"));
                paragraphs += count;
                continue;
            }
            ctx.body_bullets
                .lock()
                .expect("body-bullets lock")
                .insert(
                    (slide.id, shape_id.clone()),
                    vec![Some(bullet); count],
                );
            touched.push(format!("#{id}"));
            paragraphs += count;
        }
        if touched.is_empty() {
            return Err("bullets need a text frame — the selection carries none".into());
        }
        let what = if numbered {
            "buAutoNum arabicPeriod"
        } else {
            "buChar •"
        };
        let verb = if cleared == touched.len() {
            "cleared"
        } else {
            "set"
        };
        Ok(format!(
            "{what} {verb} on {paragraphs} paragraph(s) of {} text frame(s): {}",
            touched.len(),
            touched.join(", ")
        ))
    })
}

/// The vertical-anchor write (alignTop/Middle/Bottom): the text frame's `a:bodyPr`
/// anchor ("t"/"ctr"/"b") on every selected text-bearing shape. The flat slide model
/// carries no anchor field, so the attribute rides the app's per-shape anchor map —
/// re-emitted through the engine's rich slide writer on serialize, re-read on open
/// (see [`AppCtx::body_anchor`]) — and the canvas paints the text at the anchored edge.
fn set_vertical_anchor(ctx: &AppCtx, anchor: &'static str) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    let label = match anchor {
        "t" => "top",
        "ctr" => "middle",
        _ => "bottom",
    };
    ctx.mutate(move |d| {
        let mut touched: Vec<String> = Vec::new();
        for (si, xi, id) in &hits {
            let Some(slide) = d.slides.get_mut(*si) else {
                continue;
            };
            let Some(shape) = slide.shapes.get_mut(*xi) else {
                continue;
            };
            let text_frame = matches!(shape, SlideShape::TextBox(_) | SlideShape::Placeholder(_));
            if !text_frame {
                continue;
            }
            let shape_id = shape_id(shape);
            ctx.body_anchor
                .lock()
                .expect("body-anchor lock")
                .insert((slide.id, shape_id), anchor.to_string());
            touched.push(format!("#{id}"));
        }
        if touched.is_empty() {
            return Err(
                "vertical alignment needs a text frame — the selection carries none".into(),
            );
        }
        Ok(format!(
            "align {label} — bodyPr anchor={anchor} on {} text frame(s): {}",
            touched.len(),
            touched.join(", ")
        ))
    })
}

/// The distribute write (distributeHorizontally/Vertically): the selected shapes ON THE
/// CURRENT SLIDE are spread so the gaps between them are even, over the selection's
/// bounding box (the extremes pin to its edges — the design tools' distribute, and the
/// bar button's honest multi-select semantics). A one-shape selection has nothing to
/// spread and refuses.
fn distribute_selection(ctx: &AppCtx, horizontal: bool) -> Result<String, String> {
    let cur = ctx.current.get_untracked();
    let hits: Vec<(usize, usize, String)> = ctx
        .selected()
        .into_iter()
        .filter(|(si, _, _)| *si == cur)
        .collect();
    if hits.len() < 2 {
        return Err(
            "distribute needs at least two selected shapes on one slide — it spreads the selection's positions evenly across the selection bounding box".into(),
        );
    }
    ctx.mutate(move |d| {
        let Some(slide) = d.slides.get(cur) else {
            return Err("no slide under the selection".into());
        };
        // (shape index, low edge, size) on the distribute axis — read BEFORE mutating.
        let mut items: Vec<(usize, i64, i64)> = Vec::new();
        for (_si, xi, _) in &hits {
            let b = slide
                .shapes
                .get(*xi)
                .map(|s| s.bounds())
                .ok_or("the selected shape vanished from the document")?;
            let (lo, size) = if horizontal { (b.x, b.cx) } else { (b.y, b.cy) };
            items.push((*xi, lo, size));
        }
        items.sort_by_key(|it| it.1);
        let n = items.len();
        let lo = items.first().map(|it| it.1).unwrap_or(0);
        let hi = items.iter().map(|it| it.1 + it.2).max().unwrap_or(0);
        let total: i64 = items.iter().map(|it| it.2).sum();
        // Even gaps between consecutive shapes: (bbox − Σsizes) split over the n−1 gaps
        // (negative when the shapes already overlap — the extremes still pin).
        let gap = if n > 1 {
            ((hi - lo) - total) as f64 / (n - 1) as f64
        } else {
            0.0
        };
        let Some(slide) = d.slides.get_mut(cur) else {
            return Err("no slide under the selection".into());
        };
        let mut pos = lo as f64;
        for (k, (xi, _, size)) in items.iter().enumerate() {
            let shape = slide
                .shapes
                .get_mut(*xi)
                .ok_or("the selected shape vanished from the document")?;
            let b = bounds_mut(shape);
            // The last shape pins to the far edge exactly (no rounding drift at the end).
            let p = if k == n - 1 {
                (hi - size) as f64
            } else {
                pos
            };
            if horizontal {
                b.x = p.round() as i64;
            } else {
                b.y = p.round() as i64;
            }
            pos += *size as f64 + gap;
        }
        Ok(format!(
            "distributed {n} shape(s) {} — even gaps across the selection bounding box ({:.2}–{:.2} in)",
            if horizontal { "horizontally" } else { "vertically" },
            lo as f64 / raster::EMU_IN,
            hi as f64 / raster::EMU_IN,
        ))
    })
}

/// The selected shapes' text bodies, one at a time (text frames and text-bearing
/// placeholders; the other kinds carry no editable text — the same rule the slide-text
/// panel applies). `f` runs per body; handlers accumulate their own counters.
fn for_each_selected_text_body(
    d: &mut PptxPresentation,
    hits: &[(usize, usize, String)],
    mut f: impl FnMut(&mut TextBody),
) {
    for (si, xi, _) in hits {
        let shape = d.slides.get_mut(*si).and_then(|s| s.shapes.get_mut(*xi));
        match shape {
            Some(SlideShape::TextBox(tb)) => f(&mut tb.text_body),
            Some(SlideShape::Placeholder(p)) => {
                if let Some(b) = p.text_body.as_mut() {
                    f(b)
                }
            }
            _ => {}
        }
    }
}

fn selected_text_shape_ok(hits: &[(usize, usize, String)]) -> Result<(), String> {
    if hits.is_empty() {
        return Err("select a shape first — nothing is selected".into());
    }
    Ok(())
}

fn toggle_run_flag(
    ctx: &AppCtx,
    what: &str,
    pick: impl Fn(&mut DocxRun) -> &mut bool,
) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    let n = hits.len();
    ctx.mutate(move |d| {
        let mut flips = vec![];
        let mut turned_on = 0usize;
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                for r in p.runs.iter_mut() {
                    let flag = pick(r);
                    *flag = !*flag;
                    if *flag {
                        turned_on += 1;
                    }
                    flips.push(r.text.chars().take(12).collect::<String>());
                }
            }
        });
        if flips.is_empty() {
            return Err("the selected text shape has no runs to format".into());
        }
        Ok(format!(
            "{what} toggled over {} run(s) in {n} shape(s) ({turned_on} now on): {}",
            flips.len(),
            flips.join(", ")
        ))
    })
}

fn toggle_run_underline(ctx: &AppCtx) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    let n = hits.len();
    ctx.mutate(move |d| {
        let mut was_on = 0usize;
        let mut runs = 0usize;
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                for r in p.runs.iter_mut() {
                    runs += 1;
                    r.underline = match r.underline {
                        Some(_) => {
                            was_on += 1;
                            None
                        }
                        None => Some(UnderlineType::Single),
                    };
                }
            }
        });
        if runs == 0 {
            return Err("the selected text shape has no runs to format".into());
        }
        Ok(format!(
            "underline toggled over {runs} run(s) in {n} shape(s) ({was_on} were on)",
        ))
    })
}

fn step_font_size(ctx: &AppCtx, delta: i32) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    ctx.mutate(move |d| {
        let mut sizes = vec![];
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                for r in p.runs.iter_mut() {
                    let cur = r.font_size.unwrap_or(1800) as i32;
                    let next = (cur + delta).clamp(400, 9600) as u32;
                    r.font_size = Some(next);
                    sizes.push(next / 100);
                }
            }
        });
        if sizes.is_empty() {
            return Err("the selected text shape has no runs to size".into());
        }
        Ok(format!(
            "font size stepped {delta:+} → {} pt over {} run(s)",
            sizes.iter().map(|pt| pt.to_string() + "pt").collect::<Vec<_>>().join(", "),
            sizes.len()
        ))
    })
}

enum RunColorSlot {
    Color,
    Highlight,
}

fn set_run_color(ctx: &AppCtx, cmd: &Command, slot: RunColorSlot) -> Result<String, String> {
    let v = cmd
        .get("value")
        .ok_or("no value= — pick a color from the combo")?;
    let color = normalize_hex_color(v)
        .ok_or(format!("\"{v}\" is not a color this editor can paint (use #rrggbb)"))?;
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    ctx.mutate(move |d| {
        let mut runs = 0usize;
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                for r in p.runs.iter_mut() {
                    runs += 1;
                    match slot {
                        RunColorSlot::Color => r.color = Some(color.clone()),
                        RunColorSlot::Highlight => r.highlight = Some(color.clone()),
                    }
                }
            }
        });
        if runs == 0 {
            return Err("the selected text shape has no runs to paint".into());
        }
        Ok(format!(
            "{} #{color} painted over {runs} run(s)",
            match slot {
                RunColorSlot::Color => "text color",
                RunColorSlot::Highlight => "highlight",
            }
        ))
    })
}

fn set_alignment(ctx: &AppCtx, align: TextAlignment) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    let name = format!("{align:?}").to_lowercase();
    ctx.mutate(move |d| {
        let mut paras = 0usize;
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                p.properties.alignment = Some(align);
                paras += 1;
            }
        });
        if paras == 0 {
            return Err("the selected text shape has no paragraphs to align".into());
        }
        Ok(format!(
            "{name} alignment set on {paras} paragraph(s) — the deck text carries it"
        ))
    })
}

fn step_indent(ctx: &AppCtx, delta_twips: i32) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    let what = if delta_twips > 0 { "indented" } else { "outdented" };
    ctx.mutate(move |d| {
        let mut paras = 0usize;
        let mut depth = 0i32;
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                let cur = p.properties.indent_left.unwrap_or(0);
                let next = (cur + delta_twips).clamp(0, 7920);
                p.properties.indent_left = Some(next);
                depth = next;
                paras += 1;
            }
        });
        if paras == 0 {
            return Err("the selected text shape has no paragraphs to indent".into());
        }
        Ok(format!(
            "{what} {paras} paragraph(s) — left indent now {depth} twips ({:.2} in)",
            f64::from(depth) / 1440.0
        ))
    })
}

/// Cycle line spacing: default → 1.5 lines → double → default (the real
/// `spacing_line` field, 240ths of a line with the Auto rule).
fn cycle_line_spacing(ctx: &AppCtx) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    ctx.mutate(move |d| {
        let mut next = (0, String::new());
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                let (val, name) = match p.properties.spacing_line {
                    None => (360, "1.5 lines".to_string()),
                    Some(360) => (480, "double".to_string()),
                    Some(_) => (240, "single".to_string()),
                };
                p.properties.spacing_line = Some(val);
                p.properties.spacing_line_rule = Some(LineSpacingRule::Auto);
                next = (val, name);
            }
        });
        if next.1.is_empty() {
            return Err("the selected text shape has no paragraphs to space".into());
        }
        Ok(format!(
            "line spacing set to {} ({} 240ths-of-a-line units)",
            next.1, next.0
        ))
    })
}

fn toggle_bidi(ctx: &AppCtx) -> Result<String, String> {
    let hits = ctx.selected();
    selected_text_shape_ok(&hits)?;
    ctx.mutate(move |d| {
        let mut now_rtl = false;
        let mut paras = 0usize;
        for_each_selected_text_body(d, &hits, |body| {
            for p in body.paragraphs.iter_mut() {
                p.properties.bidi = !p.properties.bidi;
                now_rtl = p.properties.bidi;
                paras += 1;
            }
        });
        if paras == 0 {
            return Err("the selected text shape has no paragraphs to direct".into());
        }
        Ok(format!(
            "text direction set to {} on {paras} paragraph(s)",
            if now_rtl { "right-to-left" } else { "left-to-right" }
        ))
    })
}

/// `find` — the find plane's real cursor: build the deck-wide match stops (one per
/// occurrence, slide order), SELECT the stop's shape (the visible hit — navigation +
/// selection, the overlay markers included), and advance on repeat searches of the same
/// term (find-next; a new term restarts the cursor at hit 1).
fn find_text(ctx: &AppCtx, cmd: &Command) -> Result<String, String> {
    let needle = cmd
        .get("value")
        .ok_or("no value= — what should I find?")?
        .to_string();
    if needle.trim().is_empty() {
        return Err("an empty find term matches everything — give me a real word".into());
    }
    let stops = ctx.doc.with_untracked(|d| {
        let mut stops = Vec::new();
        for (si, s) in d.slides.iter().enumerate() {
            for (xi, sh) in s.shapes.iter().enumerate() {
                let text = raster::shape_text(sh).join(" ");
                let hits = count_casefold(&text, &needle);
                for _ in 0..hits {
                    stops.push((si, xi, shape_id(sh)));
                }
            }
        }
        stops
    });
    let total = stops.len();
    if total == 0 {
        *ctx.find_cursor.lock().expect("find-cursor lock") = None;
        ctx.selection.set(vec![]);
        ctx.sync_selection_overlay();
        return Ok(format!("no shape text on any slide contains \"{needle}\""));
    }
    // Same term → advance the cursor (find-next, wrapping); a new term → restart at 1.
    let pos = {
        let mut cur = ctx.find_cursor.lock().expect("find-cursor lock");
        match cur.as_ref() {
            Some(c) if c.term == needle => (c.pos + 1) % total,
            _ => 0,
        }
    };
    let (si, _xi, id) = stops[pos].clone();
    {
        let mut cur = ctx.find_cursor.lock().expect("find-cursor lock");
        *cur = Some(FindCursor {
            term: needle.clone(),
            stops: stops.clone(),
            pos,
        });
    }
    // The visible hit: the match's shape becomes the selection on its own slide.
    ctx.current.set(si);
    ctx.selection.set(vec![id.clone()]);
    ctx.sync_selection_overlay();
    Ok(format!(
        "\"{needle}\" hit {} of {total} — shape #{id} on slide {} selected",
        pos + 1,
        si + 1
    ))
}

/// `replace` — rewrite every matching run's text across the deck (a real mutate) and
/// drop the find cursor: the text the cursor pointed at just changed.
fn replace_text(ctx: &AppCtx, cmd: &Command) -> Result<String, String> {
    let needle = cmd
        .get("value")
        .ok_or("no value= — what should I replace?")?
        .to_string();
    let with = cmd.get("with").unwrap_or("").to_string();
    if needle.trim().is_empty() {
        return Err("an empty replace term replaces nothing — give me a real word".into());
    }
    let needle_c = needle.clone();
    ctx.mutate(move |d| {
        let mut hits = 0usize;
        let mut shapes = 0usize;
        for s in d.slides.iter_mut() {
            for sh in &mut s.shapes {
                let bodies: Vec<&mut TextBody> = match sh {
                    SlideShape::TextBox(tb) => vec![&mut tb.text_body],
                    SlideShape::Placeholder(p) => p.text_body.iter_mut().collect(),
                    _ => vec![],
                };
                let mut touched = false;
                for body in bodies {
                    for p in body.paragraphs.iter_mut() {
                        for r in p.runs.iter_mut() {
                            let count = count_casefold(&r.text, &needle_c);
                            if count > 0 {
                                hits += count;
                                touched = true;
                                r.text = replace_casefold(&r.text, &needle_c, &with);
                            }
                        }
                    }
                }
                if touched {
                    shapes += 1;
                }
            }
        }
        if hits == 0 {
            return Err(format!(
                "no shape text contains \"{needle_c}\" — nothing replaced"
            ));
        }
        *ctx.find_cursor.lock().expect("find-cursor lock") = None;
        Ok(format!(
            "replaced {hits} occurrence(s) of \"{needle_c}\" with \"{with}\" in {shapes} shape(s)",
        ))
    })
}

/// Case-insensitive match count of `needle` in `haystack` (ASCII-folded).
fn count_casefold(haystack: &str, needle: &str) -> usize {
    haystack.to_lowercase().matches(&needle.to_lowercase()).count()
}

/// Case-insensitive literal replace: scan the folded string for matches, copy the
/// original bytes elsewhere (an ASCII needle keeps the byte alignment exact).
fn replace_casefold(haystack: &str, needle: &str, with: &str) -> String {
    let lower = haystack.to_lowercase();
    let n = needle.to_lowercase();
    let bytes = lower.as_bytes();
    let n_bytes = n.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < haystack.len() {
        if !n_bytes.is_empty() && bytes[i..].starts_with(n_bytes) {
            out.push_str(with);
            i += n_bytes.len();
        } else {
            let ch_len = haystack[i..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
            out.push_str(&haystack[i..i + ch_len]);
            i += ch_len;
        }
    }
    out
}

// ── module: animation (the spec's Animation tab: categories, timing, duration, delay) ─────

pub const ANIMATION_OWNED: &[&str] = &[
    "setAnimationCategoryNone",
    "setAnimationEntrance",
    "setAnimationEmphasis",
    "setAnimationExit",
    "setAnimationMotionPath",
    "openAnimationPane",
    "setStartOnClick",
    "setStartWithPrevious",
    "setStartAfterPrevious",
    "setAnimDurationFast",
    "setAnimDurationNormal",
    "setAnimDurationSlow",
    "setAnimDurationVerySlow",
    "setAnimationDelay",
];

fn animation_exec(cmd: &Command, ctx: &AppCtx) -> Option<Result<String, String>> {
    match cmd.name.as_str() {
        "setAnimationCategoryNone" => Some(animation_category(ctx, "none")),
        "setAnimationEntrance" => Some(animation_category(ctx, "entrance")),
        "setAnimationEmphasis" => Some(animation_category(ctx, "emphasis")),
        "setAnimationExit" => Some(animation_category(ctx, "exit")),
        "setAnimationMotionPath" => Some(animation_category(ctx, "path")),
        "openAnimationPane" => Some(toggle_anim_pane(ctx)),
        "setStartOnClick" => Some(animation_start(ctx, "onClick")),
        "setStartWithPrevious" => Some(animation_start(ctx, "withPrevious")),
        "setStartAfterPrevious" => Some(animation_start(ctx, "afterPrevious")),
        "setAnimDurationFast" => Some(animation_duration(ctx, 0.5, "fast")),
        "setAnimDurationNormal" => Some(animation_duration(ctx, 1.0, "normal")),
        "setAnimDurationSlow" => Some(animation_duration(ctx, 1.5, "slow")),
        "setAnimDurationVerySlow" => Some(animation_duration(ctx, 2.5, "very slow")),
        "setAnimationDelay" => Some(animation_delay(ctx, cmd)),
        _ => None,
    }
}

/// Toggle the animation pane (the side panel listing the current slide's animation
/// records — the DOM surface in lib.rs). The pane is a VIEW over the slide's records
/// (the engine's `Slide.animations` stays the store), so a toggle never mutates the
/// deck — it flips [`AppCtx::anim_pane`] and says what the pane will list.
fn toggle_anim_pane(ctx: &AppCtx) -> Result<String, String> {
    let cur = ctx.current.get_untracked();
    let records = ctx.doc.with_untracked(|d| {
        d.slides
            .get(cur)
            .map(|s| s.animations.len())
            .unwrap_or(0)
    });
    let opening = !ctx.anim_pane.get_untracked();
    ctx.anim_pane.set(opening);
    Ok(if opening {
        format!(
            "the animation pane is open — slide {} carries {records} animation record(s) (click again to close)",
            cur + 1
        )
    } else {
        "the animation pane is closed".to_string()
    })
}

/// The selected shape's animation record (the model: `Slide.animations` carrying
/// `AnimationData { category, effect, target, start, duration, delay }`).
fn animation_category(ctx: &AppCtx, category: &str) -> Result<String, String> {
    let hits = ctx.selected();
    if hits.len() != 1 {
        return Err(format!(
            "select exactly 1 shape to animate ({} selected)",
            hits.len()
        ));
    }
    let (_, _, target) = hits[0].clone();
    let cur = ctx.current.get_untracked();
    ctx.mutate(move |d| {
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        if category == "none" {
            let before = s.animations.len();
            s.animations.retain(|a| a.target != target);
            let dropped = before - s.animations.len();
            return Ok(format!(
                "animation removed from #{target} on slide {} ({dropped} record(s) dropped)",
                cur + 1
            ));
        }
        let effect = match category {
            "entrance" => "appear",
            "emphasis" => "pulse",
            "exit" => "disappear",
            _ => "lines",
        };
        match s.animations.iter_mut().find(|a| a.target == target) {
            Some(a) => {
                a.category = category.to_string();
                a.effect = effect.to_string();
            }
            None => {
                let id = (s.animations.len() + 1).to_string();
                s.animations.push(AnimationData {
                    id,
                    effect: effect.to_string(),
                    category: category.to_string(),
                    target: target.clone(),
                    start: "onClick".into(),
                    duration: 1.0,
                    delay: 0.0,
                });
            }
        }
        Ok(format!(
            "#{target} on slide {} carries the {category} animation ({effect})",
            cur + 1
        ))
    })
}

fn animation_start(ctx: &AppCtx, start: &str) -> Result<String, String> {
    let hits = ctx.selected();
    if hits.len() != 1 {
        return Err(format!(
            "select exactly 1 shape to time ({} selected)",
            hits.len()
        ));
    }
    let (_, _, target) = hits[0].clone();
    let cur = ctx.current.get_untracked();
    ctx.mutate(move |d| {
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let a = s
            .animations
            .iter_mut()
            .find(|a| a.target == target)
            .ok_or(format!(
                "#{target} carries no animation — give it a category first, then time it"
            ))?;
        a.start = start.to_string();
        Ok(format!(
            "#{target}'s animation now starts {start} on slide {}",
            cur + 1
        ))
    })
}

fn animation_duration(ctx: &AppCtx, secs: f64, name: &str) -> Result<String, String> {
    let hits = ctx.selected();
    if hits.len() != 1 {
        return Err(format!(
            "select exactly 1 shape to time ({} selected)",
            hits.len()
        ));
    }
    let (_, _, target) = hits[0].clone();
    let cur = ctx.current.get_untracked();
    ctx.mutate(move |d| {
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let a = s
            .animations
            .iter_mut()
            .find(|a| a.target == target)
            .ok_or(format!(
                "#{target} carries no animation — give it a category first, then time it"
            ))?;
        a.duration = secs;
        Ok(format!(
            "#{target}'s animation duration set to {name} ({secs} s) on slide {}",
            cur + 1
        ))
    })
}

fn animation_delay(ctx: &AppCtx, cmd: &Command) -> Result<String, String> {
    let v = cmd
        .get("value")
        .ok_or("no value= — pick a delay from the combo")?;
    let secs: f64 = v
        .trim_end_matches('s')
        .trim()
        .parse()
        .map_err(|_| format!("\"{v}\" is not a delay in seconds"))?;
    if !(0.0..=60.0).contains(&secs) {
        return Err(format!("an animation delay of {secs} s is out of range (0–60 s)"));
    }
    let hits = ctx.selected();
    if hits.len() != 1 {
        return Err(format!(
            "select exactly 1 shape to time ({} selected)",
            hits.len()
        ));
    }
    let (_, _, target) = hits[0].clone();
    let cur = ctx.current.get_untracked();
    ctx.mutate(move |d| {
        let s = d
            .slides
            .get_mut(cur)
            .ok_or("the current slide vanished from the document")?;
        let a = s
            .animations
            .iter_mut()
            .find(|a| a.target == target)
            .ok_or(format!(
                "#{target} carries no animation — give it a category first, then delay it"
            ))?;
        a.delay = secs;
        Ok(format!(
            "#{target}'s animation delayed {secs} s on slide {}",
            cur + 1
        ))
    })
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

/// The bus as the app ships it: nine modules, disjoint ownership, exactly the bar's
/// command set (the pinned presentation-ribbon spec + the declared-divergence survivors).
pub fn build_bus() -> Result<CommandBus<AppCtx>, String> {
    CommandBus::from_modules(vec![
        OpModule::new("slides", SLIDES_OWNED, slides_exec),
        OpModule::new("shapes", SHAPES_OWNED, shapes_exec),
        OpModule::new("design", DESIGN_OWNED, design_exec),
        OpModule::new("transitions", TRANSITIONS_OWNED, transitions_exec),
        OpModule::new("animation", ANIMATION_OWNED, animation_exec),
        OpModule::new("text", TEXT_OWNED, text_exec),
        OpModule::new("view", VIEW_OWNED, view_exec),
        OpModule::new("file", FILE_OWNED, file_exec),
        OpModule::new("edit", EDIT_OWNED, edit_exec),
    ])
}

// ── the pinned ribbon spec table (the census contract) ──────────────────────────────────────

/// One row of the app's OWN pinned ribbon spec (`packages/editor-common/src/ribbon/
/// specs/presentation-ribbon.ts`, sha256 91bb1e3b…, the wo-test-harness census/ledger
/// contract for this app): where the spec puts a control and what it dispatches.
pub struct BarSpecRow {
    pub tab: &'static str,
    pub group: &'static str,
    pub id: &'static str,
    pub command: &'static str,
}

/// The spec's VISIBLE controls (111) at their spec tab/group/command — the five tabs the
/// census scores (`visibleControls = 111` in the census artifact: home 40 + insert 22 +
/// design 13 + transitions 22 + animation 14). The 4 contextual animation controls
/// (anim-preview-play/stop, move-earlier/move-later — spec groups gated
/// `visible: () => false`) are NOT here: they stay unrendered, the census's declared
/// divergence. The two one-line spec rows the census parser skips: `arrange`
/// (home/drawing) is rendered as a sibling below (driven, reported separately, never
/// counted); `bg-angle` (design/background) carries `command: ""` in the spec itself —
/// there is nothing honest to dispatch, so nothing renders.
pub const BAR_SPEC: &[BarSpecRow] = &[
    // ── home (40) ──
    BarSpecRow { tab: "home", group: "clipboard", id: "cut", command: "cut" },
    BarSpecRow { tab: "home", group: "clipboard", id: "copy", command: "copy" },
    BarSpecRow { tab: "home", group: "clipboard", id: "paste", command: "paste" },
    BarSpecRow { tab: "home", group: "clipboard", id: "format-painter", command: "formatPainter" },
    BarSpecRow { tab: "home", group: "slides", id: "new-slide", command: "addSlide" },
    BarSpecRow { tab: "home", group: "slides", id: "first-slide", command: "goToFirstSlide" },
    BarSpecRow { tab: "home", group: "slides", id: "prev-slide", command: "goToPrevSlide" },
    BarSpecRow { tab: "home", group: "slides", id: "next-slide", command: "goToNextSlide" },
    BarSpecRow { tab: "home", group: "slides", id: "last-slide", command: "goToLastSlide" },
    BarSpecRow { tab: "home", group: "font", id: "bold", command: "bold" },
    BarSpecRow { tab: "home", group: "font", id: "italic", command: "italic" },
    BarSpecRow { tab: "home", group: "font", id: "underline", command: "underline" },
    BarSpecRow { tab: "home", group: "font", id: "strikethrough", command: "strike" },
    BarSpecRow { tab: "home", group: "font", id: "font-size-increase", command: "increaseFontSize" },
    BarSpecRow { tab: "home", group: "font", id: "font-size-decrease", command: "decreaseFontSize" },
    BarSpecRow { tab: "home", group: "font", id: "text-color", command: "textColor" },
    BarSpecRow { tab: "home", group: "font", id: "highlight", command: "highlight" },
    BarSpecRow { tab: "home", group: "paragraph", id: "bullets", command: "bulletList" },
    BarSpecRow { tab: "home", group: "paragraph", id: "numbering", command: "orderedList" },
    BarSpecRow { tab: "home", group: "paragraph", id: "align-left", command: "alignLeft" },
    BarSpecRow { tab: "home", group: "paragraph", id: "align-center", command: "alignCenter" },
    BarSpecRow { tab: "home", group: "paragraph", id: "align-right", command: "alignRight" },
    BarSpecRow { tab: "home", group: "paragraph", id: "align-top", command: "alignTop" },
    BarSpecRow { tab: "home", group: "paragraph", id: "align-middle", command: "alignMiddle" },
    BarSpecRow { tab: "home", group: "paragraph", id: "align-bottom", command: "alignBottom" },
    BarSpecRow { tab: "home", group: "paragraph", id: "distribute-h", command: "distributeHorizontally" },
    BarSpecRow { tab: "home", group: "paragraph", id: "distribute-v", command: "distributeVertically" },
    BarSpecRow { tab: "home", group: "paragraph", id: "indent-decrease", command: "outdent" },
    BarSpecRow { tab: "home", group: "paragraph", id: "indent-increase", command: "indent" },
    BarSpecRow { tab: "home", group: "paragraph", id: "line-spacing", command: "lineSpacing" },
    BarSpecRow { tab: "home", group: "paragraph", id: "text-direction", command: "textDirection" },
    BarSpecRow { tab: "home", group: "drawing", id: "shapes", command: "insertShape" },
    BarSpecRow { tab: "home", group: "drawing", id: "quick-styles", command: "quickStyles" },
    BarSpecRow { tab: "home", group: "drawing", id: "select-all", command: "selectAll" },
    BarSpecRow { tab: "home", group: "slideshow", id: "start-slideshow", command: "startPresentation" },
    BarSpecRow { tab: "home", group: "editing", id: "find", command: "find" },
    BarSpecRow { tab: "home", group: "editing", id: "replace", command: "replace" },
    BarSpecRow { tab: "home", group: "zoom", id: "zoom-level", command: "setZoomLevel" },
    BarSpecRow { tab: "home", group: "zoom", id: "fit-to-page", command: "fitToPage" },
    BarSpecRow { tab: "home", group: "zoom", id: "fit-to-width", command: "fitToWidth" },
    // ── insert (22; the spec gates the tab on ctx.isEditMode) ──
    BarSpecRow { tab: "insert", group: "insert-slides", id: "insert-new-slide", command: "addSlide" },
    BarSpecRow { tab: "insert", group: "insert-tables", id: "insert-table", command: "insertTable" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-shapes", command: "insertShape" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-connector-straight", command: "insertConnectorStraight" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-connector-bent", command: "insertConnectorBent" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-connector-curved", command: "insertConnectorCurved" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-chart", command: "insertChart" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-icons", command: "insertIcon" },
    BarSpecRow { tab: "insert", group: "insert-illustrations", id: "insert-3d", command: "insert3dModel" },
    BarSpecRow { tab: "insert", group: "insert-images", id: "insert-picture", command: "insertPicture" },
    BarSpecRow { tab: "insert", group: "insert-images", id: "insert-online-picture", command: "insertOnlinePicture" },
    BarSpecRow { tab: "insert", group: "insert-images", id: "insert-photo-album", command: "insertPhotoAlbum" },
    BarSpecRow { tab: "insert", group: "insert-links", id: "insert-link", command: "insertLink" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-text-box", command: "insertTextBox" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-wordart", command: "insertWordArt" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-header-footer", command: "insertHeaderFooter" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-date-time", command: "insertDateTime" },
    BarSpecRow { tab: "insert", group: "insert-text", id: "insert-slide-number", command: "insertSlideNumber" },
    BarSpecRow { tab: "insert", group: "insert-media", id: "insert-video", command: "insertVideo" },
    BarSpecRow { tab: "insert", group: "insert-media", id: "insert-audio", command: "insertAudio" },
    BarSpecRow { tab: "insert", group: "insert-symbols", id: "insert-equation", command: "insertEquation" },
    BarSpecRow { tab: "insert", group: "insert-symbols", id: "insert-symbol", command: "insertSymbol" },
    // ── design (13; the spec gates the tab on ctx.isEditMode) ──
    BarSpecRow { tab: "design", group: "themes", id: "theme-standard", command: "setThemeStandard" },
    BarSpecRow { tab: "design", group: "themes", id: "theme-dark", command: "setThemeDark" },
    BarSpecRow { tab: "design", group: "themes", id: "theme-gradient", command: "setThemeGradient" },
    BarSpecRow { tab: "design", group: "themes", id: "theme-modern", command: "setThemeModern" },
    BarSpecRow { tab: "design", group: "background", id: "bg-none", command: "setBackgroundNone" },
    BarSpecRow { tab: "design", group: "background", id: "bg-solid", command: "setBackgroundSolid" },
    BarSpecRow { tab: "design", group: "background", id: "bg-gradient", command: "setBackgroundGradient" },
    BarSpecRow { tab: "design", group: "background", id: "bg-reset", command: "resetBackground" },
    BarSpecRow { tab: "design", group: "background", id: "bg-color", command: "bgColor" },
    BarSpecRow { tab: "design", group: "background", id: "bg-color-start", command: "bgColorStart" },
    BarSpecRow { tab: "design", group: "background", id: "bg-color-end", command: "bgColorEnd" },
    BarSpecRow { tab: "design", group: "slide-size", id: "slide-size-standard", command: "setSlideSizeStandard" },
    BarSpecRow { tab: "design", group: "slide-size", id: "slide-size-widescreen", command: "setSlideSizeWidescreen" },
    // ── transitions (22) ──
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-none", command: "setTransitionNone" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-fade", command: "setTransitionFade" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-push", command: "setTransitionPush" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-wipe", command: "setTransitionWipe" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-split", command: "setTransitionSplit" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-reveal", command: "setTransitionReveal" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-checker", command: "setTransitionChecker" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-zoom", command: "setTransitionZoom" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-morph", command: "setTransitionMorph" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-circle", command: "setTransitionCircle" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-uncover", command: "setTransitionUncover" },
    BarSpecRow { tab: "transitions", group: "transition-effect", id: "effect-cover", command: "setTransitionCover" },
    BarSpecRow { tab: "transitions", group: "transition-duration", id: "duration-very-fast", command: "setDurationVeryFast" },
    BarSpecRow { tab: "transitions", group: "transition-duration", id: "duration-fast", command: "setDurationFast" },
    BarSpecRow { tab: "transitions", group: "transition-duration", id: "duration-normal", command: "setDurationNormal" },
    BarSpecRow { tab: "transitions", group: "transition-duration", id: "duration-slow", command: "setDurationSlow" },
    BarSpecRow { tab: "transitions", group: "transition-duration", id: "duration-very-slow", command: "setDurationVerySlow" },
    BarSpecRow { tab: "transitions", group: "transition-sound", id: "sound-none", command: "setTransitionSoundNone" },
    BarSpecRow { tab: "transitions", group: "transition-sound", id: "sound-select", command: "setTransitionSound" },
    BarSpecRow { tab: "transitions", group: "advance-slide", id: "advance-click", command: "setAdvanceClick" },
    BarSpecRow { tab: "transitions", group: "advance-slide", id: "advance-after", command: "setAdvanceTiming" },
    BarSpecRow { tab: "transitions", group: "apply-to-all", id: "apply-transition-all", command: "applyTransitionToAll" },
    // ── animation (14 rendered; the 4 contextual controls stay unrendered) ──
    BarSpecRow { tab: "animation", group: "anim-category", id: "anim-none", command: "setAnimationCategoryNone" },
    BarSpecRow { tab: "animation", group: "anim-category", id: "anim-entrance", command: "setAnimationEntrance" },
    BarSpecRow { tab: "animation", group: "anim-category", id: "anim-emphasis", command: "setAnimationEmphasis" },
    BarSpecRow { tab: "animation", group: "anim-category", id: "anim-exit", command: "setAnimationExit" },
    BarSpecRow { tab: "animation", group: "anim-category", id: "anim-motion-path", command: "setAnimationMotionPath" },
    BarSpecRow { tab: "animation", group: "anim-advanced", id: "anim-pane", command: "openAnimationPane" },
    BarSpecRow { tab: "animation", group: "anim-timing", id: "timing-onclick", command: "setStartOnClick" },
    BarSpecRow { tab: "animation", group: "anim-timing", id: "timing-with-previous", command: "setStartWithPrevious" },
    BarSpecRow { tab: "animation", group: "anim-timing", id: "timing-after-previous", command: "setStartAfterPrevious" },
    BarSpecRow { tab: "animation", group: "anim-duration", id: "duration-fast", command: "setAnimDurationFast" },
    BarSpecRow { tab: "animation", group: "anim-duration", id: "duration-normal", command: "setAnimDurationNormal" },
    BarSpecRow { tab: "animation", group: "anim-duration", id: "duration-slow", command: "setAnimDurationSlow" },
    BarSpecRow { tab: "animation", group: "anim-duration", id: "duration-very-slow", command: "setAnimDurationVerySlow" },
    BarSpecRow { tab: "animation", group: "anim-delay", id: "delay-select", command: "setAnimationDelay" },
];

/// The DOM id a spec control renders at (the probes' contract: `cmd-<spec-id>`; the
/// census pairs spec ids against the live bar id-first — the X7/X8 precedent).
pub fn bar_control_id(spec_id: &str) -> String {
    format!("cmd-{spec_id}")
}

/// The spec's contextual animation groups that NEVER render (`visible: () => false` —
/// "visible when animations exist — toggle via context not available"): their 4 controls
/// stay unrendered, the census's declared divergence.
pub const CONTEXTUAL_CONTROLS: &[&str] =
    &["anim-preview-play", "anim-preview-stop", "move-earlier", "move-later"];

/// The tabs the spec itself gates on `ctx.isEditMode` (presentation-ribbon.ts `visible:`
/// on the insert + design tabs) — hidden until [`AppCtx::edit_mode`] is on. A LOCAL boot
/// IS an editing session: `edit_mode` starts ON (the sheet app's rule).
pub const EDIT_GATED_TABS: &[&str] = &["insert", "design"];

/// The bar at the given edit-mode state: ON (a local editing boot) shows all seven tabs,
/// OFF drops the spec's gated insert + design tabs.
pub fn bar_tabs_visible(edit_mode: bool) -> Vec<BarTab> {
    bar_tabs()
        .into_iter()
        .filter(|t| edit_mode || !EDIT_GATED_TABS.contains(&t.id))
        .collect()
}

/// The zoom percents the spec's zoom-level select offers (presentation-ribbon.ts :366).
pub const ZOOM_LEVELS: &[&str] = &["50", "75", "100", "125", "150", "175", "200"];

/// The ink palette the color combos offer (the spec's color-pickers are selects in the
/// shell's small control set; every option is a real color the bus accepts).
pub const INK_COLORS: &[&str] =
    &["#1f1f1f", "#c00000", "#2f5496", "#4f81bd", "#70ad47", "#ed7d31", "#ffffff"];

/// The highlight palette (ink colors minus near-black, plus the classic yellows).
pub const HIGHLIGHT_COLORS: &[&str] =
    &["#ffff00", "#00ff00", "#00ffff", "#ff00ff", "#c00000", "#2f5496", "#4f81bd"];

/// The delay seconds the spec's delay select offers (:1090-1095).
pub const ANIM_DELAYS: &[&str] = &["0", "0.25", "0.5", "1"];

/// The advance delays the spec's advance-after select offers (:916-922).
pub const ADVANCE_DELAYS: &[&str] = &["0", "2", "3", "5", "10"];

/// The command bar spec — plain data, `&'static str` all the way down. The ids are the
/// probes' contract (`cmd-<spec-id>`); the commands are the bus's owners. The five scored
/// tabs render the app's OWN pinned ribbon spec ([`BAR_SPEC`], 111 visible controls at
/// their spec tab/group/id/command, spec order preserved); the file/view tabs carry the
/// declared-divergence survivors (live commands with no spec row — named in the gate's
/// divergence list, never deleted), and home/insert weave the surviving deck verbs into
/// their natural spec groups.
pub fn bar_tabs() -> Vec<BarTab> {
    vec![
        // ── survivor tab: the file verbs (declared divergence — the spec defers file
        //    operations to the WOPI-gated cloud tab, outside the census contract) ──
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
        // ── home: the spec's seven groups at spec order (+ the surviving deck verbs) ──
        BarTab {
            id: "home",
            label: "Home",
            controls: vec![
                // clipboard (spec) — the shape clipboard + the named painter refusal
                BarControl::button("cmd-cut", "Cut", "cut"),
                BarControl::button("cmd-copy", "Copy", "copy"),
                BarControl::button("cmd-paste", "Paste", "paste"),
                BarControl::button("cmd-format-painter", "Painter", "formatPainter"),
                BarControl::separator(),
                // slides (spec) + the deck-verb survivors
                BarControl::button("cmd-new-slide", "New Slide", "addSlide"),
                BarControl::button("cmd-duplicate-slide", "Duplicate Slide", "duplicateSlide"),
                BarControl::button("cmd-delete-slide", "Delete Slide", "deleteSlide"),
                BarControl::button("cmd-move-slide-up", "Move Slide Up", "moveSlideUp"),
                BarControl::separator(),
                BarControl::button("cmd-first-slide", "First", "goToFirstSlide"),
                BarControl::button("cmd-prev-slide", "Previous", "goToPrevSlide"),
                BarControl::button("cmd-next-slide", "Next", "goToNextSlide"),
                BarControl::button("cmd-last-slide", "Last", "goToLastSlide"),
                BarControl::separator(),
                // font (spec)
                BarControl::button("cmd-bold", "Bold", "bold"),
                BarControl::button("cmd-italic", "Italic", "italic"),
                BarControl::button("cmd-underline", "Underline", "underline"),
                BarControl::button("cmd-strikethrough", "Strikethrough", "strike"),
                BarControl::button("cmd-font-size-increase", "A+", "increaseFontSize"),
                BarControl::button("cmd-font-size-decrease", "A-", "decreaseFontSize"),
                BarControl::select("cmd-text-color", "Text color", "textColor", INK_COLORS),
                BarControl::select("cmd-highlight", "Highlight", "highlight", HIGHLIGHT_COLORS),
                BarControl::separator(),
                // paragraph (spec)
                BarControl::button("cmd-bullets", "Bullets", "bulletList"),
                BarControl::button("cmd-numbering", "Numbering", "orderedList"),
                BarControl::button("cmd-align-left", "Align Left", "alignLeft"),
                BarControl::button("cmd-align-center", "Align Center", "alignCenter"),
                BarControl::button("cmd-align-right", "Align Right", "alignRight"),
                BarControl::button("cmd-align-top", "Align Top", "alignTop"),
                BarControl::button("cmd-align-middle", "Align Middle", "alignMiddle"),
                BarControl::button("cmd-align-bottom", "Align Bottom", "alignBottom"),
                BarControl::button("cmd-distribute-h", "Distribute H", "distributeHorizontally"),
                BarControl::button("cmd-distribute-v", "Distribute V", "distributeVertically"),
                BarControl::button("cmd-indent-decrease", "Outdent", "outdent"),
                BarControl::button("cmd-indent-increase", "Indent", "indent"),
                BarControl::button("cmd-line-spacing", "Line Spacing", "lineSpacing"),
                BarControl::button("cmd-text-direction", "Text Direction", "textDirection"),
                BarControl::separator(),
                // drawing (spec) + the selection survivors
                BarControl::button("cmd-shapes", "Insert Shape", "insertShape"),
                BarControl::button("cmd-arrange", "Arrange", "arrange"),
                BarControl::button("cmd-quick-styles", "Quick Styles", "quickStyles"),
                BarControl::button("cmd-select-all", "Select all", "selectAll"),
                BarControl::button("cmd-move-shape", "Nudge selected", "moveShape"),
                BarControl::button("cmd-delete-shape", "Delete selected", "deleteShape"),
                BarControl::button("cmd-clear-selection", "Clear selection", "clearSelection"),
                BarControl::separator(),
                // slideshow (spec)
                BarControl::button("cmd-start-slideshow", "Start Slideshow", "startPresentation"),
                BarControl::separator(),
                // editing (spec) + the history survivors
                BarControl::button("cmd-find", "Find", "find"),
                BarControl::button("cmd-replace", "Replace", "replace"),
                BarControl::button("cmd-undo", "Undo", "undo"),
                BarControl::button("cmd-redo", "Redo", "redo"),
                BarControl::separator(),
                // zoom (spec; the level combo re-homed here from the old view tab)
                BarControl::select("cmd-zoom-level", "Zoom", "setZoomLevel", ZOOM_LEVELS),
                BarControl::button("cmd-fit-to-page", "Fit Page", "fitToPage"),
                BarControl::button("cmd-fit-to-width", "Fit Width", "fitToWidth"),
            ],
        },
        // ── insert: the spec's eight groups at spec order (ctx-gated; both twins of the
        //    shared commands ship VERBATIM — cmd-insert-new-slide here, cmd-shapes above) ──
        BarTab {
            id: "insert",
            label: "Insert",
            controls: vec![
                BarControl::button("cmd-insert-new-slide", "New Slide", "addSlide"),
                BarControl::button("cmd-insert-table", "Table", "insertTable"),
                BarControl::separator(),
                BarControl::button("cmd-insert-shapes", "Shapes", "insertShape"),
                BarControl::button("cmd-insert-connector-straight", "Straight Connector", "insertConnectorStraight"),
                BarControl::button("cmd-insert-connector-bent", "Bent Connector", "insertConnectorBent"),
                BarControl::button("cmd-insert-connector-curved", "Curved Connector", "insertConnectorCurved"),
                BarControl::button("cmd-insert-chart", "Chart", "insertChart"),
                BarControl::button("cmd-insert-icons", "Icons", "insertIcon"),
                BarControl::button("cmd-insert-3d", "3D Models", "insert3dModel"),
                BarControl::separator(),
                BarControl::button("cmd-insert-picture", "Picture", "insertPicture"),
                BarControl::button("cmd-insert-online-picture", "Online Picture", "insertOnlinePicture"),
                BarControl::button("cmd-insert-photo-album", "Photo Album", "insertPhotoAlbum"),
                BarControl::separator(),
                BarControl::button("cmd-insert-link", "Link", "insertLink"),
                BarControl::separator(),
                BarControl::button("cmd-insert-text-box", "Text Box", "insertTextBox"),
                BarControl::button("cmd-insert-wordart", "WordArt", "insertWordArt"),
                BarControl::button("cmd-insert-header-footer", "Header & Footer", "insertHeaderFooter"),
                BarControl::button("cmd-insert-date-time", "Date & Time", "insertDateTime"),
                BarControl::button("cmd-insert-slide-number", "Slide Number", "insertSlideNumber"),
                BarControl::separator(),
                BarControl::button("cmd-insert-video", "Video", "insertVideo"),
                BarControl::button("cmd-insert-audio", "Audio", "insertAudio"),
                BarControl::separator(),
                BarControl::button("cmd-insert-equation", "Equation", "insertEquation"),
                BarControl::button("cmd-insert-symbol", "Symbol", "insertSymbol"),
            ],
        },
        // ── design: the spec's three groups at spec order (ctx-gated) ──
        BarTab {
            id: "design",
            label: "Design",
            controls: vec![
                BarControl::button("cmd-theme-standard", "Theme Standard", "setThemeStandard"),
                BarControl::button("cmd-theme-dark", "Theme Dark", "setThemeDark"),
                BarControl::button("cmd-theme-gradient", "Theme Gradient", "setThemeGradient"),
                BarControl::button("cmd-theme-modern", "Theme Modern", "setThemeModern"),
                BarControl::separator(),
                BarControl::button("cmd-bg-none", "Background None", "setBackgroundNone"),
                BarControl::button("cmd-bg-solid", "Background Solid", "setBackgroundSolid"),
                BarControl::button("cmd-bg-gradient", "Background Gradient", "setBackgroundGradient"),
                BarControl::button("cmd-bg-reset", "Reset Background", "resetBackground"),
                BarControl::select("cmd-bg-color", "Background color", "bgColor", INK_COLORS),
                BarControl::select("cmd-bg-color-start", "Gradient start", "bgColorStart", INK_COLORS),
                BarControl::select("cmd-bg-color-end", "Gradient end", "bgColorEnd", INK_COLORS),
                BarControl::separator(),
                BarControl::button("cmd-slide-size-standard", "Slide Size 4:3", "setSlideSizeStandard"),
                BarControl::button("cmd-slide-size-widescreen", "Slide Size 16:9", "setSlideSizeWidescreen"),
            ],
        },
        // ── transitions: the spec's own tab (re-homed from the old design tab) ──
        BarTab {
            id: "transitions",
            label: "Transitions",
            controls: vec![
                BarControl::button("cmd-effect-none", "None", "setTransitionNone"),
                BarControl::button("cmd-effect-fade", "Fade", "setTransitionFade"),
                BarControl::button("cmd-effect-push", "Push", "setTransitionPush"),
                BarControl::button("cmd-effect-wipe", "Wipe", "setTransitionWipe"),
                BarControl::button("cmd-effect-split", "Split", "setTransitionSplit"),
                BarControl::button("cmd-effect-reveal", "Reveal", "setTransitionReveal"),
                BarControl::button("cmd-effect-checker", "Checker", "setTransitionChecker"),
                BarControl::button("cmd-effect-zoom", "Zoom", "setTransitionZoom"),
                BarControl::button("cmd-effect-morph", "Morph", "setTransitionMorph"),
                BarControl::button("cmd-effect-circle", "Circle", "setTransitionCircle"),
                BarControl::button("cmd-effect-uncover", "Uncover", "setTransitionUncover"),
                BarControl::button("cmd-effect-cover", "Cover", "setTransitionCover"),
                BarControl::separator(),
                BarControl::button("cmd-duration-very-fast", "V.Fast", "setDurationVeryFast"),
                BarControl::button("cmd-duration-fast", "Fast", "setDurationFast"),
                BarControl::button("cmd-duration-normal", "Normal", "setDurationNormal"),
                BarControl::button("cmd-duration-slow", "Slow", "setDurationSlow"),
                BarControl::button("cmd-duration-very-slow", "V.Slow", "setDurationVerySlow"),
                BarControl::separator(),
                BarControl::button("cmd-sound-none", "No Sound", "setTransitionSoundNone"),
                BarControl::button("cmd-sound-select", "Sound", "setTransitionSound"),
                BarControl::separator(),
                BarControl::button("cmd-advance-click", "On Click", "setAdvanceClick"),
                BarControl::select("cmd-advance-after", "After", "setAdvanceTiming", ADVANCE_DELAYS),
                BarControl::separator(),
                BarControl::button("cmd-apply-transition-all", "Apply to All", "applyTransitionToAll"),
            ],
        },
        // ── animation: the spec's five rendered groups (the two contextual groups —
        //    anim-preview, anim-reorder — obey their own `visible: () => false`) ──
        BarTab {
            id: "animation",
            label: "Animation",
            controls: vec![
                BarControl::button("cmd-anim-none", "None", "setAnimationCategoryNone"),
                BarControl::button("cmd-anim-entrance", "Entrance", "setAnimationEntrance"),
                BarControl::button("cmd-anim-emphasis", "Emphasis", "setAnimationEmphasis"),
                BarControl::button("cmd-anim-exit", "Exit", "setAnimationExit"),
                BarControl::button("cmd-anim-motion-path", "Paths", "setAnimationMotionPath"),
                BarControl::separator(),
                BarControl::button("cmd-anim-pane", "Pane", "openAnimationPane"),
                BarControl::separator(),
                BarControl::button("cmd-timing-onclick", "On Click", "setStartOnClick"),
                BarControl::button("cmd-timing-with-previous", "With Prev", "setStartWithPrevious"),
                BarControl::button("cmd-timing-after-previous", "After Prev", "setStartAfterPrevious"),
                BarControl::separator(),
                BarControl::button("cmd-duration-fast", "Fast", "setAnimDurationFast"),
                BarControl::button("cmd-duration-normal", "Normal", "setAnimDurationNormal"),
                BarControl::button("cmd-duration-slow", "Slow", "setAnimDurationSlow"),
                BarControl::button("cmd-duration-very-slow", "V.Slow", "setAnimDurationVerySlow"),
                BarControl::separator(),
                BarControl::select("cmd-delay-select", "Delay", "setAnimationDelay", ANIM_DELAYS),
            ],
        },
        // ── survivor tab: the view plane (zoom steps + the slide list — no spec rows) ──
        BarTab {
            id: "view",
            label: "View",
            controls: vec![
                BarControl::button("cmd-zoom-in", "Zoom in", "zoomIn"),
                BarControl::button("cmd-zoom-out", "Zoom out", "zoomOut"),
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
        // 111 spec commands + 17 declared-divergence survivors (the file verbs, the deck
        // verbs, the selection/history/zoom-step plane), deduped across tabs.
        assert_eq!(
            dispatched.len(),
            126,
            "the bar ships the pinned 111-control spec + the 17 named survivors"
        );
    }

    #[test]
    fn the_bar_renders_every_pinned_spec_row_at_its_spec_tab_in_spec_order() {
        let tabs = bar_tabs();
        // the live walk, flattened in render order (separators skipped — they carry no id)
        // the control ids ARE the DOM ids: `cmd-<spec-id>` (see [`bar_control_id`])
        let live: Vec<(&str, &str, &str)> = tabs
            .iter()
            .flat_map(|t| {
                t.controls
                    .iter()
                    .filter(|c| !c.id.is_empty())
                    .map(move |c| (t.id, c.id, c.command().unwrap_or("")))
            })
            .collect();
        // every spec row renders at its spec tab, in spec order, dispatching the spec
        // command (the census pairs spec ids against the live bar id-first)
        let mut at = 0usize;
        for row in BAR_SPEC {
            let want = bar_control_id(row.id);
            let hit = live[at..]
                .iter()
                .position(|(tab, id, cmd)| *tab == row.tab && *id == want && *cmd == row.command);
            assert!(
                hit.is_some(),
                "spec row {}/{}/{} (cmd {}) is missing or out of order in the live bar",
                row.tab,
                row.group,
                row.id,
                row.command
            );
            at += hit.unwrap() + 1;
        }
        // the spec's four contextual animation controls NEVER render (visible: () => false)
        for ctx_id in CONTEXTUAL_CONTROLS {
            let want = bar_control_id(ctx_id);
            assert!(
                !live.iter().any(|(_, id, _)| *id == want),
                "contextual control {ctx_id} must stay unrendered"
            );
        }
        // 111 visible spec rows + the declared-divergence survivors = the live bar
        let spec_ids: Vec<String> = BAR_SPEC.iter().map(|r| bar_control_id(r.id)).collect();
        let extra: Vec<&str> = live
            .iter()
            .filter(|(_, id, _)| !spec_ids.contains(&id.to_string()))
            .map(|(_, id, _)| *id)
            .collect();
        assert_eq!(
            extra.len(),
            17,
            "the survivors are named declared divergences: {extra:?}"
        );
        // the spec's five tabs are all present (file/view are the app's survivor tabs)
        for tab in ["home", "insert", "design", "transitions", "animation"] {
            assert!(tabs.iter().any(|t| t.id == tab), "spec tab {tab} missing");
        }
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
        // no prior transition on the slide → the model default (1.0 s, advance on click)
        assert!((t.duration - 1.0).abs() < 1e-9);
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
        ok_arg("setZoomLevel", "value", "150", &ctx);
        assert_eq!(ctx.zoom.get_untracked(), 150);
        let (w, h) = ctx.pages.sizes.get_untracked()[0];
        let cx = ctx.doc.with_untracked(|d| d.slide_size.cx);
        let cy = ctx.doc.with_untracked(|d| d.slide_size.cy);
        assert_eq!(w, (cx as f64 / raster::EMU_IN * DPI * 1.5).round() as u32);
        assert_eq!(h, (cy as f64 / raster::EMU_IN * DPI * 1.5).round() as u32);
        assert!(refused("setZoomLevel", &ctx).contains("no value="));
        let bad = build_bus()
            .expect("bus builds")
            .exec(&Command::new("setZoomLevel").arg("value", "banana"), &ctx)
            .expect("owned");
        assert!(bad.unwrap_err().contains("not a zoom percent"));
        let big = build_bus()
            .expect("bus builds")
            .exec(&Command::new("setZoomLevel").arg("value", "999"), &ctx)
            .expect("owned");
        assert!(big.unwrap_err().contains("out of range"));
    }

    #[test]
    fn fit_and_slide_list_answer_with_real_effects() {
        let ctx = ctx();
        let detail = ok("fitToPage", &ctx);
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
        let anchors = std::collections::HashMap::new();
        let bullets: std::collections::HashMap<(u32, String), Vec<Option<TextBullet>>> =
            std::collections::HashMap::new();
        let buf = raster::page_rgba(&doc, 0, 640, 360, &anchors, &bullets).expect("slide 1 paints");
        assert!(
            buf.chunks(4)
                .any(|c| (c[0], c[1], c[2]) == (0x2f, 0x54, 0x96)),
            "the title band's #2f5496 fill is painted"
        );
        let buf2 = raster::page_rgba(&doc, 1, 640, 360, &anchors, &bullets).expect("slide 2 paints");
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

    // ── the built-in icon catalog (Insert > Icons) ──

    #[test]
    fn insert_icon_serves_the_built_in_catalog_one_undo_entry() {
        let ctx = ctx();
        let detail = ok("insertIcon", &ctx); // no icon chosen — the FIRST catalog icon
        assert!(detail.starts_with("star icon (#"), "the honest default is star: {detail}");
        let (name, bytes) = ctx.doc.with_untracked(|d| match &d.slides[0].shapes[0] {
            SlideShape::Picture(p) => (p.name.clone(), p.image_data.clone()),
            other => panic!("an icon inserts as the model's picture carrier, got {other:?}"),
        });
        assert_eq!(name, "Icon: star", "the shape carries the icon's marker name");
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            "the bytes are a real PNG (code-native, no asset)"
        );
        assert_eq!(
            ctx.selection.get_untracked(),
            vec!["2".to_string()],
            "the insert selects the icon shape"
        );
        assert_eq!(
            ctx.undo.lock().expect("undo lock").len(),
            1,
            "exactly one undo entry for the insert"
        );
        ok("undo", &ctx);
        assert_eq!(shapes(&ctx), 0, "one undo removes the inserted icon again");
    }

    #[test]
    fn insert_icon_by_name_honors_the_choice_and_refuses_unknown_names() {
        let ctx = ctx();
        let detail = ok_arg("insertIcon", "icon", "moon", &ctx);
        assert!(detail.starts_with("moon icon (#"), "the chosen icon lands: {detail}");
        let name = ctx.doc.with_untracked(|d| match &d.slides[0].shapes[0] {
            SlideShape::Picture(p) => p.name.clone(),
            _ => String::new(),
        });
        assert_eq!(name, "Icon: moon", "the shape carries the chosen icon");
        // An explicit UNKNOWN name refuses honestly, naming the catalog it serves.
        let bus = build_bus().expect("bus builds");
        let reason = match bus.exec(&Command::new("insertIcon").arg("icon", "rocket"), &ctx) {
            Some(Err(reason)) => reason,
            _ => panic!("an unknown icon name must refuse, never fake success"),
        };
        assert!(reason.contains("no icon named \"rocket\""), "{reason}");
        assert!(reason.contains("star"), "the refusal names the catalog ({reason})");
        assert_eq!(shapes(&ctx), 1, "the refusal touched nothing");
    }

    #[test]
    fn the_canvas_paints_the_icon_geometry_not_the_placeholder_box() {
        let ctx = ctx();
        ok("insertIcon", &ctx);
        let px = ctx
            .doc
            .with_untracked(|d| {
                let no_bullets: std::collections::HashMap<(u32, String), Vec<Option<TextBullet>>> =
                    std::collections::HashMap::new();
                raster::page_rgba(d, 0, 320, 180, &std::collections::HashMap::new(), &no_bullets)
                    .expect("the slide raster")
            });
        let dark = px.chunks(4).filter(|p| p[0] < 100 && p[1] < 100 && p[2] < 100).count();
        assert!(dark > 200, "the icon painted real dark ink ({dark} px)");
        // The placeholder box's face color (226,230,236) must NOT appear — an icon is
        // its geometry, never the framed no-decoder box.
        let placeholder = px
            .chunks(4)
            .filter(|p| p[0] == 226 && p[1] == 230 && p[2] == 236)
            .count();
        assert_eq!(placeholder, 0, "the no-decoder box never shows for an icon");
    }

    // ── the format painter: the two-click paint mode ──

    /// Seed the probe's two-shape scene through the REAL bus: the target textbox (id 2,
    /// no fill, 18 pt #1F1F1F ink) and the source shape (id 3, filled #4F81BD), then the
    /// source's ink turned #C00000 by a real textColor click.
    fn painter_scene(ctx: &AppCtx) {
        ok("insertTextBox", ctx); // id 2 — the target
        ok("insertShape", ctx); // id 3 — the source
        ctx.selection.set(vec!["3".into()]);
        ok_arg("textColor", "value", "#c00000", ctx);
        ctx.selection.set(vec![]);
    }

    fn fill_hex(ctx: &AppCtx, id: &str) -> Option<String> {
        ctx.doc.with_untracked(|d| {
            d.slides
                .iter()
                .flat_map(|s| s.shapes.iter())
                .find(|sh| shape_id(sh) == id)
                .and_then(|sh| match sh {
                    SlideShape::TextBox(t) => t.fill.clone(),
                    SlideShape::Connector(c) => c.fill.clone(),
                    _ => None,
                })
                .map(|f| match f {
                    Fill::Solid(c) => c,
                    _ => "gradient".into(),
                })
        })
    }

    fn run_color(ctx: &AppCtx, id: &str) -> Option<String> {
        ctx.doc.with_untracked(|d| {
            d.slides
                .iter()
                .flat_map(|s| s.shapes.iter())
                .find(|sh| shape_id(sh) == id)
                .and_then(|sh| match sh {
                    SlideShape::TextBox(t) => t.text_body.paragraphs[0].runs[0].color.clone(),
                    _ => None,
                })
        })
    }

    #[test]
    fn the_painter_arms_from_a_selected_source_and_refuses_without_one() {
        let ctx = ctx();
        painter_scene(&ctx);
        // Nothing selected: the honest source-first refusal, nothing armed.
        assert!(ctx.painter.lock().expect("lock").is_none(), "starts disarmed");
        let reason = refused("formatPainter", &ctx);
        assert!(
            reason.contains("select the source shape first"),
            "the refusal names the rule ({reason})"
        );
        // With the source selected the SAME command arms the mode.
        ctx.selection.set(vec!["3".into()]);
        let detail = ok("formatPainter", &ctx);
        assert!(detail.contains("armed from shape 3"), "{detail}");
        let capture = ctx.painter.lock().expect("lock").clone();
        assert!(capture.is_some(), "the mode armed");
        let capture = capture.expect("armed");
        assert_eq!(capture.source, "3", "the source id rides the capture");
        assert_eq!(capture.fill.as_ref().map(follow_solid), Some("4f81bd".into()),
            "the source's fill is in the bundle");
        assert_eq!(capture.run.as_ref().and_then(|r| r.color.clone()), Some("C00000".into()),
            "the source's ink is in the bundle");
        // The second click on the same button disarms without touching the doc.
        let before = ctx.serialize().expect("serialize");
        let detail = ok("formatPainter", &ctx);
        assert!(detail.contains("disarmed") || detail.contains("armed"), "{detail}");
        assert!(ctx.painter.lock().expect("lock").is_none(), "the mode disarmed");
        assert_eq!(ctx.serialize().expect("serialize"), before, "the disarm never touched the doc");
    }

    #[test]
    fn the_painter_paints_on_the_second_click_and_one_undo_reverts_it() {
        let ctx = ctx();
        painter_scene(&ctx);
        ctx.selection.set(vec!["3".into()]);
        ok("formatPainter", &ctx); // arm from shape 3
        let depth_before = ctx.undo.lock().expect("lock").len();
        // The second click is a CANVAS click on the target (page 0, shape 2) — the
        // lib.rs handler's paint lane.
        let detail = painter_paint(&ctx, 0, "2").expect("the paint lands");
        assert!(detail.contains("painted shape 3's style onto shape 2"), "{detail}");
        assert_eq!(
            fill_hex(&ctx, "2"),
            Some("4f81bd".into()),
            "the source's fill landed on the target"
        );
        assert_eq!(run_color(&ctx, "2"), Some("C00000".into()),
            "the source's ink landed on the target's run");
        assert_eq!(run_color(&ctx, "3"), Some("C00000".into()),
            "the source keeps its ink");
        assert!(ctx.painter.lock().expect("lock").is_none(), "the paint disarmed the mode");
        assert_eq!(ctx.selection.get_untracked(), vec!["2".to_string()],
            "the target is the selection after the paint");
        // ONE undo entry for the apply.
        let depth_after = ctx.undo.lock().expect("lock").len();
        assert_eq!(depth_after - depth_before, 1, "exactly one undo snapshot for the paint");
        let own = ctx.doc.with_untracked(|d| {
            d.slides[0]
                .shapes
                .iter()
                .find(|sh| shape_id(sh) == "2")
                .map(|sh| {
                    let b = sh.bounds();
                    (shape_text_joined(sh), (b.x, b.y, b.cx, b.cy))
                })
                .expect("the target exists")
        });
        // One undo reverts the paint: the painted fill is gone again and the target's own
        // record is back. (The snapshot bytes also carried the source's ink — but the
        // engine's PPTX serializer, wo-ooxml — OUTSIDE this task's file scope — never
        // writes the run ink into <a:rPr>, so EVERY byte-snapshot undo drops run ink,
        // painter or not. A FINDING, recorded here and in the task notes; the app's fill
        // compensation keeps the paint's visible fill byte-faithful, and that revert is
        // what the undo proof asserts.)
        ok("undo", &ctx);
        assert_eq!(
            ctx.undo.lock().expect("lock").len() + 1,
            depth_after,
            "the undo spent exactly the paint's entry"
        );
        assert_eq!(fill_hex(&ctx, "2"), None, "one undo reverts the painted fill");
        assert_eq!(fill_hex(&ctx, "3"), Some("4f81bd".into()), "the undo left the source's fill alone");
        assert_eq!(
            ctx.doc.with_untracked(|d| {
                d.slides[0]
                    .shapes
                    .iter()
                    .find(|sh| shape_id(sh) == "2")
                    .map(|sh| {
                        let b = sh.bounds();
                        (shape_text_joined(sh), (b.x, b.y, b.cx, b.cy))
                    })
            }),
            Some(own),
            "one undo restores the target's own text and geometry"
        );
    }

    #[test]
    fn the_painter_never_clears_what_the_source_lacked_and_refuses_unpaintable_targets() {
        let ctx = ctx();
        // Source WITHOUT fill (plain textbox 2); target WITH fill (shape 3).
        ok("insertTextBox", &ctx);
        ok("insertShape", &ctx);
        ctx.selection.set(vec!["2".into()]);
        ok("formatPainter", &ctx); // arm from the unfilled textbox 2
        painter_paint(&ctx, 0, "3").expect("the paint lands");
        assert_eq!(
            fill_hex(&ctx, "3"),
            Some("4f81bd".into()),
            "the paint left the fill the source never had"
        );
        // An unpaintable target: the refusal keeps the mode armed, the doc untouched.
        ctx.selection.set(vec!["3".into()]);
        ok("formatPainter", &ctx); // arm from the filled shape 3
        let before = ctx.serialize().expect("serialize");
        let paint = painter_paint(&ctx, 0, "nope");
        assert!(paint.is_err(), "no such shape refuses");
        // A table would refuse too — proven by the shared paint path's kind guard.
        assert!(ctx.painter.lock().expect("lock").is_some(),
            "a refused paint leaves the mode armed");
        assert_eq!(ctx.serialize().expect("serialize"), before, "a refused paint is a no-op");
    }

    #[test]
    fn a_reopened_deck_never_opens_with_a_half_armed_painter() {
        let ctx = ctx();
        painter_scene(&ctx);
        ctx.selection.set(vec!["3".into()]);
        ok("formatPainter", &ctx);
        assert!(ctx.painter.lock().expect("lock").is_some(), "armed");
        // open_bytes is the reset/boot path (the woSetup reset verb runs it).
        let bytes = OoxmlSerializer::new()
            .serialize_pptx(&blank_presentation())
            .expect("blank serializes");
        ctx.open_bytes(&bytes).expect("blank reopens");
        assert!(ctx.painter.lock().expect("lock").is_none(), "the reopen disarmed the painter");
    }

    #[test]
    fn the_transition_sound_lands_clears_and_persists_through_the_saved_bytes() {
        let ctx = ctx();
        // The chooser needs a transition to ride; a silent slide has nothing to clear.
        assert!(refused("setTransitionSound", &ctx).contains("transition"),
            "the bare sound-select names its precondition");
        assert!(ok("setTransitionSoundNone", &ctx).contains("no sound"),
            "sound-none on a silent slide honestly reports nothing to clear");
        // Arm a Fade, open the chooser bare, land a stocked pick through Apply's
        // `value=` dispatch — the real paths the bar and the panel drive.
        ok("setTransitionFade", &ctx);
        let opened = ok("setTransitionSound", &ctx);
        assert!(opened.contains("sound chooser is open"), "{opened}");
        assert!(ok_arg("setTransitionSound", "value", "chime.wav", &ctx).contains("chime.wav"));
        // The SAVED bytes carry the sound: the slide part's <p:transition> holds a
        // named <p:snd>, and the app's own open path reads it back (persistence, not
        // view state).
        let bytes = ctx.serialize().expect("serialize");
        assert_eq!(
            extract_transition_sounds(&bytes).get(&0).map(String::as_str),
            Some("chime.wav"),
            "the saved slide part carries the sound"
        );
        ctx.open_bytes(&bytes).expect("reopen");
        let slide_id = ctx.doc.with_untracked(|d| d.slides[0].id);
        assert_eq!(
            ctx.transition_sound.lock().expect("lock").get(&slide_id).map(String::as_str),
            Some("chime.wav"),
            "the reopened deck carries the sound"
        );
        // sound-none clears it and the NEXT save carries no sound at all.
        assert!(ok("setTransitionSoundNone", &ctx).contains("cleared"));
        assert!(extract_transition_sounds(&ctx.serialize().expect("serialize")).is_empty(),
            "the cleared slide's bytes carry no sound");
        // An empty pick refuses (nothing to land, the chooser stays honest).
        let empty = build_bus().expect("bus builds")
            .exec(&Command::new("setTransitionSound").arg("value", ""), &ctx);
        assert!(matches!(empty, Some(Err(refusal)) if refusal.contains("no sound named")),
            "an empty sound pick refuses");
    }
}

/// Follow a Solid fill to its hex (the tests' read-back helper).
#[cfg(test)]
fn follow_solid(f: &Fill) -> String {
    match f {
        Fill::Solid(c) => c.clone(),
        _ => "gradient".into(),
    }
}

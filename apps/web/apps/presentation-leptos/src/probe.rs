//! Gate hooks for the presentation app — the sheet app's `woProbe` shape (B-SHEET's
//! accepted pattern), applied to the slide deck.
//!
//! Two window functions, registered at boot (the trunk loader is an inline module a
//! probe cannot import, so they land on `window`):
//!
//! * `window.woProbe(what)` — a READ-ONLY view over the slide engine's real state (the
//!   `PptxPresentation` the app drives through `wo-ooxml`): the deck (slide size, slide
//!   list with ids/backgrounds/transitions/shape counts), the current slide with its
//!   shapes (id, kind, position/size in inches, text, fill), the selection, the app's
//!   layout (zoom, canvas pixels) and render state (undo/redo depths, session, status).
//!   Every arm returns JSON (`{"error":…}` on a bad arm name). A probe MUST NOT be able
//!   to mutate the document — that is what makes its reads trustworthy.
//! * `window.woSetup(request)` — the gate's SETUP hook: it loads decks / goes to slides /
//!   selects shapes / inserts shapes THROUGH the app's own paths (the bus for document
//!   mutations, the exact view setters the commands use), so undo history and the repaint
//!   stay exactly what a user's actions would leave behind. Setup is not the effect under
//!   test — the effect is always the command-bar click the probe makes afterwards.

use leptos::prelude::*;
use serde_json::{json, Value};
use wo_editor_shell::command_bus::Command;
use wo_ooxml::model::{PptxPresentation, Slide, SlideBackground, SlideShape, SlideTransition};

use crate::ops::AppCtx;

/// The committed fixture deck (3 slides / 8 shapes, engine-serialized) — the `fixture`
/// setup verb opens it through the app's REAL parse path, synchronously (a setup hook
/// answers in one call; no fetch).
const FIXTURE_PPTX: &[u8] = include_bytes!("../tests/fixture/sample.pptx");

/// The blank one-slide presentation as bytes — what `reset` reopens.
fn blank_bytes() -> Vec<u8> {
    wo_ooxml::OoxmlSerializer::new()
        .serialize_pptx(&crate::ops::blank_presentation())
        .unwrap_or_default()
}

/// Bounds in inches (the model keeps EMU; the app's own status line speaks inches).
fn inches(emu: i64) -> f64 {
    emu as f64 / crate::raster::EMU_IN
}

/// A shape's kind as a stable probe string (the variant name, lowercased).
fn kind_name(shape: &SlideShape) -> &'static str {
    match shape {
        SlideShape::TextBox(_) => "textbox",
        SlideShape::Picture(_) => "picture",
        SlideShape::Placeholder(_) => "placeholder",
        SlideShape::Table(_) => "table",
        SlideShape::Connector(_) => "connector",
        SlideShape::Chart(_) => "chart",
        SlideShape::SmartArt(_) => "smartart",
    }
}

/// A fill as a probe string: `#rrggbb` for a solid (the model stores the color WITHOUT
/// the hash — the probes report the UI-facing spelling), `"gradient"` for a gradient.
fn fill_name(fill: &Option<wo_ooxml::model::Fill>) -> Value {
    match fill {
        Some(wo_ooxml::model::Fill::Solid(c)) => json!(format!("#{c}")),
        Some(wo_ooxml::model::Fill::Gradient(_)) => json!("gradient"),
        None => Value::Null,
    }
}

/// The shape's editable text, paragraphs joined with " / " (the same summary the
/// slide-text panel shows).
fn shape_text(shape: &SlideShape) -> String {
    crate::raster::shape_text(shape).join(" / ")
}

/// A run as JSON: the text-format truth a font-family click writes (the flag booleans,
/// the size in points, the paint colors). `p` is the run's paragraph index.
fn run_json(p: usize, r: &wo_ooxml::model::DocxRun) -> Value {
    json!({
        "p": p,
        "text": r.text,
        "bold": r.bold,
        "italic": r.italic,
        "underline": r.underline.is_some(),
        "strikethrough": r.strikethrough,
        "font_pt": r.font_size.map(|s| f64::from(s) / 100.0),
        "color": r.color.as_ref().map(|c| format!("#{c}")),
        "highlight": r.highlight.as_ref().map(|c| format!("#{c}")),
    })
}

/// A paragraph's properties as JSON: the paragraph-format truth a paragraph-family click
/// writes (alignment, the left indent in twips, the line spacing, the text direction).
fn para_props(p: &wo_ooxml::model::DocxParagraph) -> Value {
    json!({
        "alignment": p.properties.alignment
            .map(|a| format!("{a:?}").to_lowercase()),
        "indent_left": p.properties.indent_left,
        "spacing_line": p.properties.spacing_line,
        "bidi": p.properties.bidi,
    })
}

/// One shape as JSON: id, kind, position + size in inches, text, fill — plus the
/// variant-specific detail a probe may want to assert (chart type, connector geometry,
/// placeholder type, arrows) and the text-bearing shapes' run/paragraph truth. `anchor`
/// is the shape's `a:bodyPr` vertical anchor from the app's body-anchor map (null when
/// the frame carries none); `bullets` is the paragraphs' bullet truth from the app's
/// bullet map (null / all-null entries when the paragraphs carry none).
fn shape_json(
    shape: &SlideShape,
    anchor: Option<&str>,
    bullets: Option<&[Option<wo_ooxml::model::TextBullet>]>,
) -> Value {
    let b = shape.bounds();
    let mut v = json!({
        "id": crate::ops::shape_id(shape),
        "kind": kind_name(shape),
        "x_in": inches(b.x),
        "y_in": inches(b.y),
        "w_in": inches(b.cx),
        "h_in": inches(b.cy),
        "text": shape_text(shape),
        "fill": fill_name(shape_fill(shape)),
        "anchor": anchor,
        "bullets": bullets.map(|bs| {
            bs.iter().map(bullet_json).collect::<Vec<_>>()
        }),
        "effect": effect_json(shape_effect(shape)),
    });
    let obj = v.as_object_mut().expect("shape json is an object");
    match shape {
        SlideShape::TextBox(tb) => {
            obj.insert(
                "runs".into(),
                json!(tb.text_body.paragraphs.iter().enumerate()
                    .flat_map(|(p, par)| par.runs.iter().map(move |r| run_json(p, r)))
                    .collect::<Vec<_>>()),
            );
            obj.insert(
                "paras".into(),
                json!(tb.text_body.paragraphs.iter().map(para_props).collect::<Vec<_>>()),
            );
        }
        SlideShape::Picture(p) => {
            obj.insert("name".into(), json!(p.name));
            // A built-in icon names itself + its geometry provenance (the catalog's
            // preset, its command count, and whether it really carries a PNG).
            if let Some(icon) = crate::icons::from_picture_name(&p.name) {
                obj.insert("icon".into(), json!(icon.name));
                obj.insert("prst".into(), icon.prst.map(|p| json!(p)).unwrap_or(Value::Null));
                obj.insert("icon_commands".into(), json!(crate::icons::command_count(icon)));
                let png_magic = p.image_data.starts_with(&[0x89, b'P', b'N', b'G']);
                obj.insert("png".into(), json!(png_magic));
                let dims = if p.image_data.len() >= 24 {
                    (
                        u32::from_be_bytes(p.image_data[16..20].try_into().unwrap_or([0; 4])),
                        u32::from_be_bytes(p.image_data[20..24].try_into().unwrap_or([0; 4])),
                    )
                } else {
                    (0, 0)
                };
                obj.insert("png_px".into(), json!([dims.0, dims.1]));
            }
        }
        SlideShape::Placeholder(ph) => {
            obj.insert("placeholder_type".into(), json!(ph.placeholder_type));
            if let Some(b) = ph.text_body.as_ref() {
                obj.insert(
                    "runs".into(),
                    json!(b.paragraphs.iter().enumerate()
                        .flat_map(|(p, par)| par.runs.iter().map(move |r| run_json(p, r)))
                        .collect::<Vec<_>>()),
                );
                obj.insert(
                    "paras".into(),
                    json!(b.paragraphs.iter().map(para_props).collect::<Vec<_>>()),
                );
            }
        }
        SlideShape::Table(_) | SlideShape::SmartArt(_) => {}
        SlideShape::Connector(c) => {
            obj.insert("connector_type".into(), json!(c.connector_type.to_string()));
            obj.insert("line_width_emu".into(), json!(c.line_width));
            obj.insert("start_arrow".into(), json!(c.has_start_arrow));
            obj.insert("end_arrow".into(), json!(c.has_end_arrow));
        }
        SlideShape::Chart(c) => {
            obj.insert("chart_type".into(), json!(c.chart_type));
        }
    }
    v
}

fn shape_fill(shape: &SlideShape) -> &Option<wo_ooxml::model::Fill> {
    match shape {
        SlideShape::TextBox(s) => &s.fill,
        SlideShape::Placeholder(s) => &s.fill,
        SlideShape::Connector(s) => &s.fill,
        _ => &None,
    }
}

/// A shape's quick-style effect set (`a:effectLst`), when the model carries one.
fn shape_effect(shape: &SlideShape) -> Option<&wo_ooxml::model::EffectList> {
    match shape {
        SlideShape::TextBox(s) => s.effect.as_ref(),
        SlideShape::Placeholder(s) => s.effect.as_ref(),
        SlideShape::Picture(s) => s.effect.as_ref(),
        SlideShape::Connector(s) => s.effect.as_ref(),
        _ => None,
    }
}

/// One paragraph's bullet as JSON: `{"kind":"none"}` for an explicit `a:buNone`, the
/// `char` bullet with its glyph, the `autonum` bullet with its scheme + start, `null`
/// when the paragraph declares no bullet at all.
fn bullet_json(b: &Option<wo_ooxml::model::TextBullet>) -> Value {
    match b {
        None => Value::Null,
        Some(wo_ooxml::model::TextBullet::None) => json!({ "kind": "none" }),
        Some(wo_ooxml::model::TextBullet::Char { character, .. }) => {
            json!({ "kind": "char", "character": character })
        }
        Some(wo_ooxml::model::TextBullet::AutoNum {
            auto_num_type,
            start_at,
            ..
        }) => json!({
            "kind": "autonum",
            "type": auto_num_type,
            "start_at": start_at,
        }),
    }
}

/// A shape's effect set as JSON (null when the shape carries none): the shadow's EMU
/// deltas + color, the glow's radius + color, the reflection's blur + direction — the
/// quick-styles presets' engine truth.
fn effect_json(e: Option<&wo_ooxml::model::EffectList>) -> Value {
    let Some(e) = e else { return Value::Null };
    json!({
        "shadow": e.shadow.as_ref().map(|s| json!({
            "dx_emu": s.dx,
            "dy_emu": s.dy,
            "blur_emu": s.blur_radius,
            "color": format!("#{}", s.color),
            "opacity": s.opacity,
        })),
        "glow": e.glow.as_ref().map(|g| json!({
            "radius_emu": g.radius,
            "color": format!("#{}", g.color),
            "opacity": g.opacity,
        })),
        "reflection": e.reflection.as_ref().map(|r| json!({
            "blur_emu": r.blur_radius,
            "start_opacity": r.start_opacity,
            "end_pos": r.end_pos,
            "direction": format!("{:?}", r.direction).to_lowercase(),
        })),
    })
}

/// A slide's background as JSON (`null` when the slide paints the plain white default);
/// the gradient stops carry their real colors (what the bg-color-start/end combos write).
fn background_json(bg: &Option<SlideBackground>) -> Value {
    match bg {
        None => Value::Null,
        Some(b) => json!({
            "type": serde_json::to_value(&b.background_type).unwrap_or(Value::Null),
            "color": b.color.as_ref().map(|c| format!("#{c}")).unwrap_or_default(),
            "gradient_stops": b.gradient_stops.as_ref().map(|stops| {
                stops.iter().map(|s| json!({
                    "color": format!("#{}", s.color),
                    "position": s.position,
                })).collect::<Vec<_>>()
            }),
            "has_gradient_stops": b.gradient_stops.as_ref().map(|s| !s.is_empty()),
            "has_image": b.image_data.is_some(),
        }),
    }
}

/// A slide's transition as JSON (`null` when the slide has none) — the engine's own
/// serialized enum (effect names are the model's variant names), plus the app's
/// transition-sound field (the flat engine struct carries none — the app's own
/// per-slide map does; see [`crate::ops::AppCtx::transition_sound`]).
fn transition_json(t: &Option<SlideTransition>, sound: Option<&str>) -> Value {
    match t {
        None => Value::Null,
        Some(tr) => {
            let mut v = serde_json::to_value(tr).unwrap_or(Value::Null);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("sound".into(), sound.map(|s| json!(s)).unwrap_or(Value::Null));
            }
            v
        }
    }
}

/// A slide WITHOUT the shape bodies: identity, background, transition (+ sound),
/// animation count, shape count — the `deck` arm's row per slide.
fn slide_row(slide: &Slide, index: usize, current: usize, sound: Option<&str>) -> Value {
    json!({
        "index": index,
        "current": index == current,
        "id": slide.id,
        "name": slide.name,
        "layout_id": slide.layout_id,
        "master_id": slide.master_id,
        "background": background_json(&slide.background),
        "transition": transition_json(&slide.transition, sound),
        "animations": slide.animations.len(),
        "shapes": slide.shapes.len(),
    })
}

/// The deck's theme as JSON (`null` when the deck carries none) — the theme buttons'
/// engine truth: the preset's name + its identity accent1 (the 12-color scheme's 5th slot).
fn theme_json(t: &Option<wo_ooxml::model::Theme>) -> Value {
    match t {
        None => Value::Null,
        Some(t) => json!({
            "name": t.name,
            "scheme_name": t.color_scheme.name,
            "accent1": t.color_scheme.colors.get(4).map(|c| format!("#{}", c.color)),
        }),
    }
}

/// The whole deck: slide size (EMU + inches), the slide rows, the current slide, the
/// count, the theme. THE truth arm — everything else is a focused view over the same
/// document.
fn deck_json(ctx: &AppCtx) -> Value {
    let sounds = ctx.transition_sound.lock().expect("transition-sound lock");
    ctx.doc.with_untracked(|d| {
        let current = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
        json!({
            "slide_size": {
                "cx_emu": d.slide_size.cx,
                "cy_emu": d.slide_size.cy,
                "w_in": inches(d.slide_size.cx),
                "h_in": inches(d.slide_size.cy),
            },
            "current": current,
            "slide_count": d.slides.len(),
            "masters": d.slide_masters.len(),
            "theme": theme_json(&d.theme),
            "slides": d.slides.iter().enumerate()
                .map(|(i, s)| slide_row(s, i, current, sounds.get(&s.id).map(String::as_str)))
                .collect::<Vec<_>>(),
        })
    })
}

/// The CURRENT slide with its full shape bodies (position/size/text/fill/runs per shape)
/// and its animation records (what the animation-tab clicks write).
fn slide_json(ctx: &AppCtx) -> Value {
    let sounds = ctx.transition_sound.lock().expect("transition-sound lock");
    ctx.doc.with_untracked(|d| {
        let cur = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
        let Some(s) = d.slides.get(cur) else { return json!({"error": "no slide"}) };
        let anchors = ctx.body_anchor.lock().expect("body-anchor lock");
        let bullets = ctx.body_bullets.lock().expect("body-bullets lock");
        let mut v = slide_row(s, cur, cur, sounds.get(&s.id).map(String::as_str));
        let obj = v.as_object_mut().expect("slide json is an object");
        obj.insert("shapes_detail".into(), json!(s.shapes.iter().map(|sh| {
            shape_json(
                sh,
                anchors.get(&(s.id, crate::ops::shape_id(sh))).map(String::as_str),
                bullets.get(&(s.id, crate::ops::shape_id(sh))).map(Vec::as_slice),
            )
        }).collect::<Vec<_>>()));
        obj.insert(
            "animations_detail".into(),
            json!(s.animations.iter().map(|a| json!({
                "id": a.id,
                "effect": a.effect,
                "category": a.category,
                "target": a.target,
                "start": a.start,
                "duration": a.duration,
                "delay": a.delay,
            })).collect::<Vec<_>>()),
        );
        v
    })
}

/// Find a shape by id: current slide first, then the whole deck (selection is global).
fn find_shape<'d>(d: &'d PptxPresentation, cur: usize, id: &str) -> Option<(usize, &'d SlideShape)> {
    if let Some(s) = d.slides.get(cur) {
        if let Some(sh) = s.shapes.iter().find(|sh| crate::ops::shape_id(sh) == id) {
            return Some((cur, sh));
        }
    }
    for (i, s) in d.slides.iter().enumerate() {
        if let Some(sh) = s.shapes.iter().find(|sh| crate::ops::shape_id(sh) == id) {
            return Some((i, sh));
        }
    }
    None
}

/// The selection: the shape ids and their full records, with the slide each sits on.
fn selection_json(ctx: &AppCtx) -> Value {
    let ids = ctx.selection.get_untracked();
    ctx.doc.with_untracked(|d| {
        let cur = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
        let anchors = ctx.body_anchor.lock().expect("body-anchor lock");
        let bullets = ctx.body_bullets.lock().expect("body-bullets lock");
        let shapes: Vec<Value> = ids
            .iter()
            .filter_map(|id| {
                find_shape(d, cur, id).map(|(si, sh)| {
                    let mut v = shape_json(
                        sh,
                        anchors
                            .get(&(d.slides[si].id, crate::ops::shape_id(sh)))
                            .map(String::as_str),
                        bullets
                            .get(&(d.slides[si].id, crate::ops::shape_id(sh)))
                            .map(Vec::as_slice),
                    );
                    v.as_object_mut()
                        .expect("shape json is an object")
                        .insert("slide".into(), json!(si));
                    v
                })
            })
            .collect();
        json!({
            "slide": cur,
            "ids": ids,
            "count": shapes.len(),
            "shapes": shapes,
        })
    })
}

/// The app's layout truth: the zoom percent, whether the slide list shows, and the
/// pixel size the slide canvas is painted at (what a zoom/fit effect must move).
fn layout_json(ctx: &AppCtx) -> Value {
    let zoom = ctx.zoom.get_untracked();
    let slide_list = ctx.slide_list.get_untracked();
    let (w, h) = ctx
        .pages
        .sizes
        .get_untracked()
        .first()
        .copied()
        .unwrap_or((0, 0));
    let (sw, sh) = ctx.doc.with_untracked(|d| {
        (
            inches(d.slide_size.cx),
            inches(d.slide_size.cy),
        )
    });
    json!({
        "zoom": zoom,
        "slide_list": slide_list,
        "slide_in": [sw, sh],
        "canvas_px": [w, h],
    })
}

/// The app's render/session state: undo/redo depths, the shape-clipboard depth, the
/// docserver session, the status. (The clipboard depth is what copy/cut/paste really move
/// — the deck alone cannot show a copy.)
fn render_json(ctx: &AppCtx) -> Value {
    json!({
        "undo_depth": ctx.undo.lock().expect("undo lock").len(),
        "redo_depth": ctx.redo.lock().expect("redo lock").len(),
        "clipboard": ctx.clipboard.lock().expect("clipboard lock").len(),
        "session": ctx.session.get(),
        "status": ctx.status.get_untracked(),
    })
}

/// The live command bar at the CURRENT edit-mode state: each visible tab's control ids +
/// commands in render order, plus the pinned BAR_SPEC rows (tab/group/id/command) and the
/// spec's contextual controls + edit-gated tabs. The ribbon gate cross-checks this
/// against the DOM — the placement (tab/group) truth the shell's flat panel cannot carry.
fn bar_json(ctx: &AppCtx) -> Value {
    let edit_mode = ctx.edit_mode.get_untracked();
    json!({
        "edit_mode": edit_mode,
        "tabs": crate::ops::bar_tabs_visible(edit_mode)
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "label": t.label,
                    "controls": t
                        .controls
                        .iter()
                        .filter(|c| c.command().is_some())
                        .map(|c| json!({ "id": c.id, "command": c.command() }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>(),
        "spec": crate::ops::BAR_SPEC
            .iter()
            .map(|r| json!({
                "tab": r.tab,
                "group": r.group,
                "id": r.id,
                "command": r.command,
            }))
            .collect::<Vec<_>>(),
        "contextual": crate::ops::CONTEXTUAL_CONTROLS,
        "gated_tabs": crate::ops::EDIT_GATED_TABS,
    })
}

/// `woProbe(what)` — the arms. Unknown arms answer `{"error": …}`, never a guess.
pub fn probe(what: &str, ctx: &AppCtx) -> String {
    let arm = what.trim();
    if let Some(id) = arm.strip_prefix("shape:") {
        return single_shape(id, ctx);
    }
    match arm {
        "deck" => serde_json::to_string(&deck_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "slide" => serde_json::to_string(&slide_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "selection" => {
            serde_json::to_string(&selection_json(ctx)).unwrap_or_else(|e| err(&e.to_string()))
        }
        "layout" => serde_json::to_string(&layout_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "render" => serde_json::to_string(&render_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "bar" => serde_json::to_string(&bar_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "painter" => {
            serde_json::to_string(&painter_json(ctx)).unwrap_or_else(|e| err(&e.to_string()))
        }
        "find" => serde_json::to_string(&find_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "player" => serde_json::to_string(&player_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "icons" => serde_json::to_string(&icons_json()).unwrap_or_else(|e| err(&e.to_string())),
        other => err(&format!("unknown probe {other}")),
    }
}

/// `woProbe("find")` — the find plane's cursor truth: no cursor, or the live term, its
/// deck-wide hit count, the position the cursor sits on (1-based), and the stop it
/// names (slide + shape id — the shape the find SELECTED). A read, never a mutation.
fn find_json(ctx: &AppCtx) -> Value {
    let cur = ctx.find_cursor.lock().expect("find-cursor lock");
    match cur.as_ref() {
        None => json!({ "active": false, "term": Value::Null, "hits": 0, "pos": 0 }),
        Some(c) => {
            let stop = c.stops.get(c.pos);
            json!({
                "active": true,
                "term": c.term,
                "hits": c.stops.len(),
                "pos": c.pos + 1,
                "slide": stop.map(|(si, _, _)| si + 1),
                "shape": stop.map(|(_, _, id)| id),
            })
        }
    }
}

/// `woProbe("painter")` — the format painter's armed truth: disarmed, or armed with the
/// source id and the captured bundle (fill / stroke / the captured run ink).
fn painter_json(ctx: &AppCtx) -> Value {
    match crate::ops::painter_armed(ctx) {
        None => json!({ "armed": false }),
        Some(c) => json!({
            "armed": true,
            "source": c.source,
            "fill": fill_name(&c.fill),
            "line_width_emu": c.line_width,
            "start_arrow": c.start_arrow,
            "end_arrow": c.end_arrow,
            "run": c.run.as_ref().map(|r| json!({
                "bold": r.bold,
                "italic": r.italic,
                "underline": r.underline.is_some(),
                "strikethrough": r.strikethrough,
                "font": r.font,
                "font_pt": r.font_size.map(|s| f64::from(s) / 100.0),
                "color": r.color.as_ref().map(|h| format!("#{h}")),
                "highlight": r.highlight.as_ref().map(|h| format!("#{h}")),
            })),
        }),
    }
}

/// `woProbe("player")` — the slideshow player's truth: whether the full-screen show is
/// live, the slide it is staged on (1-based; 0 when down), and the deck's slide count.
/// A read, never a mutation.
fn player_json(ctx: &AppCtx) -> Value {
    let p = ctx.player.get_untracked();
    json!({
        "active": p.active,
        "slide": if p.active { p.slide + 1 } else { 0 },
        "count": ctx.slide_count(),
    })
}

/// `woProbe("icons")` — the built-in icon catalog: its size (the `>= 12` floor), the
/// palette names in order (the default is the first), and each icon's DrawingML preset
/// provenance. Code-native data — the probe reads the catalog the insert op serves.
fn icons_json() -> Value {
    json!({
        "count": crate::icons::count(),
        "default": crate::icons::default_icon().name,
        "names": crate::icons::catalog().iter().map(|i| i.name).collect::<Vec<_>>(),
        "presets": crate::icons::catalog().iter()
            .map(|i| (i.name.to_string(), i.prst.map(|p| json!(p)).unwrap_or(Value::Null)))
            .collect::<serde_json::Map<String, Value>>(),
    })
}

/// `woProbe("shape:7")` — one shape's full record (with the slide it sits on), or
/// `{"id":…, "missing":true}` when no slide carries it.
fn single_shape(id: &str, ctx: &AppCtx) -> String {
    let id = id.trim();
    let out = ctx.doc.with_untracked(|d| {
        let cur = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
        let anchors = ctx.body_anchor.lock().expect("body-anchor lock");
        let bullets = ctx.body_bullets.lock().expect("body-bullets lock");
        find_shape(d, cur, id).map(|(si, sh)| {
            let mut v = shape_json(
                sh,
                anchors
                    .get(&(d.slides[si].id, crate::ops::shape_id(sh)))
                    .map(String::as_str),
                bullets
                    .get(&(d.slides[si].id, crate::ops::shape_id(sh)))
                    .map(Vec::as_slice),
            );
            v.as_object_mut()
                .expect("shape json is an object")
                .insert("slide".into(), json!(si));
            v
        })
    });
    let out = out.unwrap_or_else(|| json!({ "id": id, "missing": true }));
    serde_json::to_string(&out).unwrap_or_else(|e| err(&e.to_string()))
}

fn err(message: &str) -> String {
    serde_json::to_string(&json!({ "error": message }))
        .unwrap_or_else(|_| "{\"error\":\"probe json failed\"}".to_string())
}

// ── the gate's SETUP hook ────────────────────────────────────────────────────────────────

/// `woSetup(request)` verbs — document mutations go through the REAL bus
/// ([`crate::ops::build_bus`]), view changes through the exact setters the commands use,
/// so undo history and the repaint stay what a user's actions would leave behind:
///   reset             reopen the BLANK one-slide presentation, restore the view defaults
///   fixture           reopen the committed sample deck (3 slides / 8 shapes)
///   reload            serialize the live deck and reopen ITS OWN bytes (the save/reload
///                     round-trip through the app's real save + open paths)
///   slide <n>         go to slide n (1-based; clears the selection, like navigation does)
///   select <id|none|all>   select one shape by id, clear, or select the slide's shapes
///   place <id> x=<in> y=<in>   move the shape onto the exact spot through the REAL
///                     moveShape path (the delta computed against its live bounds)
///   insert <kind>     textbox|shape|connector|chart — a real insert on the current slide
///   add-slide         a real addSlide on the current slide
pub fn setup(request: &str, ctx: &AppCtx) -> String {
    let mut parts = request.split_whitespace();
    let verb = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest = request.trim()[verb.len().min(request.trim().len())..]
        .trim()
        .to_string();
    match verb.as_str() {
        "reset" => match ctx.open_bytes(&blank_bytes()) {
            Err(e) => format!("setup — reopen failed: {e}"),
            Ok(detail) => {
                // The view state is app-local (the deck carries none of it): restore the
                // boot defaults so every probe starts identical.
                ctx.zoom.set(100);
                ctx.slide_list.set(true);
                ctx.session.clear();
                ctx.sound_chooser.set(false);
                ctx.anim_pane.set(false);
                ctx.player.set(crate::ops::PlayerState::default());
                format!("setup ok — blank presentation reopened ({detail})")
            }
        },
        "fixture" => match ctx.open_bytes(FIXTURE_PPTX) {
            Err(e) => format!("setup — fixture failed: {e}"),
            Ok(detail) => {
                ctx.zoom.set(100);
                ctx.slide_list.set(true);
                format!("setup ok — sample deck reopened ({detail})")
            }
        },
        "reload" => match ctx.serialize() {
            Err(e) => format!("setup — save failed: {e}"),
            Ok(bytes) => match ctx.open_bytes(&bytes) {
                Err(e) => format!("setup — reload failed: {e}"),
                Ok(detail) => {
                    format!("setup ok — deck reloaded through its own saved bytes ({detail})")
                }
            },
        },
        "slide" => match rest.trim().parse::<usize>() {
            Ok(n) if n >= 1 && n <= ctx.slide_count() => {
                ctx.current.set(n - 1);
                ctx.selection.set(vec![]);
                ctx.sync_selection_overlay();
                format!("setup ok — viewing slide {} of {}", n, ctx.slide_count())
            }
            _ => format!(
                "setup — {:?} is not a slide in 1..={} ",
                rest.trim(),
                ctx.slide_count()
            ),
        },
        "select" => {
            let want = rest.trim();
            match want {
                "none" => {
                    ctx.selection.set(vec![]);
                    ctx.sync_selection_overlay();
                    "setup ok — selection cleared".into()
                }
                "all" => {
                    let cur = ctx.current.get_untracked();
                    let ids: Vec<String> = ctx.doc.with_untracked(|d| {
                        d.slides
                            .get(cur)
                            .map(|s| s.shapes.iter().map(crate::ops::shape_id).collect())
                            .unwrap_or_default()
                    });
                    let n = ids.len();
                    ctx.selection.set(ids);
                    ctx.sync_selection_overlay();
                    format!("setup ok — {n} shape(s) selected on slide {}", cur + 1)
                }
                id => setup_select(ctx, id),
            }
        }
        "place" => {
            // place <id> x=<in> y=<in> — the shape lands on the exact spot through the
            // REAL moveShape path (selection included, undo history included): the dx/dy
            // is computed against its live bounds, then dispatched on the bus.
            let mut toks = rest.split_whitespace();
            let Some(id) = toks.next() else {
                return "setup — place needs an id".into();
            };
            let mut x = None;
            let mut y = None;
            for tok in toks {
                if let Some((k, v)) = tok.split_once('=') {
                    match k {
                        "x" => x = v.parse::<f64>().ok(),
                        "y" => y = v.parse::<f64>().ok(),
                        _ => {}
                    }
                }
            }
            let (Some(x), Some(y)) = (x, y) else {
                return "setup — place needs x=<inches> y=<inches>".into();
            };
            let at = ctx.doc.with_untracked(|d| {
                let cur = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
                find_shape(d, cur, id)
                    .map(|(_, sh)| sh.bounds())
                    .map(|b| (b.x as f64 / crate::raster::EMU_IN, b.y as f64 / crate::raster::EMU_IN))
            });
            let Some((fx, fy)) = at else {
                return format!("setup — no shape {id:?} in the deck");
            };
            let sel = setup_select(ctx, id);
            if !sel.starts_with("setup ok") {
                return sel;
            }
            run_setup_command_args(
                "moveShape",
                &[("dx", format!("{}", x - fx)), ("dy", format!("{}", y - fy))],
                ctx,
            )
        }
        "insert" => {
            let cmd = match rest.trim() {
                "textbox" => "insertTextBox",
                "shape" => "insertShape",
                "connector" => "insertConnectorStraight",
                "chart" => "insertChart",
                "icon" => "insertIcon",
                other => return format!("setup — unknown insert kind {other:?} (textbox/shape/connector/chart/icon)"),
            };
            run_setup_command(cmd, ctx)
        }
        "add-slide" => run_setup_command("addSlide", ctx),
        // `sound <name|none>` — the transition sound, through the REAL bus ops (the
        // chooser's Apply path): a name lands it on the current slide's transition,
        // `none` clears it. Needs an armed transition, exactly like the bar's flow.
        "sound" => {
            let want = rest.trim();
            if want.is_empty() || want == "none" {
                run_setup_command("setTransitionSoundNone", ctx)
            } else {
                run_setup_command_args("setTransitionSound", &[("value", want.to_string())], ctx)
            }
        }
        other => format!("setup — unknown verb {other:?} (reset/fixture/slide/select/insert/add-slide/sound)"),
    }
}

/// One setup mutation through the REAL bus (the same dispatch a bar click runs).
fn run_setup_command(name: &str, ctx: &AppCtx) -> String {
    run_setup_command_args(name, &[], ctx)
}

/// The same, with `key=value` arguments (the bar's select controls dispatch this shape).
fn run_setup_command_args(name: &str, args: &[(&str, String)], ctx: &AppCtx) -> String {
    let bus = match crate::ops::build_bus() {
        Ok(b) => b,
        Err(e) => return format!("setup — bus: {e}"),
    };
    let mut cmd = Command::new(name);
    for (k, v) in args {
        cmd = cmd.arg(*k, v.clone());
    }
    match bus.exec(&cmd, ctx) {
        Some(Ok(detail)) => format!("setup ok — {detail}"),
        Some(Err(reason)) => format!("setup — {name} refused: {reason}"),
        None => format!("setup — {name} not owned by any module (bug)"),
    }
}

/// `select <id>` — the selection the setup verbs share (place selects before it moves).
fn setup_select(ctx: &AppCtx, id: &str) -> String {
    let known = ctx.doc.with_untracked(|d| {
        let cur = ctx.current.get_untracked();
        find_shape(d, cur, id).is_some()
    });
    if !known {
        return format!("setup — no shape {id:?} in the deck");
    }
    ctx.selection.set(vec![id.to_string()]);
    ctx.sync_selection_overlay();
    format!("setup ok — shape {id} selected")
}

// ── tests ────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    /// A real bus dispatch that must succeed (the seeds the probes' setup verbs run).
    fn exec_ok(cmd: &str, ctx: &AppCtx) -> String {
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new(cmd), ctx)
        {
            Some(Ok(detail)) => detail,
            Some(Err(reason)) => panic!("{cmd} refused: {reason}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    fn read(what: &str, ctx: &AppCtx) -> Value {
        let out = probe(what, ctx);
        serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("{what} did not return JSON ({e}): {out}"))
    }

    fn ok_setup(request: &str, ctx: &AppCtx) -> String {
        let out = setup(request, ctx);
        assert!(out.starts_with("setup ok"), "{request:?} → {out}");
        out
    }

    #[test]
    fn deck_reports_slide_size_rows_and_current() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        let d = read("deck", &ctx);
        assert_eq!(d["slide_count"], 3, "the fixture deck has 3 slides");
        assert_eq!(d["slides"].as_array().map(Vec::len), Some(3));
        assert_eq!(d["slides"][0]["shapes"], 2, "slide 1 carries 2 shapes");
        assert_eq!(d["slides"][1]["shapes"], 4, "slide 2 carries 4 shapes");
        assert_eq!(d["slides"][2]["shapes"], 2, "slide 3 carries a text box + a chart");
        assert_eq!(d["slides"][0]["current"], true, "boot lands on slide 1");
        assert_eq!(d["current"], 0);
        let w = d["slide_size"]["w_in"].as_f64().unwrap_or(0.0);
        assert!(
            (w - 13.333).abs() < 0.01,
            "the fixture is widescreen 13.33 in ({w})"
        );
    }

    #[test]
    fn slide_reports_the_current_slide_with_shape_bodies() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        ok_setup("slide 2", &ctx);
        let s = read("slide", &ctx);
        assert_eq!(s["index"], 1, "the current slide is the second");
        let shapes = s["shapes_detail"].as_array().expect("shapes_detail");
        assert_eq!(shapes.len(), 4);
        assert_eq!(shapes[0]["id"], "4");
        assert_eq!(shapes[0]["kind"], "textbox");
        assert!(
            shapes[0]["x_in"].as_f64().unwrap_or(-1.0) >= 0.0,
            "positions are real inches"
        );
        let conn = shapes.iter().find(|sh| sh["kind"] == "connector").expect("fixture slide 2 has a connector");
        assert_eq!(conn["id"], "7");
        assert_eq!(conn["connector_type"], "straightConnector1");
        assert_eq!(conn["end_arrow"], true);
    }

    #[test]
    fn shape_arm_reads_one_shape_and_reports_missing() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        let sh = read("shape:7", &ctx);
        assert_eq!(sh["id"], "7");
        assert_eq!(sh["kind"], "connector");
        assert_eq!(sh["slide"], 1, "shape 7 sits on slide 2 (0-based)");
        let missing = read("shape:999", &ctx);
        assert_eq!(missing["missing"], true, "an unknown id says so");
    }

    #[test]
    fn selection_reports_ids_and_records() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        assert_eq!(read("selection", &ctx)["count"], 0, "nothing selected at boot");
        ok_setup("select 2", &ctx);
        let sel = read("selection", &ctx);
        assert_eq!(sel["ids"], json!(["2"]));
        assert_eq!(sel["count"], 1);
        assert_eq!(sel["shapes"][0]["kind"], "textbox");
        ok_setup("select all", &ctx);
        assert_eq!(read("selection", &ctx)["count"], 2, "slide 1 has 2 shapes");
        ok_setup("select none", &ctx);
        assert_eq!(read("selection", &ctx)["count"], 0);
        assert!(setup("select 42", &ctx).contains("no shape"));
    }

    #[test]
    fn layout_reports_zoom_slide_list_and_canvas_pixels() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        ctx.set_sizes();
        let l = read("layout", &ctx);
        assert_eq!(l["zoom"], 100);
        assert_eq!(l["slide_list"], true);
        let w = l["canvas_px"][0].as_u64().unwrap_or(0);
        assert!(w > 0, "the canvas has a real width ({w})");
        // The slide size in EMU at 96 dpi and 100 % zoom — the geometry the app paints at.
        let cx = wo_ooxml::model::SlideSize::widescreen().cx;
        let expect = ((cx as f64 / crate::raster::EMU_IN) * crate::ops::DPI).round() as u64;
        assert_eq!(w, expect, "canvas width follows the slide size at this zoom");
    }

    #[test]
    fn render_reports_undo_redo_session_and_status() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        exec_ok("addSlide", &ctx);
        let r = read("render", &ctx);
        assert_eq!(r["undo_depth"], 1, "the addSlide seed is undoable");
        assert_eq!(r["redo_depth"], 0);
        assert!(r["session"].is_null(), "no docserver session on the gate");
    }

    #[test]
    fn probe_arms_are_read_only() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        exec_ok("insertTextBox", &ctx);
        let before = read("deck", &ctx).to_string();
        for arm in ["deck", "slide", "selection", "layout", "render"] {
            let _ = probe(arm, &ctx);
        }
        let _ = probe("shape:2", &ctx);
        assert_eq!(read("deck", &ctx).to_string(), before, "no probe arm may mutate");
        assert_eq!(read("render", &ctx)["undo_depth"], 1, "probes leave no undo entries");
    }

    #[test]
    fn setup_reset_reopens_blank_and_restores_the_view() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        exec_ok("insertTextBox", &ctx);
        ctx.zoom.set(200);
        ctx.slide_list.set(false);
        ok_setup("reset", &ctx);
        let d = read("deck", &ctx);
        assert_eq!(d["slide_count"], 1, "reset reopens the blank one-slide deck");
        assert_eq!(d["slides"][0]["shapes"], 0);
        let l = read("layout", &ctx);
        assert_eq!(l["zoom"], 100, "zoom is restored to the boot default");
        assert_eq!(l["slide_list"], true);
        assert_eq!(read("render", &ctx)["undo_depth"], 0, "history restarts");
    }

    #[test]
    fn setup_insert_and_add_slide_go_through_the_real_bus() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("insert textbox", &ctx);
        assert_eq!(read("deck", &ctx)["slides"][0]["shapes"], 1);
        let sel = read("selection", &ctx);
        assert_eq!(sel["count"], 1, "the insert path selects the new shape");
        assert_eq!(sel["shapes"][0]["text"], "Text Box");
        ok_setup("add-slide", &ctx);
        assert_eq!(read("deck", &ctx)["slide_count"], 2);
        ok_setup("insert connector", &ctx);
        ok_setup("insert chart", &ctx);
        ok_setup("insert shape", &ctx);
        let s = read("slide", &ctx);
        let shapes = s["shapes_detail"].as_array().expect("shapes");
        assert_eq!(shapes.len(), 3);
        assert_eq!(shapes[0]["kind"], "connector");
        assert_eq!(shapes[1]["kind"], "chart");
        assert_eq!(shapes[2]["kind"], "textbox", "insertShape builds the filled rect text box");
        assert_eq!(shapes[2]["fill"], "#4f81bd");
    }

    #[test]
    fn setup_slide_switches_and_refuses_bad_numbers() {
        let ctx = ctx();
        ok_setup("fixture", &ctx);
        ok_setup("slide 3", &ctx);
        assert_eq!(read("deck", &ctx)["current"], 2);
        assert_eq!(read("selection", &ctx)["count"], 0, "navigation clears the selection");
        assert!(setup("slide 9", &ctx).contains("is not a slide"));
        assert!(setup("slide x", &ctx).contains("is not a slide"));
    }

    #[test]
    fn setup_refuses_unknown_verbs_and_kinds_honestly() {
        let ctx = ctx();
        assert!(setup("explode", &ctx).contains("unknown verb"));
        assert!(setup("insert rocket", &ctx).contains("unknown insert kind"));
    }

    #[test]
    fn unknown_arm_is_an_error_not_a_guess() {
        let ctx = ctx();
        let out = probe("nonsense", &ctx);
        let v: Value = serde_json::from_str(&out).expect("json");
        assert!(v["error"].as_str().unwrap_or_default().contains("unknown probe"));
    }

    /// One arg'd bus dispatch that must succeed (the color/zoom selects' shape).
    fn exec_ok_arg(cmd: &str, k: &str, v: &str, ctx: &AppCtx) -> String {
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new(cmd).arg(k, v), ctx)
        {
            Some(Ok(detail)) => detail,
            Some(Err(reason)) => panic!("{cmd} refused: {reason}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    /// The X9-ACTS cohort's engine reads: the theme, the text runs + paragraph
    /// properties, the animation records, the gradient stops, the clipboard depth.
    #[test]
    fn probe_reads_theme_runs_paras_animations_stops_and_clipboard() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        assert!(read("deck", &ctx)["theme"].is_null(), "the blank deck has no theme");
        exec_ok("setThemeStandard", &ctx);
        let t = read("deck", &ctx)["theme"].clone();
        assert_eq!(t["name"], "Office Standard", "the theme preset's name lands");
        assert_eq!(t["accent1"], "#4472C4", "accent1 carries the preset's identity");

        ok_setup("insert textbox", &ctx);
        let sh = read("slide", &ctx)["shapes_detail"][0].clone();
        assert_eq!(sh["runs"][0]["text"], "Text Box", "the run truth is on the shape");
        assert_eq!(sh["runs"][0]["font_pt"], 18.0, "the textbox run is 18 pt");
        assert_eq!(sh["runs"][0]["color"], "#1F1F1F", "the run color is the UI spelling");
        assert_eq!(sh["runs"][0]["bold"], false, "the flag booleans are real");
        assert_eq!(sh["paras"][0]["alignment"], Value::Null, "no alignment yet");
        assert_eq!(sh["paras"][0]["bidi"], false, "the paragraph direction starts LTR");

        exec_ok("setAnimationEntrance", &ctx);
        let a = read("slide", &ctx)["animations_detail"][0].clone();
        assert_eq!(a["category"], "entrance", "the animation record is readable");
        assert_eq!(a["effect"], "appear");
        assert_eq!(a["target"], sh["id"], "the record targets the selected shape");

        exec_ok_arg("bgColorStart", "value", "#2f5496", &ctx);
        let bg = read("slide", &ctx)["background"].clone();
        assert_eq!(bg["type"], "Gradient", "the stop write builds a gradient background");
        assert_eq!(bg["gradient_stops"][0]["color"], "#2F5496", "the start stop's color lands");

        exec_ok("copy", &ctx);
        assert_eq!(read("render", &ctx)["clipboard"], 1, "the copy lands on the shape clipboard");
    }

    #[test]
    fn the_icons_probe_exposes_the_catalog_and_the_icon_shape() {
        let ctx = ctx();
        let cat = read("icons", &ctx);
        assert!(
            cat["count"].as_u64().expect("count") >= 12,
            "the built-in catalog exposes >= 12 named icons ({})",
            cat["count"]
        );
        assert_eq!(cat["default"], "star", "no icon chosen means the first one");
        assert_eq!(cat["names"][0], "star", "the palette order starts at star");

        exec_ok("insertIcon", &ctx);
        let sh = read("slide", &ctx)["shapes_detail"][0].clone();
        assert_eq!(sh["kind"], "picture", "an icon rides the picture carrier");
        assert_eq!(sh["name"], "Icon: star", "the marker name rides the shape");
        assert_eq!(sh["icon"], "star", "the shape names its icon");
        assert_eq!(sh["prst"], "star5", "the shape carries the icon's preset provenance");
        assert!(
            sh["icon_commands"].as_u64().expect("commands") >= 20,
            "the shape evidences the icon's real geometry ({})",
            sh["icon_commands"]
        );
        assert_eq!(sh["png"], true, "the icon geometry rides a real PNG");
        assert_eq!(
            sh["png_px"],
            json!([crate::icons::PNG_PX, crate::icons::PNG_PX]),
            "the PNG dims ride the IHDR readback"
        );
        // An ordinary picture stays plain (no icon fields).
        exec_ok("insertPicture", &ctx);
        let pic = read("slide", &ctx)["shapes_detail"][1].clone();
        assert_eq!(pic["name"], "Picture");
        assert!(pic.get("icon").is_none(), "ordinary pictures carry no icon marker");
    }

    // ── the align/distribute plane ──────────────────────────────────────────────────────

    /// The anchor plane: one click lands the bodyPr anchor on the text frame, the probe
    /// reads it back, and the canvas paint follows the anchor (top pins the ink up).
    #[test]
    fn align_top_middle_bottom_land_the_body_pr_anchor() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("insert textbox", &ctx);
        assert_eq!(
            read("slide", &ctx)["shapes_detail"][0]["anchor"],
            Value::Null,
            "a fresh text frame carries no anchor"
        );
        exec_ok("alignTop", &ctx);
        assert_eq!(read("slide", &ctx)["shapes_detail"][0]["anchor"], "t");
        exec_ok("alignMiddle", &ctx);
        assert_eq!(read("slide", &ctx)["shapes_detail"][0]["anchor"], "ctr");
        exec_ok("alignBottom", &ctx);
        assert_eq!(read("slide", &ctx)["shapes_detail"][0]["anchor"], "b");
    }

    #[test]
    fn anchor_refuses_without_a_selection_and_with_a_non_text_shape() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        assert!(exec_refused("alignTop", &ctx).contains("select a shape first"));
        ok_setup("insert connector", &ctx);
        let reason = exec_refused("alignMiddle", &ctx);
        assert!(reason.contains("text frame"), "{reason}");
        assert_eq!(read("render", &ctx)["undo_depth"], 1, "the refusal is no-op");
    }

    /// THE persistence proof: the anchor survives the real save/reload round-trip —
    /// serialize through the app's save path, reopen through its parse path — and the
    /// saved bytes carry the OOXML attribute the writer emits.
    #[test]
    fn anchor_survives_save_and_reload_through_the_serialized_bytes() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("insert textbox", &ctx);
        exec_ok("alignTop", &ctx);
        let bytes = ctx.serialize().expect("serializes");
        // The slide part the writer emitted carries the anchor attribute.
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).expect("zip");
        let slide_xml = {
            let mut f = zip.by_name("ppt/slides/slide1.xml").expect("slide1");
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).expect("utf8");
            s
        };
        assert!(
            slide_xml.contains("anchor=\"t\""),
            "the writer round-trips the anchor into the slide part"
        );
        // Reload through the app's own open path: the anchor comes back (a docserver
        // save/reload rides exactly these bytes).
        ok_setup("reload", &ctx);
        assert_eq!(read("slide", &ctx)["shapes_detail"][0]["anchor"], "t");
    }

    #[test]
    fn a_deck_without_anchors_serializes_byte_identical_to_the_plain_writer() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("insert textbox", &ctx);
        let plain = wo_ooxml::OoxmlSerializer::new()
            .serialize_pptx(&ctx.doc.with_untracked(|d| d.clone()))
            .expect("plain serializes");
        assert_eq!(
            ctx.serialize().expect("app serializes"),
            plain,
            "no anchors → the plain package stands"
        );
    }

    /// THE quick-styles persistence proof: the gallery preset the shape's own
    /// `a:effectLst` carries survives the real save/reload round-trip — serialize
    /// through the app's save path, reopen through its parse path (which re-attaches
    /// the effect the engine's parser cannot see inside `p:spPr`).
    #[test]
    fn quick_style_preset_survives_save_and_reload_through_the_serialized_bytes() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("insert shape", &ctx);
        exec_ok("quickStyles", &ctx); // subtle: the offset shadow preset
        let bytes = ctx.serialize().expect("serializes");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).expect("zip");
        let slide_xml = {
            let mut f = zip.by_name("ppt/slides/slide1.xml").expect("slide1");
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).expect("utf8");
            s
        };
        assert!(
            slide_xml.contains("<a:outerShdw") && slide_xml.contains("val=\"7F7F7F\""),
            "the writer carries the preset's shadow into the slide part"
        );
        // Reload through the app's own open path: the preset comes back intact (a
        // docserver save/reload rides exactly these bytes).
        ok_setup("reload", &ctx);
        let e = &read("slide", &ctx)["shapes_detail"][0]["effect"];
        assert_eq!(
            e["shadow"]["color"], "#7F7F7F",
            "the shadow preset re-attaches through the reload"
        );
        assert_eq!(e["shadow"]["dx_emu"], 38100);
        assert_eq!(e["shadow"]["opacity"], 0.55);
        assert!(e["glow"].is_null() && e["reflection"].is_null());
        // The reflection preset round-trips too (the gallery's far step).
        ok_setup("select 2", &ctx); // the reload reopens with an empty selection
        exec_ok_arg("quickStyles", "value", "reflection", &ctx);
        ok_setup("reload", &ctx);
        let e = &read("slide", &ctx)["shapes_detail"][0]["effect"];
        assert!(
            !e["reflection"].is_null() && e["shadow"].is_null() && e["glow"].is_null(),
            "the reflection preset re-attaches through the reload: {e}"
        );
    }

    /// Distribute: even gaps across the selection bounding box, extremes pinned.
    #[test]
    fn distribute_spreads_three_shapes_evenly_on_both_axes() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        for _ in 0..3 {
            ok_setup("insert textbox", &ctx);
        }
        ok_setup("place 2 x=1 y=1", &ctx);
        ok_setup("place 3 x=2.5 y=2", &ctx);
        ok_setup("place 4 x=7 y=5.6", &ctx);
        ok_setup("select all", &ctx);
        let xs = |ctx: &AppCtx| -> Vec<f64> {
            read("slide", ctx)["shapes_detail"]
                .as_array()
                .expect("shapes")
                .iter()
                .map(|s| s["x_in"].as_f64().unwrap_or(0.0))
                .collect()
        };
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        exec_ok("distributeHorizontally", &ctx);
        let x = xs(&ctx);
        assert!(
            near(x[0], 1.0) && near(x[1], 4.0) && near(x[2], 7.0),
            "the horizontal gaps even out over the bbox (1–10 in, 3 in boxes): {x:?}"
        );
        exec_ok("distributeVertically", &ctx);
        let ys: Vec<f64> = read("slide", &ctx)["shapes_detail"]
            .as_array()
            .expect("shapes")
            .iter()
            .map(|s| s["y_in"].as_f64().unwrap_or(0.0))
            .collect();
        assert!(
            near(ys[0], 1.0) && near(ys[1], 3.3) && near(ys[2], 5.6),
            "the vertical gaps even out over the bbox (1–6.4 in, 0.8 in boxes): {ys:?}"
        );
    }

    #[test]
    fn distribute_refuses_a_one_shape_selection() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("insert textbox", &ctx);
        let reason = exec_refused("distributeHorizontally", &ctx);
        assert!(reason.contains("at least two"), "{reason}");
        assert!(exec_refused("distributeVertically", &ctx).contains("at least two"));
    }

    /// Exec helper: the honest-refusal assertion (`Err` reason) for a bus command.
    fn exec_refused(cmd: &str, ctx: &AppCtx) -> String {
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new(cmd), ctx)
        {
            Some(Err(reason)) => reason,
            Some(Ok(detail)) => panic!("{cmd} must refuse, not fake success: {detail}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }

    // ── the player plane (CZ-4): sound, anim pane, slideshow ──

    /// The transition sound: armed on a live transition, reported by the slide probe,
    /// cleared by sound-none — and the choice survives save/reload through the app's
    /// own bytes (the `<p:sndAc>` splice + the parse re-attach).
    #[test]
    fn transition_sound_sets_clears_and_survives_save_reload() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        exec_ok("setTransitionFade", &ctx); // the sound rides the transition
        assert!(
            read("slide", &ctx)["transition"]["sound"].is_null(),
            "a fresh transition starts silent"
        );
        exec_ok_arg("setTransitionSound", "value", "applause.wav", &ctx);
        assert_eq!(
            read("slide", &ctx)["transition"]["sound"], "applause.wav",
            "the stocked sound landed on the transition"
        );
        // A typed path replaces the stocked pick (the chooser's file-path leg).
        exec_ok_arg("setTransitionSound", "value", "media/whoosh.wav", &ctx);
        assert_eq!(read("slide", &ctx)["transition"]["sound"], "media/whoosh.wav");
        // The bytes carry the sound into the slide part (the splice).
        let bytes = ctx.serialize().expect("serializes");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).expect("zip");
        let slide_xml = {
            let mut f = zip.by_name("ppt/slides/slide1.xml").expect("slide1");
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).expect("utf8");
            s
        };
        assert!(
            slide_xml.contains("<p:sndAc><p:snd name=\"media/whoosh.wav\"/></p:sndAc>"),
            "the transition part carries the sound block"
        );
        drop(zip);
        // Reload through the app's own open path: the sound re-attaches.
        ok_setup("reload", &ctx);
        assert_eq!(
            read("slide", &ctx)["transition"]["sound"], "media/whoosh.wav",
            "the sound survives save/reload"
        );
        // sound-none clears it, and the clear persists too.
        exec_ok("setTransitionSoundNone", &ctx);
        assert!(
            read("slide", &ctx)["transition"]["sound"].is_null(),
            "sound-none cleared the field"
        );
        ok_setup("reload", &ctx);
        assert!(
            read("slide", &ctx)["transition"]["sound"].is_null(),
            "the clear survives save/reload (the bytes carry no sndAc)"
        );
    }

    /// The sound refuses without a transition to ride (the honest precondition), and
    /// removing the transition drops the sound with it.
    #[test]
    fn transition_sound_needs_a_transition_and_drops_with_it() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        let reason = exec_refused_arg("setTransitionSound", "value", "applause.wav", &ctx);
        assert!(reason.contains("rides the slide's transition"), "{reason}");
        exec_ok("setTransitionFade", &ctx);
        exec_ok_arg("setTransitionSound", "value", "bell.wav", &ctx);
        assert_eq!(read("slide", &ctx)["transition"]["sound"], "bell.wav");
        exec_ok("setTransitionNone", &ctx); // the transition goes, the sound with it
        assert!(
            read("slide", &ctx)["transition"].is_null(),
            "the transition record is gone"
        );
        assert!(
            read("slide", &ctx)["transition"].is_null()
                && !serde_json::to_string(&read("slide", &ctx))
                    .unwrap_or_default()
                    .contains("bell.wav"),
            "the sound dropped with its transition"
        );
        // sound-none on a silent slide is an honest no-op success, never a fake.
        let detail = exec_ok("setTransitionSoundNone", &ctx);
        assert!(detail.contains("nothing to clear") || detail.contains("no sound"), "{detail}");
    }

    /// The animation pane toggles as a view (the deck is untouched), and the setup
    /// sound verb rides the bus.
    #[test]
    fn open_animation_pane_toggles_and_the_setup_sound_verb_lands() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        assert!(!ctx.anim_pane.get_untracked(), "the pane starts closed");
        let detail = exec_ok("openAnimationPane", &ctx);
        assert!(ctx.anim_pane.get_untracked(), "the click opened the pane");
        assert!(detail.contains("0 animation record"), "{detail}");
        exec_ok("openAnimationPane", &ctx);
        assert!(!ctx.anim_pane.get_untracked(), "the second click closed it");
        // The deck never moved (the pane is a view).
        assert_eq!(read("deck", &ctx)["slide_count"], 1);
        // The setup verb: arm a transition + a sound through the REAL bus ops.
        exec_ok("setTransitionFade", &ctx);
        ok_setup("sound chime.wav", &ctx);
        assert_eq!(read("slide", &ctx)["transition"]["sound"], "chime.wav");
        ok_setup("sound none", &ctx);
        assert!(read("slide", &ctx)["transition"]["sound"].is_null());
    }

    /// The slideshow player: start stages the current slide, advance/back walk the
    /// deck, the last advance ends the show, Esc lands the editor on the staged slide.
    #[test]
    fn start_presentation_stages_advances_and_ends() {
        let ctx = ctx();
        ok_setup("reset", &ctx);
        ok_setup("add-slide", &ctx);
        ok_setup("add-slide", &ctx); // three slides (each add navigates to the new slide)
        ok_setup("slide 1", &ctx); // stage the show from the deck's first slide
        assert!(!read("player", &ctx)["active"].as_bool().unwrap(), "starts down");
        let detail = exec_ok("startPresentation", &ctx);
        let p = read("player", &ctx);
        assert_eq!(p["slide"], 1, "the show stages on the editor's slide");
        assert_eq!(p["count"], 3);
        assert!(p["active"].as_bool().unwrap());
        assert!(detail.contains("the show is live"), "{detail}");
        crate::ops::player_advance(&ctx); // → slide 2
        assert_eq!(read("player", &ctx)["slide"], 2);
        crate::ops::player_back(&ctx); // ← slide 1
        assert_eq!(read("player", &ctx)["slide"], 1);
        crate::ops::player_advance(&ctx);
        crate::ops::player_advance(&ctx); // slide 3, the last
        assert_eq!(read("player", &ctx)["slide"], 3);
        crate::ops::player_advance(&ctx); // past the end → the show ends
        assert!(!read("player", &ctx)["active"].as_bool().unwrap());
        assert_eq!(read("deck", &ctx)["current"], 2, "the editor lands where the show stopped");
        assert_eq!(read("deck", &ctx)["slide_count"], 3, "the deck is untouched by the show");
        // Esc mid-show: the exit lands on the staged slide.
        ok_setup("slide 1", &ctx);
        exec_ok("startPresentation", &ctx);
        crate::ops::player_advance(&ctx); // slide 2
        crate::ops::player_exit(&ctx);
        assert!(!read("player", &ctx)["active"].as_bool().unwrap());
        assert_eq!(read("deck", &ctx)["current"], 1, "the exit lands on slide 2");
    }

    /// An arg'd dispatch that must refuse (the sound precondition's shape).
    fn exec_refused_arg(cmd: &str, k: &str, v: &str, ctx: &AppCtx) -> String {
        match crate::ops::build_bus()
            .expect("bus builds")
            .exec(&Command::new(cmd).arg(k, v), ctx)
        {
            Some(Err(reason)) => reason,
            Some(Ok(detail)) => panic!("{cmd} must refuse, not fake success: {detail}"),
            None => panic!("{cmd} not owned by any module"),
        }
    }
}

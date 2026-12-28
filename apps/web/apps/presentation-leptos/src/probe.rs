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

/// One shape as JSON: id, kind, position + size in inches, text, fill — plus the
/// variant-specific detail a probe may want to assert (chart type, connector geometry,
/// placeholder type, arrows).
fn shape_json(shape: &SlideShape) -> Value {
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
    });
    let obj = v.as_object_mut().expect("shape json is an object");
    match shape {
        SlideShape::TextBox(_) | SlideShape::Picture(_) | SlideShape::Table(_)
        | SlideShape::SmartArt(_) => {}
        SlideShape::Placeholder(p) => {
            obj.insert("placeholder_type".into(), json!(p.placeholder_type));
        }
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

/// A slide's background as JSON (`null` when the slide paints the plain white default).
fn background_json(bg: &Option<SlideBackground>) -> Value {
    match bg {
        None => Value::Null,
        Some(b) => json!({
            "type": serde_json::to_value(&b.background_type).unwrap_or(Value::Null),
            "color": b.color.as_ref().map(|c| format!("#{c}")).unwrap_or_default(),
            "has_gradient_stops": b.gradient_stops.as_ref().map(|s| !s.is_empty()),
            "has_image": b.image_data.is_some(),
        }),
    }
}

/// A slide's transition as JSON (`null` when the slide has none) — the engine's own
/// serialized enum (effect names are the model's variant names).
fn transition_json(t: &Option<SlideTransition>) -> Value {
    match t {
        None => Value::Null,
        Some(tr) => serde_json::to_value(tr).unwrap_or(Value::Null),
    }
}

/// A slide WITHOUT the shape bodies: identity, background, transition, animation count,
/// shape count — the `deck` arm's row per slide.
fn slide_row(slide: &Slide, index: usize, current: usize) -> Value {
    json!({
        "index": index,
        "current": index == current,
        "id": slide.id,
        "name": slide.name,
        "layout_id": slide.layout_id,
        "master_id": slide.master_id,
        "background": background_json(&slide.background),
        "transition": transition_json(&slide.transition),
        "animations": slide.animations.len(),
        "shapes": slide.shapes.len(),
    })
}

/// The whole deck: slide size (EMU + inches), the slide rows, the current slide, the
/// count. THE truth arm — everything else is a focused view over the same document.
fn deck_json(ctx: &AppCtx) -> Value {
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
            "slides": d.slides.iter().enumerate()
                .map(|(i, s)| slide_row(s, i, current))
                .collect::<Vec<_>>(),
        })
    })
}

/// The CURRENT slide with its full shape bodies (position/size/text/fill per shape).
fn slide_json(ctx: &AppCtx) -> Value {
    ctx.doc.with_untracked(|d| {
        let cur = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
        let Some(s) = d.slides.get(cur) else { return json!({"error": "no slide"}) };
        let mut v = slide_row(s, cur, cur);
        let obj = v.as_object_mut().expect("slide json is an object");
        obj.insert("shapes_detail".into(), json!(s.shapes.iter().map(shape_json).collect::<Vec<_>>()));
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
        let shapes: Vec<Value> = ids
            .iter()
            .filter_map(|id| {
                find_shape(d, cur, id).map(|(si, sh)| {
                    let mut v = shape_json(sh);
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

/// The app's render/session state: undo/redo depths, the docserver session, the status.
fn render_json(ctx: &AppCtx) -> Value {
    json!({
        "undo_depth": ctx.undo.lock().expect("undo lock").len(),
        "redo_depth": ctx.redo.lock().expect("redo lock").len(),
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
        other => err(&format!("unknown probe {other}")),
    }
}

/// `woProbe("shape:7")` — one shape's full record (with the slide it sits on), or
/// `{"id":…, "missing":true}` when no slide carries it.
fn single_shape(id: &str, ctx: &AppCtx) -> String {
    let id = id.trim();
    let out = ctx.doc.with_untracked(|d| {
        let cur = ctx.current.get_untracked().min(d.slides.len().saturating_sub(1));
        find_shape(d, cur, id).map(|(si, sh)| {
            let mut v = shape_json(sh);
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
///   slide <n>         go to slide n (1-based; clears the selection, like navigation does)
///   select <id|none|all>   select one shape by id, clear, or select the slide's shapes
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
                id => {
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
            }
        }
        "insert" => {
            let cmd = match rest.trim() {
                "textbox" => "insertTextBox",
                "shape" => "insertShape",
                "connector" => "insertConnectorStraight",
                "chart" => "insertChart",
                other => return format!("setup — unknown insert kind {other:?} (textbox/shape/connector/chart)"),
            };
            run_setup_command(cmd, ctx)
        }
        "add-slide" => run_setup_command("addSlide", ctx),
        other => format!("setup — unknown verb {other:?} (reset/fixture/slide/select/insert/add-slide)"),
    }
}

/// One setup mutation through the REAL bus (the same dispatch a bar click runs).
fn run_setup_command(name: &str, ctx: &AppCtx) -> String {
    let bus = match crate::ops::build_bus() {
        Ok(b) => b,
        Err(e) => return format!("setup — bus: {e}"),
    };
    match bus.exec(&Command::new(name), ctx) {
        Some(Ok(detail)) => format!("setup ok — {detail}"),
        Some(Err(reason)) => format!("setup — {name} refused: {reason}"),
        None => format!("setup — {name} not owned by any module (bug)"),
    }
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
}

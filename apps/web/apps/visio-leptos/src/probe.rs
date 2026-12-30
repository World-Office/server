//! Gate hooks for the diagram app — the presentation app's `woProbe` shape (B-SLIDE's
//! accepted pattern, itself B-SHEET's), applied to the wo-visio diagram.
//!
//! Two window functions, registered at boot (the trunk loader is an inline module a
//! probe cannot import, so they land on `window`):
//!
//! * `window.woProbe(what)` — a READ-ONLY view over the diagram engine's real state (the
//!   `VisioDocument` the app drives through `wo-visio`): the document (properties, pages
//!   with shape/connector counts, stencil masters, theme colors), the current page with
//!   its full shape bodies (id, name, position/size in inches, text, fill, stroke), one
//!   shape, the selection, the connector graph (from/to/arrow), the app's layout (zoom,
//!   snap, minimap, theme, canvas pixels), the editor-mode plane (`mode` + the generated
//!   outline text) and render state (undo/redo depths, clipboard, session, status). Every
//!   arm returns JSON (`{"error":…}` on a bad arm name). A probe
//!   MUST NOT be able to mutate the document — that is what makes its reads trustworthy.
//! * `window.woSetup(request)` — the gate's SETUP hook: it opens diagrams / selects
//!   shapes / inserts shapes / nudges THROUGH the app's own paths (the bus for document
//!   mutations, the exact selection setters the commands use), so undo history and the
//!   repaint stay exactly what a user's actions would leave behind. Setup is not the
//!   effect under test — the effect is always the command-bar click the probe makes
//!   afterwards.

use leptos::prelude::*;
use serde_json::{json, Value};
use wo_editor_shell::command_bus::Command;
use wo_visio::{VisioDocument, VisioPage, VisioShape};

use crate::ops::{self, AppCtx};

/// The committed fixture diagram (1 page / 4 shapes / 3 glued connectors, engine-serialized
/// by `ops::tests::write_fixture`) — the `fixture` setup verb opens it through the app's
/// REAL parse path, synchronously (a setup hook answers in one call; no fetch).
const FIXTURE_VSDX: &[u8] = include_bytes!("../tests/fixture/sample.vsdx");

/// The blank one-page diagram as bytes — what `reset` reopens.
fn blank_bytes() -> Vec<u8> {
    wo_visio::VisioSerializer::new()
        .serialize(&crate::ops::blank_diagram())
        .unwrap_or_default()
}

/// Inches are the model's own unit (no EMU here) — the app's status line speaks inches too.
fn inches(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A color as a probe string: the model stores `#rrggbb` (the raster strips the hash when
/// painting); normalize so the probes always report the UI-facing spelling.
fn color(v: &Option<String>) -> Value {
    match v {
        Some(c) => json!(format!("#{}", c.trim_start_matches('#'))),
        None => Value::Null,
    }
}

/// One shape as JSON: identity, position + size in inches, rotation, text, fill, stroke —
/// the geometry a move/duplicate/delete/connect probe asserts.
fn shape_json(shape: &VisioShape) -> Value {
    json!({
        "id": shape.id,
        "name": shape.name,
        "x_in": inches(shape.x),
        "y_in": inches(shape.y),
        "w_in": inches(shape.width),
        "h_in": inches(shape.height),
        "rotation": shape.rotation,
        "text": shape.text,
        "fill": color(&shape.fill_color),
        "stroke": color(&shape.stroke_color),
        "master_id": shape.master_id,
        "sub_shapes": shape.sub_shapes.len(),
    })
}

/// One connector as JSON: the glued graph edge (from/to shape ids, arrow, routing).
fn connector_json(c: &wo_visio::VisioConnector) -> Value {
    json!({
        "id": c.id,
        "name": c.name,
        "from": c.from_shape_id,
        "to": c.to_shape_id,
        "arrow": c.arrow_type,
        "routing": c.routing_style,
        "text": c.text,
    })
}

/// A page WITHOUT the shape bodies: identity, size, counts — the `doc` arm's row per page.
fn page_row(page: &VisioPage, index: usize) -> Value {
    json!({
        "index": index,
        "current": index == 0,
        "id": page.id,
        "name": page.name,
        "width_in": inches(page.width),
        "height_in": inches(page.height),
        "shapes": page.shapes.len(),
        "connectors": page.connectors.len(),
        "background_page_id": page.background_page_id,
    })
}

/// The whole document: properties, page rows, stencil masters, theme colors, shape and
/// connector totals. THE truth arm — everything else is a focused view over the same doc.
fn doc_json(ctx: &AppCtx) -> Value {
    ctx.doc.with_untracked(|d| {
        let shapes: usize = d.pages.iter().map(|p| p.shapes.len()).sum();
        let connectors: usize = d.pages.iter().map(|p| p.connectors.len()).sum();
        json!({
            "title": d.properties.title,
            "creator": d.properties.creator,
            "version": d.version,
            "page_count": d.pages.len(),
            "masters": d.masters.len(),
            "theme_colors": d.theme_colors.len(),
            "shapes": shapes,
            "connectors": connectors,
            "pages": d.pages.iter().enumerate()
                .map(|(i, p)| page_row(p, i))
                .collect::<Vec<_>>(),
        })
    })
}

/// The current (or named) page with its full shape bodies + connectors. Inserts and the
/// glue land on page 1 (index 0) — the page the whole command set targets — so that is
/// what the bare `page` arm reads.
fn page_json(ctx: &AppCtx, which: Option<usize>) -> Value {
    ctx.doc.with_untracked(|d| {
        let cur = which.unwrap_or(0);
        let Some(p) = d.pages.get(cur) else {
            return json!({ "error": format!("no page {}", cur + 1) });
        };
        let mut v = page_row(p, cur);
        let obj = v.as_object_mut().expect("page json is an object");
        obj.insert(
            "shapes_detail".into(),
            json!(p.shapes.iter().map(shape_json).collect::<Vec<_>>()),
        );
        obj.insert(
            "connectors_detail".into(),
            json!(p.connectors.iter().map(connector_json).collect::<Vec<_>>()),
        );
        v
    })
}

/// Find a shape by id across the document: returns `(page index, index in page)`.
fn find_shape(d: &VisioDocument, id: &str) -> Option<(usize, usize)> {
    for (pi, p) in d.pages.iter().enumerate() {
        for (si, s) in p.shapes.iter().enumerate() {
            if s.id == id {
                return Some((pi, si));
            }
        }
    }
    None
}

/// `woProbe("shape:3")` — one shape's full record (with the page it sits on), or
/// `{"id":…, "missing":true}` when no page carries it.
fn single_shape(id: &str, ctx: &AppCtx) -> String {
    let out = ctx.doc.with_untracked(|d| {
        find_shape(d, id).map(|(pi, si)| {
            let mut v = shape_json(&d.pages[pi].shapes[si]);
            v.as_object_mut()
                .expect("shape json is an object")
                .insert("page".into(), json!(pi));
            v
        })
    });
    let out = out.unwrap_or_else(|| json!({ "id": id, "missing": true }));
    serde_json::to_string(&out).unwrap_or_else(|e| err(&e.to_string()))
}

/// The selection: the shape ids and their full records, with the page each sits on.
fn selection_json(ctx: &AppCtx) -> Value {
    let ids = ctx.selection.get_untracked();
    let shapes: Vec<Value> = ctx.doc.with_untracked(|d| {
        ids.iter()
            .filter_map(|id| {
                find_shape(d, id).map(|(pi, si)| {
                    let mut v = shape_json(&d.pages[pi].shapes[si]);
                    v.as_object_mut()
                        .expect("shape json is an object")
                        .insert("page".into(), json!(pi));
                    v
                })
            })
            .collect()
    });
    json!({
        "ids": ids,
        "count": shapes.len(),
        "shapes": shapes,
    })
}

/// The connector graph: every glued edge in the document, with its page.
fn connectors_json(ctx: &AppCtx) -> Value {
    let edges: Vec<Value> = ctx.doc.with_untracked(|d| {
        let mut out = vec![];
        for (pi, p) in d.pages.iter().enumerate() {
            for c in &p.connectors {
                let mut v = connector_json(c);
                v.as_object_mut()
                    .expect("connector json is an object")
                    .insert("page".into(), json!(pi));
                out.push(v);
            }
        }
        out
    });
    json!({ "count": edges.len(), "edges": edges })
}

/// The app's layout truth: the zoom percent, the view toggles, the page extent in inches
/// and the pixel size the page canvas is painted at (what a zoom/fit effect must move).
fn layout_json(ctx: &AppCtx) -> Value {
    let zoom = ctx.zoom.get_untracked();
    let (pw, ph) = ctx.doc.with_untracked(|d| {
        d.pages
            .first()
            .map(|p| (inches(p.width), inches(p.height)))
            .unwrap_or((0.0, 0.0))
    });
    let (w, h) = ctx
        .pages
        .sizes
        .get_untracked()
        .first()
        .copied()
        .unwrap_or((0, 0));
    json!({
        "zoom": zoom,
        "snap": ctx.snap.get_untracked(),
        "minimap": ctx.minimap.get_untracked(),
        "dark": ctx.dark.get_untracked(),
        "page_in": [pw, ph],
        "canvas_px": [w, h],
    })
}

/// The app's render/session state: undo/redo depths, the clipboard, the session, the status.
/// The live command bar: each tab's control ids + commands in render order, plus the
/// pinned BAR_SPEC rows (tab/group/id/command) and the chrome flags the View > Show
/// checkboxes drive — the ribbon gate's placement truth, cross-checked against the DOM.
fn bar_json(ctx: &AppCtx) -> Value {
    json!({
        "chrome": {
            "toolbar": ctx.toolbar.get_untracked(),
            "statusbar": ctx.statusbar.get_untracked(),
            "minimap": ctx.minimap.get_untracked(),
            "dark": ctx.dark.get_untracked(),
            "word_wrap": ctx.word_wrap.get_untracked(),
            "snap": ctx.snap.get_untracked(),
        },
        "tabs": ops::bar_tabs()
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
        "spec": ops::BAR_SPEC
            .iter()
            .map(|r| json!({
                "tab": r.tab,
                "group": r.group,
                "id": r.id,
                "command": r.command,
            }))
            .collect::<Vec<_>>(),
    })
}

fn render_json(ctx: &AppCtx) -> Value {
    let clip = ctx.clipboard.lock().expect("clipboard lock");
    json!({
        "undo_depth": ctx.undo.lock().expect("undo lock").len(),
        "redo_depth": ctx.redo.lock().expect("redo lock").len(),
        "clipboard": { "shapes": clip.shapes.len(), "pastes": clip.pastes },
        "session": ctx.session.get(),
        "status": ctx.status.get_untracked(),
    })
}

/// The editor-mode plane (PZ-EDITOR-MODE): which surface the workspace shows (canvas or
/// the generated outline) plus the outline text itself, so a probe can compare the
/// textarea's live value against the renderer's own output instead of re-deriving the
/// format in JS. Read-only like every arm.
fn editor_json(ctx: &AppCtx) -> Value {
    let (mode, text, nodes, edges) = ctx.doc.with_untracked(|d| {
        (
            if ctx.editor_mode.get_untracked() {
                "outline"
            } else {
                "canvas"
            },
            crate::ops::outline_text(d),
            d.pages.iter().map(|p| p.shapes.len()).sum::<usize>(),
            d.pages.iter().map(|p| p.connectors.len()).sum::<usize>(),
        )
    });
    json!({
        "mode": mode,
        "outline_text": text,
        "nodes": nodes,
        "edges": edges,
    })
}

/// `woProbe(what)` — the arms. Unknown arms answer `{"error": …}`, never a guess.
pub fn probe(what: &str, ctx: &AppCtx) -> String {
    let arm = what.trim();
    if let Some(id) = arm.strip_prefix("shape:") {
        return single_shape(id.trim(), ctx);
    }
    if let Some(n) = arm.strip_prefix("page:") {
        return match n.trim().parse::<usize>() {
            Ok(n) if n >= 1 => serde_json::to_string(&page_json(ctx, Some(n - 1)))
                .unwrap_or_else(|e| err(&e.to_string())),
            _ => err(&format!("{n:?} is not a page number (1-based)")),
        };
    }
    match arm {
        "doc" => serde_json::to_string(&doc_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "page" => serde_json::to_string(&page_json(ctx, None)).unwrap_or_else(|e| err(&e.to_string())),
        "selection" => {
            serde_json::to_string(&selection_json(ctx)).unwrap_or_else(|e| err(&e.to_string()))
        }
        "connectors" => {
            serde_json::to_string(&connectors_json(ctx)).unwrap_or_else(|e| err(&e.to_string()))
        }
        "layout" => serde_json::to_string(&layout_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "bar" => serde_json::to_string(&bar_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "editor" => serde_json::to_string(&editor_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "render" => serde_json::to_string(&render_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        other => err(&format!("unknown probe {other}")),
    }
}

fn err(message: &str) -> String {
    serde_json::to_string(&json!({ "error": message }))
        .unwrap_or_else(|_| "{\"error\":\"probe json failed\"}".to_string())
}

// ── the gate's SETUP hook ────────────────────────────────────────────────────────────────

/// `woSetup(request)` verbs — document mutations go through the REAL bus
/// ([`crate::ops::build_bus`]), selection through the exact setters the commands use, so
/// undo history and the repaint stay what a user's actions would leave behind:
///   reset             reopen the BLANK one-page diagram, restore the view defaults
///   fixture           reopen the committed sample diagram (1 page / 4 shapes / 3 connectors)
///   select <ids|all|none>   select shapes by id (comma/space separated), or all/none
///   insert <kind>     rectangle|process|decision|ellipse — a real insert on page 1
///   connect <id> <id> select the two ids the way a canvas click would, then run the REAL
///                     connectShapes (its own preconditions intact) — the glue the edge
///                     probes need, without bypassing the bus
///   move <k=v>…       a real moveShape nudge (dx/dy in inches) — the snap probe's seed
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
                // The view state is app-local (the doc carries none of it): restore the
                // boot defaults so every probe starts identical — the chrome flags too
                // (X10-RIBBON's View > Show checkboxes), so a chrome probe that died
                // mid-toggle cannot hide the bar out from under the rest of the cohort.
                ctx.zoom.set(100);
                ctx.snap.set(false);
                ctx.minimap.set(false);
                ctx.dark.set(false);
                ctx.toolbar.set(true);
                ctx.statusbar.set(true);
                ctx.word_wrap.set(true);
                ctx.editor_mode.set(false);
                let _ = crate::ops::apply_dark_class(false);
                ctx.session.clear();
                format!("setup ok — blank diagram reopened ({detail})")
            }
        },
        "fixture" => match ctx.open_bytes(FIXTURE_VSDX) {
            Err(e) => format!("setup — fixture failed: {e}"),
            Ok(detail) => {
                ctx.zoom.set(100);
                ctx.snap.set(false);
                ctx.minimap.set(false);
                ctx.dark.set(false);
                ctx.toolbar.set(true);
                ctx.statusbar.set(true);
                ctx.word_wrap.set(true);
                ctx.editor_mode.set(false);
                let _ = crate::ops::apply_dark_class(false);
                format!("setup ok — sample diagram reopened ({detail})")
            }
        },
        "select" => select_setup(&rest, ctx),
        "connect" => {
            let out = select_setup(&rest, ctx);
            if !out.starts_with("setup ok") {
                return out;
            }
            run_setup_command("connectShapes", ctx)
        }
        "insert" => {
            let cmd = match rest.trim() {
                "rectangle" => "insertRectangle",
                "process" => "insertProcess",
                "decision" => "insertDecision",
                "ellipse" => "insertEllipse",
                other => {
                    return format!("setup — unknown insert kind {other:?} (rectangle/process/decision/ellipse)")
                }
            };
            run_setup_command(cmd, ctx)
        }
        "move" => {
            let mut cmd = Command::new("moveShape");
            for tok in rest.split_whitespace() {
                if let Some((k, v)) = tok.split_once('=') {
                    cmd = cmd.arg(k, v);
                }
            }
            run_setup_command_cmd(&cmd, ctx)
        }
        other => format!("setup — unknown verb {other:?} (reset/fixture/select/insert/connect/move)"),
    }
}

/// `select <ids|all|none>` — `all`/`none` ride the REAL selectAll/clearSelection commands;
/// an id list goes through the same selection setter a canvas click uses (validated, so a
/// typo in a probe fails loudly instead of silently selecting nothing).
fn select_setup(rest: &str, ctx: &AppCtx) -> String {
    let want = rest.trim();
    match want {
        "all" => run_setup_command("selectAll", ctx),
        "none" => run_setup_command("clearSelection", ctx),
        _ => {
            let ids: Vec<String> = want
                .split([',', ' '])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if ids.is_empty() {
                return "setup — select nothing? use none".into();
            }
            let known = ctx.doc.with_untracked(|d| {
                ids.iter().all(|id| find_shape(d, id).is_some())
            });
            if !known {
                return format!("setup — no such shape(s) in the diagram: {want:?}");
            }
            let n = ids.len();
            ctx.selection.set(ids);
            ctx.sync_selection_overlay();
            format!("setup ok — {n} shape(s) selected")
        }
    }
}

/// One setup mutation through the REAL bus (the same dispatch a bar click runs).
fn run_setup_command(name: &str, ctx: &AppCtx) -> String {
    run_setup_command_cmd(&Command::new(name), ctx)
}

fn run_setup_command_cmd(cmd: &Command, ctx: &AppCtx) -> String {
    let bus = match crate::ops::build_bus() {
        Ok(b) => b,
        Err(e) => return format!("setup — bus: {e}"),
    };
    match bus.exec(cmd, ctx) {
        Some(Ok(detail)) => format!("setup ok — {detail}"),
        Some(Err(reason)) => format!("setup — {} refused: {reason}", cmd.name),
        None => format!("setup — {} not owned by any module (bug)", cmd.name),
    }
}

// ── tests ────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> AppCtx {
        AppCtx::new(RwSignal::new(String::new()))
    }

    fn read(what: &str, c: &AppCtx) -> Value {
        let out = probe(what, c);
        serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("{what} did not return JSON ({e}): {out}"))
    }

    fn ok_setup(request: &str, c: &AppCtx) -> String {
        let out = setup(request, c);
        assert!(out.starts_with("setup ok"), "{request:?} → {out}");
        out
    }

    #[test]
    fn doc_reports_pages_counts_and_the_fixture_truth() {
        let c = ctx();
        ok_setup("fixture", &c);
        let d = read("doc", &c);
        assert_eq!(d["page_count"], 1, "the fixture has 1 page");
        assert_eq!(d["title"], "Order flow (sample)");
        assert_eq!(d["shapes"], 4);
        assert_eq!(d["connectors"], 3);
        assert_eq!(d["pages"][0]["name"], "Page-1");
        assert_eq!(d["pages"][0]["width_in"], 8.5);
        assert_eq!(d["pages"][0]["height_in"], 11.0);
        assert_eq!(d["pages"][0]["shapes"], 4);
        assert_eq!(d["pages"][0]["connectors"], 3);
        assert_eq!(d["pages"][0]["current"], true, "boot lands on page 1");
    }

    #[test]
    fn page_arm_reports_the_current_page_with_shape_bodies() {
        let c = ctx();
        ok_setup("fixture", &c);
        let p = read("page", &c);
        assert_eq!(p["index"], 0);
        let shapes = p["shapes_detail"].as_array().expect("shapes_detail");
        assert_eq!(shapes.len(), 4);
        assert_eq!(shapes[0]["id"], "1");
        assert_eq!(shapes[0]["name"], "Start.1");
        assert_eq!(shapes[0]["text"], "Start");
        // The PARSER normalizes fills to uppercase — the app's real stored spelling.
        assert_eq!(shapes[0]["fill"], "#34A853");
        assert_eq!(shapes[0]["x_in"], 4.25);
        assert_eq!(shapes[0]["w_in"], 2.5);
        let conns = p["connectors_detail"].as_array().expect("connectors_detail");
        assert_eq!(conns.len(), 3);
        assert_eq!(conns[0]["id"], "c1");
        // A page number out of range is an error, never a guess.
        let bad = read("page:9", &c);
        assert!(bad["error"].as_str().unwrap_or_default().contains("no page"));
    }

    #[test]
    fn shape_arm_reads_one_shape_and_reports_missing() {
        let c = ctx();
        ok_setup("fixture", &c);
        let sh = read("shape:3", &c);
        assert_eq!(sh["id"], "3");
        assert_eq!(sh["name"], "Decision.3");
        // Uppercase: the parser's normalization (measured, not assumed).
        assert_eq!(sh["fill"], "#FBBC04");
        assert_eq!(sh["page"], 0, "shape 3 sits on page 1 (0-based)");
        assert_eq!(read("shape:999", &c)["missing"], true, "an unknown id says so");
    }

    #[test]
    fn selection_reports_ids_and_records() {
        let c = ctx();
        ok_setup("fixture", &c);
        assert_eq!(read("selection", &c)["count"], 0, "nothing selected at boot");
        ok_setup("select 2", &c);
        let sel = read("selection", &c);
        assert_eq!(sel["ids"], json!(["2"]));
        assert_eq!(sel["count"], 1);
        assert_eq!(sel["shapes"][0]["name"], "Process.2");
        ok_setup("select 3,4", &c);
        assert_eq!(read("selection", &c)["ids"], json!(["3", "4"]));
        ok_setup("select all", &c);
        assert_eq!(read("selection", &c)["count"], 4, "page 1 has 4 shapes");
        ok_setup("select none", &c);
        assert_eq!(read("selection", &c)["count"], 0);
        assert!(setup("select 42", &c).contains("no such shape"));
    }

    #[test]
    fn connectors_arm_reports_the_glued_graph() {
        let c = ctx();
        ok_setup("fixture", &c);
        let g = read("connectors", &c);
        assert_eq!(g["count"], 3);
        let edges = g["edges"].as_array().expect("edges");
        assert_eq!(edges[0]["id"], "c1");
        assert_eq!(edges[0]["from"], "1");
        assert_eq!(edges[0]["to"], "2");
        // The arrow cell does NOT survive the fixture's serialize→parse round-trip
        // (an honest wo-visio boundary, pinned here so the probes never assume it).
        assert_eq!(edges[0]["arrow"], Value::Null);
        assert_eq!(edges[0]["page"], 0);
    }

    #[test]
    fn layout_reports_zoom_flags_and_canvas_pixels() {
        let c = ctx();
        ok_setup("fixture", &c);
        let l = read("layout", &c);
        assert_eq!(l["zoom"], 100);
        assert_eq!(l["snap"], false);
        assert_eq!(l["minimap"], false);
        assert_eq!(l["dark"], false);
        assert_eq!(l["page_in"], json!([8.5, 11.0]));
        assert_eq!(l["canvas_px"], json!([816, 1056]), "8.5×11 in at 96 dpi");
        c.zoom.set(150);
        c.set_sizes();
        assert_eq!(read("layout", &c)["canvas_px"], json!([1224, 1584]));
    }

    #[test]
    fn render_reports_undo_redo_clipboard_and_status() {
        let c = ctx();
        ok_setup("fixture", &c);
        ok_setup("insert rectangle", &c);
        ok_setup("select 1", &c);
        let bus = crate::ops::build_bus().expect("bus builds");
        bus.exec(&Command::new("copy"), &c)
            .expect("copy is owned and answers");
        let r = read("render", &c);
        assert_eq!(r["undo_depth"], 1, "the insert seed is undoable");
        assert_eq!(r["redo_depth"], 0);
        assert_eq!(r["clipboard"]["shapes"], 1, "the copy filled the clipboard");
        assert!(r["session"].is_null(), "no docserver session on the gate");
    }

    #[test]
    fn probe_arms_are_read_only() {
        let c = ctx();
        ok_setup("fixture", &c);
        let before = read("doc", &c).to_string();
        for arm in ["doc", "page", "page:1", "selection", "connectors", "layout", "editor", "render"] {
            let _ = probe(arm, &c);
        }
        let _ = probe("shape:2", &c);
        assert_eq!(read("doc", &c).to_string(), before, "no probe arm may mutate");
        let r = read("render", &c);
        assert_eq!(r["undo_depth"], 0, "probes leave no undo entries");
        assert_eq!(r["clipboard"]["shapes"], 0, "probes leave no clipboard entries");
    }

    #[test]
    fn setup_reset_reopens_blank_and_restores_the_view() {
        let c = ctx();
        ok_setup("fixture", &c);
        ok_setup("insert ellipse", &c);
        c.zoom.set(150);
        c.snap.set(true);
        c.minimap.set(true);
        c.dark.set(true);
        ok_setup("reset", &c);
        let d = read("doc", &c);
        assert_eq!(d["page_count"], 1, "reset reopens the blank one-page diagram");
        assert_eq!(d["shapes"], 0);
        let l = read("layout", &c);
        assert_eq!(l["zoom"], 100, "zoom is restored to the boot default");
        assert_eq!(l["snap"], false);
        assert_eq!(l["minimap"], false);
        assert_eq!(l["dark"], false);
        let r = read("render", &c);
        assert_eq!(r["undo_depth"], 0, "history restarts");
        assert_eq!(r["clipboard"]["shapes"], 0, "the clipboard restarts too");
    }

    #[test]
    fn setup_insert_and_move_go_through_the_real_bus() {
        let c = ctx();
        ok_setup("reset", &c);
        ok_setup("insert ellipse", &c);
        let d = read("doc", &c);
        assert_eq!(d["shapes"], 1);
        let sel = read("selection", &c);
        assert_eq!(sel["count"], 1, "the insert path selects the new shape");
        assert_eq!(sel["shapes"][0]["name"], "Ellipse.1");
        assert_eq!(sel["shapes"][0]["fill"], "#4472c4");
        ok_setup("move dx=0.31 dy=-0.4", &c);
        let sh = read("shape:1", &c);
        assert_eq!(sh["x_in"], 4.56, "4.25 + 0.31");
        assert_eq!(sh["y_in"], 5.1, "5.5 - 0.4");
    }

    #[test]
    fn setup_refuses_unknown_verbs_kinds_and_ids_honestly() {
        let c = ctx();
        assert!(setup("explode", &c).contains("unknown verb"));
        assert!(setup("insert rocket", &c).contains("unknown insert kind"));
    }

    /// PZ-EDITOR-MODE: the connect setup verb glues through the REAL bus (its own
    /// "exactly 2 shapes" precondition intact) and the editor arm reports the surface
    /// mode plus the generated outline over the seeded 2-node/1-edge diagram.
    #[test]
    fn setup_connect_and_the_editor_arm_report_the_seeded_diagram() {
        let c = ctx();
        ok_setup("reset", &c);
        ok_setup("insert rectangle", &c);
        ok_setup("insert process", &c);
        ok_setup("connect 1 2", &c);
        let d = read("doc", &c);
        assert_eq!(d["shapes"], 2, "two nodes seeded");
        assert_eq!(d["connectors"], 1, "the glue landed through the bus");
        // Exactly-2 precondition stays honest through the setup path too.
        let refused = setup("connect 2", &c);
        assert!(refused.contains("setup — connectShapes refused"), "{refused}");
        let e = read("editor", &c);
        assert_eq!(e["mode"], "canvas", "boot lands on the canvas");
        assert_eq!(e["nodes"], 2);
        assert_eq!(e["edges"], 1);
        let text = e["outline_text"].as_str().expect("outline_text");
        assert!(text.contains("Rectangle.1 [rect]") && text.contains("Process.1 [rect]"), "{text}");
        // The edge line is `from -> to` (the connector's name/id precedes the colon; after
        // a refused-mutation rollback the serializer's "Connector" default can be the name,
        // so the probe pins the glued PAIR, not the label).
        assert!(text.contains(": 1 -> 2\n"), "{text}");
        // Flip through the real bus command and the arm follows.
        assert!(setup("select none", &c).starts_with("setup ok"));
        let bus = crate::ops::build_bus().expect("bus");
        let flipped = bus
            .exec(&Command::new("toggleEditorMode"), &c)
            .expect("owned");
        assert!(flipped.is_ok(), "{flipped:?}");
        assert_eq!(read("editor", &c)["mode"], "outline", "the flip moved the surface");
    }

    #[test]
    fn unknown_arm_is_an_error_not_a_guess() {
        let c = ctx();
        let out = probe("nonsense", &c);
        let v: Value = serde_json::from_str(&out).expect("json");
        assert!(v["error"].as_str().unwrap_or_default().contains("unknown probe"));
        assert!(read("page:x", &c)["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not a page number"));
    }
}

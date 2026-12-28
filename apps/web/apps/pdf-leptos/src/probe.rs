//! Gate hooks for the pdf app — the presentation app's `woProbe` shape (B-SLIDE's accepted
//! pattern), applied to the pdf editor.
//!
//! This engine is a VIEWER+ANNOTATOR by nature: `wo-pdf` parses pages, per-page text and
//! /Annots, and THIS editor edits only the annotation layer (page content is immutable —
//! the raw bytes never change). The hooks probe what IS there, honestly:
//!
//! * `window.woProbe(what)` — a READ-ONLY view over the parsed document and the app's
//!   state: the document (page count, page sizes/rotations, text, annotation counts), the
//!   current page with its annotation bodies (subtype, rect in pt, contents, author,
//!   color, quadPoints), one annotation, the selection, the layout (zoom, the viewport
//!   transform px-per-pt, the canvas pixel extent, thumbnails), and render state
//!   (undo/redo depths, pdf.js render caches, session, status). Every arm returns JSON
//!   (`{"error":…}` on a bad arm name). A probe MUST NOT be able to mutate anything.
//! * `window.woSetup(request)` — the gate's SETUP hook: it (re)opens the committed
//!   fixture through the app's REAL parse path, moves the current page, places an
//!   annotation through the EXACT function the canvas click handler runs, and sets the
//!   selection the way a click would. Setup is not the effect under test.

use leptos::prelude::*;
use serde_json::{json, Value};
use wo_pdf::model::PdfAnnotation;

use crate::ops::{self, AppCtx, Tool};

/// The committed fixture pdf (2 pages / 1 parsed Text annotation, real content streams) —
/// the `reset`/`fixture` setup verbs open it through the app's REAL parse path,
/// synchronously (a setup hook answers in one call; no fetch). It is ALSO the document
/// pdf.js holds after boot, so the model and the rendered pixels stay the same document.
const FIXTURE_PDF: &[u8] = include_bytes!("../tests/fixture/sample.pdf");

/// pt rounded for probe output (the engine stores f32; the probes report clean pt).
fn pt(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

/// A color as `#rrggbb` (the model stores [r,g,b] ratios; the probes report the UI
/// spelling the React tool colors map to).
fn color(v: &Option<[f32; 3]>) -> Value {
    match v {
        Some([r, g, b]) => json!(format!(
            "#{:02x}{:02x}{:02x}",
            (r * 255.0).round() as u32,
            (g * 255.0).round() as u32,
            (b * 255.0).round() as u32
        )),
        None => Value::Null,
    }
}

/// One annotation as JSON: subtype, rect (pt, y up), contents, author, quad points, color,
/// opacity, name — everything a tool-placement or delete probe asserts.
fn annot_json(a: &PdfAnnotation) -> Value {
    let [llx, lly, urx, ury] = a.rect;
    json!({
        "subtype": a.subtype,
        "rect": [pt(llx), pt(lly), pt(urx), pt(ury)],
        "contents": a.contents,
        "author": a.author,
        "modified": a.modified,
        "quad_points": a.quad_points.as_ref().map(|q| q.iter().map(|v| pt(*v)).collect::<Vec<_>>()),
        "color": color(&a.color),
        "opacity": a.opacity,
        "name": a.name,
        "border": a.border,
    })
}

/// A page WITHOUT the annotation bodies: number, size in pt, rotation, text length and a
/// text snippet, annotation count — the `doc` arm's row per page.
fn page_row(ctx: &AppCtx, index: usize) -> Value {
    ctx.doc.with_untracked(|d| {
        let Some(p) = d.pages.get(index) else {
            return json!({ "error": format!("no page {}", index + 1) });
        };
        let (w, h) = ops::page_pt(p);
        json!({
            "index": index,
            "current": ctx.current_page.get_untracked() == index,
            "number": p.number,
            "width_pt": pt(w as f32),
            "height_pt": pt(h as f32),
            "rotation": p.rotation,
            "has_text": p.text.as_deref().map(|t| !t.is_empty()),
            "text_chars": p.text.as_deref().map(|t| t.len()).unwrap_or(0),
            "text_head": p.text.as_deref().map(|t| t.chars().take(40).collect::<String>()),
            "annotations": p.annotations.len(),
        })
    })
}

/// The whole document: page count, page rows, annotation totals, metadata. THE truth arm —
/// everything else is a focused view over the same parse.
fn doc_json(ctx: &AppCtx) -> Value {
    ctx.doc.with_untracked(|d| {
        let annots: usize = d.pages.iter().map(|p| p.annotations.len()).sum();
        json!({
            "page_count": d.pages.len(),
            "current_page": ctx.current_page.get_untracked(),
            "annotations": annots,
            "version": d.version,
            "linearized": d.linearized,
            "encryption": d.encryption.is_some(),
            "title": d.metadata.title,
            "pages": (0..d.pages.len())
                .map(|i| page_row(ctx, i))
                .collect::<Vec<_>>(),
        })
    })
}

/// The current (or named, 1-based) page WITH its annotation bodies.
fn page_json(ctx: &AppCtx, which: Option<usize>) -> Value {
    let idx = which.unwrap_or_else(|| ctx.current_page.get_untracked());
    let row = page_row(ctx, idx);
    if row.get("error").is_some() {
        return row;
    }
    let annots = ctx.doc.with_untracked(|d| {
        d.pages
            .get(idx)
            .map(|p| p.annotations.iter().map(annot_json).collect::<Vec<_>>())
            .unwrap_or_default()
    });
    let mut v = row;
    v.as_object_mut()
        .expect("page json is an object")
        .insert("annotations_detail".into(), json!(annots));
    v
}

/// `woProbe("annot:1:0")` — one annotation's full record (page 1-based, index 0-based), or
/// `{"missing":true}` when the page/annotation does not exist.
fn single_annot(page1: usize, idx: usize, ctx: &AppCtx) -> String {
    let out = ctx.doc.with_untracked(|d| {
        d.pages.get(page1.checked_sub(1).unwrap_or(usize::MAX)).and_then(|p| {
            p.annotations.get(idx).map(|a| {
                let mut v = annot_json(a);
                v.as_object_mut()
                    .expect("annot json is an object")
                    .insert("page".into(), json!(page1 - 1));
                v
            })
        })
    });
    let out = out.unwrap_or_else(|| json!({ "missing": true }));
    serde_json::to_string(&out).unwrap_or_else(|e| err(&e.to_string()))
}

/// The selection: the selected annotation as `(page, index)` + its full record.
fn selection_json(ctx: &AppCtx) -> Value {
    let sel = ctx.selected.get_untracked();
    let record = sel.and_then(|(pi, ai)| {
        ctx.doc.with_untracked(|d| {
            d.pages
                .get(pi)
                .and_then(|p| p.annotations.get(ai))
                .map(|a| annot_json(a))
        })
    });
    json!({
        "page": sel.map(|(p, _)| p),
        "index": sel.map(|(_, i)| i),
        "annot": record,
    })
}

/// The app's layout truth: the zoom, the VIEWPORT TRANSFORM (canvas px per pdf pt — what
/// every click coordinate and overlay rect is scaled by), the current page, the thumbnails
/// flag, and the pixel extent the current page canvas paints at.
fn layout_json(ctx: &AppCtx) -> Value {
    let zoom = ctx.zoom.get_untracked();
    let cur = ctx.current_page.get_untracked();
    let (w, h) = ctx
        .pages
        .sizes
        .get_untracked()
        .get(cur)
        .copied()
        .unwrap_or((0, 0));
    json!({
        "zoom": zoom,
        "current_page": cur,
        "page_count": ctx.doc.with_untracked(|d| d.pages.len()),
        "thumbs": ctx.thumbs.get_untracked(),
        "px_per_pt": (ops::px_per_pt(zoom) * 1000.0).round() / 1000.0,
        "canvas_px": [w, h],
    })
}

/// The app's render/session state: undo/redo depths, the pdf.js render caches, the active
/// tool, the search query, the session, the status.
fn render_json(ctx: &AppCtx) -> Value {
    json!({
        "undo_depth": ctx.undo.lock().expect("undo lock").len(),
        "redo_depth": ctx.redo.lock().expect("redo lock").len(),
        "tool": ctx.tool.get_untracked().map(|t| t.name()),
        "query": ctx.query.get_untracked(),
        "render_ready": ctx.render_ready.get_untracked(),
        "rendered": ctx.rendered.lock().expect("render lock").len(),
        "pending": ctx.pending.lock().expect("pending lock").len(),
        "failed": ctx.failed.lock().expect("failed lock").len(),
        "text_pages_loaded": ctx.text_loaded.lock().expect("text lock").len(),
        "session": ctx.session.get(),
        "status": ctx.status.get_untracked(),
    })
}

/// The chrome flags the spec's show/hide + theme controls drive (toolbar, status bar,
/// theme, thumbnails, edit mode) — the `chrome` arm the View probes read; the DOM class
/// on `.app` (`no-toolbar` / `no-statusbar`) and `data-theme` on `<html>` mirror it.
fn chrome_json(ctx: &AppCtx) -> Value {
    json!({
        "edit_mode": ctx.edit_mode.get_untracked(),
        "toolbar": ctx.toolbar.get_untracked(),
        "statusbar": ctx.statusbar.get_untracked(),
        "dark": ctx.dark.get_untracked(),
        "thumbs": ctx.thumbs.get_untracked(),
    })
}

/// The live command bar at the CURRENT edit-mode state: each visible tab's control ids +
/// commands in render order, plus the pinned BAR_SPEC rows (tab/group/id/command). The
/// ribbon gate cross-checks this against the DOM — the placement (tab/group) truth the
/// shell's flat panel cannot carry.
fn bar_json(ctx: &AppCtx) -> Value {
    let edit_mode = ctx.edit_mode.get_untracked();
    json!({
        "edit_mode": edit_mode,
        "tabs": ops::bar_tabs_visible(edit_mode)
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

/// `woProbe(what)` — the arms. Unknown arms answer `{"error": …}`, never a guess.
pub fn probe(what: &str, ctx: &AppCtx) -> String {
    let arm = what.trim();
    if let Some(rest) = arm.strip_prefix("annot:") {
        let mut it = rest.split(':');
        let (p, i) = (it.next(), it.next());
        return match (p.and_then(|v| v.parse::<usize>().ok()), i.and_then(|v| v.parse::<usize>().ok())) {
            (Some(p), Some(i)) if p >= 1 => single_annot(p, i, ctx),
            _ => err(&format!("{rest:?} is not annot:<1-based page>:<index>")),
        };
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
        "layout" => serde_json::to_string(&layout_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "render" => serde_json::to_string(&render_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "bar" => serde_json::to_string(&bar_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        "chrome" => serde_json::to_string(&chrome_json(ctx)).unwrap_or_else(|e| err(&e.to_string())),
        other => err(&format!("unknown probe {other}")),
    }
}

/// The document's page count (the setup verbs' range check).
fn page_count(ctx: &AppCtx) -> usize {
    ctx.doc.with_untracked(|d| d.pages.len())
}

fn err(message: &str) -> String {
    serde_json::to_string(&json!({ "error": message }))
        .unwrap_or_else(|_| "{\"error\":\"probe json failed\"}".to_string())
}

// ── the gate's SETUP hook ────────────────────────────────────────────────────────────────

/// `woSetup(request)` verbs — placement runs through the EXACT function the canvas click
/// handler calls ([`ops::place_annotation`]), selection through the setter a click uses,
/// so undo history and the overlay stay what a user's actions would leave behind:
///   reset             reopen the committed fixture (the doc pdf.js holds), restore the
///                     view defaults (zoom 100, thumbnails off)
///   fixture           the same reopen, without touching the session
///   page <n>          make page n current (1-based), like the thumbnails' click does
///   place <tool> <x> <y>   place an annotation at PDF pt (x, y) on the CURRENT page
///                     through the click handler's own path (highlight|strikeout|
///                     underline|textnote|stamp|freetext) — selects it, like a click
///   select <p>,<i>|none    select annotation i on page p (0-based), or clear
pub fn setup(request: &str, ctx: &AppCtx) -> String {
    let mut parts = request.split_whitespace();
    let verb = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest = request.trim()[verb.len().min(request.trim().len())..]
        .trim()
        .to_string();
    match verb.as_str() {
        "reset" | "fixture" => match ctx.open_bytes(FIXTURE_PDF) {
            Err(e) => format!("setup — fixture failed: {e}"),
            Ok(detail) => {
                ctx.zoom.set(100);
                ctx.fit.set(None);
                ctx.thumbs.set(false);
                ctx.edit_mode.set(false);
                ctx.toolbar.set(true);
                ctx.statusbar.set(true);
                ctx.dark.set(false);
                if verb == "reset" {
                    ctx.session.clear();
                }
                format!("setup ok — sample pdf reopened ({detail})")
            }
        },
        "page" => match rest.trim().parse::<usize>() {
            Ok(n) if n >= 1 && n <= page_count(ctx) => {
                ctx.current_page.set(n - 1);
                format!("setup ok — page {n} of {} is current", page_count(ctx))
            }
            _ => format!(
                "setup — {:?} is not a page in 1..={}",
                rest.trim(),
                page_count(ctx)
            ),
        },
        "place" => {
            let mut it = rest.split_whitespace();
            let tool = it.next().unwrap_or("");
            let (x, y) = (it.next(), it.next());
            let tool = match tool {
                "highlight" => Some(Tool::Highlight),
                "strikeout" => Some(Tool::StrikeOut),
                "underline" => Some(Tool::Underline),
                "textnote" => Some(Tool::TextNote),
                "stamp" => Some(Tool::Stamp),
                "freetext" => Some(Tool::FreeText),
                _ => None,
            };
            let (Some(tool), Some(Ok(x)), Some(Ok(y))) = (
                tool,
                x.map(|v| v.parse::<f32>()),
                y.map(|v| v.parse::<f32>()),
            ) else {
                return format!(
                    "setup — place needs a tool and pt coordinates (highlight|strikeout|underline|textnote|stamp|freetext <x> <y>), got {rest:?}"
                );
            };
            match ops::place_annotation(ctx, ctx.current_page.get_untracked(), x, y, tool) {
                Ok(detail) => format!("setup ok — {detail}"),
                Err(reason) => format!("setup — place refused: {reason}"),
            }
        }
        "select" => {
            let want = rest.trim();
            if want == "none" {
                ctx.selected.set(None);
                ctx.sync_overlay();
                return "setup ok — selection cleared".into();
            }
            let parsed = want.split_once(',').and_then(|(p, i)| {
                Some((p.trim().parse::<usize>().ok()?, i.trim().parse::<usize>().ok()?))
            });
            let known = ctx.doc.with_untracked(|d| {
                let Some((p, i)) = parsed else { return false };
                d.pages.get(p).is_some_and(|pg| pg.annotations.len() > i)
            });
            if !known {
                return format!("setup — no annotation {want:?} (select <page>,<index> 0-based, or none)");
            }
            let (p, i) = parsed.expect("checked above");
            ctx.selected.set(Some((p, i)));
            ctx.sync_overlay();
            format!("setup ok — annotation {want} selected")
        }
        other => format!("setup — unknown verb {other:?} (reset/fixture/page/place/select)"),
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
    fn doc_reports_page_count_pages_and_the_fixture_annotation() {
        let c = ctx();
        ok_setup("reset", &c);
        let d = read("doc", &c);
        assert_eq!(d["page_count"], 2, "the fixture has 2 pages");
        assert_eq!(d["annotations"], 1, "the fixture carries 1 parsed annotation");
        assert_eq!(d["current_page"], 0, "boot lands on page 1");
        assert_eq!(d["pages"][0]["number"], 1);
        assert_eq!(d["pages"][0]["width_pt"], 612.0);
        assert_eq!(d["pages"][0]["height_pt"], 792.0);
        assert_eq!(d["pages"][0]["annotations"], 1);
        assert_eq!(d["pages"][1]["annotations"], 0);
        assert_eq!(
            d["pages"][0]["has_text"], true,
            "the parser extracted the page text"
        );
    }

    #[test]
    fn page_arm_reports_annotations_and_current_page() {
        let c = ctx();
        ok_setup("reset", &c);
        let p = read("page", &c);
        assert_eq!(p["index"], 0);
        assert_eq!(p["current"], true);
        let annots = p["annotations_detail"].as_array().expect("annotations_detail");
        assert_eq!(annots.len(), 1);
        assert_eq!(annots[0]["subtype"], "Text");
        assert_eq!(annots[0]["rect"], json!([440.0, 640.0, 560.0, 700.0]));
        assert!(
            annots[0]["contents"]
                .as_str()
                .unwrap_or_default()
                .contains("parsed from the fixture"),
            "the parsed note travels with the annotation"
        );
        let two = read("page:2", &c);
        assert_eq!(two["index"], 1);
        assert_eq!(
            two["annotations_detail"].as_array().map(Vec::len),
            Some(0),
            "page 2 carries no annotations"
        );
        assert!(read("page:9", &c)["error"]
            .as_str()
            .unwrap_or_default()
            .contains("no page"));
    }

    #[test]
    fn annot_arm_reads_one_annotation_and_reports_missing() {
        let c = ctx();
        ok_setup("reset", &c);
        let a = read("annot:1:0", &c);
        assert_eq!(a["subtype"], "Text");
        assert_eq!(a["page"], 0);
        assert_eq!(read("annot:2:0", &c)["missing"], true, "page 2 has none");
        assert_eq!(read("annot:1:5", &c)["missing"], true, "an unknown index says so");
    }

    #[test]
    fn selection_reports_the_selected_annotation() {
        let c = ctx();
        ok_setup("reset", &c);
        assert!(read("selection", &c)["page"].is_null(), "nothing selected at boot");
        ok_setup("select 0,0", &c);
        let sel = read("selection", &c);
        assert_eq!(sel["page"], 0);
        assert_eq!(sel["index"], 0);
        assert_eq!(sel["annot"]["subtype"], "Text");
        ok_setup("select none", &c);
        assert!(read("selection", &c)["page"].is_null());
        assert!(setup("select 0,9", &c).contains("no annotation"));
    }

    #[test]
    fn chrome_reports_the_view_flags_the_show_hide_controls_drive() {
        let c = ctx();
        ok_setup("reset", &c);
        let ch = read("chrome", &c);
        assert_eq!(ch["edit_mode"], false);
        assert_eq!(ch["toolbar"], true, "reset restores the toolbar");
        assert_eq!(ch["statusbar"], true);
        assert_eq!(ch["dark"], false, "reset restores the light theme");
        assert_eq!(ch["thumbs"], false);
        c.dark.set(true);
        assert_eq!(read("chrome", &c)["dark"], true);
    }

    #[test]
    fn layout_reports_zoom_transform_and_current_page() {
        let c = ctx();
        ok_setup("reset", &c);
        let l = read("layout", &c);
        assert_eq!(l["zoom"], 100);
        assert_eq!(l["current_page"], 0);
        assert_eq!(l["thumbs"], false);
        assert_eq!(l["px_per_pt"], 1.333, "96 dpi over 72 pt/in — the viewport transform");
        assert_eq!(l["canvas_px"], json!([816, 1056]), "612×792 pt at that transform");
        c.zoom.set(150);
        c.set_sizes();
        let l = read("layout", &c);
        assert_eq!(l["px_per_pt"], 2.0);
        assert_eq!(l["canvas_px"], json!([1224, 1584]));
        ok_setup("page 2", &c);
        let l = read("layout", &c);
        assert_eq!(l["current_page"], 1, "the layout follows the current page");
    }

    #[test]
    fn render_reports_history_caches_tool_and_status() {
        let c = ctx();
        ok_setup("reset", &c);
        ok_setup("place highlight 300 417", &c);
        let r = read("render", &c);
        assert_eq!(r["undo_depth"], 1, "the placed annotation is undoable");
        assert_eq!(r["redo_depth"], 0);
        assert_eq!(r["tool"], Value::Null, "no tool active (clicks select)");
        assert!(r["session"].is_null(), "no docserver session on the gate");
        assert_eq!(r["render_ready"], false, "no pdf.js on the host (set after boot)");
    }

    #[test]
    fn probe_arms_are_read_only() {
        let c = ctx();
        ok_setup("reset", &c);
        ok_setup("place highlight 300 417", &c);
        let before = read("doc", &c).to_string();
        for arm in ["doc", "page", "page:2", "annot:1:0", "selection", "layout", "render"] {
            let _ = probe(arm, &c);
        }
        assert_eq!(read("doc", &c).to_string(), before, "no probe arm may mutate");
        let r = read("render", &c);
        assert_eq!(r["undo_depth"], 1, "probes leave no undo entries");
    }

    #[test]
    fn setup_place_runs_the_click_handlers_own_path() {
        let c = ctx();
        ok_setup("reset", &c);
        ok_setup("place freetext 100 200", &c);
        let d = read("doc", &c);
        assert_eq!(d["annotations"], 2, "the fixture annot + the placed one");
        let a = read("annot:1:1", &c);
        assert_eq!(a["subtype"], "FreeText");
        assert_eq!(a["rect"], json!([100.0, 170.0, 212.5, 200.0]), "the 112.5×30 pt footprint, y up");
        assert_eq!(a["contents"], json!(""), "text tools carry an empty note");
        assert_eq!(a["name"], "wo-annot-1", "the fixture's parsed annot carries no /Name, so the first placed one takes #1");
        assert_eq!(a["color"], "#4db04f", "the React tool color (ratio-to-byte rounding, the probe's own #rrggbb math)");
        assert_eq!(a["border"], json!([0.0, 0.0, 0.0]), "FreeText carries a border");
        assert_eq!(a["quad_points"], Value::Null, "FreeText is not a markup tool");
        // A markup tool carries quadPoints instead.
        ok_setup("place underline 50 300", &c);
        let m = read("annot:1:2", &c);
        assert_eq!(m["subtype"], "Underline");
        assert_eq!(
            m["quad_points"].as_array().map(Vec::len),
            Some(8),
            "the rect's 4 corners, y up"
        );
        // The placed annotation is selected, like every click placement.
        assert_eq!(read("selection", &c)["index"], 2);
    }

    #[test]
    fn setup_page_moves_and_refuses_bad_numbers() {
        let c = ctx();
        ok_setup("reset", &c);
        ok_setup("page 2", &c);
        assert_eq!(read("doc", &c)["current_page"], 1);
        assert!(setup("page 9", &c).contains("is not a page"));
        assert!(setup("page x", &c).contains("is not a page"));
    }

    #[test]
    fn setup_refuses_unknown_verbs_and_bad_places_honestly() {
        let c = ctx();
        assert!(setup("explode", &c).contains("unknown verb"));
        assert!(setup("place rocket 1 2", &c).contains("place needs a tool"));
        assert!(setup("place highlight", &c).contains("place needs a tool"));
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
        assert!(read("annot:1", &c)["error"]
            .as_str()
            .unwrap_or_default()
            .contains("annot:"));
    }
}

//! wo-visio-leptos — the World-Office DIAGRAM editor in Rust → wasm: a thin app on the
//! generic `wo-editor-shell` (docclient, canvas pages, command bus, app frame) over the
//! repo's `wo-visio` VSDX engine. THE REFERENCE PORT the pdf / slide / sheet apps copy.
//!
//! Division of labor (the user's modular-architecture constraint, kept):
//! * shell (`wo-editor-shell`) — command bar, status line, `?doc=`/`?doc_id=` boot, the
//!   `/api/documents` client, the conversion client, the page canvas. Untouched by this app.
//! * engine (`wo-visio`) — VSDX parse + serialize. Untouched by this app.
//! * THIS app — the format brain: the local raster adapter ([`raster`]), the command
//!   meanings ([`ops`]), and the wasm wiring below (boot, file verbs, click-to-select).

mod ops;
mod probe;
mod raster;

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wo_editor_shell::app_frame::{bar_commands, boot_document, CommandBar};
use wo_editor_shell::canvas::{paint, CanvasPageView, PagePixels};
use wo_editor_shell::command_bus::Command;
use wo_editor_shell::docclient;

use crate::ops::AppCtx;

/// The sheet/word/presentation apps' `PROBE_CTX` pattern: the gate hooks need the app's
/// `AppCtx`, and this app owns it.
static PROBE_CTX: std::sync::OnceLock<std::sync::Arc<ops::AppCtx>> = std::sync::OnceLock::new();

/// `window.woProbe(what)` — the gate's read-only engine view (camelCase on purpose:
/// JS-facing). Every arm returns JSON; a probe can never mutate.
pub fn wo_probe(what: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::probe(&what, ctx),
        None => "{\"error\":\"the app context is not up yet\"}".to_string(),
    }
}

/// `window.woSetup(request)` — the gate's SETUP hook: opens diagrams / selects / inserts
/// through the app's own paths (undo history + repaint included), never the effect itself.
pub fn wo_setup(request: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::setup(&request, ctx),
        None => "setup — the app context is not up yet".to_string(),
    }
}

/// The one-page blank diagram as bytes — the boot's blank callback (never a docx).
fn blank_bytes() -> Vec<u8> {
    wo_visio::VisioSerializer::new()
        .serialize(&ops::blank_diagram())
        .unwrap_or_default()
}

/// `GET url` → bytes. Plain web-sys so the app stays ONE wasm module (no JS glue) — the word
/// app's fetch_doc, verbatim in spirit.
async fn fetch_doc(url: &str) -> Result<Vec<u8>, String> {
    let win = web_sys::window().ok_or("no window")?;
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    let req = web_sys::Request::new_with_str_and_init(url, &init)
        .map_err(|_| format!("{url}: request rejected"))?;
    let resp = wasm_bindgen_futures::JsFuture::from(win.fetch_with_request(&req))
        .await
        .map_err(|_| format!("{url}: network error"))?;
    let resp: web_sys::Response = resp
        .dyn_into()
        .map_err(|_| "fetch returned no response".to_string())?;
    if !resp.ok() {
        return Err(format!("{} {}", resp.status(), url));
    }
    let body = wasm_bindgen_futures::JsFuture::from(
        resp.array_buffer()
            .map_err(|_| "body is not bytes".to_string())?,
    )
    .await
    .map_err(|_| format!("{url}: body read failed"))?;
    Ok(js_sys::Uint8Array::new(&body).to_vec())
}

/// `?name=value` from a query string, percent-decoded (str-sized locals, no js-sys types).
fn param(q: &str, name: &str) -> Option<String> {
    let decoded = js_sys::decode_uri_component(q).ok()?;
    let decoded = decoded.as_string()?;
    for pair in decoded.trim_start_matches('?').split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == name {
            return Some(v.to_string());
        }
    }
    None
}

/// `zoom value=150`, `moveShape dx=0.5` → `(name, Command)`: the bar's dispatch string shape
/// (the select controls append `key=value` tokens; buttons send the bare name).
fn parse_dispatch(raw: &str) -> (String, Command) {
    let mut parts = raw.split_whitespace();
    let name = parts.next().unwrap_or(raw).to_string();
    let mut cmd = Command::new(name.clone());
    for tok in parts {
        if let Some((k, v)) = tok.split_once('=') {
            cmd = cmd.arg(k, v);
        }
    }
    (name, cmd)
}

/// Hand converted bytes to the user as a download (Blob → object URL → anchor click).
fn download_blob(bytes: &[u8], filename: &str, mime: &str) -> Result<(), String> {
    let doc = web_sys::window()
        .ok_or("no window")?
        .document()
        .ok_or("no document")?;
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes).into());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let blob = web_sys::Blob::new_with_buffer_source_sequence_and_options(&parts, &opts)
        .map_err(|e| format!("blob: {e:?}"))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|e| format!("object url: {e:?}"))?;
    let a: web_sys::HtmlAnchorElement = doc
        .create_element("a")
        .map_err(|e| format!("anchor: {e:?}"))?
        .dyn_into()
        .map_err(|_| "anchor is not an anchor".to_string())?;
    a.set_href(&url);
    a.set_download(filename);
    let _ = a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

/// The whole frame: command bar (the React toolbar's command set), status line, the shell's
/// page canvas driven by the LOCAL raster adapter, the minimap, click-to-select.
fn app_view(ctx: Arc<AppCtx>) -> impl IntoView {
    let status = ctx.status;
    let bus =
        ops::build_bus().expect("the bus builds — module ownership is disjoint by construction");
    let pixels: PagePixels = AppCtx::pixels(&ctx);

    let ctx_click = ctx.clone();
    let on_click = Callback::new(move |(page, x, y): (usize, f32, f32)| {
        match ctx_click.hit_test(page, x, y) {
            Some((idx, id)) => {
                let (label, shape_id) = ctx_click
                    .doc
                    .with_untracked(|d| {
                        d.pages.get(page).and_then(|p| p.shapes.get(idx)).map(|s| {
                            (
                                format!(
                                    "{} (#{}) {:.1}×{:.1} in at ({:.2}, {:.2})",
                                    s.name.as_deref().unwrap_or("Shape"),
                                    s.id,
                                    s.width,
                                    s.height,
                                    s.x,
                                    s.y
                                ),
                                s.id.clone(),
                            )
                        })
                    })
                    .unwrap_or((id, String::new()));
                ctx_click.selection.set(vec![shape_id]);
                ctx_click.sync_selection_overlay();
                status.set(format!("selected {label}"));
            }
            None => {
                ctx_click.selection.set(vec![]);
                ctx_click.sync_selection_overlay();
                status.set(format!(
                    "selection cleared — no shape on page {} at that point",
                    page + 1
                ));
            }
        }
    });

    // Boot invariant, asserted in tests: the bar and the bus agree exactly.
    debug_assert!(bus.audit(&bar_commands(&ops::bar_tabs())).is_clean());
    let bus_file = bus;
    let ctx_file = ctx.clone();
    let on_command = Callback::new(move |raw: String| {
        let (name, cmd) = parse_dispatch(&raw);
        let base = docclient::base_url();
        // The file verbs are async docserver round-trips (docclient + conversion client) —
        // dispatched here, before the bus; the bus still OWNS the names (audit-clean).
        match name.as_str() {
            "newDocument" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = async_new_document(&base, &ctx).await;
                    ctx.status.set(note);
                });
            }
            "saveDocument" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match ctx.serialize() {
                        Err(e) => format!("saveDocument — {e}"),
                        Ok(bytes) => {
                            match wo_editor_shell::app_frame::save_document(
                                &base,
                                &ctx.session,
                                &bytes,
                            )
                            .await
                            {
                                Ok(()) => format!(
                                    "saveDocument ok — {} bytes → docserver document {}",
                                    bytes.len(),
                                    ctx.session.get().unwrap_or_default()
                                ),
                                Err(e) => format!("saveDocument — {e}"),
                            }
                        }
                    };
                    ctx.status.set(note);
                });
            }
            // Export SVG/PNG: honest refusals, and the refusal is the DELIVERABLE. The
            // conversion matrix has no vsdx→svg and no vsdx→png pair (E-SLIDE-VISIO
            // re-measured live: the docserver answers "Conversion from vsdx to svg/png is
            // not supported"), and no diagram render pipeline exists anywhere in the fleet
            // to build one here — G-RASTER re-investigated (2026-12-12): wo-visio ships
            // parser+serializer only, wo-renderer/wo-chart have no diagram consumer, and
            // this app's own src/raster.rs paints CLIENT-side in wasm, which is a browser
            // rendering, not a server conversion — the honesty rule forbids calling it an
            // export. The only vsdx targets the matrix has are identity flips
            // (vsdm — the x2t converter returns the bytes unchanged, so a "vsdm download"
            // would be this file with a swapped extension) and a JSON bridge dump — neither
            // is a conversion worth shipping. The app sends its canonical vsdx and surfaces
            // the server's own sentence; no client-side fake.
            "exportSvg" | "exportPng" => {
                let ctx = ctx_file.clone();
                let to = if name == "exportSvg" { "svg" } else { "png" };
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match ctx.serialize() {
                        Err(e) => format!("{name} — {e}"),
                        Ok(bytes) => {
                            match wo_editor_shell::app_frame::export_document(
                                &base, "vsdx", to, &bytes,
                            )
                            .await
                            {
                                Ok(out) => {
                                    let fname = format!("diagram.{to}");
                                    let mime = if to == "svg" {
                                        "image/svg+xml"
                                    } else {
                                        "image/png"
                                    };
                                    match download_blob(&out, &fname, mime) {
                                        Ok(()) => format!(
                                            "{name} ok — docserver converted {} → {} bytes (downloaded as {fname})",
                                            bytes.len(),
                                            out.len()
                                        ),
                                        Err(e) => format!(
                                            "{name} — converted to {} bytes but the download failed: {e}",
                                            out.len()
                                        ),
                                    }
                                }
                                Err(e) => format!("{name} — {e}"),
                            }
                        }
                    };
                    ctx.status.set(note);
                });
            }
            _ => match bus_file.exec(&cmd, ctx_file.as_ref()) {
                Some(Ok(detail)) => status.set(format!("{name} ok — {detail}")),
                Some(Err(reason)) => status.set(format!("{name} — {reason}")),
                None => status.set(format!(
                    "{name} — not owned by any module (the bar and the bus disagree; bug)"
                )),
            },
        }
    });

    let tabs = ops::bar_tabs();
    // Boot invariant, asserted at startup in tests: the bar and the bus agree exactly.

    // The editor-mode plane (PZ-EDITOR-MODE): canvas ⇄ generated outline. The canvas and
    // the minimap are the canvas mode's surface; the outline textarea is outline mode's.
    // Show REMOUNTS the chosen branch on every flip, so each flip re-reads the live doc.
    let ctx_surface = ctx.clone();
    let ctx_canvas = ctx.clone();
    let ctx_mm_canvas = ctx.clone();
    // The outline branch is its own Show children closure — it needs its own binding
    // (the fallback closure above captures ctx_canvas by move).
    let ctx_outline = ctx.clone();
    let canvas_pixels = pixels.clone();
    let mm_pixels = pixels.clone();
    let status_canvas = status;
    // RwSignal<bool> is Copy, so these getters capture only Copy state and stay `Fn`
    // (the nested Show moves them around).
    let editor_mode = ctx_surface.editor_mode;
    let minimap_on = ctx_mm_canvas.minimap;
    let show_outline = move || editor_mode.get();
    let show_minimap = move || minimap_on.get();
    let tb_on = ctx.toolbar;
    let sb_on = ctx.statusbar;
    view! {
        <div
            class="app"
            class:no-toolbar=move || !tb_on.get()
            class:no-statusbar=move || !sb_on.get()
        >
            <CommandBar tabs=tabs on_command=on_command />
            <div class="workspace">
                <Show when=show_outline fallback=move || {
                    // Per-call locals: a nested view closure is built by MOVING its
                    // captures, so this fallback can only stay `Fn` (Show re-invokes it
                    // on every flip) if it hands the inner branch fresh clones instead
                    // of its own captured bindings.
                    let ctx_mm_call = ctx_mm_canvas.clone();
                    let mm_pixels_call = mm_pixels.clone();
                    view! {
                        <CanvasPageView
                            pages=ctx_canvas.pages
                            pixels=canvas_pixels.clone()
                            on_click=on_click
                            status=status_canvas
                        />
                        <Show when=show_minimap fallback=|| ()>
                            <Minimap ctx=ctx_mm_call.clone() pixels=mm_pixels_call.clone() />
                        </Show>
                    }
                }>
                    <OutlineView ctx=ctx_outline.clone() />
                </Show>
            </div>
            <wo_editor_shell::app_frame::StatusBar status=status />
        </div>
    }
}

/// File > New: a fresh DOCserver document when the backend is there AND its default is a
/// VSDX; otherwise a blank local diagram — and the status line says exactly which happened.
async fn async_new_document(base: &str, ctx: &AppCtx) -> String {
    match docclient::new_document(base).await {
        Ok(id) => match docclient::load_contents(base, &id).await {
            Ok(bytes) if wo_visio::is_visio_file(&bytes) => {
                ctx.session.set(&id);
                match ctx.open_bytes(&bytes) {
                    Ok(detail) => format!("newDocument ok — docserver document {id}: {detail}"),
                    Err(e) => format!("newDocument — docserver document {id} would not open: {e}"),
                }
            }
            Ok(_) => {
                ctx.session.clear();
                let detail = ctx
                    .open_bytes(&blank_bytes())
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                format!(
                    "newDocument — the docserver's default new document is not a VSDX; opened a blank local diagram{detail} (unsaved — no docserver document holds it)"
                )
            }
            Err(e) => {
                let detail = ctx
                    .open_bytes(&blank_bytes())
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                format!(
                    "newDocument — docserver load failed ({e}); opened a blank local diagram{detail}"
                )
            }
        },
        Err(e) => {
            let detail = ctx
                .open_bytes(&blank_bytes())
                .map(|d| format!(" ({d})"))
                .unwrap_or_default();
            format!(
                "newDocument — docserver unreachable ({e}); opened a blank local diagram{detail}"
            )
        }
    }
}

/// The minimap: page 1 at thumbnail size through the SAME raster seam (the shell's `paint`
/// with a small target — the adapter scales to whatever size it is given).
#[component]
fn Minimap(ctx: Arc<AppCtx>, pixels: PagePixels) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let (mw, mh) = ctx.doc.with_untracked(|d| {
        d.pages
            .first()
            .map(|p| (160u32, ((160.0 * p.height / p.width).round() as u32).max(1)))
            .unwrap_or((160, 120))
    });
    Effect::new(move |_| {
        ctx.pages.rev.track();
        if let Some(c) = canvas_ref.get() {
            if let Err(e) = paint(&c, &pixels, 0, mw, mh) {
                ctx.status.set(format!("minimap paint failed — {e}"));
            }
        }
    });
    view! {
        <div class="minimap">
            <canvas node_ref=canvas_ref width=mw height=mh></canvas>
        </div>
    }
}

/// The generated OUTLINE surface (PZ-EDITOR-MODE): a read-only mono textarea holding
/// [`ops::outline_text`] over the LIVE document. The memo tracks the doc signal, so an
/// edit made while the outline is up re-renders it in place; every flip INTO the mode
/// remounts this component, which re-reads the doc — a stale outline is a defect.
#[component]
fn OutlineView(ctx: Arc<AppCtx>) -> impl IntoView {
    let text = Memo::new(move |_| {
        ctx.doc.track();
        ctx.doc.with_untracked(|d| ops::outline_text(d))
    });
    view! {
        <textarea
            class="outline-view"
            readonly
            spellcheck=false
            aria-label="Diagram outline (editor mode)"
            prop:value=move || text.get()
        ></textarea>
    }
}

/// Boot: `?doc=<url>` vsdx bytes, else `?doc_id=<id>` through the docclient, else the blank
/// diagram — the shell's fixed order ([`boot_document`]). The app mounts AFTER the boot so
/// the first paint already has the document (the word app's fetch-then-mount shape).
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    // Gate hooks on window (the trunk loader is an inline module, not importable from a
    // probe) — the presentation app's registration shape.
    if let Some(w) = web_sys::window() {
        let _ = js_sys::Reflect::set(
            &w,
            &"woProbe".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(String) -> String>::new(wo_probe)
                .into_js_value(),
        );
        let _ = js_sys::Reflect::set(
            &w,
            &"woSetup".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(String) -> String>::new(wo_setup)
                .into_js_value(),
        );
    }
    let search = web_sys::window().and_then(|w| w.location().search().ok());
    let doc_url = search.as_deref().and_then(|q| param(q, "doc"));
    let doc_id = if doc_url.is_some() {
        None // `?doc` wins when both are present (the shell's boot order)
    } else {
        search.as_deref().and_then(|q| param(q, "doc_id"))
    };

    wasm_bindgen_futures::spawn_local(async move {
        let status = RwSignal::new("booting — opening the diagram…".to_string());
        let ctx = Arc::new(AppCtx::new(status));
        let _ = PROBE_CTX.set(ctx.clone());
        let base = docclient::base_url();
        let raw = match doc_url {
            Some(url) => match fetch_doc(&url).await {
                Ok(bytes) => Some(bytes),
                Err(e) => {
                    ctx.status
                        .set(format!("doc fetch failed — {e}; opening blank"));
                    None
                }
            },
            None => None,
        };
        let boot = boot_document(&base, raw, doc_id, &ctx.session, Some(|| blank_bytes())).await;
        match boot {
            Ok(booted) => {
                let source = match booted.source {
                    wo_editor_shell::app_frame::BootSource::RawBytes => "?doc= bytes",
                    wo_editor_shell::app_frame::BootSource::DocServer => "docserver document",
                    wo_editor_shell::app_frame::BootSource::Blank => "blank diagram",
                };
                match ctx.open_bytes(&booted.bytes) {
                    Ok(detail) => ctx.status.set(format!("ready — {source}: {detail}")),
                    Err(e) => {
                        // A boot payload the engine cannot read is honest, not fatal: blank
                        // diagram + the reason, on the status line.
                        let blank = ctx.open_bytes(&blank_bytes()).unwrap_or_default();
                        ctx.status.set(format!(
                            "ready — {source} failed to open ({e}); blank diagram: {blank}"
                        ));
                    }
                }
                // booted.doc_id is already recorded in ctx.session by boot_document.
            }
            Err(e) => ctx.status.set(format!("boot failed — {e}")),
        }
        let ctx_view = ctx.clone();
        leptos::mount::mount_to_body(move || app_view(ctx_view.clone()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use wo_editor_shell::command_bus::Command;

    #[test]
    fn dispatch_strings_split_into_name_and_args() {
        let (name, cmd) = parse_dispatch("zoom value=150");
        assert_eq!(name, "zoom");
        assert_eq!(cmd.get("value"), Some("150"));
        let (name, cmd) = parse_dispatch("insertRectangle");
        assert_eq!(name, "insertRectangle");
        assert_eq!(cmd.get("value"), None);
        let (name, cmd) = parse_dispatch("moveShape dx=0.25 dy=-0.5");
        assert_eq!(name, "moveShape");
        assert_eq!(cmd.get("dx"), Some("0.25"));
        assert_eq!(cmd.get("dy"), Some("-0.5"));
    }

    #[test]
    fn blank_diagram_serializes_and_parses_through_the_engine() {
        let bytes = blank_bytes();
        assert!(wo_visio::is_visio_file(&bytes), "blank is a real VSDX");
        let doc = wo_visio::VisioParser::new().parse(&bytes).expect("parses");
        assert_eq!(doc.pages.len(), 1);
        assert!(doc.pages[0].shapes.is_empty());
    }

    #[test]
    fn dispatch_unknown_command_reports_not_owned() {
        // The bus refuses to route a name no module owns — the app status says so honestly.
        let bus = ops::build_bus().expect("bus builds");
        let ctx = ops::AppCtx::new(RwSignal::new(String::new()));
        let res = bus.exec(&Command::new("makeCoffee"), &ctx);
        assert!(
            res.is_none(),
            "unowned commands must fall through, not fake"
        );
    }

    #[test]
    fn file_verbs_are_owned_but_answer_honestly_through_the_sync_bus() {
        let bus = ops::build_bus().expect("bus builds");
        let ctx = ops::AppCtx::new(RwSignal::new(String::new()));
        for name in ["newDocument", "saveDocument", "exportSvg", "exportPng"] {
            let res = bus
                .exec(&Command::new(name), &ctx)
                .unwrap_or_else(|| panic!("{name} must be owned"));
            assert!(res.is_err(), "{name} must not fake success on the host");
        }
    }
}

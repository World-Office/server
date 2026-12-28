//! wo-pdf-leptos — the World-Office PDF editor in Rust → wasm: a thin app on the generic
//! `wo-editor-shell` (docclient, canvas pages, command bus, app frame) over the repo's
//! `wo-pdf` engine, with page rasters + text layers from vendored pdf.js. The visio
//! reference port's layout, kept 1:1.
//!
//! Division of labor (the user's modular-architecture constraint, kept):
//! * shell (`wo-editor-shell`) — command bar, status line, `?doc=`/`?doc_id=` boot, the
//!   `/api/documents` client, the conversion client, the page canvas. Untouched by this app.
//! * engine (`wo-pdf`) — PDF parse (pages, per-page text, /Annots) + serialize. Untouched.
//! * THIS app — the format brain: the pdf.js bridge ([`pdfjs`]), the command meanings
//!   ([`ops`]), and the wasm wiring below (boot, file verbs, the annotation-conversion
//!   round-trip, click-to-select, thumbnails, the search box).

mod ops;
mod pdfjs;
mod probe;

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wo_editor_shell::app_frame::{bar_commands, boot_document, CommandBar};
use wo_editor_shell::canvas::{paint, CanvasPageView, PagePixels};
use wo_editor_shell::command_bus::Command;
use wo_editor_shell::docclient;

use crate::ops::AppCtx;

/// The visio/presentation apps' `PROBE_CTX` pattern: the gate hooks need the app's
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

/// `window.woSetup(request)` — the gate's SETUP hook: reopens the fixture / moves the
/// current page / places annotations through the app's own paths (undo history + overlay
/// included), never the effect itself.
pub fn wo_setup(request: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::setup(&request, ctx),
        None => "setup — the app context is not up yet".to_string(),
    }
}

/// The one-page blank PDF as bytes — the boot's blank callback (never a docx).
fn blank_bytes() -> Vec<u8> {
    ops::blank_pdf()
}

/// `GET url` → bytes. Plain web-sys so the app stays ONE wasm module (the word app's
/// fetch_doc, verbatim in spirit).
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

/// The ANNOTATED pdf bytes: the React app's `annotation-conversion.ts` round-trip —
/// `pdf → wo-pdf-document` on the docserver, the editor's annotations merged into the JSON
/// (host-tested in ops), then `wo-pdf-document → pdf`. `Err` honestly when the docserver
/// is unreachable (this editor keeps page content immutable, so it never fakes an export
/// that would drop it).
async fn produce_annotated(base: &str, ctx: &AppCtx) -> Result<Vec<u8>, String> {
    let raw = ctx.raw.get_untracked();
    let doc = ctx.doc.get_untracked();
    let json_bytes = wo_editor_shell::conversion::convert(base, "pdf", "wo-pdf-document", &raw)
        .await
        .map_err(|e| format!("pdf → wo-pdf-document: {e}"))?;
    let mut value: serde_json::Value = serde_json::from_slice(&json_bytes)
        .map_err(|e| format!("the wo-pdf-document JSON does not parse ({e})"))?;
    let _merged = ops::merge_annotations_json(&mut value, &doc)?;
    let updated = serde_json::to_vec(&value)
        .map_err(|e| format!("the merged JSON does not serialize ({e})"))?;
    wo_editor_shell::conversion::convert(base, "wo-pdf-document", "pdf", &updated)
        .await
        .map_err(|e| format!("wo-pdf-document → pdf: {e}"))
}

/// The whole frame: command bar (File/Annotate/View/Edit), the search box, status line, the
/// shell's page canvas driven by pdf.js (through the async cache seam), thumbnails,
/// click-to-select / click-to-annotate.
fn app_view(ctx: Arc<AppCtx>) -> impl IntoView {
    let status = ctx.status;
    let bus =
        ops::build_bus().expect("the bus builds — module ownership is disjoint by construction");
    let pixels: PagePixels = AppCtx::pixels(&ctx);

    let ctx_click = ctx.clone();
    let on_click = Callback::new(move |(page, x, y): (usize, f32, f32)| {
        ctx_click.current_page.set(page);
        let (ptx, pty) = match ctx_click.canvas_to_pdf(page, x, y) {
            Some(pt) => pt,
            None => return,
        };
        // A tool active → the click PLACES an annotation (the React editor's behavior);
        // no tool → the click SELECTS the annotation under the point, or clears.
        if let Some(tool) = ctx_click.tool.get_untracked() {
            match ops::place_annotation(&ctx_click, page, ptx, pty, tool) {
                Ok(detail) => status.set(format!("add{} ok — {detail}", tool.name())),
                Err(reason) => status.set(format!("add{} — {reason}", tool.name())),
            }
            return;
        }
        match ctx_click.hit_test(page, x, y) {
            Some((idx, name)) => {
                ctx_click.selected.set(Some((page, idx)));
                let contents = ctx_click.doc.with_untracked(|d| {
                    d.pages
                        .get(page)
                        .and_then(|p| p.annotations.get(idx))
                        .and_then(|a| a.contents.clone())
                });
                match contents {
                    Some(c) if !c.is_empty() => status.set(format!(
                        "selected {name} — \"{c}\" (Edit > Undo reverts any change)"
                    )),
                    _ => status.set(format!("selected {name}")),
                }
                ctx_click.sync_overlay();
            }
            None => {
                ctx_click.selected.set(None);
                ctx_click.sync_overlay();
                status.set(format!(
                    "selection cleared — no annotation on page {} at that point",
                    page + 1
                ));
            }
        }
    });

    // Boot invariant, asserted in tests: the bar and the bus agree exactly.
    debug_assert!(bus.audit(&bar_commands(&ops::bar_tabs())).is_clean());
    // The spec's edit-mode switch (ops::AppCtx::edit_mode) gates the Insert/Redact/Forms
    // tabs: two CommandBars over the SAME bus — the base bar and the full bar — shown
    // alternately (the shell's CommandBar takes its tab set once, by design).
    let edit_mode = ctx.edit_mode;
    let bus_file = bus;
    let ctx_file = ctx.clone();
    let on_command = Callback::new(move |raw: String| {
        let (name, mut cmd) = parse_dispatch(&raw);
        // The editing lane: `find`/`replace` carry the search boxes' terms so the spec's
        // Editing group drives the same lane the boxes drive.
        match name.as_str() {
            "find" => {
                let term = ctx_file.find_term.get_untracked();
                cmd = cmd.arg("term", term);
            }
            "replace" => {
                let value = ctx_file.replace_term.get_untracked();
                cmd = cmd.arg("value", value);
            }
            _ => {}
        }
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
                    let note = match produce_annotated(&base, &ctx).await {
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
                                    "saveDocument ok — {} annotated bytes → docserver document {}",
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
            "exportPdf" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match produce_annotated(&base, &ctx).await {
                        Err(e) => format!("exportPdf — {e}"),
                        Ok(bytes) => match download_blob(&bytes, "annotated.pdf", "application/pdf")
                        {
                            Ok(()) => format!(
                                "exportPdf ok — {} annotated bytes downloaded as annotated.pdf",
                                bytes.len()
                            ),
                            Err(e) => format!("exportPdf — the download failed: {e}"),
                        },
                    };
                    ctx.status.set(note);
                });
            }
            "exportPng" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let raw = ctx.raw.get_untracked();
                    let note =
                        match wo_editor_shell::app_frame::export_document(&base, "pdf", "png", &raw)
                            .await
                        {
                            Err(e) => format!("exportPng — {e}"),
                            Ok(out) => {
                                match download_blob(&out, "page.png", "image/png") {
                                    Ok(()) => format!(
                                        "exportPng ok — docserver converted {} → {} bytes (downloaded as page.png)",
                                        raw.len(),
                                        out.len()
                                    ),
                                    Err(e) => format!(
                                        "exportPng — converted to {} bytes but the download failed: {e}",
                                        out.len()
                                    ),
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

    let ctx_each = ctx.clone();
    let ctx_children = ctx.clone();
    let pixels_children = pixels.clone();
    let statusbar_on = ctx.statusbar;
    let toolbar_on = ctx.toolbar;
    // The interface theme: data-theme on <html> (the app owns its stylesheet, the shell
    // stays style-agnostic).
    let ctx_theme = ctx.clone();
    Effect::new(move |_| {
        let dark = ctx_theme.dark.get();
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(html) = doc.document_element() {
                let _ = if dark {
                    html.set_attribute("data-theme", "dark")
                } else {
                    html.remove_attribute("data-theme")
                };
            }
        }
    });
    // The zoom fits compute against the real viewport (ops default 1024×768 on the host).
    if let Some(w) = web_sys::window() {
        let vw = w.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1024.0) as u32;
        let vh = w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(768.0) as u32;
        ctx.viewport.set((vw, vh));
    }
    view! {
        <div class="app" class:no-toolbar=move || !toolbar_on.get() class:no-statusbar=move || !statusbar_on.get()>
            {move || {
                let tabs = ops::bar_tabs_visible(edit_mode.get_untracked());
                view! { <CommandBar tabs=tabs on_command=on_command.clone() /> }
            }}
            <SearchBox ctx=ctx.clone() />
            <div class="workspace">
                // The document subtree is keyed by the view epoch (ops::AppCtx::view_epoch):
                // zooms and overlay changes bump it, the whole subtree remounts, and the
                // shell's index-keyed page/marker For staleness never shows (the shell
                // stays untouched). Canvases repaint from the pixel cache instantly.
                <For
                    each=move || vec![ctx_each.view_epoch.get()]
                    key=|e| *e
                    children=move |_| {
                        let ctx = ctx_children.clone();
                        let pixels = pixels_children.clone();
                        let ctx_show = ctx.clone();
                        let ctx_thumbs = ctx.clone();
                        let pixels_thumbs = pixels.clone();
                        view! {
                            <Show when=move || ctx_show.thumbs.get() fallback=|| ()>
                                <Thumbnails ctx=ctx_thumbs.clone() pixels=pixels_thumbs.clone() />
                            </Show>
                            <CanvasPageView
                                pages=ctx.pages
                                pixels=pixels.clone()
                                on_click=on_click.clone()
                                status=status
                            />
                        }
                    }
                />
            </div>
            <wo_editor_shell::app_frame::StatusBar status=status />
        </div>
    }
}

/// The search box: a plain Leptos `<input>` pair (find + replace) — the React app's
/// find/replace, simplified to the honest minimum (no Monaco host in this port).
#[component]
fn SearchBox(ctx: Arc<AppCtx>) -> impl IntoView {
    let status = ctx.status;
    // The terms live on the ctx (not local signals): the spec's Editing group (find /
    // replace bar commands) drives the SAME lane these boxes drive.
    let find = ctx.find_term;
    let repl = ctx.replace_term;
    let ctx_find = ctx.clone();
    let on_find = Callback::new(move |_: leptos::ev::MouseEvent| {
        let q = find.get_untracked();
        match ops::search(&ctx_find, &q) {
            Ok(detail) => status.set(format!("search ok — {detail}")),
            Err(reason) => status.set(format!("search — {reason}")),
        }
    });
    let ctx_repl = ctx.clone();
    let on_replace = Callback::new(move |_: leptos::ev::MouseEvent| {
        match ops::replace_selected(&ctx_repl, &repl.get_untracked()) {
            Ok(detail) => status.set(format!("replace ok — {detail}")),
            Err(reason) => status.set(format!("replace — {reason}")),
        }
    });
    let on_enter = {
        let ctx = ctx.clone();
        Callback::new(move |e: web_sys::KeyboardEvent| {
            if e.key() == "Enter" {
                match ops::search(&ctx, &find.get_untracked()) {
                    Ok(detail) => status.set(format!("search ok — {detail}")),
                    Err(reason) => status.set(format!("search — {reason}")),
                }
            }
        })
    };
    view! {
        <div class="searchbar">
            <input
                id="search-input"
                class="search-input"
                placeholder="Search the document text…"
                prop:value=move || find.get()
                on:input=move |e| find.set(event_target_value(&e))
                on:keydown=move |e| on_enter.run(e)
            />
            <button id="search-find" class="bar-button" on:click=move |e| on_find.run(e)>
                Find
            </button>
            <input
                id="replace-input"
                class="search-input"
                placeholder="Replacement for the selected annotation's note…"
                prop:value=move || repl.get()
                on:input=move |e| repl.set(event_target_value(&e))
            />
            <button id="search-replace" class="bar-button" on:click=move |e| on_replace.run(e)>
                Replace selected
            </button>
        </div>
    }
}

/// The left thumbnail rail (the React LeftMenu/ThumbnailPanel): one small canvas per page
/// through the SAME pixel seam as the main view (pdf.js renders once per size and the cache
/// serves both), click makes that page current.
#[component]
fn Thumbnails(ctx: Arc<AppCtx>, pixels: PagePixels) -> impl IntoView {
    let n = ctx.pages.sizes.get_untracked().len();
    let sizes = ctx.pages.sizes.get_untracked();
    view! {
        <div class="thumbs" role="navigation" aria-label="Page thumbnails">
            <For
                each=move || { (0..n).collect::<Vec<_>>() }
                key=|i| *i
                children=move |i| {
                    let ctx = ctx.clone();
                    let pixels = pixels.clone();
                    view! {
                        <Thumb
                            ctx=ctx
                            pixels=pixels
                            page=i
                            n=n
                            sizes=sizes.clone()
                        />
                    }
                }
            />
        </div>
    }
}

/// One thumbnail: a small canvas painted through the shared pixel seam, a page number, and
/// the click that makes its page current.
#[component]
fn Thumb(
    ctx: Arc<AppCtx>,
    pixels: PagePixels,
    page: usize,
    n: usize,
    sizes: Vec<(u32, u32)>,
) -> impl IntoView {
    let (w, h) = sizes.get(page).copied().unwrap_or((120, 155));
    let tw = 120u32;
    let th = ((f64::from(h) / f64::from(w) * f64::from(tw)).round() as u32).max(1);
    let canvas: NodeRef<leptos::html::Canvas> = NodeRef::new();
    let ctx_effect = ctx.clone();
    Effect::new(move |_| {
        ctx_effect.pages.rev.track();
        if let Some(c) = canvas.get() {
            if let Err(e) = paint(&c, &pixels, page as u32, tw, th) {
                ctx_effect.status.set(format!("thumbnail paint failed — {e}"));
            }
            if let Some(e) = ctx_effect.render_failure(page as u32, tw) {
                ctx_effect.status.set(format!("thumbnail render failed — {e}"));
            }
        }
    });
    let ctx_current = ctx.clone();
    let ctx_open = ctx.clone();
    view! {
        <div
            class="thumb"
            class:current=move || ctx_current.current_page.get() == page
            on:click=move |_| {
                ctx_open.current_page.set(page);
                ctx_open.status.set(format!("page {} of {n} is current", page + 1));
            }
        >
            <canvas node_ref=canvas width=tw height=th></canvas>
            <div class="pageno">{format!("{}", page + 1)}</div>
        </div>
    }
}

/// File > New: a fresh DOCserver document when the backend is there AND its default is a
/// PDF; otherwise a blank local pdf — and the status line says exactly which happened.
async fn async_new_document(base: &str, ctx: &AppCtx) -> String {
    match docclient::new_document(base).await {
        Ok(id) => match docclient::load_contents(base, &id).await {
            Ok(bytes) if wo_pdf::is_pdf_file(&bytes) => {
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
                    "newDocument — the docserver's default new document is not a PDF; opened a blank local pdf{detail} (unsaved — no docserver document holds it)"
                )
            }
            Err(e) => {
                let detail = ctx
                    .open_bytes(&blank_bytes())
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                format!(
                    "newDocument — docserver load failed ({e}); opened a blank local pdf{detail}"
                )
            }
        },
        Err(e) => {
            let detail = ctx
                .open_bytes(&blank_bytes())
                .map(|d| format!(" ({d})"))
                .unwrap_or_default();
            format!(
                "newDocument — docserver unreachable ({e}); opened a blank local pdf{detail}"
            )
        }
    }
}

/// The pdf.js session after boot: open the bytes, then pull each page's text items (the
/// text layer + search hits ride on them). Every failure is honest on the status line and
/// NEVER takes the "ready" sentence away — the editor keeps working without rasters
/// (annotations, search and the conversion round-trips are pdf.js-independent).
async fn start_pdfjs(ctx: Arc<AppCtx>, bytes: Vec<u8>) {
    match pdfjs::open(&bytes).await {
        Err(e) => {
            ctx.status.set(format!(
                "{} — pdf.js unavailable ({e}): the canvas stays white; annotations, search and save/export still work",
                ctx.ready_detail.get_untracked()
            ));
        }
        Ok(n) => {
            // Renders may kick now: the paint effects' white canvases repaint on the rev
            // bump and each page's pixels closure runs with the document actually open.
            ctx.render_ready.set(true);
            ctx.status.set(format!(
                "{} — pdf.js rendering {n} page(s)",
                ctx.ready_detail.get_untracked()
            ));
            ctx.pages.rev.set(ctx.pages.rev.get_untracked() + 1);
            let count = ctx.pages.sizes.get_untracked().len().min(n as usize);
            for i in 0..count {
                let pth = ctx.doc.with_untracked(|d| {
                    d.pages
                        .get(i)
                        .map(ops::page_pt)
                        .map(|(_, h)| h)
                        .unwrap_or(792.0)
                });
                match pdfjs::text_items((i + 1) as u32, pth).await {
                    Ok(items) => ctx.install_text_items(i, items),
                    Err(e) => ctx.status.set(format!(
                        "{} — the text layer of page {} failed ({e})",
                        ctx.ready_detail.get_untracked(),
                        i + 1
                    )),
                }
            }
        }
    }
}

/// Boot: `?doc=<url>` pdf bytes, else `?doc_id=<id>` through the docclient, else the blank
/// pdf — the shell's fixed order ([`boot_document`]). The app mounts AFTER the boot so the
/// first paint already has the document (the visio port's fetch-then-mount shape).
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
        let status = RwSignal::new("booting — opening the pdf…".to_string());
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
                    wo_editor_shell::app_frame::BootSource::Blank => "blank pdf",
                };
                match ctx.open_bytes(&booted.bytes) {
                    Ok(detail) => {
                        ctx.ready_detail
                            .set(format!("ready — {source}: {detail}"));
                        ctx.status.set(ctx.ready_detail.get_untracked());
                    }
                    Err(e) => {
                        // A boot payload the engine cannot read is honest, not fatal: blank
                        // pdf + the reason, on the status line.
                        ctx.session.clear();
                        let blank = blank_bytes();
                        let detail = ctx
                            .open_bytes(&blank)
                            .map(|d| format!(" ({d})"))
                            .unwrap_or_default();
                        ctx.ready_detail
                            .set(format!("boot failed — {e}; opened a blank pdf{detail}"));
                        ctx.status.set(ctx.ready_detail.get_untracked());
                    }
                }
                let ctx_pdf = ctx.clone();
                let bytes = ctx.raw.get_untracked();
                wasm_bindgen_futures::spawn_local(async move {
                    start_pdfjs(ctx_pdf, bytes).await;
                });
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
        let (name, cmd) = parse_dispatch("toggleHighlight");
        assert_eq!(name, "toggleHighlight");
        assert_eq!(cmd.get("value"), None);
    }

    #[test]
    fn blank_pdf_serializes_and_parses_through_the_engine() {
        let bytes = blank_bytes();
        assert!(wo_pdf::is_pdf_file(&bytes), "blank is a real PDF");
        let doc = wo_pdf::PdfParser::new().parse(&bytes).expect("parses");
        assert_eq!(doc.pages.len(), 1);
        assert!(doc.pages[0].annotations.is_empty());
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
        for &name in ops::FILE_OWNED {
            let res = bus
                .exec(&Command::new(name), &ctx)
                .unwrap_or_else(|| panic!("{name} must be owned"));
            assert!(res.is_err(), "{name} must not fake success on the host");
        }
    }

    #[test]
    fn the_app_context_boots_on_the_blank_pdf() {
        let ctx = AppCtx::new(RwSignal::new(String::new()));
        assert_eq!(ctx.pages.sizes.get_untracked(), vec![(816, 1056)]);
        assert_eq!(ctx.annot_count(), 0);
    }

    #[test]
    fn pdfjs_answers_honestly_without_a_browser() {
        // The bridge compiles on the host and refuses to fake a render there — the same
        // honest-error discipline as the engine ops. The guard fires before any await, so
        // the future completes on the first poll (the shell's test_util idiom, with std's
        // noop waker).
        use std::future::Future;
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        let mut f = Box::pin(pdfjs::open(b"%PDF-1.4\n"));
        let e = match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(Err(e)) => e,
            other => panic!("the host guard must answer immediately, got {other:?}"),
        };
        assert!(e.contains("needs a browser"), "{e}");
    }
}

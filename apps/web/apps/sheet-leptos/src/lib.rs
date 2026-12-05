//! wo-sheet-leptos — the World-Office SPREADSHEET editor in Rust → wasm: a thin app on the
//! generic `wo-editor-shell` (docclient, canvas pages, command bus, app frame) over the
//! repo's `wo-sheet` cell engine, with `wo-ooxml` as the xlsx packaging. The visio-leptos
//! pattern, applied to the grid.
//!
//! Division of labor (the user's modular-architecture constraint, kept):
//! * shell (`wo-editor-shell`) — command bar, status line, `?doc=`/`?doc_id=` boot, the
//!   `/api/documents` client, the conversion client, the page canvas. Untouched by this app.
//! * engines (`wo-sheet`, `wo-ooxml`) — the cell model + SheetOps; the xlsx zip parts.
//!   Untouched by this app.
//! * THIS app — the format brain: the local xlsx↔engine adapter ([`xlsx`]), the LOCAL grid
//!   rasterizer ([`raster`]), the command meanings ([`ops`]), the sheet tab strip, and the
//!   wasm wiring below (boot, file verbs, click-to-select).

mod ops;
mod raster;
mod xlsx;

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wo_editor_shell::app_frame::{bar_commands, boot_document, CommandBar};
use wo_editor_shell::canvas::{paint, CanvasPageView, PagePixels};
use wo_editor_shell::command_bus::Command;
use wo_editor_shell::docclient;

use crate::ops::AppCtx;

/// The one-sheet blank workbook as bytes — the boot's blank callback (never a docx).
fn blank_bytes() -> Vec<u8> {
    xlsx::serialize_workbook(&ops::blank_workbook()).unwrap_or_default()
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
    .map_err(|e| format!("{url}: body read failed ({e:?})"))?;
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

/// `zoom value=150`, `renameSheet value=Budget` → `(name, Command)`: the bar's dispatch
/// string shape (the select controls append `key=value` tokens; buttons send the bare name).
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

/// File > New: a fresh DOCserver document when the backend is there AND its default is an
/// XLSX; otherwise a blank local workbook — and the status line says exactly which happened.
async fn async_new_document(base: &str, ctx: &AppCtx) -> String {
    match docclient::new_document(base).await {
        Ok(id) => match docclient::load_contents(base, &id).await {
            Ok(bytes) if wo_ooxml::detector::is_ooxml(&bytes) => {
                match xlsx::parse_workbook(&bytes) {
                    Ok(_) => {
                        ctx.session.set(&id);
                        match ctx.open_bytes(&bytes) {
                            Ok(detail) => {
                                format!("newDocument ok — docserver document {id}: {detail}")
                            }
                            Err(e) => {
                                format!("newDocument — docserver document {id} would not open: {e}")
                            }
                        }
                    }
                    Err(_) => {
                        ctx.session.clear();
                        let detail = blank_detail(ctx);
                        format!(
                            "newDocument — the docserver's new document is not a spreadsheet; opened a blank local workbook{detail} (unsaved — no docserver document holds it)"
                        )
                    }
                }
            }
            Ok(_) => {
                ctx.session.clear();
                let detail = blank_detail(ctx);
                format!(
                    "newDocument — the docserver's default new document is not an XLSX; opened a blank local workbook{detail} (unsaved — no docserver document holds it)"
                )
            }
            Err(e) => {
                let detail = blank_detail(ctx);
                format!(
                    "newDocument — docserver load failed ({e}); opened a blank local workbook{detail}"
                )
            }
        },
        Err(e) => {
            let detail = blank_detail(ctx);
            format!(
                "newDocument — docserver unreachable ({e}); opened a blank local workbook{detail}"
            )
        }
    }
}

fn blank_detail(ctx: &AppCtx) -> String {
    ctx.open_bytes(&blank_bytes())
        .map(|d| format!(" ({d})"))
        .unwrap_or_default()
}

/// The whole frame: command bar (the React toolbar + router's command set), status line, the
/// shell's page canvas driven by the LOCAL grid rasterizer (one "page" per sheet), and the
/// sheet tab strip (the React SheetTabBar / LeftMenu) under the grid.
fn app_view(ctx: Arc<AppCtx>) -> impl IntoView {
    let status = ctx.status;
    let bus =
        ops::build_bus().expect("the bus builds — module ownership is disjoint by construction");
    let pixels: PagePixels = AppCtx::pixels(&ctx);

    let ctx_click = ctx.clone();
    let on_click = Callback::new(move |(page, x, y): (usize, f32, f32)| {
        let hit = ctx_click.doc.with_untracked(|d| {
            d.sheets.get(page).map(|sheet| {
                raster::cell_at(
                    sheet,
                    ctx_click.pages.sizes.get_untracked()[page].0,
                    0,
                    x,
                    y,
                )
            })
        });
        if let Some((r, c)) = hit {
            let shift_extend = false; // a plain click anchors a fresh selection
            let label = crate::xlsx::rc_to_a1(r, c);
            let value = ctx_click.doc.with_untracked(|d| {
                d.sheets
                    .get(page)
                    .and_then(|s| s.get_cell(r, c))
                    .map(|cell| match &cell.value {
                        wo_formula::ast::CellValue::Empty => cell.raw.clone(),
                        v => v.to_string(),
                    })
                    .unwrap_or_default()
            });
            ctx_click.active.set((r, c));
            if shift_extend {
                ctx_click.range.update_untracked(|rng| {
                    let (ar, ac) = ctx_click.active.get_untracked();
                    let (r1, c1, r2, c2) = rng.unwrap_or((ar, ac, ar, ac));
                    *rng = Some((r1.min(r), c1.min(c), r2.max(r), c2.max(c)));
                });
            } else {
                ctx_click.range.set(None);
            }
            status.set(if value.is_empty() {
                format!("selected {label} (empty cell)")
            } else {
                format!("selected {label} = {value}")
            });
        } else {
            status.set(format!("sheet {} has no cell at that point", page + 1));
        }
    });

    // Boot invariant, asserted in tests: the bar and the bus agree exactly.
    debug_assert!(bus.audit(&bar_commands(&ops::bar_tabs())).is_clean());
    let bus_file = bus;
    let ctx_file = ctx.clone();
    let on_command = Callback::new(move |raw: String| {
        let (name, cmd) = parse_dispatch(&raw);
        let base = docclient::base_url();
        // The file verbs are docserver round-trips (docclient + conversion client) or a
        // local ODS export — dispatched here, before the bus; the bus still OWNS the names
        // (audit-clean), this is the same shape the visio port ships.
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
                                    "saveDocument ok — {} bytes of xlsx → docserver document {}",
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
            "exportOds" => {
                // LOCAL export: wo-sheet's ODS writer (no docserver needed).
                let note = match ctx_file.doc.with_untracked(|d| wo_sheet::export_ods(d)) {
                    Err(e) => format!("exportOds — ods serialize: {e}"),
                    Ok(bytes) => match download_blob(&bytes, "sheet.ods", "application/vnd.oasis.opendocument.spreadsheet") {
                        Ok(()) => format!(
                            "exportOds ok — {} bytes written locally by wo-sheet (downloaded as sheet.ods)",
                            bytes.len()
                        ),
                        Err(e) => format!(
                            "exportOds — converted to {} bytes but the download failed: {e}",
                            bytes.len()
                        ),
                    },
                };
                status.set(note);
            }
            "exportPdf" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match ctx.serialize() {
                        Err(e) => format!("exportPdf — {e}"),
                        Ok(bytes) => {
                            match wo_editor_shell::app_frame::export_document(
                                &base, "xlsx", "pdf", &bytes,
                            )
                            .await
                            {
                                Ok(out) => {
                                    match download_blob(&out, "sheet.pdf", "application/pdf") {
                                        Ok(()) => format!(
                                            "exportPdf ok — docserver converted {} → {} bytes (downloaded as sheet.pdf)",
                                            bytes.len(),
                                            out.len()
                                        ),
                                        Err(e) => format!(
                                            "exportPdf — converted to {} bytes but the download failed: {e}",
                                            out.len()
                                        ),
                                    }
                                }
                                Err(e) => format!("exportPdf — {e}"),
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
    let ctx_tabs = ctx.clone();

    view! {
        <div class="app">
            <CommandBar tabs=tabs on_command=on_command />
            <div class="workspace">
                <CanvasPageView
                    pages=ctx.pages
                    pixels=pixels.clone()
                    on_click=on_click
                    status=status
                />
            </div>
            <SheetTabs ctx=ctx_tabs />
            <wo_editor_shell::app_frame::StatusBar status=status />
        </div>
    }
}

/// The sheet tab strip (the React SheetTabBar): one tab per sheet, click to switch. Switching
/// is `select_sheet` — view state, but the active index lives in the document.
#[component]
fn SheetTabs(ctx: Arc<AppCtx>) -> impl IntoView {
    let (count, names) = ctx.doc.with_untracked(|d| {
        (
            d.sheets.len(),
            d.sheets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
        )
    });
    let strip_ctx = ctx.clone();
    let strip_status = ctx.status.clone();
    let add_ctx = ctx.clone();
    let add_status = ctx.status.clone();
    view! {
        <div class="sheettabs">
            <span class="sheettabs-label">Sheets ({count}):</span>
            <For
                each=move || names.clone()
                key=|n| n.clone()
                children=move |name: String| {
                    let ctx = strip_ctx.clone();
                    let status = strip_status.clone();
                    let _ = &status;
                    let is_active = ctx.doc.with_untracked(|d| {
                        d.sheets
                            .get(d.active_sheet)
                            .map(|s| s.name == name)
                            .unwrap_or(false)
                    });
                    let idx = ctx.doc.with_untracked(|d| {
                        d.sheets.iter().position(|s| s.name == name).unwrap_or(0)
                    });
                    view! {
                        <button
                            class="sheettab"
                            class:sel=is_active
                            on:click=move |_| match ctx.select_sheet(idx) {
                                Ok(detail) => status.set(format!("selectSheet ok — {detail}")),
                                Err(reason) => status.set(format!("selectSheet — {reason}")),
                            }
                        >
                            {name.clone()}
                        </button>
                    }
                }
            />
            <button
                class="sheettab add"
                title="Insert sheet"
                on:click=move |_| {
                    let ctx = add_ctx.clone();
                    let status = add_status.clone();
                    match ops::build_bus()
                        .expect("bus builds")
                        .exec(&Command::new("insertSheet"), ctx.as_ref())
                    {
                        Some(Ok(detail)) => status.set(format!("insertSheet ok — {detail}")),
                        Some(Err(reason)) => status.set(format!("insertSheet — {reason}")),
                        None => status.set("insertSheet — not owned by any module (bug)".into()),
                    }
                }
            >
                +
            </button>
        </div>
    }
}

/// Boot: `?doc=<url>` xlsx bytes, else `?doc_id=<id>` through the docclient, else the blank
/// workbook — the shell's fixed order ([`boot_document`]). The app mounts AFTER the boot so
/// the first paint already has the document (the word app's fetch-then-mount shape).
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let search = web_sys::window().and_then(|w| w.location().search().ok());
    let doc_url = search.as_deref().and_then(|q| param(q, "doc"));
    let doc_id = if doc_url.is_some() {
        None // `?doc` wins when both are present (the shell's boot order)
    } else {
        search.as_deref().and_then(|q| param(q, "doc_id"))
    };

    wasm_bindgen_futures::spawn_local(async move {
        let status = RwSignal::new("booting — opening the workbook…".to_string());
        let ctx = Arc::new(AppCtx::new(status));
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
                    wo_editor_shell::app_frame::BootSource::Blank => "blank workbook",
                };
                match ctx.open_bytes(&booted.bytes) {
                    Ok(detail) => ctx.status.set(format!("ready — {source}: {detail}")),
                    Err(e) => {
                        // A boot payload the engine cannot read is honest, not fatal: blank
                        // workbook + the reason, on the status line.
                        let detail = blank_detail(&ctx);
                        ctx.status.set(format!(
                            "boot — {source} would not open ({e}); opened a blank workbook{detail}"
                        ));
                    }
                }
            }
            Err(e) => ctx.status.set(format!("boot failed — {e}")),
        }
        mount_to_body(move || app_view(ctx.clone()));
    });
}

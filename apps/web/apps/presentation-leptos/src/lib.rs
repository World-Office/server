//! wo-presentation-leptos — the World-Office PRESENTATION editor in Rust → wasm: a thin app
//! on the generic `wo-editor-shell` (docclient, canvas pages, command bus, app frame) over
//! the repo's pptx engine (`wo-ooxml`). The second port, following the visio reference.
//!
//! Division of labor (the user's modular-architecture constraint, kept):
//! * shell (`wo-editor-shell`) — command bar, status line, `?doc=`/`?doc_id=` boot, the
//!   `/api/documents` client, the conversion client, the page canvas. Untouched by this app.
//! * engine (`wo-ooxml`) — PPTX parse + serialize (the model the docserver's own pptx
//!   converter runs on). Untouched by this app.
//! * THIS app — the format brain: the slide-local raster adapter ([`raster`]), the command
//!   meanings ([`ops`]), and the wasm wiring below (boot, file verbs, click-to-select,
//!   the slide list, the slide-text editor).

mod icons;
mod ops;
mod probe;
mod raster;

use std::sync::Arc;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::Closure;
use wo_editor_shell::app_frame::{bar_commands, boot_document, CommandBar};
use wo_editor_shell::canvas::{paint, CanvasPageView, PagePixels};
use wo_editor_shell::command_bus::Command;
use wo_editor_shell::docclient;
use wo_ooxml::OoxmlSerializer;
use wo_ooxml::PptxPresentation;

use crate::ops::AppCtx;

/// The mounted app the gate hooks read — start() stores it once, before the boot.
/// The sheet/word apps' `PROBE_CTX` pattern: this app owns its AppCtx.
static PROBE_CTX: std::sync::OnceLock<std::sync::Arc<ops::AppCtx>> = std::sync::OnceLock::new();

/// Gate hook: a READ-ONLY view over the slide deck's real state (slide size, slides,
/// shapes with position/size/text/fill, selection, layout, render state) — the sheet
/// app's `woProbe` shape. camelCase on purpose: JS-facing (gates call
/// `window.woProbe('deck')`). Every arm returns JSON; a probe can never mutate.
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woProbe(what: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::probe(&what, ctx),
        None => "{\"error\":\"the app is not booted yet\"}".to_string(),
    }
}

/// The gate's SETUP hook (the sheet app's `woSetup` pattern): opens decks, navigates,
/// selects and inserts shapes through the app's OWN paths (bus mutations + the commands'
/// view setters — undo history and repaint included), so an effect probe can set up the
/// state a control needs before it clicks the control.
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woSetup(request: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::setup(&request, ctx),
        None => "setup — the app is not booted yet".to_string(),
    }
}

/// The one-slide blank presentation as bytes — the boot's blank callback (never a docx).
fn blank_bytes() -> Vec<u8> {
    OoxmlSerializer::new()
        .serialize_pptx(&ops::blank_presentation())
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

/// The whole frame: command bar (the React toolbar's 33 commands + the matrix-reachable
/// ODP export), status line, the shell's
/// page canvas driven by the LOCAL raster adapter, the slide list (LeftMenu parity), the
/// slide-text editor panel (SlideTextEditor parity), click-to-select.
fn app_view(ctx: Arc<AppCtx>) -> impl IntoView {
    let status = ctx.status;
    let bus =
        ops::build_bus().expect("the bus builds — module ownership is disjoint by construction");
    let pixels: PagePixels = AppCtx::pixels(&ctx);

    let ctx_click = ctx.clone();
    // The find/replace plane's term/with pair: the bar's Find/Replace buttons are
    // one-click dispatches with no argument slot, so the pair rides THIS app-owned
    // find bar (the shell's bar renders buttons/selects only — richer surfaces are
    // app DOM, the word app's rule). The buttons read these signals at dispatch time;
    // a dispatch that already carries its args (a setup verb, a value= dispatch)
    // passes through untouched — the bus still owns `find`/`replace` exactly as before.
    let find_term = RwSignal::new(String::new());
    let find_with = RwSignal::new(String::new());
    let on_click = Callback::new(move |(page, x, y): (usize, f32, f32)| {
        // Slides ARE pages: clicking a slide navigates to it (the React current-slide model).
        ctx_click.current.set(page);
        // The format painter's SECOND click: while armed, a canvas click is the paint, not
        // a selection — another shape takes the captured style (and the selection), an
        // empty spot disarms without touching the doc, the source itself keeps the mode.
        if let Some(capture) = ops::painter_armed(&ctx_click) {
            match ctx_click.hit_test(page, x, y) {
                Some((_, id)) if id == capture.source => {
                    ctx_click.status.set(format!(
                        "format painter still armed — shape {} is the source; click another shape to paint",
                        capture.source
                    ));
                }
                Some((_, id)) => match ops::painter_paint(&ctx_click, page, &id) {
                    Ok(detail) => ctx_click.status.set(detail),
                    Err(reason) => ctx_click.status.set(format!(
                        "format painter — {reason} (the painter stays armed)"
                    )),
                },
                None => ops::painter_disarm(&ctx_click, "empty canvas — the deck is untouched"),
            }
            return;
        }
        match ctx_click.hit_test(page, x, y) {
            Some((idx, id)) => {
                let label = ctx_click.doc.with_untracked(|d| {
                    d.slides.get(page).and_then(|s| s.shapes.get(idx)).map(|s| {
                        let b = s.bounds();
                        format!(
                            "{} on slide {} at ({:.2}, {:.2}) in, {:.2}×{:.2} in",
                            ops::shape_id(s),
                            page + 1,
                            b.x as f64 / raster::EMU_IN,
                            b.y as f64 / raster::EMU_IN,
                            b.cx as f64 / raster::EMU_IN,
                            b.cy as f64 / raster::EMU_IN
                        )
                    })
                });
                match label {
                    Some(label) => {
                        ctx_click.selection.set(vec![id.clone()]);
                        ctx_click.sync_selection_overlay();
                        status.set(format!("selected shape {label}"));
                    }
                    None => {
                        ctx_click.selection.set(vec![]);
                        ctx_click.sync_selection_overlay();
                        status.set(format!(
                            "slide {} of {} — nothing there",
                            page + 1,
                            ctx_click.slide_count()
                        ));
                    }
                }
            }
            None => {
                ctx_click.selection.set(vec![]);
                ctx_click.sync_selection_overlay();
                status.set(format!(
                    "slide {} of {} — no shape at that point",
                    page + 1,
                    ctx_click.slide_count()
                ));
            }
        }
    });

    // Boot invariant, asserted in tests: the bar and the bus agree exactly.
    debug_assert!(bus.audit(&bar_commands(&ops::bar_tabs())).is_clean());

    // The format painter's Escape lane: one keydown listener, registered ONCE at view
    // build (the app lives for the page's life, so the closure is leaked on purpose).
    // Esc while armed disarms without touching the document.
    let ctx_esc = ctx.clone();
    let esc = Closure::wrap(Box::new(move |e: web_sys::KeyboardEvent| {
        if e.key() == "Escape" && ops::painter_armed(&ctx_esc).is_some() {
            ops::painter_disarm(&ctx_esc, "Esc");
        }
    }) as Box<dyn FnMut(_)>);
    if let Some(window) = web_sys::window() {
        window
            .add_event_listener_with_callback("keydown", esc.as_ref().unchecked_ref())
            .expect("keydown listener registers");
    }
    esc.forget();

    // The slideshow player's key lane (registered ONCE, same shape as the painter's Esc
    // lane): while the show is live, →/Space/PageDown/Enter stage forward, ←/PageUp/
    // Backspace step back, Esc exits. Every path lands its sentence on the status line.
    let ctx_player_keys = ctx.clone();
    let player_keys = Closure::wrap(Box::new(move |e: web_sys::KeyboardEvent| {
        if !ops::player_active(&ctx_player_keys) {
            return;
        }
        match e.key().as_str() {
            "ArrowRight" | " " | "PageDown" | "Enter" => ops::player_advance(&ctx_player_keys),
            "ArrowLeft" | "PageUp" | "Backspace" => ops::player_back(&ctx_player_keys),
            "Escape" => ops::player_exit(&ctx_player_keys),
            _ => return,
        }
        e.prevent_default();
    }) as Box<dyn FnMut(_)>);
    if let Some(window) = web_sys::window() {
        window
            .add_event_listener_with_callback("keydown", player_keys.as_ref().unchecked_ref())
            .expect("player keydown listener registers");
    }
    player_keys.forget();

    let bus_file = bus;
    let ctx_file = ctx.clone();
    let on_command = Callback::new(move |raw: String| {
        let (name, mut cmd) = parse_dispatch(&raw);
        // The find/replace buttons' argument slot: a bare `find`/`replace` dispatch is
        // completed from the find bar's inputs (the probe/user typed the term there).
        match name.as_str() {
            "find" if cmd.get("value").is_none() => {
                cmd = cmd.arg("value", find_term.get_untracked());
            }
            "replace" if cmd.get("value").is_none() => {
                cmd = cmd
                    .arg("value", find_term.get_untracked())
                    .arg("with", find_with.get_untracked());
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
            // Export through the docserver's conversion client: pptx → HTML (the React
            // app's export leg runs pptx ⇄ wo-presentation JSON through the same endpoint).
            "exportHtml" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match ctx.serialize() {
                        Err(e) => format!("exportHtml — {e}"),
                        Ok(bytes) => {
                            match wo_editor_shell::app_frame::export_document(
                                &base, "pptx", "html", &bytes,
                            )
                            .await
                            {
                                Ok(out) => {
                                    let fname = "presentation.html";
                                    match download_blob(&out, fname, "text/html") {
                                        Ok(()) => format!(
                                            "exportHtml ok — docserver converted {} → {} bytes (downloaded as {fname})",
                                            bytes.len(),
                                            out.len()
                                        ),
                                        Err(e) => format!(
                                            "exportHtml — converted to {} bytes but the download failed: {e}",
                                            out.len()
                                        ),
                                    }
                                }
                                Err(e) => format!("exportHtml — {e}"),
                            }
                        }
                    };
                    ctx.status.set(note);
                });
            }
            // Export ODP through the docserver: the router chains pptx → wo-presentation →
            // odp (the fleet's only ODF presentation serializer — the engine writes pptx
            // only), so the app sends its canonical pptx and the matrix decides, the word
            // app's rule. No docserver → the honest refusal, never a client-side fake.
            "exportOdp" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match ctx.serialize() {
                        Err(e) => format!("exportOdp — {e}"),
                        Ok(bytes) => {
                            match wo_editor_shell::app_frame::export_document(
                                &base, "pptx", "odp", &bytes,
                            )
                            .await
                            {
                                Ok(out) => {
                                    let fname = "presentation.odp";
                                    match download_blob(
                                        &out,
                                        fname,
                                        "application/vnd.oasis.opendocument.presentation",
                                    ) {
                                        Ok(()) => format!(
                                            "exportOdp ok — docserver converted {} → {} bytes (downloaded as {fname})",
                                            bytes.len(),
                                            out.len()
                                        ),
                                        Err(e) => format!(
                                            "exportOdp — converted to {} bytes but the download failed: {e}",
                                            out.len()
                                        ),
                                    }
                                }
                                Err(e) => format!("exportOdp — {e}"),
                            }
                        }
                    };
                    ctx.status.set(note);
                });
            }
            // Download-as-pptx: the edited deck serialized straight to a download — no
            // docserver needed (the byte format never leaves the engine).
            "exportPptx" => {
                let ctx = ctx_file.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let note = match ctx.serialize() {
                        Err(e) => format!("exportPptx — {e}"),
                        Ok(bytes) => match download_blob(
                            &bytes,
                            "presentation.pptx",
                            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                        ) {
                            Ok(()) => format!(
                                "exportPptx ok — {} bytes of pptx downloaded (engine-serialized, byte-faithful)",
                                bytes.len()
                            ),
                            Err(e) => format!("exportPptx — {e}"),
                        },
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

    // The bar renders at the spec's own ctx gate (presentation-ribbon.ts gates insert +
    // design on ctx.isEditMode). A LOCAL boot IS an editing session — edit_mode starts ON —
    // so the seven tabs are live; the flag honors the spec's predicate without deleting it.
    let tabs = ops::bar_tabs_visible(ctx.edit_mode.get_untracked());

    // Reactive visibility + the TextPanel's argument — the clones happen BEFORE the `move`
    // closures capture their own copies (the visio port's ordering lesson).
    let ctx_list_show = ctx.clone();
    let show_list = move || ctx_list_show.slide_list.get();
    let ctx_list = ctx.clone();
    let list_pixels = pixels.clone();
    let ctx_panel_arg = ctx.clone();
    let ctx_panel_show = ctx_panel_arg.clone();
    let show_panel = move || {
        // panel_text reads the selection untracked — track it here so the panel opens and
        // closes with the selection.
        ctx_panel_show.selection.track();
        ctx_panel_show.panel_text().is_some()
    };
    let ctx_sound = ctx.clone();
    let ctx_pane = ctx.clone();
    let anim_pane_sig = ctx.anim_pane;
    let sound_chooser_sig = ctx.sound_chooser;
    let player_sig = ctx.player;
    let ctx_player_show = ctx.clone();
    let player_pixels = pixels.clone();
    view! {
        <div class="app">
            <CommandBar tabs=tabs on_command=on_command />
            <div
                class="findbar"
                aria-label="Find and replace"
                style="display:flex;gap:8px;align-items:center;padding:4px 10px;border-bottom:1px solid #ddd;font-size:12px"
            >
                <label for="find-term">Find</label>
                <input
                    id="find-term"
                    placeholder="find what"
                    style="width:160px;padding:2px 6px"
                    prop:value=move || find_term.get()
                    on:input=move |e| find_term.set(event_target_value(&e))
                />
                <label for="find-with">Replace with</label>
                <input
                    id="find-with"
                    placeholder="replace with"
                    style="width:160px;padding:2px 6px"
                    prop:value=move || find_with.get()
                    on:input=move |e| find_with.set(event_target_value(&e))
                />
                <span class="find-hint">Home tab: Find selects the next hit, Replace rewrites every hit</span>
            </div>
            <div class="workspace">
                <Show when=show_list fallback=|| ()>
                    <SlideList ctx=ctx_list.clone() pixels=list_pixels.clone() />
                </Show>
                <CanvasPageView
                    pages=ctx.pages
                    pixels=pixels.clone()
                    on_click=on_click
                    status=status
                />
                <Show when=show_panel fallback=|| ()>
                    <TextPanel ctx=ctx_panel_arg.clone() />
                </Show>
                <Show when=move || anim_pane_sig.get() fallback=|| ()>
                    <AnimPane ctx=ctx_pane.clone() />
                </Show>
            </div>
            <Show when=move || sound_chooser_sig.get() fallback=|| ()>
                <SoundChooser ctx=ctx_sound.clone() />
            </Show>
            <Show when=move || player_sig.get().active fallback=|| ()>
                <Player ctx=ctx_player_show.clone() pixels=player_pixels.clone() />
            </Show>
            <wo_editor_shell::app_frame::StatusBar status=status />
        </div>
    }
}

/// File > New: a fresh DOCserver document when the backend is there AND its default is a
/// PPTX; otherwise a blank local presentation — and the status line says exactly which
/// happened.
async fn async_new_document(base: &str, ctx: &AppCtx) -> String {
    match docclient::new_document(base).await {
        Ok(id) => match docclient::load_contents(base, &id).await {
            Ok(bytes) if ops::parse_pptx(&bytes).is_ok() => {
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
                    "newDocument — the docserver's default new document is not a PPTX; opened a blank local presentation{detail} (unsaved — no docserver document holds it)"
                )
            }
            Err(e) => {
                let detail = ctx
                    .open_bytes(&blank_bytes())
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                format!(
                    "newDocument — docserver load failed ({e}); opened a blank local presentation{detail}"
                )
            }
        },
        Err(e) => {
            let detail = ctx
                .open_bytes(&blank_bytes())
                .map(|d| format!(" ({d})"))
                .unwrap_or_default();
            format!(
                "newDocument — docserver unreachable ({e}); opened a blank local presentation{detail}"
            )
        }
    }
}

/// The slide list — the React LeftMenu's SlideThumbnails parity: one thumbnail per slide,
/// painted through the SAME raster seam as the main canvas, click = go to that slide.
#[component]
fn SlideList(ctx: Arc<AppCtx>, pixels: PagePixels) -> impl IntoView {
    // (index, name) rows, keyed on the document revision: `mutate` updates `doc` untracked
    // (the visio port's repaint discipline) and bumps `pages.rev`, so the list — like the
    // canvases — follows the deck through that. Keyed by index+name, so a rename/reorder
    // rebuilds the row (fresh label) while an append just adds one.
    let rows_ctx = ctx.clone();
    let rows = Memo::new(move |_| {
        let _ = rows_ctx.pages.rev.get();
        rows_ctx.doc.with_untracked(|d| {
            d.slides
                .iter()
                .enumerate()
                .map(|(i, s)| (i, s.name.clone()))
                .collect::<Vec<_>>()
        })
    });
    view! {
        <div class="slide-list" role="listbox" aria-label="Slide list">
            <For
                each=move || rows.get()
                key=|(idx, name)| format!("{idx}|{name}")
                children=move |(idx, _name)| {
                    view! {
                        <SlideRow ctx=ctx.clone() pixels=pixels.clone() idx=idx />
                    }
                }
            />
        </div>
    }
}

/// "1: Title Slide" — a row's label, read tracked so renames show up.
fn row_label(doc: &RwSignal<PptxPresentation>, idx: usize) -> String {
    doc.with(|d| {
        format!(
            "{}: {}",
            idx + 1,
            d.slides
                .get(idx)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| format!("Slide {}", idx + 1))
        )
    })
}

/// One slide-list row: the thumbnail canvas + the "N: name" label; highlighted while the
/// slide is the current one (the React thumbnails' selection ring).
#[component]
fn SlideRow(ctx: Arc<AppCtx>, pixels: PagePixels, idx: usize) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let (tw, th) = ctx.doc.with_untracked(|d| {
        // thumbnail ~130 px wide at the slide aspect (widescreen ≈ 130×73)
        let w = 130u32;
        let h = if d.slide_size.cx > 0 {
            ((w as f64 * d.slide_size.cy as f64 / d.slide_size.cx as f64).round() as u32).max(1)
        } else {
            73
        };
        (w, h)
    });
    // Each reactive closure owns its Arc copy (move captures can't share one); the label
    // comes from a free helper so no closure borrows another closure.
    let title_ctx = ctx.clone();
    let span_ctx = ctx.clone();
    let sel_ctx = ctx.clone();
    let row_ctx = ctx.clone();
    let is_selected = move || sel_ctx.current.get() == idx;
    let onclick = move |_e: leptos::ev::MouseEvent| {
        row_ctx.current.set(idx);
        row_ctx.selection.set(vec![]);
        row_ctx.sync_selection_overlay();
        row_ctx.status.set(format!(
            "slide {} of {} — {}",
            idx + 1,
            row_ctx.slide_count(),
            row_label(&row_ctx.doc, idx)
        ));
    };
    // The thumbnail repaints on every document revision, through the same seam as the
    // main canvas (target size decides the scale).
    Effect::new(move |_| {
        ctx.pages.rev.track();
        if let Some(c) = canvas_ref.get() {
            if let Err(e) = paint(&c, &pixels, idx as u32, tw, th) {
                ctx.status.set(format!("slide list paint failed — {e}"));
            }
        }
    });
    view! {
        <button
            class=move || {
                if is_selected() { "slide-row selected".to_string() } else { "slide-row".to_string() }
            }
            on:click=onclick
            title=move || row_label(&title_ctx.doc, idx)
        >
            <canvas node_ref=canvas_ref width=tw height=th></canvas>
            <span class="slide-row-label">{move || row_label(&span_ctx.doc, idx)}</span>
        </button>
    }
}

/// The slide-text editor panel — the React SlideTextEditor's parity surface: click a text
/// shape on the canvas (it becomes the selection), the panel binds to it, Apply rewrites
/// the shape's text in the model (through `mutate`, so undo snapshots exist).
#[component]
fn TextPanel(ctx: Arc<AppCtx>) -> impl IntoView {
    let (id, text) = ctx.panel_text().unwrap_or_default();
    let draft = RwSignal::new(text);
    let title = format!("Edit text — shape #{id}");
    let close_note = format!("text editor closed — shape #{id} unchanged");
    let apply_ctx = ctx.clone();
    let apply = move |_| {
        let note = apply_ctx.set_selected_text(&draft.get_untracked());
        match note {
            Ok(detail) => apply_ctx.status.set(format!("setText ok — {detail}")),
            Err(reason) => apply_ctx.status.set(format!("setText — {reason}")),
        }
        apply_ctx.selection.set(vec![]);
        apply_ctx.sync_selection_overlay();
    };
    let discard = move |_| {
        ctx.selection.set(vec![]);
        ctx.sync_selection_overlay();
        ctx.status.set(close_note.clone());
    };
    view! {
        <div class="text-panel" aria-label="Slide text editor">
            <span class="text-panel-title">{title}</span>
            <textarea
                prop:value=move || draft.get()
                on:input=move |e| draft.set(event_target_value(&e))
            ></textarea>
            <div style="display:flex;gap:6px">
                <button on:click=apply>Apply</button>
                <button on:click=discard>Close</button>
            </div>
        </div>
    }
}

/// The transition sound chooser — the app DOM panel the bar's Sound button opens: the
/// stocked sounds (PowerPoint's own stock `.wav` names) in a real select, a file-path
/// box beside them, Apply landing the choice on the slide's transition (the bus's
/// `setTransitionSound value=…` op), Cancel closing without touching anything. The
/// TextPanel precedent: richer surfaces are app DOM; the op stays owned by the bus.
#[component]
fn SoundChooser(ctx: Arc<AppCtx>) -> impl IntoView {
    let stock = RwSignal::new(String::new());
    let path = RwSignal::new(String::new());
    let apply_ctx = ctx.clone();
    let apply = move |_| {
        // A typed path wins over the stocked pick (the box is the deliberate override);
        // with neither there is nothing to land and the chooser stays open, honest.
        let typed = path.get_untracked();
        let picked = stock.get_untracked();
        let want = if typed.trim().is_empty() { picked } else { typed };
        match ops::transition_sound_apply(&apply_ctx, &want) {
            Ok(detail) => {
                apply_ctx.status.set(format!("setTransitionSound ok — {detail}"));
                apply_ctx.sound_chooser.set(false);
            }
            Err(reason) => {
                apply_ctx.status.set(format!("setTransitionSound — {reason}"));
            }
        }
    };
    let cancel_ctx = ctx.clone();
    let cancel = move |_| {
        cancel_ctx.sound_chooser.set(false);
        cancel_ctx
            .status
            .set("the sound chooser closed — the transition sound is untouched".to_string());
    };
    view! {
        <div
            class="sound-chooser"
            aria-label="Transition sound chooser"
            style="display:flex;gap:8px;align-items:center;padding:6px 10px;border-bottom:1px solid #ddd;background:#fffbe8;font-size:12px"
        >
            <strong>Transition sound</strong>
            <label for="cmd-sound-stock">Stocked</label>
            <select
                id="cmd-sound-stock"
                style="padding:2px 4px"
                prop:value=move || stock.get()
                on:change=move |e| {
                    stock.set(event_target_value(&e));
                    path.set(String::new());
                }
            >
                <option value="">(pick a stocked sound)</option>
                {ops::TRANSITION_SOUNDS
                    .iter()
                    .map(|s| view! { <option value=*s>{*s}</option> })
                    .collect_view()}
            </select>
            <label for="sound-path">or a file path</label>
            <input
                id="sound-path"
                placeholder="media/my-whoosh.wav"
                style="width:200px;padding:2px 6px"
                prop:value=move || path.get()
                on:input=move |e| path.set(event_target_value(&e))
            />
            <button id="cmd-sound-apply" on:click=apply>Apply</button>
            <button id="cmd-sound-cancel" on:click=cancel>Cancel</button>
        </div>
    }
}

/// The animation pane — the side panel listing the CURRENT slide's animation records
/// (the engine's `Slide.animations` stays the store; the pane is a view of it, the
/// slide probe's `animations_detail` in panel form). Opened/closed by
/// `openAnimationPane` (the bar's Pane button).
#[component]
fn AnimPane(ctx: Arc<AppCtx>) -> impl IntoView {
    // Rows track the deck revision + the current slide, exactly like the slide list's
    // labels — an edit re-renders the list, a navigation re-aims it.
    let rows_ctx = ctx.clone();
    let rows = move || {
        let _rev = rows_ctx.pages.rev.get();
        let cur = rows_ctx.current.get();
        let _ = rows_ctx.slide_count();
        rows_ctx.doc.with_untracked(|d| {
            let lines: Vec<String> = match d.slides.get(cur) {
                None => vec!["no slide under the pane".to_string()],
                Some(s) if s.animations.is_empty() => vec![format!(
                    "no animation records on slide {} — select a shape and pick an effect",
                    cur + 1
                )],
                Some(s) => s
                    .animations
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        format!(
                            "{}. {} / {} — shape {} — start {}, {:.1} s, delay {:.1} s",
                            i + 1,
                            a.category,
                            a.effect,
                            a.target,
                            a.start,
                            a.duration,
                            a.delay
                        )
                    })
                    .collect(),
            };
            lines
                .into_iter()
                .map(|t| view! { <div class="anim-row">{t}</div> }.into_view())
                .collect_view()
        })
    };
    let title_ctx = ctx.clone();
    let title = move || {
        format!(
            "Animation Pane — slide {} of {}",
            title_ctx.current.get() + 1,
            title_ctx.slide_count()
        )
    };
    view! {
        <div
            class="anim-pane"
            aria-label="Animation pane"
            style="width:260px;border-left:1px solid #ddd;padding:8px;font-size:12px;overflow:auto"
        >
            <span class="anim-pane-title" style="font-weight:600">{title}</span>
            <div class="anim-rows">{rows}</div>
        </div>
    }
}

/// The slideshow player — the full-screen staged surface `startPresentation` raises:
/// one canvas painted through the SAME raster seam as the editor (the shared
/// `PagePixels` closure, target size decides the scale), fit to the viewport on black,
/// a HUD naming the stage. Click stages forward; the key lane (→ ← Esc, registered at
/// view build) does the rest; the show ends on the last slide's advance or Esc.
#[component]
fn Player(ctx: Arc<AppCtx>, pixels: PagePixels) -> impl IntoView {
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    // The staged advance (the surface's click; the key lane calls the same op).
    let advance_ctx = ctx.clone();
    let onclick = move |_e: leptos::ev::MouseEvent| {
        ops::player_advance(&advance_ctx);
    };
    // Paint the staged slide whenever the stage moves (or the deck changes mid-show):
    // fit the slide aspect inside the viewport, black letterbox around it.
    let paint_ctx = ctx.clone();
    let paint_pixels = pixels.clone();
    Effect::new(move |_| {
        let st = paint_ctx.player.get();
        let _rev = paint_ctx.pages.rev.get();
        if !st.active {
            return;
        }
        if let Some(c) = canvas_ref.get() {
            let (vw, vh) = viewport_px();
            let (sw, sh) = paint_ctx.doc.with_untracked(|d| {
                (d.slide_size.cx.max(1) as f64, d.slide_size.cy.max(1) as f64)
            });
            let scale = (f64::from(vw) / sw).min(f64::from(vh) / sh);
            let w = ((sw * scale).round() as u32).max(1);
            let h = ((sh * scale).round() as u32).max(1);
            c.set_width(w);
            c.set_height(h);
            if let Err(e) = paint(&c, &paint_pixels, st.slide as u32, w, h) {
                paint_ctx.status.set(format!("slideshow paint failed — {e}"));
            }
        }
    });
    let hud_ctx = ctx.clone();
    view! {
        <div
            class="player"
            aria-label="Slideshow player"
            on:click=onclick
            style="position:fixed;inset:0;background:#000;z-index:9999;display:flex;align-items:center;justify-content:center"
        >
            <canvas node_ref=canvas_ref class="player-canvas"></canvas>
            <span
                class="player-hud"
                style="position:absolute;bottom:12px;left:0;right:0;text-align:center;color:#ddd;font-size:13px"
            >
                {move || {
                    let p = hud_ctx.player.get();
                    format!(
                        "slide {} of {} — click or → advances, ← steps back, Esc exits",
                        p.slide + 1,
                        hud_ctx.slide_count()
                    )
                }}
            </span>
        </div>
    }
}

/// The viewport in CSS px (the player's fit math). A headless/default fallback keeps
/// the math total when the window refuses to answer.
fn viewport_px() -> (u32, u32) {
    let w = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0);
    let h = web_sys::window()
        .and_then(|w| w.inner_height().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(720.0);
    ((w.round() as u32).max(1), (h.round() as u32).max(1))
}

/// Boot: `?doc=<url>` pptx bytes, else `?doc_id=<id>` through the docclient, else the blank
/// presentation — the shell's fixed order ([`boot_document`]). The app mounts AFTER the boot
/// so the first paint already has the document (the word app's fetch-then-mount shape).
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    // Gate hooks on window (the trunk loader is an inline module, not importable from a
    // probe) — the sheet app's registration shape.
    if let Some(w) = web_sys::window() {
        let _ = js_sys::Reflect::set(
            &w,
            &"woProbe".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(String) -> String>::new(woProbe)
                .into_js_value(),
        );
        let _ = js_sys::Reflect::set(
            &w,
            &"woSetup".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(String) -> String>::new(woSetup)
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
        let status = RwSignal::new("booting — opening the presentation…".to_string());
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
                    wo_editor_shell::app_frame::BootSource::Blank => "blank presentation",
                };
                match ctx.open_bytes(&booted.bytes) {
                    Ok(detail) => ctx.status.set(format!("ready — {source}: {detail}")),
                    Err(e) => {
                        // A boot payload the engine cannot read is honest, not fatal: blank
                        // presentation + the reason, on the status line.
                        let blank = blank_bytes();
                        let detail = ctx
                            .open_bytes(&blank)
                            .map(|d| format!(" ({d})"))
                            .unwrap_or_default();
                        ctx.status.set(format!(
                            "boot — {source} did not parse as PPTX ({e}); opened a blank presentation{detail}"
                        ));
                    }
                }
            }
            Err(e) => ctx.status.set(format!("boot failed — {e}")),
        }
        mount_to_body(move || {
            view! {
                <App ctx=ctx.clone() />
            }
        })
    });
}

/// The mounted root — takes the context so the boot's document is the first paint.
#[component]
fn App(ctx: Arc<AppCtx>) -> impl IntoView {
    app_view(ctx)
}

// ── host tests (everything below runs WITHOUT a browser — signals and pure functions only) ──

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dispatch_splits_name_and_args_like_the_bar_sends_them() {
        let (name, cmd) = parse_dispatch("zoom value=150");
        assert_eq!(name, "zoom");
        assert_eq!(cmd.get("value"), Some("150"));
        let (name, cmd) = parse_dispatch("moveShape dx=0.25 dy=-0.5");
        assert_eq!(name, "moveShape");
        assert_eq!(cmd.get("dx"), Some("0.25"));
        assert_eq!(cmd.get("dy"), Some("-0.5"));
        let (name, cmd) = parse_dispatch("addSlide");
        assert_eq!(name, "addSlide");
        assert_eq!(cmd.get("value"), None);
    }

    // (`param` reads js-sys's decode_uri_component — wasm-only, exercised by the smoke gate.)
}

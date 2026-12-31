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
//!   rasterizer ([`raster`]), the command meanings ([`ops`]), the sheet tab strip, the
//!   session charts ([`charts`], over the wo-chart model), the arrange verbs over that
//!   chart layer ([`arrange`]), and the wasm wiring below (boot, file verbs, click-to-select).

mod arrange;
mod charts;
pub mod cloud;

// The wo-chart MODEL, compiled from its real source — `core/crates/wo-chart/src/model.rs`,
// verbatim via #[path]. A crate path dependency is impossible from this standalone trunk
// workspace: wo-chart's manifest inherits version/license/serde from the SERVER root
// workspace's [workspace.package] and it is not a member of the intermediate core/
// workspace, so the inheritance cannot resolve from here (the walk-up stops at
// core/Cargo.toml). Compiling the model file itself keeps this honest: the ChartKind and
// Series the chart commands build are the ENGINE's own types — serde and all — not a
// second dialect, and wo-chart's own model tests run under `cargo test` in this crate.
#[path = "../../../../../core/crates/wo-chart/src/model.rs"]
pub mod wo_chart_model;

mod ops;
mod probe;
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

/// The word app's contract, now hoisted: the ONE home is `wo_editor_shell::wopi` —
/// this wrapper keeps the app's call sites and contract tests on the shared fn.
pub fn wopi_from_query(q: &str) -> bool {
    wo_editor_shell::wopi::from_query(q)
}

// ── CE-IDENTITY (the word app's cloud identity, ported 1:1) ─────────────────────────────
// A WOPI-backed doc session (`?doc_id=wopi_…`, the wo-cloudwopi W1 path) fetches
// GET /api/documents/{id}/user BEFORE mount so the first render already carries the
// presence name. Everything here is fail-safe: a plain boot (`?doc=`, plain `?doc_id=`,
// bare index.html) does NO network for identity at all, and any fetch/parse failure
// plus every anonymous/demo boot keeps the default name.

/// The default presence name — the shared contract lives in `wo_editor_shell::wopi`.
const DEMO_USER: &str = wo_editor_shell::wopi::DEMO_USER;

/// The sentinel user id before identity resolved (and the host twin).
const BOOT_HOST_UID: &str = "boot-host";

thread_local! {
    /// The boot's user, set once before mount (WOPI `?doc_id=` boot) and read everywhere
    /// through [`current_user`] — the `woProbe("user")` gate hook (and, at CE-PRESENCE,
    /// the grid). One global, like `PROBE_CTX`.
    #[allow(non_upper_case_globals)]
    static wo_user: std::cell::RefCell<String> =
        std::cell::RefCell::new(DEMO_USER.to_string());
}

thread_local! {
    /// The boot's raw WOPI user id (the docserver's `/user` payload `user_id`), when the
    /// host names one. The co-edit session uses it as the participant id so the service's
    /// self-echo filter can tell one peer from another; a boot without a named id falls
    /// back to a per-page-load id (wasm) or the host sentinel (`coedit_user_id`).
    #[allow(non_upper_case_globals)]
    static wo_uid: std::cell::RefCell<String> =
        std::cell::RefCell::new(BOOT_HOST_UID.to_string());
}

/// The presence name of the user this editor session belongs to: the WOPI host's
/// `UserFriendlyName`, falling back to its raw `UserId`; "Demo User" when the boot is
/// anonymous/demo or the identity could not be resolved (CE-PRESENCE binds to this).
pub fn current_user() -> String {
    wo_user.with(|u| u.borrow().clone())
}

/// The co-edit participant id: the WOPI host's raw `UserId` when named, else a
/// per-page-load id under wasm (two anonymous boots must not share an id — each would
/// swallow the other's frames as self-echo). The host twin keeps the sentinel.
pub fn coedit_user_id() -> String {
    let stored = wo_uid.with(|u| u.borrow().clone());
    if stored != BOOT_HOST_UID {
        return stored;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let id = format!("boot-{}", (js_sys::Math::random() * 1.0e9) as u64);
        wo_uid.with(|u| *u.borrow_mut() = id.clone());
        id
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        stored
    }
}

/// The display name out of the docserver's `/api/documents/{id}/user` Json — the shared
/// contract (`wo_editor_shell::wopi::user_display_name`); this wrapper keeps the app's
/// call sites and its branch-pinning host test on the shared fn.
fn user_display_name(identity: &serde_json::Value) -> String {
    wo_editor_shell::wopi::user_display_name(identity)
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
        // A grid click is also "dismiss" for the function-arguments host.
        ctx_click.func_panel.set(None);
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
            // Click a chart's anchor cell → that floating object is selected
            // (the arrange verbs' UI path); any other click clears the chart
            // selection. Multi-select goes through woSetup("chart-sel A1+E1"),
            // the same shape as the app's accepted `range A1:B2` setup.
            let chart_hit = ctx_click.charts.get_untracked().iter().find_map(|ch| {
                (ch.sheet == page && ch.anchor == (r, c)).then_some(ch.id)
            });
            let note = match chart_hit {
                Some(id) => {
                    ctx_click.chart_sel.set(vec![id]);
                    let z = ctx_click
                        .charts
                        .get_untracked()
                        .iter()
                        .filter(|ch| ch.sheet == page)
                        .position(|ch| ch.id == id)
                        .unwrap_or(0);
                    if value.is_empty() {
                        format!("selected {label} (empty cell) — the chart anchored here is selected (z {z})")
                    } else {
                        format!("selected {label} = {value} — the chart anchored here is selected (z {z})")
                    }
                }
                None => {
                    if !ctx_click.chart_sel.get_untracked().is_empty() {
                        ctx_click.chart_sel.set(vec![]);
                    }
                    if value.is_empty() {
                        format!("selected {label} (empty cell)")
                    } else {
                        format!("selected {label} = {value}")
                    }
                }
            };
            status.set(note);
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
                    // Export parity: the docserver has NO xlsx->pdf conversion (the pair
                    // answers UnsupportedFormat — there is no chain from a native xlsx).
                    // The word app's rule applies: serialise the CANONICAL source format —
                    // here wo-sheet's own ODS writer (the same bytes Export ODS downloads) —
                    // and send THAT as source_format=ods; the router's chain finder reaches
                    // pdf from ods (ods → wo-spreadsheet → pdf). The native xlsx stays the
                    // SAVE byte format (saveDocument above); only the export changes. A
                    // refusal surfaces the server's own words — never a fabricated ok.
                    let note = match ctx.doc.with_untracked(|d| wo_sheet::export_ods(d)) {
                        Err(e) => format!("exportPdf — ods serialize: {e}"),
                        Ok(ods) => {
                            match wo_editor_shell::app_frame::export_document(
                                &base, "ods", "pdf", &ods,
                            )
                            .await
                            {
                                Ok(out) => {
                                    match download_blob(&out, "sheet.pdf", "application/pdf") {
                                        Ok(()) => format!(
                                            "exportPdf ok — docserver converted ods ({} bytes) → pdf ({} bytes, downloaded as sheet.pdf)",
                                            ods.len(),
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

    // The bar through the SPEC's own edit-mode gate (spreadsheet-ribbon.ts `visible:` on
    // the insert + layout tabs). A LOCAL boot is an editing session — `edit_mode` starts
    // ON — so the gated tabs mount; the reactive read keeps the DOM and the probe's
    // `bar` arm on the same predicate.
    let tabs = ops::bar_tabs_visible(ctx.edit_mode.get_untracked());
    let ctx_tabs = ctx.clone();
    let ctx_panel = ctx.clone();
    let ctx_hf = ctx.clone();
    install_escape_close(ctx.clone());

    view! {
        <div class="app">
            <CommandBar tabs=tabs on_command=on_command />
            <FuncPanel ctx=ctx_panel />
            <HfPanel ctx=ctx_hf />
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

/// Escape closes the function-arguments host — a window listener installed once at mount
/// (the app lives for the page's lifetime, so `forget` is the right kind of forever).
fn install_escape_close(ctx: Arc<AppCtx>) {
    let callback = move |e: web_sys::Event| {
        if let Ok(key) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if key.key() == "Escape" {
                ctx.func_panel.set(None);
                ctx.hf_panel.set(None);
            }
        }
    };
    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn Fn(web_sys::Event)>);
    if let Some(window) = web_sys::window() {
        let _ = window.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
    }
    closure.forget();
}

/// The function-arguments host (the React insert-function wizard's pattern): one small
/// panel under the command bar with an input per argument of the open function, a Confirm
/// that builds + evaluates + stores the formula through [`ops::AppCtx::confirm_func`], and
/// Cancel. Escape or a grid click dismisses it.
#[component]
fn FuncPanel(ctx: Arc<AppCtx>) -> impl IntoView {
    let ctx_input = ctx.clone();
    let field_input = move |field: &'static str| {
        let ctx = ctx_input.clone();
        move |ev: web_sys::Event| {
            let v = event_target_value(&ev);
            ctx.func_panel.update_untracked(|slot| {
                let Some(a) = slot else { return };
                match field {
                    "first" => a.first = v,
                    "second" => a.second = v,
                    "third" => a.third = v,
                    _ => a.match_mode = v,
                }
            });
        }
    };
    let ctx_confirm = ctx.clone();
    let ctx_cancel = ctx.clone();
    let on_confirm = move |_| {
        let prefix = match ctx_confirm
            .func_panel
            .get_untracked()
            .map(|a| a.kind)
        {
            Some(ops::FuncKind::VLookup) => "funcVLookup",
            _ => "funcIf",
        };
        match ctx_confirm.confirm_func() {
            Ok(detail) => ctx_confirm.status.set(format!("{prefix} ok — {detail}")),
            Err(reason) => ctx_confirm.status.set(format!("{prefix} — {reason}")),
        }
    };
    let on_cancel = move |_| {
        ctx_cancel.func_panel.set(None);
        ctx_cancel
            .status
            .set("the function-arguments host closed without storing a formula".into());
    };
    // The panel's SHAPE re-renders only when the function kind flips; the field values are
    // read once at open, so typing never tears the panel down under the user's cursor.
    let ctx_kind = ctx.clone();
    let kind = Memo::new(move |_| ctx_kind.func_panel.with(|s| s.as_ref().map(|a| a.kind)));
    let panel_ctx = ctx.clone();
    move || {
        let kind = kind.get()?;
        let args = panel_ctx.func_panel.get_untracked()?;
        // The buttons own these handlers for one render only — clone per render so the
        // panel can re-render when the function kind flips.
        let on_confirm = on_confirm.clone();
        let on_cancel = on_cancel.clone();
        let (fields, title) = match kind {
            ops::FuncKind::If => (
                vec![
                    ("Logical test", "e.g. B2>10", args.first.clone(), "first"),
                    ("If TRUE", "value or cell", args.second.clone(), "second"),
                    ("If FALSE", "value or cell", args.third.clone(), "third"),
                ],
                "IF() arguments",
            ),
            ops::FuncKind::VLookup => (
                vec![
                    ("Lookup value", "a cell (A3) or a word (Pens)", args.first.clone(), "first"),
                    ("Table", "range like A1:D6", args.second.clone(), "second"),
                    ("Result column", "1-based from the table's left", args.third.clone(), "third"),
                    ("Match", "EXACT or APPROX (sorted)", args.match_mode.clone(), "mode"),
                ],
                "VLOOKUP() arguments",
            ),
        };
        let rows = fields
            .into_iter()
            .map(|(label, hint, value, field)| {
                let on_input = field_input(field);
                view! {
                    <label class="fx-row">
                        <span class="fx-label">{label}</span>
                        <input class="fx-input" placeholder=hint value=value on:input=on_input />
                    </label>
                }
            })
            .collect_view();
        Some(view! {
            <div class="funcpanel">
                <div class="fx-title">{title} <span class="fx-target">"→ " {crate::xlsx::rc_to_a1(args.target.0, args.target.1)}</span></div>
                {rows}
                <div class="fx-actions">
                    <button id="fx-confirm" class="bar-button" on:click=on_confirm>Insert formula</button>
                    <button id="fx-cancel" class="bar-button" on:click=on_cancel>Cancel</button>
                </div>
            </div>
        })
    }
}

/// The header/footer editor (Insert ▸ Header / Insert ▸ Footer, the audit plane): one
/// small panel under the command bar with a single text field, an Apply that lands the
/// text in the sheet's print model through [`ops::AppCtx::confirm_hf`], and Cancel —
/// the same dialog shape as [`FuncPanel`] (the `.funcpanel` classes + `.fx-input`,
/// distinct `#hf-confirm` / `#hf-cancel` ids). Empty text + Apply CLEARS the field.
#[component]
fn HfPanel(ctx: Arc<AppCtx>) -> impl IntoView {
    let ctx_input = ctx.clone();
    let on_input = move |ev: web_sys::Event| {
        let v = event_target_value(&ev);
        ctx_input.hf_panel.update_untracked(|slot| {
            if let Some(a) = slot {
                a.text = v;
            }
        });
    };
    let ctx_confirm = ctx.clone();
    let ctx_cancel = ctx.clone();
    let on_confirm = move |_| {
        let prefix = match ctx_confirm
            .hf_panel
            .get_untracked()
            .map(|a| a.kind)
        {
            Some(ops::HfKind::Footer) => "insertFooter",
            _ => "insertHeader",
        };
        match ctx_confirm.confirm_hf() {
            Ok(detail) => ctx_confirm.status.set(format!("{prefix} ok — {detail}")),
            Err(reason) => ctx_confirm.status.set(format!("{prefix} — {reason}")),
        }
    };
    let on_cancel = move |_| {
        ctx_cancel.hf_panel.set(None);
        ctx_cancel
            .status
            .set("the header/footer editor closed without changing the print model".into());
    };
    // The panel renders once per open/close (and kind flip), never per keystroke — the
    // typed text is read once at open, so typing never tears the input down under the
    // user's cursor (the FuncPanel shape memo, same trick).
    let ctx_kind = ctx.clone();
    let kind = Memo::new(move |_| ctx_kind.hf_panel.with(|s| s.as_ref().map(|a| a.kind)));
    move || {
        let kind = kind.get()?;
        let args = ctx.hf_panel.get_untracked()?;
        let on_confirm = on_confirm.clone();
        let on_cancel = on_cancel.clone();
        let on_input = on_input.clone();
        let (title, label, hint) = match kind {
            ops::HfKind::Header => (
                "Page header",
                "Header text",
                "e.g. Q3 Report — empty applies a clear",
            ),
            ops::HfKind::Footer => (
                "Page footer",
                "Footer text",
                "e.g. Page &P of &N — empty applies a clear",
            ),
        };
        let sheet = ctx
            .doc
            .with_untracked(|d| {
                d.sheets
                    .get(d.active_sheet)
                    .map(|s| s.name.clone())
                    .unwrap_or_default()
            });
        Some(view! {
            <div class="funcpanel">
                <div class="fx-title">{title} <span class="fx-target">"→ " {sheet}</span></div>
                <label class="fx-row">
                    <span class="fx-label">{label}</span>
                    <input class="fx-input" placeholder=hint value=args.text on:input=on_input />
                </label>
                <div class="fx-actions">
                    <button id="hf-confirm" class="bar-button" on:click=on_confirm>Apply</button>
                    <button id="hf-cancel" class="bar-button" on:click=on_cancel>Cancel</button>
                </div>
            </div>
        })
    }
}

/// The sheet tab strip (the React SheetTabBar): one tab per sheet, click to switch. Switching
/// is `select_sheet` — view state, but the active index lives in the document.
#[component]
fn SheetTabs(ctx: Arc<AppCtx>) -> impl IntoView {
    let presence = PRESENCE.with(|p| p.get().copied());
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
            {presence_pill(presence)}
        </div>
    }
}

/// CE-PRESENCE: the tab strip's live session count (the word app's cloud-tab pill,
/// `presence::collab_count_pill` — same markup contract, non-interactive on purpose).
/// Renders the roster size (self included); a plain boot reads 0, exactly like a
/// degraded link does — no invented "1".
fn presence_pill(count: Option<leptos::prelude::RwSignal<usize>>) -> impl IntoView {
    view! {
        <span id="cloud-collab-count" class="btn" data-kind="button" data-command=""
            title="Connected users" aria-label="Connected users"
            style="pointer-events:none;cursor:default">
            <span class="icon" data-icon="Users" style="pointer-events:none">"Users"</span>
            <span class="caption" style="pointer-events:none;font-weight:600">
                {move || count.map(|c| c.get()).unwrap_or(0).to_string()}
            </span>
        </span>
    }
}

/// Boot: `?doc=<url>` xlsx bytes, else `?doc_id=<id>` through the docclient, else the blank
/// workbook — the shell's fixed order ([`boot_document`]). The app mounts AFTER the boot so
/// the first paint already has the document (the word app's fetch-then-mount shape).

/// The mounted app the gate hooks read — start() stores it once, before the boot.
/// The word app's `APP_HANDLE` pattern, minus the handle: this app owns its AppCtx.
static PROBE_CTX: std::sync::OnceLock<std::sync::Arc<ops::AppCtx>> = std::sync::OnceLock::new();

/// Gate hook: a READ-ONLY view over the wo-sheet engine's real state (cells, formulas,
/// styles, merges, selection, active sheet, layout, render state). What the pixels and the
/// status line claim can then be checked against the engine's own state — the word app's
/// `woProbe`, applied to the grid. camelCase on purpose: JS-facing (gates call
/// `window.woProbe('model')`). Every arm returns JSON; a probe can never mutate.
/// camelCase on purpose: JS-facing name.
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woProbe(what: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::probe(&what, ctx),
        None => "{\"error\":\"the app is not booted yet\"}".to_string(),
    }
}

/// The booted app context, for the cloud layer's remote-op path (and the probe). `None`
/// before mount — a remote frame that arrives that early is dropped by the caller.
pub(crate) fn probe_ctx() -> Option<&'static std::sync::Arc<ops::AppCtx>> {
    PROBE_CTX.get()
}

/// True when this wasm boot is a WOPI session (the boot's WOPI state, read from the page
/// location; [`wopi_from_query`] pins the contract). The cloud layer's join gate.
fn is_wopi_boot() -> bool {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .map(|q| wopi_from_query(&q))
        .unwrap_or(false)
}

thread_local! {
    /// The status line signal, set once at boot — the cloud layer's one UI seam (join,
    /// degrade, presence notes). Host tests: unset, [`status_line`] is a no-op.
    static STATUS: std::sync::OnceLock<leptos::prelude::RwSignal<String>> =
        const { std::sync::OnceLock::new() };
}

/// The status line, shared by the boot and the cloud layer (the word app's `note_status`).
pub(crate) fn status_line(text: &str) {
    if let Some(status) = STATUS.with(|s| s.get().copied()) {
        status.set(text.to_string());
    }
}

/// Presence moved (join/left) — the tab strip's participant pill re-reads the link's
/// live roster. No signal on a plain boot's host tests: a no-op there.
pub(crate) fn presence_changed() {
    if let Some(presence) = PRESENCE.with(|p| p.get().copied()) {
        presence.set(cloud::presence_count());
    }
}

thread_local! {
    /// The live session roster size (self included) — the tab strip pill's number, the
    /// word app's cloud-tab count. Set at boot; zero until a join lands.
    static PRESENCE: std::sync::OnceLock<leptos::prelude::RwSignal<usize>> =
        const { std::sync::OnceLock::new() };
}

/// The gate's SETUP hook (the `woSetEditMode` pattern): types cells and anchors selection
/// ranges through the app's OWN op path (undo history + repaint included), so an effect
/// probe can set up the state a control needs before it clicks the control. camelCase on
/// purpose: JS-facing name (`window.woSetup('set A1 5')`).
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woSetup(request: String) -> String {
    match PROBE_CTX.get() {
        Some(ctx) => probe::setup(&request, ctx),
        None => "setup — the app is not booted yet".to_string(),
    }
}

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    // Gate hooks on window (the trunk loader is an inline module, not importable from a
    // probe) — the word app's registration shape.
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
    // CE-IDENTITY: the WOPI boot's doc session id, when this is one — the identity
    // fetch (before mount, the word app's order) keys off it; a plain boot never
    // fetches identity (no network) and keeps the default "Demo User".
    let wopi_doc = search
        .as_deref()
        .filter(|q| wopi_from_query(q))
        .and_then(|q| param(q, "doc_id"));

    wasm_bindgen_futures::spawn_local(async move {
        let status = RwSignal::new("booting — opening the workbook…".to_string());
        let _ = STATUS.with(|s| s.set(status));
        let _ = PRESENCE.with(|p| p.set(RwSignal::new(0)));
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
        // CE-IDENTITY (before mount): a WOPI-backed doc session names the user — the
        // raw `user_id` becomes the co-edit participant id. Any failure keeps
        // "Demo User"; the editor boots regardless of what this call does.
        if let Some(id) = wopi_doc.as_deref() {
            let url = format!("{base}/api/documents/{id}/user");
            if let Ok(bytes) = fetch_doc(&url).await {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    wo_user.with(|u| *u.borrow_mut() = user_display_name(&v));
                    if let Some(uid) = v
                        .get("user_id")
                        .and_then(|x| x.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        wo_uid.with(|u| *u.borrow_mut() = uid.to_string());
                    }
                }
            }
        }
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
        // CE-COEDIT (the word app's order — identity first, then join): a WOPI boot
        // joins the doc session; a plain boot never opens a socket.
        if let Some(id) = wopi_doc {
            cloud::maybe_join(&base, &id);
        }
        mount_to_body(move || app_view(ctx.clone()));
    });
}

#[cfg(test)]
mod wopi_tests {
    use super::*;

    /// CR-CONTEXT: the WOPI detection contract — ported 1:1 from the word app's
    /// `wopi_tests::wopi_detection_matches_the_docserver_contract` (ribbon-leptos
    /// lib.rs): the docserver's WOPI-backed doc session (`wopi_`-prefixed doc_id,
    /// `wopi_doc::DOC_ID_PREFIX`) and the legacy token/file_id pass-through are WOPI
    /// boots; every plain boot (`?doc=` fixture, plain `?doc_id=`, bare index.html)
    /// is not — the spreadsheet's cloud identity/co-edit boot gates on this.
    #[test]
    fn wopi_detection_matches_the_docserver_contract() {
        assert!(
            wopi_from_query("?doc_id=wopi_28"),
            "minted WOPI doc session"
        );
        assert!(wopi_from_query("?doc_id=wopi_28&embedded=1"));
        assert!(
            wopi_from_query("?doc_id=d1&access_token=t"),
            "legacy token pass-through"
        );
        assert!(wopi_from_query("?file_id=42"));
        assert!(!wopi_from_query(""));
        assert!(!wopi_from_query("?doc=tests/fixture/sample.xlsx"));
        assert!(!wopi_from_query("?doc_id=doc-abc"));
        assert!(!wopi_from_query("?doc_id=doc-abc&embedded=1"));
    }

    /// CE-IDENTITY: the boot's display name out of the docserver's `/user`
    /// Json — the WOPI host's UserFriendlyName wins, the raw UserId is the
    /// fallback, an anonymous (public link) or unnamed boot is "Demo User".
    /// Every branch, pinned pure (the word app's test, ported 1:1).
    #[test]
    fn user_display_name_prefers_the_wopi_friendly_name() {
        let alice = serde_json::json!({
            "wopi": true,
            "user_id": "alice",
            "user_name": "Alice Weiss",
            "is_anonymous": false,
        });
        assert_eq!(user_display_name(&alice), "Alice Weiss");
        // A host carrying only the raw id (no friendly name) still names the user.
        let id_only = serde_json::json!({
            "wopi": true,
            "user_id": "u-42",
            "user_name": serde_json::Value::Null,
            "is_anonymous": false,
        });
        assert_eq!(user_display_name(&id_only), "u-42");
        // A blank name is no name — fall through to the id.
        let blank = serde_json::json!({ "user_name": "   ", "user_id": "u9" });
        assert_eq!(user_display_name(&blank), "u9");
        // Anonymous (public link) and empty/missing fields are the demo boot.
        let anon = serde_json::json!({
            "wopi": true,
            "user_id": "anon",
            "user_name": "Anon",
            "is_anonymous": true,
        });
        assert_eq!(user_display_name(&anon), "Demo User");
        assert_eq!(user_display_name(&serde_json::json!({})), "Demo User");
    }

    /// CE-IDENTITY: the accessor's default on a plain boot — no network was made,
    /// nothing was fetched, and the presence name is still a usable string
    /// ("Demo User"). This is what CE-PRESENCE will bind to.
    #[test]
    fn current_user_defaults_to_the_demo_user() {
        assert_eq!(current_user(), "Demo User");
    }
}

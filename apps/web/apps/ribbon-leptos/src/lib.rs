//! wo-ribbon-leptos — the World-Office ribbon UI in Rust → wasm, linked directly against the
//! engine crate (ADR-F1). One wasm module: ribbon, command router and document model.
mod editor;
mod ribbon;
mod types;

/// The pure scalar core, compiled in by path — the ribbon is a standalone workspace (own
/// lockfile), so the zero-dependency crate rides in as a module instead of a dep.
/// `allow`: the ribbon consumes the zoom/fit half; the co-edit half is the shell's.
#[allow(dead_code)]
#[path = "../../../../../core/crates/wo-core-math/src/lib.rs"]
mod wo_core_math;

use editor::Editor;
use leptos::prelude::*;
use ribbon::control::RibbonState;
use ribbon::engine::Doc;
use ribbon::group::RibbonGroup;
use ribbon::{spec, tabbar, tabbar::TabBar};
use types::RibbonContext;
use wasm_bindgen::JsCast;

/// Blank document, same template the editors open for "New" (assets/templates/new/en-US).
/// Embedded: no fetch, no server round-trip, a 7.7 KB cost inside the module.
pub(crate) const BLANK_DOCX: &[u8] =
    include_bytes!("../../../../../assets/templates/new/en-US/new.docx");

/// The parity sweep's rich fixture (tests/fixture/rich-fixture.docx — a running footer, a
/// field TOC and an anchored comment; see make-fixture.py). The sweep boots the app with
/// `?doc=` over these bytes; the host tests prove the engine reads all three states back.
pub(crate) const FIXTURE_DOCX: &[u8] = include_bytes!("../tests/fixture/rich-fixture.docx");

/// Gate hook: run bold through the engine. With `use_app_doc` it exercises the APP's document
/// handle (the one the ribbon's click handler uses) instead of a fresh one — separates
/// "the engine call crashes" from "the app's document handle is bad".
/// camelCase on purpose: it is a JS-facing name (the gate calls `window.woProbeBold`).
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woProbeBold(use_app_doc: bool) -> String {
    let d = if use_app_doc {
        APP_HANDLE.with(|h| Doc::from_handle(*h.borrow()))
    } else {
        match Doc::open(BLANK_DOCX).and_then(|d| d.layout().map(|_| d)) {
            Ok(d) => d,
            Err(e) => return format!("open: {e}"),
        }
    };
    let cmd = ribbon::control::Cmd {
        id: "bold",
        command: "bold",
        value: None,
    };
    let pressed = ribbon::control::Pressed::default();
    match d.exec(&cmd, &pressed) {
        Ok(Some(l)) => format!("ok layout {} bytes", l.len()),
        Ok(None) => "none".into(),
        Err(e) => format!("exec: {e}"),
    }
}

thread_local! {
    /// The document handle the editor is editing — set once at open (`App`), read by the
    /// co-edit link (`apply_remote_op`) and the probes. 0 = no document yet.
    static APP_HANDLE: std::cell::RefCell<u32> = const { std::cell::RefCell::new(0) };
}

/// The engine handle of the open document (0 = none yet). The co-edit link reads it to
/// apply remote ops through the engine's `apply_op` path.
pub(crate) fn app_handle() -> u32 {
    APP_HANDLE.with(|h| *h.borrow())
}

/// Replace the app handle (the co-edit tests point the remote-op path at a fresh model).
pub(crate) fn set_app_handle(h: u32) {
    APP_HANDLE.with(|slot| *slot.borrow_mut() = h);
}

// ── WOPI user identity (CE-IDENTITY) ────────────────────────────────────
//
// The docserver resolves the WOPI host's CheckFileInfo identity
// (UserId / UserFriendlyName / IsAnonymousUser — `editor_docs.rs`
// `document_user`, GET /api/documents/{id}/user) and the boot for a
// WOPI-backed doc (`?doc_id=wopi_…`, the wo-cloudwopi W1 path) fetches it
// BEFORE mount so the ribbon already carries the presence name at first
// render. Everything here is fail-safe: a plain boot (`?doc=`, plain
// `?doc_id=`, bare index.html) does NO network for identity at all, and any
// fetch/parse failure plus every anonymous/demo boot keeps the default name.

/// The default presence name — the shared contract lives in `wo_editor_shell::wopi`.
const DEMO_USER: &str = wo_editor_shell::wopi::DEMO_USER;

thread_local! {
    /// The boot's user, set once before mount (WOPI `?doc_id=` boot) and read
    /// everywhere through [`current_user`] — the ribbon DOM attribute and the
    /// `woProbe("user")` gate hook. One global, like `BOOT`/`APP_HANDLE`.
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

/// The sentinel user id before identity resolved (and the host twin).
const BOOT_HOST_UID: &str = "boot-host";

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

/// The presence name of the user this editor session belongs to: the WOPI
/// host's `UserFriendlyName`, falling back to its raw `UserId`; "Demo User"
/// when the boot is anonymous/demo or the identity could not be resolved.
/// One accessor on purpose (CE-IDENTITY keeps the surface small) — CE-PRESENCE
/// binds to exactly this.
pub fn current_user() -> String {
    wo_user.with(|u| u.borrow().clone())
}

/// The display name out of the docserver's `/api/documents/{id}/user` Json
/// (the WOPI host's CheckFileInfo fields, see `editor_docs.rs`). `user_name`
/// (UserFriendlyName) wins, the raw `user_id` is the fallback, and an
/// anonymous boot or a missing/blank name is the demo boot. The shared
/// contract (`wo_editor_shell::wopi::user_display_name`); this wrapper keeps
/// the app's call sites and its branch-pinning host test on the shared fn.
fn user_display_name(identity: &serde_json::Value) -> String {
    wo_editor_shell::wopi::user_display_name(identity)
}

/// Gate hook: inspect the APP's document through the engine — `runfmt` (formatting at the caret,
/// as the engine reports it), `selected` (selection text), `dark` (ink on page 0), `bookmarks`
/// (the engine's bookmark catalogue). What the
/// pixels and the ribbon claim can then be checked against the engine's own state.
/// camelCase on purpose: JS-facing name (gates call `window.woProbe`).
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woProbe(what: String) -> String {
    let d = APP_HANDLE.with(|h| Doc::from_handle(*h.borrow()));
    match what.as_str() {
        "runfmt" => d
            .run_formatting()
            .map(|f| f.to_string())
            .unwrap_or_else(|e| e),
        "selected" => d.selected_text(),
        "bookmarks" => wo_renderer_wasm::get_bookmarks(d.handle()).unwrap_or_else(|e| e),
        // The whole model (`DocxBody`) as JSON: every family gate's model truth (comments,
        // revisions, fields, headers, footnotes, …) — no probe mode per feature.
        "model" => d.model().unwrap_or_else(|e| e),
        // The LIVE layout JSON (top-level array of pages) of the EDITED model, without
        // changing anything (`Doc::relayout`) — the dialog gates read where a paragraph's
        // lines landed (keep-with-next / keep-lines behaviour) as laid out right now.
        "layout" => d.relayout().unwrap_or_else(|e| e),
        // DD-PAGE: the page setup — `geometry` is the applied record or the document's own
        // sectPr (`{w,h,t,b,l,r,orient}`, points); `geometry-roundtrip` saves the document
        // to DOCX bytes, re-opens them on a fresh handle and reports THAT handle's geometry:
        // the save/reload-keeps-it proof in one probe.
        "geometry" => d.page_geometry().unwrap_or_else(|e| e),
        "geometry-roundtrip" => match d.to_docx() {
            Ok(bytes) => match wo_renderer_wasm::create_document(&bytes, "docx") {
                Ok(h2) => {
                    let out = wo_renderer_wasm::get_page_geometry(h2).unwrap_or_else(|e| e);
                    let _ = wo_renderer_wasm::release_document(h2);
                    out
                }
                Err(e) => e,
            },
            Err(e) => e,
        },
        // DD-LIST: the model after a save/reload — serialize the edited document, re-open
        // the bytes on a fresh handle and dump THAT handle's model (numbering part +
        // numPr stamps): the numbering.xml round-trip proof in one probe (the geometry
        // twin above).
        "list-roundtrip" => match d.to_docx() {
            Ok(bytes) => match wo_renderer_wasm::create_document(&bytes, "docx") {
                Ok(h2) => {
                    let out = wo_renderer_wasm::dump_model(h2).unwrap_or_else(|e| e);
                    let _ = wo_renderer_wasm::release_document(h2);
                    out
                }
                Err(e) => e,
            },
            Err(e) => e,
        },
        // DD-COLUMNS: the column setup after a save/reload — serialize the edited
        // document, re-open the bytes on a fresh handle and read THAT handle's `w:cols`
        // (`get_columns`, `{num,space,sep,width}` twips): the columns-keep proof.
        "cols-roundtrip" => match d.to_docx() {
            Ok(bytes) => match wo_renderer_wasm::create_document(&bytes, "docx") {
                Ok(h2) => {
                    let out = wo_renderer_wasm::get_columns(h2).unwrap_or_else(|e| e);
                    let _ = wo_renderer_wasm::release_document(h2);
                    out
                }
                Err(e) => e,
            },
            Err(e) => e,
        },
        // Line count via a probe that does NOT disturb the layout: insert-nothing style would
        // still relayout; instead ask for the caret position (cheap, no-op) — no. Simplest honest
        // probe: the app-level layout JSON is kept by the editor view; recompute would clobber.
        // So: parse the layout the app itself rendered at boot — stored at open time.
        "lines" => BOOT_LAYOUT.with(|l| l.borrow().clone()),
        "dark" => d
            .page_rgba(0, 793, 1123)
            .map(|px| px.chunks(4).filter(|p| p[0] < 128).count().to_string())
            .unwrap_or_else(|e| e),
        // CE-IDENTITY: the boot's WOPI user (the presence name) — the browser
        // gate checks `window.woProbe('user')` on the `?doc` boot ("Demo User")
        // and on a WOPI boot (the host's UserFriendlyName).
        "user" => current_user(),
        // CE-CLIENT: the co-edit link — `woProbe("coedit")` is the link state (solo /
        // joined / degraded + session id + roster size), `woProbe("cursors")` the remote
        // cursors, render-ready.
        "cursors" => ribbon::ops::coedit::probe_cursors(),
        "coedit" => ribbon::ops::coedit::probe_state(),
        _ => format!("unknown probe {what}"),
    }
}

const FILE_TITLE: &str = "Datei";
const SAVED_TITLE: &str = "Gespeichert";

/// True when this wasm boot is a WOPI session. Pure over the query string so the host
/// `cargo test --lib` can pin it. Two shapes exist (the wo-docserver hosting bridge):
/// (a) the WOPI-backed doc session — hosting.rs mints the doc id `wopi_<file_id>` and
///     lands the editor on `?doc_id=wopi_…`; the `wopi_` prefix is the docserver's own
///     WOPI flag (`wopi_doc::DOC_ID_PREFIX`);
/// (b) the legacy hosting pass-through, which keeps the raw `access_token`/`file_id`
///     in the query. A plain boot (`?doc=…` fixture, plain `?doc_id=…`, bare index.html)
///     matches none of these — no Cloud tab there.
/// The word app's contract, now hoisted: the ONE home is `wo_editor_shell::wopi` —
/// this wrapper keeps the app's call sites and contract tests on the shared fn.
fn wopi_from_query(q: &str) -> bool {
    wo_editor_shell::wopi::from_query(q)
}

/// The boot's WOPI state, read from the page location once at mount (`App`'s context).
fn is_wopi_boot() -> bool {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .map(|q| wopi_from_query(&q))
        .unwrap_or(false)
}

/// The header's document name: the `?doc=` file name (last path segment), else the `?doc_id=`
/// id, else the page title minus the app suffix. Read from the DOM at render, no plumbing.
fn doc_title() -> String {
    let search = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    let pick = |k: &str| param(&search, k).map(|v| {
        v.rsplit('/').next().unwrap_or(&v).split('?').next().unwrap_or(&v).to_string()
    });
    pick("doc").or_else(|| pick("doc_id")).unwrap_or_else(|| {
        web_sys::window().and_then(|w| w.document()).map(|d| d.title())
            .map(|t| t.split(" — ").next().unwrap_or(&t).to_string()).unwrap_or_default()
    })
}

#[component]
pub fn App() -> impl IntoView {
    let ctx = RwSignal::new(RibbonContext {
        is_edit_mode: true,
        is_wopi: is_wopi_boot(),
        ..Default::default()
    });
    CTX.with(|c| *c.borrow_mut() = Some(ctx));
    let cmd = RwSignal::new(None);
    let pressed = ribbon::control::Pressed::default();
    let st = RibbonState {
        cmd,
        pressed,
        ctx: Memo::new(move |_| ctx.get()),
    };
    let active = RwSignal::new("home");

    // Tabs whose `when` is false right now are hidden (Insert/Draw need edit mode). A WOPI
    // boot (CR-CONTEXT) additionally gets the Cloud tab — `tabbar::cloud_tab`, the port of
    // editor-common's cloud-spec.ts — whose own `when: ctx.isWopi` keeps it out of every
    // plain boot (the parity capture boots the default page and must never see it).
    fn visible_tabs_for(c: RibbonContext) -> Vec<types::Tab> {
        let mut tabs: Vec<types::Tab> = spec::tabs()
            .into_iter()
            .filter(|t| t.when.is_none_or(|w| w.eval(&c)))
            .collect();
        if c.is_wopi {
            tabs.push(tabbar::cloud_tab());
        }
        tabs
    }
    let visible_tabs: Memo<Vec<types::Tab>> = Memo::new(move |_| visible_tabs_for(ctx.get()));
    let groups: Memo<Vec<types::Group>> = Memo::new(move |_| {
        let c = ctx.get();
        visible_tabs_for(c)
            .into_iter()
            .find(|t| t.id == active.get())
            .map(|t| {
                t.groups
                    .into_iter()
                    .filter(|g| g.when.is_none_or(|w| w.eval(&c)))
                    .collect()
            })
            .unwrap_or_default()
    });

    // The document. Created once; every ribbon command routes through it. A failed open leaves
    // `doc` at None and the status line says so — loud, not a silent dead ribbon.
    // The signal holds the engine's handle (a u32 is Copy); the engine owns the document.
    let doc = RwSignal::new(None::<u32>);
    let status = RwSignal::new("opening document…".to_string());
    // The page view. Fed by the ribbon's Effect below and by the editor's own input handlers.
    let view = editor::PageView::new();
    // The document to open: the one `?doc=<url>` named (fetched before mount), else the blank one.
    // A freshly minted empty WOPI document (0 bytes — "New", "Neue Datei" in the host) must
    // boot as a blank editable document, not fail: the engine refuses empty bytes
    // ("Document bytes are empty"), so an empty file would never open. The first Save then
    // PUTs real serialized bytes back into the host's 0-byte file — exactly the New-file flow.
    let boot = BOOT.with(|b| b.borrow().clone());
    let opened = Doc::open(
        boot.bytes
            .as_deref()
            .filter(|b| !b.is_empty())
            .unwrap_or(BLANK_DOCX),
    )
    .and_then(|d| d.layout().map(|l| (d, l)));
    match opened {
        Ok((d, l)) => {
            view.refresh(&pressed, &d, &l);
            APP_HANDLE.with(|h| *h.borrow_mut() = d.handle());
            doc.set(Some(d.handle()));
            if let Some(n) = line_count(&l) {
                BOOT_LAYOUT.with(|b| *b.borrow_mut() = n.to_string());
            }
            std::mem::forget(d); // the handle outlives this scope; released on page unload
                                 // A failed `?doc` fetch opened the blank document instead — the status line says so.
            status.set(boot.note.unwrap_or_else(|| "ready".to_string()));
        }
        Err(e) => status.set(format!("engine: open failed — {e}")),
    }
    // What the non-engine command modules (`ribbon::ops`) may touch.
    let ui = ribbon::ops::Ui {
        doc: doc.try_get().flatten().unwrap_or(0),
        view,
        pressed,
        status,
    };

    // cmd signal → engine → toggled-button state. Runs once per dispatched command.
    //
    // The command is CONSUMED here (cmd.set(None) before anything else). A signal an effect
    // reads AND writes re-triggers that effect; with a stale `Some(cmd)` still in the signal the
    // effect would re-dispatch the same command forever on every `pressed.set` → stack overflow
    // → tab crash. Consuming first makes exactly one dispatch per click, by construction.
    Effect::new(move |_| {
        let Some(c) = cmd.try_get().flatten() else {
            return;
        };
        cmd.set(None);
        let Some(h) = doc.try_get().flatten() else {
            return;
        };
        let pressed_ro =
            ribbon::control::Pressed::new(pressed.try_with(|p| p.clone()).unwrap_or_default());
        let d = Doc::from_handle(h);
        // Modules first for the names they OWN: a module that takes a name the engine could
        // also apply (font size, line spacing) adds what the engine cannot say — the size in
        // pt, the fallback face, the factor. Everything else is the engine's, then the
        // modules' for the rest. Same honesty rule on every branch.
        let outcome = match ribbon::ops::exec(&c, &ui) {
            Some(r) => Some(r),
            None => match d.exec(&c, &pressed_ro) {
                Ok(Some(l)) => {
                    view.refresh(&pressed, &d, &l);
                    editor::focus_input(); // ribbon buttons steal focus on click
                    Some(Ok(format!("{} ok", c.command)))
                }
                Ok(None) => None,
                Err(e) => Some(Err(e)),
            },
        };
        match outcome {
            Some(Ok(s)) => status.set(s),
            Some(Err(e)) => status.set(format!("{} failed — {e}", c.command)),
            // Nothing answers: say WHY, from the UNAVAILABLE register (honest reasons), or the
            // old generic text for a command nothing knows about.
            None => match ribbon::ops::reason(c.command) {
                Some(r) => status.set(format!("{} (not available — {r})", c.command)),
                None => status.set(format!("{} (not an engine op yet)", c.command)),
            },
        }
    });

    view! {
        // data-wo-user: the boot's WOPI identity as a DOM attribute (CE-IDENTITY) —
        // the browser gate may read it instead of `woProbe('user')`.
        <div class="app" data-wo-user=current_user()>
        <div id="toolbar">
            <div id="wo-header">
                <button class="wo-burger" title=FILE_TITLE aria-label=FILE_TITLE
                    on:click=move |_| active.set("file")><i></i><i></i><i></i></button>
                <span class="wo-title">{doc_title()}</span>
                <span class="wo-save" title=SAVED_TITLE></span>
            </div>
            <ribbon::ops::file::Menu ui/>
            <TabBar tabs=visible_tabs active/>
            <section class="panel" role="tabpanel" data-tab=move || active.get()>
                // Key by CONTENT, not by group id: group ids recur across tabs (header-footer on
                // insert AND layout, clipboard/language/view on home AND plugins …). Keying by id
                // alone let the For keep the FIRST tab's mount for the second — visiting Insert >
                // page-break, then Layout, rendered Insert's two header-footer buttons under
                // Layout's ten (edit-header & co. never mounted: HEADERS gate crash). The ids stay
                // shared in the generated spec (word-ribbon.ts is data), so the render layer is
                // where the stale mount gets fixed.
                <For
                    each=move || groups.get()
                    key=|g| {
                        let mut k = String::from(g.id);
                        for c in &g.controls {
                            k.push('|');
                            k.push_str(c.id);
                        }
                        k
                    }
                    children=move |g| view! { <RibbonGroup group=g st/> }
                />
            </section>
        </div>
        // The status bar is a SIBLING of #toolbar: the sweep gate counts the bus-dispatching
        // controls INSIDE #toolbar against its register, and the bar's controls are not ribbon
        // controls. (OO's bar is a sibling of its ribbon too.)
        <ribbon::statusbar::StatusBar ui cmd status/>
        <ribbon::ops::Panels ui/>
        // The canvas host, mounted once the document exists. Its hidden textarea is also the
        // IME bridge (`#ime-bridge` / `#ime-out` — the IME gate's contract).
        <Show when=move || doc.with(|d| d.is_some())>
            {move || view! { <Editor doc=doc.try_get().flatten().unwrap_or(0) view pressed status cmd/> }}
        </Show>
        </div>
    }
}

thread_local! {
    /// The live ribbon context, so the host page (and the gate) can flip edit mode without
    /// re-mounting. ponytail: one global — fine for a single-document editor.
    static CTX: std::cell::RefCell<Option<RwSignal<RibbonContext>>> = const { std::cell::RefCell::new(None) };
}

/// The live edit mode (`false` = Viewing). The editor's input paths (editor.rs) and the editing
/// engine commands (engine.rs) ask this before they touch the document. No context yet (host
/// tests, before mount) counts as editing.
pub(crate) fn is_edit_mode() -> bool {
    CTX.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|ctx| ctx.try_get())
            .map(|c| c.is_edit_mode)
            .unwrap_or(true)
    })
}

/// Flip edit mode — from Rust (Review > Display Mode) and from the host hook alike.
fn set_edit_mode(on: bool) {
    CTX.with(|c| {
        if let Some(ctx) = c.borrow().as_ref() {
            ctx.update(|c| c.is_edit_mode = on);
        }
    });
}

/// Host hook: flip edit mode. Hides the Insert/Draw/Layout tabs (their `when: ctx.isEditMode`);
/// while off, typing, paste and the editing engine commands are refused.
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woSetEditMode(on: bool) {
    set_edit_mode(on);
}

/// Flip chart selection — from the editor's click gesture (editor.rs, the engine's
/// `select_chart_at`) and from the host hook alike.
pub(crate) fn set_chart_selected(on: bool) {
    CTX.with(|c| {
        if let Some(ctx) = c.borrow().as_ref() {
            // Only a real flip re-renders: every plain text click lands here.
            if ctx.try_get_untracked().map(|c| c.chart_selected) != Some(on) {
                ctx.update(|c| c.chart_selected = on);
            }
        }
    });
}

/// Host hook: flip chart selection (X-CHART-WIRE). Shows the Chart Design tab — the chart's
/// contextual tab (`when: ctx.chartSelected`) — while a chart is selected; hides it again on
/// the deselect (any click that is not on the chart).
#[allow(non_snake_case)]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn woSetChartSelected(on: bool) {
    set_chart_selected(on);
}

/// Lines in a layout JSON document ({pages:[{paragraphs:[{lines:[…]}]}]}) — `woProbe("lines")`.
fn line_count(layout_json: &str) -> Option<usize> {
    let v = serde_json::from_str::<serde_json::Value>(layout_json).ok()?;
    let pages = v.as_array()?; // the app layout is a top-level ARRAY of pages, not {"pages":…}
    Some(pages.iter().fold(0, |n, p| {
        n + p["paragraphs"].as_array().map_or(0, |ps| {
            ps.iter()
                .fold(0, |m, q| m + q["lines"].as_array().map_or(0, |l| l.len()))
        })
    }))
}

thread_local! {
    /// The line count of the layout the app itself rendered at open time (`woProbe("lines")`).
    /// Re-running `layout_document` here would clobber the engine's edited-layout cache.
    static BOOT_LAYOUT: std::cell::RefCell<String> =
        std::cell::RefCell::new("lines: no layout".to_string());
}

thread_local! {
    /// The document fetched before the app mounts — the `?doc=<url>` raw bytes or the
    /// `?doc_id=<id>` docserver document — plus the status-line note for when that fetch
    /// failed and the blank document was opened instead.
    static BOOT: std::cell::RefCell<BootDoc> = BootDoc::new().into();
}

#[derive(Clone)]
struct BootDoc {
    bytes: Option<Vec<u8>>,
    note: Option<String>,
}

impl BootDoc {
    fn new() -> Self {
        Self {
            bytes: None,
            note: None,
        }
    }
}

/// `GET url` → bytes. Plain web-sys so the crate stays ONE wasm module (no JS glue).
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

/// `?name=value` from a query string, percent-decoded, without js-sys types (str-sized locals).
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

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    // Gate hook on window (the trunk loader is an inline module, not importable from a probe).
    // Gate hooks on window: the trunk loader is an inline module a probe cannot import.
    if let Some(w) = web_sys::window() {
        let _ = js_sys::Reflect::set(
            &w,
            &"woProbeBold".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(bool) -> String>::new(woProbeBold)
                .into_js_value(),
        );
        let _ = js_sys::Reflect::set(
            &w,
            &"woProbe".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(String) -> String>::new(woProbe)
                .into_js_value(),
        );
        let _ = js_sys::Reflect::set(
            &w,
            &"woSetEditMode".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(bool)>::new(woSetEditMode).into_js_value(),
        );
        let _ = js_sys::Reflect::set(
            &w,
            &"woSetChartSelected".into(),
            &wasm_bindgen::closure::Closure::<dyn Fn(bool)>::new(woSetChartSelected)
                .into_js_value(),
        );
    }
    // The document to boot: `?doc=<url>` raw bytes first (the static-serve gates' contract,
    // unchanged), else `?doc_id=<id>` — the DOCserver document, fetched via the docclient.
    // A failed fetch is not fatal — the app mounts with the blank document and says so.
    let search = web_sys::window()
        .and_then(|w| w.location().search().ok());
    let doc_url = search.as_deref().and_then(|q| param(q, "doc"));
    // `?doc` wins when both are present (back-compat: raw bytes beat the docserver id).
    let doc_id = if doc_url.is_some() {
        None
    } else {
        search.as_deref().and_then(|q| param(q, "doc_id"))
    };
    // CE-IDENTITY: a WOPI boot (the minted `wopi_` doc_id or the legacy
    // token/file_id pass-through) resolves the user identity from the
    // docserver BEFORE mount; a plain boot never fetches identity (no
    // network) and keeps the default "Demo User".
    let wopi_boot = search.as_deref().map(wopi_from_query).unwrap_or(false);
    let mount = || leptos::mount::mount_to_body(App);
    match doc_url {
        Some(u) => wasm_bindgen_futures::spawn_local(async move {
            let boot = match fetch_doc(&u).await {
                Ok(bytes) => BootDoc {
                    bytes: Some(bytes),
                    note: None,
                },
                Err(e) => BootDoc {
                    bytes: None,
                    note: Some(format!("doc fetch failed — {e}")),
                },
            };
            BOOT.with(|b| *b.borrow_mut() = boot);
            mount();
        }),
        None => match doc_id {
            Some(id) => wasm_bindgen_futures::spawn_local(async move {
                // `?doc_id=<id>`: the wasm editor as a real docserver client — the document's
                // bytes come from GET /api/documents/{id}/contents (docclient), and the id is
                // remembered so saveFile PUTs back to the same document. Same BootDoc path and
                // the same non-fatal note as `?doc`: a failed load mounts the blank document
                // and says so — the editor never dies on a missing backend.
                let base = ribbon::ops::docclient::base_url();
                let boot = match ribbon::ops::docclient::load_contents(&base, &id).await {
                    Ok(bytes) => {
                        ribbon::ops::file::set_doc_session(&id);
                        BootDoc {
                            bytes: Some(bytes),
                            note: None,
                        }
                    }
                    Err(e) => BootDoc {
                        bytes: None,
                        note: Some(format!("doc load failed — {e}")),
                    },
                };
                BOOT.with(|b| *b.borrow_mut() = boot);
                // CE-IDENTITY: the WOPI boot's user, read before the ribbon
                // mounts so the first render already carries the presence
                // name. Any failure keeps "Demo User" — never fatal, the
                // editor boots regardless of what the identity call does.
                if wopi_boot {
                    let url = format!(
                        "{}/api/documents/{id}/user",
                        ribbon::ops::docclient::base_url()
                    );
                    if let Ok(bytes) = fetch_doc(&url).await {
                        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                            wo_user.with(|u| *u.borrow_mut() = user_display_name(&v));
                            // CE-CLIENT: the raw user id is the co-edit participant id —
                            // stable across the host's reloads, unique per named user.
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
                    // CE-CLIENT: a WOPI-backed doc joins its co-authoring session
                    // (all best-effort — a failed join leaves the editor solo).
                    ribbon::ops::coedit::maybe_join(&base, &id);
                }
                mount();
            }),
            None => mount(),
        },
    }
}

#[cfg(test)]
mod wopi_tests {
    use super::*;

    /// CR-CONTEXT: the WOPI detection contract — the docserver's WOPI-backed doc session
    /// (`wopi_`-prefixed doc_id, hosting.rs) and the legacy token/file_id pass-through are
    /// WOPI boots; every plain boot (sweep fixtures, docserver docs, bare index.html) is not.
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
        assert!(!wopi_from_query("?doc=tests/fixture/rich-fixture.docx"));
        assert!(!wopi_from_query("?doc_id=doc-abc"));
        assert!(!wopi_from_query("?doc_id=doc-abc&embedded=1"));
    }

    /// CE-IDENTITY: the boot's display name out of the docserver's `/user`
    /// Json — the WOPI host's UserFriendlyName wins, the raw UserId is the
    /// fallback, an anonymous (public link) or unnamed boot is "Demo User".
    /// Every branch, pinned pure.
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

    /// CE-IDENTITY: the accessor's default on a plain boot — no network was
    /// made, nothing was fetched, and the presence name is still a usable
    /// string ("Demo User"). This is what CE-PRESENCE binds to.
    #[test]
    fn current_user_defaults_to_the_demo_user() {
        assert_eq!(current_user(), "Demo User");
    }
}

//! File (`ribbon::ops`): openFile, saveFile, saveFileDocx, textFromFile.
//!
//! layer-3a File menu (Open / Save through `Doc::open` / the engine's ODT +
//! DOCX serializers) plus textFromFile: a hidden `<input type="file" accept=".txt">`
//! picker whose picked file is read as text (FileReader) and inserted at the caret
//! through the insert-text path. Headless callers (tests, the port sweep) bypass the
//! dialog: queue the file text with [`inject_text`] or set `window.__WO_TEXT_FROM_FILE__`
//! (string or `() => text`) — both are drained one-shot.
//! engine helpers `dump_model` and `serialize_document` are already wired in `engine.rs`.
use super::Ui;
use super::docclient;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{closure::Closure, JsCast, JsValue};

/// The command names this module answers (the `Some` cases of [`exec`]).
/// `saveFile` is the CANONICAL save (ODT — the standard format);
/// `saveFileDocx` is the DOCX alternative export.
pub const OWNED: &[&str] = &["openFile", "saveFile", "saveFileDocx", "textFromFile"];

/// Execute a file command. `openFile` creates a fresh docserver document
/// (`docclient::new_document`), boots its bytes via `Doc::open` and remembers the id in the
/// session store — falling back to the embedded BLANK_DOCX when no docserver answers
/// (standalone). `saveFile` writes the current model to ODT bytes (the canonical save
/// format) via the engine's `serialize_document_to_odt` and, when a docserver session is
/// known, PUTs them with `docclient::save_contents` (standalone: local only).
/// `saveFileDocx` is the same flow over `Doc::to_docx` — the DOCX alternative export.
/// `textFromFile` inserts the picked text file at the caret — a hidden browser
/// `<input type="file">`, or the injected-text seam under headless tests.
pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "openFile" => open_file(ui),
        "saveFile" => {
            // ODT is the standard document format: the canonical save
            // serializes the current model through the engine's ODT save path
            // (`DocxBody -> OdfDocument -> ODT`), and the docserver PUT, when
            // there is a session, rides on exactly these bytes.
            match doc_to_odt(ui) {
                Ok(bytes) if bytes.is_empty() => {
                    Err("serialization produced no bytes".to_string())
                }
                Ok(bytes) => save_file(ui, &bytes),
                Err(e) => Err(format!("serialize failed — {}", e)),
            }
        }
        "saveFileDocx" => {
            // DOCX stays available as the ALTERNATIVE export (Download-As);
            // to_docx itself is unchanged.
            match ui.doc().to_docx() {
                Ok(bytes) if bytes.is_empty() => {
                    Err("serialization produced no bytes".to_string())
                }
                Ok(bytes) => save_file(ui, &bytes),
                Err(e) => Err(format!("serialize failed — {}", e)),
            }
        }
        "textFromFile" => text_from_file(ui),
        _ => Err(format!(
            "internal: {} is owned but not dispatched",
            cmd.command
        )),
    })
}

/// The current document as ODT bytes — the canonical save format. The engine's
/// `serialize_document_to_odt` bridges the edited `DocxBody` to an
/// `OdfDocument` and emits a real ODT package (mimetype, content.xml,
/// meta.xml, manifest); `Doc::to_docx` stays the untouched DOCX alternative.
fn doc_to_odt(ui: &Ui) -> Result<Vec<u8>, String> {
    wo_renderer_wasm::serialize_document_to_odt(ui.doc().handle())
}

/// True when the bytes are an ODF package (a ZIP whose spec-mandated first
/// entry `mimetype` carries an opendocument.text type — mirrors wo-odf's
/// `is_odf_file`, without a wo-odf dependency here). The OPEN path sniffs so
/// an ODT-saved document re-opens as ODT.
fn is_odt_bytes(data: &[u8]) -> bool {
    data.len() > 38
        && data[0] == 0x50
        && data[1] == 0x4B
        && data[..data.len().min(300)]
            .windows(8)
            .any(|w| w == b"mimetype")
        && data[..data.len().min(300)]
            .windows(12)
            .any(|w| w == b"opendocument")
}

/// Open document bytes through the right engine arm: ODT (the standard
/// format, sniffed from the package) or DOCX (the alternative). Like
/// `open_document`'s `Doc::open` flow, this is a throwaway VALIDATION open —
/// the engine model is released before returning (the app edits ONE document
/// per session; openFile just proves the bytes parse and records the id).
fn open_doc_bytes(bytes: &[u8]) -> Result<(), String> {
    if is_odt_bytes(bytes) {
        let handle = wo_renderer_wasm::create_document(bytes, "odt")?;
        let _ = wo_renderer_wasm::release_document(handle);
        return Ok(());
    }
    crate::ribbon::engine::Doc::open(bytes).map(|_| ())
}

// ── the docserver session: which docserver document this editor edits ───────────────────────

thread_local! {
    /// The docserver document this editor session edits. Set by openFile's fresh docserver
    /// document and by the `?doc_id=` boot in `lib.rs`; the editor opens ONE document per app
    /// (the same shape as the BLANK_DOCX global), so a single id — not a map — is the store.
    /// Empty = standalone: the editor keeps working fully locally (static-serve gates, unit
    /// tests, a plain static editor) and saves stay local.
    static DOC_SESSION: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Remember the docserver document id this editor edits (`?doc_id=` boot in `lib.rs`, or
/// openFile's fresh docserver document). The next saveFile PUTs the bytes there.
pub fn set_doc_session(id: &str) {
    DOC_SESSION.with(|s| *s.borrow_mut() = Some(id.to_string()));
}

/// Forget the session — back to standalone (the next save stays local).
pub fn clear_doc_session() {
    DOC_SESSION.with(|s| *s.borrow_mut() = None);
}

/// The docserver document id of this session, if any.
pub fn doc_session() -> Option<String> {
    DOC_SESSION.with(|s| s.borrow().clone())
}

// ── the three docserver verbs, behind one host-test seam ────────────────────────────────────
//
// The real calls go straight to `docclient`. Under `#[cfg(test)]` a per-thread stand-in can
// answer first: docclient's own mock seam is private to its module (and that file is not this
// task's to edit), so the stand-in lives here — same pattern, one level up: canned answers per
// verb, the test's closures capture what was asked.

#[cfg(test)]
struct ClientStandin {
    new_document: Box<dyn Fn() -> Result<String, String>>,
    load_contents: Box<dyn Fn(&str) -> Result<Vec<u8>, String>>,
    save_contents: Box<dyn Fn(&str, &[u8]) -> Result<(), String>>,
}

#[cfg(test)]
thread_local! {
    static CLIENT_STANDIN: RefCell<Option<ClientStandin>> = const { RefCell::new(None) };
}

/// Stand the client stand-in in for the docserver on this test thread.
#[cfg(test)]
fn stand_in_for_the_client(s: ClientStandin) {
    CLIENT_STANDIN.with(|c| *c.borrow_mut() = Some(s));
}

/// Take the stand-in back out (tests run one per thread; explicit anyway).
#[cfg(test)]
fn drop_the_client_standin() {
    CLIENT_STANDIN.with(|c| *c.borrow_mut() = None);
}

/// `docclient::new_document`: POST a fresh docserver document → its id.
async fn create_doc(base: &str) -> Result<String, String> {
    #[cfg(test)]
    {
        let canned =
            CLIENT_STANDIN.with(|c| c.borrow().as_ref().map(|s| (s.new_document)()));
        if let Some(out) = canned {
            return out;
        }
    }
    docclient::new_document(base).await
}

/// `docclient::load_contents`: GET the document's raw docx bytes.
async fn fetch_doc_bytes(base: &str, id: &str) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    {
        let canned =
            CLIENT_STANDIN.with(|c| c.borrow().as_ref().map(|s| (s.load_contents)(id)));
        if let Some(out) = canned {
            return out;
        }
    }
    docclient::load_contents(base, id).await
}

/// `docclient::save_contents`: PUT the serialized docx bytes to the session document.
async fn put_doc_bytes(base: &str, id: &str, bytes: &[u8]) -> Result<(), String> {
    #[cfg(test)]
    {
        let owned = bytes.to_vec();
        let canned = CLIENT_STANDIN
            .with(|c| c.borrow().as_ref().map(|s| (s.save_contents)(id, &owned)));
        if let Some(out) = canned {
            return out;
        }
    }
    docclient::save_contents(base, id, bytes).await
}

// ── openFile / saveFile: the docserver-backed paths with the local fallback intact ──────────

/// openFile: a FRESH docserver document (`POST /api/documents/new`), its bytes booted through
/// `Doc::open`, its id remembered in the session store — the docserver-backed replacement of
/// the old BLANK_DOCX open. Without a reachable docserver (static-serve gates, unit tests, a
/// plain static editor) it falls back to the embedded blank document — the old local path,
/// byte-for-byte the same status, so standalone never regresses.
fn open_file(ui: &Ui) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        // The docserver round-trip cannot block the wasm main thread: it runs spawned and
        // lands on the status line when done. exec answers with the fallback's own string —
        // what a static-served editor ends up with anyway, so the sweep and the file gate see
        // one stable `ok` status either way.
        let status = ui.status;
        wasm_bindgen_futures::spawn_local(async move {
            let landed = open_document()
                .await
                .unwrap_or_else(|e| format!("openFile failed — {e}"));
            status.set(landed);
        });
        Ok("openFile ok".to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ui;
        // Host (`cargo test`): the client futures are ready on the FIRST poll (the stand-in
        // answers, or the host twin honestly refuses — nothing parks), so a bare poll is a
        // faithful executor and the outcome is the return value, no async runtime needed.
        first_poll(open_document())
    }
}

/// The async half of openFile: docserver-first, local fallback. Only a document the engine
/// cannot even parse is an Err — an unreachable docserver is standalone mode, not an error.
async fn open_document() -> Result<String, String> {
    let base = docclient::base_url();
    if let Ok(id) = create_doc(&base).await {
        if let Ok(bytes) = fetch_doc_bytes(&base, &id).await {
            // Sniffed open: the canonical save stores ODT, legacy/alternative
            // documents are DOCX — each re-opens through its own engine arm.
            return match open_doc_bytes(&bytes) {
                Ok(()) => {
                    set_doc_session(&id);
                    Ok(format!("openFile ok (docserver {id})"))
                }
                Err(e) => Err(format!("open failed — {e}")),
            };
        }
    }
    // Standalone: no docserver answered — the old local open, old status. Any stale session
    // dies with it: saves must not PUT to a document this editor no longer shows.
    clear_doc_session();
    match open_doc_bytes(crate::BLANK_DOCX) {
        Ok(()) => Ok("openFile ok".to_string()),
        Err(e) => Err(format!("open failed — {e}")),
    }
}

/// saveFile's persistence half. With a docserver session: PUT the serialized bytes to the
/// session document and say so. Without one: standalone — local save, old-world status (the
/// static-serve gates and unit tests run exactly here, without any docserver).
fn save_file(ui: &Ui, bytes: &[u8]) -> Result<String, String> {
    let Some(id) = doc_session() else {
        return Ok("saveFile ok (local — no docserver session)".to_string());
    };
    let base = docclient::base_url();
    let bytes = bytes.to_vec();
    #[cfg(target_arch = "wasm32")]
    {
        let status = ui.status;
        wasm_bindgen_futures::spawn_local(async move {
            let landed = match put_doc_bytes(&base, &id, &bytes).await {
                Ok(()) => "saveFile ok (saved to docserver)".to_string(),
                Err(e) => format!("saveFile failed — docserver refused the save — {e}"),
            };
            status.set(landed);
        });
        // The ack while the PUT is in flight (classified `ok`, as the landed result is). The
        // static-served editor never gets here — no session, no PUT, the answer above is final.
        Ok("saveFile ok (saving to the docserver…)".to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ui;
        first_poll(put_doc_bytes(&base, &id, &bytes))
            .map(|()| "saveFile ok (saved to docserver)".to_string())
            .map_err(|e| format!("docserver refused the save — {e}"))
    }
}

/// Drive a docserver future to completion on a thread with no async runtime. The docclient
/// futures are ready on the first poll (stand-in or honest host refusal — nothing parks), so
/// a bare poll is the whole executor, the same trick as `docclient`'s own tests.
#[cfg(not(target_arch = "wasm32"))]
fn first_poll<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    loop {
        if let std::task::Poll::Ready(out) = f.as_mut().poll(&mut cx) {
            return out;
        }
        panic!("docserver futures must not park on the host");
    }
}

// ── textFromFile: picked text file → insert at the caret ────────────────────────────────────

thread_local! {
    /// Headless queue of "picked" file texts (one entry = one picked file). Per-thread, so
    /// parallel `cargo test` threads never see each other's injections.
    static INJECTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Headless seam: queue a picked file's text. `textFromFile` drains the queue oldest-first
/// before touching the browser, so host tests drive the op without a real
/// `<input type="file">` click (under wasm32 the seam is `__WO_TEXT_FROM_FILE__` instead).
#[cfg(not(target_arch = "wasm32"))]
pub fn inject_text(text: &str) {
    INJECTED.with(|q| q.borrow_mut().push(text.to_string()));
}

/// The next injected file text, if any (one-shot — a queue entry IS one picked file).
fn take_injected() -> Option<String> {
    INJECTED.with(|q| {
        let mut q = q.borrow_mut();
        (!q.is_empty()).then(|| q.remove(0))
    })
}

/// The whole textFromFile flow: injected text (test seam) → `window.__WO_TEXT_FROM_FILE__`
/// (sweep seam, wasm) → the real hidden-input picker (wasm). On the bare host there is no
/// file source at all — that is an honest error, never a fake success.
fn text_from_file(ui: &Ui) -> Result<String, String> {
    if let Some(text) = take_injected() {
        return insert_picked(ui, &text);
    }
    source_or_picker(ui)
}

/// wasm: the `__WO_TEXT_FROM_FILE__` hook beats the picker (one-shot: the sweep sets it,
/// drives the op once, and the next click opens the real dialog again).
#[cfg(target_arch = "wasm32")]
fn source_or_picker(ui: &Ui) -> Result<String, String> {
    if let Some(text) = take_hook() {
        return insert_picked(ui, &text);
    }
    open_picker(ui)
}

/// Host twin of [`source_or_picker`]: no window, no dialog — say so instead of pretending.
#[cfg(not(target_arch = "wasm32"))]
fn source_or_picker(_ui: &Ui) -> Result<String, String> {
    Err(
        "no text file injected for text-from-file (the host has no picker — \
         ribbon::ops::file::inject_text supplies one)"
            .to_string(),
    )
}

/// Insert one file's text through the shared insert-text path.
fn insert_picked(ui: &Ui, text: &str) -> Result<String, String> {
    let chars = text.chars().count();
    super::insert_text::insert(ui, text)
        .map(|()| format!("textFromFile ok ({chars} chars inserted from the file)"))
}

/// `window.__WO_TEXT_FROM_FILE__` as text: either a string or a `() => text` thunk (the sweep
/// may build the text lazily). Drained one-shot: the property is deleted after the read so the
/// next click opens the real picker again.
#[cfg(target_arch = "wasm32")]
fn take_hook() -> Option<String> {
    let window = web_sys::window()?;
    let key = JsValue::from("__WO_TEXT_FROM_FILE__");
    let hook = js_sys::Reflect::get(&window, &key).ok()?;
    let text = if hook.is_string() {
        hook.as_string()
    } else if let Ok(f) = hook.dyn_into::<js_sys::Function>() {
        f.call0(&window).ok()?.as_string()
    } else {
        None
    }?;
    let _ = js_sys::Reflect::delete_property(&window, &key);
    Some(text)
}

/// The real browser flow: append a hidden `<input type="file" accept=".txt,text/plain">`,
/// click it (opens the OS open-dialog), and on `change` read the chosen file as text through a
/// `FileReader`, then insert at the caret. This crate's web-sys feature set has no
/// FileList/File/FileReader types, so those three are reached dynamically via `js_sys`
/// (plain property access on the JS objects).
#[cfg(target_arch = "wasm32")]
fn open_picker(ui: &Ui) -> Result<String, String> {
    let ui = *ui; // owned copy for the `'static` listener closures
    let doc = web_sys::window()
        .ok_or("no window")?
        .document()
        .ok_or("no document")?;
    let input: web_sys::HtmlInputElement = doc
        .create_element("input")
        .map_err(|e| format!("textFromFile input: {e:?}"))?
        .dyn_into()
        .map_err(|e| format!("textFromFile input cast: {e:?}"))?;
    input.set_type("file");
    input.set_accept(".txt,text/plain,.md,.csv");
    let _ = input.set_attribute("style", "display:none");
    let on_change = Closure::wrap(Box::new(move |e: web_sys::Event| {
        let Some(input) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        let file = js_sys::Reflect::get(&input, &JsValue::from("files"))
            .ok()
            .and_then(|files| js_sys::Reflect::get(&files, &JsValue::from(0u32)).ok())
            .filter(|f| !f.is_undefined() && !f.is_null());
        if let Some(file) = file {
            read_file(&ui, &file);
        } else {
            ui.status
                .set("textFromFile: the dialog closed without a file".into());
        }
        // One-shot picker: take the input out of the DOM (its listener dies with it).
        if let Some(parent) = input.parent_node() {
            let _ = parent.remove_child(&input);
        }
    }) as Box<dyn FnMut(web_sys::Event)>);
    input
        .add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref())
        .map_err(|e| format!("textFromFile listener: {e:?}"))?;
    on_change.forget();
    doc.body()
        .ok_or("no body")?
        .append_child(&input)
        .map_err(|e| format!("textFromFile append: {e:?}"))?;
    input.click(); // opens the OS open-dialog
    Ok("textFromFile: pick a text file".into())
}

/// Read one picked `File` as text (`FileReader.readAsText`) and insert it at the caret in the
/// `onload` callback — the status reports what happened either way.
#[cfg(target_arch = "wasm32")]
fn read_file(ui: &Ui, file: &JsValue) {
    let reader =
        match js_sys::Function::new_no_args("return new FileReader();").call0(&js_sys::global()) {
            Ok(r) => r,
            Err(e) => {
                ui.status
                    .set(format!("textFromFile failed — FileReader: {e:?}"));
                return;
            }
        };
    let ui = *ui;
    let reader_in = reader.clone(); // the closure outlives this fn — it owns its reader view
    let on_load = Closure::wrap(Box::new(move || {
        let status = match js_sys::Reflect::get(&reader_in, &JsValue::from("result"))
            .ok()
            .and_then(|r| r.as_string())
        {
            Some(text) => super::insert_text::insert(&ui, &text)
                .map(|()| {
                    format!(
                        "textFromFile ok ({} chars inserted from the file)",
                        text.chars().count()
                    )
                })
                .unwrap_or_else(|e| format!("textFromFile failed — {e}")),
            None => "textFromFile failed — the file did not read as text".to_string(),
        };
        ui.status.set(status);
    }) as Box<dyn FnMut()>);
    let load_fn = on_load.as_ref();
    let _ = js_sys::Reflect::set(&reader, &JsValue::from("onload"), load_fn);
    if let Ok(read_as_text) = js_sys::Reflect::get(&reader, &JsValue::from("readAsText"))
        .and_then(|f| f.dyn_into::<js_sys::Function>())
    {
        let _ = read_as_text.call1(&reader, file);
    }
    on_load.forget();
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-file"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn ui() -> Ui {
        // The owning `Doc` releases its engine document on drop — it must outlive the `Ui`.
        let d = Box::leak(Box::new(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open"),
        ));
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }

    #[test]
    fn open_file_returns_ok() {
        let ui = ui();
        let cmd = Cmd {
            id: "open-file",
            command: "openFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "openFile ok");
    }

    #[test]
    fn save_file_returns_ok() {
        let ui = ui();
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        // No docserver session on the test thread: standalone — local save, old-world `ok`.
        assert_eq!(
            result.unwrap(),
            "saveFile ok (local — no docserver session)"
        );
    }

    #[test]
    fn text_from_file_inserts_the_injected_text_at_the_caret() {
        let ui = ui();
        ui.doc().insert_text("hello ").expect("seed text");
        inject_text("from a file");
        let cmd = Cmd {
            id: "text-from-file",
            command: "textFromFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(
            matches!(&result, Ok(s) if s.contains("textFromFile ok")),
            "real insert, not a refusal: {result:?}"
        );
        ui.doc().key("a", true, false).expect("ctrl+a");
        let selected = ui.doc().selected_text();
        assert!(
            selected.contains("hello from a file"),
            "the file text landed at the caret, got {selected:?}"
        );
    }

    #[test]
    fn the_injection_is_one_shot() {
        let ui = ui();
        inject_text("once");
        let cmd = Cmd {
            id: "text-from-file",
            command: "textFromFile",
            value: None,
        };
        assert!(exec(&cmd, &ui).unwrap().is_ok());
        let second = exec(&cmd, &ui).unwrap();
        assert!(
            second.is_err(),
            "the queue drained — no fake second insert: {second:?}"
        );
    }

    #[test]
    fn text_from_file_without_a_source_refuses_honestly_on_the_host() {
        let ui = ui();
        let cmd = Cmd {
            id: "text-from-file",
            command: "textFromFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        let err = result.unwrap_err();
        assert!(!err.starts_with("textFromFile"));
        assert!(!err.contains(" ok "));
        assert!(
            err.contains("no text file injected") && err.contains("inject_text"),
            "the honest host error names the missing source and the seam: {err}"
        );
    }

    #[test]
    fn save_file_without_a_session_stays_local_with_the_standalone_status() {
        // Standalone (no docserver session): the old local save, the standalone status —
        // and no docserver call at all.
        clear_doc_session();
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(|| panic!("no session → saveFile must not create a document")),
            load_contents: Box::new(|_| panic!("no session → saveFile must not load")),
            save_contents: Box::new(|_, _| panic!("no session → saveFile must not PUT")),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_ok());
        assert_eq!(
            result.unwrap(),
            "saveFile ok (local — no docserver session)"
        );
        drop_the_client_standin();
    }

    #[test]
    fn the_docserver_session_store_remembers_and_forgets() {
        clear_doc_session();
        assert_eq!(doc_session(), None, "a fresh test thread starts standalone");
        set_doc_session("doc-abc");
        assert_eq!(doc_session().as_deref(), Some("doc-abc"));
        clear_doc_session();
        assert_eq!(doc_session(), None);
    }

    #[test]
    fn open_file_creates_a_docserver_document_and_records_its_id() {
        clear_doc_session();
        let created = Rc::new(RefCell::new(false));
        let created2 = created.clone();
        let put = Rc::new(RefCell::new(None::<(String, Vec<u8>)>));
        let put2 = put.clone();
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(move || {
                *created2.borrow_mut() = true;
                Ok("doc-123".to_string())
            }),
            load_contents: Box::new(|id| {
                assert_eq!(id, "doc-123", "the bytes boot for the id new_document returned");
                // The engine really parses what it boots — the stand-in serves real docx bytes.
                Ok(crate::BLANK_DOCX.to_vec())
            }),
            save_contents: Box::new(move |id, bytes| {
                *put2.borrow_mut() = Some((id.to_string(), bytes.to_vec()));
                Ok(())
            }),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "open-file",
            command: "openFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(
            result.unwrap(),
            "openFile ok (docserver doc-123)",
            "the docserver open names the document it booted"
        );
        assert!(*created.borrow(), "a fresh docserver document was created");
        assert_eq!(
            doc_session().as_deref(),
            Some("doc-123"),
            "openFile remembers the docserver id in the session store"
        );

        // The next save rides the session (the stand-in stays in — that IS the docserver):
        // the PUT carries the session id and the bytes the engine serialized from this very
        // document.
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(result.unwrap(), "saveFile ok (saved to docserver)");
        let (id, bytes) = put.borrow().clone().expect("saveFile PUT the bytes");
        assert_eq!(id, "doc-123", "the PUT goes to the session document");
        assert!(
            !bytes.is_empty(),
            "the PUT carries the serialized docx bytes"
        );
        drop_the_client_standin();
        clear_doc_session();
    }

    #[test]
    fn save_file_puts_the_serialized_bytes_to_the_docserver() {
        set_doc_session("boot-doc-7");
        let seen = Rc::new(RefCell::new(None::<(String, Vec<u8>)>));
        let seen2 = seen.clone();
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(|| panic!("saveFile must not create a document")),
            load_contents: Box::new(|_| panic!("saveFile must not load")),
            save_contents: Box::new(move |id, bytes| {
                *seen2.borrow_mut() = Some((id.to_string(), bytes.to_vec()));
                Ok(())
            }),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(result.unwrap(), "saveFile ok (saved to docserver)");
        let (id, bytes) = seen.borrow().clone().expect("the PUT happened");
        assert_eq!(id, "boot-doc-7", "the PUT goes to the session document");
        assert!(!bytes.is_empty(), "the PUT carries the serialized bytes");
        drop_the_client_standin();
        clear_doc_session();
    }

    #[test]
    fn save_file_puts_odt_bytes_the_canonical_format() {
        // The CANONICAL save is ODT (the standard format): with a session, the
        // PUT carries an ODF package — sniffed the same way wo-odf re-opens it
        // (ZIP whose first entry is the mimetype with an opendocument type).
        set_doc_session("odt-save-doc");
        let seen = Rc::new(RefCell::new(None::<Vec<u8>>));
        let seen2 = seen.clone();
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(|| panic!("saveFile must not create a document")),
            load_contents: Box::new(|_| panic!("saveFile must not load")),
            save_contents: Box::new(move |_id, bytes| {
                *seen2.borrow_mut() = Some(bytes.to_vec());
                Ok(())
            }),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(result.unwrap(), "saveFile ok (saved to docserver)");
        let bytes = seen.borrow().clone().expect("the PUT happened");
        assert!(is_odt_bytes(&bytes), "saveFile PUTs ODT bytes");
        drop_the_client_standin();
        clear_doc_session();
    }

    #[test]
    fn save_file_docx_is_the_untouched_alternative_export() {
        // Download-As / export still offers DOCX: the same flow over to_docx,
        // whose bytes are a DOCX package (no ODF mimetype entry).
        set_doc_session("docx-alt-doc");
        let seen = Rc::new(RefCell::new(None::<Vec<u8>>));
        let seen2 = seen.clone();
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(|| panic!("saveFileDocx must not create a document")),
            load_contents: Box::new(|_| panic!("saveFileDocx must not load")),
            save_contents: Box::new(move |_id, bytes| {
                *seen2.borrow_mut() = Some(bytes.to_vec());
                Ok(())
            }),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "save-docx",
            command: "saveFileDocx",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(result.unwrap(), "saveFile ok (saved to docserver)");
        let bytes = seen.borrow().clone().expect("the PUT happened");
        assert!(!bytes.is_empty() && !is_odt_bytes(&bytes), "DOCX alternative bytes");
        drop_the_client_standin();
        clear_doc_session();
    }

    #[test]
    fn the_odt_sniff_tells_the_formats_apart() {
        // ODF spec: mimetype is the FIRST entry, uncompressed — so an ODT
        // package shows both markers in its first bytes; a DOCX (which starts
        // with [Content_Types].xml) shows neither.
        let odt = wo_renderer_wasm::serialize_document_to_odt(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX)
                .expect("open")
                .handle(),
        )
        .expect("to_odt");
        assert!(is_odt_bytes(&odt), "the ODT package sniffs as ODT");
        assert!(!is_odt_bytes(crate::BLANK_DOCX), "the DOCX blank is not ODT");
        assert!(!is_odt_bytes(b"<p>not a zip at all</p>"));
    }

    #[test]
    fn open_file_boots_odt_bytes_through_the_odt_arm() {
        // An ODT-saved docserver document re-opens: the sniffed open routes
        // ODT bytes through the engine's odt arm (create_document "odt").
        clear_doc_session();
        let odt = wo_renderer_wasm::serialize_document_to_odt(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX)
                .expect("open")
                .handle(),
        )
        .expect("to_odt");
        let created = Rc::new(RefCell::new(false));
        let created2 = created.clone();
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(move || {
                *created2.borrow_mut() = true;
                Ok("doc-odt-9".to_string())
            }),
            load_contents: Box::new(move |id| {
                assert_eq!(id, "doc-odt-9");
                Ok(odt.clone())
            }),
            save_contents: Box::new(|_, _| panic!("openFile must not PUT")),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "open-odt",
            command: "openFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(
            result.unwrap(),
            "openFile ok (docserver doc-odt-9)",
            "ODT bytes open through the odt arm, not a parse failure"
        );
        assert_eq!(doc_session().as_deref(), Some("doc-odt-9"));
        drop_the_client_standin();
        clear_doc_session();
    }

    #[test]
    fn open_file_without_a_docserver_stays_the_local_blank_open() {
        // No stand-in: the real docclient runs and the host twin honestly refuses (cargo test
        // has no browser) — exactly what a static-served editor sees against a docserver-less
        // origin. Standalone must keep the old status and never fake a session.
        clear_doc_session();
        let ui = ui();
        let cmd = Cmd {
            id: "open-file",
            command: "openFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert_eq!(result.unwrap(), "openFile ok");
        assert_eq!(doc_session(), None, "no docserver — no session");
    }

    #[test]
    fn a_refused_save_is_an_honest_err_not_a_fake_ok() {
        set_doc_session("locked-doc");
        stand_in_for_the_client(ClientStandin {
            new_document: Box::new(|| panic!("saveFile must not create a document")),
            load_contents: Box::new(|_| panic!("saveFile must not load")),
            save_contents: Box::new(|_, _| Err("409".to_string())),
        });
        let ui = ui();
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        let err = result.unwrap_err();
        assert!(
            err.contains("docserver") && err.contains("409"),
            "the refusal names the docserver and the status: {err}"
        );
        drop_the_client_standin();
        clear_doc_session();
    }

    #[test]
    fn owns_only_its_commands() {
        assert!(OWNED.contains(&"openFile"));
        assert!(OWNED.contains(&"saveFile"));
        assert!(OWNED.contains(&"textFromFile"));
        assert!(!OWNED.contains(&"bold"));
        assert!(!OWNED.contains(&"open"));
    }
}

/// The File menu (layer 3a): renders Open and Save buttons that call `openFile` and `saveFile`
/// via the ribbon command pipeline.
#[component]
pub fn Menu(ui: Ui) -> impl IntoView {
    // Handler for Save button click - use Copy trait to capture ui
    let ui_copy = ui;
    let on_save = move |_| {
        let cmd = Cmd {
            id: "save-file",
            command: "saveFile",
            value: None,
        };
        match super::exec(&cmd, &ui_copy) {
            Some(Ok(status)) => ui_copy.status.set(status),
            Some(Err(e)) => ui_copy.status.set(format!("saveFile failed — {}", e)),
            None => ui_copy.status.set("saveFile not handled".to_string()),
        }
    };

    // Handler for Open button click - use Copy trait to capture ui
    let ui_copy = ui;
    let on_open = move |_| {
        let cmd = Cmd {
            id: "open-file",
            command: "openFile",
            value: None,
        };
        match super::exec(&cmd, &ui_copy) {
            Some(Ok(status)) => ui_copy.status.set(status),
            Some(Err(e)) => ui_copy.status.set(format!("openFile failed — {}", e)),
            None => ui_copy.status.set("openFile not handled".to_string()),
        }
    };

    view! {
        <div class="file-menu" id="file-menu">
            <button id="open-file" on:click=on_open>"Open"</button>
            <button id="save-file" on:click=on_save>"Save"</button>
        </div>
    }
}

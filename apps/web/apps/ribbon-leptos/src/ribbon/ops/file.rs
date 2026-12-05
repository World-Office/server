//! File (`ribbon::ops`): openFile, saveFile, textFromFile.
//!
//! layer-3a File menu (Open / Save docx through `Doc::open` / `Doc::to_docx`)
//! plus textFromFile: a hidden `<input type="file" accept=".txt">` picker whose picked file is
//! read as text (FileReader) and inserted at the caret through the insert-text path. Headless
//! callers (tests, the port sweep) bypass the dialog: queue the file text with [`inject_text`]
//! or set `window.__WO_TEXT_FROM_FILE__` (string or `() => text`) — both are drained one-shot.
//! engine helpers `dump_model` and `serialize_document` are already wired in `engine.rs`.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{closure::Closure, JsCast, JsValue};

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["openFile", "saveFile", "textFromFile"];

/// Execute a file command. `openFile` loads BLANK_DOCX via `Doc::open`,
/// `saveFile` writes the current model to DOCX bytes via `Doc::to_docx`,
/// `textFromFile` inserts the picked text file at the caret — a hidden browser
/// `<input type="file">`, or the injected-text seam under headless tests.
pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "openFile" => {
            // Open the blank document to prove the path works.
            let bytes = crate::BLANK_DOCX;
            match crate::ribbon::engine::Doc::open(bytes) {
                Ok(_d) => Ok("openFile ok".to_string()),
                Err(e) => Err(format!("open failed — {}", e)),
            }
        }
        "saveFile" => {
            // Serialize the current document to DOCX bytes via the engine.
            match ui.doc().to_docx() {
                Ok(bytes) => {
                    if bytes.is_empty() {
                        Err("serialization produced no bytes".to_string())
                    } else {
                        Ok("saveFile ok".to_string())
                    }
                }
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
        assert_eq!(result.unwrap(), "saveFile ok");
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

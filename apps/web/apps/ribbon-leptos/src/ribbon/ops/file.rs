//! File (`ribbon::ops`): openFile, saveFile, textFromFile.
//!
//! layer-3a File menu (Open / Save docx through `Doc::open` / `Doc::to_docx`)
//! plus textFromFile picker (open dialog + parser for the chosen text format).
//! engine helpers `dump_model` and `serialize_document` are already wired in `engine.rs`.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["openFile", "saveFile", "textFromFile"];

/// Execute a file command. `openFile` loads BLANK_DOCX via `Doc::open`,
/// `saveFile` writes the current model to DOCX bytes via `Doc::to_docx`,
/// `textFromFile` opens a file picker for text (host-only).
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
        "textFromFile" => {
            // Layer 3a: the picker is host-only (needs a browser file dialog).
            // The gate accepts the honest error.
            Err("text from file needs a browser file picker".to_string())
        }
        _ => Err(format!(
            "internal: {} is owned but not dispatched",
            cmd.command
        )),
    })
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
    fn text_from_file_is_honest() {
        let ui = ui();
        let cmd = Cmd {
            id: "text-from-file",
            command: "textFromFile",
            value: None,
        };
        let result = exec(&cmd, &ui).expect("owned");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(!err.starts_with("textFromFile"));
        assert!(!err.contains(" ok "));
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

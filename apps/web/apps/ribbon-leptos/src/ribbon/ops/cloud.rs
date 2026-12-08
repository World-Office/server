//! Cloud (`ribbon::ops`): the WOPI session commands — save, share, download, openHistory.
//!
//! CR-CONTEXT: the Rust port of `packages/editor-common/src/ribbon/specs/cloud-spec.ts`
//! (the Cloud tab's `command:` strings; the tab itself lives in `ribbon::tabbar::cloud_tab`
//! and renders only in a WOPI boot — `RibbonContext::is_wopi`). The module stays honest
//! standalone too: `save`/`download` ride the file module's REAL save/export flows (the
//! docclient PUT happens whenever a `?doc_id=` session is known — which the WOPI hosting
//! redirect always provides, the minted `wopi_<file_id>` doc), while `share`/`openHistory`
//! report what the editor cannot do: sharing and version history belong to the WOPI host
//! (OpenCloud), not the editor — `Err`, never a fake success.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers — exactly the cloud-spec.ts `command:` strings
/// (cloud-save→save, cloud-share→share, cloud-download→download, cloud-history→openHistory).
pub const OWNED: &[&str] = &["save", "share", "download", "openHistory"];

/// Execute a cloud command. `save` delegates to `file::saveFile` (the canonical ODT save +
/// docserver PUT), `download` to `file::saveFileDocx` (the DOCX alternative, handed to a
/// browser download); `share`/`openHistory` have no op — the WOPI host owns them.
pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "save" => super::file::exec(
            &Cmd {
                id: cmd.id,
                command: "saveFile",
                value: None,
            },
            ui,
        )
        .unwrap_or_else(|| Err("internal: saveFile not owned".to_string())),
        "download" => super::file::exec(
            &Cmd {
                id: cmd.id,
                command: "saveFileDocx",
                value: None,
            },
            ui,
        )
        .unwrap_or_else(|| Err("internal: saveFileDocx not owned".to_string())),
        "share" => Err(
            "no share op — sharing belongs to the WOPI host (OpenCloud), not the editor"
                .to_string(),
        ),
        "openHistory" => {
            Err("no version-history op — version history belongs to the WOPI host".to_string())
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
    view! { <div class="ops-panel" id="ops-cloud"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The module owns exactly the cloud-spec.ts commands, no fewer, no more — the Cloud
    /// tab's four controls (tabbar::cloud_tab) dispatch these names.
    #[test]
    fn owns_exactly_the_cloud_spec_commands() {
        assert_eq!(
            OWNED,
            ["save", "share", "download", "openHistory"].as_slice()
        );
    }

    /// Dispatch discipline: nothing outside OWNED (the file module keeps saveFile and
    /// friends), and the host-owned share/history answer HONESTLY — `Some(Err)`, never a
    /// fake success.
    #[test]
    fn answers_nothing_outside_owned_and_is_honest() {
        let ui = test_ui();
        for c in ["bold", "saveFile", "saveFileDocx", "exportDoc"] {
            assert!(
                exec(
                    &Cmd {
                        id: "x",
                        command: c,
                        value: None
                    },
                    &ui
                )
                .is_none(),
                "{c} is not cloud's"
            );
        }
        for c in ["share", "openHistory"] {
            let r = exec(
                &Cmd {
                    id: "x",
                    command: c,
                    value: None,
                },
                &ui,
            )
            .expect("owned");
            assert!(r.is_err(), "{c} has no op — must be Err, never a fake Ok");
        }
    }

    /// A stub `Ui` — exec's own paths only read `OWNED`/delegate; the stub keeps this a
    /// data test (a real document handle is file.rs's test business).
    fn test_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: Default::default(),
            status: RwSignal::new(String::new()),
        }
    }
}

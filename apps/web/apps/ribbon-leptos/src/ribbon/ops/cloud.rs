//! Cloud (`ribbon::ops`): the WOPI session commands — save, share, download, openHistory.
//!
//! CR-COMMANDS: the four commands of `packages/editor-common/src/ribbon/specs/cloud-spec.ts`
//! (the Cloud tab's `command:` strings; the tab itself lives in `ribbon::tabbar::cloud_tab`
//! and renders only in a WOPI boot — `RibbonContext::is_wopi`), each riding what the backend
//! REALLY offers (probed in `core/crates/wo-docserver/src/`):
//! * `save` delegates to `file::saveFile` — the existing doc save path: canonical ODT
//!   serialize, then `PUT /api/documents/{id}/contents` via the docclient when a `?doc_id=`
//!   session is known (the WOPI hosting redirect always provides one — the minted
//!   `wopi_<file_id>` doc).
//! * `download` hands the engine's DOCX bytes to the user as a REAL browser download
//!   (Blob → object URL → anchor click, `file::download_bytes`) — a local copy, not a save:
//!   no docserver PUT.
//! * `openHistory` rides the docserver's REAL snapshot endpoint,
//!   `GET /api/documents/{id}/versions` (`editor_docs::document_versions`, rows newest
//!   first) — honest `Err` without a session (standalone the editor keeps no snapshots),
//!   the same docserver-dependent shape as `exportDoc`.
//! * `share` is an honest `Err`: the docserver exposes no share endpoint, sharing belongs to
//!   the WOPI host (OpenCloud) — its reason lives on the [`super::UNAVAILABLE`] register.
//!   Never a fake success.
use super::docclient;
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

/// The command names this module answers — exactly the cloud-spec.ts `command:` strings
/// (cloud-save→save, cloud-share→share, cloud-download→download, cloud-history→openHistory).
pub const OWNED: &[&str] = &["save", "share", "download", "openHistory"];

/// The mime of the downloaded package: the session document's native DOCX. (The canonical
/// ODT stays `save`'s format; `file::EXPORT_TARGETS` covers the conversion exports.)
const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// Execute a cloud command — OWNED-keyed like every module, honest like every module.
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
        "download" => download(ui),
        "share" => Err(
            "no share op — sharing belongs to the WOPI host (OpenCloud), not the editor"
                .to_string(),
        ),
        "openHistory" => open_history(ui),
        _ => Err(format!(
            "internal: {} is owned but not dispatched",
            cmd.command
        )),
    })
}

/// `download`: a REAL download of the document — the engine's DOCX bytes (the session
/// package's native format) handed to the browser by `file::download_bytes`. No docserver
/// PUT here: a download is the user's local copy, `save` is the persistence path.
fn download(ui: &Ui) -> Result<String, String> {
    match ui.doc().to_docx() {
        Ok(bytes) if bytes.is_empty() => Err("serialization produced no bytes".to_string()),
        Ok(bytes) => super::file::download_bytes("document.docx", DOCX_MIME, &bytes),
        Err(e) => Err(format!("serialize failed — {e}")),
    }
}

/// `openHistory`: the docserver's REAL snapshot history. Without a docserver session there
/// is no history to list (standalone the editor keeps no snapshots) — honest `Err`. With
/// one, the GET runs spawned on wasm (the ack classifies `ok` like `saveFile`'s; the landed
/// sentence names the snapshots) and is first-polled on the host, exactly like `save_file`.
fn open_history(ui: &Ui) -> Result<String, String> {
    let Some(id) = super::file::doc_session() else {
        return Err(
            "no docserver session — version history needs one (standalone the editor keeps no snapshots)"
                .to_string(),
        );
    };
    let base = docclient::base_url();
    #[cfg(target_arch = "wasm32")]
    {
        let status = ui.status;
        wasm_bindgen_futures::spawn_local(async move {
            let landed = match fetch_versions(&base, &id).await {
                Ok(body) => history_line(&body)
                    .unwrap_or_else(|e| format!("openHistory failed — {e}")),
                Err(e) => format!("openHistory failed — {e}"),
            };
            status.set(landed);
        });
        // The ack while the GET is in flight (classified `ok`, as the landed result is on
        // success; the standalone refusal above is the honest Err).
        Ok("openHistory ok (listing the document's snapshots…)".to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ui;
        let body = super::file::first_poll(fetch_versions(&base, &id))?;
        history_line(&body)
    }
}

/// The versions Json → the status-line sentence. `{"versions": [{"ts": …, "size": …}, …]}`
/// newest first (`wo-docserver store::list_versions`). An EMPTY list is still an ok — the
/// endpoint answered honestly; a body that is not that Json is an `Err` (what went wrong
/// goes to the user, never a fake success).
fn history_line(body: &[u8]) -> Result<String, String> {
    let json: serde_json::Value = serde_json::from_slice(body)
        .map_err(|e| format!("the docserver's version list is not Json ({e})"))?;
    let versions = json
        .get("versions")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "the docserver's version Json has no \"versions\" array".to_string())?;
    let Some(newest) = versions.first() else {
        return Ok(
            "openHistory ok — the docserver keeps no snapshots of this document yet".to_string(),
        );
    };
    let ts = newest
        .get("ts")
        .and_then(|t| t.as_i64())
        .unwrap_or_default();
    let size = newest.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
    Ok(format!(
        "openHistory ok — the docserver lists {} snapshots (newest ts {ts}, {size} bytes)",
        versions.len()
    ))
}

/// `GET {base}/api/documents/{id}/versions` — the docclient carries no versions verb (its
/// transport is crate-private to `wo-editor-shell`), so this is the app-side call: one
/// web-sys GET, the same plumbing as the `?doc=` boot fetch in `lib.rs`. Under `#[cfg(test)]`
/// a per-thread stand-in answers first (the `file.rs` ClientStandin pattern).
async fn fetch_versions(base: &str, id: &str) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    if let Some(out) = VERSIONS_STANDIN.with(|s| s.borrow().as_ref().map(|f| f(id))) {
        return out;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let url = format!("{base}/api/documents/{id}/versions");
        let win = web_sys::window().ok_or_else(|| "no window".to_string())?;
        let init = web_sys::RequestInit::new();
        init.set_method("GET");
        let req = web_sys::Request::new_with_str_and_init(&url, &init)
            .map_err(|_| format!("{url}: request rejected"))?;
        let resp = wasm_bindgen_futures::JsFuture::from(win.fetch_with_request(&req))
            .await
            .map_err(|_| format!("{url}: network error"))?;
        let resp: web_sys::Response = resp
            .dyn_into()
            .map_err(|_| format!("{url}: fetch returned no response"))?;
        let status = resp.status();
        // Read the body BEFORE checking the status: the docserver's errors carry Json detail
        // too, and a 2xx and a refusal go through the same bytes read (docclient's rule).
        let buf = wasm_bindgen_futures::JsFuture::from(
            resp.array_buffer()
                .map_err(|_| format!("{url}: body is not bytes"))?,
        )
        .await
        .map_err(|_| format!("{url}: body read failed"))?;
        let body = js_sys::Uint8Array::new(&buf).to_vec();
        if !(200..300).contains(&status) {
            return Err(format!("{url}: status {status}"));
        }
        Ok(body)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = base;
        // Host, no stand-in (`cargo test` without a mock): no browser, no network — the
        // honest refusal (docclient's own host rule: an unmapped transport refuses).
        Err("no docserver transport on the host — version history needs the browser".to_string())
    }
}

#[cfg(test)]
type VersionsReply = Box<dyn Fn(&str) -> Result<Vec<u8>, String>>;

#[cfg(test)]
thread_local! {
    /// Stand-in transport of the current test thread: `id` → the canned versions Json (or
    /// refusal). Tests run on separate threads, so each starts with none.
    static VERSIONS_STANDIN: std::cell::RefCell<Option<VersionsReply>> =
        const { std::cell::RefCell::new(None) };
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-cloud"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owning `Doc` releases its engine document on drop — it must outlive the `Ui`
    /// (the file.rs test pattern).
    fn real_ui() -> Ui {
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

    /// A stub `Ui` for the paths that never touch the document (share/openHistory refusals).
    fn test_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: Default::default(),
            status: RwSignal::new(String::new()),
        }
    }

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
    /// friends), and `share` answers HONESTLY — `Some(Err)`, never a fake success.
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
        let r = exec(
            &Cmd {
                id: "x",
                command: "share",
                value: None,
            },
            &ui,
        )
        .expect("owned");
        assert!(r.is_err(), "share has no op — must be Err, never a fake Ok");
    }

    /// `download` is a REAL download: the engine's DOCX bytes handed to the browser
    /// (`file::download_bytes`). Host twin: no browser to click the anchor, but the
    /// sentence names the package and the byte count — and the count is the REAL
    /// serialization's (a DOCX, not the canonical ODT save).
    #[test]
    fn download_hands_the_docx_to_the_browser() {
        let ui = real_ui();
        let docx = ui.doc().to_docx().expect("to_docx");
        assert!(
            !docx.is_empty(),
            "the engine serializes the blank document"
        );
        let r = exec(
            &Cmd {
                id: "cloud-download",
                command: "download",
                value: None,
            },
            &ui,
        )
        .expect("owned");
        let line = r.expect("a real download, not a refusal");
        assert_eq!(
            line,
            format!("download ok (document.docx, {} bytes)", docx.len())
        );
    }

    /// A serialization that produces nothing is an honest Err, never a fake download.
    #[test]
    fn download_refuses_empty_serialization_honestly() {
        // No engine document behind the handle: to_docx refuses — either way the answer
        // must be Err, never a "download ok" over no bytes.
        let ui = test_ui();
        let r = exec(
            &Cmd {
                id: "cloud-download",
                command: "download",
                value: None,
            },
            &ui,
        )
        .expect("owned");
        assert!(r.is_err(), "no bytes, no download: {r:?}");
    }

    /// `openHistory` rides the docserver's REAL snapshot endpoint: the stand-in answers the
    /// GET and the landed sentence names the snapshots (count + newest ts/size, the
    /// `store::list_versions` row shape), exactly the mock-the-fetch discipline of file.rs.
    #[test]
    fn open_history_reports_the_docserver_snapshots() {
        let ui = real_ui();
        super::super::file::set_doc_session("wopi_28");
        let body = serde_json::json!({"versions": [
            {"ts": 1_736_000_000, "author": null, "size": 2048},
            {"ts": 1_735_000_000, "author": null, "size": 1024},
        ]})
        .to_string()
        .into_bytes();
        VERSIONS_STANDIN.with(|s| {
            *s.borrow_mut() = Some(Box::new(move |id| {
                assert_eq!(id, "wopi_28", "the GET targets the session document");
                Ok(body.clone())
            }))
        });
        let r = exec(
            &Cmd {
                id: "cloud-history",
                command: "openHistory",
                value: None,
            },
            &ui,
        )
        .expect("owned");
        let line = r.expect("the endpoint is real");
        assert!(line.contains("2 snapshots"), "{line}");
        assert!(line.contains("1736000000"), "{line}");
        assert!(line.contains("2048 bytes"), "{line}");
        VERSIONS_STANDIN.with(|s| *s.borrow_mut() = None);
        super::super::file::clear_doc_session();
    }

    /// An empty snapshot list is an honest ok — the endpoint answered, the document just
    /// has no snapshots yet.
    #[test]
    fn open_history_says_so_when_there_are_no_snapshots() {
        let ui = real_ui();
        super::super::file::set_doc_session("wopi_28");
        let body = serde_json::json!({"versions": []})
            .to_string()
            .into_bytes();
        VERSIONS_STANDIN.with(|s| {
            *s.borrow_mut() = Some(Box::new(move |_| Ok(body.clone())));
        });
        let r = exec(
            &Cmd {
                id: "cloud-history",
                command: "openHistory",
                value: None,
            },
            &ui,
        )
        .expect("owned");
        let line = r.expect("the endpoint is real");
        assert!(
            line.contains("keeps no snapshots"),
            "empty list is an honest ok: {line}"
        );
        VERSIONS_STANDIN.with(|s| *s.borrow_mut() = None);
        super::super::file::clear_doc_session();
    }

    /// Standalone (no docserver session) there is no history to list — honest Err, the same
    /// docserver-dependent shape as exportDoc. Nothing must fake a snapshot list.
    #[test]
    fn open_history_is_honest_without_a_session() {
        let ui = test_ui();
        let r = exec(
            &Cmd {
                id: "cloud-history",
                command: "openHistory",
                value: None,
            },
            &ui,
        )
        .expect("owned");
        let e = r.expect_err("standalone keeps no snapshots");
        assert!(e.contains("no docserver session"), "{e}");
    }

    /// The sentence parser: the docserver's row shape (ts/size, newest first), an empty
    /// list, and a body that is not the versions Json (honest Err).
    #[test]
    fn history_line_parses_and_refuses_honestly() {
        assert_eq!(
            history_line(br#"{"versions": []}"#).unwrap(),
            "openHistory ok — the docserver keeps no snapshots of this document yet"
        );
        let line = history_line(br#"{"versions": [{"ts": 42, "size": 7}]}"#).unwrap();
        assert_eq!(
            line,
            "openHistory ok — the docserver lists 1 snapshots (newest ts 42, 7 bytes)"
        );
        let e = history_line(b"<html>502</html>").expect_err("not the versions Json");
        assert!(e.contains("not Json"), "{e}");
        let e = history_line(br#"{"nope": true}"#).expect_err("no versions array");
        assert!(e.contains("versions"), "{e}");
    }

    /// The lib.rs dispatch honesty rule, cloud edition: the ALIVE commands (save rides the
    /// real PUT path, download the real blob, openHistory the docserver's versions endpoint)
    /// must NOT be on the UNAVAILABLE register; `share` — which nothing in the editor can
    /// answer — IS, with its honest reason.
    #[test]
    fn alive_cloud_commands_leave_unavailable() {
        assert!(
            super::super::reason("share").is_some(),
            "share is registered UNAVAILABLE with its honest reason"
        );
        for c in ["save", "download", "openHistory"] {
            assert!(
                super::super::reason(c).is_none(),
                "{c} is alive — it must have left UNAVAILABLE"
            );
        }
    }
}

//! AppFrame: the outer chrome the five format editors share. Everything here is GENERIC —
//! the app supplies the format brain, the shell supplies the frame:
//!
//! * [`DocSession`] — the one-document session: the docserver document id this editor edits
//!   (the word app's `file.rs` session store, generalized to a signal any panel can read).
//! * [`boot_document`] — the boot: `?doc=` raw bytes, else `?doc_id=` via
//!   [`crate::docclient::load_contents`], else the app's blank-document callback (or None).
//! * the file menu ops — [`open_new_document`] / [`save_document`] /
//!   [`export_document`]: open = fresh docserver document, save = PUT to the session
//!   document, export = [`crate::conversion::convert`]. The app's command bus owns the
//!   command names and calls these; the shell owns no names.
//! * the command bar spec — [`BarTab`] / [`BarControl`] / [`BarKind`]: a plain vector of
//!   (tab, [control]) the app provides as data. This is deliberately NOT the word ribbon
//!   generator/spec — five controls a sheet or pdf app needs render from the same struct.
//!   [`bar_commands`] lists what the spec can dispatch, so the app can
//!   [`crate::command_bus::CommandBus::audit`] its bus against its own spec.
//! * [`CommandBar`] / [`StatusBar`] — the DOM: tabs + controls, and the status line.
//!
//! Host tests cover the state (session, boot, file ops over the mock transport, spec
//! plumbing); the components compile everywhere and only RUN in the apps' wasm builds.

use leptos::prelude::*;

use crate::conversion;
use crate::docclient;

// ── the doc id store: the one-document session ──────────────────────────────────────────────

/// The docserver document this editor session edits. Set by the `?doc_id=` boot and by
/// [`open_new_document`]; cleared by the raw-bytes and blank boots (those documents have no
/// docserver identity to save into). One editor edits ONE document at a time — this is the
/// whole state, as a signal so a document-info panel can read it reactively.
#[derive(Clone, Copy, Debug)]
pub struct DocSession {
    pub doc_id: RwSignal<Option<String>>,
}

impl Default for DocSession {
    fn default() -> Self {
        Self::new()
    }
}

impl DocSession {
    pub fn new() -> Self {
        Self {
            doc_id: RwSignal::new(None),
        }
    }

    /// The session document id, if any (untracked: file-menu handlers don't need reactivity).
    pub fn get(&self) -> Option<String> {
        self.doc_id.get_untracked()
    }

    /// Remember the docserver document id this editor edits (`?doc_id=` boot,
    /// openFile's fresh document). The next save rides on it.
    pub fn set(&self, id: &str) {
        self.doc_id.set(Some(id.to_owned()));
    }

    /// The session is no longer docserver-backed (raw-bytes / blank boot, or a closed doc).
    pub fn clear(&self) {
        self.doc_id.set(None);
    }

    /// Whether a save to the docserver is possible at all.
    pub fn is_server_backed(&self) -> bool {
        self.get().is_some()
    }
}

// ── boot: ?doc= raw bytes, else ?doc_id= via the docserver, else blank ──────────────────────

/// Where a boot's bytes came from — the app records it on the status line (the word app's
/// standalone-vs-client sentence) and it decides whether saving can work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootSource {
    /// `?doc=<url-or-bytes>`: the bytes rode in with the URL (standalone / static gates).
    RawBytes,
    /// `?doc_id=<id>`: a real docserver document, loaded and session-backed.
    DocServer,
    /// The app's blank document (a new empty file).
    Blank,
}

/// What a boot hands the app: the bytes to open in its engine, the doc id (when there is
/// one), and where they came from.
#[derive(Clone, Debug)]
pub struct Booted {
    pub bytes: Vec<u8>,
    pub doc_id: Option<String>,
    pub source: BootSource,
}

/// Boot ONE document, in the shell's fixed order: explicit `raw` bytes first (the `?doc=`
/// back-compat path — the static-serve gates boot this way), else `doc_id` through the
/// docserver (which also records the id in `session`, so saving works from the first edit),
/// else the app's `blank` callback (a new empty file in the app's format). None of the three
/// → `Err` (a boot that opens nothing must say so, not open a mystery empty doc).
pub async fn boot_document<B: Fn() -> Vec<u8>>(
    base: &str,
    raw: Option<Vec<u8>>,
    doc_id: Option<String>,
    session: &DocSession,
    blank: Option<B>,
) -> Result<Booted, String> {
    if let Some(bytes) = raw {
        session.clear();
        return Ok(Booted {
            bytes,
            doc_id: None,
            source: BootSource::RawBytes,
        });
    }
    if let Some(id) = doc_id {
        let bytes = docclient::load_contents(base, &id).await?;
        session.set(&id);
        return Ok(Booted {
            bytes,
            doc_id: Some(id),
            source: BootSource::DocServer,
        });
    }
    match blank {
        Some(make_blank) => {
            session.clear();
            Ok(Booted {
                bytes: make_blank(),
                doc_id: None,
                source: BootSource::Blank,
            })
        }
        None => Err(
            "no document to boot: pass ?doc= bytes, a ?doc_id= docserver document, or supply a \
             blank-document callback"
                .to_string(),
        ),
    }
}

// ── the file menu verbs, on the session ─────────────────────────────────────────────────────

/// File > New: a FRESH docserver document (`POST /api/documents/new`), its (blank) bytes
/// loaded, its id remembered in the session. The bytes are whatever the docserver's default
/// new document is — the app opens them with its engine and decides whether that is a
/// document it can edit (a `.docx` for word, the docserver's per-app default for the others).
pub async fn open_new_document(base: &str, session: &DocSession) -> Result<Vec<u8>, String> {
    let id = docclient::new_document(base).await?;
    let bytes = docclient::load_contents(base, &id).await?;
    session.set(&id);
    Ok(bytes)
}

/// File > Save: PUT the app's serialized bytes to the session document. Without a session
/// (standalone / raw-bytes / blank boot) there is nothing to PUT to — an honest `Err` the app
/// reports on its status line, never a fake success.
pub async fn save_document(
    base: &str,
    session: &DocSession,
    bytes: &[u8],
) -> Result<(), String> {
    let id = session
        .get()
        .ok_or("save: no docserver document in this session (open a document or boot ?doc_id=)")?;
    docclient::save_contents(base, &id, bytes).await
}

/// File > Export As: convert the app's bytes `from` its format `to` another via the
/// docserver's conversion endpoint. Format-agnostic by design — the sheet app exports
/// ods→xlsx, the pdf app pdf→png, same call.
pub async fn export_document(
    base: &str,
    from: &str,
    to: &str,
    bytes: &[u8],
) -> Result<Vec<u8>, String> {
    conversion::convert(base, from, to, bytes).await
}

// ── the command bar spec: a plain vector of (tab, [control]) ────────────────────────────────

/// One tab of the command bar: an id (for tests/probes), a label, and its controls.
/// Plain data the app builds once — NOT the word ribbon spec/generator; the five editors'
/// real chrome is a handful of controls per tab.
#[derive(Clone)]
pub struct BarTab {
    pub id: &'static str,
    pub label: &'static str,
    pub controls: Vec<BarControl>,
}

/// One control in a tab. `id` is stable (probes/gates); `command` is what a click dispatches
/// into the app's own command bus — the shell assigns no meanings.
#[derive(Clone)]
pub struct BarControl {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: BarKind,
}

impl BarControl {
    pub fn button(id: &'static str, label: &'static str, command: &'static str) -> Self {
        Self {
            id,
            label,
            kind: BarKind::Button { command },
        }
    }

    pub fn checkbox(id: &'static str, label: &'static str, command: &'static str) -> Self {
        Self {
            id,
            label,
            kind: BarKind::Checkbox { command },
        }
    }

    pub fn select(
        id: &'static str,
        label: &'static str,
        command: &'static str,
        options: &'static [&'static str],
    ) -> Self {
        Self {
            id,
            label,
            kind: BarKind::Select { command, options },
        }
    }

    pub fn separator() -> Self {
        Self {
            id: "",
            label: "",
            kind: BarKind::Separator,
        }
    }

    /// The command this control dispatches on a click (a separator dispatches nothing).
    pub fn command(&self) -> Option<&'static str> {
        match &self.kind {
            BarKind::Button { command } | BarKind::Checkbox { command } => Some(command),
            BarKind::Select { command, .. } => Some(command),
            BarKind::Separator => None,
        }
    }
}

/// The kinds the frame renders. Kept deliberately small: buttons, checkable buttons, a
/// select, separators. Anything richer is app DOM (the word app keeps its full ribbon).
#[derive(Clone, Debug)]
pub enum BarKind {
    Button {
        command: &'static str,
    },
    Checkbox {
        command: &'static str,
    },
    Select {
        command: &'static str,
        options: &'static [&'static str],
    },
    Separator,
}

/// Every command name the spec can dispatch (buttons, checkboxes, selects), sorted and
/// deduped — the `dispatched` set of [`crate::command_bus::CommandBus::audit`]: the bus and
/// the bar must agree exactly (no void, no dead ownership).
pub fn bar_commands(tabs: &[BarTab]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = tabs
        .iter()
        .flat_map(|t| t.controls.iter())
        .filter_map(BarControl::command)
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

// ── the DOM: command bar + status line ──────────────────────────────────────────────────────

/// The status line: one sentence from the app, `role=status` so screen readers announce it
/// (the word app's `#status` semantically, structure-wise).
#[component]
pub fn StatusBar(status: RwSignal<String>) -> impl IntoView {
    view! {
        <div class="statusbar" role="status" aria-live="polite">{move || status.get()}</div>
    }
}

/// The command bar: one tab strip over the active tab's controls. Clicking a control does
/// ONE thing — dispatch its command to the app via `on_command` — so the bar has no opinions
/// about what any command means. The app renders its document area under/next to this.
#[component]
pub fn CommandBar(
    tabs: Vec<BarTab>,
    #[prop(into)] on_command: Callback<String>,
    #[prop(optional)] status: Option<RwSignal<String>>,
) -> impl IntoView {
    let active = RwSignal::new(0usize);
    let tabs_for_strip = tabs.clone();
    let tabs_for_panel = tabs;
    view! {
        <div class="appframe-commandbar">
            <div class="bar-tabs" role="tablist">
                {tabs_for_strip
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        let label = t.label;
                        let tab_id = t.id;
                        view! {
                            <button
                                class="bar-tab"
                                role="tab"
                                id=tab_id
                                class:selected=move || active.get() == i
                                aria-selected=move || active.get() == i
                                on:click=move |_| active.set(i)
                            >
                                {label}
                            </button>
                        }
                    })
                    .collect::<Vec<_>>()}
            </div>
            <div class="bar-controls" role="tabpanel">
                {move || {
                    let i = active.get();
                    tabs_for_panel
                        .get(i)
                        .map(|t| {
                            t.controls
                                .iter()
                                .cloned()
                                .map(|c| bar_control(c, on_command, status))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                }}
            </div>
        </div>
    }
}

/// Render ONE control. Takes the control BY VALUE (all its data is `&'static str`, so the
/// returned view owns no borrow — edition-2024 RPIT would otherwise capture the borrow and
/// outlive nothing). A separator is a non-interactive span; everything else dispatches its
/// command on click (the select dispatches on change, with `value=` as the command arg —
/// the same shape the command bus's `Command::arg` carries).
fn bar_control(
    c: BarControl,
    on_command: Callback<String>,
    status: Option<RwSignal<String>>,
) -> impl IntoView {
    let id = c.id;
    let label = c.label;
    match &c.kind {
        BarKind::Separator => {
            view! { <span class="bar-separator" aria-hidden="true"></span> }.into_any()
        }
        BarKind::Button { command } => {
            let cmd = (*command).to_string();
            view! {
                <button
                    class="bar-button"
                    id=id
                    title=label
                    on:click=move |_| on_command.run(cmd.clone())
                >
                    {label}
                </button>
            }
                .into_any()
        }
        BarKind::Checkbox { command } => {
            let cmd = (*command).to_string();
            let pressed = RwSignal::new(false);
            view! {
                <button
                    class="bar-button bar-checkbox"
                    id=id
                    title=label
                    aria-pressed=move || pressed.get().to_string()
                    on:click=move |_| {
                        pressed.update(|p| *p = !*p);
                        on_command.run(cmd.clone());
                    }
                >
                    {label}
                </button>
            }
                .into_any()
        }
        BarKind::Select { command, options } => {
            let cmd = (*command).to_string();
            let opts: Vec<&'static str> = options.to_vec();
            view! {
                <select
                    class="bar-select"
                    id=id
                    title=label
                    on:change=move |e| {
                        let v = event_target_value(&e);
                        if let Some(s) = status {
                            s.set(format!("{cmd} {v}"));
                        }
                        // `value` rides as the command's arg (the bus's Command::arg shape).
                        on_command.run(format!("{cmd} value={v}"));
                    }
                >
                    {opts
                        .into_iter()
                        .map(|o| view! { <option value=o>{o}</option> })
                        .collect::<Vec<_>>()}
                </select>
            }
                .into_any()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docclient::mock;
    use crate::test_util::block_on_first_poll;

    /// A File tab + a View tab: the plain `(tab, [control])` an app provides.
    fn spec() -> Vec<BarTab> {
        vec![
            BarTab {
                id: "file",
                label: "File",
                controls: vec![
                    BarControl::button("new", "New", "newDocument"),
                    BarControl::button("save", "Save", "saveDocument"),
                    BarControl::separator(),
                    BarControl::select(
                        "export",
                        "Export as",
                        "exportAs",
                        &["pdf", "png", "xlsx"],
                    ),
                ],
            },
            BarTab {
                id: "view",
                label: "View",
                controls: vec![
                    BarControl::checkbox("grid", "Gridlines", "toggleGridlines"),
                    // Repeats `toggleGridlines` on purpose (dedup assertion below).
                    BarControl::button("grid2", "Grid (same)", "toggleGridlines"),
                ],
            },
        ]
    }

    #[test]
    fn bar_commands_lists_what_the_spec_can_dispatch_sorted_and_deduped() {
        assert_eq!(
            bar_commands(&spec()),
            vec![
                "exportAs",
                "newDocument",
                "saveDocument",
                "toggleGridlines",
            ]
        );
    }

    #[test]
    fn a_separator_dispatches_nothing() {
        let sep = BarControl::separator();
        assert_eq!(sep.command(), None);
    }

    #[test]
    fn the_session_store_round_trips_and_answers_server_backed() {
        let s = DocSession::new();
        assert_eq!(s.get(), None);
        assert!(!s.is_server_backed());
        s.set("demo.docx");
        assert_eq!(s.get().as_deref(), Some("demo.docx"));
        assert!(s.is_server_backed());
        s.set("other.docx"); // one document per session: re-set replaces
        assert_eq!(s.get().as_deref(), Some("other.docx"));
        s.clear();
        assert_eq!(s.get(), None);
        assert!(!s.is_server_backed());
    }

    #[test]
    fn boot_prefers_raw_bytes_and_leaves_the_session_unbacked() {
        let s = DocSession::new();
        s.set("stale.docx"); // a raw boot REPLACES the session (no docserver identity)
        let b = block_on_first_poll(boot_document(
            "http://doc",
            Some(b"PK\x03\x04".to_vec()),
            Some("should-not-load".to_string()),
            &s,
            Some(|| b"blank".to_vec()),
        ))
        .expect("raw boot");
        assert_eq!(b.bytes, b"PK\x03\x04");
        assert_eq!(b.doc_id, None);
        assert_eq!(b.source, BootSource::RawBytes);
        assert!(!s.is_server_backed(), "raw bytes are standalone");
    }

    #[test]
    fn boot_from_a_doc_id_loads_and_records_the_session() {
        mock(move |method, url, _body| match (method, url) {
            ("GET", "http://doc/api/documents/demo.vsdx/contents") => {
                Ok((200, b"vsdx-bytes".to_vec()))
            }
            _ => Err(format!("unexpected {method} {url}")),
        });
        let s = DocSession::new();
        let b = block_on_first_poll(boot_document(
            "http://doc",
            None,
            Some("demo.vsdx".to_string()),
            &s,
            Option::<fn() -> Vec<u8>>::None,
        ))
        .expect("docserver boot");
        assert_eq!(b.bytes, b"vsdx-bytes");
        assert_eq!(b.doc_id.as_deref(), Some("demo.vsdx"));
        assert_eq!(b.source, BootSource::DocServer);
        assert!(s.is_server_backed(), "the id is remembered for saving");
    }

    #[test]
    fn boot_falls_back_to_the_apps_blank_document() {
        let s = DocSession::new();
        let b = block_on_first_poll(boot_document(
            "http://doc",
            None,
            None,
            &s,
            Some(|| b"blank-sheet-bytes".to_vec()),
        ))
        .expect("blank boot");
        assert_eq!(b.bytes, b"blank-sheet-bytes");
        assert_eq!(b.source, BootSource::Blank);
        assert!(!s.is_server_backed());
    }

    #[test]
    fn boot_without_any_source_is_an_honest_err() {
        let s = DocSession::new();
        let e = block_on_first_poll(boot_document(
            "http://doc",
            None,
            None,
            &s,
            Option::<fn() -> Vec<u8>>::None,
        ))
        .unwrap_err();
        assert!(e.contains("no document to boot"), "{e}");
    }

    #[test]
    fn open_new_document_creates_loads_and_remembers_the_session() {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let seen2 = seen.clone();
        mock(move |method, url, _body| {
            seen2.borrow_mut().push(format!("{method} {url}"));
            match (method, url) {
                ("POST", "http://doc/api/documents/new") => Ok((
                    200,
                    br#"{"doc_id":"fresh-1","url":"/e/fresh-1"}"#.to_vec(),
                )),
                ("GET", "http://doc/api/documents/fresh-1/contents") => {
                    Ok((200, b"blank-bytes".to_vec()))
                }
                _ => Err(format!("unexpected {method} {url}")),
            }
        });
        let s = DocSession::new();
        let bytes = block_on_first_poll(open_new_document("http://doc", &s)).expect("open");
        assert_eq!(bytes, b"blank-bytes");
        assert_eq!(s.get().as_deref(), Some("fresh-1"));
        assert_eq!(
            *seen.borrow(),
            vec![
                "POST http://doc/api/documents/new".to_string(),
                "GET http://doc/api/documents/fresh-1/contents".to_string(),
            ]
        );
    }

    #[test]
    fn save_without_a_session_is_refused_not_faked() {
        let s = DocSession::new();
        let e = block_on_first_poll(save_document("http://doc", &s, b"x")).unwrap_err();
        assert!(e.contains("no docserver document in this session"), "{e}");
    }

    #[test]
    fn save_puts_the_bytes_to_the_session_document() {
        mock(move |method, url, body| match (method, url) {
            ("PUT", "http://doc/api/documents/demo.ods/contents") => {
                assert_eq!(body.as_deref(), Some(b"sheet-bytes".as_slice()));
                Ok((200, br#"{"ok":true}"#.to_vec()))
            }
            _ => Err(format!("unexpected {method} {url}")),
        });
        let s = DocSession::new();
        s.set("demo.ods");
        block_on_first_poll(save_document("http://doc", &s, b"sheet-bytes"))
            .expect("save");
    }

    #[test]
    fn export_converts_through_the_conversion_endpoint() {
        mock(move |method, url, body| match (method, url) {
            ("POST", "http://doc/api/conversion/convert") => {
                // The request side is asserted in conversion.rs; here just the round trip.
                let _ = body;
                Ok((
                    200,
                    br#"{"status":"Success","data":"U0hFRVQtUERG","duration_ms":3}"#.to_vec(),
                ))
            }
            _ => Err(format!("unexpected {method} {url}")),
        });
        let out = block_on_first_poll(export_document(
            "http://doc",
            "ods",
            "pdf",
            b"anything",
        ))
        .expect("export");
        assert_eq!(out, b"SHEET-PDF");
    }
}

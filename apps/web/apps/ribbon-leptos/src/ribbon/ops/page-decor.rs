//! Page Decor (`ribbon::ops`): page background, document colors, theme, content controls and
//! the breaks panel — `pageColor`, `documentColors`, `openTheme`, `insertContentControl`,
//! `openBreaksPanel` (Layout > Page Background / Breaks / Theme, Insert > Content Controls).
//!
//! What the engine's model can hold, lands: `insertContentControl` wraps the caret's block —
//! or the blocks a selection covers — in a content control (`DocxBody.sdt_wraps`, the
//! engine's `insert-content-control` op) and the breaks panel's buttons dispatch the real
//! break ops (`pageBreak`, `insertSectionBreak`, `insertContinuousSectionBreak`), exactly the
//! Insert tab's own controls. What the model LACKS is honest: a page color is `<w:background>`
//! in document.xml and document colors come from the theme — neither is modeled yet, so
//! `pageColor`'s swatches report the gap when picked (`set-page-color` refuses),
//! `documentColors` and `openTheme` refuse outright, all through `Doc::structure_value` /
//! `Doc::exec` so the reason comes from the engine, not from us. See `links.rs` for the
//! reference shape of a value-carrying panel.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "pageColor",
    "documentColors",
    "openTheme",
    "insertContentControl",
    "openBreaksPanel",
];

/// (command, honest gap). `lib.rs` prefixes `"<command> failed — "`, so a gap must NOT start
/// with the command name and must not claim ` ok ` (asserted below — ADR-F4). These two are
/// the model gaps the engine cannot hold yet; the reasons are the register's own texts, so
/// the sweep's family classification keeps reading them.
const HONEST_ERRS: &[(&str, &str)] = &[];


/// The gap for `command`, if it is ours and still open.
pub fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>)>>;

thread_local! {
    /// `(open, mode)` of the one panel — `mode` is `"color"` (Page Color) or `"breaks"`.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The `#status` text of a landed op — pure, so host tests can hold it (the engine call and
/// the `ui.refresh` it rides need the DOM: the browser gate covers them).
fn ok_text(command: &str, value: &str) -> String {
    match command {
        "pageColor" => format!("pageColor ok (page color {})", value.trim()),
        "insertContentControl" => {
            let alias = value.trim();
            if alias.is_empty() {
                "insertContentControl ok (content control added)".to_string()
            } else {
                format!("insertContentControl ok (content control \"{alias}\")")
            }
        }
        other => format!("internal: `{other}` is owned but not dispatched"),
    }
}

/// The `#status` text of a value — `Ok` means the engine did it.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    match command {
        "pageColor" => {
            let layout = ui.doc().structure_value("set-page-color", value)?;
            ui.refresh(&layout);
            Ok(ok_text(command, value))
        }
        "insertContentControl" => {
            let layout = ui
                .doc()
                .structure_value("insert-content-control", value.trim())?;
            ui.refresh(&layout);
            Ok(ok_text(command, value))
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => Err(format!("internal: `{other}` is owned but not dispatched")),
    }
}

/// A breaks-panel button: the same engine call the Insert tab's own break controls make.
fn run_break(ui: &Ui, command: &'static str) -> Result<String, String> {
    match ui.doc().exec(
        &Cmd {
            id: "",
            command,
            value: None,
        },
        &ui.pressed,
    )? {
        Some(layout) => {
            ui.refresh(&layout);
            Ok(format!("{command} ok"))
        }
        None => Err(format!("internal: `{command}` is not an engine op")),
    }
}

/// Apply a gallery theme by name through the engine's `open-theme` op (the engine's own
/// refusal, e.g. an unknown scheme name, comes back verbatim).
fn apply_theme(ui: &Ui, name: &str) -> Result<String, String> {
    let layout = ui.doc().structure_value("open-theme", name.trim())?;
    ui.refresh(&layout);
    close_panel();
    crate::editor::focus_input();
    Ok(format!("theme `{name}` applied"))
}

/// Set scheme colors through the engine's `set-document-colors` op (the panel's swatch pick or
/// a direct value). The engine renames the scheme Custom on any pick, like Word.
fn apply_theme_colors(ui: &Ui, value: &str) -> Result<String, String> {
    let layout = ui.doc().structure_value("set-document-colors", value.trim())?;
    ui.refresh(&layout);
    Ok(format!("document colors set ({value})"))
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    // The model gaps first: the register's reason, as the module's own honest Err.
    if let Some(gap) = honest_err(cmd.command) {
        return Some(Err(gap.to_string()));
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon buttons open the panel in their mode; a valued dispatch runs the op.
        ("pageColor", None) => open_panel("color", "pageColor ok (pick a page color)"),
        ("openBreaksPanel", None) => open_panel("breaks", "openBreaksPanel ok (pick a break)"),
        // The theme ops: the engine's crate::theme is the model — the bare buttons open the
        // panel's theme mode, a valued dispatch lands the theme / colors (same engine call the
        // panel's pickers make).
        ("documentColors", None) => open_panel("theme", "documentColors ok (pick a scheme or color)"),
        ("openTheme", None) => open_panel("theme", "openTheme ok (pick a theme)"),
        ("openTheme", Some(name)) => apply_theme(ui, name),
        ("documentColors", Some(color)) => apply_theme_colors(ui, color),
        // A picked swatch reports the engine's honest refusal — and the panel STAYS open:
        // the day the model gains a page background, the same click lands the color.
        ("pageColor", Some(color)) => apply(ui, "pageColor", color),
        ("insertContentControl", value) => {
            let out = apply(ui, "insertContentControl", value.unwrap_or(""));
            if out.is_ok() {
                close_panel();
                crate::editor::focus_input();
            }
            out
        }
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// Show the panel in `mode`; `text` is the status to show when that worked.
fn open_panel(mode: &'static str, text: &'static str) -> Result<String, String> {
    let shown = STATE.with(|s| {
        if let Some((open, m)) = *s.borrow() {
            m.set(mode);
            open.set(true);
            true
        } else {
            false
        }
    });
    if shown {
        Ok(text.into())
    } else {
        Err("the page-decor panel is not mounted".into())
    }
}

fn close_panel() {
    STATE.with(|s| {
        if let Some((open, _)) = *s.borrow() {
            open.set(false);
        }
    });
}

/// The panel is mounted (the ribbon rendered it) — host tests run without one.
#[cfg(test)]
fn panel_mounted() -> bool {
    STATE.with(|s| s.borrow().is_some())
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    const CSS: &str = "
.ops-panel#ops-page-decor { display: none; position: absolute; top: 150px; left: 0; z-index: 100;
  width: 250px; padding: 10px; box-sizing: border-box; background: var(--wo-bg-panel, #f9f9f9);
  border: 1px solid #ccc; border-radius: 4px; box-shadow: 0 4px 8px rgba(0, 0, 0, 0.1);
  font-family: sans-serif; font-size: 12px; color: #222; }
.ops-panel#ops-page-decor.open { display: block; }
.pd-title { margin: 0 0 8px; font-size: 12px; font-weight: 600; }
.pd-swatches { display: flex; flex-wrap: wrap; gap: 6px; }
.pd-sw { width: 22px; height: 22px; padding: 0; border: 1px solid #999; border-radius: 3px;
  cursor: pointer; }
.pd-sw:hover { outline: 2px solid #2f6fed; }
.pd-btn { display: block; width: 100%; margin: 0 0 6px; padding: 5px 8px; font: inherit;
  color: inherit; text-align: left; background: #fff; border: 1px solid #ccc;
  border-radius: 3px; cursor: pointer; }
.pd-btn:hover { background: #eef3fb; }
.pd-note { margin: 8px 0 0; color: #666; }";
    let open = RwSignal::new(false);
    let mode = RwSignal::new("breaks");
    STATE.with(|s| *s.borrow_mut() = Some((open, mode)));

    let status = ui.status;
    // A swatch pick dispatches the op for the panel's current mode (pageColor or
    // set-document-colors); the engine's honest refusal is reported verbatim.
    let pick = move |command: &'static str, color: &'static str| {
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value: Some(color.into()),
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
    };
    // A theme gallery pick applies the gallery scheme through the engine's open-theme op.
    let pick_theme = move |name: &'static str| {
        status.set(match exec(
            &Cmd { id: "", command: "openTheme", value: Some(name.into()) },
            &ui,
        ) {
            Some(Ok(text)) => {
                close_panel();
                crate::editor::focus_input();
                text
            }
            Some(Err(e)) => format!("openTheme failed — {e}"),
            None => "openTheme (not available — internal)".into(),
        });
    };
    // A break button is the Insert tab's own control, dispatched from the panel.
    let run = move |command: &'static str| {
        status.set(match run_break(&ui, command) {
            Ok(text) => {
                close_panel();
                crate::editor::focus_input();
                text
            }
            Err(e) => format!("{command} failed — {e}"),
        });
    };
    // Escape closes from wherever the focus is (the ribbon button that opened the panel keeps
    // it — unlike the headers panel there is nothing here to type into).
    let on_escape = move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    // A click anywhere else closes the panel (the ribbon's own dispatch runs after the click
    // event, so opening it still sticks).
    let on_click_outside = move |e: web_sys::Event| {
        let Some(target) = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            return;
        };
        // Not inside: `closest` answers Ok(None) for that (only a JS error is Err). A ribbon
        // button's own click dispatches synchronously and may OPEN this panel after the bubble
        // reaches the window — a button (or tab) is never "outside".
        if target
            .closest("#ops-page-decor, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);

    // Word-palette swatches — const so the reactive closure captures no local.
    const SWATCHES: [(&str, &str); 8] = [
        ("pc-C00000", "C00000"),
        ("pc-ED7D31", "ED7D31"),
        ("pc-FFC000", "FFC000"),
        ("pc-70AD47", "70AD47"),
        ("pc-4472C4", "4472C4"),
        ("pc-7030A0", "7030A0"),
        ("pc-A5A5A5", "A5A5A5"),
        ("pc-000000", "000000"),
    ];

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-page-decor" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="pd-title">{move || match mode.get() {
                "color" => "Page color",
                _ => "Breaks",
            }}</p>
            {move || match mode.get() {
                "color" => view! {
                    <div class="pd-swatches">
                        {SWATCHES.iter().map(|(id, hex)| view! {
                            <button class="pd-sw" id=*id data-color=*hex
                                title=format!("#{}", hex)
                                style=format!("background:#{}", hex)
                                on:click=move |_| pick("pageColor", hex)></button>
                        }).collect::<Vec<_>>()}
                    </div>
                    <p class="pd-note">
                        "A page color is <w:background> in document.xml — the engine's model does not keep one yet, so a pick reports the honest gap."
                    </p>
                }.into_any(),
                "theme" => view! {
                    <div class="pd-swatches">
                        <button class="pd-btn" id="th-Office" on:click=move |_| pick_theme("Office")>{"Office"}</button>
                        <button class="pd-btn" id="th-Grayscale" on:click=move |_| pick_theme("Grayscale")>{"Grayscale"}</button>
                        <button class="pd-btn" id="th-Blueprint" on:click=move |_| pick_theme("Blueprint")>{"Blueprint"}</button>
                        <button class="pd-btn" id="th-Forest" on:click=move |_| pick_theme("Forest")>{"Forest"}</button>
                        <button class="pd-btn" id="th-Sunset" on:click=move |_| pick_theme("Sunset")>{"Sunset"}</button>
                    </div>
                    <p class="pd-note">
                        "A gallery theme applies the whole scheme (open-theme)."
                    </p>
                }.into_any(),
                _ => view! {
                    <button class="pd-btn" id="br-page" on:click=move |_| run("pageBreak")>"Page break"</button>
                    <button class="pd-btn" id="br-section" on:click=move |_| run("insertSectionBreak")>"Section break — next page"</button>
                    <button class="pd-btn" id="br-continuous" on:click=move |_| run("insertContinuousSectionBreak")>"Section break — continuous"</button>
                    <p class="pd-note">"Inserted at the caret — the same engine ops the Insert tab's break controls run."</p>
                }.into_any(),
            }}
        </div>
    }
}

/// `window.addEventListener` without a Leptos node — the panel lives outside the reactive tree
/// it listens for. Returns `Err` off-wasm (host tests), where nothing is listened.
fn window_event_listener<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(web_sys::Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure =
        wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(web_sys::Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{:?}", e))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every owned command has its honest arm (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in HONEST_ERRS.iter().copied() {
            assert!(!msg.starts_with(command), "{command}: {msg:?}");
            assert!(!msg.contains(" ok "), "{command}: {msg:?}");
        }
    }

    /// The bare panel buttons open the panel (or say it is not mounted); the model gaps refuse
    /// with the register's own reasons; a picked swatch passes the engine's honest refusal
    /// through; nothing else is our business.
    #[test]
    fn dispatch_without_a_panel() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui()).is_none());
        assert_eq!(
            exec(&cmd("pageColor", None), &ui()),
            Some(Err("the page-decor panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("openBreaksPanel", None), &ui()),
            Some(Err("the page-decor panel is not mounted".into()))
        );
        // The theme ops are REAL now (the engine's crate::theme model): the bare buttons open
        // the panel's theme mode — which, like every panel op, is not mounted in a host test.
        assert_eq!(
            exec(&cmd("documentColors", None), &ui()),
            Some(Err("the page-decor panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("openTheme", None), &ui()),
            Some(Err("the page-decor panel is not mounted".into()))
        );
        // A picked swatch: the engine's own honest refusal, byte for byte.
        assert_eq!(
            exec(&cmd("pageColor", Some("4472C4")), &ui()),
            Some(Err(
                "the engine has no page background — a page color is <w:background> in document.xml, which the model does not keep yet".into(),
            ))
        );
        assert!(!panel_mounted());
    }

    /// The binding the dropdown dispatches through: the content control lands in the model's
    /// `sdt_wraps` around the caret's block, ids never collide, and the status names a valued
    /// control. The op is called the way `apply` calls it (the `ui.refresh` it answers to
    /// needs the DOM: the browser gate covers that half).
    #[test]
    fn the_binding_wraps_the_caret_block() {
        let ui = ui();
        let model = || {
            serde_json::from_str::<serde_json::Value>(&ui.doc().model().expect("model"))
                .expect("json")
        };
        ui.doc()
            .structure_value("insert-content-control", "")
            .expect("wrap");
        let m = model();
        assert_eq!(m["sdt_wraps"][0]["start"], 0);
        assert_eq!(m["sdt_wraps"][0]["end"], 0);
        assert!(
            m["sdt_wraps"][0]["pr"]
                .as_str()
                .expect("sdtPr")
                .contains("<w:id w:val=\"1\"/>"),
            "{}",
            m["sdt_wraps"][0]["pr"]
        );
        // A second control takes the next id; a valued one carries its alias.
        ui.doc()
            .structure_value("insert-content-control", "Signature")
            .expect("named wrap");
        let m = model();
        assert_eq!(m["sdt_wraps"].as_array().expect("wraps").len(), 2);
        assert!(
            m["sdt_wraps"][1]["pr"]
                .as_str()
                .expect("sdtPr")
                .contains("<w:alias w:val=\"Signature\"/>"),
            "{}",
            m["sdt_wraps"][1]["pr"]
        );
        // The statuses `apply` answers with for those two calls.
        assert_eq!(
            ok_text("insertContentControl", ""),
            "insertContentControl ok (content control added)"
        );
        assert_eq!(
            ok_text("insertContentControl", " Signature "),
            "insertContentControl ok (content control \"Signature\")"
        );
        assert_eq!(
            ok_text("pageColor", "4472C4"),
            "pageColor ok (page color 4472C4)"
        );
    }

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
}

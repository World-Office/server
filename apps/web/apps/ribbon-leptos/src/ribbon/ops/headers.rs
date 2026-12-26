//! Headers (`ribbon::ops`): the Header & Footer family — `editHeader`, `editFooter`,
//! `closeHeaderFooter`, `removeHeader`, `removeFooter`, `differentFirstPage`,
//! `differentOddEven`, `watermark` (Design/Layout > Header & Footer, and Watermark in
//! Page Background).
//!
//! The engine has no caret-in-header model, so the region's TEXT is the op value: the bare
//! `editHeader` / `editFooter` / `watermark` buttons open the family's text panel (mode =
//! `header` / `footer` / `watermark`), Enter submits `edit-header` / `edit-footer` /
//! `set-watermark` and the panel closes — like [`super::links::Panel`]. The watermark lands in
//! the header (a watermark IS header furniture), the toggles take the checkbox's `"true"` /
//! `"false"` and live in the verbatim sectPr, and the removes clear the region. All eight run
//! through `Doc::structure_value` → `apply_structure_op_with_value` and refresh the layout.
//!
//! RENDER CONTRACT: `ui.refresh(&layout)` re-lays the model out and the layout now lays the
//! regions the section picked onto the page itself — the header band above the content box
//! (top-anchored at Word's header distance), the footer band below it (bottom-anchored at
//! Word's footer distance), the region a page's number and the flags pick (first / even /
//! default; a differing page with no region of its own paints nothing, exactly Word). The
//! bands are never body flow, so no body ink moves; the watermark's 72 pt silver paints in the
//! header band behind the body. Nothing here is the host's business beyond the refresh every
//! mutating call already does.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &[
    "editHeader",
    "editFooter",
    "closeHeaderFooter",
    "removeHeader",
    "removeFooter",
    "differentFirstPage",
    "differentOddEven",
    "watermark",
];

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>, RwSignal<String>)>>;

thread_local! {
    /// `(open, mode, value)` of the one panel — `mode` is `"header"`, `"footer"` or `"watermark"`.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The `#status` text of a value — `Ok` means the engine did it.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    let (op, ok_text) = match command {
        "editHeader" => (
            "edit-header",
            format!("editHeader ok (header \"{}\")", value.trim()),
        ),
        "editFooter" => (
            "edit-footer",
            format!("editFooter ok (footer \"{}\")", value.trim()),
        ),
        "watermark" => (
            "set-watermark",
            // The value is the plain text or the JSON spec (`{text, font?, size?, color?}`
            // — the panel's look fields); the status quotes the TEXT either way.
            format!(
                "watermark ok (watermark \"{}\" in the header)",
                watermark_text(value)
            ),
        ),
        "removeHeader" => (
            "remove-header",
            "removeHeader ok (header removed)".to_string(),
        ),
        "removeFooter" => (
            "remove-footer",
            "removeFooter ok (footer removed)".to_string(),
        ),
        "differentFirstPage" => (
            "different-first-page",
            format!(
                "differentFirstPage ok (first page differs: {})",
                on_off(value)
            ),
        ),
        "differentOddEven" => (
            "different-odd-even",
            format!(
                "differentOddEven ok (odd and even pages differ: {})",
                on_off(value)
            ),
        ),
        "closeHeaderFooter" => (
            "close-header-footer",
            "closeHeaderFooter ok (the header/footer editor is closed)".to_string(),
        ),
        other => return Err(format!("internal: `{other}` is owned but not dispatched")),
    };
    let layout = ui.doc().structure_value(op, value)?;
    ui.refresh(&layout);
    Ok(ok_text)
}

/// The toggle's word for the status (`value` is the checkbox's `"true"`/`"false"`).
fn on_off(value: &str) -> &'static str {
    if value.trim() == "true" {
        "on"
    } else {
        "off"
    }
}

/// The human text of a watermark value — the plain text, or the JSON spec's `text` field
/// (the panel composes the spec when a look field is set).
fn watermark_text(value: &str) -> String {
    match value.trim().parse::<serde_json::Value>() {
        Ok(serde_json::Value::Object(map)) => map
            .get("text")
            .and_then(|t| t.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| value.trim().to_string()),
        _ => value.trim().to_string(),
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon buttons open the panel in their mode; a valued dispatch runs the op.
        ("editHeader", None) => open_panel("header", "editHeader ok (type the header text)"),
        ("editFooter", None) => open_panel("footer", "editFooter ok (type the footer text)"),
        ("watermark", None) => open_panel("watermark", "watermark ok (type the watermark text)"),
        (command, Some(value)) => {
            let out = apply(ui, command, value);
            if out.is_ok() {
                close_panel();
                crate::editor::focus_input();
            }
            out
        }
        // The bare removes/toggle/close need no panel (there is nothing to type).
        ("removeHeader", None) => apply(ui, "removeHeader", ""),
        ("removeFooter", None) => apply(ui, "removeFooter", ""),
        ("closeHeaderFooter", None) => apply(ui, "closeHeaderFooter", ""),
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// Show the panel in `mode`; `text` is the status to show when that worked.
fn open_panel(mode: &'static str, text: &'static str) -> Result<String, String> {
    let shown = STATE.with(|s| {
        if let Some((open, m, _)) = *s.borrow() {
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
        Err("the headers panel is not mounted".into())
    }
}

fn close_panel() {
    STATE.with(|s| {
        if let Some((open, _, _)) = *s.borrow() {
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
.ops-panel#ops-headers { display: none; position: absolute; top: 150px; left: 0; z-index: 100;
  width: 280px; padding: 10px; box-sizing: border-box; background: var(--wo-bg-panel, #f9f9f9);
  border: 1px solid #ccc; border-radius: 4px; box-shadow: 0 4px 8px rgba(0, 0, 0, 0.1);
  font-family: sans-serif; font-size: 12px; color: #222; }
.ops-panel#ops-headers.open { display: block; }
.hd-title { margin: 0 0 8px; font-size: 12px; font-weight: 600; }
.hd-row { display: flex; gap: 6px; }
.hd-input { flex: 1; min-width: 0; height: 24px; padding: 0 6px; border: 1px solid #b5b5b5;
  border-radius: 3px; font: inherit; font-size: 13px; }
.hd-input:focus { outline: 1px solid #2f6fed; }
.hd-btn { padding: 0 10px; height: 24px; font: inherit; color: inherit; background: #fff;
  border: 1px solid #ccc; border-radius: 3px; cursor: pointer; }
.hd-btn:hover { background: #eef3fb; }
.hd-look { margin-top: 6px; }
.hd-look .hd-num { flex: 1; min-width: 54px; max-width: 84px; }
.hd-note { margin: 8px 0 0; color: #666; }";
    let open = RwSignal::new(false);
    let mode = RwSignal::new("header");
    let value = RwSignal::new(String::new());
    // X4-WIRE: the watermark's named depth fields (font / size pt / colour) — the census
    // gap "no font/size/color/semitransparency fields"; the op's WatermarkSpec carries
    // them. Everything unnamed keeps Word's watermark look (72 pt light grey).
    let wm_font = RwSignal::new(String::new());
    let wm_size = RwSignal::new(String::new());
    let wm_color = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, mode, value)));

    let status = ui.status;
    let submit = move || {
        let m = mode.get();
        let command: &'static str = match m {
            "footer" => "editFooter",
            "watermark" => "watermark",
            _ => "editHeader",
        };
        // Watermark + at least one named look field: the JSON spec (`{text, font?, size?,
        // color?}`) — the plain-text contract stays for a bare text watermark.
        let value_out = if m == "watermark" {
            let font = wm_font.get().trim().to_string();
            let size = wm_size.get().trim().to_string();
            let color = wm_color.get().trim().to_string();
            if font.is_empty() && size.is_empty() && color.is_empty() {
                value.get()
            } else {
                let mut spec = serde_json::json!({ "text": value.get() });
                if !font.is_empty() {
                    spec["font"] = serde_json::json!(font);
                }
                if !size.is_empty() {
                    match size.parse::<f32>() {
                        Ok(pt) if pt > 0.0 => spec["size"] = serde_json::json!(pt),
                        _ => spec["size"] = serde_json::json!(size),
                    }
                }
                if !color.is_empty() {
                    spec["color"] = serde_json::json!(color);
                }
                spec.to_string()
            }
        } else {
            value.get()
        };
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value: Some(value_out),
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
    };
    let on_input = move |e: web_sys::Event| value.set(event_target_value(&e));
    // Enter in the input submits; Escape closes from wherever the focus is (the ribbon button
    // that opened the panel keeps it).
    let on_keydown = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" {
            submit();
        }
    };
    let on_escape = move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    };
    let _ = window_event_listener("keydown", on_escape);
    // A panel that asks for text takes the keyboard once it is on screen.
    let open_changed = move || {
        if open.get() {
            let focus = wasm_bindgen::closure::Closure::once_into_js(move || {
                let _ = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("headers-value"))
                    .map(|e| e.dyn_into::<web_sys::HtmlElement>().map(|t| t.focus()));
            });
            let _ = web_sys::window()
                .map(|w| w.request_animation_frame(focus.unchecked_ref::<js_sys::Function>()));
        }
    };
    Effect::new(open_changed);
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
            .closest("#ops-headers, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-headers" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="hd-title">{move || match mode.get() {
                "footer" => "Edit footer",
                "watermark" => "Watermark",
                _ => "Edit header",
            }}</p>
            <div class="hd-row">
                <input id="headers-value" class="hd-input"
                    placeholder=move || match mode.get() {
                        "footer" => "Footer text".to_string(),
                        "watermark" => "Watermark text (DRAFT, CONFIDENTIAL …)".to_string(),
                        _ => "Header text".to_string(),
                    }
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="hd-btn" id="headers-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            <Show when=move || mode.get() == "watermark">
                <div class="hd-row hd-look">
                    <input id="watermark-font" class="hd-input" placeholder="Font (e.g. Arial)"
                        title="The watermark run's face — empty keeps Word's watermark look"
                        prop:value=move || wm_font.get()
                        on:input=move |e: web_sys::Event| wm_font.set(event_target_value(&e))/>
                    <input id="watermark-size" class="hd-input hd-num" type="number" step="1" min="8"
                        placeholder="Size (pt)"
                        title="The watermark's size in points — empty keeps the 72 pt watermark"
                        prop:value=move || wm_size.get()
                        on:input=move |e: web_sys::Event| wm_size.set(event_target_value(&e))/>
                    <input id="watermark-color" class="hd-input hd-num" placeholder="Colour (hex)"
                        title="The watermark run's colour as hex (e.g. C0C0C0) — empty keeps the silver"
                        prop:value=move || wm_color.get()
                        on:input=move |e: web_sys::Event| wm_color.set(event_target_value(&e))/>
                </div>
            </Show>
            <p class="hd-note">{move || match mode.get() {
                "footer" => "The text becomes the footer (word/footer1.xml).".to_string(),
                "watermark" => "Large grey text in the header — behind every page.".to_string(),
                _ => "The text becomes the header (word/header1.xml).".to_string(),
            }}</p>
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

    /// The bare edit buttons open the panel (or say it is not mounted); the bare
    /// removes/toggle/close run without one; the valued paths pass the engine's honest reasons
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
            exec(&cmd("editHeader", None), &ui()),
            Some(Err("the headers panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("editFooter", None), &ui()),
            Some(Err("the headers panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("watermark", None), &ui()),
            Some(Err("the headers panel is not mounted".into()))
        );
        // The panel-less refusals come straight from the engine (a footer where none is).
        assert_eq!(
            exec(&cmd("removeFooter", None), &ui()),
            Some(Err("there is no footer to remove".into()))
        );
        assert_eq!(
            exec(&cmd("removeHeader", None), &ui()),
            Some(Err("there is no header to remove".into()))
        );
        assert_eq!(
            exec(&cmd("differentFirstPage", Some("yes")), &ui()),
            Some(Err("the toggle sends `true` or `false`".into()))
        );
        assert_eq!(
            exec(&cmd("watermark", Some("   ")), &ui()),
            Some(Err("type the watermark text".into()))
        );
        assert!(!panel_mounted());
    }

    /// The binding the panel submits through: the header/footer/watermark land in the model's
    /// `HeaderFooter { blocks }`, the toggles in the verbatim sectPr, the remove clears the
    /// region. (The panel's own path — refresh, focus — needs the DOM: the browser gate covers
    /// it.)
    #[test]
    fn the_binding_edits_the_furniture() {
        let ui = ui();
        let model = || {
            serde_json::from_str::<serde_json::Value>(&ui.doc().model().expect("model"))
                .expect("json")
        };
        ui.doc()
            .structure_value("edit-header", "Confidential")
            .expect("header");
        assert_eq!(
            model()["header"]["blocks"][0]["runs"][0]["text"],
            "Confidential"
        );
        ui.doc()
            .structure_value("edit-footer", "page footer")
            .expect("footer");
        assert_eq!(
            model()["footer"]["blocks"][0]["runs"][0]["text"],
            "page footer"
        );
        // The watermark replaces its own paragraph and keeps the header's text.
        ui.doc()
            .structure_value("set-watermark", "DRAFT")
            .expect("watermark");
        let m = model();
        assert_eq!(m["header"]["blocks"][0]["runs"][0]["text"], "Confidential");
        assert_eq!(m["header"]["blocks"][1]["runs"][0]["text"], "DRAFT");
        assert_eq!(m["header"]["blocks"][1]["runs"][0]["color"], "C0C0C0");
        // The toggles land in the verbatim sectPr (the typed model has no flags).
        ui.doc()
            .structure_value("different-first-page", "true")
            .expect("toggle");
        assert!(
            model()["raw_sect_pr"]
                .as_str()
                .expect("sectPr")
                .contains("<w:titlePg/>"),
            "{}",
            model()["raw_sect_pr"]
        );
        // A region that is there goes; one that is not is refused, honestly.
        ui.doc()
            .structure_value("remove-header", "")
            .expect("remove");
        ui.doc()
            .structure_value("remove-footer", "")
            .expect("remove");
        let m = model();
        assert!(m["header"].is_null() && m["footer"].is_null());
        // With the regions gone, the removes are refused (and close still answers).
        assert_eq!(
            ui.doc()
                .structure_value("remove-header", "")
                .expect_err("refused"),
            "there is no header to remove"
        );
        ui.doc()
            .structure_value("close-header-footer", "")
            .expect("close");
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

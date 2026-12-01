//! Shapes (`ribbon::ops`): the Insert tab's media and text objects — `image` (Insert > Picture),
//! `equation` (Insert > Equation), and the floating objects the engine refuses honestly:
//! `insertShape` (Insert > Shape), `textBox` (Insert > Text Box), `textArt` (Insert > Text Art).
//!
//! `textBox` (Insert > Text Box) and `textArt` (Insert > Text Art) are engine structure ops too:
//! `insert-text-box` lands the text as a bordered paragraph (the model's own `w:pBdr`, drawn as a
//! box), `insert-text-art` lands it as 36-pt bold coloured type — both after the caret paragraph,
//! visible, editable, round-tripped. The engine's layout now also draws a run's inline picture.
//!
//! `image` and `equation` are engine structure ops that take a value (`Doc::structure_value`):
//! `insert-image` takes the picture's bytes (a `data:` URL or base64 PNG / JPEG / GIF / BMP),
//! reads the native size and lands a `DocxImage` block after the caret paragraph — the layout
//! engine places it, the painter draws it (images first, behind the text); `insert-equation`
//! takes the equation in its linear form and lands it as OMML (`m:oMathPara`) on its own
//! paragraph, drawn as that linear text (the model has no 2-D math layout). The bare ribbon
//! buttons open this panel (mode `image` / `equation`); Enter (or Apply) runs the op and the
//! panel closes — like [`super::links::Panel`].
//!
//! `insertShape` answers the engine's honest refusal (no panel): a shape is a floating drawing
//! the model keeps only as raw `<w:drawing>` XML on a run and has no primitive to build one.
//!
//! PENDING (take over when the engine can): `insertChart`, `insertSmartArt`, `alignObjects`,
//! `bringForward`, `sendBackward`, `groupObjects`, `mergeShapes`, `wrapping`, `drawEraser` and
//! the chart commands (see `ops::UNAVAILABLE`).
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["image", "insertShape", "textBox", "textArt", "equation"];

/// (command, honest gap) for the floating objects. `lib.rs` prefixes `"<command> failed — "`,
/// so a gap must NOT start with the command name and must not claim ` ok ` (ADR-F4).
const HONEST_ERRS: &[(&str, &str)] = &[
    (
        "insertShape",
        "the renderer lays out no shapes — a shape is a floating drawing the model keeps as raw XML and never draws",
    ),
];

type PanelState = RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>, RwSignal<String>)>>;

thread_local! {
    /// `(open, mode, value)` of the one panel — `mode` is `"image"` or `"equation"`.
    static STATE: PanelState = const { RefCell::new(None) };
}

/// The `#status` text of a value — `Ok` means the engine did it.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    match command {
        "image" => {
            let layout = ui.doc().structure_value("insert-image", value)?;
            ui.refresh(&layout);
            match inserted_picture(ui.doc()) {
                Some((w, h)) => Ok(format!(
                    "image ok (inserted a {w}×{h} px picture after the caret)"
                )),
                None => Ok("image ok (inserted the picture after the caret)".into()),
            }
        }
        "equation" => {
            let layout = ui.doc().structure_value("insert-equation", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "equation ok (inserted \"{}\" as OMML — shown in its linear form)",
                value.trim()
            ))
        }
        "textBox" => {
            let layout = ui.doc().structure_value("insert-text-box", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "textBox ok (inserted \"{}\" as a framed paragraph after the caret)",
                value.trim()
            ))
        }
        "textArt" => {
            let layout = ui.doc().structure_value("insert-text-art", value)?;
            ui.refresh(&layout);
            Ok(format!(
                "textArt ok (inserted \"{}\" as 36-pt bold type after the caret)",
                value.trim()
            ))
        }
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        other => Err(format!("internal: `{other}` is owned but not dispatched")),
    }
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !OWNED.contains(&cmd.command) {
        return None;
    }
    // A shape needs no panel, valued or not: the engine's refusal is the whole answer.
    if let Some(gap) = honest_err(cmd.command) {
        return Some(Err(gap.to_string()));
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon buttons open the panel in their mode; a valued dispatch runs the op.
        ("image", None) => open_panel(
            "image",
            "image ok (paste the picture as a data URL or base64 PNG, JPEG, GIF or BMP)",
        ),
        ("equation", None) => open_panel(
            "equation",
            "equation ok (type the equation in its linear form, e.g. E=mc^2)",
        ),
        ("textBox", None) => open_panel("textBox", "textBox ok (type the text box's text)"),
        ("textArt", None) => open_panel("textArt", "textArt ok (type the WordArt text)"),
        (command, Some(value)) => {
            let out = apply(ui, command, value);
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

/// The engine command a panel mode dispatches. Leptos signals hand out `&'static str` borrowed
/// from the `open_panel` literal, so the match is total over the four modes.
fn command_of(mode: &'static str) -> &'static str {
    match mode {
        "equation" | "textBox" | "textArt" => mode,
        _ => "image",
    }
}

/// The gap for `command`, if it is a floating object the engine cannot lay out.
fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

/// The picture the op just landed, `(width, height)` in px, read back from the model: the
/// image block right after the caret's paragraph (where `insert-image` puts it). `None` when
/// the model does not show one there — the status then says less, never more.
fn inserted_picture(doc: crate::ribbon::engine::Doc) -> Option<(u64, u64)> {
    let model: serde_json::Value = serde_json::from_str(&doc.model().ok()?).ok()?;
    let cursor: serde_json::Value =
        serde_json::from_str(&wo_renderer_wasm::get_cursor_position(doc.handle())).ok()?;
    let blocks = model["blocks"].as_array()?;
    let at = (cursor["para"].as_u64()? as usize + 1).min(blocks.len().checked_sub(1)?);
    let image = &blocks[at];
    Some((
        image["width_emu"].as_u64()? / 9525,
        image["height_emu"].as_u64()? / 9525,
    ))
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
        Err("the shapes panel is not mounted".into())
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
.ops-panel#ops-shapes { display: none; position: absolute; top: 150px; left: 0; z-index: 100;
  width: 320px; padding: 10px; box-sizing: border-box; background: var(--wo-bg-panel, #f9f9f9);
  border: 1px solid #ccc; border-radius: 4px; box-shadow: 0 4px 8px rgba(0, 0, 0, 0.1);
  font-family: sans-serif; font-size: 12px; color: #222; }
.ops-panel#ops-shapes.open { display: block; }
.sh-title { margin: 0 0 8px; font-size: 12px; font-weight: 600; }
.sh-row { display: flex; gap: 6px; }
.sh-input { flex: 1; min-width: 0; height: 24px; padding: 0 6px; border: 1px solid #b5b5b5;
  border-radius: 3px; font: inherit; font-size: 13px; }
.sh-input:focus { outline: 1px solid #2f6fed; }
.sh-btn { padding: 0 10px; height: 24px; font: inherit; color: inherit; background: #fff;
  border: 1px solid #ccc; border-radius: 3px; cursor: pointer; }
.sh-btn:hover { background: #eef3fb; }
.sh-note { margin: 8px 0 0; color: #666; }";
    let open = RwSignal::new(false);
    let mode = RwSignal::new("image");
    let value = RwSignal::new(String::new());
    STATE.with(|s| *s.borrow_mut() = Some((open, mode, value)));

    let status = ui.status;
    let submit = move || {
        let command: &'static str = command_of(mode.get());
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value: Some(value.get()),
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
                    .and_then(|d| d.get_element_by_id("shapes-value"))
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
            .closest("#ops-shapes, button, [role=tab]")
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
        <div class="ops-panel" id="ops-shapes" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="sh-title">{move || match mode.get() {
                "equation" => "Insert equation",
                "textBox" => "Insert text box",
                "textArt" => "Insert WordArt",
                _ => "Insert picture",
            }}</p>
            <div class="sh-row">
                <input id="shapes-value" class="sh-input"
                    placeholder=move || match mode.get() {
                        "equation" => "E=mc^2".to_string(),
                        "textBox" | "textArt" => "Type the text".to_string(),
                        _ => "data:image/png;base64,… (or base64)".to_string(),
                    }
                    prop:value=move || value.get()
                    on:input=on_input on:keydown=on_keydown/>
                <button class="sh-btn" id="shapes-apply" on:click=move |_| submit()>"Apply"</button>
            </div>
            <p class="sh-note">{move || match mode.get() {
                "equation" => "Lands after the caret paragraph as OMML; drawn in its linear form.".to_string(),
                "textBox" => "Lands after the caret paragraph as a framed paragraph.".to_string(),
                "textArt" => "Lands after the caret paragraph as 36-pt bold coloured type.".to_string(),
                _ => "Lands after the caret paragraph at its native size (PNG, JPEG, GIF, BMP).".to_string(),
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

    /// A 1×1 PNG (one opaque pixel) as a data URL — the smallest picture the engine accepts.
    const PNG_1X1: &str =
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

    /// Every honest arm is honest (ADR-F4): never the command name first, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in HONEST_ERRS.iter().copied() {
            assert!(!msg.starts_with(command), "{command}: {msg:?}");
            assert!(!msg.contains(" ok "), "{command}: {msg:?}");
        }
    }

    /// The bare picture / equation / text-box / WordArt buttons open the panel (or say it is
    /// not mounted), a shape answers the engine's refusal without one, a bad value is refused and
    /// passed through as the honest reason, and nothing else is our business.
    #[test]
    fn dispatch_without_a_panel() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui()).is_none());
        assert_eq!(
            exec(&cmd("image", None), &ui()),
            Some(Err("the shapes panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("equation", None), &ui()),
            Some(Err("the shapes panel is not mounted".into()))
        );
        // The text box and WordArt buttons open the panel too (real engine ops since the
        // engine learned to lay them out).
        for command in ["textBox", "textArt"] {
            assert_eq!(
                exec(&cmd(command, None), &ui()),
                Some(Err("the shapes panel is not mounted".into())),
                "{command}"
            );
        }
        for (command, gap) in HONEST_ERRS.iter().copied() {
            assert_eq!(
                exec(&cmd(command, None), &ui()),
                Some(Err(gap.to_string())),
                "{command}"
            );
            // A valued dispatch of a floating object is the same refusal.
            assert_eq!(
                exec(&cmd(command, Some("rectangle")), &ui()),
                Some(Err(gap.to_string())),
                "{command}"
            );
        }
        // A URL is not the bytes; a blank equation is refused — by the engine, by name.
        assert_eq!(
            exec(&cmd("image", Some("https://example.com/cat.png")), &ui()),
            Some(Err(
                "the picture is not base64 data (paste a data URL or base64 bytes)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("image", Some("   ")), &ui()),
            Some(Err(
                "the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)".into()
            ))
        );
        assert_eq!(
            exec(&cmd("equation", Some("  ")), &ui()),
            Some(Err(
                "type the equation (its linear form, e.g. E=mc^2)".into()
            ))
        );
        assert!(!panel_mounted());
    }

    /// The binding the panel submits through: the picture lands as a `DocxImage` block after
    /// the caret paragraph (the status reads its size back from the model), the equation as a
    /// math marker run. (The panel's own path — refresh, focus — needs the DOM: the browser
    /// gate covers it.)
    #[test]
    fn the_binding_inserts_a_picture_and_an_equation() {
        let ui = ui();
        let model = || {
            serde_json::from_str::<serde_json::Value>(&ui.doc().model().expect("model"))
                .expect("json")
        };
        ui.doc().insert_text("abc").expect("type");
        assert_eq!(inserted_picture(ui.doc()), None, "no picture yet");
        ui.doc()
            .structure_value("insert-image", PNG_1X1)
            .expect("picture");
        assert_eq!(inserted_picture(ui.doc()), Some((1, 1)), "the status' size");
        let m = model();
        let typed: String = m["blocks"][0]["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["text"].as_str().unwrap())
            .collect();
        assert_eq!(typed, "abc");
        assert_eq!(m["blocks"][1]["kind"], "image");
        assert_eq!(m["blocks"][1]["width_emu"], 9525);
        assert_eq!(m["blocks"][1]["height_emu"], 9525);
        assert_eq!(m["blocks"][1]["wrap_mode"], "inline");
        assert!(m["blocks"][1]["bytes"].as_array().unwrap().len() > 50);

        ui.doc()
            .structure_value("insert-equation", "  E=mc^2  ")
            .expect("equation");
        let m = model();
        // After the picture, the caret still on "abc": the equation lands right after it,
        // before the picture.
        assert_eq!(m["blocks"][1]["runs"][0]["text"], "E=mc^2");
        assert_eq!(m["blocks"][1]["runs"][0]["math"]["linear_text"], "E=mc^2");
        assert!(m["blocks"][1]["runs"][0]["math"]["verbatim"]
            .as_str()
            .unwrap()
            .starts_with("<m:oMathPara><m:oMath>"));
        assert_eq!(m["blocks"][2]["kind"], "image");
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

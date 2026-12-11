//! Para deco (`ribbon::ops`): `shading`, `borders` — Home > Paragraph.
//!
//! Both are ribbon Buttons without a value: they open `#ops-para-deco` with the mode's choices.
//! A choice formats the caret's — or the selection's — paragraph(s) straight through the
//! engine's paragraph format keys (`{"shading": "<hex>"}` / `{"borders": "<preset>"}`, see
//! `wo_renderer_wasm`'s `apply_para_formatting`) and repaints. Word's All and Grid add a bar
//! BETWEEN paragraphs; the model has none, so they draw the same box as Box — the panel says so.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["shading", "borders"];

/// Word-like shading swatches (`w:shd w:fill`, hex without `#`): grey, then the bright row.
pub const SWATCHES: [(&str, &str); 8] = [
    ("D9D9D9", "Grey"),
    ("FF0000", "Red"),
    ("FFC000", "Orange"),
    ("FFFF00", "Yellow"),
    ("00B050", "Green"),
    ("0070C0", "Blue"),
    ("7030A0", "Purple"),
    ("002060", "Dark Blue"),
];

/// The border presets. Box, All and Grid all draw the four sides here — the model has no
/// "between" bar (Word's All and Grid add one between paragraphs).
pub const PRESETS: [(&str, &str); 4] = [
    ("none", "None"),
    ("box", "Box"),
    ("all", "All"),
    ("grid", "Grid"),
];

thread_local! {
    /// The panel's open state and its mode (`"shading"` | `"borders"`), created by [`Panel`].
    static STATE: std::cell::Cell<Option<(RwSignal<bool>, RwSignal<&'static str>)>> =
        const { std::cell::Cell::new(None) };
}

/// The value → the engine's format JSON. `None` for anything but a colour (`#` optional) or a
/// known preset — the caller refuses it honestly instead of storing nonsense.
pub fn format_json(command: &str, value: &str) -> Option<String> {
    let hex = value.trim_start_matches('#');
    let is_hex = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    match command {
        "shading" if value == "none" || is_hex => Some(format!(r#"{{"shading":"{value}"}}"#)),
        "borders" if PRESETS.iter().any(|(p, _)| *p == value) => {
            Some(format!(r#"{{"borders":"{value}"}}"#))
        }
        _ => None,
    }
}

/// The `#status` text of a choice — the frozen spelling the gate checks word for word.
pub fn choice_status(command: &str, value: &str) -> String {
    if command == "shading" {
        if value == "none" {
            "shading ok (none)".into()
        } else {
            format!(
                "shading ok (#{})",
                value.trim_start_matches('#').to_ascii_lowercase()
            )
        }
    } else {
        format!("borders ok ({value})")
    }
}

/// The `#status` text of the button (no value): the panel opens.
fn picker_status(command: &str) -> &'static str {
    if command == "shading" {
        "shading ok (pick a color)"
    } else {
        "borders ok (pick a preset)"
    }
}

/// The honest refusal for a value that is not a colour / preset.
fn unknown(command: &str, value: &str) -> String {
    let what = if command == "shading" {
        "shading colour"
    } else {
        "border preset"
    };
    format!("unknown {what} `{value}`")
}

/// Format the paragraph(s) at the caret / selection through the engine and repaint. `exec`
/// and the panel share this one path so they cannot drift apart.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    let Some(json) = format_json(command, value) else {
        return Err(unknown(command, value));
    };
    let setup = ui.doc().page_setup();
    let layout = wo_renderer_wasm::apply_formatting(
        ui.doc,
        &json,
        setup.size,
        setup.orientation,
        setup.margin_pt,
    )?;
    ui.refresh(&layout);
    close_panel();
    crate::editor::focus_input();
    Ok(choice_status(command, value))
}

fn close_panel() {
    if let Some((open, _)) = STATE.with(std::cell::Cell::get) {
        open.set(false);
    }
}

/// The button (no value): open the panel in this mode. The panel must be mounted.
fn open_panel(command: &'static str) -> Result<String, String> {
    let Some((open, mode)) = STATE.with(std::cell::Cell::get) else {
        return Err("the paragraph-decoration panel is not mounted".into());
    };
    mode.set(command);
    open.set(true);
    Ok(picker_status(command).into())
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match (cmd.command, cmd.value.as_deref()) {
        ("shading" | "borders", Some(value)) => apply(ui, cmd.command, value),
        (command, None) => open_panel(command),
        // A name in OWNED without an arm above would silently fall through — never let that
        // pass as a fake success or as `None` (which would steal the command from no one).
        _ => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    const CSS: &str = include_str!("../../../styles/ops-para-deco.css");
    let open = RwSignal::new(false);
    let mode = RwSignal::new("shading");
    STATE.with(|s| s.set(Some((open, mode))));

    let status = ui.status;
    let pick = move |command: &'static str, value: &'static str| {
        status.set(match apply(&ui, command, value) {
            Ok(text) => text,
            Err(e) => format!("{command} failed — {e}"),
        });
    };

    // Escape and a click anywhere else close the panel (the ribbon's own dispatch runs after
    // the click event, so opening it still sticks).
    let on_keydown = move |e: Event| {
        let keyboard_event = e.dyn_into::<web_sys::KeyboardEvent>().unwrap();
        if keyboard_event.key() == "Escape" {
            open.set(false);
        }
    };
    let on_click_outside = move |e: Event| {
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
            .closest("#ops-para-deco, button, [role=tab]")
            .ok()
            .flatten()
            .is_none()
        {
            open.set(false);
        }
    };
    let _ = window_event_listener("click", on_click_outside);
    let _ = window_event_listener("keydown", on_keydown);

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-para-deco" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="pd-title">{move || if mode.get() == "shading" { "Paragraph shading" } else { "Paragraph borders" }}</p>
            <Show when=move || mode.get() == "shading" fallback=move || view! {
                <div class="pd-borders">
                    {PRESETS.into_iter().map(|(preset, label)| {
                        view! { <button class="pd-border" data-preset=preset title=label
                            on:click=move |_| pick("borders", preset)>{label}</button> }
                    }).collect_view()}
                </div>
                <p class="pd-note">"Box, All and Grid draw the same four lines here: this editor has no bar between paragraphs."</p>
            }>
                <div class="pd-swatches">
                    {SWATCHES.into_iter().map(|(fill, label)| {
                        view! { <button class="pd-swatch" data-fill=fill title=label
                            style=format!("background-color: #{fill}")
                            on:click=move |_| pick("shading", fill) /> }
                    }).collect_view()}
                    // Word's "No Color": `none` removes the shading (OOXML `w:shd`).
                    <button class="pd-swatch pd-none" data-fill="none" title="No Color"
                        on:click=move |_| pick("shading", "none") />
                </div>
            </Show>
        </div>
    }
}

/// A window listener that lives as long as the page (same helper as `font.rs`; `Err` off the
/// wasm target, where there is no window — host tests ignore it).
fn window_event_listener<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(Event)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{:?}", e))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::PageView;
    use crate::ribbon::engine::Doc;
    use crate::ribbon::ops::Ui;

    fn cmd(command: &'static str, value: Option<&str>) -> Cmd {
        Cmd {
            id: "x",
            command,
            value: value.map(|v| v.to_string()),
        }
    }

    /// A `Ui` on a real, freshly opened document.
    fn ui() -> (Doc, Ui) {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        let ui = Ui {
            doc: d.handle(),
            view: PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        };
        (d, ui)
    }

    /// Only a colour (`#` optional) or `none` reaches the engine as shading; only the four
    /// presets reach it as borders. The JSON is the engine's paragraph-format spelling.
    #[test]
    fn format_json_takes_colours_and_presets_only() {
        assert_eq!(
            format_json("shading", "#FFFF00").as_deref(),
            Some(r##"{"shading":"#FFFF00"}"##)
        );
        assert_eq!(
            format_json("shading", "d9d9d9").as_deref(),
            Some(r#"{"shading":"d9d9d9"}"#)
        );
        assert_eq!(
            format_json("shading", "none").as_deref(),
            Some(r#"{"shading":"none"}"#)
        );
        assert!(format_json("shading", "zzzzzz").is_none());
        assert!(format_json("shading", "fff").is_none());
        assert!(format_json("shading", "").is_none());
        for preset in ["none", "box", "all", "grid"] {
            let want = format!(r#"{{"borders":"{preset}"}}"#);
            assert_eq!(
                format_json("borders", preset).as_deref(),
                Some(want.as_str())
            );
        }
        assert!(format_json("borders", "thick").is_none());
        assert!(format_json("borders", "none ").is_none());
        assert!(format_json("bold", "#FFFF00").is_none());
    }

    /// The status texts are a frozen contract (ADR-F4): the command, `ok`, and what really
    /// happened — the lower-case hex with `#` for a colour, the preset name for borders.
    #[test]
    fn status_texts_are_frozen() {
        assert_eq!(choice_status("shading", "FFFF00"), "shading ok (#ffff00)");
        assert_eq!(choice_status("shading", "#00B050"), "shading ok (#00b050)");
        assert_eq!(choice_status("shading", "none"), "shading ok (none)");
        assert_eq!(choice_status("borders", "box"), "borders ok (box)");
        assert_eq!(choice_status("borders", "none"), "borders ok (none)");
        assert_eq!(picker_status("shading"), "shading ok (pick a color)");
        assert_eq!(picker_status("borders"), "borders ok (pick a preset)");
        for (command, text) in [
            ("shading", unknown("shading", "zzz")),
            ("borders", unknown("borders", "thick")),
        ] {
            assert!(!text.starts_with(command), "{text:?}");
            assert!(!text.contains(" ok "), "{text:?}");
        }
        assert!(unknown("shading", "zzz").contains("`zzz`"));
    }

    /// Without the panel a bare button says so honestly, and a value that is not a colour /
    /// preset is refused BEFORE the engine. (A good value repaints — js-sys, wasm target only —
    /// and is proven by gate/deco.cjs on the raster.)
    #[test]
    fn dispatch_without_a_panel() {
        let (_d, ui) = ui();
        assert_eq!(
            exec(&cmd("shading", None), &ui),
            Some(Err("the paragraph-decoration panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("borders", None), &ui),
            Some(Err("the paragraph-decoration panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("shading", Some("nope")), &ui),
            Some(Err("unknown shading colour `nope`".into()))
        );
        assert_eq!(
            exec(&cmd("borders", Some("thick")), &ui),
            Some(Err("unknown border preset `thick`".into()))
        );
        // A command that is not ours is none of our business.
        assert_eq!(exec(&cmd("bold", None), &ui), None);
    }
}

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::Event;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None`. These are the names the generated spec dispatches for the Home > Font controls
/// (`word-ribbon.ts` `onChange`), and `lib.rs` asks this module BEFORE the engine for them so
/// the status can say what the engine actually did (`20 pt`, `Aptos — no embedded face …`).
pub const OWNED: &[&str] = &["fontFamily", "fontSize", "highlight", "textColor"];

const EMBEDDED: &[&str] = &["Liberation Sans"];

thread_local! {
    static OPEN: std::cell::Cell<Option<RwSignal<bool>>> = const { std::cell::Cell::new(None) };
    static ACTIVE_COLOR: std::cell::Cell<Option<RwSignal<&'static str>>> = const { std::cell::Cell::new(None) };
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    match cmd.command {
        "fontSize" => {
            let val = cmd.value.as_deref().unwrap_or("");
            if val.is_empty() {
                return Some(Ok("font-size: unchanged".into()));
            }
            if let Some(pt) = parse_pt(val) {
                let res = ui.doc().exec(
                    &Cmd {
                        id: "font-size",
                        command: "fontSize",
                        value: Some(pt.to_string()),
                    },
                    &ui.pressed,
                );

                match res {
                    Ok(Some(layout)) => {
                        ui.refresh(&layout);
                        Some(Ok(format!("font-size ok ({pt} pt)")))
                    }
                    Ok(None) => Some(Err("not an engine op".into())),
                    Err(e) => Some(Err(e)),
                }
            } else {
                Some(Err("bad size".into()))
            }
        }
        "fontFamily" => {
            let val = cmd.value.as_deref().unwrap_or("");
            if val.is_empty() {
                return None;
            }
            let res = ui.doc().exec(
                &Cmd {
                    id: "font-family",
                    command: "fontFamily",
                    value: Some(val.to_string()),
                },
                &ui.pressed,
            );

            match res {
                Ok(Some(layout)) => {
                    ui.refresh(&layout);
                    let status = if EMBEDDED.contains(&val) {
                        format!("font-family ok ({val})")
                    } else {
                        format!(
                            "font-family ok ({val} — no embedded face, rendered with the fallback)"
                        )
                    };
                    Some(Ok(status))
                }
                Ok(None) => Some(Err("not an engine op".into())),
                Err(e) => Some(Err(e)),
            }
        }
        "textColor" | "highlight" => {
            let Some(open) = OPEN.with(|c| c.get()) else {
                return Some(Err("panel not mounted".into()));
            };
            let Some(active) = ACTIVE_COLOR.with(|c| c.get()) else {
                return Some(Err("panel not mounted".into()));
            };
            open.set(true);
            active.set(if cmd.command == "textColor" {
                "textColor"
            } else {
                "highlight"
            });
            // One text per picker. The dead-command sweep classifies a control by its status
            // CHANGING: after text-color's "pick a color", the same text for highlight-color read
            // as NO-DISPATCH although the panel opened (sweep 2026-11-28).
            Some(Ok(picker_status(cmd.command).into()))
        }
        _ => Some(Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        ))),
    }
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// The `#status` text after a highlight swatch. Exact ok when the fresh raster really shows
/// the fill behind the glyphs; `none` (Word's "No Color", `w:highlight w:val="none"`) says so;
/// anything else states the truth — stored on the run, but nothing painted.
fn highlight_status(hex: &str, painted: bool) -> String {
    if hex == "none" {
        "highlight ok (none)".into()
    } else if painted {
        format!("highlight ok ({hex})")
    } else {
        format!("highlight ok ({hex} — stored, nothing painted)")
    }
}

/// The `#status` text of a picker button click (the panel opens; the swatch applies).
fn picker_status(command: &str) -> &'static str {
    if command == "textColor" {
        "pick a text color"
    } else {
        "pick a highlight color"
    }
}

/// The panel's `data-color` mode: which of the two pickers opened it.
fn panel_mode(command: &str) -> &'static str {
    if command == "textColor" {
        "text-color"
    } else {
        "highlight"
    }
}

fn parse_pt(s: &str) -> Option<u32> {
    s.strip_suffix("pt")?.parse::<u32>().ok()
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    let active_color = RwSignal::new("textColor");

    OPEN.with(|c| c.set(Some(open)));
    ACTIVE_COLOR.with(|c| c.set(Some(active_color)));

    let on_color_pick = move |hex: String| {
        let cmd_name = active_color.get();
        let id = if cmd_name == "textColor" {
            "text-color"
        } else {
            "highlight-color"
        };
        let engine_cmd = if cmd_name == "textColor" {
            "textColor"
        } else {
            "highlight"
        };

        let res = ui.doc().exec(
            &Cmd {
                id,
                command: engine_cmd,
                value: Some(hex.clone()),
            },
            &ui.pressed,
        );

        match res {
            Ok(Some(layout)) => {
                ui.refresh(&layout);
                if cmd_name == "textColor" {
                    ui.status.set(format!("text-color ok ({hex})"));
                } else {
                    // The engine paints the highlight behind the glyphs (wo-renderer-wasm
                    // layout.rs); the pixel count on the fresh raster proves the fill landed —
                    // or cleared ("none" = OOXML `w:highlight w:val="none"`).
                    let (w, h) = ui.view.pages.with(|p| p[0]);
                    let rgba = ui.doc().page_rgba(0, w, h).unwrap_or_default();
                    ui.status
                        .set(highlight_status(&hex, count_color_pixels(&rgba, &hex) >= 1));
                }
            }
            Ok(None) => {
                ui.status
                    .set(format!("{} failed — not an engine op", cmd_name));
            }
            Err(e) => {
                ui.status.set(format!("{} failed — {e}", cmd_name));
            }
        }
        open.set(false);
    };

    let colors = [
        "#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#ffff00", "#ff00ff", "#00ffff",
        "#808080", "#c0c0c0", "#800000", "#808000",
    ];

    let on_keydown = move |e: Event| {
        let keyboard_event = e.dyn_into::<web_sys::KeyboardEvent>().unwrap();
        if keyboard_event.key() == "Escape" {
            open.set(false);
        }
    };

    let on_click_outside = move |e: Event| {
        // Not every click target is an HtmlElement (an SVG, the document) — ignore those rather
        // than panic inside a window listener.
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
            .closest("#ops-font, button, [role=tab]")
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
        <div class="ops-panel" id="ops-font" class:open=move || open.get()
            data-color=move || panel_mode(active_color.get())>
            <p class="color-title">{move || if active_color.get() == "textColor" { "Text color" } else { "Highlight color" }}</p>
            <div class="color-palette">
                {colors.into_iter().map(|hex| {
                    let hex = hex.to_string();
                    let pick = on_color_pick;
                    view! {
                        <button class="color-btn" title=hex.clone() style=format!("background-color: {hex}")
                            on:click=move |_| pick(hex.clone())
                        />
                    }
                }).collect_view()}
                // Word's "No Color": highlight mode only (text color's automatic is the black
                // swatch). "none" is stored on the run — OOXML `w:highlight w:val="none"` —
                // and the layout paints no fill for it.
                <Show when=move || active_color.get() == "highlight">
                    <button class="color-btn color-none" title="none"
                        style="background-color: #ffffff; background-image: linear-gradient(135deg, transparent 44%, #ff0000 44%, #ff0000 56%, transparent 56%);"
                        on:click=move |_| on_color_pick("none".to_string())
                    />
                </Show>
            </div>
            <input type="color" class="color-input"
                on:input=move |e| {
                    let v = event_target_value(&e);
                    on_color_pick(v.to_lowercase());
                }
                on:change=move |e| {
                    let v = event_target_value(&e);
                    on_color_pick(v.to_lowercase());
                }
            />
        </div>
    }
}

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

fn count_color_pixels(rgba: &[u8], hex: &str) -> usize {
    if hex.len() != 7 {
        return 0;
    }
    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0);

    rgba.chunks(4)
        .filter(|p| {
            p.len() == 4
                && (p[0] as i16 - r as i16).abs() <= 40
                && (p[1] as i16 - g as i16).abs() <= 40
                && (p[2] as i16 - b as i16).abs() <= 40
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_pt() {
        assert_eq!(parse_pt("20pt"), Some(20));
        assert_eq!(parse_pt(""), None);
        assert_eq!(parse_pt("abc"), None);
    }

    #[test]
    fn test_pixel_tolerance() {
        let rgba = vec![
            255, 0, 0, 255, // Match #ff0000
            210, 10, 10, 255, // Match #ff0000 (within 40)
            100, 0, 0, 255, // No match
        ];
        let count = count_color_pixels(&rgba, "#ff0000");
        assert!(count >= 1);
    }

    /// The two pickers must not share a status text (the sweep reads an unchanged status as
    /// NO-DISPATCH) and the panel must say which of them opened it.
    #[test]
    fn test_picker_status_and_mode_are_distinct() {
        assert_eq!(picker_status("textColor"), "pick a text color");
        assert_eq!(picker_status("highlight"), "pick a highlight color");
        assert_ne!(picker_status("textColor"), picker_status("highlight"));
        assert_eq!(panel_mode("textColor"), "text-color");
        assert_eq!(panel_mode("highlight"), "highlight");
        assert_ne!(panel_mode("textColor"), panel_mode("highlight"));
    }

    /// The highlight status is the exact ok when the raster shows the fill, says `none` when
    /// it was cleared, and states the truth (stored, nothing painted) otherwise.
    #[test]
    fn test_highlight_status_is_exact_and_honest() {
        assert_eq!(highlight_status("#ffff00", true), "highlight ok (#ffff00)");
        assert_eq!(highlight_status("none", false), "highlight ok (none)");
        let stored = highlight_status("#ffff00", false);
        assert!(stored.starts_with("highlight ok (#ffff00"));
        assert!(stored.contains("nothing painted"));
        assert_ne!(
            highlight_status("#ffff00", true),
            highlight_status("#ffff00", false)
        );
    }

    /// "none" is not a countable color: the pixel scan must never mistake it for a fill.
    #[test]
    fn test_none_is_not_a_color() {
        let rgba = vec![255, 255, 0, 255, 255, 255, 0, 255];
        assert_eq!(count_color_pixels(&rgba, "none"), 0);
        assert_eq!(count_color_pixels(&rgba, "#ffff00"), 2);
    }
}

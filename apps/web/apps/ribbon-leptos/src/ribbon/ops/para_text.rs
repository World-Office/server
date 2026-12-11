//! Paragraph text (`ribbon::ops`): `changeCase` (Change Case ▾), `multilevelList` (Multilevel
//! List ▾) and `setTextDirection` (Text Direction ▾) — Home > Paragraph.
//!
//! All three are engine structure ops the host asks for by name (`Doc::structure`): the case
//! kinds are `change-case-<kind>`, the list levels `list-level-N` / `list-promote` /
//! `list-demote`, and the text direction is the existing `set-text-direction-<ltr|rtl>`. A
//! module-owned name is answered by the module — the ribbon's bare buttons open this panel,
//! a pick inside it (or a `Select` value) runs the op and the panel closes.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::RefCell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["changeCase", "multilevelList", "setTextDirection"];

/// The Change Case gallery: (kind, label) — the label is the status's word.
const CASES: [(&str, &str); 5] = [
    ("upper", "UPPERCASE"),
    ("lower", "lowercase"),
    ("title", "Capitalize Each Word"),
    ("sentence", "sENTENCE cASE"),
    ("toggle", "tOGGLE cASE"),
];

thread_local! {
    /// `(open, mode)` of the one panel — `mode` is `"case"` or `"list"`.
    static STATE: RefCell<Option<(RwSignal<bool>, RwSignal<&'static str>)>> = const { RefCell::new(None) };
}

/// The `#status` text of a pick — `Ok` means the engine did it.
fn apply(ui: &Ui, command: &str, value: &str) -> Result<String, String> {
    match command {
        "changeCase" => {
            let Some((kind, label)) = CASES.iter().find(|(k, _)| *k == value) else {
                return Err(format!("unknown case `{value}`"));
            };
            // A selection is consumed by the ranged apply — count it first.
            let chars = ui.doc().selected_text().chars().count();
            let layout = ui.doc().structure(&format!("change-case-{kind}"))?;
            ui.refresh(&layout);
            Ok(if chars > 0 {
                format!("changeCase ok ({label} — {chars} chars)")
            } else {
                format!("changeCase ok ({label} — word)")
            })
        }
        "multilevelList" => {
            let op = match value {
                "promote" => "list-promote".to_string(),
                "demote" => "list-demote".to_string(),
                level @ ("1" | "2" | "3" | "4") => format!("list-level-{level}"),
                other => return Err(format!("unknown list command `{other}`")),
            };
            let layout = ui.doc().structure(&op)?;
            ui.refresh(&layout);
            // The level actually reached (promote saturates at 1), read back from the model.
            let level = wo_renderer_wasm::get_caret_list_level(ui.doc)?;
            Ok(format!("multilevelList ok (level {level})"))
        }
        "setTextDirection" => {
            let (dir, note) = match value {
                "ltr" => ("ltr", ""),
                // Honest: the model stores `bidi`, the layout has no bidi — nothing moves yet.
                "rtl" => ("rtl", " — stored; text is still laid out left-to-right"),
                other => return Err(format!("unknown text direction `{other}`")),
            };
            let layout = ui.doc().structure(&format!("set-text-direction-{dir}"))?;
            ui.refresh(&layout);
            Ok(format!("setTextDirection ok ({dir}{note})"))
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
    Some(match (cmd.command, cmd.value.as_deref()) {
        // The bare ribbon button opens the panel; a valued dispatch runs the pick.
        ("changeCase", None) => open_panel("case", "changeCase ok (pick a case)"),
        ("multilevelList", None) => open_panel("list", "multilevelList ok (pick a level)"),
        (command, Some(value)) => {
            let out = apply(ui, command, value);
            if out.is_ok() {
                close_panel();
                crate::editor::focus_input();
            }
            out
        }
        ("setTextDirection", None) => Err("pick a text direction".into()),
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
        Err("the paragraph-text panel is not mounted".into())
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
    const CSS: &str = include_str!("../../../styles/ops-para-text.css");
    let open = RwSignal::new(false);
    let mode = RwSignal::new("case");
    STATE.with(|s| *s.borrow_mut() = Some((open, mode)));

    let status = ui.status;
    let pick = move |command: &'static str, value: &'static str| {
        status.set(
            match exec(
                &Cmd {
                    id: "",
                    command,
                    value: Some(value.into()),
                },
                &ui,
            ) {
                Some(Ok(text)) => text,
                Some(Err(e)) => format!("{command} failed — {e}"),
                None => format!("{command} (not available — internal)"),
            },
        );
    };

    // Escape and a click anywhere else close the panel (the ribbon's own dispatch runs after
    // the click event, so opening it still sticks).
    let on_keydown = move |e: web_sys::Event| {
        let keyboard_event = e.dyn_into::<web_sys::KeyboardEvent>().unwrap();
        if keyboard_event.key() == "Escape" {
            open.set(false);
        }
    };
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
            .closest("#ops-para-text, button, [role=tab]")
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
        <div class="ops-panel" id="ops-para-text" class:open=move || open.get()
            data-mode=move || mode.get()>
            <p class="pt-title">{move || if mode.get() == "case" { "Change case" } else { "Multilevel list" }}</p>
            <Show when=move || mode.get() == "case" fallback=move || view! {
                <div class="pt-list">
                    <button class="pt-btn" data-list="promote" title="Promote one level (Shift+Tab)"
                        on:click=move |_| pick("multilevelList", "promote")>"Promote"</button>
                    <button class="pt-btn" data-list="demote" title="Demote one level (Tab)"
                        on:click=move |_| pick("multilevelList", "demote")>"Demote"</button>
                    <div class="pt-levels">
                        {(1..=4u8).into_iter().map(|level| {
                            view! {
                                <button class="pt-btn pt-level" data-list=level.to_string()
                                    title=format!("Level {level}")
                                    style=format!("padding-left: {}px", 8 + 14 * (level - 1))
                                    on:click=move |_| pick("multilevelList", LEVELS[(level - 1) as usize])>
                                    {"Level "}{level}
                                </button>
                            }
                        }).collect_view()}
                    </div>
                    <p class="pt-note">"Levels apply to the paragraph at the caret."</p>
                </div>
            }>
                <div class="pt-cases">
                    {CASES.into_iter().map(|(kind, label)| {
                        view! { <button class="pt-btn" data-case=kind title=label
                            on:click=move |_| pick("changeCase", kind)>{label}</button> }
                    }).collect_view()}
                </div>
                <p class="pt-note">"With a selection: the selected text. Without: the word at the caret."</p>
            </Show>
        </div>
    }
}

/// The level buttons' values as `&'static str`s (`"1".."4"`), indexed by level − 1.
const LEVELS: [&str; 4] = ["1", "2", "3", "4"];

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

    /// The bare buttons open the panel (or say it is not mounted), unknown values are refused
    /// before the engine, and nothing else is our business.
    #[test]
    fn dispatch_without_a_panel() {
        let cmd = |command: &'static str, value: Option<&'static str>| Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        };
        assert!(exec(&cmd("bold", None), &ui()).is_none());
        assert_eq!(
            exec(&cmd("changeCase", None), &ui()),
            Some(Err("the paragraph-text panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("multilevelList", None), &ui()),
            Some(Err("the paragraph-text panel is not mounted".into()))
        );
        assert_eq!(
            exec(&cmd("setTextDirection", None), &ui()),
            Some(Err("pick a text direction".into()))
        );
        assert_eq!(
            exec(&cmd("changeCase", Some("shout")), &ui()),
            Some(Err("unknown case `shout`".into()))
        );
        assert_eq!(
            exec(&cmd("multilevelList", Some("9")), &ui()),
            Some(Err("unknown list command `9`".into()))
        );
        assert_eq!(
            exec(&cmd("setTextDirection", Some("up")), &ui()),
            Some(Err("unknown text direction `up`".into()))
        );
        assert!(!panel_mounted());
    }

    /// The gallery: every kind has a label that is its status word, and the levels are 1..4.
    #[test]
    fn gallery_is_complete() {
        let kinds: Vec<_> = CASES.iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, ["upper", "lower", "title", "sentence", "toggle"]);
        assert_eq!(LEVELS, ["1", "2", "3", "4"]);
        for (kind, label) in CASES {
            assert!(
                !label.is_empty() && !label.contains(" ok "),
                "{kind}: {label}"
            );
        }
    }

    fn ui() -> Ui {
        let d = crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open");
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }
}

//! Insert-tab text insertions. Date & Time and Symbol are REAL: the panel writes the current
//! date (3 formats) or a picked symbol into the document through the engine's `insert_text`
//! (plain text at the caret — the engine has no fields). The rest of the Insert tab's text
//! objects — drop cap, text box, WordArt, text from file, equation, field, page number — are
//! OWNED with an honest `Err` that names the gap, never a fake success.
//!
//! The ribbon button only opens the panel (`exec`); the panel's buttons insert. Both go through
//! [`Ui::refresh`] → the new layout is painted, the overlay synced and the keyboard focus put
//! back in the editor (`editor::focus_input`).

use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None`. The generated spec dispatches `dropCap` for `#insert-drop-cap` (not `insertDropCap`).
pub const OWNED: &[&str] = &[
    "insertDateTime",
    "symbol",
    "dropCap",
    "insertField",
    "insertPageNumber",
    "textFromFile",
    "equation",
    "textBox",
    "textArt",
];

/// (command, the gap). `lib.rs` renders `<command> failed — <gap>`, so the gap must NOT start
/// with the command name (asserted in the tests).
const HONEST_ERRS: &[(&str, &str)] = &[
    (
        "dropCap",
        "the engine has no drop-cap op (a dropped capital is a frame-bound run, not a paragraph property)",
    ),
    (
        "insertField",
        "the engine has no fields (a field is a computed run; only plain text can be inserted)",
    ),
    (
        "insertPageNumber",
        "the engine has no fields and no headers (a page number is a PAGE field in a header)",
    ),
    (
        "textFromFile",
        "no file picker is wired yet (text from file needs the open dialog and a parser for the chosen format)",
    ),
    (
        "equation",
        "the engine has no equation op (OMML is stored, never laid out)",
    ),
    (
        "textBox",
        "the engine has no text-box op (a text box is a floating shape with text)",
    ),
    (
        "textArt",
        "the engine has no text-art op (WordArt is a styled floating shape)",
    ),
];

/// The status after a date format was inserted — fields are not supported, so it is text.
pub const DATE_OK: &str = "insertDateTime ok (inserted as text — fields are not supported)";

/// ~30 common symbols as (glyph, slug). The slug names the button id: `it-sym-<slug>`.
pub const SYMBOLS: &[(char, &str)] = &[
    ('©', "copyright"),
    ('®', "registered"),
    ('™', "trademark"),
    ('€', "euro"),
    ('£', "pound"),
    ('¥', "yen"),
    ('±', "plus-minus"),
    ('×', "times"),
    ('÷', "divide"),
    ('≈', "almost-equal"),
    ('≠', "not-equal"),
    ('≤', "less-equal"),
    ('≥', "greater-equal"),
    ('→', "arrow-right"),
    ('←', "arrow-left"),
    ('↑', "arrow-up"),
    ('↓', "arrow-down"),
    ('§', "section"),
    ('¶', "pilcrow"),
    ('†', "dagger"),
    ('‡', "double-dagger"),
    ('•', "bullet"),
    ('…', "ellipsis"),
    ('–', "en-dash"),
    ('—', "em-dash"),
    ('“', "quote-left"),
    ('”', "quote-right"),
    ('‘', "squote-left"),
    ('’', "squote-right"),
];

thread_local! {
    static OPEN: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    static SECTION: Cell<Option<RwSignal<&'static str>>> = const { Cell::new(None) };
}

pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    if let Some(gap) = honest_err(cmd.command) {
        return Some(Err(gap.to_string()));
    }
    match cmd.command {
        "insertDateTime" | "symbol" => {
            let Some(open) = OPEN.with(Cell::get) else {
                return Some(Err("panel not mounted".into()));
            };
            let Some(section) = SECTION.with(Cell::get) else {
                return Some(Err("panel not mounted".into()));
            };
            section.set(cmd.command);
            open.set(true);
            Some(Ok(if cmd.command == "insertDateTime" {
                "insertDateTime: pick a date format".to_string()
            } else {
                "symbol: pick a symbol".to_string()
            }))
        }
        _ => None,
    }
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// The honest gap for a command this module answers with `Err`, else `None`.
fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

// ── Dates ───────────────────────────────────────────────────────────────────────────────────

/// The calendar date as `js_sys::Date` reports it (local time). Plain numbers so the formats
/// are unit-testable on the host, where `js_sys` cannot run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts {
    pub year: i32,
    /// 0-based (January = 0), as JS reports it.
    pub month0: u32,
    pub day: u32,
    /// 0-based (Sunday = 0), as JS reports it.
    pub weekday0: u32,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// `2026-11-28`.
fn fmt_iso(p: &DateParts) -> String {
    format!("{}-{:02}-{:02}", p.year, p.month0 + 1, p.day)
}

/// `28.11.2026`.
fn fmt_eu(p: &DateParts) -> String {
    format!("{:02}.{:02}.{}", p.day, p.month0 + 1, p.year)
}

/// `Saturday, 28 November 2026`.
fn fmt_long(p: &DateParts) -> String {
    let weekday = WEEKDAYS
        .get(p.weekday0 as usize)
        .copied()
        .unwrap_or("Unknown");
    let month = MONTHS.get(p.month0 as usize).copied().unwrap_or("Unknown");
    format!("{weekday}, {} {month} {}", p.day, p.year)
}

/// The offered formats, by id (`it-date-<id>` is the panel button). `iso` is the default.
const DATE_FORMATS: &[&str] = &["iso", "eu", "long"];

/// The date text for a format id (`iso` | `eu` | `long`); unknown ids fall back to `iso`.
pub fn format_date(id: &str, p: &DateParts) -> String {
    match id {
        "eu" => fmt_eu(p),
        "long" => fmt_long(p),
        _ => fmt_iso(p),
    }
}

/// Now, from the browser clock. wasm only (a `js_sys` import — never call it on the host).
fn today() -> DateParts {
    let d = js_sys::Date::new_0();
    DateParts {
        year: d.get_full_year() as i32,
        month0: d.get_month(),
        day: d.get_date(),
        weekday0: d.get_day(),
    }
}

/// Insert `text` at the caret through the engine, paint the new layout, focus the editor.
fn insert(ui: &Ui, text: &str) -> Result<(), String> {
    let layout = ui.doc().insert_text(text)?;
    // refresh = re-raster + overlay + ribbon toggles + `editor::focus_input()`.
    ui.refresh(&layout);
    Ok(())
}

// ── Panel ───────────────────────────────────────────────────────────────────────────────────

/// The module's stylesheet. `index.html` links one file per module; this module ships its own
/// so it is in effect regardless of that list (a `<style>` element applies wherever it sits).
const CSS: &str = include_str!("../../../styles/ops-insert-text.css");

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let open = RwSignal::new(false);
    let section = RwSignal::new("symbol");
    OPEN.with(|c| c.set(Some(open)));
    SECTION.with(|c| c.set(Some(section)));

    // Labels show today's date in each format; the inserted text is computed again on click.
    let now = today();
    let dates: Vec<(String, String)> = DATE_FORMATS
        .iter()
        .map(|id| (format!("it-date-{id}"), format_date(id, &now)))
        .collect();

    let insert_date = move |text: String| {
        let status = insert(&ui, &text)
            .map(|()| DATE_OK.to_string())
            .unwrap_or_else(|e| format!("insertDateTime failed — {e}"));
        ui.status.set(status);
        open.set(false);
    };
    let insert_symbol = move |glyph: char| {
        let status = insert(&ui, &glyph.to_string())
            .map(|()| format!("symbol ok ({glyph} inserted as text)"))
            .unwrap_or_else(|e| format!("symbol failed — {e}"));
        ui.status.set(status);
        open.set(false);
    };

    // Escape closes; a click outside closes — EXCEPT clicks in the ribbon: the cmd-bus effect
    // that opens the panel runs as a microtask before this bubbling listener, so the ribbon
    // click that opened the panel must not close it again.
    let _ = on_window("keydown", move |e: web_sys::Event| {
        if let Ok(k) = e.dyn_into::<web_sys::KeyboardEvent>() {
            if k.key() == "Escape" {
                open.set(false);
            }
        }
    });
    let _ = on_window("click", move |e: web_sys::Event| {
        let el = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok());
        let inside = el
            .as_ref()
            .and_then(|el| el.closest("#ops-insert-text").ok().flatten())
            .is_some();
        let from_ribbon = el
            .and_then(|el| el.closest("#toolbar").ok().flatten())
            .is_some();
        if !inside && !from_ribbon {
            open.set(false);
        }
    });

    view! {
        <style>{CSS}</style>
        <div class="ops-panel" id="ops-insert-text" class:open=move || open.get()>
            <div class="it-head">
                <span class="it-title">
                    {move || if section.get() == "insertDateTime" { "Date & Time" } else { "Symbol" }}
                </span>
                <button class="it-close" title="Close" on:click=move |_| open.set(false)>
                    "×"
                </button>
            </div>
            <div class="it-section" class:active=move || section.get() == "insertDateTime">
                <div class="it-label">"Insert as text — fields are not supported"</div>
                <div class="it-dates">
                    {dates
                        .into_iter()
                        .map(|(id, label)| {
                            let ins = insert_date;
                            view! {
                                <button class="it-date" id=id.clone() on:click=move |_| ins(label.clone())>
                                    {label.clone()}
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
            </div>
            <div class="it-section" class:active=move || section.get() == "symbol">
                <div class="it-label">"Common symbols"</div>
                <div class="it-symbols">
                    {SYMBOLS
                        .iter()
                        .map(|(glyph, slug)| {
                            let ins = insert_symbol;
                            view! {
                                <button class="it-sym" id=format!("it-sym-{slug}") title=*slug
                                    on:click=move |_| ins(*glyph)
                                >
                                    {glyph.to_string()}
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
            </div>
        </div>
    }
}

/// A forgotten window listener (the panel lives as long as the page).
fn on_window<F>(event: &str, callback: F) -> Result<(), String>
where
    F: 'static + FnMut(web_sys::Event) + Send + Sync,
{
    let window = web_sys::window().ok_or("no window")?;
    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(callback) as Box<dyn FnMut(_)>);
    window
        .add_event_listener_with_callback(event, closure.as_ref().unchecked_ref())
        .map_err(|e| format!("{e:?}"))?;
    closure.forget();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-28 is a Saturday.
    const SAT: DateParts = DateParts {
        year: 2026,
        month0: 10,
        day: 28,
        weekday0: 6,
    };

    #[test]
    fn date_formats_match_the_three_offered() {
        assert_eq!(fmt_iso(&SAT), "2026-11-28");
        assert_eq!(fmt_eu(&SAT), "28.11.2026");
        assert_eq!(fmt_long(&SAT), "Saturday, 28 November 2026");
    }

    #[test]
    fn date_formats_pad_and_name_single_digits() {
        let thu = DateParts {
            year: 2026,
            month0: 1,
            day: 5,
            weekday0: 4,
        };
        assert_eq!(fmt_iso(&thu), "2026-02-05");
        assert_eq!(fmt_eu(&thu), "05.02.2026");
        assert_eq!(fmt_long(&thu), "Thursday, 5 February 2026");
    }

    #[test]
    fn format_date_lookup_falls_back_to_iso() {
        assert_eq!(format_date("iso", &SAT), "2026-11-28");
        assert_eq!(format_date("eu", &SAT), "28.11.2026");
        assert_eq!(format_date("long", &SAT), "Saturday, 28 November 2026");
        assert_eq!(format_date("nope", &SAT), "2026-11-28");
        // every offered format has an id
        assert_eq!(DATE_FORMATS.len(), 3);
    }

    #[test]
    fn honest_errs_never_start_with_their_command() {
        for (cmd, gap) in HONEST_ERRS {
            assert!(
                !gap.starts_with(cmd),
                "`{cmd}` gap starts with the command name: {gap}"
            );
            assert!(gap.contains("engine has no") || gap.starts_with("no file picker"));
            // every Err command is owned, and owns nothing else
            assert!(OWNED.contains(cmd), "`{cmd}` has an Err but is not owned");
        }
        assert_eq!(honest_err("dropCap"), Some(HONEST_ERRS[0].1));
        assert_eq!(honest_err("symbol"), None);
        assert_eq!(honest_err("bold"), None);
    }

    #[test]
    fn the_owned_set_covers_the_panel_commands_and_the_errs() {
        assert!(OWNED.contains(&"insertDateTime") && OWNED.contains(&"symbol"));
        let mut sorted = OWNED.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted.len(), OWNED.len(), "a command owned twice");
    }

    #[test]
    fn symbols_are_unique_and_slugged() {
        let mut glyphs: Vec<char> = SYMBOLS.iter().map(|(g, _)| *g).collect();
        glyphs.sort_unstable();
        glyphs.dedup();
        assert_eq!(glyphs.len(), SYMBOLS.len(), "a symbol listed twice");
        assert!(SYMBOLS.len() >= 24, "the panel needs ~24 common symbols");
        for (g, slug) in SYMBOLS {
            assert!(!slug.is_empty() && !slug.contains(' '), "slug of {g}");
        }
    }

    #[test]
    fn exec_opens_the_panel_or_refuses_honestly() {
        // No panel is mounted on the host: the two panel commands must say so, never lie.
        for c in ["insertDateTime", "symbol"] {
            let r = exec(
                &Cmd {
                    id: c,
                    command: c,
                    value: None,
                },
                &dummy_ui(),
            )
            .unwrap();
            assert_eq!(r, Err("panel not mounted".to_string()));
        }
        for (cmd, gap) in HONEST_ERRS {
            let r = exec(
                &Cmd {
                    id: "x",
                    command: cmd,
                    value: None,
                },
                &dummy_ui(),
            )
            .unwrap();
            assert_eq!(r, Err(gap.to_string()));
        }
        assert!(exec(
            &Cmd {
                id: "bold",
                command: "bold",
                value: None
            },
            &dummy_ui()
        )
        .is_none());
        assert_eq!(
            DATE_OK,
            "insertDateTime ok (inserted as text — fields are not supported)"
        );
    }

    fn dummy_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::new(vec![]),
            status: RwSignal::new(String::new()),
        }
    }
}

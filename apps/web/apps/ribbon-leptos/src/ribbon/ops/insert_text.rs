//! Insert-tab text insertions. Date & Time and Symbol are REAL: the panel writes the current
//! date (3 formats) or a picked symbol into the document through the engine's `insert_text`
//! (plain text at the caret). The Date & time DIALOG (`dateTimeDialog`, R-DATETIME) is the
//! field path — the engine's `insert-date-time` op lands a ` DATE \@ "<format>" ` (or ` TIME
//! \@ … `) FIELD at the caret, its cached result the formatted current date/time and its
//! `w:dirty` set from the dialog's "Update automatically". Text-from-file reuses the panel's
//! text path (`ribbon::ops::file` calls [`insert`]). The remaining Insert tab text objects —
//! drop cap, text box, WordArt, equation, field, page number — have honest `Err`s that name
//! the gap, never a fake success.
//!
//! The ribbon button only opens the panel (`exec`); the panel's buttons insert. Both go through
//! [`Ui::refresh`] → the new layout is painted, the overlay synced and the keyboard focus put
//! back in the editor (`editor::focus_input`).

use super::Ui;
use crate::ribbon::control::Cmd;
use crate::ribbon::dialog::{self, DialogSpec};
use leptos::prelude::*;
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;

/// The command names this module answers (the `Some` cases of [`exec`]); everything else is
/// `None`. The generated spec dispatches `dropCap` for `#insert-drop-cap` (not `insertDropCap`).
/// `dateTimeDialog` is the Date & time dialog launcher (R-DATETIME) — a free name per
/// ADR-F3 (`insertDateTime` stays the panel's text path).
///
/// `symbol` has two forms: bare (the Insert > Symbol button) opens the picker on its symbol
/// section; VALUED (`value` = a [`SYMBOLS`] slug — the OO `Alt+;` shortcut's dispatch in
/// `ribbon::shortcuts`) inserts that glyph at the caret, exactly as the picker's button does.
pub const OWNED: &[&str] = &["insertDateTime", "symbol", "dateTimeDialog"];

/// (command, the gap). `lib.rs` renders `<command> failed — <gap>`, so the gap must NOT start
/// with the command name (asserted in the tests).
const HONEST_ERRS: &[(&str, &str)] = &[];

/// The status after a date format was inserted as TEXT (the panel's buttons — the DIALOG
/// inserts the real field and says so through `dateTimeDialog ok …`).
pub const DATE_OK: &str =
    "insertDateTime ok (inserted as text — the Date & time dialog inserts the field)";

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

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    if let Some(gap) = honest_err(cmd.command) {
        return Some(Err(gap.to_string()));
    }
    match cmd.command {
        // The VALUED form is the OO `Alt+;` shortcut's dispatch (`ribbon::shortcuts`,
        // HorizontalEllipsis): insert the listed glyph at the caret right now — the same
        // engine insert the panel's `it-sym-<slug>` button runs — instead of opening the
        // picker. A slug nothing lists is an honest Err, never a silent panel.
        "symbol" if cmd.value.is_some() => {
            let slug = cmd.value.as_deref().unwrap_or_default();
            let Some((glyph, _)) = SYMBOLS.iter().find(|(_, s)| *s == slug) else {
                return Some(Err(format!("no symbol is listed as `{slug}`")));
            };
            Some(
                insert(ui, &glyph.to_string())
                    .map(|()| format!("symbol ok ({glyph} inserted as text)")),
            )
        }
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
        "dateTimeDialog" => Some(open_datetime_dialog()),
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
/// Shared by the panel's date/symbol buttons and by `textFromFile` (`ribbon::ops::file`).
#[cfg(target_arch = "wasm32")]
pub(crate) fn insert(ui: &Ui, text: &str) -> Result<(), String> {
    let layout = ui.doc().insert_text(text)?;
    // refresh = re-raster + overlay + ribbon toggles + `editor::focus_input()`.
    ui.refresh(&layout);
    Ok(())
}

/// Host twin of [`insert`]: the same engine call, no view (there is no DOM under `cargo test`
/// — `ui.refresh` would panic in `editor::focus_input`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn insert(ui: &Ui, text: &str) -> Result<(), String> {
    ui.doc().insert_text(text)?;
    Ok(())
}

// ── the Date & time dialog (R-DATETIME) ─────────────────────────────────────────────────────

/// The dialog id this module owns in the shell (the contract's key in oo-contract.json; OO's
/// `window-date-time`, title "Date & time").
const DT_DIALOG_ID: &'static str = "datetime";

/// The engine's format list + formatter — the dialog's picker shows EXACTLY the pictures the
/// engine honours, with today's example as each option's text (OO's list is the examples).
use wo_renderer_wasm::ops::fields::{date_time_field_name, format_date_time_now, DATE_TIME_FORMATS};

thread_local! {
    /// The dialog's fields, created once by the Panel (host tests run without one).
    static DT_FORMAT: Cell<Option<RwSignal<String>>> = const { Cell::new(None) };
    static DT_UPDATE: Cell<Option<RwSignal<bool>>> = const { Cell::new(None) };
    /// Per picture: today's example (the option's text; the option's VALUE is the picture).
    static DT_EXAMPLES: Cell<Option<RwSignal<Vec<(String, String)>>>> = const { Cell::new(None) };
    /// "Set as default"'s memory — the format the picker prefills next open (OO's
    /// de-settings-datetime-default). A plain value; no view reads it.
    static DT_DEFAULT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The signal `cell` was given on mount (`Panel`) — none off-wasm.
fn dt_str(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<String>>>>) -> RwSignal<String> {
    cell.with(|c| c.get().expect("signal mounted"))
}
/// [`dt_str`] for a bool.
fn dt_bool(cell: &'static std::thread::LocalKey<Cell<Option<RwSignal<bool>>>>) -> RwSignal<bool> {
    cell.with(|c| c.get().expect("signal mounted"))
}

/// `dateTimeDialog`: open the dialog (the census's tabs are EMPTY — one panel), prefilled to
/// the remembered default format (OO's "Set as default", else OO's first picture) and an
/// unchecked "Update automatically" — a fresh OO window's state. Every option's text is
/// today's example in that picture, so the picker previews before OK.
fn open_datetime_dialog() -> Result<String, String> {
    let Some(fmt) = DT_FORMAT.with(Cell::get) else {
        return Err("the date & time dialog is not mounted".into());
    };
    let Some(examples) = DT_EXAMPLES.with(Cell::get) else {
        return Err("the date & time dialog is not mounted".into());
    };
    let Some(upd) = DT_UPDATE.with(Cell::get) else {
        return Err("the date & time dialog is not mounted".into());
    };
    fmt.set(DT_DEFAULT.with(|d| d.borrow().clone()).unwrap_or_else(|| DATE_TIME_FORMATS[0].to_string()));
    upd.set(false);
    examples.set(datetime_examples());
    dialog::open(DialogSpec {
        id: DT_DIALOG_ID,
        title: "Date & time",
        tabs: &[],
    });
    Ok("dateTimeDialog ok (dialog open)".into())
}

/// `(picture, today's example)` per offered format — the picker's options. The engine's own
/// formatter produces the examples, so the picker can only offer what the engine honours.
fn datetime_examples() -> Vec<(String, String)> {
    DATE_TIME_FORMATS
        .iter()
        .map(|f| {
            (
                (*f).to_string(),
                format_date_time_now(f).unwrap_or_else(|_| (*f).to_string()),
            )
        })
        .collect()
}

/// The composed engine spec — the `insert-date-time` JSON. Split from the signals so host
/// tests (no shell) can pin what OK sends.
fn datetime_spec_json(format: &str, update_automatically: bool) -> String {
    serde_json::json!({
        "format": format,
        "updateAutomatically": update_automatically,
    })
    .to_string()
}

/// The dialog's OK: insert the composed DATE/TIME field at the caret, refresh, close.
/// Errors surface verbatim and the dialog STAYS open (the caption dialog's rule).
fn on_datetime_ok(ui: &Ui) {
    let applied = (|| -> Result<String, String> {
        let format = dt_str(&DT_FORMAT).get_untracked();
        let spec = datetime_spec_json(&format, dt_bool(&DT_UPDATE).get_untracked());
        let layout = ui.doc().structure_value("insert-date-time", &spec)?;
        ui.refresh(&layout);
        Ok(format!(
            "dateTimeDialog ok (inserted the {} field \\@ \"{format}\")",
            date_time_field_name(&format)
        ))
    })();
    match applied {
        Ok(status) => {
            ui.status.set(status);
            dialog::close();
        }
        Err(e) => ui.status.set(format!("dateTimeDialog failed — {e}")),
    }
}

/// "Set as default": remember the picked format for the next open (OO's own semantics —
/// `de-settings-datetime-default`), keep the dialog open, say what is now the default.
fn on_datetime_default(ui: &Ui, format: &str) {
    DT_DEFAULT.with(|d| *d.borrow_mut() = Some(format.to_string()));
    ui.status
        .set(format!("dateTimeDialog ok (default format \"{format}\")"));
}

/// The dialog's look — the shell's ops-dialog.css carries the window, rows and footer; this
/// module adds only the left-aligned footer-less default button. Tokens from
/// styles/ops-theme.css (mirrored in styles/ops-datetime.css, linked in index.html).
const DT_DIALOG_CSS: &str = ".dlg-footer #datetime-default { margin-right: auto; }";

/// The registered form — the contract's fields, ids = the golden's `wo` selectors; every
/// input has a real `<label for>`. The select's options carry today's example per picture
/// (OO's list IS the examples), so the picker previews before OK.
fn datetime_body(ui: Ui) -> AnyView {
    let fmt = dt_str(&DT_FORMAT);
    let on_format = move |e: web_sys::Event| fmt.set(event_target_value(&e));
    let upd = dt_bool(&DT_UPDATE);
    let on_update = move |e: web_sys::Event| {
        let checked = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|i| i.checked())
            .unwrap_or(false);
        upd.set(checked);
    };
    let examples = DT_EXAMPLES.with(|c| c.get().expect("signal mounted"));
    let set_default = move |_| {
        let f = fmt.get_untracked();
        on_datetime_default(&ui, &f);
    };
    view! {
        <div class="dlg-row">
            <label for="datetime-format">"Formats"</label>
            <select id="datetime-format" prop:value=move || fmt.get() on:input=on_format>
                {move || {
                    examples
                        .get()
                        .into_iter()
                        .map(|(v, text)| view! { <option value=v>{text}</option> })
                        .collect_view()
                }}
            </select>
        </div>
        <div class="dlg-check">
            <input type="checkbox" id="datetime-update" prop:checked=move || upd.get()
                on:change=on_update />
            <label for="datetime-update">"Update automatically"</label>
        </div>
        <div class="dlg-row">
            <button type="button" id="datetime-default" on:click=set_default>
                "Set as default"
            </button>
        </div>
    }
    .into_any()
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

    // The Date & time dialog's signals (created once) and its form + OK hook, registered
    // with the shared shell (the DialogHost is mounted once in ops::Panels). No footer
    // override — the shell's Cancel/OK footer drives on_datetime_ok.
    DT_FORMAT.set(Some(RwSignal::new(DATE_TIME_FORMATS[0].to_string())));
    DT_UPDATE.set(Some(RwSignal::new(false)));
    DT_EXAMPLES.set(Some(RwSignal::new(Vec::new())));
    dialog::register_body(DT_DIALOG_ID, datetime_body);
    dialog::register_on_ok(DT_DIALOG_ID, on_datetime_ok);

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
        <style>{DT_DIALOG_CSS}</style>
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
                <div class="it-label">"Insert as text (the Date & time dialog inserts the field)"</div>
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

    /// The VALUED `symbol` command inserts the listed glyph at the caret — the real engine
    /// insert, the same status text the picker's button reports — and never opens the picker
    /// (there is no panel on the host; a bare `symbol` says so).
    #[test]
    fn valued_symbol_inserts_the_listed_glyph_at_the_caret() {
        let ui = ui();
        ui.doc().insert_text("end").expect("seed text");
        for (slug, glyph) in [("ellipsis", '…'), ("euro", '€')] {
            let cmd = Cmd {
                id: "shortcut-symbol",
                command: "symbol",
                value: Some(slug.to_string()),
            };
            let r = exec(&cmd, &ui).expect("owned");
            assert_eq!(r, Ok(format!("symbol ok ({glyph} inserted as text)")), "{slug}");
        }
        ui.doc().key("a", true, false).expect("ctrl+a");
        assert_eq!(ui.doc().selected_text(), "end…€");
        // A slug nothing lists is an honest Err — never a silent picker, never a pretend insert.
        let cmd = Cmd {
            id: "shortcut-symbol",
            command: "symbol",
            value: Some("no-such-glyph".to_string()),
        };
        assert_eq!(
            exec(&cmd, &ui),
            Some(Err("no symbol is listed as `no-such-glyph`".to_string()))
        );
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
        // The panel inserts TEXT and says so; the DIALOG inserts the field (its own status).
        assert_eq!(
            DATE_OK,
            "insertDateTime ok (inserted as text — the Date & time dialog inserts the field)"
        );
    }

    /// The Date & time dialog: not mounted refuses honestly; the composed JSON is the
    /// engine's `insert-date-time` spec (the dialog's OK), and the engine spells the field
    /// ` DATE \@ "<format>" ` with the flag as `w:dirty` — the truth the browser gate
    /// probes through `woProbe("model")`.
    #[test]
    fn the_datetime_dialog_composes_the_engine_spec() {        let ui = ui();
        // Not mounted: one honest err (the Panel registers the form in the shell).
        assert_eq!(
            exec(
                &Cmd {
                    id: "x",
                    command: "dateTimeDialog",
                    value: None,
                },
                &ui,
            ),
            Some(Err("the date & time dialog is not mounted".into()))
        );

        // The defaults compose the picture-only field; the update flag rides `w:dirty`.
        let spec = datetime_spec_json("d MMMM yyyy", true);
        ui.doc()
            .structure_value("insert-date-time", &spec)
            .expect("field");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        let f = &model["blocks"][0]["fields"][0];
        assert_eq!(f["instruction"], " DATE \\@ \"d MMMM yyyy\" ");
        assert_eq!(f["kind"], "Date");
        assert_eq!(f["dirty"], true, "Update automatically = w:dirty");
        // The cached result is today in that picture — what renders until a consumer updates.
        let today = wo_renderer_wasm::ops::fields::format_date_time_now("d MMMM yyyy")
            .expect("today");
        assert_eq!(f["cached_result"], today);
        // The complex runs carry the same field: Begin(dirty) / Instruction / result.
        let runs = model["blocks"][0]["runs"].as_array().expect("runs");
        assert!(runs.iter().any(|r| r["field"]["Begin"]["dirty"] == true));
        assert!(runs
            .iter()
            .any(|r| r["field"]["Instruction"] == " DATE \\@ \"d MMMM yyyy\" "));
        assert!(runs.iter().any(|r| r["text"] == today));

        // A time picture is a TIME field, not dirty by default.
        let spec = datetime_spec_json("HH:mm", false);
        ui.doc()
            .structure_value("insert-date-time", &spec)
            .expect("field");
        let model: serde_json::Value =
            serde_json::from_str(&ui.doc().model().expect("model")).expect("model json");
        assert_eq!(model["blocks"][0]["fields"][1]["instruction"], " TIME \\@ \"HH:mm\" ");
        assert_eq!(model["blocks"][0]["fields"][1]["kind"], "Time");
        assert_eq!(model["blocks"][0]["fields"][1]["dirty"], false);
    }

    /// The picker offers exactly the engine's format list, with an example per picture;
    /// "Set as default" remembers a format and the next open prefills it.
    #[test]
    fn the_picker_matches_the_engine_and_the_default_is_remembered() {
        let examples = datetime_examples();
        assert_eq!(examples.len(), DATE_TIME_FORMATS.len());
        for ((picture, example), f) in examples.iter().zip(DATE_TIME_FORMATS) {
            assert_eq!(picture, *f);
            assert!(!example.is_empty() && !example.contains('\\'), "{f}: {example}");
        }
        // The default starts unset (the picker falls back to OO's first picture).
        assert!(DT_DEFAULT.with(|d| d.borrow().is_none()));
        let ui = dummy_ui();
        on_datetime_default(&ui, "d MMMM yyyy");
        assert_eq!(
            DT_DEFAULT.with(|d| d.borrow().clone()),
            Some("d MMMM yyyy".to_string())
        );
        assert!(ui
            .status
            .get_untracked()
            .contains("default format \"d MMMM yyyy\""));
    }

    /// A real document under the Ui — the dialog's OK runs the engine op (host twin of the
    /// browser flow; `doc: 0` has no document).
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

    fn dummy_ui() -> Ui {
        Ui {
            doc: 0,
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::new(vec![]),
            status: RwSignal::new(String::new()),
        }
    }
}
